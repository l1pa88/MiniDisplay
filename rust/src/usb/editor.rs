#[path = "precision.rs"]
mod precision;
#[path = "projects.rs"]
pub(super) mod projects;
#[path = "widgets.rs"]
mod widgets;
#[path = "yaml_import.rs"]
pub(super) mod yaml_import;
use super::*;
#[path = "animation.rs"]
mod animation;
#[path = "colors.rs"]
mod colors;
#[path = "gauges.rs"]
mod gauges;
#[path = "layers.rs"]
mod layers;
#[path = "resources.rs"]
mod resources;
#[path = "studio.rs"]
mod studio;
#[path = "workspace.rs"]
mod workspace;
pub(super) use studio::Tool;
use theme_inspector::{
    Photo,
    display::{Record, rgb},
    render,
};
const LEFT: i32 = 24;
const TOP: i32 = 112;
const COLORS: [u32; 9] = [
    0xffffff, 0x78ffba, 0x00eaff, 0x509cff, 0xc590ff, 0xff78b5, 0xff4444, 0xff932d, 0xffe627,
];
pub(super) const SOURCES: &[(&str, &str)] = &[
    ("cpu.load_percent", "CPU · загрузка %"),
    ("cpu.temperature_c", "CPU · °C"),
    ("cpu.clock_mhz", "CPU · МГц"),
    ("cpu.power_w", "CPU · Вт"),
    ("cpu.fan_rpm", "CPU · об/мин"),
    ("cpu.max_thread_load_percent", "Поток CPU · макс. %"),
    ("gpu.load_percent", "GPU · загрузка %"),
    ("gpu.temperature_c", "GPU · °C"),
    ("gpu.clock_mhz", "GPU · МГц"),
    ("gpu.power_w", "GPU · Вт"),
    ("gpu.memory_clock_mhz", "VRAM · МГц"),
    ("gpu.memory_used_gib", "VRAM · занято, ГиБ"),
    ("gpu.memory_free_gib", "VRAM · свободно, ГиБ"),
    ("gpu.fan_percent", "GPU · вентилятор %"),
    ("ram.load_percent", "ОЗУ · загрузка %"),
    ("ram.total_gib", "ОЗУ · всего, ГиБ"),
    ("gpu.memory_total_gib", "VRAM · всего, ГиБ"),
    ("ram.used_gib", "ОЗУ · занято, ГиБ"),
    ("ram.available_gib", "ОЗУ · свободно, ГиБ"),
    ("system_volume.used_percent", "Диск C · занято %"),
    ("system_volume.used_gib", "Диск C · занято, ГиБ"),
    ("system_volume.available_gib", "Диск C · свободно, ГиБ"),
    ("system_volume.total_gib", "Диск C · всего, ГиБ"),
    ("system_disk.active_percent", "Диск C · активность %"),
    ("system_disk.temperature_c", "SSD · °C"),
    ("network.download_mbps", "Сеть · приём, Мбит/с"),
    ("network.upload_mbps", "Сеть · отдача, Мбит/с"),
    ("audio.volume_percent", "Громкость %"),
    ("weather.temperature_c", "Погода · °C"),
    ("weather.humidity_percent", "Влажность %"),
    ("weather.wind_mps", "Ветер · м/с"),
    ("time.hour", "Часы"),
    ("time.minute", "Минуты"),
    ("time.second", "Секунды"),
    ("time.year", "Год"),
    ("time.month", "Месяц"),
    ("time.day", "День месяца"),
    ("cpu.clock_average_mhz", "CPU · средняя частота, МГц"),
    ("cpu.clock_core_count", "CPU · ядер в замере"),
    ("gpu.memory_reserved_gib", "VRAM · резерв, ГиБ"),
    ("system_disk.number", "Диск C · номер"),
    ("network.received_gib", "Сеть · получено, ГиБ"),
    ("network.sent_gib", "Сеть · отправлено, ГиБ"),
    ("weather.age_minutes", "Погода · возраст, мин"),
    ("audio.mute_percent", "Без звука · 0 / 100"),
    ("power.total_w", "CPU + GPU · Вт"),
    ("gpu.vram_percent", "VRAM · занято %"),
    ("fps.fps", "FPS · DXGI"),
    ("board.system_c", "Плата · °C"),
    ("board.vrm_c", "VRM · °C"),
    ("board.pch_c", "Чипсет · °C"),
    ("board.socket_c", "Сокет · °C"),
    ("board.pcie_c", "PCIe · °C"),
    ("board.m2_c", "M.2 · °C"),
    ("disk0.temperature_c", "NVMe 0 · °C"),
    ("disk1.temperature_c", "NVMe 1 · °C"),
    ("disk2.temperature_c", "NVMe 2 · °C"),
    ("disk3.temperature_c", "NVMe 3 · °C"),
    ("disk4.temperature_c", "NVMe 4 · °C"),
    ("disk5.temperature_c", "NVMe 5 · °C"),
    ("disk6.temperature_c", "NVMe 6 · °C"),
    ("disk7.temperature_c", "NVMe 7 · °C"),
    ("gpu.fan1_rpm", "GPU 1 · об/мин"),
    ("gpu.fan2_rpm", "GPU 2 · об/мин"),
    ("gpu.fan3_rpm", "GPU 3 · об/мин"),
    ("board.fan1_rpm", "Канал 1 · об/мин"),
    ("board.fan2_rpm", "Канал 2 · об/мин"),
    ("board.fan3_rpm", "Канал 3 · об/мин"),
    ("board.fan4_rpm", "Канал 4 · об/мин"),
    ("board.fan5_rpm", "Канал 5 · об/мин"),
    ("board.fan6_rpm", "Канал 6 · об/мин"),
    ("board.fan7_rpm", "Канал 7 · об/мин"),
    ("board.fan8_rpm", "Канал 8 · об/мин"),
    ("board.fan9_rpm", "Канал 9 · об/мин"),
    ("board.fan10_rpm", "Канал 10 · об/мин"),
    ("board.fan11_rpm", "Канал 11 · об/мин"),
    ("board.fan12_rpm", "Канал 12 · об/мин"),
    ("board.fan13_rpm", "Канал 13 · об/мин"),
    ("custom1.value", "Источник 1 · значение"),
    ("custom1.load_percent", "Источник 1 · %"),
    ("custom2.value", "Источник 2 · значение"),
    ("custom2.load_percent", "Источник 2 · %"),
    ("custom3.value", "Источник 3 · значение"),
    ("custom3.load_percent", "Источник 3 · %"),
    ("custom4.value", "Источник 4 · значение"),
    ("custom4.load_percent", "Источник 4 · %"),
    ("custom5.value", "Источник 5 · значение"),
    ("custom5.load_percent", "Источник 5 · %"),
    ("custom6.value", "Источник 6 · значение"),
    ("custom6.load_percent", "Источник 6 · %"),
];

