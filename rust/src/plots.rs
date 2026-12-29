use super::*;
// Layout-only extension MD: mode, start/end in degrees, segments, second ink, graph length.
pub(super) fn angles(r: &[u8]) -> (f32, f32) {
    if !styled(r) {
        return (0., 360.);
    }
    let a = u16::from_be_bytes([r[43], r[44]]) % 360;
    let b = u16::from_be_bytes([r[45], r[46]]) % 360;
    (a as f32, ((b + 359 - a) % 360 + 1) as f32)
}
fn points(r: &[u8]) -> usize {
    r[50].clamp(4, if r[42] == 6 { 16 } else { 10 }) as usize
}
pub(super) fn cost(r: &[u8]) -> usize {
    let base = usize::from(r[11] == 1) + usize::from(r[CLEAR] == 0);
    base + match r[42] {
        1 => 3 * (points(r) - 1),
        5 => 2 * points(r),
        6 => 9 * points(r).div_ceil(4),
        2 => 3,
        3 => 5,
        4 => 6,
        _ => 0,
    }
}
pub(super) struct Layer {
    pub color: [u8; 2],
    pub bounds: [i32; 4],
    pub mask: Vec<u8>,
    pub signal: Option<Value>,
}
pub(super) fn tag(map: &mut Value, table: &[u8], key: &str, spec: Value) -> Result<u8> {
    let metrics = map["metrics"].as_object_mut().context("Нет метрик")?;
    if let Some(v) = metrics
        .values()
        .find(|v| v["source"] == key && v["plot"] == spec)
    {
        return Ok(v["tag"].as_u64().context("Тег")? as u8);
    }
    let t = (1u8..=63)
        .find(|t| {
            *t != 21
                && !metrics.contains_key(&format!("plot_{t}"))
                && !metrics.values().any(|m| m["tag"] == *t)
                && !table[64..4096].chunks_exact(64).any(|r| r[2] == *t)
        })
        .context("Нет тегов для графика")?;
    metrics.insert(
        format!("plot_{t}"),
        json!({"source":key,"tag":t,"plot":spec}),
    );
    Ok(t)
}
fn blend(a: [u8; 2], b: [u8; 2], j: u16) -> [u8; 2] {
    let mut v = 0;
    for (shift, m) in [(11, 31u16), (5, 63), (0, 31)] {
        let part = |p| (u16::from_be_bytes(p) >> shift) & m;
        v |= ((part(a) * (4 - j) + part(b) * j + 2) / 4) << shift;
    }
    v.to_be_bytes()
}
fn line(data: &mut [u8], w: usize, a: (f32, f32), b: (f32, f32), radius: f32) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    for (i, p) in data.iter_mut().enumerate() {
        let x = (i % w) as f32 - a.0;
        let y = (i / w) as f32 - a.1;
        let t = ((x * dx + y * dy) / (dx * dx + dy * dy).max(0.01)).clamp(0., 1.);
        *p = ((radius + 0.5 - (x - t * dx).hypot(y - t * dy)) * 255.).clamp(0., 255.) as u8;
    }
}
pub(super) fn make(r: &[u8], levels: u8) -> Result<Vec<Layer>> {
    let mode = if styled(r) { r[42] } else { 0 };
    ensure!(mode <= 6, "Неизвестный тип шкалы");
    let bounds = rect(r);
    let [x, y, w, h] = bounds;
    let ink = [r[14], r[15]];
    let end = [r[48], r[49]];
    let (mut edge, track, steps) = masks(
        r,
        match mode {
            3 => 45,
            4 => 18,
            _ => levels,
        },
    )?;
    let mut out = vec![];
    // The graduations are static and share the border layer.
    if mode == 2 && r[11] == 1 {
        let (start, sweep) = angles(r);
        let radius = w.min(h) as f32 / 2.;
        for (i, p) in edge.iter_mut().enumerate() {
            let dx = (i as i32 % w) as f32 + 0.5 - w as f32 / 2.;
            let dy = (i as i32 / w) as f32 + 0.5 - h as f32 / 2.;
            let dist = dx.hypot(dy);
            let theta = (dx.atan2(-dy).to_degrees() - start).rem_euclid(360.);
            let mark = (theta / sweep * 10.).round();
            if dist <= radius
                && dist
                    >= radius
                        - if mark % 2. == 0. {
                            radius * 0.21
                        } else {
                            radius * 0.12
                        }
                && theta <= sweep
                && (theta - mark * sweep / 10.).abs().to_radians() * dist < 1.
            {
                *p = 255
            }
            if dist < radius * 0.09 {
                *p = 255
            }
        }
    }
    let mut static_layers = [(16, edge), (12, track)];
    if mode == 2 {
        static_layers.reverse()
    }
    for (pos, mask) in static_layers {
        if mask.contains(&255) {
            out.push(Layer {
                color: [r[pos], r[pos + 1]],
                bounds,
                mask,
                signal: None,
            })
        }
    }
    match mode {
        // Nine bands. Each boundary is shared by the outgoing and incoming glyphs.
        6 => {
            let count = points(r).div_ceil(4);
            ensure!(w >= count as i32 * 8 && h >= 36, "Увеличьте размер графика");
            let stride = w / (count as i32 * 4);
            let origin = x + (w - stride * count as i32 * 4) / 2;
            for j in 0..count {
                for bank in 0..9 {
                    let top = h - h * (bank + 1) / 9;
                    let height = h - h * bank / 9 - top;
                    let n = (stride * height) as usize;
                    let mut mask = vec![0; n * 12];
                    for d in 1..=9usize {
                        for row in 0..height {
                            for col in 0..stride {
                                mask[d * n + (row * stride + col) as usize] =
                                    trace_pixel(d, row, col, height, stride);
                            }
                        }
                    }
                    out.push(Layer {
                        bounds: [origin + j as i32 * 4 * stride, y + top, 4 * stride, height],
                        mask,
                        color: ink,
                        signal: Some(json!([if j == 0 { 8 } else { 7 }, bank, count - j])),
                    });
                }
            }
        }
        // Two nine-step bands per interval. Leave the grid visible through
        // the stippled body and use a solid bright cap for the peak.
        5 => {
            let count = points(r);
            ensure!(w >= count as i32 * 4 && h >= 18, "Увеличьте размер графика");
            for j in 0..count {
                let left = w * j as i32 / count as i32;
                let width = w * (j + 1) as i32 / count as i32 - left - 1;
                for bank in 0..2 {
                    let top = if bank == 1 { 0 } else { h / 2 };
                    let height = if bank == 1 { h / 2 } else { h - h / 2 };
                    let n = (width * height) as usize;
                    let mut mask = vec![0; n * 12];
                    for d in 1..=9usize {
                        let filled = (height * d as i32 + 4) / 9;
                        for row in height - filled..height {
                            for x0 in 0..width {
                                let depth = row + filled - height;
                                let alpha = if depth < 2 {
                                    255
                                } else if (h - top - row) * 18 / h % 2 == 0 {
                                    140
                                } else {
                                    95
                                };
                                mask[d * n + (row * width + x0) as usize] = alpha;
                            }
                        }
                    }
                    out.push(Layer {
                        bounds: [x + left, y + top, width, height],
                        mask,
                        color: ink,
                        signal: Some(json!([5, bank, count - j])),
                    });
                }
            }
        }
        1 | 2 => {
            let count = if mode == 1 { points(r) - 1 } else { 1 };
            ensure!(w >= count as i32 * 3 && h >= 8, "Увеличьте размер графика");
            let (start, sweep) = angles(r);
            for j in 0..count {
                let left = w * j as i32 / count as i32;
                let width = w * (j + 1) as i32 / count as i32 - left;
                let n = (width * h) as usize;
                for bank in 0..3 {
                    let mut mask = vec![0; n * 12];
                    for digit in 1..=9 {
                        let k = bank * 9 + digit - 1;
                        let dst = &mut mask[digit * n..(digit + 1) * n];
                        if mode == 1 {
                            if k >= 25 {
                                break;
                            }
                            let pos = |v: usize| 1. + (h - 3) as f32 * (4 - v) as f32 / 4.;
                            line(
                                dst,
                                width as usize,
                                (0., pos(k / 5)),
                                ((width - 1) as f32, pos(k % 5)),
                                1.,
                            );
                        } else {
                            let theta = (start + sweep * k as f32 / 26.).to_radians();
                            let c = ((w - 1) as f32 / 2., (h - 1) as f32 / 2.);
                            let len = c.0.min(c.1) - 1.;
                            line(
                                dst,
                                width as usize,
                                c,
                                (c.0 + len * theta.sin(), c.1 - len * theta.cos()),
                                (len / 30.).clamp(1., 4.),
                            );
                        }
                    }
                    out.push(Layer {
                        bounds: [x + left, y, width, h],
                        mask,
                        color: ink,
                        signal: Some(json!([mode, bank, count - j])),
                    });
                }
            }
        }
        _ => {
            let chunks = match mode {
                3 => 5,
                4 => 2,
                _ => levels.div_ceil(9),
            };
            for j in 0..chunks {
                if let Some((bounds, mask)) = segment(r, &steps, j * 9) {
                    if mode == 4 {
                        for (b, color) in [ink, blend(ink, end, 2), end].into_iter().enumerate() {
                            out.push(Layer {
                                bounds,
                                color,
                                mask: mask.clone(),
                                signal: Some(json!([4, b, j])),
                            })
                        }
                    } else {
                        out.push(Layer {
                            bounds,
                            color: if mode == 3 {
                                blend(ink, end, j.into())
                            } else {
                                ink
                            },
                            mask,
                            signal: Some(if mode == 3 {
                                json!([3, 0, j])
                            } else {
                                json!(j * 9)
                            }),
                        })
                    }
                }
            }
        }
    }
    Ok(out)
}

