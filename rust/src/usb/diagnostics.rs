use super::*;
use windows_sys::Win32::System::{ProcessStatus::*, Threading::*};
#[derive(Default)]
pub(super) struct Runtime {
    last: Option<(Instant, u64)>,
    pub cpu: f64,
    pub private: f64,
    pub handles: u32,
    pub writes: u64,
}
impl Runtime {
    pub fn measure(&mut self) {
        unsafe {
            let h = GetCurrentProcess();
            let mut mem: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            let size = std::mem::size_of_val(&mem) as u32;
            if GetProcessMemoryInfo(
                h,
                (&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                size,
            ) != 0
            {
                self.private = mem.PrivateUsage as f64 / 1048576.;
            }
            GetProcessHandleCount(h, &mut self.handles);
            let mut io = std::mem::zeroed();
            if GetProcessIoCounters(h, &mut io) != 0 {
                self.writes = io.WriteTransferCount;
            }
            let mut t = [std::mem::zeroed(); 4];
            if GetProcessTimes(h, &mut t[0], &mut t[1], &mut t[2], &mut t[3]) != 0 {
                let ticks = t[2..]
                    .iter()
                    .map(|f| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64)
                    .sum::<u64>();
                let now = Instant::now();
                if let Some((then, old)) = self.last.replace((now, ticks)) {
                    self.cpu = ticks.saturating_sub(old) as f64
                        / 100000.
                        / (now - then).as_secs_f64().max(0.001);
                }
            }
        }
    }
}
pub fn log(root: &Path, msg: &str) -> Result<()> {
    use std::io::Write;
    let file = root.join("MiniDisplay2.log");
    if file.metadata().is_ok_and(|m| m.len() >= 256 * 1024) {
        fs::rename(&file, root.join("MiniDisplay2.previous.log"))?;
    }
    writeln!(
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)?,
        "{} {}",
        hid::utc(),
        msg.chars()
            .take(400)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
    )?;
    Ok(())
}
#[test]
fn runtime_read() {
    let mut r = Runtime::default();
    r.measure();
    assert!(r.private > 0. && r.handles > 0);
}
