fn trimmed(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes)
}
fn level(root: &Path, last: Option<u8>) -> Result<u8> {
    let bytes = fs::read(root.join("MiniDisplayMonitor.settings.json"))?;
    let mut settings: Value = serde_json::from_slice(trimmed(&bytes))?;
    let d: Display = serde_json::from_value(settings["Display"].take())?;
    Ok(d.level(hid::idle(), last))
}
fn connect() -> Result<hid::Hid> {
    let start = Instant::now();
    loop {
        match hid::Hid::open(true) {
            Ok(device) => return Ok(device),
            Err(e) if start.elapsed() >= Duration::from_secs(20) => return Err(e),
            _ => thread::sleep(Duration::from_millis(500)),
        }
    }
}

fn validate_theme(data: &[u8]) -> Result<()> {
    ensure!(
        (4096..=16777216).contains(&data.len())
            && data.starts_with(&[150, 0, 0, 0])
            && data[64..4096]
                .chunks_exact(64)
                .any(|r| r[0] == 129 && r[7..11] == [1, 224, 1, 64]),
        "invalid theme"
    );
    Ok(())
}
fn upload_theme(data: &[u8], progress: impl FnMut(u8)) -> Result<()> {
    let mut device = connect()?;
    hid::vendor_guard()?;
    protocol::upload(&mut device, data, progress)?;
    drop(device);
    thread::sleep(Duration::from_millis(2500));
    connect().context("theme acknowledged, USB did not return")?;
    Ok(())
}
