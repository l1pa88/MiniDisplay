use super::*;
#[derive(Default)]
pub(super) struct Precision {
    pub entry: Option<(usize, String, bool)>,
    pub lines: [Option<i32>; 2],
}
impl Editor {
    pub(super) fn number_text(&self, i: usize) -> String {
        match &self.precision.entry {
            Some((j, t, true)) if *j == i => format!("[{t}]"),
            Some((j, t, _)) if *j == i => format!("{t}│"),
            _ if i >= 4 => self.plot_number(i).to_string(),
            _ => rect(self.row())[i].to_string(),
        }
    }
    pub(super) fn number_event(&mut self, msg: u32, wp: usize, _x: i32, _y: i32) -> Result<bool> {
        let Some((axis, t, first)) = &mut self.precision.entry else {
            return Ok(false);
        };
        if msg == WM_CHAR {
            if wp == 8 || (48..=57).contains(&wp) {
                if *first {
                    t.clear();
                    *first = false
                }
                if wp == 8 {
                    t.pop();
                } else if t.len() < 3 {
                    t.push(wp as u8 as char)
                }
            }
            return Ok(true);
        }
        let key = if msg == WM_KEYDOWN { wp as u16 } else { 0 };
        if key == VK_ESCAPE {
            self.precision.entry = None;
            self.message.clear();
            return Ok(true);
        }
        let save = key == VK_S && unsafe { GetKeyState(VK_CONTROL as i32) < 0 };
        if msg != WM_LBUTTONDOWN && !matches!(key, VK_TAB | VK_RETURN) && !save {
            return Ok(true);
        }
        let i = *axis;
        let untouched = *first;
        let val = t.parse::<i32>().ok();
        self.precision.entry = None;
        self.message.clear();
        if !untouched && let Some(n) = val {
            let old = self.draft.clone();
            let p = rect(self.row());
            if i >= 4 {
                self.plot_set(i, n);
                self.remember(old);
                return Ok(msg != WM_LBUTTONDOWN && !save);
            }
            ensure!(i < 2 || n > 0, "Размер должен быть больше нуля");
            if i >= 2 && self.row()[0] == 0x84 {
                self.scale_clip(i, n)?
            } else {
                self.change(i, n - p[i])
            }
            if rect(self.row())[i] != n {
                self.message = "Значение ограничено размером холста".into()
            }
            self.remember(old);
            self.focus_selection();
        }
        if key == VK_TAB && i < 4 {
            let count = if self.row()[0] == 0x93 { 2 } else { 4 };
            let j = (i + if unsafe { GetKeyState(VK_SHIFT as i32) < 0 } {
                count - 1
            } else {
                1
            }) % count;
            self.precision.entry = Some((j, rect(self.row())[j].to_string(), true));
        }
        Ok(msg != WM_LBUTTONDOWN && !save)
    }
    pub(super) fn snap_move(&self, old: &Draft, dx: i32, dy: i32) -> ([i32; 2], [Option<i32>; 2]) {
        let chosen = self.chosen();
        let p = layers::bounds(&old.table, &chosen);
        let mut delta = [dx, dy];
        let mut guides = [None, None];
        for a in 0..2 {
            if delta[a] == 0 {
                continue;
            }
            let mut best = 5;
            let mut adjust = 0;
            let limit = [480, 320][a];
            let origin = p[a] + delta[a];
            let span = p[a + 2];
            for b in std::iter::once([0, 0, 480, 320]).chain(
                old.slots
                    .iter()
                    .filter(|&&i| !chosen.contains(&i) && !self.hidden(i))
                    .map(|&i| rect(&old.table[i..])),
            ) {
                for (from, to) in [
                    (0, 0),
                    (span, b[a + 2]),
                    (span / 2, b[a + 2] / 2),
                    (0, b[a + 2]),
                    (span, 0),
                ] {
                    let target = b[a] + to;
                    let diff = target - origin - from;
                    let dist = self.view.scale(diff.abs());
                    if dist < best && origin + diff >= 0 && origin + diff + span <= limit {
                        best = dist;
                        adjust = diff;
                        guides[a] = Some(target);
                    }
                }
            }
            delta[a] += adjust;
        }
        (delta, guides)
    }
    pub(super) fn draw_guides(&self, c: &Canvas) {
        if self.drag.is_none() {
            return;
        }
        let col = 0xff87d2;
        if let Some(x) = self.precision.lines[0] {
            c.panel(
                LEFT + self.view.scale(x) - self.view.pan[0],
                TOP,
                1,
                400,
                0,
                col,
            )
        }
        if let Some(y) = self.precision.lines[1] {
            c.panel(
                LEFT,
                TOP + self.view.scale(y) - self.view.pan[1],
                600,
                1,
                0,
                col,
            )
        }
    }
    // Keep the root, background, startup records and other non-editable slots fixed.
    pub(super) fn reorder(&mut self, front: bool, all: bool) -> Result<()> {
        self.can_move()?;
        let old = self.draft.clone();
        let selected = self.chosen();
        let mut order = old.slots.clone();
        for _ in 0..if all { order.len() } else { 1 } {
            for k in 1..order.len() {
                let j = if front { order.len() - k } else { k };
                if selected.contains(&order[j - 1]) == front
                    && selected.contains(&order[j]) != front
                {
                    order.swap(j - 1, j);
                }
            }
        }
        let active = self.slot();
        let mut extra = vec![];
        for (&from, &to) in order.iter().zip(&old.slots) {
            if from == active {
                self.draft.index = old.slots.iter().position(|&s| s == to).unwrap()
            }
            if old.extra.contains(&from) {
                extra.push(to)
            }
            if from == to {
                continue;
            }
            self.draft.table[to..to + 64].copy_from_slice(&old.table[from..from + 64]);
            for key in ["layers", "labels"] {
                let value = &old.meta[key][from.to_string()];
                if value.is_object() {
                    self.draft.meta[key][to.to_string()] = value.clone()
                } else if let Some(m) = self.draft.meta[key].as_object_mut() {
                    m.remove(&to.to_string());
                }
            }
        }
        self.draft.extra = extra;
        self.reveal();
        self.message = if order == old.slots {
            "Достигнут край списка".into()
        } else {
            "Порядок изменён. Нижние строки рисуются поверх верхних.".into()
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_and_snap() -> Result<()> {
        let mut e = Editor::blank()?;
        e.view.naming = None;
        e.run_tool(Tool::Number, studio::Choice::Source("cpu.load_percent"));
        for (i, n) in [43, 64, 70, 30].into_iter().enumerate() {
            e.event(
                null_mut(),
                WM_LBUTTONDOWN,
                1,
                710 + 134 * (i % 2) as i32,
                265 + 64 * (i / 2) as i32,
                Path::new("."),
            )?;
            for c in n.to_string().chars() {
                e.number_event(WM_CHAR, c as usize, 0, 0)?;
            }
            e.number_event(WM_KEYDOWN, VK_RETURN as usize, 0, 0)?;
            assert_eq!(rect(e.row())[i], n);
        }
        let (d, l) = e.snap_move(&e.draft, 163, 83);
        assert_eq!(d, [162, 81]);
        assert_eq!(l, [Some(240), Some(160)]);
        e.history(false);
        assert_ne!(rect(e.row())[3], 30);
        Ok(())
    }
    #[test]
    fn order_and_metadata() -> Result<()> {
        let mut e = Editor::blank()?;
        for text in ["A", "B", "C"] {
            e.new_row(0x93)?;
            e.row_mut()[15..18].fill(255);
            e.label(text, &studio::default_font(), 20)?;
        }
        let slot = e.slot();
        e.draft.meta["layers"][slot.to_string()] = json!({"name":"third"});
        let old = e.draft.clone();
        e.layer_event(WM_KEYDOWN, VK_PRIOR as usize, 0, 0, true, true)?;
        assert_eq!(e.draft.index, 0);
        assert_eq!(e.label_text(), Some("C"));
        assert_eq!(
            e.draft.meta["layers"][e.slot().to_string()]["name"],
            "third"
        );
        e.history(false);
        assert!(old == e.draft);
        e.pick_layer(1, true, false, false);
        e.reorder(false, false)?;
        assert_eq!(e.chosen().len(), 2);
        assert_eq!(e.draft.index, 0);
        assert_eq!(e.label_text(), Some("B"));
        Ok(())
    }
}
