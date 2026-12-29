#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
#[path = "catalog.rs"]
mod catalog;
#[path = "editor.rs"]
mod editor;
#[path = "library.rs"]
mod library;
#[path = "monitor.rs"]
mod monitor;
#[path = "settings.rs"]
mod settings;
use editor::{Editor, projects};
pub(super) use projects::repair;
use std::{
    cell::RefCell,
    mem::zeroed,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};
const WIDTH: i32 = 944;
const HEIGHT: i32 = 648;
const TRAY: u32 = WM_APP + 10;
const OPEN: u32 = WM_APP + 11;
const BG: u32 = 0x101419;
const PANEL: u32 = 0x1b222b;
const SOFT: u32 = 0x293440;
const WHITE: u32 = 0xeaf0f6;
const MUTED: u32 = 0xa2b1c2;
const GREEN: u32 = 0x6ce1bc;
const RED: u32 = 0xff9889;
const CLASS: *const u16 = w!("MiniDisplay2.Main");
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn bgr(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
pub fn alert(s: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(s).as_ptr(),
            w!("MiniDisplay 2.1"),
            MB_ICONERROR,
        );
    }
}
pub fn activate_existing() -> bool {
    unsafe {
        let h = FindWindowW(CLASS, null());
        if h.is_null() {
            false
        } else {
            PostMessageW(h, OPEN, 0, 0);
            true
        }
    }
}
struct Image {
    info: BITMAPINFO,
    data: Vec<u8>,
}
impl Image {
    fn load(path: &Path) -> Result<Self> {
        let mut decoder = png::Decoder::new(std::io::BufReader::new(fs::File::open(path)?));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info()?;
        let (w, h) = reader.info().size();
        ensure!(w > 0 && h > 0 && w <= 2048 && h <= 2048, "preview size");
        let mut bytes = vec![0; reader.output_buffer_size().context("preview")?];
        let frame = reader.next_frame(&mut bytes)?;
        let mut data = Vec::with_capacity((w * h * 4) as usize);
        for p in bytes[..frame.buffer_size()].chunks_exact(frame.color_type.samples()) {
            if p.len() >= 3 {
                data.extend([p[2], p[1], p[0], 0])
            } else {
                data.extend([p[0], p[0], p[0], 0])
            }
        }
        Ok(Self::pixels(w, h, data))
    }
    fn pixels(w: u32, h: u32, data: Vec<u8>) -> Self {
        let mut info: BITMAPINFO = unsafe { zeroed() };
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w as i32;
        info.bmiHeader.biHeight = -(h as i32);
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biPlanes = 1;
        Self { info, data }
    }
}
struct Canvas(HDC);
impl Canvas {
    fn panel(&self, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32) {
        unsafe {
            let brush = CreateSolidBrush(bgr(color));
            let old = SelectObject(self.0, brush);
            let pen = SelectObject(self.0, GetStockObject(NULL_PEN));
            RoundRect(self.0, x, y, x + w + 1, y + h + 1, r, r);
            SelectObject(self.0, pen);
            SelectObject(self.0, old);
            DeleteObject(brush);
        }
    }
    fn text(&self, x: i32, y: i32, w: i32, h: i32, s: &str, size: i32, color: u32, flags: u32) {
        unsafe {
            let f = CreateFontW(
                -size,
                0,
                0,
                0,
                if size >= 16 || flags == DT_CENTER {
                    600
                } else {
                    400
                },
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                w!("Segoe UI"),
            );
            let old = SelectObject(self.0, f);
            SetBkMode(self.0, TRANSPARENT as i32);
            SetTextColor(self.0, bgr(color));
            let mut rect = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            DrawTextW(
                self.0,
                wide(s).as_ptr(),
                -1,
                &mut rect,
                flags | DT_NOPREFIX | DT_SINGLELINE | DT_END_ELLIPSIS | DT_VCENTER,
            );
            SelectObject(self.0, old);
            DeleteObject(f);
        }
    }
    fn button(&self, x: i32, y: i32, width: i32, s: &str, active: bool) {
        self.panel(x, y, width, 38, 14, if active { GREEN } else { SOFT });
        self.text(
            x,
            y,
            width,
            38,
            s,
            15,
            if active { BG } else { WHITE },
            DT_CENTER,
        )
    }
    fn image(&self, img: &Image, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            SetStretchBltMode(self.0, HALFTONE);
            StretchDIBits(
                self.0,
                x,
                y,
                w,
                h,
                0,
                0,
                img.info.bmiHeader.biWidth,
                -img.info.bmiHeader.biHeight,
                img.data.as_ptr().cast(),
                &img.info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
}
struct App {
    editor: Option<Editor>,
    drafts: usize,
    deleting: bool,
    budget_warning: Option<String>,
    root: PathBuf,
    themes: Vec<String>,
    images: Vec<Option<Image>>,
    selected: usize,
    page: usize,
    gallery: bool,
    monitor: usize,
    dim: i32,
    fade: i32,
    options: bool,
    location: settings::Location,
    library: library::Library,
    shared: Shared,
    tx: mpsc::Sender<Command>,
    brightness: i32,
    after: i32,
    drag: bool,
    demo: bool,
    icon: HICON,
    taskbar: u32,
    paired: bool,
}
fn title(name: &str) -> &str {
    name.strip_prefix("SmartMonitor - ")
        .unwrap_or(name)
        .trim_end_matches(" - RGB565 Artwork")
}
fn number(v: &Value, key: &str, suffix: &str) -> String {
    v[key]
        .as_f64()
        .map(|n| format!("{n:.0}{suffix}"))
        .unwrap_or_else(|| "—".into())
}
impl App {
    fn preview(&mut self, c: &Canvas, i: usize, x: i32, y: i32, w: i32, h: i32) {
        if self.images[i].is_none() {
            self.images[i] = Image::load(
                &self
                    .root
                    .join("Themes")
                    .join(&self.themes[i])
                    .join("preview.png"),
            )
            .ok()
        }
        if let Some(img) = &self.images[i] {
            c.image(img, x, y, w, h)
        } else {
            c.text(x, y, w, h, "Нет превью", 15, MUTED, DT_CENTER)
        }
    }
    fn paint(&mut self, c: &Canvas) {
        sensors::VIEW.store(
            self.monitor == 1
                || self.monitor == 4
                || self.editor.as_ref().is_some_and(Editor::needs_frames),
            std::sync::atomic::Ordering::Relaxed,
        );
        let st = self.shared.lock().unwrap().clone();
        if let Some(editor) = &mut self.editor {
            editor.paint(c, &st);
            return;
        }
        c.panel(0, 0, WIDTH, HEIGHT, 0, BG);
        unsafe {
            DrawIconEx(c.0, 26, 21, self.icon, 36, 36, 0, null_mut(), DI_NORMAL);
        }
        c.text(73, 16, 215, 44, "MiniDisplay", 24, WHITE, 0);
        c.text(218, 19, 43, 42, "2.1", 15, MUTED, 0);
        for (i, s) in ["Обзор", "Темы", "Датчики", "Настройки"].iter().enumerate()
        {
            let x = 264 + 116 * i as i32;
            let active = i
                == if self.options {
                    3
                } else if self.monitor > 0 {
                    2
                } else {
                    self.gallery as usize
                };
            if active {
                c.panel(x, 19, 114, 40, 16, SOFT)
            }
            c.text(
                x,
                19,
                114,
                40,
                s,
                16,
                if active { GREEN } else { MUTED },
                DT_CENTER,
            );
        }
        let (label, color) = if self.demo {
            ("Демо", MUTED)
        } else if st.busy {
            ("Загрузка…", GREEN)
        } else if !st.error.is_empty() {
            ("Ошибка", RED)
        } else if st.packets > 0 {
            ("Подключён", GREEN)
        } else {
            ("Подключение", MUTED)
        };
        c.text(715, 17, 178, 42, label, 15, color, DT_RIGHT);
        c.panel(906, 34, 10, 10, 10, color);
        c.panel(0, 76, WIDTH, 1, 0, SOFT);
        if self.options {
            self.options_paint(c, &st);
            return;
        }
        if self.monitor > 0 {
            self.monitor_paint(c, &st);
            return;
        }
        if self.gallery {
            self.gallery_paint(c, &st);
            return;
        }
        c.panel(25, 96, 512, 414, 22, PANEL);
        let active = self.themes[self.selected] == st.active
            && !st.pending
            && !st.notice.starts_with("Ошибка темы");
        c.text(
            42,
            104,
            354,
            42,
            title(&self.themes[self.selected]),
            19,
            WHITE,
            0,
        );
        let live = self.live_preview(c, &st);
        if !live {
            self.preview(c, self.selected, 41, 151, 480, 320);
        }
        c.panel(401, 105, 122, 40, 8, SOFT);
        c.text(
            401,
            105,
            122,
            40,
            if live {
                if active {
                    "● ПК · активна"
                } else {
                    "● Данные ПК"
                }
            } else {
                "Пример"
            },
            14,
            if live { GREEN } else { MUTED },
            DT_CENTER,
        );

        if self.deleting {
            c.text(
                42,
                472,
                230,
                35,
                "Удалить тему из библиотеки?",
                14,
                WHITE,
                0,
            );
            c.text(290, 472, 100, 35, "Отмена", 15, MUTED, DT_CENTER);
            c.text(395, 472, 122, 35, "Удалить", 15, RED, DT_CENTER);
        } else {
            {
                c.text(
                    42,
                    472,
                    150,
                    35,
                    if self.themes[self.selected] == st.active {
                        "Активная тема"
                    } else {
                        "Удалить тему"
                    },
                    14,
                    if self.themes[self.selected] == st.active {
                        MUTED
                    } else {
                        RED
                    },
                    0,
                );
            }
            c.text(197, 472, 146, 35, "История…", 15, GREEN, DT_CENTER);
            c.text(361, 472, 154, 35, "Редактировать  →", 15, GREEN, DT_RIGHT);
        }
        c.panel(555, 96, 363, 414, 22, PANEL);
        c.text(576, 104, 300, 42, "Сейчас на ПК", 19, WHITE, 0);
        let v = &st.values;
        let n = |key, s| number(v, key, s);
        let rows = [
            (
                "Процессор",
                format!(
                    "{}    {}",
                    n("cpu.load_percent", "%"),
                    n("cpu.temperature_c", " °C")
                ),
            ),
            (
                "Видеокарта",
                format!(
                    "{}    {}",
                    n("gpu.load_percent", "%"),
                    n("gpu.temperature_c", " °C")
                ),
            ),
            ("ОЗУ", n("ram.used_gib", " ГиБ")),
            (
                "Видеопамять",
                v["gpu.memory_used_gib"]
                    .as_f64()
                    .map(|a| format!("{a:.1} ГиБ"))
                    .unwrap_or("—".into()),
            ),
            (
                "Диск C:",
                format!(
                    "{}    {}",
                    n("system_volume.used_percent", "%"),
                    n("system_disk.temperature_c", " °C")
                ),
            ),
            (
                "Сеть, Мбит/с",
                format!(
                    "↓ {}    ↑ {}",
                    n("network.download_mbps", ""),
                    n("network.upload_mbps", "")
                ),
            ),
            (
                "CPU / GPU",
                format!("{}    {}", n("cpu.power_w", " Вт"), n("gpu.power_w", " Вт")),
            ),
            ("Вентилятор CPU", n("cpu.fan_rpm", " об/мин")),
            (
                "Погода",
                format!(
                    "{}    {}",
                    n("weather.temperature_c", " °C"),
                    n("weather.humidity_percent", "%")
                ),
            ),
        ];
        for (i, (key, val)) in rows.iter().enumerate() {
            let y = 148 + i as i32 * 39;
            c.panel(576, y, 321, 1, 0, SOFT);
            c.text(576, y, 145, 39, key, 15, MUTED, 0);
            c.text(706, y, 191, 39, val, 16, WHITE, DT_RIGHT);
        }
        c.text(
            26,
            527,
            174,
            28,
            &format!("Яркость   {}%", self.brightness),
            16,
            WHITE,
            0,
        );
        c.panel(31, 570, 241, 6, 6, SOFT);
        let k = (self.brightness - 1) * 240 / 99;
        c.panel(31, 570, k + 1, 6, 6, GREEN);
        c.panel(23 + k, 564, 18, 18, 18, WHITE);
        c.text(316, 527, 280, 28, "Затемнение при простое", 16, WHITE, 0);
        c.button(315, 558, 40, "−", false);
        c.button(475, 558, 40, "+", false);
        let after = if self.after < 0 {
            "Выкл.".into()
        } else if self.after % 60 == 0 {
            format!("{} мин", self.after / 60)
        } else {
            format!("{} с", self.after)
        };
        c.text(355, 558, 120, 38, &after, 16, WHITE, DT_CENTER);
        c.button(555, 548, 166, "Выбрать тему", false);
        if st.busy || active && st.progress == 100 && st.notice == "Тема применена" {
            c.panel(733, 548, 185, 38, 14, SOFT);
            let fill = 185 * i32::from(st.progress) / 100;
            if fill > 0 {
                c.panel(733, 548, fill, 38, 14, 0x166857);
            }
            c.text(
                733,
                548,
                185,
                38,
                &format!(
                    "{}  {}%",
                    if st.progress == 100 {
                        "Применена"
                    } else if st.progress == 99 {
                        "Подключение"
                    } else {
                        "Загрузка"
                    },
                    st.progress
                ),
                15,
                WHITE,
                DT_CENTER,
            );
        } else {
            c.button(
                733,
                548,
                185,
                if active {
                    "Применена"
                } else {
                    "Применить"
                },
                !active,
            );
        }
        let status = if self.drafts > 0 && st.error.is_empty() && st.notice.is_empty() && !st.busy {
            format!("Есть черновики ({})  ·  Темы → Черновики", self.drafts)
        } else if self.budget_warning.is_some() {
            st.notice.clone()
        } else if !st.error.is_empty() {
            st.error.clone()
        } else if !st.notice.is_empty() {
            st.notice.clone()
        } else {
            format!(
                "{}    ·    Яркость экрана {}%    ·    Обновлений {}",
                title(&st.active),
                st.brightness,
                st.packets
            )
        };
        c.text(
            26,
            604,
            892,
            34,
            &status,
            14,
            if st.error.is_empty() && self.budget_warning.is_none() {
                MUTED
            } else {
                RED
            },
            0,
        );
    }
}

impl App {
    fn settings(&mut self, timeout: bool) -> Result<()> {
        if self.demo {
            return Ok(());
        }
        let file = self.root.join(CONFIG);
        let mut v = read_json(&file)?;
        let d = &mut v["Display"];
        if timeout {
            d["DimAfterSeconds"] = json!(self.after)
        } else {
            d["Brightness"] = json!(self.brightness)
        }
        serde_json::from_value::<Display>(d.clone())?;
        save(&file, &serde_json::to_vec_pretty(&v)?)?;
        self.tx.send(Command::Refresh)?;
        Ok(())
    }
    fn slider(&mut self, x: i32) {
        self.brightness = 1 + ((x - 31).clamp(0, 240) * 99 + 120) / 240
    }
    fn click(&mut self, h: HWND, x: i32, y: i32) -> Result<()> {
        if self.shared.lock().unwrap().busy {
            return Ok(());
        }
        let confirmed = self.budget_warning.take();
        if confirmed.is_some() {
            self.shared.lock().unwrap().notice.clear();
        }
        if self.deleting {
            self.deleting = false;
            if (472..507).contains(&y) && (395..517).contains(&x) {
                let name = &self.themes[self.selected];
                let mut st = self.shared.lock().unwrap();
                ensure!(
                    self.themes.len() > 1 && name != &st.active && !st.busy,
                    "Сначала примените другую тему"
                );
                let trash = self.root.join("Deleted").join(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_nanos()
                        .to_string(),
                );
                fs::create_dir_all(&trash)?;
                fs::rename(self.root.join("Themes").join(name), trash.join(name))?;
                self.library.deleted(&self.root, name);
                self.themes.remove(self.selected);
                self.images.remove(self.selected);
                self.selected = self
                    .themes
                    .iter()
                    .position(|v| v == &st.active)
                    .unwrap_or(0);
                st.notice = "Тема удалена из библиотеки. Файлы перемещены в Deleted.".into();
            }
            return Ok(());
        }
        if (19..60).contains(&y) && (264..728).contains(&x) {
            self.options = x >= 612;
            if self.options {
                self.startup(false)
            }
            self.monitor = if (496..612).contains(&x) { 1 } else { 0 };
            sensors::VIEW.store(self.monitor > 0, std::sync::atomic::Ordering::Relaxed);
            self.gallery = (380..496).contains(&x);
            if self.gallery {
                self.local_page()
            }
        } else if self.options {
            return self.options_click(x, y);
        } else if self.monitor > 0 {
            return self.monitor_click(x, y);
        } else if self.gallery {
            return self.gallery_click(x, y);
        } else if (105..145).contains(&y) && (401..524).contains(&x) {
            self.library.paused = !self.library.paused;
        } else if (472..507).contains(&y) && (42..185).contains(&x) && self.themes.len() > 1 {
            let mut st = self.shared.lock().unwrap();
            self.deleting = self.themes[self.selected] != st.active;
            if !self.deleting {
                st.notice = "Сначала примените другую тему".into();
            }
        } else if (470..509).contains(&y) && (350..524).contains(&x) {
            self.editor = Some(Editor::open(&self.root, &self.themes[self.selected])?);
        } else if (546..597).contains(&y) {
            match x {
                18..=286 => {
                    self.drag = true;
                    self.slider(x);
                    unsafe {
                        SetCapture(h);
                    }
                }
                315..=355 | 475..=515 => {
                    self.after = if x >= 475 {
                        if self.after < 0 {
                            60
                        } else {
                            (self.after + 60).min(86400)
                        }
                    } else if self.after <= 60 {
                        -1
                    } else {
                        self.after - 60
                    };
                    self.settings(true)?;
                }
                555..=721 => {
                    self.gallery = true;
                    self.local_page();
                }
                733..=918 => {
                    let mut st = self.shared.lock().unwrap();
                    let name = self.themes[self.selected].clone();
                    if !st.busy
                        && (st.active != name || st.pending || st.notice.starts_with("Ошибка темы"))
                        && !self.demo
                    {
                        let report = self.root.join("Themes").join(&name).join("resources.json");
                        if report.is_file()
                            && confirmed.as_ref() != Some(&name)
                            && let Some(warning) = read_json(&report)?["warning"].as_str()
                        {
                            self.budget_warning = Some(name);
                            st.notice = format!("{warning} Нажмите ещё раз для загрузки.");
                            return Ok(());
                        }
                        self.tx.send(Command::Apply(name))?;
                        st.busy = true;
                        st.progress = 0;
                        unsafe {
                            SetTimer(h, 1, 100, None);
                        }
                        st.notice = "Загрузка темы на дисплей…".into();
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}
thread_local! {static APP_STATE:RefCell<Option<App>>=const{RefCell::new(None)};}
unsafe fn tray(h: HWND, icon: HICON, action: u32) -> bool {
    let mut n: NOTIFYICONDATAW = zeroed();
    n.cbSize = size_of_val(&n) as u32;
    n.hWnd = h;
    n.uID = 1;
    n.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    n.hIcon = icon;
    n.uCallbackMessage = TRAY;
    let tip = wide("MiniDisplay 2.1");
    n.szTip[..tip.len()].copy_from_slice(&tip);
    Shell_NotifyIconW(action, &n) != 0
}
unsafe fn show(h: HWND) {
    ShowWindow(h, SW_RESTORE);
    SetTimer(h, 1, 100, None);
    SetForegroundWindow(h);
    InvalidateRect(h, null(), 0);
}
unsafe fn menu(h: HWND) {
    let m = CreatePopupMenu();
    AppendMenuW(m, MF_STRING, 1, w!("Открыть MiniDisplay"));
    AppendMenuW(m, MF_STRING, 2, w!("Темы"));
    AppendMenuW(m, MF_STRING, 4, w!("Датчики"));
    AppendMenuW(m, MF_STRING, 5, w!("Настройки"));
    AppendMenuW(m, MF_STRING, 6, w!("Переподключить дисплей"));
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    AppendMenuW(m, MF_STRING, 3, w!("Выход"));
    let mut p = zeroed();
    GetCursorPos(&mut p);
    SetForegroundWindow(h);
    let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, null());
    DestroyMenu(m);
    PostMessageW(h, WM_NULL, 0, 0);
    if id == 3 {
        PostMessageW(h, WM_COMMAND, 3, 0);
    } else if id == 6 {
        APP_STATE.with_borrow(|s| {
            if let Some(a) = s
                && !a.demo
                && !a.shared.lock().unwrap().busy
            {
                let _ = a.tx.send(Command::Reconnect);
            }
        });
    } else if id > 0 {
        APP_STATE.with_borrow_mut(|s| {
            if let Some(a) = s {
                a.deleting = false;
                a.gallery = id == 2;
                a.options = id == 5;
                a.monitor = if id == 4 { 1 } else { 0 };
                if a.options {
                    a.startup(false)
                }
                a.local_page()
            }
        });
        show(h);
    }
}
unsafe fn draw(h: HWND, app: &mut App) {
    let mut ps = zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut rect = zeroed();
    GetClientRect(h, &mut rect);
    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, WIDTH, HEIGHT);
    let old = SelectObject(mem, bmp);
    app.paint(&Canvas(mem));
    SetStretchBltMode(dc, HALFTONE);
    StretchBlt(
        dc,
        0,
        0,
        rect.right,
        rect.bottom,
        mem,
        0,
        0,
        WIDTH,
        HEIGHT,
        SRCCOPY,
    );
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    EndPaint(h, &ps);
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // Calls that dispatch nested window messages must run outside the UI state borrow.
    match msg {
        OPEN => {
            show(h);
            return 0;
        }
        TRAY => {
            match lp as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => show(h),
                WM_RBUTTONUP => menu(h),
                _ => {}
            }
            return 0;
        }
        WM_CLOSE | WM_SYSCOMMAND if msg == WM_CLOSE || wp & 0xfff0 == SC_MINIMIZE as usize => {
            if APP_STATE.with_borrow(|a| a.as_ref().is_some_and(|s| s.paired)) {
                APP_STATE.with_borrow_mut(|s| {
                    if let Some(app) = s {
                        app.library.release();
                        app.images.iter_mut().for_each(|i| *i = None);
                    }
                });
                checkpoint(true);
                KillTimer(h, 1);
                sensors::VIEW.store(false, std::sync::atomic::Ordering::Relaxed);
                ShowWindow(h, SW_HIDE);
            } else if msg == WM_CLOSE {
                PostMessageW(h, WM_COMMAND, 3, 0);
            }
            return 0;
        }
        WM_COMMAND if wp == 3 => {
            if !APP_STATE.with_borrow(|a| a.as_ref().is_some_and(|s| s.shared.lock().unwrap().busy))
            {
                DestroyWindow(h);
            } else {
                show(h);
            }
            return 0;
        }
        WM_DESTROY => {
            checkpoint(true);
            tray(h, null_mut(), NIM_DELETE);
            PostQuitMessage(0);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_TIMER => {
            checkpoint(false);
            if IsWindowVisible(h) != 0 {
                if wp == 1
                    && let Some(interval) = APP_STATE.with(|a| {
                        a.try_borrow().ok().and_then(|s| {
                            s.as_ref().map(|app| {
                                if app.shared.lock().unwrap().busy
                                    || app.gallery && app.library.pending()
                                {
                                    100
                                } else {
                                    app.editor.as_ref().map_or_else(
                                        || app.live_interval(),
                                        Editor::preview_interval,
                                    )
                                }
                            })
                        })
                    })
                {
                    SetTimer(h, 1, interval, None);
                }
                InvalidateRect(h, null(), 0);
            }
            return 0;
        }
        WM_KEYDOWN
            if wp == VK_ESCAPE as usize
                && APP_STATE.with_borrow(|a| {
                    a.as_ref().is_some_and(|s| {
                        s.editor.is_none()
                            && !(s.gallery && (s.library.focus || s.library.review_open()))
                    })
                }) =>
        {
            PostMessageW(h, WM_CLOSE, 0, 0);
            return 0;
        }

        _ => {}
    }
    let mut project_action = None;
    let mut popup = None;
    let mut tool = None;
    let handled = APP_STATE.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(app) = state.as_mut() else {
            return false;
        };
        let mut rect = zeroed();
        GetClientRect(h, &mut rect);
        let mut point = POINT {
            x: lp as i16 as i32,
            y: (lp >> 16) as i16 as i32,
        };
        if msg == WM_MOUSEWHEEL {
            ScreenToClient(h, &mut point);
        }
        let x = point.x * WIDTH / rect.right.max(1);
        let y = point.y * HEIGHT / rect.bottom.max(1);
        let result = match msg {
            WM_PAINT => {
                draw(h, app);
                return true;
            }
            WM_MBUTTONDOWN | WM_MBUTTONUP | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE
            | WM_KEYDOWN | WM_CHAR | WM_MOUSEWHEEL
                if app.editor.is_some() =>
            {
                let ed = app.editor.as_mut().unwrap();
                if msg == WM_CHAR {
                    ed.note_input();
                }
                match ed.event(h, msg, wp, x, y, &app.root) {
                    Ok(editor::Action::Tool(t)) => tool = Some(t),
                    Ok(editor::Action::Pick(bar)) => popup = Some(bar),
                    Ok(editor::Action::KeepDraft) => {
                        if ed.keep_draft(&app.root) {
                            app.editor = None;
                            app.drafts = projects::files(&app.root, None).len();
                            app.gallery = true;
                        }
                    }
                    Ok(editor::Action::Close) => {
                        ed.discard_checkpoint();
                        app.editor = None;
                        app.drafts = projects::files(&app.root, None).len();
                    }
                    Ok(editor::Action::Export) => project_action = Some(1),
                    Ok(editor::Action::Saved(name)) => {
                        if let Some(old) = ed.previous_name().filter(|old| *old != name) {
                            app.library.renamed(old, &name);
                            if let Some(i) = app.themes.iter().position(|v| v == old) {
                                app.themes[i] = name.clone();
                            }
                            let mut st = app.shared.lock().unwrap();
                            if st.active == old {
                                st.active = name.clone();
                            }
                        }
                        app.library.reset(&name);
                        app.library.paused = false;
                        let mut st = app.shared.lock().unwrap();
                        if let Some(i) = app.themes.iter().position(|v| v == &name) {
                            app.images[i] = None;
                            app.selected = i;
                            if st.active == name {
                                st.pending = true;
                            }
                            st.notice = "Изменения сохранены. Нажмите «Применить».".into();
                        } else {
                            app.themes.push(name);
                            app.images.push(None);
                            app.selected = app.themes.len() - 1;
                            st.notice = "Тема сохранена. Нажмите «Применить».".into();
                        }
                        app.gallery = false;
                        app.editor = None;
                        app.drafts = projects::files(&app.root, None).len();
                    }
                    Ok(editor::Action::Idle) => return false,
                    Ok(editor::Action::Update) => {}
                    Err(e) => ed.message = format!("{e:#}"),
                }
                Ok(())
            }
            WM_CAPTURECHANGED => {
                if let Some(ed) = app.editor.as_mut() {
                    ed.cancel_drag();
                }
                app.drag = false;
                Ok(())
            }
            WM_KEYDOWN if app.gallery && wp == VK_ESCAPE as usize => {
                if app.library.focus {
                    app.library.focus = false;
                } else if app.library.review_open() {
                    let _ = app.gallery_click(40, 610);
                }
                Ok(())
            }
            WM_CHAR if app.options => {
                app.location.key(wp);
                Ok(())
            }
            WM_CHAR if app.gallery => {
                app.gallery_key(wp);
                Ok(())
            }
            WM_LBUTTONDOWN if app.gallery && app.library.review_open() => app.gallery_click(x, y),
            WM_LBUTTONDOWN if app.gallery && (441..616).contains(&x) && (88..127).contains(&y) => {
                project_action = Some(5);
                Ok(())
            }
            WM_LBUTTONDOWN
                if !app.deleting
                    && app.gallery
                    && (!app.library.online || x < 370)
                    && (591..630).contains(&y)
                    && (250..530).contains(&x) =>
            {
                project_action = Some(if x < 370 { 2 } else { 3 });
                Ok(())
            }
            WM_LBUTTONDOWN
                if !app.deleting
                    && !app.options
                    && app.monitor == 0
                    && !app.gallery
                    && (472..507).contains(&y)
                    && (197..343).contains(&x) =>
            {
                project_action = Some(4);
                Ok(())
            }
            WM_LBUTTONDOWN => app.click(h, x, y),
            WM_MOUSEMOVE if app.drag => {
                app.slider(x);
                Ok(())
            }
            WM_LBUTTONUP if app.drag => {
                app.drag = false;
                app.slider(x);
                app.settings(false)
            }
            WM_MOUSEWHEEL if app.gallery => {
                app.page(((wp >> 16) as i16) < 0);
                Ok(())
            }
            m if m == app.taskbar => {
                app.paired = tray(h, app.icon, NIM_ADD);
                Ok(())
            }
            _ => return false,
        };
        if let Err(e) = result {
            app.shared.lock().unwrap().notice = format!("{e:#}")
        }
        InvalidateRect(h, null(), 0);
        true
    });
    if matches!(msg, WM_LBUTTONUP | WM_MBUTTONUP) {
        ReleaseCapture();
    }
    if let Some(kind) = project_action {
        if let Err(e) = project_dialog(h, kind) {
            alert(&format!("{e:#}"))
        }
        InvalidateRect(h, null(), 0);
    }
    if let Some(t) = tool {
        if let Some(choice) = t.choose(h) {
            APP_STATE.with_borrow_mut(|state| {
                if let Some(ed) = state.as_mut().and_then(|app| app.editor.as_mut()) {
                    ed.run_tool(t, choice);
                    SetTimer(h, 1, ed.preview_interval(), None);
                }
            });
            InvalidateRect(h, null(), 0);
        }
    }
    if let Some(bar) = popup {
        if let Some(key) = Editor::pick(h, bar) {
            APP_STATE.with_borrow_mut(|state| {
                if let Some(ed) = state.as_mut().and_then(|app| app.editor.as_mut()) {
                    ed.apply_source(key);
                }
            });
            InvalidateRect(h, null(), 0);
        }
    }
    if handled {
        0
    } else {
        DefWindowProcW(h, msg, wp, lp)
    }
}
unsafe fn icon() -> HICON {
    let ico = include_bytes!("../../../assets/MiniDisplay.ico");
    let entry = &ico[6..]
        .chunks_exact(16)
        .take(ico[4] as usize)
        .find(|e| e[0] == 32)
        .unwrap_or(&ico[6..22]);
    let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
    CreateIconFromResourceEx(
        ico[offset..].as_ptr(),
        u32::from_le_bytes(entry[8..12].try_into().unwrap()),
        1,
        0x30000,
        32,
        32,
        LR_DEFAULTCOLOR,
    )
}
pub fn run(
    root: PathBuf,
    themes: Vec<String>,
    shared: Shared,
    tx: mpsc::Sender<Command>,
    minimized: bool,
    demo: bool,
) -> Result<()> {
    let settings = read_json(&root.join(CONFIG)).unwrap_or_default();
    let brightness = settings["Display"]["Brightness"]
        .as_i64()
        .unwrap_or(100)
        .clamp(1, 100) as i32;
    let after = settings["Display"]["DimAfterSeconds"]
        .as_f64()
        .unwrap_or(600.)
        .clamp(-1., 86400.) as i32;
    let selected = themes
        .iter()
        .position(|t| *t == shared.lock().unwrap().active)
        .unwrap_or(0);
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let instance = GetModuleHandleW(null());
        let icon = icon();
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: CLASS,
            ..zeroed()
        };
        ensure!(RegisterClassW(&class) != 0, "window class");
        let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
        let images = (0..themes.len()).map(|_| None).collect();
        APP_STATE.with_borrow_mut(|a| {
            *a = Some(App {
                editor: None,
                drafts: projects::files(&root, None).len(),
                deleting: false,
                budget_warning: None,
                library: library::Library::new(&root),
                root,
                themes,
                images,
                selected,
                page: 0,
                gallery: false,
                monitor: 0,
                options: false,
                location: settings::Location::new(&settings["Weather"]),
                dim: settings["Display"]["DimBrightness"]
                    .as_i64()
                    .unwrap_or(1)
                    .clamp(1, 100) as i32,
                fade: settings["Display"]["FadeSeconds"]
                    .as_f64()
                    .unwrap_or(20.)
                    .clamp(0., 300.) as i32,
                shared,
                tx,
                brightness,
                after,
                drag: false,
                demo,
                icon,
                taskbar,
                paired: false,
            })
        });
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut work: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
        let scale = (GetDpiForSystem() as f64 / 96.)
            .min((work.right - work.left - 20) as f64 / WIDTH as f64)
            .min((work.bottom - work.top - 70) as f64 / HEIGHT as f64);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: (WIDTH as f64 * scale) as i32,
            bottom: (HEIGHT as f64 * scale) as i32,
        };
        AdjustWindowRect(&mut rect, style, 0);
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        let h = CreateWindowExW(
            0,
            CLASS,
            w!("MiniDisplay 2.1"),
            style,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        ensure!(!h.is_null(), "window creation");
        let paired = tray(h, icon, NIM_ADD);
        APP_STATE.with_borrow_mut(|a| a.as_mut().unwrap().paired = paired);
        // The Start menu runs at medium integrity. Only allow the show-window message.
        ChangeWindowMessageFilterEx(h, OPEN, MSGFLT_ALLOW, null_mut());
        ShowWindow(h, SW_HIDE);
        if !minimized || !paired {
            show(h)
        }
        let mut msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        DestroyIcon(icon);
    }
    Ok(())
}

fn checkpoint(force: bool) {
    APP_STATE.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut()
            && let Some(app) = state.as_mut()
            && let Some(ed) = app.editor.as_mut()
        {
            ed.checkpoint(&app.root, force)
        }
    });
}
// No RefCell borrow may survive a modal Win32 dialog.
unsafe fn project_dialog(h: HWND, kind: u8) -> Result<()> {
    if kind == 5 {
        library::filter(h);
        return Ok(());
    }
    let (root, name) = APP_STATE.with_borrow(|a| {
        let app = a.as_ref().unwrap();
        (app.root.clone(), app.themes[app.selected].clone())
    });
    let mut ed = match kind {
        1 => {
            let Some(path) = projects::picker(h, true) else {
                return Ok(());
            };
            APP_STATE.with_borrow_mut(|a| -> Result<()> {
                let ed = a
                    .as_mut()
                    .and_then(|app| app.editor.as_mut())
                    .context("Редактор закрыт")?;
                ed.export_project(&path)?;
                ed.message = "Тема экспортирована".into();
                Ok(())
            })?;
            return Ok(());
        }
        2 => {
            let Some(file) = projects::picker(h, false) else {
                return Ok(());
            };
            if file.extension().is_some_and(|v| {
                matches!(v.to_string_lossy().to_lowercase().as_str(), "yaml" | "yml")
            }) {
                APP_STATE.with_borrow_mut(|a| {
                    a.as_mut().unwrap().library.prepare(
                        root,
                        editor::yaml_import::Input::File(file),
                        false,
                    )
                });
                return Ok(());
            }
            Editor::import_project(&file)?
        }
        _ => {
            let files = projects::files(&root, if kind == 4 { Some(&name) } else { None });
            if files.is_empty() {
                alert(if kind == 4 {
                    "Пока нет прошлых версий. Они появятся при повторном сохранении темы."
                } else {
                    "Нет несохранённых черновиков"
                });
                return Ok(());
            }
            let menu = CreatePopupMenu();
            ensure!(!menu.is_null(), "Меню недоступно");
            for (i, (s, _)) in files.iter().enumerate() {
                AppendMenuW(menu, MF_STRING, i + 1, wide(&s.replace('&', "&&")).as_ptr());
            }
            let mut pos = zeroed();
            GetCursorPos(&mut pos);
            let id = TrackPopupMenu(menu, TPM_RETURNCMD, pos.x, pos.y, 0, h, null());
            DestroyMenu(menu);
            let Some((_, path)) = files.get((id as usize).wrapping_sub(1)) else {
                return Ok(());
            };
            if kind == 4 {
                Editor::version(&name, path)?
            } else {
                Editor::recover(&root, path)?
            }
        }
    };
    ed.checkpoint(&root, true);
    APP_STATE.with_borrow_mut(|a| {
        if let Some(app) = a {
            app.editor = Some(ed)
        }
    });
    Ok(())
}
