use super::{
    hardware::{Fan, Intel, Nvidia},
    hid, trimmed,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    mem::zeroed,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        NetworkManagement::IpHelper::*,
        Storage::FileSystem::*,
        System::{
            IO::DeviceIoControl, Ioctl::*, Performance::*, SystemInformation::*,
            Threading::GetSystemTimes,
        },
    },
    core::GUID,
};

fn active(previous: &mut Option<(u64, u64)>, time: u64, idle: u64) -> Option<f64> {
    let (t, i) = previous.replace((time, idle))?;
    if time <= t || idle < i {
        return None;
    }
    Some((100. * (1. - (idle - i) as f64 / (time - t) as f64)).clamp(0., 100.))
}
fn system(v: &mut Value, previous: &mut Option<(u64, u64)>) -> Result<()> {
    unsafe {
        let mut m: MEMORYSTATUSEX = zeroed();
        m.dwLength = size_of_val(&m) as u32;
        ensure!(GlobalMemoryStatusEx(&mut m) != 0, "RAM counters");
        capacity(v, "ram", m.ullTotalPhys, m.ullAvailPhys);
        v["ram.load_percent"] = json!(m.dwMemoryLoad);
        let mut idle = zeroed();
        let mut kernel = zeroed();
        let mut user = zeroed();
        ensure!(
            GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0,
            "CPU counters"
        );
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        if let Some(load) = active(previous, ticks(kernel) + ticks(user), ticks(idle)) {
            v["cpu.load_percent"] = json!(load)
        }
    }
    Ok(())
}
fn capacity(v: &mut Value, name: &str, total: u64, free: u64) {
    for (key, n) in [
        ("total", total),
        ("available", free),
        ("used", total.saturating_sub(free)),
    ] {
        v[format!("{name}.{key}_gib")] = json!(n as f64 / 1073741824.)
    }
}
fn device(path: &str) -> Result<OwnedHandle> {
    let name: Vec<_> = path.encode_utf16().chain([0]).collect();
    unsafe {
        let h = CreateFileW(
            name.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(OwnedHandle::from_raw_handle(h))
    }
}
fn query(h: &OwnedHandle, code: u32, input: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![0u8; 4096];
    let mut len = 0;
    let ptr = if input.is_empty() {
        null()
    } else {
        input.as_ptr().cast()
    };
    if unsafe {
        DeviceIoControl(
            h.as_raw_handle(),
            code,
            ptr,
            input.len() as u32,
            out.as_mut_ptr().cast(),
            out.len() as u32,
            &mut len,
            null_mut(),
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    out.truncate(len as usize);
    Ok(out)
}
fn disk_temp(h: &OwnedHandle) -> Result<i16> {
    for property in [
        StorageDeviceTemperatureProperty,
        StorageAdapterTemperatureProperty,
    ] {
        let mut input = [0; 12];
        input[..4].copy_from_slice(&property.to_le_bytes());
        if let Ok(bytes) = query(h, IOCTL_STORAGE_QUERY_PROPERTY, &input) {
            if bytes.len() >= size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() {
                let desc = unsafe {
                    bytes
                        .as_ptr()
                        .cast::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>()
                        .read_unaligned()
                };
                let t = desc.TemperatureInfo[0].Temperature;
                if desc.InfoCount > 0 && (0..=150).contains(&t) {
                    return Ok(t);
                }
            }
        }
    }
    anyhow::bail!("system disk temperature unavailable")
}
#[derive(Default)]
struct Disk {
    number: Option<u32>,
    previous: Option<(u64, u64)>,
    temperature: Option<(Instant, i16)>,
}
impl Disk {
    fn read(&mut self, v: &mut Value) -> Result<()> {
        let drive = std::env::var("SystemDrive")?;
        ensure!(drive.len() == 2 && drive.ends_with(':'), "system volume");
        let name = format!("{drive}\\");
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        let mut total = 0;
        let mut free = 0;
        ensure!(
            unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), null_mut(), &mut total, &mut free) } != 0
                && total > 0,
            "volume space"
        );
        v["system_volume.name"] = json!(name);
        capacity(v, "system_volume", total, free);
        v["system_volume.used_percent"] = json!(100. * (total - free) as f64 / total as f64);
        let ext = query(
            &device(&format!(r"\\.\{drive}"))?,
            IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
            &[],
        )?;
        ensure!(
            ext.len() >= 32 && ext[..4] == [1, 0, 0, 0],
            "unsupported volume extents"
        );
        let n = u32::from_le_bytes(ext[8..12].try_into()?);
        if self.number != Some(n) {
            *self = Self {
                number: Some(n),
                ..Default::default()
            }
        }
        v["system_disk.number"] = json!(n);
        let h = device(&format!(r"\\.\PhysicalDrive{n}"))?;
        let perf = query(&h, IOCTL_DISK_PERFORMANCE, &[])?;
        ensure!(perf.len() >= 64, "disk counters");
        let idle = u64::from_le_bytes(perf[32..40].try_into()?);
        let time = u64::from_le_bytes(perf[56..64].try_into()?);
        if let Some(load) = active(&mut self.previous, time, idle) {
            v["system_disk.active_percent"] = json!(load)
        }
        if self
            .temperature
            .is_none_or(|(t, _)| t.elapsed() >= Duration::from_secs(30))
        {
            self.temperature = Some((Instant::now(), disk_temp(&h)?))
        }
        if let Some((_, t)) = self.temperature {
            v["system_disk.temperature_c"] = json!(t)
        }
        Ok(())
    }
}
fn network(v: &mut Value, id: &str, prev: &mut Option<(Instant, u64, u64)>) -> Result<()> {
    let hex = id.trim_matches(['{', '}']).replace('-', "");
    ensure!(hex.len() == 32, "configure Ethernet GUID");
    let guid = GUID::from_u128(u128::from_str_radix(&hex, 16)?);
    let mut row: MIB_IF_ROW2 = unsafe { zeroed() };
    unsafe {
        ensure!(
            ConvertInterfaceGuidToLuid(&guid, &mut row.InterfaceLuid) == 0
                && GetIfEntry2(&mut row) == 0
                && row.OperStatus == 1,
            "configured Ethernet unavailable"
        )
    }
    let name = |s: &[u16]| String::from_utf16_lossy(s.split(|&v| v == 0).next().unwrap());
    v["network.name"] = json!(format!("{} / {}", name(&row.Alias), name(&row.Description)));
    v["network.id"] = json!(id.to_ascii_lowercase());
    let (rx, tx) = (row.InOctets, row.OutOctets);
    v["network.received_bytes"] = json!(rx);
    v["network.sent_bytes"] = json!(tx);
    let now = Instant::now();
    if let Some((then, a, b)) = prev.replace((now, rx, tx)) {
        let dt = now.duration_since(then).as_secs_f64();
        if dt > 0. && rx >= a && tx >= b {
            v["network.download_mbps"] = json!((rx - a) as f64 * 8e-6 / dt);
            v["network.upload_mbps"] = json!((tx - b) as f64 * 8e-6 / dt);
        }
    }
    Ok(())
}
struct Threads {
    query: isize,
    counters: Vec<isize>,
}
impl Drop for Threads {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}
impl Threads {
    fn new() -> Result<Self> {
        unsafe {
            let mut query = 0;
            ensure!(PdhOpenQueryW(null(), 0, &mut query) == 0, "PDH query");
            let mut threads = Self {
                query,
                counters: vec![],
            };
            for i in 0..std::thread::available_parallelism()?.get() {
                let path: Vec<_> = format!(r"\Processor({i})\% Processor Time")
                    .encode_utf16()
                    .chain([0])
                    .collect();
                let mut counter = 0;
                if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) == 0 {
                    threads.counters.push(counter)
                }
            }
            Ok(threads)
        }
    }
    fn read(&self, v: &mut Value) {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return;
            }
            let mut peak = None;
            for &c in &self.counters {
                let mut result = zeroed();
                if PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE, null_mut(), &mut result) == 0
                    && result.CStatus <= 1
                {
                    peak = Some(result.Anonymous.doubleValue.max(peak.unwrap_or(0.0)));
                }
            }
            if let Some(load) = peak {
                v["cpu.max_thread_load_percent"] = json!(load)
            }
        }
    }
}
// Newest bucket first. The live bucket can rise between scrolls.
const GRAPH_STEP: Duration = Duration::from_secs(10);
#[derive(Default)]
struct Peaks {
    start: Option<Instant>,
    values: Vec<f64>,
}
impl Peaks {
    fn push(&mut self, now: Instant, value: f64) -> &[f64] {
        let start = self.start.get_or_insert(now);
        let elapsed = now.duration_since(*start);
        let steps = elapsed.as_secs() / GRAPH_STEP.as_secs();
        if steps > 1 {
            // No measurements during sleep or a long disconnect.
            self.values.clear();
        }
        if steps > 0 {
            *start += Duration::from_secs(steps * GRAPH_STEP.as_secs());
        }
        if steps > 0 || self.values.is_empty() {
            self.values.truncate(16);
            self.values.insert(0, value);
        } else {
            self.values[0] = self.values[0].max(value);
        }
        &self.values
    }
}
#[path = "fps.rs"]
mod fps;
#[derive(Default)]
struct Extra {
    at: Option<Instant>,
    disks: Value,
    trace: Option<fps::Trace>,
    retry: Option<Instant>,
}
pub static VIEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub struct Sensors {
    extra: Extra,
    pub fps_requested: u8,
    history: std::collections::BTreeMap<String, Peaks>,
    weather: Option<super::weather::Weather>,
    config: Value,
    fan: Option<Fan>,
    cpu: Option<Intel>,
    gpu: Option<Nvidia>,
    threads: Option<Threads>,
    previous: Option<(u64, u64)>,
    net: Option<(Instant, u64, u64)>,
    disk: Disk,
    root: std::path::PathBuf,
}
impl Sensors {
    pub fn start(root: &Path) -> Result<Self> {
        let config = serde_json::from_slice(trimmed(&fs::read(
            root.join("MiniDisplayMonitor.settings.json"),
        )?))?;
        Ok(Self {
            history: Default::default(),
            weather: None,
            config,
            fan: None,
            cpu: None,
            gpu: None,
            threads: Threads::new().ok(),
            previous: None,
            net: None,
            disk: Disk::default(),
            extra: Extra::default(),
            fps_requested: 0,
            root: root.into(),
        })
    }
    fn cpu(&mut self, v: &mut Value) -> Result<()> {
        if self.cpu.is_none() {
            self.cpu = Some(Intel::open()?)
        }
        self.cpu.as_mut().unwrap().read(v)
    }
    fn gpu(&mut self, v: &mut Value) -> Result<()> {
        if self.gpu.is_none() {
            self.gpu = Some(Nvidia::open(
                self.config["ExpectedGpu"].as_str().unwrap_or(""),
            )?)
        }
        self.gpu.as_ref().unwrap().read(v)
    }
    pub fn set_weather(&mut self, cfg: Value) {
        self.config["Weather"] = cfg;
        self.enable_weather();
    }
    pub fn enable_weather(&mut self) {
        self.weather = Some(super::weather::Weather::new(
            &self.root,
            &self.config["Weather"],
        ))
    }
    pub fn sample(&mut self) -> Value {
        let mut v = json!({});
        let mut errors = vec![];
        let mut record = |r: Result<()>| {
            if let Err(e) = r {
                errors.push(format!("{e:#}"));
                true
            } else {
                false
            }
        };
        record(system(&mut v, &mut self.previous));
        if let Some(t) = &self.threads {
            t.read(&mut v)
        }
        if record(self.cpu(&mut v)) {
            self.cpu = None
        }
        if self.fan.is_none() {
            match Fan::open() {
                Ok(f) => self.fan = Some(f),
                Err(e) => {
                    record(Err(e));
                }
            }
        }
        if let Some(fan) = &self.fan {
            record(fan.read(&mut v));
        }
        if record(self.gpu(&mut v)) {
            self.gpu = None
        }
        record(self.disk.read(&mut v));
        if record(network(
            &mut v,
            self.config["NetworkInterfaceId"]
                .as_str()
                .unwrap_or_default(),
            &mut self.net,
        )) {
            self.net = None
        }
        record(master_volume(&mut v));
        for (field, val) in ["year", "month", "day", "hour", "minute", "second"]
            .into_iter()
            .zip(hid::local())
        {
            v[format!("time.{field}")] = json!(val)
        }
        if let Some(weather) = &mut self.weather {
            weather.read(&self.root, &self.config["Weather"], &mut v, &mut errors)
        }
        let now = Instant::now();
        self.extra
            .read(&self.root, &mut v, self.fps_requested, &mut errors);
        let scales: Vec<_> = v
            .as_object()
            .unwrap()
            .iter()
            .filter_map(|(k, n)| {
                let (alias, min, max) = range(k)?;
                Some((
                    alias.to_string(),
                    json!(((n.as_f64()? - min) * 100. / (max - min)).clamp(0., 100.)),
                ))
            })
            .collect();
        v.as_object_mut().unwrap().extend(scales);
        let mut history = json!({});
        for (key, n) in v.as_object().unwrap() {
            if key.ends_with("_percent")
                && let Some(value) = n.as_f64()
            {
                history[key] = json!(
                    self.history
                        .entry(key.clone())
                        .or_default()
                        .push(now, value)
                );
            }
        }
        v["_history"] = history;
        json!({"At":hid::utc(),"Values":v,"Errors":errors})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reset_and_idle() {
        let mut state = None;
        assert_eq!(active(&mut state, 100, 10), None);
        assert_eq!(active(&mut state, 200, 85), Some(25.));
        assert_eq!(active(&mut state, 1, 1), None);
        assert_eq!(active(&mut state, 51, 51), Some(0.));
    }
    #[test]
    fn capacity_above_signed_mib() {
        let mut v = json!({});
        capacity(&mut v, "ram", 64 << 30, 15 << 30);
        assert_eq!(v["ram.used_gib"], 49.);
        assert_eq!(v["ram.available_gib"], 15.);
    }
}

#[test]
fn graph_tracks_peaks_without_scrolling_on_refresh() {
    let mut p = Peaks::default();
    let t = Instant::now();
    for (sec, v) in [(0, 2.), (2, 81.), (4, 4.), (9, 3.)] {
        p.push(t + Duration::from_secs(sec), v);
    }
    assert_eq!(p.values, [81.]);
    for sec in [11, 21, 30] {
        p.push(t + Duration::from_secs(sec), 5.);
    }
    assert_eq!(p.values, [5., 5., 5., 81.]);
    for sec in 31..=285 {
        p.push(t + Duration::from_secs(sec), 6.);
    }
    assert_eq!(p.values, [6.; 17]);
    assert_eq!(p.push(t + Duration::from_secs(400), 3.), [3.]);
}

pub const DEFAULT_CONFIG: &str = r#"{
  "fps_pid": 0,
  "slots": [
    {"label":"CPU + GPU, W","source":"power.total_w","scale":1,"offset":0,"min":0,"max":550},
    {"label":"FPS","source":"fps.fps","min":0,"max":144},
    {"label":"CPU, C","source":"cpu.temperature_c","min":20,"max":100},
    {"label":"GPU, C","source":"gpu.temperature_c","min":20,"max":90},
    {"label":"External A","source":"external.a","min":0,"max":100},
    {"label":"External B","source":"external.b","min":0,"max":100}
  ]
}"#;
fn config(path: &Path) -> Result<Value> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path)?
        .take(65537)
        .read_to_end(&mut buf)?;
    anyhow::ensure!(buf.len() <= 65536, "JSON > 64 KiB");
    Ok(serde_json::from_slice(
        buf.strip_prefix(&[239, 187, 191]).unwrap_or(&buf),
    )?)
}
fn slots(v: &mut Value, cfg: &Value, ext: &Value) -> Result<()> {
    let slots = cfg["slots"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("slots"))?;
    anyhow::ensure!(slots.len() <= 6, "max 6 slots");
    for (i, s) in slots.iter().enumerate() {
        let id = i + 1;
        let key = s["source"].as_str().unwrap_or("");
        let min = s["min"].as_f64().unwrap_or(0.);
        let max = s["max"].as_f64().unwrap_or(100.);
        anyhow::ensure!(!key.is_empty() && max > min, "slot {id}");
        v[format!("custom{id}.label")] = json!(
            s["label"]
                .as_str()
                .unwrap_or(key)
                .chars()
                .take(30)
                .collect::<String>()
        );
        let Some(n) = key
            .strip_prefix("external.")
            .map_or(&v[key], |k| &ext[k])
            .as_f64()
        else {
            continue;
        };
        let x = n * s["scale"].as_f64().unwrap_or(1.) + s["offset"].as_f64().unwrap_or(0.);
        anyhow::ensure!((-32768.0..=32767.0).contains(&x), "slot {id} overflow");
        v[format!("custom{id}.value")] = json!(x);
        v[format!("custom{id}.load_percent")] =
            json!(((x - min) * 100. / (max - min)).clamp(0., 100.));
    }
    Ok(())
}
impl Extra {
    fn read(&mut self, root: &Path, v: &mut Value, requested: u8, errors: &mut Vec<String>) {
        if self.at.is_none_or(|t| t.elapsed().as_secs() >= 30) {
            self.at = Some(Instant::now());
            self.disks = json!({});
            for n in 0..8 {
                let Ok(h) = device(&format!(r"\\.\PhysicalDrive{n}")) else {
                    continue;
                };
                let Ok(desc) = query(&h, IOCTL_STORAGE_QUERY_PROPERTY, &[0; 12]) else {
                    continue;
                };
                if desc.get(28..32) != Some(&17u32.to_le_bytes()[..]) {
                    continue;
                }
                let off = u32::from_le_bytes(desc[16..20].try_into().unwrap()) as usize;
                if off >= 36
                    && let Some(bytes) = desc.get(off..)
                {
                    let name = bytes.split(|b| *b == 0).next().unwrap_or_default();
                    self.disks[format!("disk{n}.model")] =
                        json!(String::from_utf8_lossy(name).trim());
                }
                if let Ok(t @ 1..=125) = disk_temp(&h) {
                    self.disks[format!("disk{n}.temperature_c")] = json!(t);
                }
            }
        }
        v.as_object_mut()
            .unwrap()
            .extend(self.disks.as_object().unwrap().clone());
        if let (Some(a), Some(b)) = (v["cpu.power_w"].as_f64(), v["gpu.power_w"].as_f64()) {
            v["power.total_w"] = json!(a + b)
        }
        if let (Some(a), Some(b)) = (
            v["gpu.memory_used_gib"].as_f64(),
            v["gpu.memory_total_gib"].as_f64(),
        ) && b > 0.
        {
            v["gpu.vram_percent"] = json!((100. * a / b).clamp(0., 100.))
        }
        for (key, out, div) in [
            (
                "network.received_bytes",
                "network.received_gib",
                1073741824.,
            ),
            ("network.sent_bytes", "network.sent_gib", 1073741824.),
            ("weather.cache_age_seconds", "weather.age_minutes", 60.),
        ] {
            if let Some(n) = v[key].as_f64() {
                v[out] = json!((n / div).min(32767.));
            }
        }
        if let Some(m) = v["audio.muted"].as_bool() {
            v["audio.mute_percent"] = json!(if m { 100 } else { 0 });
        }
        let path = root.join("Monitoring.json");
        let cfg = if path.exists() {
            match config(&path) {
                Ok(c) => c,
                Err(e) => {
                    errors.push(format!("Monitoring.json: {e}"));
                    Value::Null
                }
            }
        } else {
            serde_json::from_str(DEFAULT_CONFIG).unwrap()
        };
        let wants_frames = requested & 1 != 0
            || cfg["slots"].as_array().is_some_and(|slots| {
                slots
                    .iter()
                    .take(6)
                    .enumerate()
                    .any(|(i, s)| requested & (2 << i) != 0 && s["source"] == "fps.fps")
            });
        if wants_frames || VIEW.load(std::sync::atomic::Ordering::Relaxed) {
            if self.trace.is_none() && self.retry.is_none_or(|t| t.elapsed().as_secs() > 30) {
                self.retry = Some(Instant::now());
                match fps::Trace::start() {
                    Ok(t) => {
                        self.trace = Some(t);
                        self.retry = None
                    }
                    Err(e) => errors.push(format!("FPS: {e}")),
                }
            }
            if let Some(t) = &mut self.trace {
                let (id, n) = t.read(cfg["fps_pid"].as_u64().unwrap_or(0) as u32);
                v["fps.pid"] = json!(id);
                v["fps.fps"] = json!(n);
            }
        } else {
            self.trace = None
        }
        let external = root.join("External.json");
        let ext = if external.exists() {
            config(&external).unwrap_or_else(|e| {
                errors.push(format!("External.json: {e}"));
                Value::Null
            })
        } else {
            Value::Null
        };
        if !cfg.is_null()
            && let Err(e) = slots(v, &cfg, &ext)
        {
            errors.push(format!("Monitoring.json: {e}"))
        }
    }
}
#[test]
fn custom_range() {
    let mut v = json!({});
    slots(
        &mut v,
        &json!({"slots":[{"source":"external.a","scale":2,"offset":-5,"min":-10,"max":10}]}),
        &json!({"a":1}),
    )
    .unwrap();
    assert_eq!(v["custom1.value"], -3.0);
    assert_eq!(v["custom1.load_percent"], 35.);
    assert!(
        slots(
            &mut v,
            &json!({"slots":[{"source":"external.a","max":0}]}),
            &Value::Null
        )
        .is_err()
    );
}

