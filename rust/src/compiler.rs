use super::{inspect, load};
use crate::display::{H, Record, W, rgb};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Cursor,
    path::Path,
};

const TABLE: usize = 4096;
const DIGITS: &str = "0123456789.-";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    version: u8,
    background: String,
    #[serde(default)]
    delay_ms: u16,
    metrics: BTreeMap<String, Value>,
    widgets: Vec<Widget>,
}
#[derive(Serialize, Deserialize)]
struct Widget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<u8>,
    rect: [u16; 4],
    #[serde(flatten)]
    kind: Kind,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Kind {
    Image {
        file: String,
        frames: u8,
        alpha: bool,
        delay_ms: u16,
    },
    Number {
        tag: u8,
        align: u8,
        color: String,
        font: Font,
    },
    Bar {
        tag: u8,
        fill: String,
        track: String,
        border: String,
    },
    Clock {
        align: u8,
        color: String,
        format: String,
        font: Font,
    },
}
#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Font {
    Raster {
        mask: String,
        height: u16,
        widths: Vec<u16>,
    },
    TrueType {
        ttf: String,
        px: u16,
    },
}
fn asset(dir: &Path, name: &str) -> Result<Vec<u8>> {
    ensure!(
        !name.is_empty() && !name.contains(['/', '\\', ':']) && name != ".." && name != ".",
        "invalid asset name"
    );
    let path = dir.join(name).canonicalize()?;
    ensure!(
        path.starts_with(dir.canonicalize()?) && path.is_file(),
        "external asset"
    );
    load(&path, 16 * 1024 * 1024)
}
fn color(s: &str) -> Result<u16> {
    let s = s.strip_prefix('#').context("expected #RRGGBB")?;
    ensure!(
        s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit()),
        "expected #RRGGBB"
    );
    let n = u32::from_str_radix(s, 16)?;
    Ok((((n >> 8) & 0xf800) | ((n >> 5) & 0x7e0) | ((n >> 3) & 31)) as u16)
}
fn hex(v: usize) -> String {
    let [r, g, b] = rgb(v);
    format!("#{r:02X}{g:02X}{b:02X}")
}
pub fn background(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    ensure!(
        reader.info().size() == (W as u32, H as u32),
        "background must be 480x320"
    );
    let mut pixels = vec![0; W * H * 4];
    let info = reader.next_frame(&mut pixels)?;
    ensure!(
        matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba),
        "expected RGB PNG"
    );
    let mut data = Vec::with_capacity(W * H * 2);
    for p in pixels[..info.buffer_size()].chunks_exact(info.color_type.samples()) {
        ensure!(
            p.len() == 3 || p[3] == 255,
            "flatten transparent background first"
        );
        let v = ((p[0] as u16 >> 3) << 11) | ((p[1] as u16 >> 2) << 5) | (p[2] as u16 >> 3);
        data.extend(v.to_le_bytes());
    }
    Ok(data)
}
pub fn rasterize(bytes: Vec<u8>, px: u16) -> Result<(u16, Vec<u16>, Vec<u8>)> {
    ensure!((4..=160).contains(&px), "font size outside 4..160");
    let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
        .map_err(anyhow::Error::msg)?;
    let mut glyphs = Vec::new();
    let mut top = 0;
    let mut bottom = 0;
    for c in DIGITS.chars() {
        ensure!(font.lookup_glyph_index(c) != 0, "missing glyph {c}");
        let m = font.metrics(c, px as f32);
        ensure!(
            m.width <= W && m.height <= H && m.ymin.abs() <= H as i32,
            "oversize glyph"
        );
        top = top.max(m.ymin + m.height as i32);
        bottom = bottom.min(m.ymin);
        glyphs.push(font.rasterize(c, px as f32));
    }
    let h = (top - bottom) as usize;
    ensure!((1..=H).contains(&h), "invalid line height");
    let mut widths = Vec::new();
    let mut data = Vec::new();
    for (m, pixels) in glyphs {
        let w = m.width.max(m.advance_width.ceil() as usize);
        ensure!((1..=W).contains(&w), "invalid glyph width");
        widths.push(w as u16);
        let start = data.len();
        data.resize(start + w * h, 0);
        let y = (top - m.ymin) as usize - m.height;
        for row in 0..m.height {
            let pos = start + (y + row) * w + (w - m.width) / 2;
            data[pos..pos + m.width].copy_from_slice(&pixels[row * m.width..(row + 1) * m.width]);
        }
    }
    Ok((h as u16, widths, data))
}
fn word(r: &mut [u8], i: usize, v: u16) {
    r[i..i + 2].copy_from_slice(&v.to_be_bytes())
}
fn geometry(r: &mut [u8], rect: [u16; 4]) -> Result<()> {
    let [x, y, w, h] = rect.map(usize::from);
    ensure!(
        w > 0 && h > 0 && x + w <= W && y + h <= H,
        "outside 480x320: {rect:?}"
    );
    for (i, v) in rect.into_iter().enumerate() {
        word(r, 3 + i * 2, v)
    }
    Ok(())
}
fn check_format(f: &str) -> Result<()> {
    ensure!(
        !f.is_empty() && f.len() <= 19 && f.bytes().all(|c| b"123456-/: ".contains(&c)),
        "unsupported clock format"
    );
    Ok(())
}

