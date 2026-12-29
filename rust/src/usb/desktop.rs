#![windows_subsystem = "windows"]
mod diagnostics;
mod hardware;
mod hid;
mod protocol;
mod sensors;
mod weather;
mod window;
use anyhow::{Context, Result, ensure};
use protocol::{Display, Map, Transport};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
include!("shared.rs");

fn read_json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(trimmed(&fs::read(path)?))?)
}
fn save(path: &Path, data: &[u8]) -> Result<()> {
    let temp = path.with_extension("md2.tmp");
    fs::write(&temp, data)?;
    fs::rename(temp, path)?;
    Ok(())
}
const CONFIG: &str = "MiniDisplayMonitor.settings.json";
const APP: &str = "MiniDisplayApp.settings.json";
const STAMP: &str = "installed-theme.sha256";
fn map(dir: &Path) -> Result<Map> {
    Map::parse(trimmed(&fs::read(dir.join("mapping.json"))?))
}
fn package(dir: &Path) -> Result<(Vec<u8>, String)> {
    let path = ["theme.dat", "img.candidate.dat"]
        .map(|p| dir.join(p))
        .into_iter()
        .find(|f| f.is_file())
        .context("Файл темы не найден")?;
    ensure!(
        fs::metadata(&path)?.len() <= 16777216,
        "Превышен размер файла темы"
    );
    let data = fs::read(path)?;
    validate_theme(&data)?;
    let hash = format!("{:x}", Sha256::digest(&data));
    Ok((data, hash))
}
fn revision(dir: &Path) -> Result<String> {
    let (_, hash) = package(dir)?;
    Ok(format!(
        "{}-{:x}",
        hash,
        Sha256::digest(serde_json::to_vec(&read_json(&dir.join("mapping.json"))?)?)
    ))
}
fn installed(root: &Path, hash: &str) -> bool {
    fs::read_to_string(root.join(STAMP)).is_ok_and(|s| s.trim().eq_ignore_ascii_case(hash))
}
#[derive(Default, Clone)]
struct State {
    active: String,
    values: Value,
    packets: u64,
    retries: u64,
    recovered: u64,
    sensor_faults: u64,
    uptime: u64,
    usage: String,
    last_failure: String,
    last_ok: String,
    startup: Option<bool>,
    startup_wait: bool,
    brightness: u8,
    error: String,
    notice: String,
    busy: bool,
    progress: u8,
    pending: bool,
}
type Shared = Arc<Mutex<State>>;
enum Command {
    Apply(String),
    Refresh,
    Weather(Value),
    Reconnect,
    Exit,
}
fn worker(root: &Path, rx: mpsc::Receiver<Command>, state: Shared) -> Result<()> {
    let _owner = hid::lock()?;
    let mut sensors = sensors::Sensors::start(root)?;
    sensors.enable_weather();
    let active = state.lock().unwrap().active.clone();
    let saved = read_json(&root.join(APP)).unwrap_or_default();
    let mut ready = fs::read_to_string(root.join(STAMP)).is_ok_and(|s| s.trim().len() == 64);
    let mut mapping = if state.lock().unwrap().pending
        && saved["activeTheme"] == active
        && saved["mapping"].is_object()
    {
        Map::parse(&serde_json::to_vec(&saved["mapping"])?)?
    } else {
        map(&root.join("Themes").join(active)).or_else(|err| {
            state.lock().unwrap().notice = format!("Ошибка темы: {err}. Примените другую тему.");
            Map::parse(br#"{"metrics":{}}"#)
        })?
    };
    let mut device = None;
    let mut last = None;
    let started = Instant::now();
    let mut logged = Instant::now();
    let mut long_sample = Instant::now();
    let mut usage = diagnostics::Runtime::default();
    usage.measure();
    let _ = diagnostics::log(root, "Запуск мониторинга");
    let mut previous = Instant::now();
    let mut gaps = 0u64;
    let mut max_interval = 0f64;
    let mut failures = 0u32;
    let mut cycle = 0u64;
    let mut delay = Duration::ZERO;
    loop {
        match rx.recv_timeout(delay) {
            Ok(Command::Exit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Command::Weather(config)) => sensors.set_weather(config),
            Ok(Command::Reconnect) => {
                device = None;
                let _ = diagnostics::log(root, "Повторное открытие HID");
                state.lock().unwrap().notice = "Повторное открытие USB…".into();
            }
            Ok(Command::Apply(name)) => {
                let result = (|| -> Result<()> {
                    let dir = root.join("Themes").join(&name);
                    let new = map(&dir)?;
                    let (bytes, hash) = package(&dir)?;
                    if !installed(root, &hash) {
                        device = None;
                        save(&root.join(STAMP), b"pending")?;
                        ready = false;
                        upload_theme(&bytes, |v| state.lock().unwrap().progress = v)?;
                        save(&root.join(STAMP), hash.as_bytes())?;
                    }
                    ready = true;
                    mapping = new;
                    {
                        let mut st = state.lock().unwrap();
                        st.active = name.clone();
                        st.pending = false;
                        st.progress = 100;
                    }

                    save(
                        &root.join(APP),
                        &serde_json::to_vec(
                            &json!({"activeTheme":name,"mapping":read_json(&dir.join("mapping.json"))?,"revision":revision(&dir)?}),
                        )?,
                    )?;
                    Ok(())
                })();
                let mut st = state.lock().unwrap();
                previous = Instant::now();
                st.busy = false;
                st.notice = match result {
                    Ok(()) => "Тема применена".into(),
                    Err(e) => format!("Ошибка темы: {e:#}"),
                };
            }
            _ => {}
        }
        let interval = previous.elapsed().as_secs_f64();
        previous = Instant::now();
        max_interval = max_interval.max(interval);
        if interval > 5.0 {
            gaps += 1;
        }
        if interval > 15.0 {
            device = None;
        }
        sensors.fps_requested = mapping.frame_sources();
        let sample = sensors.sample();
        if !ready {
            let mut st = state.lock().unwrap();
            st.values = sample["Values"].clone();
            st.brightness = 0;
            delay = Duration::from_secs(2);
            continue;
        }
        let result = (|| -> Result<()> {
            let report = mapping.encode(&sample["Values"])?;
            let light = level(root, last).or_else(|e| last.context(e))?;
            hid::vendor_guard()?;
            if device.is_none() {
                device = Some(hid::Hid::open(true)?)
            }
            let d = device.as_mut().unwrap();
            d.write(
                &protocol::clock(hid::local(), light)?,
                Duration::from_millis(1500),
            )?;
            last = Some(light);
            protocol::write_metrics(d, &report, cycle)?;
            Ok(())
        })();
        let mut st = state.lock().unwrap();
        st.uptime = started.elapsed().as_secs();
        if sample["Errors"].as_array().is_some_and(|a| !a.is_empty()) {
            st.sensor_faults += 1;
        }
        st.values = sample["Values"].clone();
        st.brightness = last.unwrap_or(0);
        match result {
            Ok(()) => {
                cycle = cycle.wrapping_add(1);
                st.packets += 1;
                st.last_ok = hid::utc();
                if failures > 0 {
                    st.recovered += 1;
                    let _ = diagnostics::log(root, "Связь восстановлена");
                }
                if st.notice == "Повторное открытие USB…" {
                    st.notice = "Связь с дисплеем установлена".into();
                }
                st.error.clear();
                failures = 0;
            }
            Err(e) => {
                device = None;
                st.error = format!("{e:#}");
                st.retries += 1;
                if failures == 0 {
                    let _ = diagnostics::log(root, &st.error);
                }
                st.last_failure = format!("{} · {}", hid::utc(), st.error);
                failures = (failures + 1).min(6);
            }
        }
        if st.notice.is_empty() || st.notice.starts_with("Датчики: ") {
            st.notice = sample["Errors"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .map(|err| format!("Датчики: {err}"))
                .unwrap_or_default();
        }
        delay = Duration::from_secs(if failures == 0 {
            2
        } else {
            5 * failures as u64
        });
        if logged.elapsed().as_secs() >= 60 || st.packets == 1 || failures == 1 {
            logged = Instant::now();
            usage.measure();
            st.usage = format!(
                "Private {:.1} МиБ   ·   CPU {:.2}% ядра   ·   Дескрипторы {}",
                usage.private, usage.cpu, usage.handles
            );
            let stats = json!({"private_mib":usage.private,"cpu_core_percent":usage.cpu,"handles":usage.handles,"io_write_bytes":usage.writes,"gaps_over_5s":gaps,"max_interval_s":max_interval,"brightness":st.brightness,"pid":std::process::id(),"utc":hid::utc(),"uptime_seconds":st.uptime,"updates":st.packets,"failed_updates":st.retries,"recoveries":st.recovered,"sensor_fault_cycles":st.sensor_faults,"last_success":st.last_ok,"last_failure":st.last_failure});
            if st.uptime >= 600 && long_sample.elapsed().as_secs() >= 600 {
                long_sample = Instant::now();
                let path = root.join("Stability.json");
                let mut records = read_json(&path)
                    .ok()
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                records.push(stats.clone());
                if records.len() > 450 {
                    records.drain(0..records.len() - 450);
                }
                let _ = save(&path, &serde_json::to_vec(&records).unwrap());
            }
            if st.uptime >= 60 {
                let _ = diagnostics::log(
                    root,
                    &format!(
                        "{} · OK {} · ошибки {} · паузы {} · яркость {}%",
                        st.usage, st.packets, st.retries, gaps, st.brightness
                    ),
                );
            }
            let _ = save(
                &root.join("SessionStats.json"),
                stats.to_string().as_bytes(),
            );
        }
        if (st.packets <= 3 || st.packets % 30 == 0) && failures == 0 {
            let _ = save(
                &root.join("MiniDisplay2.health"),
                format!("{} {} {}", std::process::id(), st.packets, hid::utc()).as_bytes(),
            );
        }
    }
    Ok(())
}
fn launch() -> Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    let demo = args.get(1).is_some_and(|s| s == "--demo");
    let root = if demo {
        PathBuf::from(args.get(2).context("demo root")?)
    } else {
        std::env::current_exe()?.parent().unwrap().to_owned()
    };
    window::repair(&root)?;
    let mut themes = vec![];
    for item in fs::read_dir(root.join("Themes"))? {
        let d = item?.path();
        if d.join("mapping.json").is_file()
            && (d.join("theme.dat").is_file() || d.join("img.candidate.dat").is_file())
        {
            themes.push(d.file_name().unwrap().to_string_lossy().to_string());
        }
    }
    themes.sort();
    ensure!(!themes.is_empty(), "Библиотека тем пуста");
    let saved = read_json(&root.join(APP)).unwrap_or_default();
    let active = themes
        .iter()
        .find(|n| {
            saved["activeTheme"] == n.as_str()
                && (saved["revision"].is_string()
                    || package(&root.join("Themes").join(n))
                        .is_ok_and(|(_, h)| installed(&root, &h)))
        })
        .or_else(|| {
            themes.iter().find(|n| {
                package(&root.join("Themes").join(n)).is_ok_and(|(_, h)| installed(&root, &h))
            })
        })
        .or_else(|| themes.iter().find(|n| saved["activeTheme"] == n.as_str()))
        .unwrap_or(&themes[0])
        .clone();
    let mut initial = State {
        active,
        ..Default::default()
    };
    if saved["activeTheme"] == initial.active
        && saved["revision"].as_str().is_some_and(|r| {
            revision(&root.join("Themes").join(&initial.active)).is_ok_and(|v| v != r)
        })
    {
        initial.pending = true;
        initial.notice = "Есть изменения. Нажмите «Применить».".into();
    } else if !demo
        && !package(&root.join("Themes").join(&initial.active))
            .is_ok_and(|(_, h)| installed(&root, &h))
    {
        initial.notice = "Выберите тему и нажмите «Применить» для загрузки на дисплей.".into();
    }
    if demo {
        initial.values = json!({"cpu.load_percent":36,"gpu.load_percent":74,"ram.load_percent":58,"ram.used_gib":37,"gpu.memory_used_gib":2.4,"cpu.power_w":62,"gpu.power_w":150,"cpu.fan_rpm":720,"weather.temperature_c":-2,"weather.humidity_percent":98,"cpu.temperature_c":47,"gpu.temperature_c":62,"system_disk.temperature_c":52,"system_volume.used_percent":65,"network.download_mbps":18.4,"network.upload_mbps":1.2});
        initial.notice = "Демонстрация".into()
    }
    if !demo && !saved["revision"].is_string() && initial.notice.is_empty() {
        let dir = root.join("Themes").join(&initial.active);
        if let (Ok(rev), Ok(mapping)) = (revision(&dir), read_json(&dir.join("mapping.json"))) {
            let mut cfg = if saved.is_object() {
                saved.clone()
            } else {
                json!({})
            };
            cfg["activeTheme"] = json!(initial.active);
            cfg["mapping"] = mapping;
            cfg["revision"] = json!(rev);
            save(&root.join(APP), &serde_json::to_vec(&cfg)?)?;
        }
    }
    let state = Arc::new(Mutex::new(initial));
    let (tx, rx) = mpsc::channel();
    let background = if demo {
        None
    } else {
        let root = root.clone();
        let state = state.clone();
        Some(thread::spawn(move || {
            if let Err(e) = worker(&root, rx, state.clone()) {
                state.lock().unwrap().error = format!("{e:#}")
            }
        }))
    };
    let result = window::run(
        root,
        themes,
        state,
        tx.clone(),
        args.iter().any(|a| a == "--minimized"),
        demo,
    );
    let _ = tx.send(Command::Exit);
    if let Some(t) = background {
        let _ = t.join();
    }
    result
}
fn main() {
    if window::activate_existing() {
        return;
    }
    if let Err(e) = launch() {
        window::alert(&format!("{e:#}"))
    }
}
