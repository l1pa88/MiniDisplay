use super::*;
use editor::yaml_import::{self, Input, Review};
use std::collections::{BTreeMap, BTreeSet};
enum Event {
    Metadata(BTreeMap<String, Info>),
    Index(usize, Result<Vec<catalog::Entry>>),
    Thumb(String, Result<PathBuf>),
    Review(u64, Result<Review>),
}
struct Live {
    key: String,
    bytes: Vec<u8>,
    mapping: Value,
    start: Instant,
    interval: u32,
}
#[derive(Default)]
struct Info {
    style: String,
    hue: String,
    sensors: String,
    large: bool,
}
impl Info {
    fn from_dir(dir: &Path, name: &str) -> Self {
        let mut v = Self::default();
        let style = name.split(" - ").next().unwrap_or(name);
        v.style = if matches!(
            style,
            "Terminal" | "Motorsport" | "Orbital" | "Studio" | "Neo Tokyo" | "Midnight"
        ) {
            style.into()
        } else if name.contains("Arasaka") {
            "Cyberpunk".into()
        } else if name.contains("Pip-Boy") {
            "Terminal".into()
        } else {
            "Другие".into()
        };
        if let Ok(map) = read_json(&dir.join("mapping.json"))
            && let Some(metrics) = map["metrics"].as_object()
        {
            v.sensors = metrics
                .iter()
                .map(|(key, m)| m["source"].as_str().unwrap_or(key))
                .collect::<Vec<_>>()
                .join(" ");
        }
        if let Ok((bytes, _)) = package(dir) {
            let masks = read_json(&dir.join("mapping.json")).unwrap_or_default();
            v.large = bytes[64..4096].chunks_exact(64).any(|r| {
                if r[0] == 0x92
                    && masks["metrics"].as_object().is_some_and(|m| {
                        m.values().any(|v| {
                            v["tag"] == r[2] && (v["gauge"] == true || !v["plot"].is_null())
                        })
                    })
                {
                    return false;
                }
                matches!(r[0], 0x92 | 0x8e) && {
                    let j = if r[0] == 0x92 { 20 } else { 19 };
                    u16::from_be_bytes([r[j], r[j + 1]]) >= 28
                        && u16::from_be_bytes([r[7], r[8]]) >= 45
                }
            });
        }
        if let Ok(img) = Image::load(&dir.join("preview.png")) {
            let mut bins = [0u64; 7];
            for p in img.data.chunks_exact(4).step_by(5) {
                let [r, g, b] = [p[2], p[1], p[0]].map(i32::from);
                let hi = r.max(g).max(b);
                let d = hi - r.min(g).min(b);
                if hi < 90 {
                    continue;
                }
                let i = if d < 28 {
                    6
                } else if hi == r {
                    if g > r * 2 / 3 {
                        1
                    } else if b > r / 2 {
                        5
                    } else {
                        0
                    }
                } else if hi == g {
                    if b > g * 3 / 4 { 3 } else { 2 }
                } else if r > b / 2 {
                    5
                } else {
                    4
                };
                bins[i] += if i == 6 { 12 } else { d as u64 };
            }
            for (i, s) in [
                "Красный",
                "Жёлтый",
                "Зелёный",
                "Бирюзовый",
                "Синий",
                "Фиолетовый",
                "Белый",
            ]
            .iter()
            .enumerate()
            {
                if bins[i] > 0 && bins[i] * 5 >= *bins.iter().max().unwrap() {
                    v.hue.push_str(s)
                }
            }
        }

        v
    }
}
pub(super) struct Library {
    pub online: bool,
    pub focus: bool,
    query: String,
    fav_only: bool,
    stars: BTreeSet<String>,
    filter: String,
    local: BTreeMap<String, Info>,
    available: BTreeSet<String>,
    entries: Vec<catalog::Entry>,
    repo: usize,
    scanning: bool,
    fetching: bool,
    loading: bool,
    generation: u64,
    thumbs: BTreeMap<String, Option<Image>>,
    inflight: BTreeSet<String>,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    status: String,
    pub review: Option<Review>,
    input: Option<Input>,
    scroll: usize,
    live: Option<Live>,
    pub paused: bool,
}
impl Library {
    pub fn new(root: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            online: false,
            focus: false,
            query: String::new(),
            fav_only: false,
            stars: fs::read(root.join("Favorites.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
            filter: String::new(),
            local: Default::default(),
            available: Default::default(),
            entries: vec![],
            repo: 0,
            scanning: false,
            fetching: false,
            loading: false,
            generation: 0,
            thumbs: Default::default(),
            inflight: Default::default(),
            tx,
            rx,
            status: String::new(),
            review: None,
            input: None,
            scroll: 0,
            live: None,
            paused: false,
        }
    }
    pub fn release(&mut self) {
        self.live = None;
        self.thumbs.clear()
    }
    pub fn deleted(&mut self, root: &Path, name: &str) {
        self.reset(name);
        if self.stars.remove(name) {
            let _ = save(
                &root.join("Favorites.json"),
                &serde_json::to_vec(&self.stars).unwrap(),
            );
        }
    }
    pub fn renamed(&mut self, old: &str, new: &str) {
        self.reset(old);
        if self.stars.remove(old) {
            self.stars.insert(new.into());
        }
    }
    pub fn reset(&mut self, name: &str) {
        self.live = None;
        self.local.remove(name);
        self.status.clear();
    }
    pub fn pending(&self) -> bool {
        self.scanning || self.loading || self.fetching || !self.inflight.is_empty()
    }
    fn index(&mut self, root: PathBuf, refresh: bool) {
        if self.fetching {
            return;
        }
        if !refresh {
            self.entries.clear();
        }
        self.thumbs.clear();
        self.fetching = true;
        let repo = self.repo;
        let tx = self.tx.clone();
        self.status = "Получаем список с GitHub…".into();
        thread::spawn(move || {
            let r = catalog::index(&root, repo, refresh);
            let _ = tx.send(Event::Index(repo, r));
        });
    }
    pub fn prepare(&mut self, root: PathBuf, source: Input, replace: bool) {
        if self.loading {
            return;
        }
        self.input = Some(source.clone());
        self.loading = true;
        self.generation += 1;
        let gen_id = self.generation;
        self.review = None;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let r = std::panic::catch_unwind(|| yaml_import::prepare(&root, source, replace))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Ошибка обработки YAML")));
            let _ = tx.send(Event::Review(gen_id, r));
        });
    }
    fn poll(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Metadata(data) => {
                    self.local.extend(data);
                    self.scanning = false;
                }
                Event::Index(repo, r) => {
                    self.fetching = false;
                    if repo == self.repo {
                        match r {
                            Ok(list) => {
                                self.entries = list;
                                self.status.clear()
                            }
                            Err(e) => self.status = format!("GitHub · {e}"),
                        }
                    }
                }
                Event::Thumb(id, r) => {
                    self.inflight.remove(&id);
                    self.thumbs
                        .insert(id, r.ok().and_then(|p| Image::load(&p).ok()));
                }
                Event::Review(id, r) => {
                    if self.generation != id {
                        continue;
                    }
                    self.loading = false;
                    self.scroll = 0;
                    match r {
                        Ok(v) => {
                            self.review = Some(v);
                            self.status.clear()
                        }
                        Err(e) => self.status = format!("Ошибка · {e:#}"),
                    }
                }
            }
        }
    }
    fn thumb(&mut self, root: &Path, i: usize) -> Option<&Image> {
        let e = &self.entries[i];
        let id = e.source();
        if !self.thumbs.contains_key(&id)
            && self.inflight.len() < 4
            && self.inflight.insert(id.clone())
        {
            let tx = self.tx.clone();
            let root = root.to_owned();
            let e = e.clone();
            let tag = id.clone();
            thread::spawn(move || {
                let r = e.fetch(&root, &e.preview());
                let _ = tx.send(Event::Thumb(tag, r));
            });
        }
        self.thumbs.get(&id)?.as_ref()
    }
    fn key(&self, names: &[String], i: usize) -> String {
        if self.online {
            format!("github:{}/{}", self.repo, self.entries[i].name)
        } else {
            names[i].clone()
        }
    }
    fn matches(&self, names: &[String]) -> Vec<usize> {
        let query = self.query.to_lowercase();
        (0..if self.online {
            self.entries.len()
        } else {
            names.len()
        })
            .filter(|&i| {
                if self.fav_only && !self.stars.contains(&self.key(names, i)) {
                    return false;
                }
                let name = if self.online {
                    &self.entries[i].name
                } else {
                    &names[i]
                };
                if !name.to_lowercase().contains(&query) {
                    return false;
                }
                if self.filter.is_empty() || self.online {
                    return true;
                }
                let Some(v) = self.local.get(name) else {
                    return false;
                };
                match self.filter.as_str() {
                    "Мои" => editor::is_copy(name),
                    "Заводские" => name.starts_with("SmartMonitor"),
                    "Крупные цифры" => v.large,
                    "Датчики доступны" => v.sensors.split_whitespace().all(|k| {
                        k.starts_with("time.")
                            || self.available.contains(
                                k.strip_suffix(".whole")
                                    .or_else(|| k.strip_suffix(".tenths"))
                                    .unwrap_or(k),
                            )
                    }),
                    "CPU" => v.sensors.contains("cpu."),
                    "GPU" => v.sensors.contains("gpu."),
                    "RAM" => v.sensors.contains("ram."),
                    "Погода" => v.sensors.contains("weather."),
                    "Сеть" => v.sensors.contains("network."),
                    "Диск" => v.sensors.contains("system_"),
                    s => v.style == s || v.hue.contains(s),
                }
            })
            .collect()
    }
    pub fn review_open(&self) -> bool {
        self.loading || self.review.is_some()
    }
    fn compare(&self, c: &Canvas) {
        if self.loading {
            c.button(25, 591, 116, "← Назад", false);
            c.text(
                30,
                280,
                884,
                50,
                "Проверяем ресурсы и собираем тему…",
                20,
                GREEN,
                DT_CENTER,
            );
            return;
        }
        let Some(r) = &self.review else { return };
        c.text(25, 84, 890, 30, &r.title, 20, WHITE, 0);
        c.text(25, 115, 890, 22, &r.author, 14, MUTED, 0);
        for (i, (s, path)) in [
            ("Оригинал", r.original.as_ref()),
            ("MiniDisplay   /   480 × 320", r.result.as_ref()),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 25 + 452 * i as i32;
            c.panel(x, 146, 440, 311, 14, PANEL);
            c.text(x, 148, 440, 26, s, 15, GREEN, DT_CENTER);
            if let Some(img) = path.and_then(|p| Image::load(p).ok()) {
                fit(c, &img, x + 10, 174, 420, 280)
            } else {
                c.text(x, 285, 440, 35, "Превью недоступно", 15, MUTED, DT_CENTER)
            }
        }
        for (i, s) in r.notes.iter().skip(self.scroll).take(4).enumerate() {
            c.text(
                26,
                464 + i as i32 * 23,
                888,
                23,
                s,
                14,
                if i == 0 && self.scroll == 0 {
                    GREEN
                } else {
                    WHITE
                },
                0,
            )
        }
        c.text(
            25,
            558,
            885,
            24,
            &format!(
                "{} строк · колесо для прокрутки   /   исходники и отчёт в Imports",
                r.notes.len()
            ),
            13,
            MUTED,
            0,
        );
        c.button(25, 591, 116, "← Назад", false);
        c.button(151, 591, 164, "Исходники", false);
        if r.notes.iter().any(|s| s.contains("нет шрифта")) {
            c.button(325, 591, 289, "Заменить шрифты на Segoe UI", false);
        }
        if r.editor.is_some() {
            c.button(624, 591, 292, "В редактор →", true)
        }
    }
}
fn fit(c: &Canvas, img: &Image, x: i32, y: i32, w: i32, h: i32) {
    let a = img.info.bmiHeader.biWidth;
    let b = img.info.bmiHeader.biHeight.abs();
    let (u, v) = if a * h >= b * w {
        (w, b * w / a)
    } else {
        (a * h / b, h)
    };
    c.image(img, x + (w - u) / 2, y + (h - v) / 2, u, v)
}
impl App {
    pub fn local_page(&mut self) {
        let l = &mut self.library;
        l.online = false;
        l.focus = false;
        l.review = None;
        l.status.clear();
        self.page = l
            .matches(&self.themes)
            .iter()
            .position(|&i| i == self.selected)
            .unwrap_or(0)
            / 6;
    }
    pub fn live_interval(&self) -> u32 {
        if self.gallery || self.library.paused {
            return 1500;
        }
        self.library.live.as_ref().map_or(1000, |v| v.interval)
    }
    pub fn live_preview(&mut self, c: &Canvas, st: &State) -> bool {
        if self.library.paused {
            return false;
        }
        let name = &self.themes[self.selected];
        if self.library.live.as_ref().is_none_or(|v| v.key != *name) {
            let dir = self.root.join("Themes").join(name);
            let (Ok((bytes, _)), Ok(mapping)) =
                (package(&dir), read_json(&dir.join("mapping.json")))
            else {
                return false;
            };
            let interval = bytes[64..4096]
                .chunks_exact(64)
                .filter_map(|r| {
                    let j = match r[0] {
                        0x84 if r[15] > 1 => 17,
                        0x81 if r[18] > 1 => 20,
                        _ => return None,
                    };
                    Some(u16::from_be_bytes([r[j], r[j + 1]]) as u32)
                })
                .min()
                .unwrap_or(1000)
                .clamp(80, 1000);
            self.library.live = Some(Live {
                interval,
                key: name.clone(),
                bytes,
                mapping,
                start: Instant::now(),
            });
        }
        let live = self.library.live.as_ref().unwrap();
        let Ok(photo) = Editor::snapshot(st, &live.mapping) else {
            return false;
        };
        let Ok(mut rendered) = theme_inspector::render_at(
            &live.bytes,
            &live.mapping,
            Some(&photo),
            &["snapshot"],
            live.start.elapsed().as_millis() as u64,
        ) else {
            return false;
        };
        let rgb = rendered.screens.remove(0).0;
        let mut data = Vec::with_capacity(480 * 320 * 4);
        for p in rgb.chunks_exact(3) {
            data.extend([p[2], p[1], p[0], 0])
        }
        c.image(&Image::pixels(480, 320, data), 41, 151, 480, 320);
        true
    }
    pub fn gallery_paint(&mut self, c: &Canvas, st: &State) {
        let l = &mut self.library;
        l.poll();
        if l.filter == "Датчики доступны" {
            l.available = st
                .values
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, v)| v.is_number())
                .map(|(k, _)| k.clone())
                .collect();
        }
        if l.review_open() {
            l.compare(c);
            return;
        }
        if !l.online && !l.filter.is_empty() && !l.scanning {
            let names: Vec<_> = self
                .themes
                .iter()
                .filter(|s| !l.local.contains_key(*s))
                .cloned()
                .collect();
            if !names.is_empty() {
                l.scanning = true;
                let tx = l.tx.clone();
                let root = self.root.join("Themes");
                thread::spawn(move || {
                    let mut map = BTreeMap::new();
                    for name in names {
                        map.insert(name.clone(), Info::from_dir(&root.join(&name), &name));
                    }
                    let _ = tx.send(Event::Metadata(map));
                });
            }
        }
        let list = l.matches(&self.themes);
        let pages = list.len().div_ceil(6).max(1);
        self.page = self.page.min(pages - 1);
        c.panel(25, 88, 257, 38, 10, SOFT);
        let search = if l.focus {
            format!("{}│", l.query)
        } else if l.query.is_empty() {
            "Поиск тем…".into()
        } else {
            l.query.clone()
        };
        c.text(
            37,
            88,
            207,
            38,
            &search,
            15,
            if l.focus { GREEN } else { WHITE },
            0,
        );
        c.text(244, 88, 38, 38, "×", 18, MUTED, DT_CENTER);
        c.button(291, 88, 141, "★ Избранное", l.fav_only);
        c.button(
            441,
            88,
            175,
            if l.online {
                if l.repo == 0 {
                    "Turing ▾"
                } else {
                    "TURZX ▾"
                }
            } else if l.filter.is_empty() {
                "Фильтры ▾"
            } else {
                &l.filter
            },
            false,
        );
        c.button(626, 88, 142, "Локальные", !l.online);
        c.button(777, 88, 141, "GitHub", l.online);
        if list.is_empty() {
            c.text(
                26,
                302,
                892,
                42,
                if l.scanning {
                    "Проверяем темы…"
                } else if l.status.is_empty() {
                    "Темы не найдены"
                } else {
                    &l.status
                },
                17,
                MUTED,
                DT_CENTER,
            )
        }
        let online = l.online;
        for (j, &i) in list.iter().skip(self.page * 6).take(6).enumerate() {
            let x = 25 + (j % 3) as i32 * 302;
            let y = 136 + (j / 3) as i32 * 216;
            let active = !online && self.themes[i] == st.active;
            let fav = self
                .library
                .stars
                .contains(&self.library.key(&self.themes, i));
            c.panel(x, y, 290, 208, 15, if active { GREEN } else { PANEL });
            if online {
                if let Some(img) = self.library.thumb(&self.root, i) {
                    fit(c, img, x + 19, y + 6, 252, 168)
                } else {
                    c.text(
                        x,
                        y + 64,
                        290,
                        34,
                        if self
                            .library
                            .inflight
                            .contains(&self.library.entries[i].source())
                        {
                            "Загружаем…"
                        } else {
                            "Без превью"
                        },
                        14,
                        MUTED,
                        DT_CENTER,
                    )
                }
            } else {
                self.preview(c, i, x + 19, y + 6, 252, 168)
            }
            let label = if online {
                &self.library.entries[i].name
            } else {
                title(&self.themes[i])
            };
            c.text(
                x + 13,
                y + 174,
                236,
                32,
                label,
                15,
                if active { BG } else { WHITE },
                0,
            );
            c.text(
                x + 248,
                y + 172,
                39,
                34,
                if fav { "★" } else { "☆" },
                21,
                if active {
                    BG
                } else if fav {
                    0xffcf61
                } else {
                    MUTED
                },
                DT_CENTER,
            );
        }
        let l = &self.library;
        c.text(26, 562, 890, 26, if l.status.is_empty()&&online{"Выберите тему для проверки совместимости. Портретные макеты доступны только для просмотра."}else{&l.status}, 14, MUTED, 0);
        c.text(
            26,
            591,
            217,
            38,
            &format!("{} тем   ·   {} / {}", list.len(), self.page + 1, pages),
            15,
            MUTED,
            0,
        );
        c.button(250, 591, 115, "Импорт…", false);
        if online {
            c.text(376, 591, 170, 38, "YAML · просмотр", 14, MUTED, DT_CENTER);
            c.button(550, 591, 134, "Обновить", false)
        } else {
            c.button(
                375,
                591,
                155,
                &format!("Черновики · {}", self.drafts),
                false,
            );
            c.button(540, 591, 144, "+ Новая тема", true)
        }
        c.button(694, 591, 104, "← Назад", false);
        c.button(812, 591, 106, "Далее →", false)
    }
}

