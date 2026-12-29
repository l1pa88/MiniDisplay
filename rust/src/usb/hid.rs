use crate::protocol::{Report, Transport};
use anyhow::{Context, Result, ensure};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    time::Duration,
};
use windows_sys::Win32::{
    Devices::{DeviceAndDriverInstallation::*, HumanInterfaceDevice::*},
    Foundation::*,
    Storage::FileSystem::*,
    System::{
        Diagnostics::ToolHelp::*, IO::*, RemoteDesktop::ProcessIdToSessionId, SystemInformation::*,
        Threading::*,
    },
    UI::Input::KeyboardAndMouse::*,
};
fn own(h: HANDLE) -> Result<OwnedHandle> {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error().into());
    }
    // Only called for new handles whose release function is CloseHandle.
    Ok(unsafe { OwnedHandle::from_raw_handle(h) })
}
fn string(buf: &[u16]) -> String {
    String::from_utf16_lossy(buf.split(|&v| v == 0).next().unwrap_or_default())
}
pub fn lock() -> Result<OwnedHandle> {
    unsafe {
        vendor_guard()?;
        let h = CreateMutexW(
            null(),
            0,
            windows_sys::core::w!("Global\\MiniDisplayThemeTransfer"),
        );
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let lock = own(h)?;
        ensure!(!exists, "another sender or transfer is active");
        Ok(lock)
    }
}
pub fn vendor_guard() -> Result<()> {
    unsafe {
        let snapshot = own(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0))?;
        let mut entry = std::mem::zeroed::<PROCESSENTRY32W>();
        entry.dwSize = size_of_val(&entry) as u32;
        ensure!(
            Process32FirstW(snapshot.as_raw_handle(), &mut entry) != 0,
            "process enumeration failed"
        );
        loop {
            ensure!(
                !string(&entry.szExeFile).eq_ignore_ascii_case("3.5 Inch SmartMonitor.exe"),
                "vendor app running"
            );
            if Process32NextW(snapshot.as_raw_handle(), &mut entry) == 0 {
                ensure!(
                    GetLastError() == ERROR_NO_MORE_FILES,
                    "process list interrupted"
                );
                break;
            }
        }
        Ok(())
    }
}
pub fn idle() -> Option<f64> {
    unsafe {
        let mut session = 0;
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if ProcessIdToSessionId(GetCurrentProcessId(), &mut session) == 0
            || session == 0
            || GetLastInputInfo(&mut info) == 0
        {
            return None;
        }
        Some(GetTickCount().wrapping_sub(info.dwTime) as f64 / 1000.)
    }
}
pub fn local() -> [u16; 7] {
    unsafe {
        let mut t = std::mem::zeroed::<SYSTEMTIME>();
        GetLocalTime(&mut t);
        [
            t.wYear,
            t.wMonth,
            t.wDay,
            t.wHour,
            t.wMinute,
            t.wSecond,
            t.wDayOfWeek,
        ]
    }
}
pub fn utc() -> String {
    unsafe {
        let mut t = std::mem::zeroed::<SYSTEMTIME>();
        GetSystemTime(&mut t);
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        )
    }
}
pub struct Hid(OwnedHandle);
impl Hid {
    pub fn open(write: bool) -> Result<Self> {
        unsafe {
            let mut guid = std::mem::zeroed();
            HidD_GetHidGuid(&mut guid);
            let mut n = 0;
            ensure!(
                CM_Get_Device_Interface_List_SizeW(&mut n, &guid, null(), 0) == 0 && n > 0,
                "HID list size"
            );
            let mut paths = vec![0u16; n as usize];
            ensure!(
                CM_Get_Device_Interface_ListW(&guid, null(), paths.as_mut_ptr(), n, 0) == 0,
                "HID enumeration changed"
            );
            let mut matches = paths
                .split(|&v| v == 0)
                .filter(|p| string(p).to_ascii_lowercase().contains("vid_0483&pid_0065"));
            let path = matches.next().context("display missing")?;
            ensure!(matches.next().is_none(), "ambiguous display");
            let mut terminated = path.to_vec();
            terminated.push(0);
            let file = own(CreateFileW(
                terminated.as_ptr(),
                if write {
                    GENERIC_READ | GENERIC_WRITE
                } else {
                    0
                },
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                null_mut(),
            ))?;
            let h = file.as_raw_handle();
            let mut serial = [0u16; 128];
            ensure!(
                HidD_GetSerialNumberString(h, serial.as_mut_ptr().cast(), 256) != 0
                    && string(&serial) == "2022100600",
                "unexpected display serial"
            );
            let mut pre = 0;
            ensure!(
                HidD_GetPreparsedData(h, &mut pre) != 0,
                "missing HID descriptor"
            );
            let mut caps = std::mem::zeroed::<HIDP_CAPS>();
            let status = HidP_GetCaps(pre, &mut caps);
            HidD_FreePreparsedData(pre);
            ensure!(
                status == 0x110000
                    && caps.UsagePage == 0xff00
                    && caps.Usage == 1
                    && caps.InputReportByteLength == 65
                    && caps.OutputReportByteLength == 65,
                "unexpected HID capabilities"
            );
            Ok(Self(file))
        }
    }
    fn transfer(&mut self, buf: &mut Report, write: bool, timeout: Duration) -> Result<()> {
        unsafe {
            let h = self.0.as_raw_handle();
            let mut op = std::mem::zeroed::<OVERLAPPED>();
            let event = own(CreateEventW(null(), 1, 0, null()))?;
            op.hEvent = event.as_raw_handle();
            let mut bytes = 0;
            let ok = if write {
                WriteFile(h, buf.as_ptr(), 65, &mut bytes, &mut op)
            } else {
                ReadFile(h, buf.as_mut_ptr(), 65, &mut bytes, &mut op)
            };
            if ok == 0 {
                let error = GetLastError();
                if error != ERROR_IO_PENDING {
                    return Err(io::Error::from_raw_os_error(error as i32).into());
                }
                if GetOverlappedResultEx(h, &op, &mut bytes, timeout.as_millis() as u32, 0) == 0 {
                    let error = io::Error::last_os_error();
                    // Cancellation is asynchronous. Keep both op and buf alive until completion.
                    CancelIoEx(h, &op);
                    GetOverlappedResult(h, &op, &mut bytes, 1);
                    return Err(error.into());
                }
            }
            ensure!(bytes == 65, "short HID report: {bytes}");
            Ok(())
        }
    }
}
impl Transport for Hid {
    fn write(&mut self, r: &Report, t: Duration) -> Result<()> {
        self.transfer(&mut { *r }, true, t)
    }
    fn read(&mut self, t: Duration) -> Result<Report> {
        let mut r = [0; 65];
        self.transfer(&mut r, false, t)?;
        Ok(r)
    }
}
