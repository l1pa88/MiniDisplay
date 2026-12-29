use super::*;
use image::{
    AnimationDecoder, ImageDecoder, RgbaImage,
    codecs::gif::GifDecoder,
    imageops::{FilterType, resize},
};
use std::io::Cursor;
const LIMIT: usize = 4 * 1024 * 1024;
pub(super) struct Clip {
    w: u32,
    h: u32,
    delay: u16,
    frames: u8,
    data: Vec<u8>,
}
fn encode(im: &RgbaImage, out: &mut Vec<u8>) {
    out.extend(im.pixels().map(|p| p[3]));
    for p in im.pixels() {
        let v = ((p[0] as u16 >> 3) << 11) | ((p[1] as u16 >> 2) << 5) | (p[2] as u16 >> 3);
        out.extend(v.to_le_bytes());
    }
}
fn decode(bytes: &[u8]) -> Result<Clip> {
    let mut dec = GifDecoder::new(Cursor::new(bytes)).context("Не удалось открыть GIF")?;
    let (w, h) = dec.dimensions();
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 4_000_000,
        "GIF больше 4 Мп"
    );
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 * 1024 * 1024);
    dec.set_limits(limits)?;
    let scale = (160. / w as f64).min(120. / h as f64).min(1.);
    let (tw, th) = (
        (w as f64 * scale).round().max(1.) as u32,
        (h as f64 * scale).round().max(1.) as u32,
    );
    let mut frames = vec![];
    let mut total = 0u64;
    let mut step = 0u64;
    for frame in dec.into_frames() {
        ensure!(
            frames.len() < 512 && (frames.len() + 1) * w as usize * h as usize <= 96_000_000,
            "Слишком длинный GIF. Уменьшите размер или число кадров"
        );
        let frame = frame.context("Повреждён кадр GIF")?;
        let (n, d) = frame.delay().numer_denom_ms();
        let ms = if n == 0 { 100 } else { (n / d).max(10) } as u64;
        let mut rem = ms;
        while rem != 0 {
            (step, rem) = (rem, step % rem);
        }
        total += ms;
        frames.push((total, resize(frame.buffer(), tw, th, FilterType::Triangle)));
    }
    ensure!(
        frames.len() >= 2,
        "В GIF нужен хотя бы один переход между кадрами"
    );
    let max_frames = 255.min(LIMIT as u64 / (3 * tw as u64 * th as u64));
    let interval = step.max(40).max(total.div_ceil(max_frames));
    let count = ((total + interval / 2) / interval).clamp(2, max_frames);
    let delay = ((total + count / 2) / count).max(40);
    ensure!(delay <= u16::MAX as u64, "Слишком длинная анимация");
    let mut data = vec![];
    for i in 0..count {
        let t = i * total / count;
        let idx = frames.partition_point(|(end, _)| *end <= t);
        encode(&frames[idx].1, &mut data);
    }
    Ok(Clip {
        w: tw,
        h: th,
        delay: delay as u16,
        frames: count as u8,
        data,
    })
}
impl Editor {
    pub(super) fn png(&mut self, path: &Path, replace: bool) -> Result<()> {
        let data = studio::read_asset(path)?;
        let mut reader =
            image::ImageReader::with_format(Cursor::new(data), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let im = reader.decode()?;
        let im = if im.width() > 480 || im.height() > 320 {
            im.thumbnail(480, 320)
        } else {
            im
        };
        let src = im.to_rgba8();
        let mut bytes = vec![];
        encode(&src, &mut bytes);
        let (w, h) = (src.width() as i32, src.height() as i32);
        let (cx, cy) = if replace {
            let [x, y, a, b] = rect(self.row());
            (x + a / 2, y + b / 2)
        } else {
            self.new_row(0x84)?;
            (240, 160)
        };
        let r = self.row_mut();
        set_rect(r, [cx - w / 2, cy - h / 2, w, h]);
        r[15..19].copy_from_slice(&[1, 1, 0, 100]);
        self.append(self.slot(), &bytes)
    }
    pub(super) fn begin_gif(&mut self, path: PathBuf, replace: bool) -> Result<()> {
        ensure!(self.pending.is_none(), "Дождитесь загрузки GIF");
        let target = if replace { Some(self.row()[1]) } else { None };
        let task = std::thread::Builder::new()
            .name("gif-import".into())
            .spawn(move || decode(&studio::read_asset(&path)?))?;
        self.pending = Some((target, task));
        self.message = "Читаю GIF…".into();
        Ok(())
    }
    pub(super) fn finish_gif(&mut self) {
        if !self
            .pending
            .as_ref()
            .is_some_and(|(_, job)| job.is_finished())
            || self.drag.is_some()
            || self.input.is_some()
            || self.hex.is_some()
            || self.dropper
            || self.layers.rename.is_some()
            || self.confirm
        {
            return;
        }
        let (target, job) = self.pending.take().unwrap();
        let result = job
            .join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("Ошибка чтения GIF")))
            .and_then(|clip| self.install_clip(clip, target));
        if let Err(e) = result {
            self.message = format!("{e:#}");
        }
    }
    fn install_clip(&mut self, clip: Clip, target: Option<u8>) -> Result<()> {
        let old = self.draft.clone();
        let len = self.base.len();
        let result = (|| -> Result<()> {
            let (cx, cy) = if let Some(id) = target {
                self.draft.index = self
                    .draft
                    .slots
                    .iter()
                    .position(|&i| self.draft.table[i] == 0x84 && self.draft.table[i + 1] == id)
                    .context("Анимация удалена")?;
                self.draft.extra.clear();
                self.can_move()?;
                let [x, y, w, h] = rect(self.row());
                (x + w / 2, y + h / 2)
            } else {
                self.new_row(0x84)?;
                (240, 160)
            };
            let (w, h) = (clip.w as i32, clip.h as i32);
            let r = self.row_mut();
            set_rect(r, [cx - w / 2, cy - h / 2, w, h]);
            r[15] = clip.frames;
            r[16] = 1;
            r[17..19].copy_from_slice(&clip.delay.to_be_bytes());
            self.append(self.slot(), &clip.data)?;
            self.check_clip_size()
        })();
        if let Err(e) = result {
            self.draft = old;
            self.base.truncate(len);
            return Err(e);
        }
        self.remember(old);
        self.animation_start = Instant::now();
        self.message = format!(
            "GIF · {} кадров по {} мс · {} × {} · перетащите за угол для изменения размера",
            clip.frames, clip.delay, clip.w, clip.h
        );
        Ok(())
    }
    fn check_clip_size(&self) -> Result<()> {
        self.build_device().map(|_| ())
    }
    fn resize_clip(&mut self, w: usize, h: usize) -> Result<()> {
        let r = self.row();
        let off = u32::from_be_bytes(r[11..15].try_into()?) as usize;
        let [x, y, ow, oh] = rect(r);
        let (sw, sh, source) =
            self.originals
                .get(&off)
                .copied()
                .unwrap_or((ow as usize, oh as usize, off));
        let count = r[15] as usize;
        ensure!(
            count >= 1 && w * h * count * 3 <= LIMIT,
            "Уменьшите размер анимации до 4 МиБ"
        );
        let alpha = r[16] != 0;
        let n = sw * sh;
        let stride = n * (2 + usize::from(alpha));
        let mut data = Vec::with_capacity(w * h * count * 3);
        for f in 0..count {
            let start = source + stride * f;
            let frame = self
                .base
                .get(start..start + stride)
                .context("Повреждена анимация")?;
            let (mask, pix) = frame.split_at(if alpha { n } else { 0 });
            for plane in [1, 2] {
                if plane == 1 && !alpha {
                    continue;
                }
                let src = if plane == 1 { mask } else { pix };
                for j in 0..h {
                    for i in 0..w {
                        let p = ((j * sh / h) * sw + i * sw / w) * plane;
                        data.extend_from_slice(&src[p..p + plane]);
                    }
                }
            }
        }
        let new = self.base.len();
        self.append(self.slot(), &data)?;
        set_rect(self.row_mut(), [x, y, w as i32, h as i32]);
        self.originals.insert(new, (sw, sh, source));
        Ok(())
    }
    pub(super) fn clip_bounds(&self, axis: usize, value: i32) -> Result<[i32; 4]> {
        let [x, y, w, h] = rect(self.row());
        let off = u32::from_be_bytes(self.row()[11..15].try_into()?) as usize;
        let (sw, sh, _) = self
            .originals
            .get(&off)
            .copied()
            .unwrap_or((w as usize, h as usize, off));
        let factor = (value.max(1) as f64 / if axis == 2 { sw } else { sh } as f64)
            .min((480 - x) as f64 / sw as f64)
            .min((320 - y) as f64 / sh as f64);
        let nw = (sw as f64 * factor).round().max(1.) as i32;
        let nh = (sh as f64 * factor).round().max(1.) as i32;
        Ok([x, y, nw, nh])
    }
    pub(super) fn scale_clip(&mut self, axis: usize, value: i32) -> Result<()> {
        let [_, _, w, h] = rect(self.row());
        let [_, _, nw, nh] = self.clip_bounds(axis, value)?;
        if (nw, nh) == (w, h) {
            return Ok(());
        }
        let before = self.draft.clone();
        let len = self.base.len();
        if let Err(e) = self
            .resize_clip(nw as usize, nh as usize)
            .and_then(|_| self.check_clip_size())
        {
            self.base.truncate(len);
            self.originals.remove(&len);
            self.draft = before;
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, Frame, Rgba, codecs::gif::GifEncoder};
    fn sample() -> Result<Vec<u8>> {
        let mut bytes = vec![];
        {
            let mut enc = GifEncoder::new(&mut bytes);
            for (ms, color) in [(100, [255, 0, 0, 255]), (200, [0, 255, 0, 255])] {
                let mut im = RgbaImage::new(12, 8);
                im.put_pixel(1, 1, Rgba(color));
                enc.encode_frame(Frame::from_parts(
                    im,
                    0,
                    0,
                    Delay::from_numer_denom_ms(ms, 1),
                ))?;
            }
        }
        Ok(bytes)
    }
    #[test]
    fn gif_planes_and_timing() -> Result<()> {
        assert!(decode(b"GIF89a").is_err());
        let c = decode(&sample()?)?;
        assert_eq!((c.w, c.h, c.frames, c.delay), (12, 8, 3, 100));
        assert_eq!(c.data[0], 0);
        assert_eq!(c.data[13], 255);
        assert_eq!(&c.data[122..124], &0xf800u16.to_le_bytes());
        assert_eq!(&c.data[410..412], &0x07e0u16.to_le_bytes());
        assert_eq!(&c.data[288..576], &c.data[576..]);
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn gif_editor_roundtrip() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let target = root.join("build").join(format!(
            "gif-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir_all(target.join("Themes"))?;
        let mut e = Editor::open(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/legacy"),
            "Fallout Pip-Boy - Wasteland Monitor",
        )?;
        let n = e.draft.slots.len();
        let initial = e.base.len();
        e.draft.index = e
            .draft
            .slots
            .iter()
            .position(|&i| e.draft.table[i] == 0x84)
            .unwrap();
        let before = e.draft.clone();
        e.delete_widget()?;
        assert_eq!(e.compact()?.0.len(), initial - 58 * 46 * 3 * 10);
        e.draft = before;
        let file = target.join("тест.gif");
        fs::write(&file, sample()?)?;
        assert!(matches!(
            e.event(null_mut(), WM_LBUTTONDOWN, 1, 503, 92, &root)?,
            Action::Tool(Tool::Gif)
        ));
        e.begin_gif(file.clone(), false)?;
        for _ in 0..200 {
            e.finish_gif();
            if e.pending.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(e.draft.slots.len(), n + 1, "{}", e.message);
        fs::remove_file(file)?;
        let id = e.row()[1];
        e.scale_clip(2, 48)?;
        assert_eq!(rect(e.row())[2..], [48, 32]);
        e.event(null_mut(), WM_LBUTTONDOWN, 1, 665, 413, &root)?;
        assert_eq!(e.row()[18], 110);
        let name = e.save_copy(&target)?;
        let mut saved = Editor::open(&target, &name)?;
        assert_eq!(saved.base.len(), initial + 48 * 32 * 3 * 3);
        saved.draft.index = n;
        assert_eq!(saved.row()[1], id);
        assert_eq!(&saved.row()[15..19], &[3, 1, 0, 110]);
        let (buf, map) = theme_inspector::gauges::compile(&saved.base, &saved.draft.mapping)?;
        assert_eq!(buf[22 * 64 + 1], id);
        assert!(buf == fs::read(target.join("Themes").join(&name).join("theme.dat"))?);
        let draw = |ms| theme_inspector::render_at(&buf, &map, None, &["sample"], ms);
        let at = 3 * (160 * 480 + 238);
        assert_ne!(
            draw(0)?.screens[0].0[at..at + 3],
            draw(110)?.screens[0].0[at..at + 3]
        );
        saved.install_clip(decode(&sample()?)?, Some(id))?;
        assert_eq!(saved.draft.slots.len(), n + 1);
        saved.history(false);
        assert_eq!(saved.row()[18], 110);
        saved.delete_widget()?;
        assert_eq!(saved.draft.slots.len(), n);
        assert_eq!(saved.save_copy(&target)?, name);
        assert_eq!(Editor::open(&target, &name)?.draft.slots.len(), n);
        Ok(())
    }
}
