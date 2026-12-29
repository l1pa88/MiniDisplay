use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
fn rect(r: &[u8]) -> [i32; 4] {
    [3, 5, 7, 9].map(|i| i16::from_be_bytes([r[i], r[i + 1]]) as i32)
}
fn set_rect(r: &mut [u8], mut p: [i32; 4]) {
    p[0] = p[0].clamp(0, 480 - p[2].clamp(1, 480));
    p[1] = p[1].clamp(0, 320 - p[3].clamp(1, 320));
    p[2] = p[2].clamp(1, 480 - p[0]);
    p[3] = p[3].clamp(1, 320 - p[1]);
    for (i, n) in p.into_iter().enumerate() {
        r[3 + i * 2..5 + i * 2].copy_from_slice(&(n as u16).to_be_bytes())
    }
}
// These flags exist only in the editable table. They never reach USB.
pub const RING: usize = 60;
pub const CLEAR: usize = 61;
pub fn ring(r: &[u8]) -> bool {
    r[0] == 0x8b && r[RING] == 1
}
#[path = "plots.rs"]
mod plots;
pub use plots::{digit, smooth};
pub fn styled(r: &[u8]) -> bool {
    r[0] == 0x8b && r[40..42] == *b"MD"
}
pub fn special(r: &[u8]) -> bool {
    r[0] == 0x8b && (styled(r) || ring(r) || r[CLEAR] == 1 || r[63] == 1)
}
pub fn needed(table: &[u8]) -> bool {
    table[64..4096].chunks_exact(64).any(special)
}
pub fn thickness(r: &[u8]) -> i32 {
    let d = rect(r)[2];
    let width = if r[62] == 0 {
        (d * 12 + 50) / 100
    } else {
        r[62] as i32
    };
    width.clamp(
        if r[11] == 1 || r[63] == 1 { 3 } else { 1 },
        (d / 2 - 1).max(3),
    )
}
pub fn masks(r: &[u8], levels: u8) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let [_, _, w, h] = rect(r);
    ensure!(
        (1..=480).contains(&w) && (1..=320).contains(&h),
        "Размер шкалы"
    );
    let n = (w * h) as usize;
    let mut edge = vec![0; n];
    let mut track = vec![0; n];
    let mut steps = vec![0; n];
    let thick = thickness(r) as f32;
    if ring(r) {
        ensure!(w == h && w >= 16, "Нужна квадратная шкала от 16 px");
    }
    for i in 0..n {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let (rim, progress) = if ring(r) {
            let (dx, dy) = ((2 * x + 1 - w) as f32 / 2., (2 * y + 1 - h) as f32 / 2.);
            let inset = w as f32 / 2. - dx.hypot(dy);
            if inset < 0. || inset >= thick {
                continue;
            }
            (inset < 1. || inset >= thick - 1., {
                if !styled(r) {
                    dx.atan2(-dy).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU
                } else {
                    let (start, sweep) = plots::angles(r);
                    let angle = (dx.atan2(-dy).to_degrees() - start).rem_euclid(360.);
                    if angle >= sweep {
                        continue;
                    }
                    angle / sweep
                }
            })
        } else {
            (
                x == 0 || y == 0 || x + 1 == w || y + 1 == h,
                (x as f32 + 0.5) / w as f32,
            )
        };
        let mut progress = progress;
        if styled(r) && r[47] > 1 {
            let count = r[47].min(100) as f32;
            let unit = progress * count;
            let length = if ring(r) {
                (w as f32 - thick) * plots::angles(r).1.to_radians() / 2.
            } else {
                w as f32
            };
            if unit.fract() > 1. - (1.5 * count / length).min(0.35) {
                continue;
            }
            progress = (unit.floor() + 0.5) / count;
        }
        if rim && (r[11] == 1 || r[63] == 1) {
            if r[11] == 1 {
                edge[i] = 255;
            }
            continue;
        }
        if r[CLEAR] == 0 {
            track[i] = 255;
        }
        steps[i] = ((progress * f32::from(levels)) as u8).min(levels - 1) + 1;
    }
    Ok((edge, track, steps))
}
// A single digit selects 0..9 filled slices. Crop each atlas to its own bounding box.
pub fn segment(r: &[u8], steps: &[u8], start: u8) -> Option<([i32; 4], Vec<u8>)> {
    let [x, y, w, h] = rect(r);
    let (mut l, mut t, mut right, mut bottom) = (w, h, 0, 0);
    let range = start + 1..=start + 9;
    for (i, p) in steps.iter().enumerate() {
        if range.contains(p) {
            let (a, b) = (i as i32 % w, i as i32 / w);
            l = l.min(a);
            t = t.min(b);
            right = right.max(a + 1);
            bottom = bottom.max(b + 1);
        }
    }
    if right == 0 {
        return None;
    }
    let sw = right - l;
    let sh = bottom - t;
    let n = (sw * sh) as usize;
    let mut atlas = vec![0; n * 12];
    for j in t..bottom {
        for i in l..right {
            let p = steps[(j * w + i) as usize];
            if range.contains(&p) {
                let idx = ((j - t) * sw + i - l) as usize;
                for digit in (p - start) as usize..=9 {
                    atlas[digit * n + idx] = 255;
                }
            }
        }
    }
    Some(([x + l, y + t, sw, sh], atlas))
}
fn gauge_tag(map: &mut Value, table: &[u8], key: &str, start: u8, levels: u8) -> Result<u8> {
    let metrics = map["metrics"].as_object_mut().context("Нет привязок")?;
    if let Some(item) = metrics
        .values()
        .find(|v| v["source"] == key && v["arc_start"] == start && v["gauge"] == true)
    {
        return Ok(item["tag"].as_u64().context("Тег")? as u8);
    }
    let t = (1u8..=63)
        .find(|v| {
            *v != 21
                && !metrics.contains_key(&format!("gauge_{v}"))
                && !metrics.values().any(|m| m["tag"] == *v)
                && !table[64..4096].chunks_exact(64).any(|r| r[2] == *v)
        })
        .context("Нет свободных тегов для дуг")?;
    metrics.insert(
        format!("gauge_{t}"),
        json!({"source":key,"tag":t,"gauge":true,"arc_start":start,"levels":levels}),
    );
    Ok(t)
}
pub const PROFILE_ROWS: usize = 31;
pub fn resolution(table: &[u8]) -> u8 {
    let mut fixed = 0usize;
    let mut scales = 0usize;
    for r in table[64..4096].chunks_exact(64).filter(|r| r[0] != 0) {
        if styled(r) && r[42] != 0 {
            fixed += plots::cost(r);
        } else if special(r) {
            scales += 1;
            fixed += usize::from(r[11] == 1) + usize::from(r[CLEAR] == 0);
        } else {
            fixed += 1;
        }
    }
    if scales == 0 {
        return 100;
    }
    let chunks = PROFILE_ROWS.saturating_sub(fixed) / scales;
    (chunks * 9).clamp(9, 100) as u8
}
// Lower to normal, firmware-supported label masks and numeric atlases.
pub fn compile(src: &[u8], mapping: &Value) -> Result<(Vec<u8>, Value)> {
    let mut map = mapping.clone();
    let mut out = src.to_vec();
    let table = &src[..4096];
    map["metrics"]
        .as_object_mut()
        .context("Нет привязок")?
        .retain(|_, v| {
            table[64..]
                .chunks_exact(64)
                .any(|r| matches!(r[0], 0x92 | 0x8b) && !special(r) && v["tag"] == r[2])
        });
    let mut ids = [false; 256];
    for r in table[64..].chunks_exact(64) {
        ids[r[1] as usize] = true;
    }
    // The profile is based on the three-ring layout. It is not a firmware maximum.
    let levels = resolution(table);
    let mut at = 64;
    for r in table[64..].chunks_exact(64).filter(|r| r[0] != 0) {
        ensure!(at < 4096, "Темe не хватает места в таблице виджетов");
        if !special(r) {
            out[at..at + 64].copy_from_slice(r);
            at += 64;
            continue;
        }
        let (name, binding) = mapping["metrics"]
            .as_object()
            .context("Нет датчиков")?
            .iter()
            .find(|(_, m)| m["tag"] == r[2])
            .context("Нет датчика шкалы")?;
        let key = binding["source"].as_str().unwrap_or(name);
        ensure!(key.ends_with("_percent"), "Шкале нужен датчик в процентах");
        let layers = plots::make(r, levels)?;
        let mut first = true;
        for plots::Layer {
            color,
            bounds,
            mask,
            signal,
        } in layers
        {
            ensure!(
                at < 4096 && out.len() + mask.len() <= 16 * 1024 * 1024,
                "Не хватает места для шкалы"
            );
            let offset = (out.len() as u32).to_be_bytes();
            let dst = &mut out[at..at + 64];
            dst.fill(0);
            set_rect(dst, bounds);
            if first {
                dst[1] = r[1];
                first = false;
            } else {
                let id = (2..=63)
                    .chain([1])
                    .find(|i| !ids[*i])
                    .context("Все позиции заняты")?;
                ids[id] = true;
                dst[1] = id as u8;
            }
            if let Some(spec) = signal {
                dst[0] = 0x92;
                let compact = matches!(spec[0].as_u64(), Some(6 | 7 | 8));
                if compact {
                    dst[11] = 2;
                }
                dst[2] = if let Some(start) = spec.as_u64() {
                    gauge_tag(&mut map, table, key, start as u8, levels)?
                } else {
                    plots::tag(&mut map, table, key, spec)?
                };
                dst[12..14].copy_from_slice(&color);
                dst[15] = 255;
                dst[16..20].copy_from_slice(&offset);
                dst[20..22].copy_from_slice(&(bounds[3] as u16).to_be_bytes());
                for width in dst[22..46].chunks_exact_mut(2) {
                    width.copy_from_slice(
                        &((bounds[2] / if compact { 4 } else { 1 }) as u16).to_be_bytes(),
                    );
                }
            } else {
                dst[0] = 0x93;
                dst[11..15].copy_from_slice(&offset);
                dst[15..17].copy_from_slice(&color);
                dst[17] = 255;
            }
            at += 64;
            out.extend(mask);
        }
    }
    out[at..4096].fill(0);
    prioritize_animations(&mut out)?;
    Ok((out, map))
}

