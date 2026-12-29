use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    ffi::{CStr, c_void},
    ptr::null_mut,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::*, SystemInformation::*, Threading::*},
};

struct Library(HMODULE);
impl Library {
    fn open(path: &str, flags: u32) -> Result<Self> {
        let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
        let h = unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), flags) };
        ensure!(!h.is_null(), "{path}: {}", std::io::Error::last_os_error());
        Ok(Self(h))
    }
    // Callers supply the exact vendor ABI and keep the module alive for the call.
    unsafe fn symbol<T: Copy>(&self, name: &CStr) -> Result<T> {
        let p = unsafe { GetProcAddress(self.0, name.as_ptr().cast()) }
            .with_context(|| format!("missing {name:?}"))?;
        Ok(unsafe { std::mem::transmute_copy(&p) })
    }
}
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
type Device = *mut c_void;
type NvQuery = unsafe extern "C" fn(Device, *mut u32) -> i32;
#[repr(C)]
#[derive(Default)]
struct Memory {
    version: u32,
    total: u64,
    reserved: u64,
    free: u64,
    used: u64,
}
#[repr(C)]
#[derive(Default)]
struct Load {
    gpu: u32,
    memory: u32,
}
pub struct Nvidia {
    lib: Library,
    device: Device,
    name: String,
    shutdown: unsafe extern "C" fn() -> i32,
}
impl Drop for Nvidia {
    fn drop(&mut self) {
        unsafe {
            (self.shutdown)();
        }
    }
}
impl Nvidia {
    pub fn open(expected: &str) -> Result<Self> {
        unsafe {
            let lib = Library::open("nvml.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let init: unsafe extern "C" fn() -> i32 = lib.symbol(c"nvmlInit_v2")?;
            let shutdown = lib.symbol(c"nvmlShutdown")?;
            let count: unsafe extern "C" fn(*mut u32) -> i32 =
                lib.symbol(c"nvmlDeviceGetCount_v2")?;
            let handle: unsafe extern "C" fn(u32, *mut Device) -> i32 =
                lib.symbol(c"nvmlDeviceGetHandleByIndex_v2")?;
            let name: unsafe extern "C" fn(Device, *mut u8, u32) -> i32 =
                lib.symbol(c"nvmlDeviceGetName")?;
            ensure!(init() == 0, "NVML init");
            let mut gpu = Self {
                lib,
                device: null_mut(),
                name: String::new(),
                shutdown,
            };
            let mut n = 0;
            ensure!(count(&mut n) == 0, "GPU count");
            for i in 0..n {
                let mut d = null_mut();
                let mut buf = [0; 96];
                if handle(i, &mut d) != 0 || name(d, buf.as_mut_ptr(), 96) != 0 {
                    continue;
                }
                let model = String::from_utf8_lossy(buf.split(|&v| v == 0).next().unwrap());
                if (expected.is_empty() && gpu.device.is_null())
                    || model.eq_ignore_ascii_case(expected)
                {
                    ensure!(gpu.device.is_null(), "ambiguous GPU");
                    gpu.device = d;
                    gpu.name = model.into_owned();
                }
            }
            ensure!(!gpu.device.is_null(), "GPU {expected} unavailable");
            Ok(gpu)
        }
    }
    pub fn read(&self, v: &mut Value) -> Result<()> {
        unsafe {
            let d = self.device;
            v["gpu.name"] = json!(self.name);
            if let Ok(rpm) = self
                .lib
                .symbol::<unsafe extern "C" fn(Device, *mut [u32; 3]) -> i32>(
                    c"nvmlDeviceGetFanSpeedRPM",
                )
            {
                for j in 0..3u32 {
                    let mut info = [(1u32 << 24) | 12, j, 0];
                    if rpm(d, &mut info) == 0 && info[2] < 15000 {
                        v[format!("gpu.fan{}_rpm", j + 1)] = json!(info[2])
                    }
                }
            }
            let mut errors = vec![];
            for (sym, kind, key) in [
                (c"nvmlDeviceGetTemperature", 0, "gpu.temperature_c"),
                (c"nvmlDeviceGetClockInfo", 0, "gpu.clock_mhz"),
                (c"nvmlDeviceGetClockInfo", 2, "gpu.memory_clock_mhz"),
            ] {
                let query: unsafe extern "C" fn(Device, u32, *mut u32) -> i32 =
                    self.lib.symbol(sym)?;
                let mut n = 0;
                if query(d, kind, &mut n) == 0 {
                    v[key] = json!(n)
                } else {
                    errors.push(key)
                }
            }
            let load: unsafe extern "C" fn(Device, *mut Load) -> i32 =
                self.lib.symbol(c"nvmlDeviceGetUtilizationRates")?;
            let mut usage = Load::default();
            if load(d, &mut usage) == 0 {
                v["gpu.load_percent"] = json!(usage.gpu)
            } else {
                errors.push("gpu.load_percent")
            }
            let memory: unsafe extern "C" fn(Device, *mut Memory) -> i32 =
                self.lib.symbol(c"nvmlDeviceGetMemoryInfo_v2")?;
            let mut m = Memory {
                version: size_of::<Memory>() as u32 | (2 << 24),
                ..Default::default()
            };
            if memory(d, &mut m) == 0 {
                for (key, n) in [
                    ("gpu.memory_used_gib", m.used),
                    ("gpu.memory_total_gib", m.total),
                    ("gpu.memory_free_gib", m.free),
                    ("gpu.memory_reserved_gib", m.reserved),
                ] {
                    v[key] = json!(n as f64 / 1073741824.)
                }
            } else {
                errors.push("gpu.memory")
            }
            for (sym, key, scale) in [
                (c"nvmlDeviceGetPowerUsage", "gpu.power_w", 1000.),
                (c"nvmlDeviceGetFanSpeed", "gpu.fan_percent", 1.),
            ] {
                let mut n = 0;
                if let Ok(query) = self.lib.symbol::<NvQuery>(sym) {
                    if query(d, &mut n) == 0 {
                        v[key] = json!(n as f64 / scale)
                    }
                }
            }
            ensure!(errors.is_empty(), "NVML: {errors:?}");
            Ok(())
        }
    }
}

type Execute = unsafe extern "system" fn(
    HANDLE,
    *const u8,
    *const u64,
    usize,
    *mut u64,
    usize,
    *mut usize,
) -> i32;
pub struct Intel {
    _lib: Library,
    handle: HANDLE,
    execute: Execute,
    close: unsafe extern "system" fn(HANDLE) -> i32,
    cores: Vec<usize>,
    base_ratio: u64,
    tsc: (Instant, u64),
    energy: Option<(Instant, u32)>,
    unit: f64,
}
impl Drop for Intel {
    fn drop(&mut self) {
        unsafe {
            (self.close)(self.handle);
        }
    }
}
fn core_masks() -> Result<Vec<usize>> {
    unsafe {
        let mut len = 0;
        GetLogicalProcessorInformationEx(RelationProcessorCore, null_mut(), &mut len);
        ensure!(len > 0, "CPU topology");
        let mut data = vec![0u64; (len as usize).div_ceil(8)];
        ensure!(
            GetLogicalProcessorInformationEx(
                RelationProcessorCore,
                data.as_mut_ptr().cast(),
                &mut len
            ) != 0,
            "reading CPU topology"
        );
        let mut pos = 0;
        let mut cores = vec![];
        while pos < len as usize {
            let ptr = data.as_ptr().cast::<u8>().add(pos);
            let size = ptr.add(4).cast::<u32>().read_unaligned() as usize;
            ensure!(
                size >= 8 + size_of::<PROCESSOR_RELATIONSHIP>() && pos + size <= len as usize,
                "invalid core"
            );
            let rel = ptr.add(8).cast::<PROCESSOR_RELATIONSHIP>().read_unaligned();
            ensure!(
                rel.GroupCount == 1 && rel.GroupMask[0].Group == 0,
                "multiple processor groups"
            );
            let mask = rel.GroupMask[0].Mask;
            cores.push(mask & mask.wrapping_neg());
            pos += size;
        }
        Ok(cores)
    }
}
impl Intel {
    pub fn open() -> Result<Self> {
        unsafe {
            let mut brand = Vec::new();
            for leaf in 0x80000002..=0x80000004 {
                let r = std::arch::x86_64::__cpuid(leaf);
                for n in [r.eax, r.ebx, r.ecx, r.edx] {
                    brand.extend(n.to_le_bytes())
                }
            }
            ensure!(
                String::from_utf8_lossy(&brand).contains("i7-14700K"),
                "unsupported CPU"
            );
            let module = include_bytes!(concat!(env!("OUT_DIR"), "/IntelMSR.bin"));
            use sha2::{Digest, Sha256};
            ensure!(
                format!("{:X}", Sha256::digest(module))
                    == "ED41A0D0DE082F4668A9CACCB9681EBBAD97A8ED3452C41918DDA1EB454B77A9",
                "unexpected or missing IntelMSR module"
            );
            let lib = Library::open(
                r"C:\Program Files\PawnIO\PawnIOLib.dll",
                LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
            )?;
            let open: unsafe extern "system" fn(*mut HANDLE) -> i32 = lib.symbol(c"pawnio_open")?;
            let load: unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32 =
                lib.symbol(c"pawnio_load")?;
            let execute = lib.symbol(c"pawnio_execute")?;
            let close = lib.symbol(c"pawnio_close")?;
            let cores = core_masks()?;
            let mut handle = null_mut();
            let hr = open(&mut handle);
            ensure!(hr >= 0, "PawnIO open {hr:x}");
            let mut cpu = Self {
                _lib: lib,
                handle,
                execute,
                close,
                cores,
                base_ratio: 0,
                tsc: (Instant::now(), std::arch::x86_64::_rdtsc()),
                energy: None,
                unit: 0.,
            };
            let hr = load(handle, module.as_ptr(), module.len());
            ensure!(hr >= 0, "PawnIO IntelMSR {hr:x}");
            cpu.base_ratio = (cpu.read_msr(0xce)? >> 8) & 255;
            ensure!(cpu.base_ratio > 0, "missing CPU ratio");
            cpu.unit = 2f64.powi(-(((cpu.read_msr(0x606)? >> 8) & 31) as i32));
            Ok(cpu)
        }
    }
    fn read_msr(&self, index: u64) -> Result<u64> {
        let mut out = 0;
        let mut count = 0;
        let hr = unsafe {
            (self.execute)(
                self.handle,
                c"ioctl_read_msr".as_ptr().cast(),
                &index,
                1,
                &mut out,
                1,
                &mut count,
            )
        };
        ensure!(
            hr >= 0 && count == 1,
            "Intel sensor {index:x}: {hr:x}, {count}"
        );
        Ok(out)
    }
    pub fn read(&mut self, v: &mut Value) -> Result<()> {
        let target = (self.read_msr(0x1a2)? >> 16) & 255;
        let status = self.read_msr(0x1b1)?;
        ensure!(
            status & (1 << 31) != 0 && (80..=125).contains(&target),
            "invalid package sensor"
        );
        v["cpu.name"] = json!("Intel Core i7-14700K");
        v["cpu.temperature_c"] = json!(target as i32 - ((status >> 16) & 127) as i32);
        v["cpu.temperature_source"] = json!("Intel CPU Package / PawnIO");
        let now = Instant::now();
        let energy = self.read_msr(0x611)? as u32;
        if let Some((then, old)) = self.energy.replace((now, energy)) {
            let dt = now.duration_since(then).as_secs_f64();
            if (0.1..30.).contains(&dt) {
                v["cpu.power_w"] = json!(energy.wrapping_sub(old) as f64 * self.unit / dt)
            }
        }
        let ticks = unsafe { std::arch::x86_64::_rdtsc() };
        let dt = now.duration_since(self.tsc.0).as_secs_f64();
        let estimate = ticks.saturating_sub(self.tsc.1) as f64 / 1e6 / dt / self.base_ratio as f64;
        let bus = if dt > 0.5 && (95.0..105.).contains(&estimate) {
            estimate
        } else {
            100.
        };
        let mut clocks = vec![];
        for (i, &mask) in self.cores.iter().enumerate() {
            let thread = unsafe { GetCurrentThread() };
            let old = unsafe { SetThreadAffinityMask(thread, mask) };
            ensure!(old != 0, "CPU affinity");
            let reading = self.read_msr(0x198);
            ensure!(
                unsafe { SetThreadAffinityMask(thread, old) } != 0,
                "restore affinity"
            );
            let mhz = ((reading? >> 8) & 255) as f64 * bus;
            if mhz > 0. && mhz < 10000. {
                v[format!("cpu.core_clock_mhz/intelcpu/0/clock/{}", i + 1)] = json!(mhz);
                clocks.push(mhz);
            }
        }
        ensure!(!clocks.is_empty(), "no core clocks");
        v["cpu.clock_mhz"] = json!(clocks.iter().copied().fold(0., f64::max));
        v["cpu.clock_average_mhz"] = json!(clocks.iter().sum::<f64>() / clocks.len() as f64);
        v["cpu.clock_core_count"] = json!(clocks.len());
        v["cpu.clock_source"] = json!("Maximum core ratio × TSC base / PawnIO");
        Ok(())
    }
}

struct BusGuard(HANDLE);
impl BusGuard {
    fn acquire() -> Result<Self> {
        unsafe {
            let h = CreateMutexW(
                std::ptr::null(),
                0,
                windows_sys::core::w!("Global\\Access_ISABUS.HTP.Method"),
            );
            ensure!(!h.is_null(), "ISA mutex");
            if !matches!(WaitForSingleObject(h, 100), WAIT_OBJECT_0 | WAIT_ABANDONED) {
                CloseHandle(h);
                anyhow::bail!("ISA bus busy")
            }
            Ok(Self(h))
        }
    }
}
impl Drop for BusGuard {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}
pub struct Fan {
    _lib: Library,
    handle: HANDLE,
    execute: Execute,
    close: unsafe extern "system" fn(HANDLE) -> i32,
}
impl Drop for Fan {
    fn drop(&mut self) {
        unsafe {
            (self.close)(self.handle);
        }
    }
}
impl Fan {
    pub fn open() -> Result<Self> {
        use sha2::{Digest, Sha256};
        use windows_sys::{Win32::System::Registry::*, core::w};
        unsafe {
            let mut board = [0u16; 128];
            let mut len = 256;
            let result = RegGetValueW(
                HKEY_LOCAL_MACHINE,
                w!("HARDWARE\\DESCRIPTION\\System\\BIOS"),
                w!("BaseBoardProduct"),
                RRF_RT_REG_SZ,
                null_mut(),
                board.as_mut_ptr().cast(),
                &mut len,
            );
            ensure!(
                result == 0
                    && String::from_utf16_lossy(&board).trim_end_matches('\0')
                        == "PRO Z790-A WIFI (MS-7E07)",
                "unknown board"
            );
            let module = include_bytes!(concat!(env!("OUT_DIR"), "/LpcIO.bin"));
            ensure!(
                format!("{:X}", Sha256::digest(module))
                    == "3DCF8B2BC80FF642D97C4608511A818642B5BF315FF53DF3DF393D043E71D101",
                "unexpected or missing LpcIO module"
            );
            let lib = Library::open(
                r"C:\Program Files\PawnIO\PawnIOLib.dll",
                LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
            )?;
            let open: unsafe extern "system" fn(*mut HANDLE) -> i32 = lib.symbol(c"pawnio_open")?;
            let load: unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32 =
                lib.symbol(c"pawnio_load")?;
            let execute = lib.symbol(c"pawnio_execute")?;
            let close = lib.symbol(c"pawnio_close")?;
            let mut handle = null_mut();
            ensure!(open(&mut handle) >= 0, "PawnIO fan open");
            let fan = Self {
                _lib: lib,
                handle,
                execute,
                close,
            };
            ensure!(
                load(handle, module.as_ptr(), module.len()) >= 0,
                "PawnIO fan module"
            );
            let _guard = BusGuard::acquire()?;
            fan.call(c"ioctl_select_slot", &[1], 0)?;
            // LpcIO discovers the chip's addresses only inside the Nuvoton identification session.
            fan.call(c"ioctl_pio_outb", &[0x4e, 0x87], 0)?;
            let identified = (|| -> Result<()> {
                fan.call(c"ioctl_pio_outb", &[0x4e, 0x87], 0)?;
                ensure!(
                    fan.call(c"ioctl_superio_inb", &[0x20], 1)? == 0xd5
                        && fan.call(c"ioctl_superio_inb", &[0x21], 1)? == 0x92,
                    "unexpected Super I/O"
                );
                fan.call(c"ioctl_find_bars", &[], 0)?;
                Ok(())
            })();
            fan.call(c"ioctl_pio_outb", &[0x4e, 0xaa], 0)?;
            identified?;
            Ok(fan)
        }
    }
    fn call(&self, name: &CStr, input: &[u64], n: usize) -> Result<u8> {
        let mut out = 0;
        let mut size = 0;
        let hr = unsafe {
            (self.execute)(
                self.handle,
                name.as_ptr().cast(),
                input.as_ptr(),
                input.len(),
                &mut out,
                n,
                &mut size,
            )
        };
        ensure!(hr >= 0 && size == n, "fan {name:?}: {hr:x}");
        Ok(out as u8)
    }
    // NCT6687D on MS-7E07, CPU tachometer only. Select page/index and release the page on error.
    fn tach_byte(&self, index: u64) -> Result<u8> {
        ensure!(self.call(c"ioctl_pio_inb", &[0xa24], 1)? == 255, "EC busy");
        self.call(c"ioctl_pio_outb", &[0xa24, 1], 0)?;
        let result = self
            .call(c"ioctl_pio_outb", &[0xa25, index], 0)
            .and_then(|_| self.call(c"ioctl_pio_inb", &[0xa26], 1));
        self.call(c"ioctl_pio_outb", &[0xa24, 255], 0)?;
        result
    }
    pub fn read(&self, v: &mut Value) -> Result<()> {
        let _guard = BusGuard::acquire()?;
        let high = self.tach_byte(0x40)?;
        let low = self.tach_byte(0x41)?;
        ensure!(high == self.tach_byte(0x40)?, "unstable fan counter");
        let rpm = u16::from_be_bytes([high, low]);
        ensure!(rpm < 15000, "invalid CPU RPM");
        v["cpu.fan_rpm"] = json!(rpm);
        // NCT6687D, MSI PRO Z790-A WIFI. Keep the same ISA guard throughout.
        for (i, key) in [
            "board.system_c",
            "board.vrm_c",
            "board.pch_c",
            "board.socket_c",
            "board.pcie_c",
            "board.m2_c",
        ]
        .iter()
        .enumerate()
        {
            let reg = 2 + i as u64 * 2;
            if let Ok(t @ 1..=125) = self.tach_byte(reg) {
                v[*key] = json!(t as f64 + f64::from(self.tach_byte(reg + 1)? >> 7) * 0.5);
            }
        }
        for j in 1..=13 {
            let reg = 0x40 + 2 * j;
            let high = self.tach_byte(reg)?;
            let rpm = u16::from_be_bytes([high, self.tach_byte(reg + 1)?]);
            if rpm < 15000 && high == self.tach_byte(reg)? {
                v[format!("board.fan{j}_rpm")] = json!(rpm)
            }
        }
        v["cpu.fan_source"] = json!("NCT6687D CPU Fan / PawnIO");
        Ok(())
    }
}