impl App {
    pub fn page(&mut self, forward: bool) {
        let l = &mut self.library;
        if l.review_open() {
            if let Some(r) = &l.review {
                l.scroll = if forward {
                    (l.scroll + 1).min(r.notes.len().saturating_sub(4))
                } else {
                    l.scroll.saturating_sub(1)
                }
            }
            return;
        }
        let n = l.matches(&self.themes).len().div_ceil(6).max(1);
        self.page = (self.page + if forward { 1 } else { n - 1 }) % n;
        l.thumbs.clear();
        self.images.iter_mut().for_each(|i| *i = None);
    }
    pub fn gallery_key(&mut self, wp: usize) {
        let l = &mut self.library;
        if !l.focus || l.review_open() {
            return;
        }
        match wp {
            8 => {
                l.query.pop();
            }
            13 | 27 => l.focus = false,
            _ => {
                if let Some(c) = char::from_u32(wp as u32)
                    && !c.is_control()
                    && l.query.chars().count() < 50
                {
                    l.query.push(c)
                }
            }
        }
        self.page = 0
    }
    pub fn gallery_click(&mut self, x: i32, y: i32) -> Result<()> {
        let l = &mut self.library;
        if l.loading {
            if x < 145 && (591..630).contains(&y) {
                l.generation += 1;
                l.input = None;
                l.loading = false;
            }
            return Ok(());
        }
        if l.review.is_some() {
            if (591..630).contains(&y) {
                if x < 145 {
                    l.review = None;
                    l.input = None
                } else if x < 320 {
                    let path = l.review.as_ref().unwrap().folder.clone();
                    let mut cmd = std::process::Command::new("explorer.exe");
                    cmd.arg(&path).spawn()?;
                } else if x < 620 {
                    if l.review
                        .as_ref()
                        .is_some_and(|r| r.notes.iter().any(|s| s.contains("нет шрифта")))
                        && let Some(input) = l.input.clone()
                    {
                        l.prepare(self.root.clone(), input, true)
                    }
                } else if let Some(mut ed) = l.review.as_mut().unwrap().editor.take() {
                    ed.checkpoint(&self.root, true);
                    self.editor = Some(ed);
                    l.review = None;
                    l.input = None;
                    self.gallery = false
                }
            }
            return Ok(());
        }
        l.focus = false;
        if (88..127).contains(&y) {
            self.page = 0;
            if !l.fetching {
                l.status.clear();
            }
            match x {
                25..=281 => {
                    if x >= 244 {
                        l.query.clear()
                    }
                    l.focus = true
                }
                291..=431 => l.fav_only = !l.fav_only,
                626..=767 => {
                    l.online = false;
                    l.query.clear()
                }
                777..=918 => {
                    l.online = true;
                    l.query.clear();
                    if l.entries.is_empty() {
                        l.index(self.root.clone(), false)
                    }
                }
                _ => {}
            }
        } else if (136..560).contains(&y) && (25..919).contains(&x) {
            let j = ((y - 136) / 216 * 3 + (x - 25) / 302) as usize;
            if (y - 136) % 216 >= 208 || (x - 25) % 302 >= 290 {
                return Ok(());
            }
            if let Some(&i) = l.matches(&self.themes).get(self.page * 6 + j) {
                if (x - 25) % 302 >= 245 && (y - 136) % 216 >= 170 {
                    let k = l.key(&self.themes, i);
                    if !l.stars.remove(&k) {
                        l.stars.insert(k);
                    }
                    save(
                        &self.root.join("Favorites.json"),
                        &serde_json::to_vec(&l.stars)?,
                    )?;
                } else if l.online {
                    l.prepare(
                        self.root.clone(),
                        Input::Online(l.entries[i].clone()),
                        false,
                    )
                } else {
                    self.selected = i;
                    self.gallery = false;
                    l.paused = false;
                }
            }
        } else if (591..630).contains(&y) {
            if (540..684).contains(&x) {
                if l.online {
                    l.index(self.root.clone(), true)
                } else {
                    self.editor = Some(Editor::blank()?)
                }
            } else if x >= 694 {
                self.page(x >= 812)
            }
        }
        Ok(())
    }
}
pub fn filter(h: HWND) {
    let online = APP_STATE.with_borrow(|a| a.as_ref().unwrap().library.online);
    let items: &[&str] = if online {
        &["Turing · официальные", "TURZX · сообщество"]
    } else {
        &[
            "Все темы",
            "Мои",
            "Заводские",
            "Крупные цифры",
            "Датчики доступны",
            "CPU",
            "GPU",
            "RAM",
            "Диск",
            "Сеть",
            "Погода",
            "Terminal",
            "Motorsport",
            "Orbital",
            "Neo Tokyo",
            "Studio",
            "Midnight",
            "Cyberpunk",
            "Другие",
            "Красный",
            "Жёлтый",
            "Зелёный",
            "Бирюзовый",
            "Синий",
            "Фиолетовый",
            "Белый",
        ]
    };
    let id = unsafe {
        let menu = CreatePopupMenu();
        for (i, s) in items.iter().enumerate() {
            AppendMenuW(menu, MF_STRING, i + 1, wide(s).as_ptr());
        }
        let mut pos = zeroed();
        GetCursorPos(&mut pos);
        let r = TrackPopupMenu(menu, TPM_RETURNCMD, pos.x, pos.y, 0, h, null());
        DestroyMenu(menu);
        r as usize
    };
    if id == 0 {
        return;
    }
    APP_STATE.with_borrow_mut(|a| {
        let app = a.as_mut().unwrap();
        let l = &mut app.library;
        app.page = 0;
        l.focus = false;
        if online {
            if !l.fetching {
                l.repo = id - 1;
                l.query.clear();
                l.index(app.root.clone(), false)
            }
        } else {
            l.filter = if id == 1 {
                String::new()
            } else {
                items[id - 1].into()
            };
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filtered_favorites() {
        let names = vec![
            "Моя тема · График".to_string(),
            "Studio - Ice".to_string(),
            "Studio - Vintage".to_string(),
        ];
        let mut lib = Library::new(Path::new("not_present"));
        lib.query = "ГРА".into();
        assert_eq!(lib.matches(&names), [0]);
        lib.query = "studio".into();
        lib.stars.insert(names[2].clone());
        lib.fav_only = true;
        assert_eq!(lib.matches(&names), [2]);
        lib.fav_only = false;
        lib.filter = "GPU".into();
        lib.local.insert(
            names[1].clone(),
            Info {
                sensors: "gpu.load_percent".into(),
                ..Default::default()
            },
        );
        assert_eq!(lib.matches(&names), [1]);
        lib.filter = "Белый".into();
        assert!(lib.matches(&names).is_empty());
    }
}