pub fn digit(spec: [u8; 3], current: f64, older: f64) -> i32 {
    let [mode, bank, index] = spec.map(i32::from);
    let p = current.clamp(0., 100.);
    let k = match mode {
        5 => return crate::arc_level(p.round() as i32, Some((bank * 9) as u8), 18),
        1 => (older.clamp(0., 100.) / 25.).round() as i32 * 5 + (p / 25.).round() as i32,
        2 => (p * 0.26).round() as i32,
        3 => return crate::arc_level(p as i32, Some((index * 9) as u8), 45),
        4 if bank
            == if p < 60. {
                0
            } else if p < 85. {
                1
            } else {
                2
            } =>
        {
            return crate::arc_level(p as i32, Some((index * 9) as u8), 18);
        }
        _ => return 0,
    };
    if k / 9 == bank { k % 9 + 1 } else { 0 }
}

// Two levels per band, on the top and bottom pixel.
fn trace_pixel(d: usize, row: i32, col: i32, h: i32, _w: i32) -> u8 {
    if d == 0 {
        return 0;
    }
    let y = row as f32;
    let end = (h - 1) as f32;
    let dist = match d {
        1 => end - y,
        2 => y,
        3 => (end - y).min(col as f32),
        4 => y.min(col as f32),
        _ => col as f32,
    };
    ((1.6 - dist) * 255.).clamp(0., 255.) as u8
}
/// Each digit draws the current level and the connection to the previous
/// column. Omitted leading zeroes are transparent (right-aligned field).
pub fn smooth(spec: [u8; 3], sample: impl Fn(usize) -> f64) -> i32 {
    let base = (spec[2] as usize - 1) * 4;
    let level = |i| (17. * sample(i).clamp(0., 100.) / 100.).round() as i32;
    let low = 3 * spec[1] as i32;
    let mut packed = 0;
    for lag in (base..base + 4).rev() {
        let now = level(lag);
        let prev = if spec[0] == 8 && lag == base + 3 {
            now
        } else {
            level(lag + 1)
        };
        let (a, b) = (prev - low, now - low);
        let digit = if matches!(spec[0], 7 | 8) {
            let low = 2 * spec[1] as i32;
            match (prev - low, now - low) {
                (a, 0) => {
                    if a > 0 {
                        3
                    } else {
                        1
                    }
                }
                (a, 1) => {
                    if a < 1 {
                        4
                    } else {
                        2
                    }
                }
                (a, b) if (a >= 1 && b < 0) || (a <= 0 && b > 1) => 5,
                _ => 0,
            }
        } else if (0..3).contains(&b) {
            if a == b {
                1 + b
            } else if a < b {
                if b == 0 { 1 } else { 4 + b }
            } else {
                7 + b
            }
        } else if (b < 0 && a >= 0) || (b > 2 && a <= 2) {
            4
        } else {
            0
        };
        packed = packed * 10 + digit;
    }
    packed
}
#[test]
fn packed_line_bands() {
    for p in 0..=100 {
        let a: Vec<_> = (0..6)
            .map(|bank| smooth([6, bank, 1], |_| p as f64))
            .collect();
        assert_eq!(a.iter().filter(|&&v| v > 0).count(), 1);
        assert!(a.iter().all(|v| v % 1111 == 0));
    }
    for bank in 0..6 {
        assert!(smooth([6, bank, 1], |i| if i == 0 { 100. } else { 0. }) % 10 > 0);
        assert!(smooth([6, bank, 1], |i| if i == 0 { 0. } else { 100. }) % 10 > 0);
    }
}

#[test]
fn no_overshoot() {
    for a in 0..18 {
        for b in 0..18 {
            let y = |k: i32| k / 2 * 12 + (k % 2) * 11;
            for bank in 0..9 {
                let d = smooth([7, bank, 1], |i| {
                    if i == 0 {
                        b as f64 * 100. / 17.
                    } else {
                        a as f64 * 100. / 17.
                    }
                }) % 10;
                for row in 0..12 {
                    let pos = bank as i32 * 12 + 11 - row;
                    if pos == y(a) {
                        continue;
                    }
                    assert_eq!(
                        trace_pixel(d as usize, row, 0, 12, 8) == 255,
                        (y(a.min(b))..=y(a.max(b))).contains(&pos),
                        "{a}->{b} at {pos}"
                    );
                    assert_eq!(trace_pixel(d as usize, row, 6, 12, 8) == 255, pos == y(b));
                }
            }
        }
    }
}