fn encode(p: &Project, dir: &Path) -> Result<Vec<u8>> {
    ensure!(
        p.version == 1 && p.widgets.len() <= 61 && p.metrics.len() <= 63,
        "invalid version or widget/metric count"
    );
    let mut tags = BTreeSet::new();
    for (key, m) in &p.metrics {
        let tag = u8::try_from(m["tag"].as_u64().context("missing tag")?)?;
        ensure!(tags.insert(tag), "duplicate tag {tag}");
        ensure!(
            !key.is_empty()
                && m.get("source")
                    .is_none_or(|v| v.as_str().is_some_and(|s| !s.is_empty()))
                && m.get("signed").is_none_or(Value::is_boolean),
            "invalid binding {key}"
        );
    }
    let mut used = BTreeSet::new();
    let mut output = vec![0; TABLE];
    output[0] = 150;
    let root = &mut output[64..128];
    root[0] = 0x81;
    geometry(root, [0, 0, W as u16, H as u16])?;
    root[11] = 1;
    word(root, 12, 0xf79e);
    root[18] = 1;
    word(root, 20, 100);
    let image = &mut output[128..192];
    image[0] = 0x84;
    image[1] = 2;
    geometry(image, [0, 0, W as u16, H as u16])?;
    image[11..15].copy_from_slice(&(TABLE as u32).to_be_bytes());
    image[15] = 1;
    word(image, 17, p.delay_ms);
    output.extend(background(&asset(dir, &p.background)?)?);
    let mut cache: BTreeMap<(bool, String), (u32, u16, Vec<u16>)> = BTreeMap::new();
    let mut ids = BTreeSet::from([0, 2]);
    for (index, w) in p.widgets.iter().enumerate() {
        let mut r = [0u8; 64];
        r[1] = w.id.unwrap_or((index + 3) as u8);
        ensure!(ids.insert(r[1]), "duplicate widget id {}", r[1]);
        geometry(&mut r, w.rect)?;
        match &w.kind {
            Kind::Image {
                file,
                frames,
                alpha,
                delay_ms,
            } => {
                let bytes = asset(dir, file)?;
                ensure!(
                    *frames > 0
                        && bytes.len()
                            == w.rect[2] as usize
                                * w.rect[3] as usize
                                * (2 + usize::from(*alpha))
                                * usize::from(*frames)
                        && output.len() + bytes.len() <= 16 * 1024 * 1024,
                    "invalid image frames"
                );
                r[0] = 0x84;
                r[11..15].copy_from_slice(&(output.len() as u32).to_be_bytes());
                r[15] = *frames;
                r[16] = u8::from(*alpha);
                word(&mut r, 17, *delay_ms);
                output.extend(bytes);
            }
            Kind::Bar {
                tag,
                fill,
                track,
                border,
            } => {
                used.insert(*tag);
                r[0] = 0x8b;
                r[2] = *tag;
                r[11] = 1;
                word(&mut r, 12, color(track)?);
                word(&mut r, 14, color(fill)?);
                word(&mut r, 16, color(border)?);
            }
            Kind::Clock {
                align,
                color: ink,
                font,
                ..
            }
            | Kind::Number {
                align,
                color: ink,
                font,
                ..
            } => {
                ensure!(*align <= 2, "alignment must be 0, 1 or 2");
                r[11] = *align;
                word(&mut r, 12, color(ink)?);
                let clock = matches!(w.kind, Kind::Clock { .. });
                let key = (clock, serde_json::to_string(font)?);
                let (offset, h, widths) = if let Some(entry) = cache.get(&key) {
                    entry.clone()
                } else {
                    let (h, widths, data) = match font {
                        Font::Raster {
                            height,
                            widths,
                            mask,
                        } => (*height, widths.clone(), asset(dir, mask)?),
                        Font::TrueType { ttf, px } => {
                            ensure!(!clock, "clock needs native atlas");
                            rasterize(asset(dir, ttf)?, *px)?
                        }
                    };
                    ensure!(
                        output.len() + data.len() <= 16 * 1024 * 1024,
                        "resource budget exceeded"
                    );
                    let entry = (output.len() as u32, h, widths);
                    ensure!(
                        entry.2.len() == 12
                            && (1..=H as u16).contains(&h)
                            && entry.2.iter().all(|&v| v > 0 && v <= W as u16),
                        "invalid glyph metrics"
                    );
                    let pixels = if clock {
                        // Native clock atlases contain 10 digits, five separators and six extra slots.
                        ensure!(
                            entry.2[..6].iter().all(|w| *w == entry.2[0]),
                            "inconsistent fixed clock stride"
                        );
                        (15 * entry.2[0] as usize
                            + entry.2[6..].iter().map(|&v| v as usize).sum::<usize>())
                            * h as usize
                    } else {
                        entry.2.iter().map(|&v| v as usize).sum::<usize>() * h as usize
                    };
                    ensure!(
                        data.len() == pixels,
                        "invalid atlas length {} expected {pixels}",
                        data.len()
                    );
                    output.extend(data);
                    cache.insert(key, entry.clone());
                    entry
                };
                let pos = if let Kind::Clock { format, .. } = &w.kind {
                    check_format(format)?;
                    r[0] = 0x8e;
                    r[2] = 21;
                    r[45..45 + format.len()].copy_from_slice(format.as_bytes());
                    15
                } else if let Kind::Number { tag, .. } = &w.kind {
                    used.insert(*tag);
                    r[0] = 0x92;
                    r[2] = *tag;
                    16
                } else {
                    unreachable!()
                };
                r[pos - 1] = 255;
                r[pos..pos + 4].copy_from_slice(&offset.to_be_bytes());
                word(&mut r, pos + 4, h);
                for (i, v) in widths.into_iter().enumerate() {
                    word(&mut r, pos + 6 + 2 * i, v)
                }
            }
        }
        let start = (index + 3) * 64;
        output[start..start + 64].copy_from_slice(&r);
    }
    ensure!(
        tags == used,
        "bindings differ from widgets: {:?}",
        tags.symmetric_difference(&used).collect::<Vec<_>>()
    );
    Ok(output)
}
fn extract(input: &Path, out: &Path) -> Result<()> {
    let b = load(&input.join("theme.dat"), 16 * 1024 * 1024)?;
    ensure!(
        b.len() >= TABLE + W * H * 2 && b[64] == 0x81 && b[128] == 0x84 && b[144] == 0,
        "expected native 480x320 RGB565 layout"
    );
    let map = load(&input.join("mapping.json"), 1024 * 1024)?;
    let mut map: Value =
        serde_json::from_slice(map.strip_prefix(&[239, 187, 191]).unwrap_or(&map))?;
    let mut project = Project {
        version: 1,
        background: "background.png".into(),
        delay_ms: Record::parse(&b[128..192])?.word(17) as u16,
        metrics: serde_json::from_value(map["metrics"].take())?,
        widgets: vec![],
    };
    let mut screen = crate::display::Screen::new();
    Record::parse(&b[128..192])?.image(&mut screen, &b[TABLE..], false)?;
    screen.save(&out.join(&project.background))?;
    let mut offsets = BTreeSet::from([b.len()]);
    let mut records = vec![];
    for raw in b[192..TABLE].chunks_exact(64).take_while(|r| r[0] != 0) {
        let r = Record::parse(raw)?;
        ensure!(
            matches!(raw[0], 0x92 | 0x8e | 0x8b | 0x84),
            "unsupported widget {:02x}",
            raw[0]
        );
        if raw[0] != 0x8b {
            ensure!(
                (TABLE + W * H * 2..b.len()).contains(&r.asset()),
                "invalid atlas offset"
            );
            offsets.insert(r.asset());
        }
        records.push(r);
    }
    for r in records {
        let tag = r.raw[2];
        let kind = if r.raw[0] == 0x84 {
            let start = r.asset();
            let end = *offsets.range(start + 1..).next().context("missing image")?;
            let file = format!("frames-{start}.bin");
            fs::write(out.join(&file), &b[start..end])?;
            Kind::Image {
                file,
                frames: r.raw[15],
                alpha: r.raw[16] != 0,
                delay_ms: r.word(17) as u16,
            }
        } else if r.raw[0] == 0x8b {
            Kind::Bar {
                tag,
                fill: hex(r.word(14)),
                track: hex(r.word(12)),
                border: hex(r.word(16)),
            }
        } else {
            let start = r.asset();
            let end = *offsets.range(start + 1..).next().context("missing atlas")?;
            let mask = format!("font-{start}.mask");
            fs::write(out.join(&mask), &b[start..end])?;
            let clock = r.raw[0] == 0x8e;
            let i = if clock { 19 } else { 20 };
            let font = Font::Raster {
                mask,
                height: r.word(i) as u16,
                widths: (1..=12).map(|j| r.word(i + 2 * j) as u16).collect(),
            };
            let align = r.raw[11];
            let color = hex(r.word(12));
            if clock {
                let format = std::str::from_utf8(&r.raw[45..])?
                    .trim_end_matches('\0')
                    .to_owned();
                Kind::Clock {
                    align,
                    color,
                    format,
                    font,
                }
            } else {
                Kind::Number {
                    tag,
                    align,
                    color,
                    font,
                }
            }
        };
        project.widgets.push(Widget {
            id: Some(r.raw[1]),
            rect: [3, 5, 7, 9].map(|i| r.word(i) as u16),
            kind,
        });
    }
    let rebuilt = encode(&project, out)?;
    if rebuilt != b {
        let pos = rebuilt
            .iter()
            .zip(&b)
            .position(|(a, b)| a != b)
            .unwrap_or(b.len().min(rebuilt.len()));
        bail!("unsupported layout, roundtrip differs at byte {pos}")
    }
    fs::write(
        out.join("project.json"),
        serde_json::to_vec_pretty(&project)?,
    )?;
    Ok(())
}
fn compile(input: &Path, out: &Path) -> Result<()> {
    let bytes = load(&input.join("project.json"), 1024 * 1024)?;
    let p: Project =
        serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes))?;
    let b = encode(&p, input)?;
    fs::write(out.join("theme.dat"), &b)?;
    fs::write(
        out.join("mapping.json"),
        serde_json::to_vec_pretty(&serde_json::json!({"metrics":p.metrics}))?,
    )?;
    let notes = inspect(out, &out.join("checks"), None)?;
    fs::copy(out.join("checks/sample.png"), out.join("preview.png"))?;
    println!(
        "{} bytes, {} widgets, {notes} notes in checks/report.json",
        b.len(),
        p.widgets.len()
    );
    Ok(())
}
pub fn run(unpack: bool, input: &Path, out: &Path) -> Result<()> {
    ensure!(!out.exists(), "choose a new output directory");
    let parent = out.parent().context("invalid destination")?;
    fs::create_dir_all(parent)?;
    let stage = parent.join(format!(".theme-stage-{}", std::process::id()));
    fs::create_dir(&stage)?;
    let result = if unpack {
        extract(input, &stage)
    } else {
        compile(input, &stage)
    };
    let result = result.and_then(|_| Ok(fs::rename(&stage, out)?));
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn rebuild_and_edit() -> Result<()> {
        let scratch = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("compiler-test-{}", std::process::id()));
        fs::create_dir_all(&scratch)?;
        for name in [
            "CyberArasaka-Yellow",
            "CyberArasaka-Red",
            "Fallout Pip-Boy - Wasteland Monitor",
            "God of War - Fimbulwinter - RGB565 Artwork",
        ] {
            let src = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../themes")
                .join(name);
            let project = scratch.join(name);
            let out = project.join("package");
            run(true, &src, &project)?;
            run(false, &project, &out)?;
            let original = fs::read(src.join("theme.dat"))?;
            ensure!(
                original == fs::read(out.join("theme.dat"))?,
                "round trip {name}"
            );
            let file = project.join("project.json");
            let mut parsed: Project = serde_json::from_slice(&fs::read(&file)?)?;
            parsed.widgets[0].rect[0] += 1;
            let changed = encode(&parsed, &project)?;
            assert_eq!(changed[196], original[196] + 1);
            ensure!(
                changed[197..] == original[197..],
                "unexpected layout change"
            );
            parsed.widgets[0].rect[0] = 480;
            fs::write(file, serde_json::to_vec(&parsed)?)?;
            let invalid = project.join("invalid");
            assert!(run(false, &project, &invalid).is_err());
            assert!(!invalid.exists());
        }
        fs::remove_dir_all(scratch)?;
        Ok(())
    }
}
