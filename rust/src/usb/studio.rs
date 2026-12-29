use super::*;
use theme_inspector::compiler;
use windows_sys::Win32::UI::Controls::Dialogs::*;

#[derive(Clone, Copy, PartialEq)]
pub(in super::super) enum Tool {
    More,
    Png,
    ReplacePng,
    Clock,
    Format,
    Number,
    Bar,

    Label,
    Background,
    Gif,
    ReplaceGif,
    Font,
}
pub(in super::super) enum Choice {
    Plot(usize, &'static str),
    Command(usize),
    Png(PathBuf),
    Source(&'static str),
    File(PathBuf, u16),
    Label,
}
impl Tool {
    pub(in super::super) fn choose(self, h: HWND) -> Option<Choice> {
        match self {
            Self::More | Self::Clock | Self::Format => return widgets::choose(h, self),
            Self::Number | Self::Bar => {
                return Editor::pick(h, self != Self::Number).map(Choice::Source);
            }
            Self::Label => return Some(Choice::Label),
            _ => {}
        }
        unsafe {
            let mut buffer = [0u16; 4096];
            let mut file: OPENFILENAMEW = zeroed();
            file.lStructSize = std::mem::size_of_val(&file) as u32;
            file.hwndOwner = h;
            file.lpstrFilter = if matches!(self, Self::Gif | Self::ReplaceGif) {
                w!("Анимация GIF\0*.gif\0")
            } else if matches!(self, Self::Png | Self::ReplacePng) {
                w!("PNG\0*.png\0")
            } else if self == Self::Background {
                w!("Изображения (PNG, JPEG, BMP, WebP)\0*.png;*.jpg;*.jpeg;*.bmp;*.webp\0")
            } else {
                w!("TrueType / OpenType\0*.ttf;*.otf\0")
            };
            file.lpstrFile = buffer.as_mut_ptr();
            file.nMaxFile = buffer.len() as u32;
            file.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER | OFN_PATHMUSTEXIST;
            if GetOpenFileNameW(&mut file) == 0 {
                return None;
            }
            let path = PathBuf::from(String::from_utf16_lossy(
                &buffer[..buffer.iter().position(|v| *v == 0)?],
            ));
            let px = if self == Self::Font {
                let menu = CreatePopupMenu();
                for size in [
                    10, 12, 14, 16, 18, 20, 22, 24, 28, 32, 36, 40, 48, 56, 64, 72, 80, 96,
                ] {
                    AppendMenuW(menu, MF_STRING, size, wide(&format!("{size} px")).as_ptr());
                }
                let mut pos = zeroed();
                GetCursorPos(&mut pos);
                let v = TrackPopupMenu(menu, TPM_RETURNCMD, pos.x, pos.y, 0, h, null());
                DestroyMenu(menu);
                if v == 0 {
                    return None;
                }
                v as u16
            } else {
                0
            };
            if matches!(self, Self::Png | Self::ReplacePng) {
                return Some(Choice::Png(path));
            }
            Some(Choice::File(path, px))
        }
    }
}
pub(super) fn asset_pos(kind: u8) -> Option<usize> {
    match kind {
        0x81 => Some(14),
        0x84 | 0x93 | 0x94 => Some(11),
        0x92 => Some(16),
        0x8e => Some(15),
        _ => None,
    }
}
pub(super) fn read_asset(path: &Path) -> Result<Vec<u8>> {
    ensure!(
        fs::metadata(path)?.len() <= 16 * 1024 * 1024,
        "Файл больше 16 МиБ"
    );
    Ok(fs::read(path)?)
}
fn fit_background(bytes: &[u8]) -> Result<Vec<u8>> {
    use image::{DynamicImage, ImageDecoder, ImageReader, imageops::FilterType};
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 40_000_000,
        "Максимум 40 Мп"
    );
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    let (w, h) = (img.width(), img.height());
    let cw = w.min((h * 3 / 2).max(1));
    let ch = h.min((w * 2 / 3).max(1));
    let crop = img.crop_imm((w - cw) / 2, (h - ch) / 2, cw, ch);
    let rgba = crop
        .resize_exact(480, 320, FilterType::Lanczos3)
        .into_rgba8();
    let mut data = Vec::with_capacity(480 * 320 * 2);
    for p in rgba.pixels() {
        let channel = |i: usize| (u16::from(p[i]) * u16::from(p[3]) + 127) / 255;
        let v = ((channel(0) >> 3) << 11) | ((channel(1) >> 2) << 5) | (channel(2) >> 3);
        data.extend(v.to_le_bytes());
    }
    Ok(data)
}
pub(super) fn default_font() -> PathBuf {
    PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
        .join("Fonts/segoeui.ttf")
}
impl Editor {
    pub(super) fn slot(&self) -> usize {
        self.draft.slots[self.draft.index]
    }
    fn id(&self) -> String {
        self.slot().to_string()
    }
    pub(super) fn label_text(&self) -> Option<&str> {
        self.draft.meta["labels"][self.id()]["text"].as_str()
    }
    // Include a trailing native animation in the managed range. Its bytes can
    // then be reclaimed on replacement, without moving any earlier resources.
    pub(super) fn manage_animation_tail(base: &[u8], meta: &mut Value) {
        let Some(mut end) = meta["start"].as_u64().map(|n| n as usize) else {
            return;
        };
        if end != base.len() {
            return;
        }
        loop {
            let tail = out_table(base).find_map(|i| {
                let r = &base[i..i + 64];
                if r[0] != 0x84 || r[15] < 2 {
                    return None;
                }
                let at = u32::from_be_bytes(r[11..15].try_into().ok()?) as usize;
                let [_, _, w, h] = rect(r);
                if at < 4096 || w <= 0 || h <= 0 {
                    return None;
                }
                let size = w as usize * h as usize * r[15] as usize * (2 + usize::from(r[16] != 0));
                if at + size != end {
                    return None;
                }
                Some((at, size))
            });
            let Some((at, size)) = tail else { break };
            if out_table(base).any(|i| {
                asset_pos(base[i]).is_some_and(|p| {
                    let a = u32::from_be_bytes(base[i + p..i + p + 4].try_into().unwrap()) as usize;
                    a > at && a < end || a == at && base[i] != 0x84
                })
            }) {
                break;
            }
            meta["start"] = json!(at);
            meta["sizes"][at.to_string()] = json!(size);
            end = at;
        }
    }
    pub(super) fn compact(&self) -> Result<(Vec<u8>, Value)> {
        self.compact_table(&self.draft.table)
    }
    pub(super) fn compact_table(&self, table: &[u8]) -> Result<(Vec<u8>, Value)> {
        let start = self.draft.meta["start"]
            .as_u64()
            .context("Нет границы ресурсов")? as usize;
        ensure!(
            (4096..=self.base.len()).contains(&start),
            "Неверная граница ресурсов"
        );
        let mut out = self.base[..start].to_vec();
        out[..4096].copy_from_slice(table);
        let mut sizes = json!({});
        let mut relocated = std::collections::BTreeMap::new();
        for row in out_table(table) {
            let Some(pos) = asset_pos(table[row]) else {
                continue;
            };
            let at = row + pos;
            let old = u32::from_be_bytes(table[at..at + 4].try_into()?) as usize;
            if old < start {
                continue;
            }
            let offset = if let Some(&v) = relocated.get(&old) {
                v
            } else {
                let size = self.draft.meta["sizes"][old.to_string()]
                    .as_u64()
                    .context("Нет размера ресурса")? as usize;
                ensure!(
                    size <= 16 * 1024 * 1024 && out.len() + size <= 16 * 1024 * 1024,
                    "Тема больше 16 МиБ"
                );
                let new = out.len() as u32;
                out.extend_from_slice(self.base.get(old..old + size).context("Повреждён ресурс")?);
                sizes[new.to_string()] = json!(size);
                relocated.insert(old, new);
                new
            };
            out[at..at + 4].copy_from_slice(&offset.to_be_bytes());
        }
        Ok((out, sizes))
    }
    pub(super) fn append(&mut self, row: usize, data: &[u8]) -> Result<()> {
        let pos = row + asset_pos(self.draft.table[row]).context("Тип поля")?;
        let off = self.base.len();
        ensure!(
            off + data.len() <= 64 * 1024 * 1024,
            "Сохраните тему и откройте заново"
        );
        self.draft.table[pos..pos + 4].copy_from_slice(&(off as u32).to_be_bytes());
        self.draft.meta["sizes"][off.to_string()] = json!(data.len());
        self.base.extend_from_slice(data);
        Ok(())
    }
    pub(super) fn new_row(&mut self, kind: u8) -> Result<()> {
        let i = (64..4096)
            .step_by(64)
            .rev()
            .find(|&j| self.draft.table[j] != 0)
            .unwrap_or(0)
            + 64;
        let i = if i >= 4096 {
            (192..4096)
                .step_by(64)
                .find(|&j| self.draft.table[j] == 0)
                .unwrap_or(i)
        } else {
            i
        };
        ensure!(i < 4096, "Все 63 позиции заняты");
        let id = ((i / 64) as u8..=63)
            .chain(1..=63)
            .find(|v| !out_table(&self.draft.table).any(|i| self.draft.table[i + 1] == *v))
            .context("Нет номера")?;
        self.draft.table[i..i + 64].fill(0);
        self.draft.table[i] = kind;
        self.draft.table[i + 1] = id;
        self.draft.index = self.draft.slots.len();
        self.draft.slots.push(i);
        self.draft.extra.clear();
        self.reveal();
        Ok(())
    }
    pub(super) fn add_metric(&mut self, bar: bool, key: &str) -> Result<()> {
        let metrics = self.draft.mapping["metrics"]
            .as_object()
            .context("Датчики")?;
        let matched = metrics
            .iter()
            .find(|(k, v)| v["source"].as_str().unwrap_or(k) == key);
        let tag = if matched.is_some() {
            matched.context("Нет привязки")?.1["tag"]
                .as_u64()
                .context("Тег")? as u8
        } else {
            (1u8..=63)
                .find(|t| {
                    *t != 21
                        && !metrics.values().any(|m| m["tag"] == *t)
                        && !self
                            .draft
                            .slots
                            .iter()
                            .any(|i| self.draft.table[i + 2] == *t)
                })
                .context("Нет свободного тега")?
        };
        self.new_row(if bar { 0x8b } else { 0x92 })?;
        let r = self.row_mut();
        r[2] = tag;
        if bar {
            set_rect(r, [180, 151, 120, 18]);
            r[11..18].copy_from_slice(&[1, 0x10, 0x82, 0x6f, 0xd7, 0x53, 0x39]);
        } else {
            set_rect(r, [190, 148, 100, 24]);
            r[11..16].copy_from_slice(&[1, 255, 255, 0, 255]);
            self.number_font(&default_font(), 24)?;
        }
        let shared = self
            .draft
            .slots
            .iter()
            .filter(|&&i| {
                matches!(self.draft.table[i], 0x92 | 0x8b) && self.draft.table[i + 2] == tag
            })
            .count()
            > 1;
        if shared {
            self.message =
                "Поле использует общий датчик. Смена источника затронет связанные поля.".into();
        }
        self.bind(key)
    }
    pub(super) fn number_font(&mut self, path: &Path, px: u16) -> Result<()> {
        let (h, widths, data) = compiler::rasterize(read_asset(path)?, px)?;
        self.append(self.slot(), &data)?;
        let r = self.row_mut();
        r[20..22].copy_from_slice(&h.to_be_bytes());
        for (i, w) in widths.iter().enumerate() {
            r[22 + i * 2..24 + i * 2].copy_from_slice(&w.to_be_bytes());
        }
        let mut p = rect(r);
        p[3] = h.into();
        set_rect(r, p);
        Ok(())
    }
    pub(super) fn background(&mut self, path: &Path) -> Result<()> {
        let pixels = fit_background(&read_asset(path)?)
            .context("Не удалось открыть фон. Выберите PNG, JPEG, BMP или WebP")?;
        let t = &self.draft.table;
        let i = out_table(t)
            .find(|&i| {
                t[i] == 0x84
                    && rect(&t[i..]) == [0, 0, 480, 320]
                    && t[i + 16] == 0
                    && t[i + 15] <= 1
            })
            .or_else(|| out_table(t).find(|&i| t[i] == 0x81))
            .context("Нет фона")?;
        let j = if t[i] == 0x81 { 18 } else { 15 };
        self.draft.table[i + j..i + j + 2].copy_from_slice(&[1, 0]);
        self.append(i, &pixels)
    }

