use super::*;
const PAGE: usize = 8;
#[derive(Default)]
pub(super) struct Layers {
    pub open: bool,
    pub scroll: usize,
    pub rename: Option<String>,
    canvas: bool,
}
pub(super) fn bounds(table: &[u8], slots: &[usize]) -> [i32; 4] {
    let (mut l, mut t, mut r, mut b) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for &i in slots {
        let [x, y, w, h] = rect(&table[i..]);
        l = l.min(x);
        t = t.min(y);
        r = r.max(x + w);
        b = b.max(y + h);
    }
    [l, t, r - l, b - t]
}
fn shift(dst: &mut [u8], source: &[u8], slots: &[usize], dx: i32, dy: i32) {
    let [x, y, w, h] = bounds(source, slots);
    let dx = dx.clamp((-x).min(0), (480 - x - w).max(0));
    let dy = dy.clamp((-y).min(0), (320 - y - h).max(0));
    for &i in slots {
        let [a, b, _, _] = rect(&source[i..]);
        dst[i + 3..i + 5].copy_from_slice(&((a + dx) as i16).to_be_bytes());
        dst[i + 5..i + 7].copy_from_slice(&((b + dy) as i16).to_be_bytes());
    }
}
impl Editor {
    fn layer(&self, i: usize) -> &Value {
        &self.draft.meta["layers"][i.to_string()]
    }
    pub(super) fn hidden(&self, i: usize) -> bool {
        self.layer(i)["hidden"] == true
    }
    pub(super) fn locked(&self, i: usize) -> bool {
        self.layer(i)["locked"] == true
    }
    fn group(&self, i: usize) -> u64 {
        self.layer(i)["group"].as_u64().unwrap_or(0)
    }
    pub(super) fn chosen(&self) -> Vec<usize> {
        let mut v = vec![self.slot()];
        for &slot in &self.draft.extra {
            if slot != self.slot() && self.draft.slots.contains(&slot) {
                v.push(slot)
            }
        }
        v
    }
    fn members(&self, slot: usize) -> Vec<usize> {
        let group = self.group(slot);
        self.draft
            .slots
            .iter()
            .copied()
            .filter(|&j| j == slot || group != 0 && self.group(j) == group)
            .collect()
    }
    pub(super) fn reveal(&mut self) {
        let n = self.draft.index;
        self.layers.scroll = self
            .layers
            .scroll
            .min(self.draft.slots.len().saturating_sub(PAGE));
        if n < self.layers.scroll {
            self.layers.scroll = n
        }
        if n >= self.layers.scroll + PAGE {
            self.layers.scroll = n + 1 - PAGE
        }
    }
    pub(super) fn pick_layer(&mut self, index: usize, ctrl: bool, range: bool, individual: bool) {
        let slot = self.draft.slots[index];
        let mut set = if ctrl { self.chosen() } else { vec![] };
        let batch = if individual {
            vec![slot]
        } else if range {
            let a = index.min(self.draft.index);
            let b = index.max(self.draft.index);
            self.draft.slots[a..=b]
                .iter()
                .flat_map(|&i| self.members(i))
                .collect()
        } else {
            self.members(slot)
        };
        if ctrl && batch.iter().all(|i| set.contains(i)) && set.iter().any(|i| !batch.contains(i)) {
            set.retain(|i| !batch.contains(i));
        } else {
            for i in batch {
                if !set.contains(&i) {
                    set.push(i)
                }
            }
        }
        let active = if set.contains(&slot) { slot } else { set[0] };
        self.draft.index = self.draft.slots.iter().position(|&i| i == active).unwrap();
        set.retain(|&i| i != active);
        self.draft.extra = set;
        self.reveal();
    }
    pub(super) fn can_move(&self) -> Result<()> {
        ensure!(
            !self.chosen().iter().any(|&i| self.locked(i)),
            "В выделении есть заблокированный слой"
        );
        Ok(())
    }
    pub(super) fn regroup(&mut self, create: bool) -> Result<()> {
        let v = self.chosen();
        ensure!(!create || v.len() > 1, "Выберите несколько слоёв с Ctrl");
        let g = (1..=64)
            .find(|&n| !self.draft.slots.iter().any(|&i| self.group(i) == n))
            .unwrap();
        for i in v {
            self.draft.meta["layers"][i.to_string()]["group"] =
                if create { json!(g) } else { Value::Null };
        }
        self.clean_groups();
        Ok(())
    }
    pub(super) fn clean_groups(&mut self) {
        for &i in &self.draft.slots {
            if self.group(i) != 0 && self.members(i).len() == 1 {
                self.draft.meta["layers"][i.to_string()]["group"] = Value::Null;
            }
        }
    }
    fn units(&self) -> Vec<Vec<usize>> {
        let mut out: Vec<Vec<usize>> = vec![];
        for i in self.chosen() {
            let g = self.group(i);
            if let Some(unit) = out.iter_mut().find(|u| g != 0 && self.group(u[0]) == g) {
                unit.push(i)
            } else {
                out.push(vec![i])
            }
        }
        out
    }
    fn arrange(&mut self, cmd: usize) -> Result<()> {
        self.can_move()?;
        let source = self.draft.table.clone();
        let mut units = self.units();
        let outer = bounds(&source, &self.chosen());
        let target = if self.layers.canvas || units.len() == 1 {
            [0, 0, 480, 320]
        } else {
            outer
        };
        let axis = if cmd < 6 { cmd / 3 } else { cmd - 6 };
        if cmd >= 6 {
            ensure!(
                units.len() >= 3,
                "Для распределения выберите три элемента или группы"
            );
            units.sort_by_key(|u| bounds(&source, u)[axis]);
        }
        let space = target[axis + 2]
            - units
                .iter()
                .map(|u| bounds(&source, u)[axis + 2])
                .sum::<i32>();
        ensure!(
            cmd < 6 || space >= 0,
            "Недостаточно места для равных промежутков"
        );
        let mut cursor = target[axis];
        for (k, unit) in units.iter().enumerate() {
            let p = bounds(&source, unit);
            let dest = if cmd >= 6 {
                let pos = cursor
                    + (space * k as i32 + (units.len() as i32 - 1) / 2) / (units.len() as i32 - 1);
                cursor += p[axis + 2];
                pos
            } else {
                target[axis] + (target[axis + 2] - p[axis + 2]) * (cmd % 3) as i32 / 2
            };
            let mut delta = [0, 0];
            delta[axis] = dest - p[axis];
            shift(&mut self.draft.table, &source, unit, delta[0], delta[1]);
        }
        Ok(())
    }
    pub(super) fn translate(&mut self, old: &Draft, dx: i32, dy: i32) {
        let v = self.chosen();
        shift(&mut self.draft.table, &old.table, &v, dx, dy);
    }
    pub(super) fn multi_outline(&self, c: &Canvas) {
        for i in self.chosen() {
            if i == self.slot() || self.hidden(i) {
                continue;
            }
            let [x, y, w, h] = rect(&self.draft.table[i..]);
            outline(
                c,
                LEFT + self.view.scale(x) - self.view.pan[0],
                TOP + self.view.scale(y) - self.view.pan[1],
                self.view.scale(w),
                self.view.scale(h),
                0x6bbaff,
            );
        }
    }
    pub(super) fn remove_selection(&mut self) -> Result<()> {
        self.can_move()?;
        let mut selection = self.chosen();

        selection.sort_unstable();
        for i in selection.into_iter().rev() {
            self.draft.index = self.draft.slots.iter().position(|&s| s == i).unwrap();
            self.delete_widget()?;
        }
        self.reveal();
        Ok(())
    }
    fn caption(&self, slot: usize) -> String {
        if let Some(name) = self.layer(slot)["name"].as_str() {
            return name.into();
        }
        let r = &self.draft.table[slot..];
        match r[0] {
            0x84 if r[15] == 1 => "PNG".into(),
            0x84 => "GIF".into(),
            0x93 => self.draft.meta["labels"][slot.to_string()]["text"]
                .as_str()
                .unwrap_or("Подпись")
                .into(),
            0x8e => if r[45] == b'4' {
                "Время"
            } else {
                "Дата"
            }
            .into(),
            _ => {
                let name = self.draft.mapping["metrics"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .find(|(_, m)| m["tag"] == r[2])
                    .map(|(k, m)| m["source"].as_str().unwrap_or(k))
                    .unwrap_or("Датчик");
                if let Some(label) = scale_label(name) {
                    return label;
                }
                SOURCES
                    .iter()
                    .find(|s| s.0 == name)
                    .map(|s| s.1)
                    .unwrap_or(name)
                    .into()
            }
        }
    }

    pub(super) fn tabs(&self, c: &Canvas) {
        for (i, s) in ["Свойства", "Слои"].iter().enumerate() {
            let x = 644 + 140 * i as i32;
            let on = self.layers.open == (i == 1);
            c.panel(x, 76, 136, 28, 8, if on { SOFT } else { BG });
            c.text(
                x,
                76,
                136,
                28,
                s,
                15,
                if on { GREEN } else { MUTED },
                DT_CENTER,
            );
        }
    }
    pub(super) fn panel_layers(&self, c: &Canvas) {
        let n = self.draft.slots.len();
        let start = self.layers.scroll.min(n.saturating_sub(PAGE));
        let v = self.chosen();
        c.text(
            650,
            110,
            184,
            28,
            &format!("Выбрано {} из {}", v.len(), n),
            15,
            WHITE,
            0,
        );
        let btn = |x, y, w, s: &str, on| {
            c.panel(x, y, w, 28, 8, if on { GREEN } else { SOFT });
            c.text(x, y, w, 28, s, 14, if on { BG } else { WHITE }, DT_CENTER);
        };
        btn(838, 110, 34, "↑", false);
        btn(879, 110, 34, "↓", false);
        for (j, &i) in self.draft.slots.iter().skip(start).take(PAGE).enumerate() {
            let y = 143 + j as i32 * 28;
            let selected = v.contains(&i);
            if selected {
                c.panel(646, y, 272, 26, 6, 0x21463f);
            }
            if self.slot() == i {
                c.panel(646, y + 3, 3, 20, 1, GREEN);
            }
            let r = &self.draft.table[i..];
            let ty = match r[0] {
                0x93 => "T",
                0x84 if r[15] == 1 => "PNG",
                0x84 => "GIF",
                0x8e => "◷",
                0x8b if gauges::ring(r) => "◯",
                0x8b => "▰",
                _ => "#",
            };
            let g = self.group(i);
            c.text(
                650,
                y,
                31,
                26,
                ty,
                13,
                if selected { GREEN } else { MUTED },
                DT_CENTER,
            );
            let name = self.caption(i);
            c.text(
                683,
                y,
                if g == 0 { 164 } else { 135 },
                26,
                &name,
                14,
                if self.hidden(i) { MUTED } else { WHITE },
                0,
            );
            if g != 0 {
                c.text(817, y, 30, 26, &format!("Г{g}"), 13, GREEN, DT_CENTER)
            }
            c.text(
                848,
                y,
                33,
                26,
                if self.hidden(i) { "○" } else { "●" },
                14,
                if self.hidden(i) { MUTED } else { GREEN },
                DT_CENTER,
            );
            c.text(
                881,
                y,
                35,
                26,
                if self.locked(i) { "Блок" } else { "—" },
                13,
                if self.locked(i) { 0xffc267 } else { MUTED },
                DT_CENTER,
            );
        }
        let grouped = v
            .iter()
            .all(|&i| self.group(i) != 0 && self.group(i) == self.group(self.slot()));
        if let Some(t) = &self.layers.rename {
            c.panel(649, 373, 265, 28, 6, SOFT);
            c.text(656, 373, 252, 28, &format!("{t}│"), 15, WHITE, 0);
        } else {
            btn(
                649,
                373,
                133,
                if grouped {
                    "Разгруппировать"
                } else {
                    "В группу"
                },
                false,
            );
            btn(787, 373, 127, "Имя слоя", false);
        }
        c.text(651, 406, 121, 26, "Выровнять", 15, WHITE, 0);
        btn(
            766,
            405,
            148,
            if self.layers.canvas || self.units().len() == 1 {
                "По экрану"
            } else {
                "По выделению"
            },
            false,
        );
        for (j, label) in ["Слева", "Центр X", "Справа", "Сверху", "Центр Y", "Снизу"]
            .iter()
            .enumerate()
        {
            btn(
                649 + j as i32 % 3 * 90,
                439 + j as i32 / 3 * 33,
                85,
                label,
                false,
            );
        }
        btn(649, 506, 130, "Интервал X", false);
        btn(784, 506, 130, "Интервал Y", false);
        btn(649, 539, 130, "На слой назад", false);
        btn(784, 539, 130, "На слой вперёд", false);
        c.text(
            649,
            566,
            265,
            18,
            &format!(
                "{}–{} из {}   ·   Shift — до края",
                start + 1,
                (start + PAGE).min(n),
                n
            ),
            13,
            MUTED,
            DT_CENTER,
        );
    }
    pub(super) fn rename_event(&mut self, msg: u32, wp: usize) -> bool {
        let Some(t) = self.layers.rename.as_mut() else {
            return false;
        };
        if msg == WM_CHAR {
            if wp == 8 {
                t.pop();
            } else if let Some(ch) =
                char::from_u32(wp as u32).filter(|ch| !ch.is_control() && t.chars().count() < 32)
            {
                t.push(ch)
            }
        } else if msg == WM_KEYDOWN && wp == VK_ESCAPE as usize {
            self.layers.rename = None;
        } else if msg == WM_LBUTTONDOWN || msg == WM_KEYDOWN && wp == VK_RETURN as usize {
            let name = self.layers.rename.take().unwrap();
            let old = self.draft.clone();
            let i = self.slot().to_string();
            self.draft.meta["layers"][i]["name"] = if name.trim().is_empty() {
                Value::Null
            } else {
                json!(name.trim())
            };
            self.remember(old);
            return msg != WM_LBUTTONDOWN;
        }
        true
    }
    pub(super) fn layer_event(
        &mut self,
        msg: u32,
        wp: usize,
        x: i32,
        y: i32,
        ctrl: bool,
        shift: bool,
    ) -> Result<bool> {
        let click = msg == WM_LBUTTONDOWN;
        let key = if msg == WM_KEYDOWN { wp as u16 } else { 0 };
        if click && (644..920).contains(&x) && (76..104).contains(&y) {
            self.layers.open = x >= 784;
            if self.layers.open {
                self.reveal();
            }
            return Ok(true);
        }
        let old = self.draft.clone();
        let active = self.layers.open;
        if key == VK_F2 || active && click && (373..401).contains(&y) && (787..914).contains(&x) {
            self.layers.open = true;
            self.layers.rename = Some(
                self.layer(self.slot())["name"]
                    .as_str()
                    .unwrap_or("")
                    .into(),
            );
            return Ok(true);
        }
        if ctrl && matches!(key, VK_PRIOR | VK_NEXT) {
            self.reorder(key == VK_NEXT, shift)?;
        } else if ctrl && key == VK_G {
            self.regroup(!shift)?;
            self.layers.open = true;
        } else if ctrl && key == VK_A {
            self.draft.extra = self
                .draft
                .slots
                .iter()
                .copied()
                .filter(|&i| i != self.slot())
                .collect();
            self.layers.open = true;
        } else if active && msg == WM_MOUSEWHEEL {
            self.scroll_by(if ((wp >> 16) as i16) > 0 { -3 } else { 3 });
        } else if active && click && (638..926).contains(&x) && (105..585).contains(&y) {
            match y {
                110..138 if x >= 838 => self.scroll_by(if x < 877 { -8 } else { 8 }),
                143..367 => {
                    let index = self.layers.scroll + ((y - 143) / 28) as usize;
                    if let Some(&slot) = self.draft.slots.get(index) {
                        if x >= 848 {
                            let key = if x >= 881 { "locked" } else { "hidden" };
                            let on = self.layer(slot)[key] != true;
                            self.draft.meta["layers"][slot.to_string()][key] = json!(on);
                        } else {
                            self.pick_layer(index, ctrl, shift, unsafe {
                                GetKeyState(VK_MENU as i32) < 0
                            });
                        }
                    }
                }
                373..401 if x < 783 => {
                    let g = self.group(self.slot());
                    self.regroup(g == 0 || self.chosen().iter().any(|&i| self.group(i) != g))?;
                }
                405..433 if x >= 766 => {
                    if self.units().len() == 1 {
                        self.message =
                            "Для выравнивания по выделению выберите несколько слоёв или групп"
                                .into()
                    } else {
                        self.layers.canvas = !self.layers.canvas
                    }
                }
                439..500 if (649..914).contains(&x) => {
                    self.arrange(((y - 439) / 33 * 3 + (x - 649) / 90) as usize)?
                }
                539..568 => self.reorder(x >= 784, shift)?,
                506..534 => self.arrange(if x < 783 { 6 } else { 7 })?,
                _ => {}
            }
        } else {
            return Ok(false);
        }
        self.remember(old);
        Ok(true)
    }
    fn scroll_by(&mut self, n: i32) {
        self.layers.scroll = (self.layers.scroll as i32 + n)
            .clamp(0, self.draft.slots.len().saturating_sub(PAGE) as i32)
            as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> Result<Editor> {
        Editor::open(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/legacy"),
            "Fallout Pip-Boy - Wasteland Monitor",
        )
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn layer_roundtrip() -> Result<()> {
        let mut e = project()?;
        let original = e.build_device()?.bytes;
        e.layer_event(WM_LBUTTONDOWN, 1, 833, 85, false, false)?;
        assert!(e.layers.open);
        e.layer_event(WM_LBUTTONDOWN, 1, 707, 182, true, false)?;
        assert_eq!(e.chosen().len(), 2);
        e.layer_event(WM_LBUTTONDOWN, 1, 701, 390, false, false)?;
        e.pick_layer(0, false, false, false);
        assert_eq!(e.chosen().len(), 2);
        e.layer_event(WM_KEYDOWN, VK_F2 as usize, 0, 0, false, false)?;
        for ch in "Процессор".chars() {
            assert!(e.rename_event(WM_CHAR, ch as usize));
        }
        e.rename_event(WM_KEYDOWN, VK_RETURN as usize);
        assert_eq!(e.caption(e.slot()), "Процессор");
        assert!(original == e.build_device()?.bytes);
        e.layer_event(WM_LBUTTONDOWN, 1, 897, 182, false, false)?;
        assert!(e.can_move().is_err());
        e.layer_event(WM_LBUTTONDOWN, 1, 861, 182, false, false)?;
        let hidden = e.build_device()?;
        assert_eq!(hidden.records, 30);
        assert!(hidden.bytes != original);
        let root = std::env::temp_dir().join(format!(
            "md-layers-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir_all(root.join("Themes"))?;
        let name = e.save_copy(&root)?;
        let mut e = Editor::open(&root, &name)?;
        e.pick_layer(1, false, false, false);
        assert_eq!(e.chosen().len(), 2);
        assert!(e.hidden(e.slot()) && e.locked(e.slot()));
        e.layers.open = true;
        e.layer_event(WM_LBUTTONDOWN, 1, 897, 182, false, false)?;
        e.layer_event(WM_LBUTTONDOWN, 1, 861, 182, false, false)?;
        assert!(e.build_device()?.bytes == original);
        e.layer_event(WM_KEYDOWN, VK_G as usize, 0, 0, true, true)?;
        assert_eq!(e.group(e.slot()), 0);
        e.history(false);
        assert_ne!(e.group(e.slot()), 0);
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn rigid_drag_and_distribution() -> Result<()> {
        let mut e = project()?;
        e.pick_layer(2, false, true, false);
        assert_eq!(e.chosen().len(), 3);
        e.arrange(6)?;
        assert_eq!(rect(&e.draft.table[e.draft.slots[1]..])[0], 208);
        let old = e.draft.clone();
        e.translate(&old, 1000, 1000);
        assert_eq!(rect(e.row()), [414, 292, 66, 28]);
        assert_eq!(rect(&e.draft.table[e.draft.slots[0]..]), [90, 292, 66, 28]);
        e.regroup(true)?;
        let pre = e.draft.table.clone();
        e.arrange(1)?;
        assert_eq!(bounds(&e.draft.table, &e.chosen()), [45, 292, 390, 28]);
        assert_eq!(rect(&pre[e.slot()..])[0] - rect(e.row())[0], 45);
        e.pick_layer(1, false, false, true);
        assert_eq!(e.chosen().len(), 1);
        e.pick_layer(1, false, false, false);
        assert_eq!(e.chosen().len(), 3);
        let before = e.draft.clone();
        e.remove_selection()?;
        assert_eq!(e.draft.slots.len() + 3, before.slots.len());
        e.remember(before.clone());
        e.history(false);
        assert!(e.draft == before);
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn layer_metadata_moves_with_record() -> Result<()> {
        let mut e = project()?;
        e.pick_layer(2, false, false, false);
        e.layers.rename = Some("ОЗУ".into());
        e.rename_event(WM_KEYDOWN, VK_RETURN as usize);
        e.pick_layer(0, false, false, false);
        e.delete_widget()?;
        assert_eq!(e.caption(e.draft.slots[1]), "ОЗУ");
        Ok(())
    }
}