fn master_volume(v: &mut Value) -> Result<()> {
    use windows::Win32::{
        Media::Audio::{
            Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia,
            eRender,
        },
        System::Com::*,
    };
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _apartment = Apartment;
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
        let current = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let endpoint: IAudioEndpointVolume = current.Activate(CLSCTX_ALL, None)?;
        let muted = endpoint.GetMute()?.as_bool();
        let level = (endpoint.GetMasterVolumeLevelScalar()?.clamp(0., 1.) * 100.).round() as u32;
        v["audio.volume_percent"] = json!(level);
        v["audio.muted"] = json!(muted);
    }
    Ok(())
}

pub fn range(key: &str) -> Option<(&'static str, f64, f64)> {
    static NAMES: std::sync::LazyLock<std::collections::HashMap<String, String>> =
        std::sync::LazyLock::new(|| {
            let mut keys = vec![
                "power.total_w",
                "cpu.clock_mhz",
                "cpu.clock_average_mhz",
                "gpu.clock_mhz",
                "gpu.memory_clock_mhz",
                "cpu.power_w",
                "gpu.power_w",
                "cpu.fan_rpm",
                "cpu.temperature_c",
                "gpu.temperature_c",
                "system_disk.temperature_c",
                "board.system_c",
                "board.vrm_c",
                "board.pch_c",
                "board.socket_c",
                "board.pcie_c",
                "board.m2_c",
                "network.download_mbps",
                "network.upload_mbps",
                "fps.fps",
                "weather.temperature_c",
                "weather.wind_mps",
                "ram.used_gib",
                "ram.available_gib",
                "gpu.memory_used_gib",
                "gpu.memory_free_gib",
                "system_volume.used_gib",
                "system_volume.available_gib",
            ]
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>();
            keys.extend((0..8).map(|i| format!("disk{i}.temperature_c")));
            keys.extend((1..=13).map(|i| format!("board.fan{i}_rpm")));
            keys.extend((1..=3).map(|i| format!("gpu.fan{i}_rpm")));
            keys.into_iter()
                .map(|k| {
                    let a = format!("{k}.scale_percent");
                    (k, a)
                })
                .collect()
        });
    let alias = NAMES.get(key)?;
    let (min, max) = match key {
        "weather.temperature_c" => (-40., 50.),
        "weather.wind_mps" => (0., 30.),
        "cpu.power_w" => (0., 300.),
        "gpu.power_w" => (0., 400.),
        "power.total_w" => (0., 700.),
        "fps.fps" => (0., 144.),
        "gpu.clock_mhz" => (0., 3500.),
        "gpu.memory_clock_mhz" => (0., 18000.),
        k if k.ends_with("_rpm") => (0., 3000.),
        k if k.ends_with("_mhz") => (0., 6000.),
        k if k.ends_with("_mbps") => (0., 1000.),
        k if k.starts_with("ram.") => (0., 64.),
        k if k.starts_with("gpu.memory_") => (0., 16.),
        k if k.starts_with("system_volume.") => (0., 1000.),
        _ => (0., 100.),
    };
    Some((alias, min, max))
}