    pub(super) fn label(&mut self, text: &str, path: &Path, px: u16) -> Result<()> {
        ensure!(!text.trim().is_empty(), "Введите текст");
        let bytes = read_asset(path)?;
        let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
            .map_err(anyhow::Error::msg)?;
        ensure!((8..=96).contains(&px), "Размер шрифта от 8 до 96");
        let mut pen = 0f32;
        let (mut top, mut bottom, mut left, mut right) = (0, 0, 0, 0);
        let mut glyphs = vec![];
        for ch in text.chars().take(80) {
            ensure!(
                font.lookup_glyph_index(ch) != 0,
                "В шрифте нет символа {ch}"
            );
            let m = font.metrics(ch, px as f32);
            ensure!(
                m.width <= 480 && m.height <= 320 && m.advance_width <= 480.,
                "Слишком крупный шрифт"
            );
            let x = pen.round() as i32 + m.xmin;
            top = top.max(m.ymin + m.height as i32);
            bottom = bottom.min(m.ymin);
            left = left.min(x);
            right = right.max(x + m.width as i32);
            pen += m.advance_width;
            glyphs.push((x, font.rasterize(ch, px as f32)));
        }
        let (w, h) = (right - left, top - bottom);
        ensure!(
            (1..=480).contains(&w) && (1..=320).contains(&h),
            "Подпись не помещается на экране"
        );
        let mut data = vec![0; (w * h) as usize];
        for (x, (m, mask)) in glyphs {
            let y = top - m.ymin - m.height as i32;
            for (i, v) in mask.iter().enumerate() {
                let k = (y as usize + i / m.width) * w as usize + (x - left) as usize + i % m.width;
                data[k] = data[k].max(*v);
            }
        }
        let [x, y, _, _] = rect(self.row());
        self.append(self.slot(), &data)?;
        set_rect(self.row_mut(), [x, y, w, h]);
        let id = self.id();
        self.draft.meta["labels"][id] = json!({"text":text,"size":px,"font":path});
        Ok(())
    }
    pub(super) fn delete_widget(&mut self) -> Result<()> {
        let i = self.slot();
        let tag = self.row()[2];
        let metric = matches!(self.row()[0], 0x92 | 0x8b);
        self.draft.slots.remove(self.draft.index);
        self.draft.index = self
            .draft
            .index
            .min(self.draft.slots.len().saturating_sub(1));
        self.draft.table.copy_within(i + 64..4096, i);
        self.draft.table[4032..].fill(0);
        self.draft.extra.clear();
        let mut layers = json!({});
        for &j in &self.draft.slots {
            let value = &self.draft.meta["layers"][j.to_string()];
            if value.is_object() {
                layers[(if j > i { j - 64 } else { j }).to_string()] = value.clone();
            }
        }
        self.draft.meta["layers"] = layers;
        let mut labels = json!({});
        for j in &mut self.draft.slots {
            let value = self.draft.meta["labels"][j.to_string()].clone();
            if *j > i {
                *j -= 64
            }
            if value.is_object() {
                labels[j.to_string()] = value;
            }
        }
        self.draft.meta["labels"] = labels;
        self.clean_groups();
        self.reveal();
        if metric
            && !self.draft.slots.iter().any(|&j| {
                matches!(self.draft.table[j], 0x92 | 0x8b) && self.draft.table[j + 2] == tag
            })
        {
            let metrics = self.draft.mapping["metrics"].as_object_mut().unwrap();
            if !metrics.is_empty() {
                metrics.retain(|_, m| m["tag"] != tag);
            }
        }
        Ok(())
    }
    pub(in super::super) fn run_tool(&mut self, tool: Tool, choice: Choice) {
        let before = self.draft.clone();
        let len = self.base.len();
        let result = (|| -> Result<()> {
            match choice {
                Choice::Plot(k, key) => self.plot(k, key)?,
                Choice::Command(k) => self.widget(tool, k)?,
                Choice::Png(path) => self.png(&path, tool == Tool::ReplacePng)?,
                Choice::Source(key) => {
                    self.add_metric(tool != Tool::Number, key)?;
                }
                Choice::Label => {
                    self.new_row(0x93)?;
                    let r = self.row_mut();
                    r[15..18].fill(255);
                    set_rect(r, [194, 150, 90, 20]);
                    self.label("Подпись", &default_font(), 20)?;
                    self.adding_label = true;
                    self.input = Some(String::new());
                }
                Choice::File(path, _)
                    if matches!(tool, Tool::Gif | Tool::More | Tool::ReplaceGif) =>
                {
                    self.begin_gif(path, tool == Tool::ReplaceGif)?
                }
                Choice::File(path, _) if tool == Tool::Background => {
                    self.background(&path)?;
                    self.message =
                        "Фон подогнан под 480 × 320 по центру. Ctrl+Z — вернуть прежний фон."
                            .into();
                }
                Choice::File(path, px) => match self.row()[0] {
                    0x8e => self.clock_font(&path, px)?,
                    0x92 => self.number_font(&path, px)?,
                    0x93 => {
                        let text = self
                            .label_text()
                            .context("Сначала введите текст подписи")?
                            .to_owned();
                        self.label(&text, &path, px)?;
                    }
                    _ => anyhow::bail!("Выберите число или подпись"),
                },
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                if matches!(
                    tool,
                    Tool::Label
                        | Tool::Number
                        | Tool::Bar
                        | Tool::More
                        | Tool::Format
                        | Tool::Clock
                ) {
                    self.focus_selection();
                }
                self.remember(before)
            }
            Err(e) => {
                self.draft = before;
                self.base.truncate(len);
                self.message = format!("{e:#}");
            }
        }
    }
    pub(super) fn edit_text(&mut self, msg: u32, wp: usize, x: i32, y: i32) -> Result<Action> {
        let click = msg == WM_LBUTTONDOWN && (356..395).contains(&y);
        if msg == WM_KEYDOWN && wp == VK_ESCAPE as usize || click && (654..776).contains(&x) {
            self.message.clear();
            self.input = None;
            if self.adding_label {
                self.history(false);
                self.redo.clear();
                self.adding_label = false;
            }
        } else if msg == WM_KEYDOWN && wp == VK_RETURN as usize || click && (788..911).contains(&x)
        {
            let text = self.input.take().unwrap();
            let old = self.draft.clone();
            let meta = &self.draft.meta["labels"][self.id()];
            let px = meta["size"].as_u64().unwrap_or(18) as u16;
            let path=meta["font"].as_str().map(PathBuf::from).filter(|p|{
                use std::path::{Component,Prefix};
                matches!(p.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),Prefix::Disk(_)))
                   && p.is_absolute() && p.extension().is_some_and(|ext|matches!(ext.to_ascii_lowercase().to_str(),Some("ttf"|"otf")))
            }).unwrap_or_else(default_font);
            if let Err(e) = self.label(&text, &path, px) {
                self.input = Some(text);
                return Err(e);
            }
            self.message.clear();
            self.dirty();
            if !self.adding_label {
                self.remember(old);
            }
            self.adding_label = false;
        } else if msg == WM_CHAR {
            self.message.clear();
            let t = self.input.as_mut().unwrap();
            if wp == 8 {
                t.pop();
            } else if let Some(ch) =
                char::from_u32(wp as u32).filter(|c| !c.is_control() && t.chars().count() < 80)
            {
                t.push(ch)
            }
        } else {
            return Ok(Action::Idle);
        }
        Ok(Action::Update)
    }
}
fn out_table(table: &[u8]) -> impl Iterator<Item = usize> + '_ {
    (64..4096).step_by(64).filter(|&i| table[i] != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn label_click_through() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut e = Editor::open(&root, "CyberArasaka-Yellow")?;
        let n = e.draft.slots.len();
        e.run_tool(Tool::Label, Choice::Label);
        assert!(e.input.is_some());
        e.event(null_mut(), WM_LBUTTONDOWN, 1, 550, 93, &root)?;
        assert!(e.grid && e.input.is_none());
        assert_eq!(e.draft.slots.len(), n);
        e.run_tool(Tool::Label, Choice::Label);
        for ch in "Тест".chars() {
            e.event(null_mut(), WM_CHAR, ch as usize, 0, 0, &root)?;
        }
        e.event(null_mut(), WM_LBUTTONDOWN, 1, 900, 450, &root)?;
        assert!(e.input.is_none());
        assert_eq!(e.label_text(), Some("Тест"));
        assert_ne!(&e.row()[15..17], &[255, 255]);
        e.event(null_mut(), WM_LBUTTONDOWN, 1, 735, 190, &root)?;
        e.event(null_mut(), WM_KEYDOWN, VK_ESCAPE as usize, 0, 0, &root)?;
        assert_eq!(e.label_text(), Some("Тест"));
        Ok(())
    }
    #[test]
    fn background_formats() -> Result<()> {
        use image::{ImageFormat, Rgb, RgbImage};
        let src = RgbImage::from_fn(900, 200, |x, _| {
            if (300..600).contains(&x) {
                Rgb([0u8, 255, 0])
            } else {
                Rgb([255, 0, 0])
            }
        });
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::Bmp,
            ImageFormat::WebP,
        ] {
            let mut out = std::io::Cursor::new(vec![]);
            src.write_to(&mut out, format)?;
            let frame = fit_background(out.get_ref())?;
            assert_eq!(frame.len(), 480 * 320 * 2);
            for i in [40, 240, 440] {
                let p = u16::from_le_bytes(frame[2 * i..2 * i + 2].try_into()?);
                assert_eq!(p, 0x07e0);
            }
        }
        assert!(fit_background(b"bad image").is_err());
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn studio_roundtrip() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let target = std::env::temp_dir().join(format!(
            "MiniDisplay-studio-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&target)?;
        fs::create_dir(target.join("Themes"))?;
        let mut e = Editor::open(&root, "CyberArasaka-Yellow")?;
        e.add_metric(false, "gpu.power_w")?;
        e.number_font(&default_font(), 32)?;
        e.add_metric(true, "audio.volume_percent")?;
        e.new_row(0x93)?;
        e.row_mut()[15..18].fill(255);
        set_rect(e.row_mut(), [0, 0, 20, 20]);
        e.label("ТЕСТ 42", &default_font(), 20)?;
        let bg = root.join("themes/CyberArasaka-Yellow/background.png");
        e.background(&bg)?;
        let name = e.save_copy(&target)?;
        let mut copy = Editor::open(&target, &name)?;
        let actual = render(&copy.base, &copy.draft.mapping, None, &["sample"])?;
        e.base[..4096].copy_from_slice(&e.draft.table);
        let expected = render(&e.base, &e.draft.mapping, None, &["sample"])?;
        assert!(actual.screens[0].0 == expected.screens[0].0);
        let n = copy.base.len();
        copy.draft.index = copy.draft.slots.len() - 1;
        assert_eq!(copy.label_text(), Some("ТЕСТ 42"));
        copy.label("ТЕСТ 42", &default_font(), 20)?;
        copy.background(&bg)?;
        assert_eq!(copy.save_copy(&target)?, name);
        let mut again = Editor::open(&target, &name)?;
        assert_eq!(again.base.len(), n);
        assert_eq!(fs::read_dir(target.join("Themes"))?.count(), 1);
        again.draft.index = again.draft.slots.len() - 2;
        again.delete_widget()?;
        assert_eq!(again.label_text(), Some("ТЕСТ 42"));
        again.save_copy(&target)?;
        Editor::open(&target, &name)?;
        fs::remove_dir_all(target)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "collection.rs"]
mod collection;
