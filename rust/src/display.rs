use anyhow::{Context, Result, ensure};
use std::{fs::File, path::Path};
pub const W: usize = 480;
pub const H: usize = 320;
pub type Color = [u8; 3];
pub fn rgb(v: usize) -> Color {
    [
        ((v >> 11) * 255 / 31) as u8,
        (((v >> 5) & 63) * 255 / 63) as u8,
        ((v & 31) * 255 / 31) as u8,
    ]
}
pub struct Screen(pub Vec<u8>);
impl Screen {
    pub fn new() -> Self {
        Self(vec![0; W * H * 3])
    }
    pub fn pixel(&mut self, x: usize, y: usize, color: Color, a: u8) {
        if x >= W || y >= H {
            return;
        }
        let pos = 3 * (y * W + x);
        for (dst, src) in self.0[pos..pos + 3].iter_mut().zip(color) {
            *dst = ((src as u16 * a as u16 + *dst as u16 * (255 - a as u16)) / 255) as u8;
        }
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut encoder = png::Encoder::new(File::create(path)?, W as u32, H as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header()?.write_image_data(&self.0)?;
        Ok(())
    }
}
pub struct Record<'a> {
    pub raw: &'a [u8],
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}
impl<'a> Record<'a> {
    pub fn parse(raw: &'a [u8]) -> Result<Self> {
        ensure!(raw.len() == 64, "record length");
        let read = |i: usize| u16::from_be_bytes([raw[i], raw[i + 1]]) as usize;
        let r = Self {
            raw,
            x: read(3),
            y: read(5),
            w: read(7),
            h: read(9),
        };
        ensure!(
            r.w > 0 && r.h > 0 && r.w <= W && r.h <= H,
            "invalid dimensions {}x{}",
            r.w,
            r.h
        );
        Ok(r)
    }
    pub fn word(&self, i: usize) -> usize {
        u16::from_be_bytes([self.raw[i], self.raw[i + 1]]) as usize
    }
    pub fn offset(&self, i: usize) -> usize {
        self.word(i) * 65536 + self.word(i + 2)
    }
    pub fn asset(&self) -> usize {
        match self.raw[0] {
            0x81 => self.offset(14),
            0x84 | 0x93 | 0x94 => self.offset(11),
            0x92 => self.offset(16),
            0x8e => self.offset(15),
            _ => 0,
        }
    }
    pub fn image(&self, s: &mut Screen, data: &[u8], alpha: bool) -> Result<()> {
        let n = self.w * self.h;
        let (mask, pixels) = data
            .split_at_checked(if alpha { n } else { 0 })
            .context("alpha plane")?;
        ensure!(pixels.len() >= 2 * n, "short RGB565");
        for (i, p) in pixels[..2 * n].chunks_exact(2).enumerate() {
            s.pixel(
                self.x + i % self.w,
                self.y + i / self.w,
                rgb(u16::from_le_bytes([p[0], p[1]]) as usize),
                mask.get(i).copied().unwrap_or(255),
            );
        }
        Ok(())
    }
    pub fn mask(
        &self,
        s: &mut Screen,
        bytes: &[u8],
        dx: usize,
        width: usize,
        color: Color,
        alpha: u8,
    ) {
        for (i, &v) in bytes.iter().enumerate() {
            let x = dx + i % width;
            let y = i / width;
            if x < self.w && y < self.h {
                s.pixel(
                    (self.x + x) & 0xffff, // Vendor numeric fields can start at negative X (0xfff7).
                    (self.y + y) & 0xffff,
                    color,
                    (v as u16 * alpha as u16 / 255) as u8,
                )
            }
        }
    }
    pub fn text(
        &self,
        s: &mut Screen,
        data: &[u8],
        value: &str,
        issues: &mut Vec<String>,
    ) -> Result<()> {
        let clock = self.raw[0] == 0x8e;
        let h = self.word(if clock { 19 } else { 20 });
        ensure!(h > 0 && h <= H, "invalid glyph height");
        let mut glyphs = Vec::new();
        let mut cursor = 0;
        let alphabet = if clock {
            "0123456789.-/ :"
        } else {
            "0123456789.-"
        };
        for i in 0..alphabet.len() {
            let w = if clock {
                self.word(21)
            } else {
                self.word(22 + i * 2)
            };
            ensure!(w <= W, "glyph width");
            let end = cursor + w * h;
            glyphs.push((w, data.get(cursor..end).context("truncated glyph atlas")?));
            cursor = end;
        }
        let mut line = Vec::new();
        for c in value.chars() {
            let glyph = glyphs[alphabet.find(c).context("unknown glyph")?];
            if glyph.0 == 0 {
                issues.push(format!("missing glyph {c}"))
            }
            line.push(glyph);
        }
        let width: usize = line.iter().map(|g| g.0).sum();
        if width > self.w {
            issues.push(format!("{value}: width {width} > {}", self.w))
        }
        if h > self.h {
            issues.push(format!("atlas height {h} > {}", self.h))
        }
        let gap = self.w.saturating_sub(width);
        let mut dx = match self.raw[11] {
            1 => gap / 2,
            2 => gap,
            _ => 0,
        };
        for (w, bytes) in line {
            if w > 0 {
                if bytes
                    .iter()
                    .enumerate()
                    .any(|(i, &a)| a > 0 && (i / w >= self.h || dx + i % w >= self.w))
                {
                    issues.push(format!("{value}: visible pixels clipped"));
                }
                self.mask(
                    s,
                    bytes,
                    dx,
                    w,
                    rgb(self.word(12)),
                    self.raw[if clock { 14 } else { 15 }],
                );
                dx += w;
            }
        }
        Ok(())
    }
}
