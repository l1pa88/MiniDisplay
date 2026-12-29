use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};
pub type Report = [u8; 65];

#[derive(Deserialize)]
pub struct Binding {
    tag: u8,
    #[serde(default)]
    signed: bool,
    #[serde(default)]
    gauge: bool,
    #[serde(default)]
    arc_start: Option<u8>,
    levels: Option<u8>,
    plot: Option<[u8; 3]>,
    format: Option<[u8; 2]>,
    source: Option<String>,
}
pub struct Map(Vec<Binding>);
impl Map {
    pub fn frame_sources(&self) -> u8 {
        self.0
            .iter()
            .filter_map(|b| b.source.as_deref())
            .fold(0, |mask, s| {
                if s.starts_with("fps.") {
                    mask | 1
                } else if let Some(n) = s
                    .strip_prefix("custom")
                    .and_then(|k| k.split('.').next()?.parse::<u8>().ok())
                    .filter(|n| (1..=6).contains(n))
                {
                    mask | (1 << n)
                } else {
                    mask
                }
            })
    }
    pub fn parse(data: &[u8]) -> Result<Self> {
        let v: Value = serde_json::from_slice(data)?;
        let metrics = v["metrics"].as_object().context("missing metrics")?;
        ensure!(metrics.len() <= 63, "invalid metric count");
        let mut tags = BTreeSet::new();
        let mut list = vec![];
        for (name, item) in metrics {
            let mut b: Binding = serde_json::from_value(item.clone())?;
            ensure!(tags.insert(b.tag), "duplicate tag {}", b.tag);
            if b.source.as_deref().is_none_or(str::is_empty) {
                b.source = Some(name.clone())
            }
            ensure!(
                !b.gauge || b.source.as_deref().is_some_and(|s| s.ends_with("_percent")),
                "gauge needs percent"
            );
            ensure!(
                b.arc_start.is_none_or(|v| b.gauge && v < 100),
                "invalid gauge segment"
            );
            if let Some([mode, bank, idx]) = b.plot {
                ensure!(
                    matches!(
                        (mode, bank, idx),
                        (7 | 8, 0..=8, 1..=4)
                            | (6, 0..=5, 1..=4)
                            | (5, 0..=1, 1..=10)
                            | (1, 0..=2, 1..=9)
                            | (2, 0..=2, 1)
                            | (3, 0, 0..=4)
                            | (4, 0..=2, 0..=1)
                    ),
                    "invalid plot"
                );
            }
            list.push(b);
        }
        Ok(Self(list))
    }
    pub fn encode(&self, values: &Value) -> Result<Vec<Report>> {
        if self.0.is_empty() {
            return Ok(vec![]);
        }
        let mut packets = Vec::new();
        let mut r = [0; 65];
        r[1] = 2;
        for b in &self.0 {
            let key = b.source.as_deref().unwrap();
            let base = key
                .strip_suffix(".whole")
                .or_else(|| key.strip_suffix(".tenths"))
                .unwrap_or(key);
            let raw = &values[base];
            if raw.is_null() {
                continue;
            }
            let n = raw.as_f64().with_context(|| format!("invalid {key}"))?;
            ensure!(n >= 0.0 || b.signed, "negative {key}");
            let scaled = (n * 10.0 + 1e-8).floor();
            let value = if let Some(spec) = b.plot {
                let at = spec[2] as usize;
                let history = values["_history"][base].as_array();
                let past = |lag: usize| {
                    history
                        .and_then(|v| v.get(lag).or_else(|| v.last()))
                        .and_then(Value::as_f64)
                        .unwrap_or(n)
                };
                let (c, o) = if matches!(spec[0], 1 | 5) {
                    (past(at.saturating_sub(1)), past(at))
                } else {
                    (n, n)
                };
                if matches!(spec[0], 6 | 7 | 8) {
                    theme_inspector::gauges::smooth(spec, past) as f64
                } else {
                    theme_inspector::gauges::digit(spec, c, o) as f64
                }
            } else if let Some(fmt) = b.format {
                theme_inspector::samples::formatted(n, fmt)
            } else if b.gauge {
                theme_inspector::arc_level(n as i32, b.arc_start, b.levels.unwrap_or(100)) as f64
            } else if key.ends_with(".whole") {
                (scaled / 10.).floor()
            } else if key.ends_with(".tenths") {
                scaled % 10.
            } else {
                n.trunc()
            };
            ensure!((-32768.0..=32767.0).contains(&value), "overflow {key}");
            if r[2] == 20 {
                packets.push(r);
                r = [0; 65];
                r[1] = 2;
            }
            let i = 3 + 3 * r[2] as usize;
            r[i] = b.tag;
            r[i + 1..i + 3].copy_from_slice(&(value as i16).to_be_bytes());
            r[2] += 1;
        }
        ensure!(r[2] > 0, "no mapped readings");
        packets.push(r);
        Ok(packets)
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Display {
    brightness: i32,
    dim_brightness: i32,
    dim_after_seconds: f64,
    fade_seconds: f64,
}
impl Display {
    pub fn level(&self, idle: Option<f64>, last: Option<u8>) -> u8 {
        let full = self.brightness.clamp(1, 100);
        let dim = self.dim_brightness.clamp(1, full);
        let after = self.dim_after_seconds;
        let fade = self.fade_seconds;
        if fade < 0. || after < 0. {
            return full as u8;
        }
        let Some(seconds) = idle else {
            return last.unwrap_or(full as u8);
        };
        let progress = if seconds < after {
            0.
        } else if fade == 0. {
            1.
        } else {
            ((seconds - after) / fade).min(1.)
        };
        (full as f64 - (full - dim) as f64 * progress).round_ties_even() as u8
    }
}
pub fn clock(t: [u16; 7], brightness: u8) -> Result<Report> {
    let [year, month, day, h, m, s, dow] = t;
    ensure!(
        (2000..=2099).contains(&year) && (1..=100).contains(&brightness),
        "invalid clock or brightness"
    );
    let mut r = [0; 65];
    r[1..12].copy_from_slice(&[
        3,
        1,
        21,
        (year - 2000) as u8,
        month as u8,
        day as u8,
        h as u8,
        m as u8,
        s as u8,
        if dow == 0 { 7 } else { dow as u8 },
        brightness,
    ]);
    Ok(r)
}
fn crc(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            }
        }
    }
    crc
}
fn frame(n: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![if data.len() == 128 { 1 } else { 2 }, n, !n];
    out.extend(data);
    out.extend(crc(data).to_be_bytes());
    out
}
// Completion of an HID write does not confirm that the panel finished drawing.
// Spread successive reports out and rotate which one goes first on each refresh.
pub fn write_metrics(device: &mut dyn Transport, reports: &[Report], cycle: u64) -> Result<()> {
    // A background-only theme needs only the independent clock/brightness report.
    for i in 0..reports.len() {
        if reports.len() > 1 {
            std::thread::sleep(Duration::from_millis(100));
        }
        let index = (cycle as usize + i) % reports.len();
        device.write(&reports[index], Duration::from_millis(1500))?;
    }
    Ok(())
}
pub trait Transport {
    fn write(&mut self, report: &Report, timeout: Duration) -> Result<()>;
    fn read(&mut self, timeout: Duration) -> Result<Report>;
    fn reset_delay(&self) {
        std::thread::sleep(Duration::from_millis(2500))
    }
}
struct Transfer<'a> {
    device: &'a mut dyn Transport,
    end: Instant,
}
impl Transfer<'_> {
    fn send(&mut self, data: &[u8]) -> Result<()> {
        for chunk in data.chunks(64) {
            let mut report = [0; 65];
            report[1..1 + chunk.len()].copy_from_slice(chunk);
            let left = self
                .end
                .checked_duration_since(Instant::now())
                .context("upload timeout")?;
            self.device
                .write(&report, left.min(Duration::from_millis(1500)))?;
        }
        Ok(())
    }
    fn ack(&mut self) -> Result<bool> {
        let until = self.end.min(Instant::now() + Duration::from_secs(3));
        loop {
            let left = until
                .checked_duration_since(Instant::now())
                .context("ACK timeout")?;
            let r = self.device.read(left)?;
            ensure!(r[0] == 0, "invalid report id");
            match r[1] {
                6 => return Ok(true),
                21 => return Ok(false),
                _ => (),
            }
        }
    }
    fn block(&mut self, n: u8, data: &[u8]) -> Result<()> {
        let bytes = frame(n, data);
        for _ in 0..3 {
            self.send(&bytes)?;
            if self.ack()? {
                return Ok(());
            }
        }
        bail!("three NAKs for block {n}")
    }
}
pub fn upload(device: &mut dyn Transport, data: &[u8], mut progress: impl FnMut(u8)) -> Result<()> {
    let mut tx = Transfer {
        device,
        end: Instant::now() + Duration::from_secs(90),
    };
    tx.send(b"\x01reset")?;
    tx.device.reset_delay();
    tx.send(b"ymodem")?;
    ensure!(tx.ack()?, "loader rejected entry");
    let mut header = [0; 128];
    let name = format!("img.dat\0{}\0", data.len());
    header[..name.len()].copy_from_slice(name.as_bytes());
    tx.block(0, &header).context("header")?;
    for (i, chunk) in data.chunks(1024).enumerate() {
        let mut block = [26; 1024];
        block[..chunk.len()].copy_from_slice(chunk);
        tx.block((i + 1) as u8, &block)
            .with_context(|| format!("data block {}", i + 1))?;
        progress((((i + 1) * 1024).min(data.len()) * 99 / data.len()) as u8);
    }
    tx.send(&[4])?;
    ensure!(tx.ack()?, "EOT rejected");
    tx.block(0, &[0; 128]).context("end of batch")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    #[derive(Default)]
    struct Mock {
        out: Vec<Report>,
        responses: std::collections::VecDeque<u8>,
    }
    impl Transport for Mock {
        fn write(&mut self, r: &Report, _: Duration) -> Result<()> {
            self.out.push(*r);
            Ok(())
        }
        fn read(&mut self, _: Duration) -> Result<Report> {
            let mut r = [0; 65];
            r[1] = self.responses.pop_front().unwrap_or(6);
            Ok(r)
        }
        fn reset_delay(&self) {}
    }
    #[test]
    fn progress_reports_acked_blocks() -> Result<()> {
        let mut values = vec![];
        upload(&mut Mock::default(), &[0; 2050], |v| values.push(v))?;
        assert_eq!(values, [49, 98, 99]);
        Ok(())
    }
    #[test]
    fn captured_upload() -> Result<()> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/theme-backup/host-img.dat");
        if !path.exists() {
            eprintln!("capture fixture unavailable");
            return Ok(());
        }
        let mut mock = Mock::default();
        upload(&mut mock, &std::fs::read(path)?, |_| {})?;
        // USBPcap 20261102-212055, OUT endpoint 2, reset through final empty header.
        assert_eq!(mock.out.len(), 8492);
        let mut hash = Sha256::new();
        for r in mock.out {
            assert_eq!(r[0], 0);
            hash.update(&r[1..])
        }
        assert_eq!(
            format!("{:x}", hash.finalize()),
            "84565cef3f0156e14b110e5113d03f7c71017f15e455d9a0242f54ed4cd22195"
        );
        Ok(())
    }
    #[test]
    fn bounded_retries() {
        let mut mock = Mock {
            responses: [67, 6, 21, 21, 21].into(),
            ..Default::default()
        };
        assert!(upload(&mut mock, b"data", |_| {}).is_err());
        assert_eq!(mock.out.len(), 11);
        assert_eq!(mock.out[2..5], mock.out[8..11]);
    }
    #[test]
    fn rotating_refresh() -> Result<()> {
        let mut mock = Mock::default();
        let reports = [[1; 65], [2; 65], [3; 65]];
        for cycle in 0..3 {
            write_metrics(&mut mock, &reports, cycle)?;
        }
        assert_eq!(
            mock.out.iter().map(|p| p[0]).collect::<Vec<_>>(),
            [1, 2, 3, 2, 3, 1, 3, 1, 2]
        );
        Ok(())
    }
    #[test]
    fn split_reports() -> Result<()> {
        let mut m = serde_json::json!({"metrics":{}});
        for t in 1..=63 {
            m["metrics"][t.to_string()] = serde_json::json!({"source":"v","tag":t});
        }
        let packets = Map::parse(&serde_json::to_vec(&m)?)?.encode(&serde_json::json!({"v":77}))?;
        assert_eq!(
            packets.iter().map(|p| p[2]).collect::<Vec<_>>(),
            [20, 20, 20, 3]
        );
        for (i, p) in packets.iter().enumerate() {
            assert_eq!(p[1], 2);
            for j in 0..p[2] as usize {
                assert_eq!(&p[3 + j * 3..6 + j * 3], &[(20 * i + j + 1) as u8, 0, 77]);
            }
        }
        Ok(())
    }
    #[test]
    fn runtime_and_fade() -> Result<()> {
        let m=Map::parse(br#"{"metrics":{"a":{"tag":1,"signed":true},"b.whole":{"tag":2},"b.tenths":{"tag":3}}}"#)?;
        let r = m.encode(&serde_json::json!({"a":-2,"b":42.9}))?;
        assert_eq!(&r[0][..12], &[0, 2, 3, 1, 255, 254, 2, 0, 42, 3, 0, 9]);
        assert!(m.encode(&serde_json::json!({"a":32768})).is_err());
        let d = Display {
            brightness: 100,
            dim_brightness: 1,
            dim_after_seconds: 600.,
            fade_seconds: 20.,
        };
        assert_eq!(d.level(Some(610.), None), 50);
        assert_eq!(d.level(Some(621.), None), 1);
        assert_eq!(d.level(None, Some(1)), 1);
        assert_eq!(d.level(Some(0.), Some(1)), 100);
        assert_eq!(
            &clock([2026, 12, 27, 23, 12, 7, 0], 1)?[..12],
            &[0, 3, 1, 21, 26, 12, 27, 23, 12, 7, 7, 1]
        );
        Ok(())
    }
}
