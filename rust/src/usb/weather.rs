use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    ffi::c_void,
    fs,
    path::Path,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{Win32::Networking::WinHttp::*, core::w};

struct Http(*mut c_void);
impl Http {
    fn new(handle: *mut c_void) -> Result<Self> {
        if handle.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(Self(handle))
    }
}
impl Drop for Http {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn request(lat: f64, lon: f64) -> Result<Value> {
    ensure!(
        lat.abs() <= 90. && lon.abs() <= 180.,
        "invalid weather location"
    );
    let path: Vec<_> = format!("/v1/weather/current?lat={lat:.4}&lon={lon:.4}")
        .encode_utf16()
        .chain([0])
        .collect();
    let data = https(
        "weather-api.madadipouya.com",
        &path,
        131072,
        "MiniDisplay/2 weather monitor",
    )?;
    let raw: Value = serde_json::from_slice(&data)?;
    let mut v = json!({"weather.provider":"OpenWeatherMap via Eris"});
    for (key, field) in [
        ("temperature_c", &raw["temperature"]),
        ("humidity_percent", &raw["main"]["humidity"]),
        ("wind_mps", &raw["wind"]["speed"]),
    ] {
        v[format!("weather.{key}")] = json!(field.as_f64().context("missing weather value")?);
    }
    if let Some(dt) = raw["dt"].as_u64() {
        use windows_sys::Win32::{
            Foundation::{FILETIME, SYSTEMTIME},
            System::Time::FileTimeToSystemTime,
        };
        if dt < 4102444800 {
            let ticks = (dt + 11644473600) * 10000000;
            let f = FILETIME {
                dwLowDateTime: ticks as u32,
                dwHighDateTime: (ticks >> 32) as u32,
            };
            let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
            if unsafe { FileTimeToSystemTime(&f, &mut t) } != 0 {
                v["weather.observed_utc"] = json!(format!(
                    "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                    t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
                ));
            }
        }
    }
    Ok(v)
}
pub struct Weather {
    values: Value,
    received: Instant,
    age: f64,
    next: Instant,
    rx: Option<Receiver<Result<Value>>>,
    error: Option<String>,
}
impl Weather {
    pub fn new(root: &Path, config: &Value) -> Self {
        let path = root.join("weather-cache.json");
        let cache = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(super::trimmed(&b)).ok());
        let values = cache
            .filter(|c| c["location"] == *config)
            .map(|mut c| c["values"].take())
            .unwrap_or_default();
        let age = fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .map_or(0., |d| d.as_secs_f64());
        Self {
            values,
            received: Instant::now(),
            age,
            next: Instant::now(),
            rx: None,
            error: None,
        }
    }
    pub fn read(&mut self, root: &Path, config: &Value, v: &mut Value, errors: &mut Vec<String>) {
        if config["Enabled"] != true {
            return;
        }
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Ok(new)) => {
                    self.rx = None;
                    self.error = None;
                    self.received = Instant::now();
                    self.age = 0.;
                    self.values = new;
                    let tmp = root.join("weather-rust.tmp");
                    let cache = json!({"values":self.values,"location":config,"received_utc":super::hid::utc()});
                    if let Err(e) = fs::write(&tmp, cache.to_string())
                        .and_then(|_| fs::rename(tmp, root.join("weather-cache.json")))
                    {
                        errors.push(e.to_string())
                    }
                }
                Ok(Err(e)) => {
                    self.rx = None;
                    self.error = Some(e.to_string())
                }
                Err(mpsc::TryRecvError::Disconnected) => self.rx = None,
                _ => {}
            }
        }
        if self.rx.is_none() && Instant::now() >= self.next {
            if let (Some(lat), Some(lon)) =
                (config["Latitude"].as_f64(), config["Longitude"].as_f64())
            {
                let (tx, rx) = mpsc::channel();
                thread::spawn(move || {
                    let _ = tx.send(request(lat, lon));
                });
                self.rx = Some(rx);
                self.next = Instant::now() + Duration::from_secs(60);
            }
        }
        v["weather.location"] = config["Location"].clone();
        if let Some(obj) = self.values.as_object() {
            for (k, val) in obj {
                if k.starts_with("weather.") {
                    v[k] = val.clone()
                }
            }
            v["weather.cache_age_seconds"] =
                json!(self.age + self.received.elapsed().as_secs_f64());
        }
        if let Some(e) = &self.error {
            errors.push(e.clone())
        }
    }
}

pub(crate) fn https(host: &str, path: &[u16], limit: usize, agent: &str) -> Result<Vec<u8>> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let server = wide(host);
    let agent = wide(agent);
    let mut data = Vec::new();
    unsafe {
        let session = Http::new(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        ensure!(
            WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 10000) != 0,
            "HTTPS timeout setup"
        );
        let conn = Http::new(WinHttpConnect(session.0, server.as_ptr(), 443, 0))?;
        let req = Http::new(WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        ensure!(
            WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) != 0
                && WinHttpReceiveResponse(req.0, null_mut()) != 0,
            "HTTPS request: {}",
            std::io::Error::last_os_error()
        );
        let mut status = 0u32;
        let mut len = 4;
        ensure!(
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut len,
                null_mut()
            ) != 0
                && status == 200,
            "HTTPS HTTP {status}"
        );
        loop {
            let mut buf = [0u8; 4096];
            let mut n = 0;
            ensure!(
                WinHttpReadData(req.0, buf.as_mut_ptr().cast(), 4096, &mut n) != 0,
                "HTTPS read"
            );
            if n == 0 {
                break;
            }
            data.extend_from_slice(&buf[..n as usize]);
            ensure!(data.len() <= limit, "HTTPS response size");
        }
    }
    Ok(data)
}