/// The same 45-frame clip played in slot 22 but was invisible in slot 31.
/// Keep late animations within the tested range after expanding ring records.
/// Move whole records only, retaining IDs, offsets and relative animation order.
pub fn prioritize_animations(out: &mut [u8]) -> Result<()> {
    let table = out.get_mut(..4096).context("Неполная таблица темы")?;
    let animated = |r: &[u8]| r[0] == 0x84 && r[15] > 1;
    let slots: Vec<usize> = (3..=63)
        .filter(|&i| animated(&table[i * 64..][..64]))
        .collect();
    ensure!(
        slots.len() <= 20,
        "Слишком много анимаций для первых 22 позиций"
    );
    let first = 23 - slots.len();
    for (i, slot) in slots.into_iter().enumerate() {
        let target = first + i;
        if slot > target {
            table[target * 64..(slot + 1) * 64].rotate_right(64);
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_gifs_keep_order_and_data() -> Result<()> {
        let mut b = vec![0; 4100];
        for i in 1..=34 {
            b[i * 64] = 0x92;
            b[i * 64 + 1] = i as u8;
        }
        for i in [2, 6, 22, 31, 34] {
            b[i * 64] = 0x84;
            b[i * 64 + 15] = if i == 2 { 1 } else { 45 };
        }
        let old = b.clone();
        prioritize_animations(&mut b)?;
        for (i, j) in [
            (2, 2),
            (6, 6),
            (20, 22),
            (21, 31),
            (22, 34),
            (23, 20),
            (34, 33),
        ] {
            assert_eq!(b[i * 64..(i + 1) * 64], old[j * 64..(j + 1) * 64]);
        }
        let once = b.clone();
        prioritize_animations(&mut b)?;
        assert_eq!(once, b);
        Ok(())
    }
}
