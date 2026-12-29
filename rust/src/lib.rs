pub mod compiler;
pub mod gauges;
/// One digit selects one of ten bitmap masks, including empty and full.
pub fn gauge_index(percent: i32) -> i32 {
    match percent {
        ..=0 => 0,
        100.. => 9,
        v => ((v * 9 + 50) / 100).clamp(1, 8),
    }
}
pub fn arc_level(percent: i32, start: Option<u8>, levels: u8) -> i32 {
    start.map_or_else(
        || gauge_index(percent),
        |s| {
            let max = i32::from(levels.clamp(9, 100));
            let n = match percent {
                ..=0 => 0,
                100.. => max,
                p => ((p * max + 50) / 100).clamp(1, max - 1),
            };
            (n - i32::from(s)).clamp(0, 9)
        },
    )
}
pub mod display;
pub mod samples;
use anyhow::{Context, Result, bail, ensure};
use display::*;
use samples::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

fn load(path: &Path, limit: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= limit, "file too large");
    Ok(data)
}
type Snapshot = BTreeMap<u8, i16>;
pub struct Photo {
    pub tags: Snapshot,
    pub date: String,
    pub time: String,
}
impl Photo {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut value: Value = serde_json::from_slice(bytes)?;
        let date = value["date"].as_str().unwrap_or_default().to_owned();
        let time = value["time"].as_str().unwrap_or_default().to_owned();
        let tags = if value.get("tags").is_some() {
            value["tags"].take()
        } else {
            value
        };
        Ok(Self {
            tags: serde_json::from_value(tags)?,
            date,
            time,
        })
    }
}
pub fn inspect(dir: &Path, out: &Path, snapshot: Option<&Photo>) -> Result<usize> {
    let path = ["theme.dat", "img.candidate.dat"]
        .map(|n| dir.join(n))
        .into_iter()
        .find(|p| p.is_file())
        .context("no theme binary")?;
    let b = load(&path, 64 * 1024 * 1024)?;
    let map = load(&dir.join("mapping.json"), 1024 * 1024)?;
    let map: Value = serde_json::from_slice(map.strip_prefix(&[239, 187, 191]).unwrap_or(&map))?;
    let mut cases = CASES.to_vec();
    if snapshot.is_some() {
        cases.push("snapshot")
    }
    let Rendered {
        screens,
        widgets,
        warnings,
    } = render(&b, &map, snapshot, &cases)?;
    fs::create_dir_all(out)?;
    for (case, s) in cases.iter().zip(screens) {
        s.save(&out.join(format!("{case}.png")))?
    }
    fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(
            &json!({"file":path.file_name().unwrap().to_string_lossy(),"scenarios":cases,"widgets":widgets,"warnings":warnings}),
        )?,
    )?;
    Ok(warnings.len())
}
pub struct Rendered {
    pub screens: Vec<Screen>,
    pub widgets: Vec<Value>,
    pub warnings: BTreeSet<String>,
}
pub fn render(b: &[u8], map: &Value, snapshot: Option<&Photo>, cases: &[&str]) -> Result<Rendered> {
    render_at(b, map, snapshot, cases, 0)
}
pub fn render_at(
    b: &[u8],
    map: &Value,
    snapshot: Option<&Photo>,
    cases: &[&str],
    elapsed_ms: u64,
) -> Result<Rendered> {
    let metrics = map["metrics"].as_object().context("missing metrics")?;
    ensure!(metrics.len() <= 63, "more than 63 bindings");
    let mut tags = BTreeMap::new();
    for (key, binding) in metrics {
        let tag = u8::try_from(binding["tag"].as_u64().context("invalid tag")?)?;
        ensure!(
            tags.insert(tag, binding["source"].as_str().unwrap_or(key))
                .is_none(),
            "duplicate tag {tag}"
        );
    }
    let mut records = vec![];
    let mut warnings = BTreeSet::new();
    let mut offsets = BTreeSet::from([b.len()]);
    let mut used = BTreeSet::new();
    let table = b.get(64..4096).context("truncated table")?;
    for (index, raw) in table.chunks_exact(64).enumerate() {
        if raw[0] == 0 {
            continue;
        }
        if !matches!(raw[0], 0x81 | 0x84 | 0x8e | 0x92 | 0x93 | 0x94 | 0x8b) {
            warnings.insert(format!(
                "slot {} unsupported type {:02x}",
                index + 1,
                raw[0]
            ));
            continue;
        }
        let r = Record::parse(raw).with_context(|| format!("slot {}", index + 1))?;
        if r.asset() != 0 {
            ensure!(
                (4096..b.len()).contains(&r.asset()),
                "slot {} invalid asset",
                index + 1
            );
            offsets.insert(r.asset());
        }
        if raw[0] == 0x92 || raw[0] == 0x8b {
            used.insert(raw[2]);
        }
        if raw[0] == 0x84
            && r.w == W
            && r.h == H
            && r.x == 0
            && r.y == 0
            && (index != 1 || table[0] != 0x81)
        {
            warnings.insert("unexpected full-screen image order".to_string());
        }
        records.push(r);
    }
    ensure!(records.iter().any(|r| r.raw[0] == 0x81), "no root");
    for tag in tags.keys().filter(|t| !used.contains(*t)) {
        warnings.insert(format!("unused mapping {tag}"));
    }

    if let Some(values) = snapshot {
        ensure!(
            values.tags.keys().all(|t| tags.contains_key(t)),
            "snapshot contains unknown tags"
        );
    }
    let mut screens: Vec<_> = cases.iter().map(|_| Screen::new()).collect();
    let mut boxes = Vec::<(&Record, String)>::new();
    let mut widgets = vec![];
    for r in &records {
        let raw = r.raw;
        let tag = raw[2];
        let source = tags.get(&tag).copied();
        let label = format!(
            "#{} {:02x} {} @{},{}",
            raw[1],
            raw[0],
            if matches!(raw[0], 0x92 | 0x8b) {
                format!("tag={tag} {}", source.unwrap_or("unmapped"))
            } else {
                String::new()
            },
            r.x,
            r.y
        );
        let offset = r.asset();
        let data = if offset == 0 {
            &[][..]
        } else {
            &b[offset..*offsets.range(offset + 1..).next().context("asset end")?]
        };
        widgets.push(
            json!({"label":label,"width":r.w,"height":r.h,"offset":offset,"bytes":data.len()}),
        );
        let mut notes = Vec::new();
        if r.x + r.w > W || r.y + r.h > H {
            notes.push("outside canvas".into())
        }
        if matches!(raw[0], 0x92 | 0x93 | 0x8e | 0x8b) {
            for (other, id) in &boxes {
                if r.x < other.x + other.w
                    && other.x < r.x + r.w
                    && r.y < other.y + other.h
                    && other.y < r.y + r.h
                {
                    notes.push(format!("box overlaps {id}"))
                }
            }
            boxes.push((r, label.clone()));
        }
        let mut render = || -> Result<()> {
            match raw[0] {
                0x94 => notes.push("startup animation skipped".into()),
                0x81 | 0x84 => {
                    let root = raw[0] == 0x81;
                    let frames = raw[if root { 18 } else { 15 }] as usize;
                    let alpha = raw[if root { 19 } else { 16 }] != 0;

                    if offset == 0 {
                        ensure!(root, "no image data")
                    } else {
                        ensure!(
                            data.len() >= r.w * r.h * (2 + usize::from(alpha)) * frames.max(1),
                            "truncated frames"
                        )
                    }
                    for s in &mut screens {
                        if offset == 0 {
                            for p in s.0.chunks_exact_mut(3) {
                                p.copy_from_slice(&rgb(r.word(12)))
                            }
                        } else {
                            let delay = r.word(if root { 20 } else { 17 }).max(1) as u64;
                            let frame = (elapsed_ms / delay % frames.max(1) as u64) as usize;
                            let start = frame * r.w * r.h * (2 + usize::from(alpha));
                            r.image(s, &data[start..], alpha)?
                        }
                    }
                }
                0x93 => {
                    let mask = data.get(..r.w * r.h).context("short text mask")?;
                    for s in &mut screens {
                        r.mask(s, mask, 0, r.w, rgb(r.word(15)), raw[17]);
                    }
                }
                0x8e => {
                    if data.len() == r.word(19) * r.word(21) {
                        notes.push("packed time preview only, dynamic clock unavailable".into());
                        let stride = r.word(21);
                        ensure!(stride > 0 && stride <= W, "clock stride");
                        for (i, &byte) in data.iter().enumerate() {
                            for j in 0..4 {
                                let x = i % stride * 4 + j;
                                if x < r.w && i / stride < r.h {
                                    for s in &mut screens {
                                        s.pixel(
                                            r.x + x,
                                            r.y + i / stride,
                                            rgb(r.word(12)),
                                            ((byte >> (6 - j * 2)) & 3) * 85,
                                        )
                                    }
                                }
                            }
                        }
                    } else {
                        notes.push("estimated clock layout".into());
                        for (&case, s) in cases.iter().zip(&mut screens) {
                            if case == "snapshot" {
                                if let Some(value) =
                                    snapshot.and_then(|p| photo_clock(&raw[45..], &p.date, &p.time))
                                {
                                    r.text(s, data, &value, &mut notes)?;
                                } else {
                                    notes.push("snapshot missing clock fields".into());
                                }
                                continue;
                            }
                            r.text(s, data, &datetime(&raw[45..], case), &mut notes)?;
                        }
                    }
                }
                0x92 | 0x8b => {
                    let Some(key) = source else {
                        notes.push("missing mapping".into());
                        return Ok(());
                    };
                    if raw[0] == 0x8b && !key.ends_with("_percent") {
                        notes.push("non-percent input for bar".into())
                    }
                    if raw[0] == 0x8b {
                        notes.push("approximate horizontal bar".into());
                    }
                    if raw[0] == 0x92 && raw[14] != 0 {
                        notes.push("device scaling flag, displayed source units assumed".into())
                    }
                    for (&case, s) in cases.iter().zip(&mut screens) {
                        let input = if case == "snapshot" {
                            Ok(snapshot
                                .and_then(|m| m.tags.get(&tag))
                                .copied()
                                .map(i32::from))
                        } else {
                            let m = metrics.values().find(|m| m["tag"] == tag).unwrap();
                            let gauge = metrics
                                .values()
                                .find(|m| m["tag"] == tag && m["gauge"] == true);
                            sample(key, case).map(|v| {
                                v.map(|p| {
                                    if let Ok(spec) =
                                        serde_json::from_value::<[u8; 3]>(m["plot"].clone())
                                    {
                                        let at = spec[2] as usize;
                                        let f = |i: usize| {
                                            if matches!(spec[0], 1 | 5 | 6 | 7 | 8)
                                                && case == "sample"
                                            {
                                                [40., 70., 25., 50., 90., 60., 20., 55., 80., 25.]
                                                    [i % 10]
                                            } else {
                                                p as f64
                                            }
                                        };
                                        if matches!(spec[0], 6 | 7 | 8) {
                                            return gauges::smooth(spec, f);
                                        }
                                        return gauges::digit(spec, f(at.saturating_sub(1)), f(at));
                                    }
                                    if let Ok(fmt) =
                                        serde_json::from_value::<[u8; 2]>(m["format"].clone())
                                    {
                                        return samples::formatted(p as f64, fmt) as i32;
                                    }
                                    gauge.map_or(p, |m| {
                                        arc_level(
                                            p,
                                            m["arc_start"].as_u64().map(|v| v as u8),
                                            m["levels"].as_u64().unwrap_or(100) as u8,
                                        )
                                    })
                                })
                            })
                        };
                        let value = match input {
                            Ok(Some(value)) => value,
                            Ok(None) => continue,
                            Err(err) => {
                                notes.push(err.to_string());
                                continue;
                            }
                        };
                        if value < 0
                            && !metrics
                                .values()
                                .any(|m| m["tag"] == tag && m["signed"] == true)
                        {
                            notes.push("negative sample rejected by unsigned mapping".into());
                            continue;
                        }
                        if raw[0] == 0x92 {
                            r.text(s, data, &value.to_string(), &mut notes)?;
                        } else {
                            for y in 0..r.h {
                                for x in 0..r.w {
                                    let color = if raw[11] == 1
                                        && (x == 0 || y == 0 || x + 1 == r.w || y + 1 == r.h)
                                    {
                                        16
                                    } else if x * 100 < r.w * value.clamp(0, 100) as usize {
                                        14
                                    } else {
                                        12
                                    };
                                    s.pixel(r.x + x, r.y + y, rgb(r.word(color)), 255);
                                }
                            }
                        }
                    }
                }
                _ => bail!("unsupported record"),
            }
            Ok(())
        };

        render().with_context(|| label.clone())?;
        for note in notes {
            warnings.insert(format!("{label}: {note}"));
        }
    }
    Ok(Rendered {
        screens,
        widgets,
        warnings,
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_short_planes_and_outsize_records() {
        let mut raw = [0; 64];
        raw[8] = 2;
        raw[10] = 2;
        let r = Record::parse(&raw).unwrap();
        assert!(r.image(&mut Screen::new(), &[0; 11], true).is_err());
        raw[7] = 255;
        assert!(Record::parse(&raw).is_err());
    }

    #[test]
    fn clock_boundary_cases() {
        assert_eq!(datetime(b"4:5", "zero"), "00:05");
        assert_eq!(datetime(b"4:5", "max"), "23:59");
        assert_eq!(sample("cpu.load_percent", "missing").unwrap(), None);
    }
}
