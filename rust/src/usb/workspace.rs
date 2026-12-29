use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct View {
    pub zoom: usize,
    pub pan: [i32; 2],
    pub dragging: Option<[i32; 2]>,
    pub fresh: bool,
    pub naming: Option<String>,
    pub renamed: Option<String>,
    pub replace_title: bool,
}
impl View {
    fn factor(&self) -> i32 {
        [100, 125, 150, 200, 300, 400, 600, 800][self.zoom]
    }
    pub fn scale(&self, n: i32) -> i32 {
        (n * self.factor() + 40).div_euclid(80)
    }
    pub fn delta(&self, n: i32) -> i32 {
        (n as f64 * 80. / self.factor() as f64).round() as i32
    }
    pub fn pixel(&self, x: i32, y: i32) -> usize {
        let col = ((x - LEFT + self.pan[0]) * 80 / self.factor()).clamp(0, 479);
        let row = ((y - TOP + self.pan[1]) * 80 / self.factor()).clamp(0, 319);
        (row * 480 + col) as usize
    }
    fn clamp(&mut self) {
        self.pan[0] = self.pan[0].clamp(0, self.scale(480) - 600);
        self.pan[1] = self.pan[1].clamp(0, self.scale(320) - 400);
    }
    fn change(&mut self, step: i32, x: i32, y: i32) {
        let old = self.factor();
        self.zoom = if step == 0 {
            0
        } else {
            (self.zoom as i32 + step).clamp(0, 7) as usize
        };
        for (i, p) in [x - LEFT, y - TOP].into_iter().enumerate() {
            self.pan[i] = ((p + self.pan[i]) * self.factor() + old / 2) / old - p;
        }
        self.clamp()
    }
    pub fn tools(&self, c: &Canvas) {
        for (x, w, t) in [
            (24, 104, "Копировать"),
            (133, 89, "Вставить"),
            (227, 102, "Дубликат"),
            (381, 35, "−"),
            (420, 74, &format!("{}%", self.factor()) as &str),
            (498, 35, "+"),
            (537, 87, "Целиком"),
        ] {
            c.panel(x, 582, w, 27, 6, SOFT);
            c.text(
                x,
                582,
                w,
                27,
                t,
                14,
                if x == 420 { GREEN } else { WHITE },
                DT_CENTER,
            );
        }
    }
}
pub(super) struct ClipGuard(HDC, i32);
impl ClipGuard {
    pub fn begin(c: &Canvas) -> Self {
        unsafe {
            let saved = SaveDC(c.0);
            if saved != 0 {
                IntersectClipRect(c.0, LEFT, TOP, LEFT + 600, TOP + 400);
            }
            Self(c.0, saved)
        }
    }
}
impl Drop for ClipGuard {
    fn drop(&mut self) {
        if self.1 != 0 {
            unsafe {
                RestoreDC(self.0, self.1);
            }
        }
    }
}
struct Item {
    row: [u8; 64],
    layer: Value,
    label: Value,
    binding: Option<Value>,
    asset: usize,
}
struct Clip {
    items: Vec<Item>,
    assets: BTreeMap<usize, Vec<u8>>,
    origin: String,
}
thread_local! {static CLIP:RefCell<Option<Clip>>=const{RefCell::new(None)};}
impl Editor {
    pub(in super::super) fn blank() -> Result<Self> {
        let mut b = vec![0u8; 4096 + 480 * 320 * 2];
        b[0] = 150;
        b[64] = 0x81;
        b[75] = 1;
        b[82] = 1;
        b[85] = 100;
        b[128] = 0x84;
        b[129] = 2;
        b[139..143].copy_from_slice(&4096u32.to_be_bytes());
        b[143] = 1;
        b[146] = 100;
        for i in [64, 128] {
            set_rect(&mut b[i..], [0, 0, 480, 320]);
        }
        let mut ed = Self::from_parts("Новая тема", b, json!({"metrics":{}}), json!({}))?;
        ed.view.fresh = true;
        ed.view.naming = Some(String::new());
        Ok(ed)
    }
    pub(super) fn fresh_name(&self, themes: &Path) -> Result<String> {
        let title = self.name.trim();
        ensure!(
            !title.is_empty()
                && !title.ends_with('.')
                && !title
                    .chars()
                    .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c)),
            "Недопустимое имя темы"
        );
        let base = format!("Моя тема · {title}");
        (1..=9999)
            .map(|i| {
                if i == 1 {
                    base.clone()
                } else {
                    format!("{base} ({i})")
                }
            })
            .find(|s| !themes.join(s).exists())
            .context("Нет свободного имени")
    }
    pub(super) fn edit_title(&self) -> &str {
        self.view
            .renamed
            .as_deref()
            .unwrap_or_else(|| self.name.strip_prefix("Моя тема · ").unwrap_or(&self.name))
    }
    pub(super) fn title_event(&mut self, msg: u32, wp: usize, x: i32, y: i32) -> bool {
        if !(self.view.fresh || self.personal)
            || self.input.is_some()
            || self.layers.rename.is_some()
            || self.dropper
            || self.hex.is_some()
            || self.drag.is_some()
        {
            return false;
        }
        let start = msg == WM_LBUTTONDOWN && (130..504).contains(&x) && (14..60).contains(&y);
        if start && self.view.naming.is_none() {
            self.view.naming = Some(self.edit_title().to_owned());
            self.view.replace_title = true;
            return true;
        }
        let Some(t) = self.view.naming.as_mut() else {
            return false;
        };
        if msg == WM_CHAR {
            if wp == 1 {
                self.view.replace_title = true;
                return true;
            }
            if wp == 8 {
                if std::mem::take(&mut self.view.replace_title) {
                    t.clear()
                } else {
                    t.pop();
                }
            } else if let Some(ch) = char::from_u32(wp as u32).filter(|c| {
                !c.is_control()
                    && !r#"<>:"/\|?*"#.contains(*c)
                    && (self.view.replace_title || t.chars().count() < 48)
            }) {
                if std::mem::take(&mut self.view.replace_title) {
                    t.clear()
                }
                t.push(ch)
            }
            return true;
        }
        if msg == WM_KEYDOWN && wp == VK_ESCAPE as usize {
            self.view.naming = None;
            return true;
        }
        if msg == WM_LBUTTONDOWN && !start
            || msg == WM_KEYDOWN
                && (wp == VK_RETURN as usize
                    || matches!(wp as u16, VK_S | VK_V | VK_D | VK_C | VK_Z | VK_Y)
                        && unsafe { GetKeyState(VK_CONTROL as i32) < 0 })
        {
            let text = self.view.naming.take().unwrap();
            let text = text.trim().trim_end_matches('.').trim();
            if !text.is_empty() {
                if self.view.fresh {
                    self.name = text.into()
                } else if text != self.edit_title() {
                    self.view.renamed = Some(text.into())
                };
                self.dirty()
            }
            return msg == WM_KEYDOWN && wp == VK_RETURN as usize;
        }
        msg == WM_KEYDOWN || start
    }
    fn copy_layers(&mut self) -> Result<()> {
        ensure!(!self.draft.slots.is_empty(), "Выберите слой");
        let mut chosen = self.chosen();
        chosen.sort_unstable();
        let mut clip = Clip {
            items: vec![],
            assets: BTreeMap::new(),
            origin: self.name.clone(),
        };
        let mut size = 0;
        for i in chosen {
            let row: [u8; 64] = self.draft.table[i..i + 64].try_into()?;
            let r = Record::parse(&row)?;
            let off = r.asset();
            let binding = if matches!(row[0], 0x92 | 0x8b) {
                let (name, m) = self.draft.mapping["metrics"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .find(|(_, m)| m["tag"] == row[2])
                    .context("Нет датчика")?;
                let mut m = m.clone();
                if m["source"].as_str().is_none_or(str::is_empty) {
                    m["source"] = json!(name)
                }
                Some(m)
            } else {
                None
            };
            let len = match row[0] {
                0x92 => (0..12).map(|j| r.word(22 + j * 2)).sum::<usize>() * r.word(20),
                0x8e => r.word(19) * r.word(21) * 21,
                0x84 => r.w * r.h * (2 + usize::from(row[16] != 0)) * row[15] as usize,
                0x93 => r.w * r.h,
                _ => 0,
            };
            if len > 0 && clip.assets.get(&off).is_none_or(|v| v.len() < len) {
                size += len - clip.assets.get(&off).map_or(0, Vec::len);
                ensure!(
                    size <= 16777216 && off >= 4096,
                    "Слишком большой или повреждённый ресурс"
                );
                clip.assets.insert(
                    off,
                    self.base
                        .get(off..off + len)
                        .context("Неполный ресурс виджета")?
                        .to_vec(),
                );
            }
            clip.items.push(Item {
                row,
                asset: off,
                binding,
                layer: self.draft.meta["layers"][i.to_string()].clone(),
                label: self.draft.meta["labels"][i.to_string()].clone(),
            });
        }
        self.message = format!("Скопировано слоёв — {}", clip.items.len());
        CLIP.with_borrow_mut(|v| *v = Some(clip));
        Ok(())
    }
    fn insert_clip(&mut self, clip: &Clip) -> Result<()> {
        let mut groups = BTreeMap::new();
        let mut assets = BTreeMap::new();
        let mut tags = BTreeMap::new();
        let mut slots = vec![];
        for item in &clip.items {
            self.new_row(item.row[0])?;
            let i = self.slot();
            slots.push(i);
            let id = self.row()[1];
            self.row_mut().copy_from_slice(&item.row);
            self.row_mut()[1] = id;
            if let Some(data) = clip.assets.get(&item.asset) {
                let pos = studio::asset_pos(item.row[0]).context("Тип ресурса")?;
                let addr = if let Some(&v) = assets.get(&item.asset) {
                    v
                } else {
                    let addr = if self.base.get(item.asset..item.asset + data.len())
                        == Some(data.as_slice())
                    {
                        item.asset
                    } else {
                        let v = self.base.len();
                        self.append(i, data)?;
                        v
                    };
                    assets.insert(item.asset, addr);
                    addr
                };
                self.row_mut()[pos..pos + 4].copy_from_slice(&(addr as u32).to_be_bytes());
            }
            if let Some(m) = &item.binding {
                let tag = if let Some(&v) = tags.get(&item.row[2]) {
                    v
                } else {
                    let metrics = self.draft.mapping["metrics"].as_object_mut().unwrap();
                    let tag = (1u8..=63)
                        .find(|&v| {
                            v != 21
                                && !metrics.contains_key(&format!("field_{v}"))
                                && !metrics.values().any(|m| m["tag"] == v)
                                && !self.draft.table[64..]
                                    .chunks_exact(64)
                                    .any(|r| r[0] != 0 && r[2] == v)
                        })
                        .context("Нет свободных тегов")?;
                    let mut m = m.clone();
                    m["tag"] = json!(tag);
                    metrics.insert(format!("field_{tag}"), m);
                    tags.insert(item.row[2], tag);
                    tag
                };
                self.row_mut()[2] = tag;
            }
            let key = i.to_string();
            if item.label.is_object() {
                self.draft.meta["labels"][&key] = item.label.clone();
            }
            let mut layer = if item.layer.is_object() {
                item.layer.clone()
            } else {
                json!({})
            };
            layer["locked"] = json!(false);
            layer["hidden"] = json!(false);
            if let Some(g) = layer["group"].as_u64().filter(|g| *g > 0) {
                let v =
                    groups.entry(g).or_insert_with(|| {
                        (1u64..=64)
                            .find(|n| {
                                !self.draft.slots.iter().any(|s| {
                                    self.draft.meta["layers"][s.to_string()]["group"] == *n
                                })
                            })
                            .unwrap()
                    });
                layer["group"] = json!(*v);
            }
            self.draft.meta["layers"][key] = layer;
        }
        self.clean_groups();
        self.draft.extra = slots[..slots.len() - 1].to_vec();
        if self.name == clip.origin {
            let [x, y, w, h] = layers::bounds(&self.draft.table, &slots);
            let old = self.draft.clone();
            self.translate(
                &old,
                if x + w + 12 <= 480 { 12 } else { -12 },
                if y + h + 12 <= 320 { 12 } else { -12 },
            );
        }
        self.build_device()?;
        self.focus_selection();
        self.message = format!("Вставлено слоёв — {}", slots.len());
        self.layers.open = slots.len() > 1;
        Ok(())
    }
    pub(super) fn focus_selection(&mut self) {
        if self.view.zoom == 0 || self.draft.slots.is_empty() {
            return;
        }
        let [x, y, w, h] = layers::bounds(&self.draft.table, &self.chosen());
        for (i, p, len, screen) in [(0, x, w, 600), (1, y, h, 400)] {
            let left = self.view.scale(p) - self.view.pan[i];
            if left < 0 || left + self.view.scale(len) > screen {
                self.view.pan[i] = self.view.scale(p + len / 2) - screen / 2;
            }
        }
        self.view.clamp()
    }
    fn paste(&mut self) -> Result<()> {
        let old = self.draft.clone();
        let len = self.base.len();
        let result =
            CLIP.with_borrow(|v| self.insert_clip(v.as_ref().context("Сначала скопируйте слои")?));
        if let Err(e) = result {
            self.draft = old;
            self.base.truncate(len);
            self.reveal();
            return Err(e);
        }
        self.remember(old);
        Ok(())
    }

    pub(super) fn workspace_event(
        &mut self,
        h: HWND,
        msg: u32,
        wp: usize,
        x: i32,
        y: i32,
    ) -> Result<bool> {
        let click = msg == WM_LBUTTONDOWN;
        let key = if msg == WM_KEYDOWN { wp as u16 } else { 0 };
        let on = (LEFT..LEFT + 600).contains(&x) && (TOP..TOP + 400).contains(&y);
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) < 0 };
        if let Some([a, b]) = self.view.dragging {
            if matches!(msg, WM_MOUSEMOVE | WM_MBUTTONUP | WM_LBUTTONUP) {
                self.view.pan = [a - x, b - y];
                self.view.clamp();
                if msg != WM_MOUSEMOVE {
                    self.view.dragging = None;
                }
            }
            return Ok(true);
        }
        if self.drag.is_some()
            || self.input.is_some()
            || self.hex.is_some()
            || self.dropper
            || self.confirm
        {
            return Ok(false);
        }
        if on && (msg == WM_MBUTTONDOWN || click && unsafe { GetKeyState(VK_SPACE as i32) < 0 }) {
            self.view.dragging = Some([x + self.view.pan[0], y + self.view.pan[1]]);
            unsafe {
                SetCapture(h);
            }
            return Ok(true);
        }
        if msg == WM_MOUSEWHEEL && on {
            self.view
                .change(if ((wp >> 16) as i16) > 0 { 1 } else { -1 }, x, y);
            return Ok(true);
        }
        let btn = click && (582..610).contains(&y);
        if ctrl && key == VK_C || btn && (24..128).contains(&x) {
            self.copy_layers()?
        } else if ctrl && key == VK_V || btn && (133..222).contains(&x) {
            self.paste()?
        } else if ctrl && key == VK_D || btn && (227..329).contains(&x) {
            self.copy_layers()?;
            self.paste()?
        } else if btn && (381..624).contains(&x)
            || ctrl
                && matches!(
                    key,
                    VK_OEM_PLUS | VK_ADD | VK_OEM_MINUS | VK_SUBTRACT | VK_0
                )
        {
            let step = if btn {
                match x {
                    381..416 => -1,
                    498..533 => 1,
                    _ => 0,
                }
            } else {
                match key {
                    VK_OEM_PLUS | VK_ADD => 1,
                    VK_0 => 0,
                    _ => -1,
                }
            };
            self.view.change(step, LEFT + 300, TOP + 200);
            self.focus_selection();
        } else {
            return Ok(false);
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_root() -> Result<PathBuf> {
        let d = std::env::temp_dir().join(format!(
            "md-workspace-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir_all(d.join("Themes"))?;
        Ok(d)
    }
    fn pip() -> Result<Editor> {
        Editor::open(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/legacy"),
            "Fallout Pip-Boy - Wasteland Monitor",
        )
    }
    #[test]
    fn rename_copy() -> Result<()> {
        let root = test_root()?;
        let mut e = Editor::blank()?;
        e.name = "Альфа".into();
        let old = e.save_copy(&root)?;
        save(
            &root.join(APP),
            &serde_json::to_vec(&json!({"activeTheme":old}))?,
        )?;
        save(
            &root.join("Favorites.json"),
            &serde_json::to_vec(&json!([old]))?,
        )?;
        let mut ed = Editor::open(&root, &old)?;
        assert!(ed.title_event(WM_LBUTTONDOWN, 0, 400, 34));
        for ch in "Бета".chars() {
            ed.title_event(WM_CHAR, ch as usize, 0, 0);
        }
        ed.title_event(WM_KEYDOWN, VK_RETURN as usize, 0, 0);
        let new = ed.save_copy(&root)?;
        assert_eq!(new, "Моя тема · Бета");
        assert!(!root.join("Themes").join(&old).exists());
        assert_eq!(read_json(&root.join(APP))?["activeTheme"], new);
        assert_eq!(read_json(&root.join("Favorites.json"))?[0], new);
        assert_eq!(Editor::open(&root, &new)?.save_copy(&root)?, new);
        fs::remove_dir_all(root)?;
        Ok(())
    }
    #[test]
    fn empty_and_static() -> Result<()> {
        let root = test_root()?;
        let mut ed = Editor::blank()?;
        for ch in "Космос".chars() {
            ed.title_event(WM_CHAR, ch as usize, 0, 0);
        }
        ed.title_event(WM_KEYDOWN, VK_RETURN as usize, 0, 0);
        let name = ed.save_copy(&root)?;
        assert_eq!(name, "Моя тема · Космос");
        assert_ne!(name, ed.save_copy(&root)?);
        let mut saved = Editor::open(&root, &name)?;
        assert!(saved.personal && saved.draft.slots.is_empty());
        let b = saved.build_device()?;
        assert_eq!(b.records, 2);
        assert!(b.bytes[4096..].iter().all(|&b| b == 0));
        assert!(
            Map::parse(&serde_json::to_vec(&b.mapping)?)?
                .encode(&json!({}))?
                .is_empty()
        );
        saved.new_row(0x93)?;
        saved.row_mut()[15..18].fill(255);
        saved.label("TEST", &studio::default_font(), 18)?;
        assert_eq!(saved.save_copy(&root)?, name);
        let mut again = Editor::open(&root, &name)?;
        assert_eq!(again.label_text(), Some("TEST"));
        again.remove_selection()?;
        assert!(again.draft.slots.is_empty());
        assert!(again.build_device()?.bytes == b.bytes);
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn clipboard_and_history() -> Result<()> {
        let root = test_root()?;
        let mut e = pip()?;
        e.pick_layer(1, true, false, false);
        e.layer_event(WM_KEYDOWN, VK_G as usize, 0, 0, true, false)?;
        let old = e.draft.clone();
        e.copy_layers()?;
        e.paste()?;
        assert_eq!(e.chosen().len(), 2);
        assert_ne!(
            e.draft.meta["layers"][e.slot().to_string()]["group"],
            e.draft.meta["layers"][old.slots[0].to_string()]["group"]
        );
        let tag = e.row()[2];
        assert_ne!(tag, 2);
        e.bind("ram.used_gib")?;
        assert_eq!(e.draft.mapping["metrics"]["gpu.load_percent"]["tag"], 2);
        e.history(false);
        assert!(old == e.draft);
        e.history(true);
        assert_eq!(e.draft.slots.len(), old.slots.len() + 2);
        drop(e);
        let mut dest = Editor::blank()?;
        dest.paste()?;
        let name = dest.save_copy(&root)?;
        let mut restored = Editor::open(&root, &name)?;
        restored.pick_layer(0, false, false, false);
        assert_eq!(restored.chosen().len(), 2);
        let b = restored.build_device()?;
        assert_eq!(b.records, 4);
        assert_eq!(b.report()["tags"], 2);
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn portable_assets() -> Result<()> {
        let root = test_root()?;
        let mut e = pip()?;
        e.new_row(0x93)?;
        e.label("Подпись", &studio::default_font(), 20)?;
        e.layer_event(WM_KEYDOWN, VK_A as usize, 0, 0, true, false)?;
        e.copy_layers()?;
        let mut dest = Editor::blank()?;
        dest.paste()?;
        assert_eq!(dest.draft.slots.len(), e.draft.slots.len());
        let name = dest.save_copy(&root)?;
        let mut saved = Editor::open(&root, &name)?;
        saved.draft.index = saved.draft.slots.len() - 1;
        assert_eq!(saved.label_text(), Some("Подпись"));
        let b = saved.build_device()?;
        assert!(
            render(&b.bytes, &b.mapping, None, &["sample"])?.screens[0].0
                != theme_inspector::render_at(&b.bytes, &b.mapping, None, &["sample"], 300)?
                    .screens[0]
                    .0
        );
        let old = saved.draft.clone();
        let len = saved.base.len();
        saved.paste()?;
        saved.history(false);
        assert!(old == saved.draft);
        assert!(saved.base.len() >= len);
        Ok(())
    }
    #[test]
    fn zoom_anchor() {
        let mut view = View::default();
        let (x, y) = (364, 217);
        let expected = view.pixel(x, y);
        for _ in 0..7 {
            view.change(1, x, y);
        }
        assert_eq!(view.factor(), 800);
        let p = view.pixel(x, y);
        assert!((p % 480).abs_diff(expected % 480) <= 1 && (p / 480).abs_diff(expected / 480) <= 1);
        view.change(0, x, y);
        assert_eq!(view.pan, [0, 0]);
    }
}

#[cfg(test)]
#[test]
fn zoomed_hit_and_pan() -> Result<()> {
    let mut e = Editor::blank()?;
    e.view.naming = None;
    let dir = Path::new(".");
    e.run_tool(Tool::Number, studio::Choice::Source("cpu.load_percent"));
    assert_eq!(e.draft.slots.len(), 1);
    let initial = rect(e.row());
    e.view.change(5, 324, 312);
    let x = LEFT + e.view.scale(initial[0] + 30) - e.view.pan[0];
    let y = TOP + e.view.scale(initial[1] + 4) - e.view.pan[1];
    e.event(null_mut(), WM_LBUTTONDOWN, 1, x, y, dir)?;
    assert!(e.drag.is_some());
    e.event(null_mut(), WM_LBUTTONUP, 0, x + 50, y + 25, dir)?;
    assert_eq!(rect(e.row())[0], initial[0] + 10);
    assert_eq!(rect(e.row())[1], initial[1] + 5);
    let pan = e.view.pan;
    e.event(null_mut(), WM_MBUTTONDOWN, 0, x, y, dir)?;
    e.event(null_mut(), WM_MBUTTONUP, 0, x + 15, y - 20, dir)?;
    assert_eq!(e.view.pan, [pan[0] - 15, pan[1] + 20]);
    e.event(null_mut(), WM_KEYDOWN, VK_DELETE as usize, 0, 0, dir)?;
    assert!(e.draft.slots.is_empty());
    assert_eq!(e.build_device()?.records, 2);
    e.history(false);
    assert_eq!(e.draft.slots.len(), 1);
    Ok(())
}