pub(super) enum Action {
    Idle,
    Update,
    Close,
    KeepDraft,
    Saved(String),
    Export,
    Pick(bool),
    Tool(Tool),
}
#[derive(Clone, PartialEq)]
struct Draft {
    slots: Vec<usize>,
    extra: Vec<usize>,
    meta: Value,
    table: Vec<u8>,
    mapping: Value,
    index: usize,
}
struct Drag {
    origin: [i32; 2],
    rect: [i32; 4],
    resize: bool,
    bounds: Option<[i32; 4]>,
    before: Draft,
}
pub(super) struct Editor {
    name: String,
    personal: bool,
    base: Vec<u8>,
    input: Option<String>,
    adding_label: bool,

    fonts: Vec<[u8; 30]>,
    cache: Option<(Draft, resources::Build)>,
    view: workspace::View,
    layers: layers::Layers,
    journal: projects::Journal,
    precision: precision::Precision,
    draft: Draft,
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    drag: Option<Drag>,
    hex: Option<String>,
    dropper: bool,
    pixels: Vec<u8>,
    part: usize,
    pending: Option<(Option<u8>, std::thread::JoinHandle<Result<animation::Clip>>)>,
    originals: std::collections::BTreeMap<usize, (usize, usize, usize)>,
    animation_start: Instant,
    advanced: bool,
    grid: bool,
    mode: usize,
    confirm: bool,
    pub(super) message: String,
}
pub(super) fn is_copy(name: &str) -> bool {
    name.starts_with("Моя тема · ")
        || name
            .rsplit_once(" · копия ")
            .is_some_and(|(base, n)| !base.is_empty() && n.parse::<u32>().is_ok_and(|v| v > 0))
}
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
fn outline(c: &Canvas, x: i32, y: i32, w: i32, h: i32, color: u32) {
    for (a, b, dx, dy) in [
        (x, y, w, 1),
        (x, y + h, w, 1),
        (x, y, 1, h),
        (x + w, y, 1, h),
    ] {
        c.panel(a, b, dx, dy, 0, color)
    }
}
impl Editor {
    pub(super) fn open(root: &Path, name: &str) -> Result<Self> {
        let dir = root.join("Themes").join(name);
        Self::open_dir(&dir, name)
    }
    fn open_dir(dir: &Path, name: &str) -> Result<Self> {
        let (mut base, _) = package(dir)?;
        let mut mapping = read_json(&dir.join("mapping.json"))?;
        if dir.join("layout.dat").is_file() {
            ensure!(
                fs::metadata(dir.join("layout.dat"))?.len() <= 16777216,
                "Размер проекта"
            );
            base = fs::read(dir.join("layout.dat"))?;
            validate_theme(&base)?;
            mapping = read_json(&dir.join("layout.json"))?;
        }
        let file = dir.join("editor.json");
        let meta = if file.is_file() {
            read_json(&file)?
        } else {
            json!({})
        };
        Self::from_parts(name, base, mapping, meta)
    }
    fn from_parts(name: &str, base: Vec<u8>, mapping: Value, mut meta: Value) -> Result<Self> {
        Map::parse(&serde_json::to_vec(&mapping)?)?;
        let slots: Vec<_> = (64..4096)
            .step_by(64)
            .filter(|&i| {
                matches!(base[i], 0x92 | 0x8e | 0x8b | 0x93)
                    || (base[i] == 0x84
                        && (base[i + 15] > 1
                            || (base[i + 15] == 1 && base[i + 16] == 1 && i > 128)))
            })
            .collect();

        let mut fonts = Vec::<[u8; 30]>::new();
        for &i in &slots {
            let r = Record::parse(&base[i..i + 64])?;
            let [x, y, w, h] = rect(r.raw);
            ensure!(
                x < 480 && y < 320 && x + w > 0 && y + h > 0,
                "Поле вне дисплея"
            );
            if r.raw[0] == 0x92 && !fonts.iter().any(|f| f[4..6] == r.raw[20..22]) {
                fonts.push(r.raw[16..46].try_into()?);
            }
        }
        fonts.sort_by_key(|f| [f[4], f[5]]);
        render(&base, &mapping, None, &["sample"])?;
        let table = base[..4096].to_vec();
        ensure!(meta.is_object(), "Повреждены параметры редактора");
        for key in ["labels", "sizes", "layers"] {
            ensure!(
                meta[key].is_null() || meta[key].is_object(),
                "Неверные данные редактора"
            );
        }
        if !meta["start"].is_u64() {
            meta["start"] = json!(base.len());
        }

        ensure!(
            meta["layers"]
                .as_object()
                .is_none_or(|m| m.values().all(|v| v.is_object())),
            "Повреждён список слоёв"
        );
        Self::manage_animation_tail(&base, &mut meta);
        let mut editor = Self {
            name: name.into(),
            personal: is_copy(name),
            base,
            input: None,
            adding_label: false,

            fonts,
            cache: None,
            view: Default::default(),
            layers: Default::default(),
            journal: Default::default(),
            precision: Default::default(),
            draft: Draft {
                extra: vec![],
                slots,
                meta,
                table,
                mapping,
                index: 0,
            },
            undo: vec![],
            redo: vec![],
            drag: None,
            hex: None,
            dropper: false,
            pixels: vec![],
            part: 0,
            pending: None,
            originals: Default::default(),
            animation_start: Instant::now(),
            advanced: false,
            grid: false,
            mode: 0,
            confirm: false,
            message: String::new(),
        };
        if !editor.draft.slots.is_empty() {
            editor.pick_layer(0, false, false, false);
        }
        Ok(editor)
    }
    fn row(&self) -> &[u8] {
        let i = self.draft.slots[self.draft.index];
        &self.draft.table[i..i + 64]
    }
    fn row_mut(&mut self) -> &mut [u8] {
        let i = self.draft.slots[self.draft.index];
        &mut self.draft.table[i..i + 64]
    }
    fn remember(&mut self, old: Draft) {
        if old.table != self.draft.table
            || old.mapping != self.draft.mapping
            || old.meta != self.draft.meta
        {
            self.dirty();
            if self.undo.len() >= 80 {
                self.undo.remove(0);
            }
            self.undo.push(old);
            self.redo.clear();
        }
    }
    fn source(&self) -> String {
        let r = self.row();
        if r[0] == 0x84 {
            if r[15] == 1 {
                return "PNG · прозрачность".into();
            }
            return format!(
                "{} кадров · {} мс",
                r[15],
                u16::from_be_bytes([r[17], r[18]])
            );
        }
        if r[0] == 0x93 {
            return self.label_text().unwrap_or("Ввести текст…").into();
        }
        if r[0] == 0x8e {
            return theme_inspector::samples::datetime(&r[45..], "sample");
        }
        let metrics = &self.draft.mapping["metrics"];
        for (k, m) in metrics.as_object().unwrap() {
            if m["tag"] == r[2] {
                let key = m["source"].as_str().unwrap_or(k);
                if let Some(label) = scale_label(key) {
                    return label;
                }
                return SOURCES
                    .iter()
                    .find(|s| s.0 == key)
                    .map(|s| s.1)
                    .unwrap_or(key)
                    .into();
            }
        }
        "Выбрать датчик".into()
    }
    fn bind(&mut self, key: &str) -> Result<()> {
        let mut tag = self.row()[2];
        // Changing a numeric field must not send raw units to a shared gauge.
        if self.row()[0] == 0x92
            && !key.ends_with("_percent")
            && self
                .draft
                .slots
                .iter()
                .any(|&i| self.draft.table[i] == 0x8b && self.draft.table[i + 2] == tag)
        {
            ensure!(
                self.row()[46..48] != *b"MD",
                "Сначала верните исходный формат числа"
            );
            let metrics = self.draft.mapping["metrics"]
                .as_object()
                .context("Датчики")?;
            tag = (1u8..=63)
                .find(|t| {
                    *t != 21
                        && !metrics.values().any(|m| m["tag"] == *t)
                        && !self
                            .draft
                            .slots
                            .iter()
                            .any(|i| self.draft.table[i + 2] == *t)
                })
                .context("Нет свободного тега")?;
            self.row_mut()[2] = tag;
        }
        if self.draft.table[64..]
            .chunks_exact(64)
            .any(|r| r[0] == 0x92 && r[2] == tag && r[46..48] == *b"MD")
        {
            let m = self.draft.mapping["metrics"].as_object().unwrap();
            ensure!(
                m.iter()
                    .any(|(s, v)| v["tag"] == tag && v["source"].as_str().unwrap_or(s) == key),
                "Сначала верните исходный формат связанного числа"
            );
        }
        let metrics = self.draft.mapping["metrics"].as_object_mut().unwrap();
        let binding = if let Some(m) = metrics.values_mut().find(|v| v["tag"] == tag) {
            m
        } else {
            ensure!(metrics.len() < 63, "Достигнут предел 63 тегов");
            metrics
                .entry(format!("field_{tag}"))
                .or_insert(json!({"tag":tag}))
        };
        binding["source"] = json!(key);
        binding["signed"] = json!(key == "weather.temperature_c" || key.ends_with(".value"));
        Ok(())
    }
    pub(super) fn snapshot(st: &State, mapping: &Value) -> Result<Photo> {
        let report = Map::parse(&serde_json::to_vec(mapping)?)?.encode(&st.values)?;
        let tags = report
            .iter()
            .flat_map(|r| r[3..].chunks_exact(3).take(r[2] as usize))
            .map(|p| (p[0], i16::from_be_bytes([p[1], p[2]])))
            .collect();
        let [y, m, d, h, min, s, _] = hid::local();
        Ok(Photo {
            tags,
            date: format!("{y:04}-{m:02}-{d:02}"),
            time: format!("{h:02}:{min:02}:{s:02}"),
        })
    }
    pub(super) fn previous_name(&self) -> Option<&str> {
        self.personal.then_some(&self.name)
    }
    fn save_copy(&mut self, root: &Path) -> Result<String> {
        let (layout, sizes) = self.compact()?;
        let build = self.build_device()?;
        let usage = build.report();
        let bytes = build.bytes;
        let mapping = build.mapping;
        validate_theme(&bytes)?;
        let output = render(&bytes, &mapping, None, &["sample", "max"])?;
        let map = serde_json::to_vec_pretty(&mapping)?;
        Map::parse(&map)?;
        let themes = root.join("Themes");
        let name = if self.view.fresh {
            self.fresh_name(&themes)?
        } else if self.personal {
            if let Some(title) = &self.view.renamed {
                ensure!(
                    !title.is_empty()
                        && !title.ends_with('.')
                        && !title
                            .chars()
                            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c)),
                    "Недопустимое имя"
                );
                let new = format!("Моя тема · {title}");
                ensure!(
                    new == self.name
                        || (!themes.join(&new).exists()
                            && !root.join("History").join(&new).exists()),
                    "Имя занято. Выберите другое"
                );
                new
            } else {
                self.name.clone()
            }
        } else {
            (1..=9999)
                .map(|n| {
                    format!(
                        "{} · копия {n}",
                        self.name.split(" · копия ").next().unwrap()
                    )
                })
                .find(|n| !themes.join(n).exists())
                .context("Нет свободного имени")?
        };
        let stage = root.join(format!(
            "edit-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&stage)?;
        let result = (|| -> Result<()> {
            {
                fs::write(
                    stage.join("resources.json"),
                    serde_json::to_vec_pretty(&usage)?,
                )?;
                fs::write(stage.join("layout.dat"), layout)?;
                fs::write(
                    stage.join("layout.json"),
                    serde_json::to_vec_pretty(&self.draft.mapping)?,
                )?;
            }
            fs::write(stage.join("theme.dat"), bytes)?;
            let mut meta = self.draft.meta.clone();
            meta["sizes"] = sizes;
            fs::write(stage.join("editor.json"), serde_json::to_vec_pretty(&meta)?)?;
            fs::write(stage.join("mapping.json"), map)?;
            output.screens[0].save(&stage.join("preview.png"))?;
            fs::write(
                stage.join("report.json"),
                serde_json::to_vec_pretty(&output.warnings)?,
            )?;
            let dest = themes.join(&name);
            if self.personal {
                let old = themes.join(&self.name);
                if name == self.name {
                    self.archive(root, &dest, &stage)?
                } else {
                    ensure!(
                        is_copy(&self.name) && old.is_dir(),
                        "Исходная тема недоступна"
                    );
                    self.archive(root, &old, &stage)?;
                    self.rename_saved(root, &name)?;
                }
            } else {
                fs::rename(&stage, dest)?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&stage);
        }
        result?;
        self.discard_checkpoint();
        Ok(name)
    }
    pub(super) fn preview_interval(&self) -> u32 {
        if self.pending.is_some() {
            return 50;
        }
        self.draft.table[64..]
            .chunks_exact(64)
            .filter_map(|r| {
                let pos = match r[0] {
                    0x84 if r[15] > 1 => 17,
                    0x81 if r[18] > 1 => 20,
                    _ => return None,
                };
                Some(u16::from_be_bytes([r[pos], r[pos + 1]]) as u32)
            })
            .min()
            .map(|ms| ms.clamp(40, 100))
            .unwrap_or(1500)
    }
    fn draw_scene(&mut self, c: &Canvas, st: &State) -> Result<()> {
        self.refresh_build()?;
        let (_, build) = self.cache.as_ref().unwrap();
        build.paint(c);
        let (bytes, mapping) = (&build.bytes, &build.mapping);
        let photo = if self.mode == 3 {
            Some(Self::snapshot(st, mapping)?)
        } else {
            None
        };
        let scene = theme_inspector::render_at(
            bytes,
            mapping,
            photo.as_ref(),
            &[["sample", "zero", "max", "snapshot"][self.mode]],
            self.animation_start.elapsed().as_millis() as u64,
        )?;
        self.pixels.clone_from(&scene.screens[0].0);
        let mut pixels = Vec::with_capacity(480 * 320 * 4);
        for p in scene.screens[0].0.chunks_exact(3) {
            pixels.extend([p[2], p[1], p[0], 0]);
        }
        let clip = workspace::ClipGuard::begin(c);
        let [px, py] = self.view.pan;
        let scaled = |n| self.view.scale(n);
        c.image(
            &Image::pixels(480, 320, pixels),
            LEFT - px,
            TOP - py,
            scaled(480),
            scaled(320),
        );
        if self.dropper {
            return Ok(());
        }
        if self.grid {
            for x in (0..480).step_by(16) {
                for y in (0..320).step_by(16) {
                    c.panel(LEFT + scaled(x) - px, TOP + scaled(y) - py, 2, 2, 0, MUTED)
                }
            }
        }
        if self.draft.slots.is_empty() {
            return Ok(());
        }
        let [a, b, width, height] = self
            .drag
            .as_ref()
            .and_then(|d| d.bounds)
            .unwrap_or_else(|| rect(self.row()));
        let x = scaled(a.max(0));
        let y = scaled(b.max(0));
        let w = scaled((a + width).min(480)) - x;
        let h = scaled((b + height).min(320)) - y;
        let (x, y) = (x - px, y - py);
        if !self.hidden(self.slot()) {
            outline(c, LEFT + x - 1, TOP + y - 1, w + 2, h + 2, GREEN);
        }
        self.multi_outline(c);
        self.draw_guides(c);
        if !self.hidden(self.slot())
            && self.row()[0] != 0x93
            && self.draft.extra.is_empty()
            && !self.locked(self.slot())
        {
            c.panel(LEFT + x + w - 4, TOP + y + h - 4, 10, 10, 2, GREEN);
        }
        drop(clip);
        let prefix = format!("#{} ", self.row()[1]);
        let issues: Vec<_> = scene
            .warnings
            .iter()
            .filter(|s| s.starts_with(&prefix))
            .collect();
        let warning = if self.hidden(self.slot()) {
            "Слой скрыт"
        } else if self.locked(self.slot()) {
            "Слой заблокирован"
        } else if build.baked.contains(&self.slot()) {
            "В фоне только на дисплее"
        } else if issues.iter().any(|s| {
            s.contains("visible pixels") || s.contains("width ") || s.contains("atlas height")
        }) {
            "Цифры выходят за границы поля"
        } else if issues.iter().any(|s| s.contains("outside canvas")) {
            "Поле выходит за край экрана"
        } else if issues.iter().any(|s| s.contains("overlaps")) {
            "Пересечение с другим полем"
        } else if issues.iter().any(|s| s.contains("missing mapping")) {
            "Датчик не привязан"
        } else {
            ""
        };
        if !self.layers.open && self.row()[0] != 0x8b {
            c.text(
                650,
                504,
                267,
                26,
                warning,
                14,
                if build.baked.contains(&self.slot()) {
                    GREEN
                } else {
                    RED
                },
                0,
            );
        }
        Ok(())
    }

    pub(super) fn paint(&mut self, c: &Canvas, st: &State) {
        self.finish_gif();
        c.panel(0, 0, WIDTH, HEIGHT, 0, BG);
        c.button(22, 18, 98, "← Назад", false);
        if self.view.fresh || self.personal {
            c.panel(130, 16, 372, 40, 9, SOFT);
            let name = match &self.view.naming {
                Some(t) if t.is_empty() => "Название темы…".into(),
                Some(t) => format!("{t}│"),
                None => self.edit_title().to_string(),
            };
            c.text(
                141,
                16,
                if self.view.naming.is_some() { 350 } else { 218 },
                40,
                &name,
                17,
                if self.view.naming.is_some() {
                    GREEN
                } else {
                    WHITE
                },
                0,
            );
            if self.view.naming.is_none() {
                c.text(362, 16, 136, 40, "Переименовать", 14, GREEN, DT_CENTER);
            } else if self.view.replace_title {
                c.panel(141, 51, 345, 2, 0, GREEN);
            }
        } else {
            c.text(140, 12, 365, 48, title(&self.name), 19, WHITE, 0);
        }
        c.button(512, 18, 98, "Отмена", false);
        c.button(618, 18, 102, "Повтор", false);
        c.button(
            732,
            18,
            191,
            if self.personal || self.view.fresh {
                "Сохранить"
            } else {
                "Сохранить копию"
            },
            true,
        );
        c.panel(0, 72, WIDTH, 1, 0, SOFT);
        for (x, w, t) in [
            (24, 73, "+ Число"),
            (97, 80, "+ Шкала"),
            (177, 94, "+ Подпись"),
            (271, 88, "Свой фон…"),
            (359, 69, "Шрифт…"),
            (428, 61, "+ Ещё ▾"),
            (489, 48, "+ GIF"),
        ] {
            c.text(x, 76, w, 32, t, 14, GREEN, DT_CENTER);
        }
        c.text(
            537,
            76,
            87,
            34,
            if self.grid {
                "Сетка  ✓"
            } else {
                "Сетка"
            },
            15,
            if self.grid { GREEN } else { MUTED },
            DT_RIGHT,
        );
        self.tabs(c);
        c.panel(638, 105, 288, 480, 14, PANEL);
        if let Err(e) = self.draw_scene(c, st) {
            self.pixels.clear();
            c.text(42, 250, 560, 62, &e.to_string(), 16, RED, DT_CENTER)
        }
        if self.draft.slots.is_empty() {
            for (j, t) in [
                "Чистый холст",
                "480 × 320 пикселей",
                "Выберите «Свой фон…»",
                "или оставьте чёрный фон.",
                "Добавьте число, шкалу,",
                "подпись или GIF сверху.",
                "Ctrl+V вставляет слои",
                "из другой темы.",
            ]
            .iter()
            .enumerate()
            {
                c.text(
                    651,
                    157 + 32 * j as i32 + 18 * (j as i32 / 2),
                    262,
                    30,
                    t,
                    if j == 0 { 20 } else { 15 },
                    if j == 0 { GREEN } else { WHITE },
                    DT_CENTER,
                );
            }
        } else if self.layers.open {
            self.panel_layers(c);
        } else {
            let r = self.row();
            let kind = match r[0] {
                0x84 if r[15] == 1 => "PNG",
                0x84 => "GIF",
                0x92 => "Число",
                0x8b if gauges::ring(r) => "Круг",
                0x8b => "Шкала",
                0x93 => "Текст",
                _ => "Часы",
            };
            let heading = if gauges::ring(r) {
                format!("Круг · {} дел.", self.divisions())
            } else {
                format!(
                    "{kind}   {} / {}",
                    self.draft.index + 1,
                    self.draft.slots.len()
                )
            };
            c.text(654, 106, 160, 40, &heading, 17, WHITE, 0);
            c.button(818, 107, 42, "‹", false);
            c.button(868, 107, 42, "›", false);
            c.text(
                654,
                147,
                260,
                26,
                if self.input.is_some() {
                    "Введите текст подписи"
                } else if r[0] == 0x93 {
                    "Подпись · нажмите для правки"
                } else if r[0] == 0x8e {
                    "Формат · нажмите для смены"
                } else if r[0] == 0x84 {
                    if r[15] == 1 {
                        "Изображение"
                    } else {
                        "Анимация · повтор по кругу"
                    }
                } else {
                    "Источник данных"
                },
                14,
                MUTED,
                0,
            );
            c.panel(654, 176, 256, 38, 12, SOFT);
            if let Some(text) = &self.input {
                outline(c, 654, 176, 256, 38, GREEN);
                let tail: String = text
                    .chars()
                    .skip(text.chars().count().saturating_sub(18))
                    .collect();
                c.text(664, 176, 238, 38, &format!("{tail}│"), 16, WHITE, 0);
            } else {
                c.text(665, 176, 210, 38, &self.source(), 15, WHITE, 0);
            }
            if !matches!(r[0], 0x84 | 0x8e | 0x93) {
                c.text(881, 176, 23, 38, "▾", 16, GREEN, 0)
            }
            for (i, key) in ["X", "Y", "Ширина", "Высота"].iter().enumerate() {
                let x = 654 + i as i32 % 2 * 134;
                let y = 223 + i as i32 / 2 * 64;
                c.text(x, y, 120, 23, key, 14, MUTED, 0);
                c.panel(x, y + 24, 122, 34, 10, SOFT);
                c.text(x, y + 24, 35, 34, "−", 16, GREEN, DT_CENTER);
                c.text(
                    x + 35,
                    y + 24,
                    52,
                    34,
                    &self.number_text(i),
                    16,
                    WHITE,
                    DT_CENTER,
                );
                c.text(x + 87, y + 24, 35, 34, "+", 16, GREEN, DT_CENTER);
            }
            if r[0] == 0x84 {
                if r[15] == 1 {
                    c.button(654, 356, 256, "Заменить PNG…", false);
                } else {
                    c.button(654, 356, 256, "Заменить GIF…", false);
                    c.button(654, 404, 120, "Медленнее", false);
                    c.button(786, 404, 124, "Быстрее", false);
                    c.text(
                        654,
                        448,
                        256,
                        32,
                        &format!(
                            "Цикл · {:.2} с",
                            r[15] as f64 * u16::from_be_bytes([r[17], r[18]]) as f64 / 1000.
                        ),
                        15,
                        MUTED,
                        DT_CENTER,
                    );
                }
                c.button(654, 533, 256, "По центру экрана", false);
            } else if r[0] == 0x8b {
                if self.advanced {
                    self.plot_panel(c)
                } else {
                    self.gauge_controls(c)
                }
            } else {
                if r[0] == 0x93 {
                    if self.input.is_some() {
                        c.button(654, 356, 122, "Отмена", false);
                        c.button(788, 356, 122, "Готово", true);
                    } else {
                        c.button(654, 356, 256, "Изменить текст", false);
                    }
                } else {
                    for (i, label) in ["Слева", "Центр", "Справа"].iter().enumerate()
                    {
                        c.button(654 + i as i32 * 87, 356, 82, label, r[11] == i as u8);
                    }
                }
                self.colors(c);
                if r[0] == 0x92 {
                    c.button(654, 464, 256, "Формат и единицы…", false);
                }
                if r[0] == 0x92 && self.fonts.len() > 1 {
                    c.button(
                        654,
                        533,
                        146,
                        &format!("Шрифт {} px  ↻", u16::from_be_bytes([r[20], r[21]])),
                        false,
                    );
                    c.button(808, 533, 102, "В центр", false);
                } else {
                    c.button(654, 533, 256, "По центру экрана", false);
                }
            }
        }
        for (i, label) in ["Пример", "Нули", "Максимум", "Данные ПК"]
            .iter()
            .enumerate()
        {
            c.button(24 + i as i32 * 151, 536, 143, label, self.mode == i);
        }
        if !self.confirm {
            self.view.tools(c);
        }
        if !self.confirm {
            c.text(
                646,
                585,
                134,
                25,
                if self.journal.saved {
                    "Черновик ✓"
                } else if self.journal.changed.is_some() {
                    "Изменено"
                } else {
                    "Проект"
                },
                14,
                MUTED,
                DT_CENTER,
            );
            c.panel(783, 582, 137, 27, 6, SOFT);
            c.text(783, 582, 137, 27, "Экспорт…", 14, GREEN, DT_CENTER);
        }
        if self.hex.is_some() || self.dropper {
            let hint = if self.dropper {
                "Щёлкните по цвету на холсте   ·   Esc — отменить"
            } else {
                "Введите 6 цифр HEX, например FF8800   ·   Enter — применить   ·   Esc — отменить"
            };
            c.text(24, 611, 902, 33, hint, 16, GREEN, 0);
        } else if self.input.is_some() {
            if self.message.is_empty() {
                c.text(24,611,902,33,"Введите подпись   ·   Enter — готово   ·   Esc — отменить   ·   Щелчок вне поля завершает ввод",16,GREEN,0);
            } else {
                c.text(24, 611, 902, 33, &self.message, 15, RED, 0);
            }
        } else if self.confirm {
            c.text(24, 595, 335, 38, "Что сделать с изменениями?", 16, RED, 0);
            c.button(375, 594, 209, "Оставить черновик", false);
            c.button(598, 594, 148, "Продолжить", false);
            c.button(755, 594, 167, "Сбросить и выйти", false);
        } else {
            let available;
            let hint = if !self.message.is_empty() {
                self.message.as_str()
            } else if let Some(warning) = self.cache.as_ref().and_then(|(_, b)| b.risk()) {
                warning
            } else if self.draft.slots.is_empty() {
                "Колесо — масштаб   ·   Пробел + перетаскивание — обзор   ·   Ctrl+V — вставить"
            } else if self.precision.entry.is_some() {
                "Введите число   ·   Enter применить   ·   Tab следующее поле   ·   Esc отменить"
            } else if self.layers.rename.is_some() {
                "Введите имя слоя  ·  Enter сохранить  ·  Esc отменить"
            } else if self.layers.open {
                "Ctrl + клик  ·  Shift диапазон  ·  Alt один слой  ·  Ctrl+G группа  ·  Ctrl+Shift+G разделить"
            } else if let Some((_, b)) = &self.cache
                && (b.baked.contains(&self.slot()) || b.records >= 29)
            {
                available = b.available();
                &available
            } else {
                "Колесо — масштаб   ·   Пробел — обзор   ·   Alt — без привязки   ·   Клик по числу — ввод"
            };
            c.text(
                24,
                611,
                902,
                33,
                hint,
                15,
                if self.message.starts_with("Тема экспортирована")
                    || self.message.starts_with("Импортировано")
                    || self.message.starts_with("Открыт")
                    || self.message.starts_with("Скопировано")
                    || self.message.starts_with("Вставлено")
                {
                    GREEN
                } else if self.message.is_empty()
                    && self.cache.as_ref().is_none_or(|(_, b)| b.risk().is_none())
                {
                    MUTED
                } else {
                    RED
                },
                0,
            );
        }
    }
    fn next_font(&mut self) {
        let index = self
            .fonts
            .iter()
            .position(|f| f[4..6] == self.row()[20..22])
            .unwrap_or(0);
        let font = self.fonts[(index + 1) % self.fonts.len()];
        self.row_mut()[16..46].copy_from_slice(&font);
        let mut p = rect(self.row());
        p[3] = p[3].max(u16::from_be_bytes([font[4], font[5]]) as i32);
        set_rect(self.row_mut(), p);
    }
    fn select(&mut self, forward: bool) {
        let len = self.draft.slots.len();
        self.pick_layer(
            (self.draft.index + if forward { 1 } else { len - 1 }) % len,
            false,
            false,
            false,
        );
    }
    fn change(&mut self, i: usize, delta: i32) {
        if i < 2 && !self.draft.extra.is_empty() {
            let old = self.draft.clone();
            self.translate(
                &old,
                if i == 0 { delta } else { 0 },
                if i == 1 { delta } else { 0 },
            );
            return;
        }
        let mut p = rect(self.row());
        let max = if i % 2 == 0 { 480 } else { 320 };
        p[0] = p[0].clamp(0, 480 - p[2]);
        p[1] = p[1].clamp(0, 320 - p[3]);
        p[i] = (p[i] + delta).clamp(if i < 2 { 0 } else { 1 }, max - p[(i + 2) % 4]);
        if i >= 2 && gauges::ring(self.row()) {
            gauges::square(&mut p, i);
        }
        set_rect(self.row_mut(), p)
    }
    fn history(&mut self, redo: bool) {
        let (src, dst) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(old) = src.pop() {
            dst.push(std::mem::replace(&mut self.draft, old));
            self.dirty();
            self.reveal();
        }
    }
    fn needs_percent(&self) -> bool {
        self.row()[0] == 0x8b
    }
    pub(super) fn needs_frames(&self) -> bool {
        self.draft.mapping["metrics"].as_object().is_some_and(|m| {
            m.iter().any(|(key, b)| {
                let k = b["source"].as_str().unwrap_or(key);
                k.starts_with("fps.") || k.starts_with("custom")
            })
        })
    }
    pub(super) fn pick(h: HWND, bar: bool) -> Option<&'static str> {
        let id = unsafe {
            let menu = CreatePopupMenu();
            for (g, title) in [
                "CPU и питание",
                "GPU и FPS",
                "Память и диск C",
                "Температуры",
                "Вентиляторы",
                "Сеть, погода и время",
                "Свои источники",
            ]
            .iter()
            .enumerate()
            {
                let sub = CreatePopupMenu();
                let mut used = false;
                for (i, (key, label)) in SOURCES.iter().enumerate() {
                    let group = if key.starts_with("custom") {
                        6
                    } else if key.ends_with("_rpm") || key.contains("fan_") {
                        4
                    } else {
                        match key.split('.').next().unwrap() {
                            "cpu" | "power" => 0,
                            "gpu" | "fps" => 1,
                            "ram" | "system_disk" | "system_volume" => 2,
                            k if k == "board" || k.starts_with("disk") => 3,
                            _ => 5,
                        }
                    };
                    if group == g {
                        let text = if !bar || key.ends_with("_percent") {
                            label.to_string()
                        } else if let Some((_, min, max)) = sensors::range(key) {
                            format!("{label}  [{min}…{max}]")
                        } else {
                            continue;
                        };
                        AppendMenuW(sub, MF_STRING, i + 1, wide(&text).as_ptr());
                        used = true;
                    }
                }
                if used {
                    AppendMenuW(menu, MF_POPUP, sub as usize, wide(title).as_ptr());
                } else {
                    DestroyMenu(sub);
                }
            }
            let mut pos = zeroed();
            GetCursorPos(&mut pos);
            let id = TrackPopupMenu(menu, TPM_RETURNCMD, pos.x, pos.y, 0, h, null());
            DestroyMenu(menu);
            id
        };
        SOURCES.get((id as usize).wrapping_sub(1)).and_then(|item| {
            if bar && !item.0.ends_with("_percent") {
                sensors::range(item.0).map(|r| r.0)
            } else {
                Some(item.0)
            }
        })
    }
    pub(super) fn apply_source(&mut self, key: &str) {
        let old = self.draft.clone();
        match self.bind(key) {
            Ok(()) => {
                self.remember(old);
                self.message = "Источник изменён".into()
            }
            Err(e) => self.message = e.to_string(),
        }
    }
    pub(super) fn note_input(&mut self) {
        if self.input.is_some() || self.view.naming.is_some() || self.layers.rename.is_some() {
            self.dirty()
        }
    }
    pub(super) fn cancel_drag(&mut self) {
        self.view.dragging = None;
        if let Some(drag) = self.drag.take() {
            self.draft = drag.before;
        }
    }
    pub(super) fn event(
        &mut self,
        h: HWND,
        msg: u32,
        wp: usize,
        x: i32,
        y: i32,
        root: &Path,
    ) -> Result<Action> {
        if self.number_event(msg, wp, x, y)? {
            return Ok(Action::Update);
        }
        if !self.confirm && self.title_event(msg, wp, x, y) {
            return Ok(Action::Update);
        }
        if self.rename_event(msg, wp) {
            return Ok(Action::Update);
        }
        if self.workspace_event(h, msg, wp, x, y)? {
            return Ok(Action::Update);
        }
        if matches!(msg, WM_MBUTTONDOWN | WM_MBUTTONUP) {
            return Ok(Action::Idle);
        }
        if !self.draft.slots.is_empty()
            && !self.layers.open
            && self.can_move().is_ok()
            && !self.confirm
            && self.input.is_none()
            && self.drag.is_none()
            && !(self.row()[0] == 0x8b && self.advanced)
            && self.row()[0] != 0x84
            && self.color_event(msg, wp, x, y)?
        {
            return Ok(if matches!(msg, WM_MOUSEMOVE | WM_LBUTTONUP) {
                Action::Idle
            } else {
                Action::Update
            });
        }
        if self.input.is_some() {
            let inside = (654..911).contains(&x) && matches!(y,176..=214|356..=394);
            let outside = msg == WM_LBUTTONDOWN && !inside;
            let save = msg == WM_KEYDOWN
                && wp == VK_S as usize
                && unsafe { GetKeyState(VK_CONTROL as i32) < 0 };
            if !outside && !save {
                return self.edit_text(msg, wp, x, y);
            }
            let cancel = self.input.as_ref().is_some_and(|s| s.trim().is_empty());
            self.edit_text(
                WM_KEYDOWN,
                if cancel { VK_ESCAPE } else { VK_RETURN } as usize,
                0,
                0,
            )?;
            // Process the same click, including drag, save and navigation.
            if cancel && (512..720).contains(&x) && (18..56).contains(&y) {
                return Ok(Action::Update);
            }
        }
        if msg == WM_CHAR {
            return Ok(Action::Idle);
        }
        if msg == WM_MOUSEMOVE || msg == WM_LBUTTONUP {
            let Some(drag) = &self.drag else {
                return Ok(Action::Idle);
            };
            let [ox, oy] = drag.origin;
            let mut p = drag.rect;
            let step = if self.grid { 16 } else { 1 };
            let snap = |v: i32| ((v as f64 / step as f64).round() as i32) * step;
            let dx = self.view.delta(x - ox);
            let dy = self.view.delta(y - oy);
            if dx != 0 || dy != 0 {
                if drag.resize && self.row()[0] == 0x84 {
                    if msg == WM_LBUTTONUP {
                        let d = self.drag.take().unwrap();
                        let axis = if dx.abs() >= dy.abs() { 2 } else { 3 };
                        self.message.clear();
                        self.scale_clip(axis, snap(p[axis] + if axis == 2 { dx } else { dy }))?;
                        self.remember(d.before);
                    } else {
                        let axis = if dx.abs() >= dy.abs() { 2 } else { 3 };
                        let bounds = self
                            .clip_bounds(axis, snap(p[axis] + if axis == 2 { dx } else { dy }))?;
                        self.drag.as_mut().unwrap().bounds = Some(bounds);
                        self.message = format!("GIF · {} × {} пикселей", bounds[2], bounds[3]);
                    }
                    return Ok(Action::Update);
                } else if drag.resize {
                    p[2] = snap(p[2] + dx).clamp(1, 480 - p[0]);
                    p[3] = snap(p[3] + dy).clamp(1, 320 - p[1]);
                    if gauges::ring(self.row()) {
                        gauges::square(&mut p, if dx.abs() >= dy.abs() { 2 } else { 3 });
                    }
                } else {
                    p[0] = snap(p[0] + dx);
                    p[1] = snap(p[1] + dy)
                }
            }
            if !drag.resize
                && !self.grid
                && (dx != 0 || dy != 0)
                && unsafe { GetKeyState(VK_MENU as i32) >= 0 }
            {
                let (delta, guides) = self.snap_move(&drag.before, dx, dy);
                p[0] = drag.rect[0] + delta[0];
                p[1] = drag.rect[1] + delta[1];
                self.precision.lines = guides;
            } else {
                self.precision.lines = [None, None];
            }
            if !drag.resize && !self.draft.extra.is_empty() {
                let old = drag.before.clone();
                self.translate(&old, p[0] - drag.rect[0], p[1] - drag.rect[1]);
            } else if dx == 0 && dy == 0 {
                let i = self.draft.slots[self.draft.index];
                self.draft.table[i + 3..i + 11].copy_from_slice(&drag.before.table[i + 3..i + 11]);
            } else {
                set_rect(self.row_mut(), p);
            }
            if msg == WM_LBUTTONUP {
                let d = self.drag.take().unwrap();
                self.remember(d.before)
            }
            return Ok(Action::Update);
        }
        if self.drag.is_some() {
            return Ok(Action::Idle);
        }
        self.message.clear();
        let key = if msg == WM_KEYDOWN { wp as u16 } else { 0 };
        if self.confirm {
            if msg == WM_LBUTTONDOWN && y >= 594 && x >= 755 {
                return Ok(Action::Close);
            }
            self.confirm = false;
            if msg == WM_LBUTTONDOWN && y >= 594 && (375..584).contains(&x) {
                return Ok(Action::KeepDraft);
            }
            return Ok(Action::Update);
        }
        if key == VK_ESCAPE
            || (msg == WM_LBUTTONDOWN && (18..56).contains(&y) && (22..120).contains(&x))
        {
            if !self.journal.restored
                && self.undo.is_empty()
                && self.view.renamed.is_none()
                && !(self.view.fresh && self.name != "Новая тема")
            {
                return Ok(Action::Close);
            }
            self.confirm = true;
            return Ok(Action::Update);
        }
        let ctrl =
            unsafe { GetKeyState(VK_CONTROL as i32) < 0 } || msg == WM_LBUTTONDOWN && wp & 8 != 0;
        let step = if unsafe { GetKeyState(VK_SHIFT as i32) < 0 }
            || msg == WM_LBUTTONDOWN && wp & 4 != 0
        {
            10
        } else {
            1
        };
        if ctrl && key == VK_Z
            || msg == WM_LBUTTONDOWN && (18..56).contains(&y) && (512..610).contains(&x)
        {
            self.history(false);
            return Ok(Action::Update);
        }
        if ctrl && key == VK_Y
            || msg == WM_LBUTTONDOWN && (18..56).contains(&y) && (618..720).contains(&x)
        {
            self.history(true);
            return Ok(Action::Update);
        }
        if msg == WM_LBUTTONDOWN && (783..920).contains(&x) && (582..610).contains(&y) {
            ensure!(self.pending.is_none(), "Дождитесь загрузки GIF");
            return Ok(Action::Export);
        }
        if ctrl && key == VK_S
            || msg == WM_LBUTTONDOWN && (18..56).contains(&y) && (732..923).contains(&x)
        {
            ensure!(self.pending.is_none(), "Дождитесь загрузки GIF");
            return Ok(Action::Saved(self.save_copy(root)?));
        }
        if !self.draft.slots.is_empty() && self.layer_event(msg, wp, x, y, ctrl, step == 10)? {
            return Ok(Action::Update);
        }
        if msg == WM_LBUTTONDOWN && (76..110).contains(&y) && (24..537).contains(&x) {
            if x >= 359 && x < 428 {
                ensure!(!self.draft.slots.is_empty(), "Выберите число или подпись");
                self.can_move()?;
            }
            if x < 271 || x >= 359 {
                self.layers.open = false;
                self.advanced = false;
            }
            return Ok(Action::Tool(match x {
                24..97 => Tool::Number,
                97..177 => Tool::Bar,
                177..271 => Tool::Label,
                271..359 => Tool::Background,
                359..428 => Tool::Font,
                428..489 => Tool::More,
                _ => Tool::Gif,
            }));
        }
        if self.draft.slots.is_empty() {
            if msg == WM_LBUTTONDOWN && (536..575).contains(&y) && (24..625).contains(&x) {
                self.mode = ((x - 24) / 151) as usize;
            }
            return Ok(Action::Update);
        }
        if (msg == WM_LBUTTONDOWN && (654..911).contains(&x) && (147..581).contains(&y))
            || matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_DELETE)
        {
            self.can_move()?;
        }
        if self.row()[0] == 0x93
            && msg == WM_LBUTTONDOWN
            && (654..911).contains(&x)
            && matches!(y,176..=214|356..=394)
        {
            self.adding_label = false;
            self.input = Some(self.label_text().unwrap_or("").into());
            return Ok(Action::Update);
        }
        let old = self.draft.clone();
        if msg == WM_MOUSEWHEEL {
            self.select(((wp >> 16) as i16) < 0)
        } else if msg == WM_KEYDOWN {
            match key {
                VK_DELETE => {
                    self.remove_selection()?;
                }
                VK_LEFT => self.change(0, -step),
                VK_RIGHT => self.change(0, step),
                VK_UP => self.change(1, -step),
                VK_DOWN => self.change(1, step),
                VK_TAB => self.select(step == 1),
                _ => return Ok(Action::Idle),
            }
        } else if (TOP - 4..TOP + 406).contains(&y) && (LEFT - 4..LEFT + 606).contains(&x) {
            let scaled = |n| self.view.scale(n);
            let [px, py] = self.view.pan;
            let [a, b, w, d] = rect(self.row());
            let resize = !self.hidden(self.slot())
                && !ctrl
                && self.draft.extra.is_empty()
                && !self.locked(self.slot())
                && self.row()[0] != 0x93
                && (x - LEFT + px - scaled(a + w)).abs() <= 7
                && (y - TOP + py - scaled(b + d)).abs() <= 7;
            if !resize {
                let hit = self
                    .draft
                    .slots
                    .iter()
                    .enumerate()
                    .rev()
                    .filter_map(|(idx, &i)| {
                        if self.hidden(i) || self.locked(i) {
                            return None;
                        }
                        let r = &self.draft.table[i..];
                        let [a, b, w, d] = rect(r);
                        let u = x - LEFT + px - scaled(a);
                        let v = y - TOP + py - scaled(b);
                        if !(0..scaled(w)).contains(&u) || !(0..scaled(d)).contains(&v) {
                            return None;
                        }
                        // Let the user pick a number inside a ring without moving the ring.
                        let inner = gauges::ring(r)
                            && (u * 2 - scaled(w)).pow(2) + (v * 2 - scaled(d)).pow(2)
                                < (scaled(w) * 3 / 4).pow(2);
                        Some((idx, inner))
                    })
                    .min_by_key(|(_, inner)| *inner)
                    .map(|(idx, _)| idx);
                let Some(index) = hit else {
                    return Ok(Action::Idle);
                };
                let alt = unsafe { GetKeyState(VK_MENU as i32) < 0 };
                if ctrl
                    || alt
                    || !self.chosen().contains(&self.draft.slots[index])
                    || self.draft.extra.is_empty()
                {
                    self.pick_layer(index, ctrl, false, alt);
                } else {
                    let mut all = self.chosen();
                    self.draft.index = index;
                    all.retain(|&s| s != self.slot());
                    self.draft.extra = all;
                }
                if ctrl {
                    self.layers.open = true;
                    return Ok(Action::Update);
                }
                self.can_move()?;
            }
            self.precision.lines = [None, None];
            self.drag = Some(Drag {
                origin: [x, y],
                rect: rect(self.row()),
                resize,
                bounds: None,
                before: self.draft.clone(),
            });
            unsafe {
                SetCapture(h);
            }
        } else if (76..111).contains(&y) && (537..625).contains(&x) {
            self.grid = !self.grid
        } else if (536..575).contains(&y) && (24..625).contains(&x) {
            self.mode = ((x - 24) / 151) as usize
        } else if (654..911).contains(&x) {
            match y {
                356..=581 if self.row()[0] == 0x8b && self.advanced => self.plot_click(x, y),
                555..=581 if self.row()[0] == 0x8b && (690..874).contains(&x) => {
                    self.advanced = true
                }
                356..=581 if self.row()[0] == 0x8b => self.gauge_click(x, y),
                176..=214 if self.row()[0] == 0x8e => return Ok(Action::Tool(Tool::Clock)),
                356..=394 if self.row()[0] == 0x84 && self.row()[15] == 1 => {
                    return Ok(Action::Tool(Tool::ReplacePng));
                }
                395..=532 if self.row()[0] == 0x84 && self.row()[15] == 1 => {}
                102..=140 if x >= 818 => self.select(x >= 868),
                356..=394 if self.row()[0] == 0x84 => return Ok(Action::Tool(Tool::ReplaceGif)),
                404..=442 if self.row()[0] == 0x84 => {
                    let r = self.row_mut();
                    let ms = u16::from_be_bytes([r[17], r[18]]);
                    let delay = if x < 780 {
                        ms.saturating_add(10)
                    } else {
                        ms.saturating_sub(10).max(40)
                    };
                    r[17..19].copy_from_slice(&delay.to_be_bytes());
                }
                395..=532 if self.row()[0] == 0x84 => {}
                176..=214 if !matches!(self.row()[0], 0x84 | 0x8e) => {
                    return Ok(Action::Pick(self.needs_percent()));
                }
                247..=281 | 311..=345 => {
                    let i = ((y - 247) / 64 * 2 + (x - 654) / 134) as usize;
                    if self.row()[0] == 0x93 && i >= 2 {
                        self.message = "Размер подписи задаёт шрифт".into();
                        return Ok(Action::Update);
                    }
                    let pos = (x - 654) % 134;
                    if (35..87).contains(&pos) {
                        self.precision.entry = Some((i, rect(self.row())[i].to_string(), true));
                        return Ok(Action::Update);
                    }
                    if self.row()[0] == 0x84 && i >= 2 && (pos < 35 || pos >= 87) {
                        self.scale_clip(
                            i,
                            rect(self.row())[i] + if pos < 35 { -step } else { step },
                        )?;
                    } else if pos < 35 {
                        self.change(i, -step)
                    } else if pos >= 87 {
                        self.change(i, step)
                    }
                }
                356..=394 if self.row()[0] != 0x8b => self.row_mut()[11] = ((x - 654) / 87) as u8,
                464..=502 if self.row()[0] == 0x92 => return Ok(Action::Tool(Tool::Format)),
                434..=457 => self.palette(x),
                533..=571 if x < 808 && self.row()[0] == 0x92 && self.fonts.len() > 1 => {
                    self.next_font()
                }
                533..=571 => {
                    let [x, y, w, h] = layers::bounds(&old.table, &self.chosen());
                    self.translate(&old, (480 - w) / 2 - x, (320 - h) / 2 - y)
                }
                _ => {}
            }
        }
        self.remember(old);
        Ok(Action::Update)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn edit_library() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let target = std::env::temp_dir().join(format!(
            "MiniDisplay-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&target)?;
        fs::create_dir(target.join("Themes"))?;
        let mut count = 0;
        for entry in fs::read_dir(root.join("themes"))? {
            let dir = entry?.path();
            if !dir.join("theme.dat").is_file() {
                continue;
            }
            let name = dir.file_name().unwrap().to_str().unwrap();
            let mut e = Editor::open(&root, name).with_context(|| name.to_owned())?;
            let original = e.base.clone();
            for index in 0..e.draft.slots.len() {
                e.draft.index = index;
                if e.row()[0] == 0x92 && e.fonts.len() > 1 {
                    let old = e.draft.clone();
                    e.next_font();
                    e.apply_source("ram.load_percent");
                    e.base[..4096].copy_from_slice(&e.draft.table);
                    render(&e.base, &e.draft.mapping, None, &["max", "sample"])?;
                    Map::parse(&serde_json::to_vec(&e.draft.mapping)?)?;
                    e.draft = old;
                    e.undo.clear();
                }
            }
            e.draft.index = 0;
            let before = e.draft.clone();
            let mut pos = rect(e.row());
            pos[0] = if pos[0] > 0 { 0 } else { 480 - pos[2] };
            set_rect(e.row_mut(), pos);
            let ink = match e.row()[0] {
                0x93 => 15,
                0x84 => 18,
                _ => 12,
            };
            e.row_mut()[ink] ^= 1;
            e.remember(before.clone());
            let changed = e.draft.clone();
            e.history(false);
            assert!(e.draft == before);
            e.history(true);
            assert!(e.draft == changed);
            let copy = e.save_copy(&target).with_context(|| name.to_owned())?;
            let saved = Editor::open(&target, &copy)?;
            assert_eq!(saved.draft.table, changed.table);
            assert_eq!(saved.draft.mapping, changed.mapping);
            assert_eq!(&saved.base[4096..], &original[4096..]);
            assert!(
                target
                    .join("Themes")
                    .join(copy)
                    .join("preview.png")
                    .is_file()
            );
            count += 1;
        }
        fs::remove_dir_all(target)?;
        assert!(count >= 16);
        Ok(())
    }
}

fn scale_label(key: &str) -> Option<String> {
    let base = key.strip_suffix(".scale_percent")?;
    let (_, min, max) = sensors::range(base)?;
    let label = SOURCES.iter().find(|r| r.0 == base)?.1;
    Some(format!("{label} [{min}…{max}]"))
}
#[test]
fn source_preview_coverage() {
    for &(k, _) in SOURCES {
        assert!(theme_inspector::samples::sample(k, "sample").is_ok(), "{k}");
    }
}

