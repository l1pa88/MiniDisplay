use super::super::catalog::{self, Entry};
use super::*;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone)]
pub(in super::super) enum Input {
    File(PathBuf),
    Online(Entry),
}
pub(in super::super) struct Review {
    pub editor: Option<Editor>,
    pub original: Option<PathBuf>,
    pub result: Option<PathBuf>,
    pub notes: Vec<String>,
    pub title: String,
    pub author: String,
    pub folder: PathBuf,
}
struct Assets<'a> {
    root: &'a Path,
    input: &'a Input,
    dir: PathBuf,
    files: BTreeMap<String, PathBuf>,
    total: usize,
}
impl Assets<'_> {
    fn get(&mut self, p: &str) -> Result<PathBuf> {
        ensure!(catalog::safe(p), "Путь вне темы");
        if let Some(v) = self.files.get(p) {
            return Ok(v.clone());
        }
        let ext = p.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        ensure!(
            matches!(
                ext.as_str(),
                "ttf" | "otf" | "png" | "jpg" | "jpeg" | "bmp" | "webp" | "yaml" | "yml"
            ),
            "Формат ресурса"
        );
        ensure!(
            self.files.len() < 48 && self.total < 32 << 20,
            "Лимит ресурсов"
        );
        let font = matches!(ext.as_str(), "ttf" | "otf");
        let file = match self.input {
            Input::Online(e) => {
                let mut path = format!("{}{p}", e.prefix());
                if font && !e.has(&path) {
                    path = format!("res/fonts/{p}")
                }
                e.fetch(self.root, &path)?
            }
            Input::File(yaml) => {
                let base = yaml.parent().context("Нет папки")?.canonicalize()?;
                let mut dirs = vec![base.clone()];
                if font {
                    dirs.push(base.join("res/fonts"));
                    dirs.push(base.join("fonts"));
                    if let Some(res) = base
                        .parent()
                        .filter(|v| v.ends_with("themes"))
                        .and_then(Path::parent)
                        .filter(|v| v.ends_with("res"))
                    {
                        dirs.push(res.join("fonts"))
                    }
                }
                let mut found = None;
                for dir in dirs {
                    let path = if p == "theme.yaml" {
                        yaml.clone()
                    } else {
                        dir.join(p)
                    };
                    if let Ok(q) = path.canonicalize()
                        && q.starts_with(&dir)
                        && q.is_file()
                    {
                        found = Some(q);
                        break;
                    }
                }
                found.context("Файл не найден")?
            }
        };
        let size = fs::metadata(&file)?.len() as usize;
        ensure!(
            size <= 8 << 20 && self.total + size <= 32 << 20,
            "Размер ресурсов"
        );
        self.total += size;
        let dest = self.dir.join("original").join(p);
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::copy(file, &dest)?;
        self.files.insert(p.into(), dest.clone());
        Ok(dest)
    }
}
fn yes(v: &Value) -> bool {
    v == true || v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("true"))
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn n(v: &Value, k: &str, d: i32) -> i32 {
    v[k].as_f64()
        .unwrap_or(d as f64)
        .round()
        .clamp(-10000., 10000.) as i32
}
fn color(v: &Value, d: u32) -> u32 {
    let a: Vec<_> = if let Some(s) = v.as_str() {
        if let Some(hex) = s.strip_prefix('#') {
            return u32::from_str_radix(hex, 16).unwrap_or(d);
        }
        s.split(',')
            .filter_map(|s| s.trim().parse::<u8>().ok())
            .collect()
    } else {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64()?.try_into().ok())
            .collect()
    };
    if a.len() == 3 {
        u32::from_be_bytes([0, a[0], a[1], a[2]])
    } else {
        d
    }
}
fn walk<'a>(v: &'a Value, path: &str, list: &mut Vec<(String, &'a Value)>) {
    if !v["SHOW"].is_null() {
        if yes(&v["SHOW"]) {
            list.push((path.to_owned(), v))
        }
        return;
    }
    if let Some(obj) = v.as_object() {
        for (k, v) in obj {
            if v.is_object() {
                walk(v, &format!("{path}/{k}"), list)
            }
        }
    }
}
fn sensor(path: &str) -> Option<(&'static str, &'static str, i32)> {
    let key = path.trim_start_matches('/').trim_end_matches("/TEXT");
    let key = key
        .strip_suffix("/RADIAL")
        .or_else(|| key.strip_suffix("/LINE_GRAPH"))
        .or_else(|| key.strip_suffix("/GRAPH"))
        .unwrap_or(key);
    Some(match key {
        "CPU/PERCENTAGE" => ("cpu.load_percent", "%", 3),
        "GPU/PERCENTAGE" => ("gpu.load_percent", "%", 3),
        "CPU/MAX_THREAD_USAGE" => ("cpu.max_thread_load_percent", "%", 3),
        "CPU/TEMPERATURE" => ("cpu.temperature_c", "°C", 2),
        "GPU/TEMPERATURE" => ("gpu.temperature_c", "°C", 2),
        "CPU/FREQUENCY" => ("cpu.clock_mhz", "MHz", 4),
        "GPU/FREQUENCY" => ("gpu.clock_mhz", "MHz", 4),
        "GPU/FPS" | "FPS/FPS" => ("fps.fps", "FPS", 3),
        "CPU/POWER" => ("cpu.power_w", "W", 3),
        "GPU/POWER" => ("gpu.power_w", "W", 3),
        "GPU/FAN_SPEED" => ("gpu.fan1_rpm", "RPM", 4),
        "CPU/FAN_SPEED" => ("cpu.fan_rpm", "RPM", 4),
        "GPU/MEMORY_CLOCK" => ("gpu.memory_clock_mhz", "MHz", 5),
        "GPU/MEMORY" | "GPU/MEMORY_USED" => ("gpu.memory_used_gib", "GiB", 2),
        "MEMORY/VIRTUAL/TOTAL" => ("ram.total_gib", "GiB", 2),
        "GPU/MEMORY_TOTAL" => ("gpu.memory_total_gib", "GiB", 2),
        "GPU/MEMORY_FREE" => ("gpu.memory_free_gib", "GiB", 2),
        "MEMORY/VIRTUAL/USED" => ("ram.used_gib", "GiB", 2),
        "MEMORY/VIRTUAL/FREE" => ("ram.available_gib", "GiB", 2),
        "MEMORY/VIRTUAL" | "MEMORY/VIRTUAL/PERCENT_TEXT" => ("ram.load_percent", "%", 3),
        "DISK/USED/PERCENT_TEXT" => ("system_volume.used_percent", "%", 3),
        "DISK/USED" if !path.ends_with("/TEXT") => ("system_volume.used_percent", "%", 3),
        "DISK/USED" => ("system_volume.used_gib", "GiB", 4),
        "DISK/FREE" => ("system_volume.available_gib", "GiB", 4),
        "DISK/TOTAL" => ("system_volume.total_gib", "GiB", 4),
        "DISK/TEMPERATURE" => ("system_disk.temperature_c", "°C", 2),
        "WEATHER/TEMPERATURE" => ("weather.temperature_c", "°C", 3),
        "WEATHER/HUMIDITY" => ("weather.humidity_percent", "%", 3),
        "WEATHER/WIND" => ("weather.wind_mps", "m/s", 2),
        "VOLUME" | "VOLUME/PERCENT_TEXT" => ("audio.volume_percent", "%", 3),
        k if k.starts_with("NET/ETH/") && k.ends_with("/UPLOAD") => {
            ("network.upload_mbps", "Mbps", 4)
        }
        k if k.starts_with("NET/ETH/") && k.ends_with("/DOWNLOAD") => {
            ("network.download_mbps", "Mbps", 4)
        }
        _ => return None,
    })
}
struct Import<'a> {
    assets: Assets<'a>,
    e: Editor,
    notes: BTreeSet<String>,
    scale: f64,
    ox: i32,
    oy: i32,
    replace: bool,
}
impl Import<'_> {
    fn px(&self, n: i32) -> i32 {
        (n as f64 * self.scale).round() as i32
    }
    fn font(&mut self, v: &Value) -> Result<PathBuf> {
        let s = text(v, "FONT").replace('\\', "/");
        ensure!(
            s.to_lowercase().ends_with(".ttf")
                || s.to_lowercase().ends_with(".otf")
                || s.is_empty(),
            "нужен TTF или OTF"
        );
        match self.assets.get(&s) {
            Ok(p) => Ok(p),
            Err(_) if self.replace => {
                self.notes.insert(format!("Segoe UI вместо {s}"));
                Ok(studio::default_font())
            }
            _ => anyhow::bail!("нет шрифта {s}"),
        }
    }
    fn field(&mut self, path: &str, v: &Value) -> Result<()> {
        let mut x = self.ox + self.px(n(v, "X", 0));
        let mut y = self.oy + self.px(n(v, "Y", 0));
        let mut w = self.px(n(v, "WIDTH", 0));
        let mut h = self.px(n(v, "HEIGHT", 0));
        let c = color(&v["FONT_COLOR"], 0xffffff);
        let px = self.px(n(v, "FONT_SIZE", 16)).clamp(8, 96) as u16;
        let stat = path.starts_with("static/");
        let date = path.starts_with("/DATE/");
        ensure!(
            !date || matches!(path, "/DATE/DAY/TEXT" | "/DATE/HOUR/TEXT"),
            "формат даты"
        );
        ensure!(
            !path.starts_with("/NET/WLO/"),
            "Wi-Fi не привязан, используется Ethernet"
        );
        let (key, unit, digits) = if stat || date {
            ("", "", 0)
        } else {
            sensor(path).context("нет привязки")?
        };
        let mut suffix = None;
        if path.starts_with("/NET/ETH/") && !path.ends_with("GRAPH") {
            self.notes.insert("Ethernet · скорость в Мбит/с".into());
        }
        ensure!(
            (0..480).contains(&x) && (0..320).contains(&y),
            "позиция вне экрана"
        );
        if path.ends_with("GRAPH") || path.ends_with("RADIAL") {
            ensure!(
                key.ends_with("_percent")
                    && n(v, "MIN_VALUE", 0) == 0
                    && n(v, "MAX_VALUE", 100) == 100,
                "нужна шкала 0–100%"
            );
            if path.ends_with("RADIAL") {
                let radius = self.px(n(v, "RADIUS", 0));
                ensure!((8..=160).contains(&radius), "радиус");
                w = 2 * radius;
                h = w;
                x -= radius;
                y -= radius;
                self.e.plot(2, key)?;
                let thick = self.px(n(v, "WIDTH", 5)).clamp(1, 150) as u8;
                let r = self.e.row_mut();
                r[61] = 1;
                r[62] = thick;
                for (i, k) in [(43, "ANGLE_START"), (45, "ANGLE_END")] {
                    r[i..i + 2].copy_from_slice(&(n(v, k, 0).rem_euclid(360) as u16).to_be_bytes())
                }
                self.notes
                    .insert("Дуги приближены аппаратными секторами".into());
            } else if path.ends_with("LINE_GRAPH") {
                self.e.plot(0, key)?;
                let r = self.e.row_mut();
                r[50] = 4;
                r[61] = 1;
                r[11] = 0;
                self.notes
                    .insert("График: 4 точки, пик за 10 с, без осей".into());
            } else {
                self.e.add_metric(true, key)?;
                let r = self.e.row_mut();
                r[11] = yes(&v["BAR_OUTLINE"]) as u8;
                self.e.part = 1;
                self.e.apply_color(color(&v["BACKGROUND_COLOR"], 0));
                self.e.part = 2;
                self.e.apply_color(color(&v["BAR_OUTLINE_COLOR"], 0xffffff));
                self.e.row_mut()[11] = yes(&v["BAR_OUTLINE"]) as u8;
                if v["BACKGROUND_IMAGE"].is_string() {
                    self.notes
                        .insert("Внутри прямых шкал фон однотонный".into());
                }
            }
            self.e.part = 0;
            self.e.apply_color(color(
                &v["BAR_COLOR"],
                color(&v["LINE_COLOR"], color(&v["FOREGROUND_COLOR"], 0xffffff)),
            ));
        } else {
            let font = self.font(v)?;
            if stat {
                self.e.new_row(0x93)?;
                self.e.row_mut()[17] = 255;
                let s = v["TEXT"].as_str().context("нет текста")?;
                ensure!(
                    s.chars().count() <= 80 && !s.contains('\n'),
                    "длинная подпись"
                );
                self.e.label(s, &font, px)?;
            } else if date {
                let day = path.contains("/DAY/");
                self.e.widget(Tool::More, if day { 7 } else { 6 })?;
                if !day && text(v, "FORMAT") == "medium" {
                    self.e.widget(Tool::Clock, 1)?
                }
                let bound = self.px(n(v, "WIDTH", 0));
                let mut size = px;
                loop {
                    self.e.clock_font(&font, size)?;
                    let actual = rect(self.e.row())[2];
                    if bound <= 0 || actual <= bound || size <= 8 {
                        break;
                    }
                    size = ((size as i32 * bound / actual) as u16).clamp(8, size - 1);
                }
                if size != px {
                    self.notes
                        .insert(format!("{path}: шрифт {size} px по ширине поля"));
                }
                self.notes
                    .insert("Время и дата в цифровом формате дисплея".into());
            } else {
                self.e.add_metric(false, key)?;
                self.e.number_font(&font, px)?;
                self.e.row_mut()[11] = 2;
                let r = self.e.row();
                let digit = (0..10)
                    .map(|i| u16::from_be_bytes([r[22 + i * 2], r[23 + i * 2]]) as i32)
                    .max()
                    .unwrap();
                w = digit * digits;
                if yes(&v["SHOW_UNIT"]) {
                    suffix = Some((unit, font))
                }
                if key.ends_with("mhz") || key.ends_with("gib") || key.ends_with("mbps") {
                    self.notes.insert(format!("{key} → целые {unit}"));
                }
            }
            self.e.apply_color(c);
            let p = rect(self.e.row());
            if stat || date {
                w = p[2]
            }
            h = p[3];
            let anchor = text(v, "ANCHOR").to_lowercase();
            let align = text(v, "ALIGN");
            let bound = self.px(n(v, "WIDTH", 0));
            let mut sw = 0;
            let at = self.e.slot();
            if let Some((s, f)) = suffix {
                self.e.new_row(0x93)?;
                self.e.row_mut()[17] = 255;
                self.e.label(s, &f, px)?;
                self.e.apply_color(c);
                sw = rect(self.e.row())[2] + 1;
            }
            let full = w + sw;
            if anchor.starts_with('r') {
                x -= full
            } else if anchor.starts_with('m') {
                x -= full / 2
            } else if bound > full {
                if align == "right" {
                    x += bound - full
                } else if align == "center" {
                    x += (bound - full) / 2
                }
            }
            if date && anchor.ends_with('m') && self.px(n(v, "HEIGHT", 0)) > 0 {
                y += (self.px(n(v, "HEIGHT", 0)) - h) / 2;
            } else if anchor.ends_with('m') {
                y -= h / 2
            } else if anchor.ends_with('b') {
                y -= h
            }
            if x + full > 480 {
                self.notes.insert(format!("{path}: сдвиг от края"));
                x = 480 - full
            }
            x = x.max(0);
            y = y.clamp(0, 320 - h);
            if sw > 0 {
                let [_, _, a, b] = rect(self.e.row());
                set_rect(self.e.row_mut(), [x + w + 1, y + h - b, a, b])
            }
            ensure!(full <= 480, "ширина");
            set_rect(&mut self.e.draft.table[at..], [x, y, w, h]);
            return Ok(());
        }
        ensure!(
            w > 0 && h > 0 && x >= 0 && y >= 0 && x + w <= 480 && y + h <= 320,
            "границы холста"
        );
        set_rect(self.e.row_mut(), [x, y, w, h]);
        Ok(())
    }
}
pub(in super::super) fn prepare(root: &Path, input: Input, replace: bool) -> Result<Review> {
    let (name, link) = match &input {
        Input::Online(e) => (e.name.clone(), e.source()),
        Input::File(p) => (
            p.parent()
                .and_then(Path::file_name)
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            "Локальная тема".into(),
        ),
    };
    let dir = root.join("Imports").join(format!(
        "{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let mut assets = Assets {
        root,
        input: &input,
        dir: dir.clone(),
        files: Default::default(),
        total: 0,
    };
    let file = assets.get("theme.yaml")?;
    ensure!(
        fs::metadata(&file)?.len() <= 512 * 1024,
        "YAML больше 512 КиБ"
    );
    let bytes = fs::read(file)?;
    let mut review = Review {
        title: name.clone(),
        author: link.clone(),
        folder: dir.clone(),
        original: assets.get("preview.png").ok(),
        result: None,
        notes: vec![],
        editor: None,
    };
    let result = (|| -> Result<()> {
        ensure!(
            !bytes.split(|&v| v == b'\n').any(|line| line
                .split(|v| v.is_ascii_whitespace() || matches!(v, b'[' | b',' | b'{'))
                .any(|part| part.starts_with(b"*") || part.starts_with(b"&"))),
            "YAML со ссылками или якорями не поддерживается"
        );
        let doc: Value = serde_yaml_ng::from_slice(&bytes)?;
        ensure!(doc.is_object(), "Неизвестный формат темы");
        let author = text(&doc, "author");
        let license = text(&doc, "license");
        review.author = format!(
            "{}   ·   {}   ·   {}",
            if author.is_empty() {
                "Автор не указан"
            } else {
                author
            },
            if license.is_empty() {
                "Лицензия не указана"
            } else {
                license
            },
            match &input {
                Input::Online(e) => catalog::REPOS[e.index.repo],
                _ => "Локальный YAML",
            }
        );
        let display = &doc["display"];
        let bg = &doc["static_images"]["BACKGROUND"];
        ensure!(
            doc["STATS"].is_object(),
            "Нет описания STATS. Макеты с внешним рендерером не поддерживаются"
        );
        let w = n(bg, "WIDTH", n(display, "width", 480));
        let h = n(bg, "HEIGHT", n(display, "height", 320));
        ensure!(
            !text(display, "DISPLAY_ORIENTATION")
                .to_lowercase()
                .contains("portrait")
                && w > h
                && h > 0,
            "Нужна альбомная тема"
        );
        let scale = (480. / w as f64).min(320. / h as f64);
        let (ox, oy) = (
            (480 - (w as f64 * scale).round() as i32) / 2,
            (320 - (h as f64 * scale).round() as i32) / 2,
        );
        let mut t = Import {
            assets,
            e: Editor::blank()?,
            notes: Default::default(),
            scale,
            ox,
            oy,
            replace,
        };
        t.e.name = name.chars().take(64).collect();
        t.e.view.naming = None;
        t.e.draft.meta["origin"] = json!({"url":link,"author":author,"license":license,"yaml_sha256":format!("{:x}",Sha256::digest(&bytes))});
        if scale != 1. {
            t.notes
                .insert(format!("Масштаб {:.0}% · исходник {w} × {h}", scale * 100.));
        }
        let mut canvas = image::RgbaImage::from_pixel(480, 320, image::Rgba([0, 0, 0, 255]));
        if let Some(images) = doc["static_images"].as_object() {
            ensure!(images.len() <= 32, "Не более 32 изображений");
            for (id, v) in images {
                let path = text(v, "PATH");
                let f = match t.assets.get(path) {
                    Ok(f) => f,
                    Err(err) => {
                        ensure!(id != "BACKGROUND", "Нет фона {path}: {err}");
                        t.notes.insert(format!("{id}: нет {path}"));
                        continue;
                    }
                };
                let mut reader = image::ImageReader::open(f)?.with_guessed_format()?;
                let mut lim = image::Limits::default();
                lim.max_alloc = Some(64 << 20);
                lim.max_image_width = Some(4096);
                lim.max_image_height = Some(4096);
                reader.limits(lim);
                let raw = reader.decode()?;
                let (a, b) = (
                    t.px(n(v, "WIDTH", raw.width() as i32)),
                    t.px(n(v, "HEIGHT", raw.height() as i32)),
                );
                ensure!(
                    (1..=960).contains(&a) && (1..=640).contains(&b),
                    "Размер изображения {id}"
                );
                let im = raw
                    .resize_exact(a as u32, b as u32, image::imageops::FilterType::Lanczos3)
                    .to_rgba8();
                image::imageops::overlay(
                    &mut canvas,
                    &im,
                    (ox + t.px(n(v, "X", 0))) as i64,
                    (oy + t.px(n(v, "Y", 0))) as i64,
                );
            }
        } else {
            t.notes.insert("Фон не задан в YAML".into());
        }
        let bg = dir.join("background.png");
        canvas.save(&bg)?;
        t.e.background(&bg)?;
        if review.original.is_none() {
            review.original = Some(bg);
            t.notes
                .insert("Нет preview.png. Слева только исходный фон".into());
        }
        let mut fields = vec![];
        if let Some(labels) = doc["static_text"].as_object() {
            for (k, v) in labels {
                if v["SHOW"].is_null() || yes(&v["SHOW"]) {
                    fields.push((format!("static/{k}"), v))
                }
            }
        }
        walk(&doc["STATS"], "", &mut fields);
        ensure!(fields.len() <= 128, "Больше 128 полей");
        for (path, v) in fields {
            let draft = t.e.draft.clone();
            let len = t.e.base.len();
            if let Err(e) = t.field(&path, v) {
                t.e.draft = draft;
                t.e.base.truncate(len);
                t.notes.insert(format!("Пропуск {path} · {e}"));
            }
        }
        review.notes.extend(t.notes);
        review.notes.sort_by_key(|s| !s.starts_with("Пропуск"));
        if t.e.draft.slots.iter().any(|&i| t.e.draft.table[i] == 0x92) {
            review.notes.push(
                "Показания округлены до целых или усечены · единицы отображаются отдельно".into(),
            );
        }
        ensure!(
            t.e.draft
                .slots
                .iter()
                .any(|&i| matches!(t.e.draft.table[i], 0x8e | 0x8b | 0x92)),
            "Нет динамических полей, импорт отменён"
        );
        let build = t.e.build_device()?;
        let scene = render(&build.bytes, &build.mapping, None, &["sample", "max"])?;
        let pic = dir.join("result.png");
        scene.screens[0].save(&pic)?;
        review.result = Some(pic);
        for s in scene.warnings {
            if s.contains("clipped")
                || s.contains("outside")
                || s.contains("box overlaps") && !s.contains("tag=")
            {
                review.notes.push(s)
            }
        }
        if let Some(s) = build.risk() {
            review.notes.insert(0, s.into())
        }
        review.notes.insert(
            0,
            format!(
                "Слоёв {} · записей {}/31 · значения для примера",
                t.e.draft.slots.len(),
                build.records
            ),
        );
        t.e.draft.meta["origin"]["report"] = json!(review.notes);
        t.e.mode = 0;
        t.e.dirty();
        review.editor = Some(t.e);
        Ok(())
    })();
    if let Err(err) = result {
        review
            .notes
            .insert(0, format!("Импорт недоступен · {err:#}"))
    }
    fs::write(
        dir.join("report.txt"),
        format!(
            "{}\n{}\n{}\n{}",
            name,
            link,
            review.author,
            review.notes.join("\n")
        ),
    )?;
    Ok(review)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "GitHub catalogue integration"]
    fn remote_conversion() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../build/LibraryTest");
        fs::create_dir_all(root.join("Themes"))?;
        for i in 0..2 {
            let list = catalog::index(&root, i, true)?;
            println!("Repo {i}: {}", list.len());
            for e in list.into_iter().filter(|e| {
                matches!(
                    e.name.as_str(),
                    "Landscape6Grid"
                        | "LandscapeEarth"
                        | "LandscapeModernDevice35"
                        | "APEX_01"
                        | "Cyberpunk"
                )
            }) {
                let r = prepare(&root, Input::Online(e), false)?;
                println!(
                    "{} {:?} {:?}",
                    r.title,
                    r.folder.file_name(),
                    r.notes.iter().take(2).collect::<Vec<_>>()
                );
                ensure!(r.original.is_some(), "No preview");
                if r.title.starts_with("Landscape") {
                    let mut ed = r.editor.context("missing result")?;
                    let name = ed.save_copy(&root)?;
                    Editor::open(&root, &name)?;
                } else {
                    assert!(r.editor.is_none())
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn local_yaml_review() -> Result<()> {
    let root = std::env::temp_dir().join(format!(
        "md-yaml-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir_all(&root)?;
    let file = root.join("local.yml");
    fs::write(
        &file,
        "display: {DISPLAY_ORIENTATION: landscape}
STATS:
  CPU:
    PERCENTAGE:
      TEXT: {SHOW: true, X: 24, Y: 40, FONT: missing.ttf, FONT_SIZE: 24}
      GRAPH: {SHOW: true, X: 24, Y: 88, WIDTH: 200, HEIGHT: 20}
  NET:
    WLO:
      UPLOAD:
        TEXT: {SHOW: true, X: 24, Y: 130, FONT: missing.ttf}
",
    )?;
    let plain = prepare(&root, Input::File(file.clone()), false)?;
    assert!(plain.notes.iter().any(|s| s.contains("Wi-Fi")));
    assert_eq!(plain.editor.unwrap().draft.slots.len(), 1);
    assert_eq!(
        fs::read(plain.folder.join("original/theme.yaml"))?,
        fs::read(&file)?
    );
    let fallback = prepare(&root, Input::File(file), true)?;
    assert_eq!(fallback.editor.unwrap().draft.slots.len(), 2);
    Ok(())
}
