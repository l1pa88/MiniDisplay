mod hardware;
mod sensors;
mod weather;
use sensors::Sensors;
mod hid;
mod protocol;
use anyhow::{Context, Result, ensure};
use protocol::{Display, Map, Transport};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::Path,
    thread,
    time::{Duration, Instant},
};

include!("shared.rs");
fn serve(root: &Path, map: Map, preview: bool) -> Result<()> {
    let stop = root.join("sender.stop");
    let started = Instant::now();
    let mut device = None;
    let mut sensors = None;
    let mut last = None;
    let mut sent = 0u64;
    let mut failures = 0u32;
    let running = || !stop.exists() && (!preview || started.elapsed() < Duration::from_secs(30));
    while running() {
        let mut sample = Value::Null;
        let result = (|| -> Result<()> {
            if sensors.is_none() {
                let mut s = Sensors::start(root)?;
                s.enable_weather();
                sensors = Some(s)
            }
            sensors.as_mut().unwrap().fps_requested = map.frame_sources();
            sample = sensors.as_mut().unwrap().sample();
            let report = map.encode(&sample["Values"])?;
            let brightness = match level(root, last) {
                Ok(v) => v,
                Err(e) => last.context(e)?,
            };
            if device.is_none() {
                device = Some(hid::Hid::open(true)?)
            }
            let d = device.as_mut().unwrap();
            if !running() {
                return Ok(());
            }
            hid::vendor_guard()?;
            let timeout = Duration::from_millis(1500);
            d.write(&protocol::clock(hid::local(), brightness)?, timeout)?;
            last = Some(brightness);
            protocol::write_metrics(d, &report, sent)?;
            sent += 1;
            Ok(())
        })();
        if !running() {
            break;
        }
        let error = result.err().map(|e| format!("{e:#}"));
        if error.is_some() {
            device = None;
            failures = failures.saturating_add(1)
        } else {
            failures = 0
        }
        let status = json!({"utc":hid::utc(),"packets":sent,"consecutiveFailures":failures,"sample":sample,"error":error,"brightness":last});
        if preview {
            println!("{status}")
        } else {
            let tmp = root.join("sender-status.json.tmp");
            fs::write(&tmp, serde_json::to_vec(&status)?)?;
            fs::rename(tmp, root.join("sender-status.json"))?;
        }
        for _ in 0..if failures == 0 {
            10
        } else {
            25 * failures.min(6)
        } {
            if !running() {
                break;
            }
            thread::sleep(Duration::from_millis(200));
        }
    }
    ensure!(!preview || sent > 0, "no preview packets");
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--sample"] {
        let exe = std::env::current_exe()?;
        let mut sensors = Sensors::start(exe.parent().unwrap())?;
        sensors.fps_requested = 1;
        sensors.sample();
        thread::sleep(Duration::from_secs(4));
        println!("{}", sensors.sample());
        return Ok(());
    }
    if args == ["--probe"] {
        hid::Hid::open(false)?;
        println!("0483:0065 serial 2022100600 FF00:01 input/output 65 OK");
        return Ok(());
    }
    if args == ["--check-owner"] {
        let _guard = hid::lock()?;
        println!("available");
        return Ok(());
    }
    ensure!(
        args.len() == 3,
        "--probe | --check-owner | --plan|--upload|--serve|--preview FILE SHA256"
    );
    let mode = args[0].as_str();
    let mut data = vec![];
    fs::File::open(&args[1])?
        .take(16777217)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() <= 16777216
            && format!("{:x}", Sha256::digest(&data)).eq_ignore_ascii_case(&args[2]),
        "invalid size or SHA256"
    );
    if matches!(mode, "--plan" | "--upload") {
        validate_theme(&data)?;
        println!("{} bytes, {} blocks", data.len(), data.len().div_ceil(1024));
        if mode == "--plan" {
            return Ok(());
        }
        let _guard = hid::lock()?;
        upload_theme(&data, |_| {})?;
        println!("theme acknowledged, display available");
        return Ok(());
    }
    ensure!(matches!(mode, "--serve" | "--preview"), "unknown mode");
    let map = Map::parse(trimmed(&data))?;
    let _guard = hid::lock()?;
    let exe = std::env::current_exe()?;
    serve(exe.parent().unwrap(), map, mode == "--preview")
}
