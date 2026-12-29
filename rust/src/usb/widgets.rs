use super::*;
use studio::{Choice, default_font, read_asset};
use theme_inspector::gauges::styled;
const CLOCKS: [&str; 7] = ["4:5", "4:5:6", "3/2/1", "1-2-3", "3/2", "2/3/1", "3/2 4:5"];
const MODES: [&str; 5] = ["Шкала", "График", "Стрелка", "Градиент", "Пороги"];
pub(super) fn choose(h: HWND, t: Tool) -> Option<Choice> {
    let options: Vec<String> = match t {
        Tool::Clock => CLOCKS
            .iter()
            .map(|f| theme_inspector::samples::datetime(f.as_bytes(), "sample"))
            .collect(),
        Tool::Format => [
            "Исходное значение",
            "Округлить до целого",
            "Целое + единица",
            "Одна десятичная + единица",
            "Пересчитать единицы · целое",
            "Пересчитать единицы · десятичная",
        ]
        .map(String::from)
        .to_vec(),
        _ => [
            "Линейный график",
            "Стрелочный прибор",
            "Дуга",
            "Сегментированная шкала",
            "Градиентная шкала",
            "Цвет по порогам 60 / 85 %",
            "Время",
            "Дата",
            "Изображение PNG…",
            "Анимация GIF…",
        ]
        .map(String::from)
        .to_vec(),
    };
    let i = unsafe {
        let menu = CreatePopupMenu();
        for (i, s) in options.iter().enumerate() {
            AppendMenuW(menu, MF_STRING, i + 1, wide(s).as_ptr());
        }
        let mut pos = zeroed();
        GetCursorPos(&mut pos);
        let v = TrackPopupMenu(menu, TPM_RETURNCMD, pos.x, pos.y, 0, h, null());
        DestroyMenu(menu);
        (v as usize).checked_sub(1)?
    };
    if t == Tool::More {
        if i == 8 {
            return Tool::Png.choose(h);
        }
        if i == 9 {
            return Tool::Gif.choose(h);
        }
        if i < 6 {
            return Some(Choice::Plot(i, Editor::pick(h, true)?));
        }
    }
    Some(Choice::Command(i))
}
fn setup(r: &mut [u8]) {
    if !styled(r) {
        r[40..51].copy_from_slice(&[77, 68, 0, 0, 0, 1, 104, 0, 0xf9, 0xc8, 6]);
    }
}
impl Editor {
    pub(super) fn plot(&mut self, k: usize, key: &str) -> Result<()> {
        self.add_metric(true, key)?;
        let r = self.row_mut();
        setup(r);
        if matches!(k, 1 | 2) {
            gauges::toggle_shape(r);
            r[43..47].copy_from_slice(&[0, 225, 0, 135]);
            r[11] = u8::from(k == 1);
            if k == 1 {
                r[16..18].copy_from_slice(&pack(0x7797a8));
                r[62] = 7;
            }
        }
        if k == 0 {
            set_rect(r, [150, 122, 180, 76])
        }
        if k == 3 {
            r[47] = 12
        }
        r[42] = [1, 2, 0, 0, 3, 4][k];
        self.advanced = true;
        Ok(())
    }
    pub(super) fn plot_number(&self, i: usize) -> i32 {
        let r = self.row();
        match i {
            4 | 5 => {
                let j = 43 + 2 * (i - 4);
                if !styled(r) {
                    return if i == 4 { 0 } else { 360 };
                }
                u16::from_be_bytes([r[j], r[j + 1]]) as i32
            }
            _ if !styled(r) => 0,
            _ if matches!(r[42], 1 | 5 | 6) => r[50] as i32,
            _ => r[47] as i32,
        }
    }
    pub(super) fn plot_set(&mut self, i: usize, n: i32) {
        let r = self.row_mut();
        setup(r);
        match i {
            4 | 5 => {
                let j = 43 + 2 * (i - 4);
                r[j..j + 2].copy_from_slice(&(n.clamp(0, 360) as u16).to_be_bytes())
            }
            _ if r[42] == 6 => r[50] = (n.clamp(4, 16) as u8).next_multiple_of(4),
            _ if matches!(r[42], 1 | 5) => r[50] = n.clamp(4, 10) as u8,
            _ => r[47] = n.clamp(0, 100) as u8,
        }
    }
    pub(super) fn plot_panel(&self, c: &Canvas) {
        let r = self.row();
        let m = if styled(r) { r[42] as usize } else { 0 };
        let stepped = m == 5;
        let smooth = m == 6;
        let m = if smooth || stepped { 1 } else { m };
        if m == 1 {
            c.button(
                654,
                457,
                162,
                if smooth {
                    "Линия · 18"
                } else if stepped {
                    "Ступени · 18"
                } else {
                    "Линия · 5"
                },
                stepped || smooth,
            );
        }
        for (i, label) in MODES.iter().enumerate() {
            let (x, y, w) = if i < 3 {
                (654 + i as i32 * 87, 356, 82)
            } else {
                (654 + (i - 3) as i32 * 132, 398, 124)
            };
            c.button(x, y, w, label, m == i)
        }
        for (i, title) in [
            "Начало °",
            "Конец °",
            if m == 1 { "Точки" } else { "Сегм." },
        ]
        .iter()
        .enumerate()
        {
            let x = 654 + i as i32 * 87;
            if i < 2 && !gauges::ring(r) {
                continue;
            }
            c.text(x, 438, 82, 24, title, 14, MUTED, DT_CENTER);
            c.panel(x, 463, 82, 32, 6, SOFT);
            c.text(
                x,
                463,
                82,
                32,
                &self.number_text(i + 4),
                16,
                WHITE,
                DT_CENTER,
            )
        }
        if m == 3 || m == 4 {
            c.text(654, 497, 90, 32, "До цвета", 14, MUTED, 0);
            for (i, &col) in COLORS.iter().enumerate() {
                let x = 746 + i as i32 * 18;
                c.panel(x, 506, 15, 15, 4, col);
                let v = pack(col);
                if r[48..50] == v {
                    outline(c, x - 1, 505, 17, 17, WHITE)
                }
            }
        } else {
            c.text(
                654,
                497,
                256,
                32,
                if m == 1 {
                    if smooth {
                        "4–16 точек · шаг 4 · 10 с"
                    } else {
                        "4–10 точек · пик за 10 с"
                    }
                } else {
                    if gauges::ring(r) {
                        "0° сверху · по часовой стрелке"
                    } else {
                        "0 — сплошная · до 100 сегм."
                    }
                },
                14,
                MUTED,
                DT_CENTER,
            )
        }
        c.button(654, 534, 256, "‹  Цвета и форма", false)
    }
    pub(super) fn plot_click(&mut self, x: i32, y: i32) {
        if y >= 534 {
            self.advanced = false;
            return;
        }
        if (457..493).contains(&y)
            && (654..816).contains(&x)
            && styled(self.row())
            && matches!(self.row()[42], 1 | 5 | 6)
        {
            let r = self.row_mut();
            r[42] = match r[42] {
                1 => 5,
                5 => 6,
                _ => 1,
            };
            r[50] = if r[42] == 6 {
                r[50].clamp(4, 16).next_multiple_of(4)
            } else {
                r[50].clamp(4, 10)
            };
            return;
        }
        if (463..495).contains(&y) {
            let i = 4 + ((x - 654) / 87) as usize;
            if i < 6 && !gauges::ring(self.row()) {
                return;
            }
            self.precision.entry = Some((i, self.plot_number(i).to_string(), true));
            return;
        }
        let r = self.row_mut();
        if (498..530).contains(&y) && x >= 746 && styled(r) && matches!(r[42], 3 | 4) {
            if let Some(&v) = COLORS.get(((x - 746) / 18) as usize) {
                r[48..50].copy_from_slice(&pack(v))
            }
            return;
        }
        if y >= 436 {
            return;
        }
        setup(r);
        let mode = if y < 398 {
            (x - 654) / 87
        } else {
            3 + (x - 654) / 132
        };
        if mode == 1 && gauges::ring(r) || mode == 2 && !gauges::ring(r) {
            gauges::toggle_shape(r)
        }
        if mode == 1 {
            r[47] = 0
        }
        if mode == 2 && r[43..47] == [0, 0, 1, 104] {
            r[43..47].copy_from_slice(&[0, 225, 0, 135])
        }
        r[42] = mode as u8;
    }
    pub(super) fn widget(&mut self, t: Tool, k: usize) -> Result<()> {
        if t == Tool::Format {
            return self.format_number(k);
        }
        if t == Tool::More {
            self.new_row(0x8e)?;
            let r = self.row_mut();
            r[2] = 21;
            r[11..15].copy_from_slice(&[1, 255, 255, 255]);
            set_rect(r, [170, 140, 140, 40]);
        }
        let f = CLOCKS[if t == Tool::More {
            if k == 6 { 0 } else { 2 }
        } else {
            k
        }];
        let r = self.row_mut();
        r[45..].fill(0);
        r[45..45 + f.len()].copy_from_slice(f.as_bytes());
        let rec = Record::parse(self.row())?;
        let off = rec.asset();
        let size = self.draft.table[64..]
            .chunks_exact(64)
            .filter_map(|row| Record::parse(row).ok())
            .map(|r| r.asset())
            .filter(|&v| v > off)
            .min()
            .unwrap_or(self.base.len())
            .saturating_sub(off);
        if t == Tool::More || size < 15 * rec.word(21) * rec.word(19) {
            self.clock_font(&default_font(), 24)?
        } else {
            self.fit_clock()?
        }
        Ok(())
    }
    fn fit_clock(&mut self) -> Result<()> {
        let r = self.row_mut();
        let [x, y, _, _] = rect(r);
        let w = theme_inspector::samples::datetime(&r[45..], "sample").len()
            * u16::from_be_bytes([r[21], r[22]]) as usize;
        let h = u16::from_be_bytes([r[19], r[20]]) as i32;
        ensure!(w <= 480, "Уменьшите шрифт часов");
        set_rect(r, [x, y, w as i32, h]);
        Ok(())
    }
    pub(super) fn clock_font(&mut self, path: &Path, px: u16) -> Result<()> {
        let font = fontdue::Font::from_bytes(read_asset(path)?, fontdue::FontSettings::default())
            .map_err(anyhow::Error::msg)?;
        let mut glyphs = vec![];
        let (mut w, mut top, mut bottom) = (1usize, 0, 0);
        for c in "0123456789.-/ :".chars() {
            ensure!(font.lookup_glyph_index(c) != 0, "Нет символа {c}");
            let m = font.metrics(c, px as f32);
            ensure!(m.width <= 160 && m.height <= 160, "Размер шрифта");
            w = w.max(m.width + 2);
            top = top.max(m.ymin + m.height as i32);
            bottom = bottom.min(m.ymin);
            glyphs.push(font.rasterize(c, px as f32));
        }
        let h = (top - bottom) as usize;
        ensure!((1..=320).contains(&h), "Высота часов");
        let mut atlas = vec![0; 21 * w * h];
        for (i, (m, mask)) in glyphs.iter().enumerate() {
            for (j, &v) in mask.iter().enumerate() {
                let y = (top - m.ymin) as usize - m.height + j / m.width;
                atlas[i * w * h + y * w + (w - m.width) / 2 + j % m.width] = v;
            }
        }
        self.append(self.slot(), &atlas)?;
        let r = self.row_mut();
        r[19..21].copy_from_slice(&(h as u16).to_be_bytes());
        for col in r[21..45].chunks_exact_mut(2) {
            col.copy_from_slice(&(w as u16).to_be_bytes())
        }
        self.fit_clock()
    }
}
fn pack(col: u32) -> [u8; 2] {
    let cv = |shift: u32, n: u32| (((col >> shift) & 255) * n + 127) / 255;
    (((cv(16, 31) << 11) | (cv(8, 63) << 5) | cv(0, 31)) as u16).to_be_bytes()
}

fn units(key: &str, convert: bool) -> Result<(u8, &'static str)> {
    let (native, alt, unit) = match key.rsplit('_').next().unwrap_or("") {
        "mhz" => ("MHz", "GHz", 1),
        "mbps" => ("Mbps", "MB/s", 2),
        "c" => ("°C", "°F", 3),
        "gib" => ("GiB", "TiB", 4),
        "mps" => ("m/s", "km/h", 5),
        "percent" => ("%", "", 0),
        "w" => ("W", "", 0),
        "rpm" => ("rpm", "", 0),
        "fps.fps" => ("FPS", "", 0),
        _ => ("", "", 0),
    };
    ensure!(!convert || unit != 0, "Для датчика нет другой единицы");
    Ok(if convert { (unit, alt) } else { (0, native) })
}
impl Editor {
    fn format_number(&mut self, k: usize) -> Result<()> {
        let mut slot = self.slot();
        let group = self.draft.meta["layers"][slot.to_string()]["group"]
            .as_u64()
            .unwrap_or(0);
        if group != 0 && self.row()[46..48] == *b"MD" {
            let members: Vec<usize> = self
                .draft
                .slots
                .iter()
                .copied()
                .filter(|&i| self.draft.meta["layers"][i.to_string()]["group"] == group)
                .collect();
            let leads: Vec<_> = members
                .iter()
                .copied()
                .filter(|&i| self.draft.meta["layers"][i.to_string()]["number_role"] == "main")
                .collect();
            if leads.len() == 1 {
                slot = leads[0];
                for &j in members.iter().rev() {
                    if self.draft.meta["layers"][j.to_string()]["number_role"] != "part" {
                        continue;
                    }
                    ensure!(!self.locked(j), "Разблокируйте компоненты числа");
                    self.draft.index = self
                        .draft
                        .slots
                        .iter()
                        .position(|&i| i == j)
                        .context("Слой")?;
                    self.delete_widget()?;
                    if j < slot {
                        slot -= 64
                    }
                }
                self.draft.index = self
                    .draft
                    .slots
                    .iter()
                    .position(|&i| i == slot)
                    .context("Число")?;
            }
        }
        let r = self.row();
        ensure!(r[0] == 0x92, "Выберите число");
        let tag = r[2];
        let (name, b) = self.draft.mapping["metrics"]
            .as_object()
            .context("Нет метрик")?
            .iter()
            .find(|(_, v)| v["tag"] == tag)
            .context("Нет датчика")?;
        let key = b["source"].as_str().unwrap_or(name).to_owned();
        let (unit, suffix) = units(&key, k >= 4)?;
        let decimal = k == 3 || k == 5;
        let [x, y, w, h] = rect(r);
        let ink = [r[12], r[13]];
        let font: [u8; 30] = r[16..46].try_into()?;
        let digit = (0..10)
            .map(|i| u16::from_be_bytes([r[22 + 2 * i], r[23 + 2 * i]]) as i32)
            .max()
            .unwrap()
            .max(1);
        if decimal {
            ensure!(
                key != "weather.temperature_c",
                "Для отрицательных значений выберите целое"
            )
        }
        let r = self.row_mut();
        if k == 0 {
            r[46..50].fill(0);
            return Ok(());
        }
        r[46..50].copy_from_slice(&[77, 68, unit, decimal as u8]);
        if k == 1 {
            return Ok(());
        }
        r[11] = 2;
        let mut next = x + w + 2;
        let mut added = vec![];
        if decimal {
            self.new_row(0x93)?;
            self.label(".", &default_font(), h.clamp(10, 48) as u16)?;
            let r = self.row_mut();
            r[15..18].copy_from_slice(&[ink[0], ink[1], 255]);
            let [_, _, a, b] = rect(r);
            set_rect(r, [next, y + h - b, a, b]);
            next += a + 2;
            added.push(self.slot());
            self.new_row(0x92)?;
            let r = self.row_mut();
            r[2] = tag;
            r[12..14].copy_from_slice(&ink);
            r[15] = 255;
            r[16..46].copy_from_slice(&font);
            r[46..50].copy_from_slice(&[77, 68, unit, 2]);
            set_rect(r, [next, y, digit, h]);
            next += digit + 2;
            added.push(self.slot());
        }
        if !suffix.is_empty() {
            self.new_row(0x93)?;
            self.label(suffix, &default_font(), (h * 4 / 5).clamp(10, 48) as u16)?;
            let r = self.row_mut();
            r[15..18].copy_from_slice(&[ink[0], ink[1], 255]);
            let [_, _, a, b] = rect(r);
            set_rect(r, [next, y + (h - b) / 2, a, b]);
            next += a;
            added.push(self.slot());
        }
        ensure!(next <= 480, "Сдвиньте число левее для единиц");
        self.draft.index = self.draft.slots.iter().position(|&i| i == slot).unwrap();
        self.draft.extra = added;
        if !self.draft.extra.is_empty() {
            self.draft.meta["layers"][slot.to_string()]["number_role"] = json!("main");
            for i in &self.draft.extra {
                self.draft.meta["layers"][i.to_string()]["number_role"] = json!("part")
            }
            self.regroup(true)?
        }
        Ok(())
    }
}
// Keep original shared sensor bindings in the project. Allocate transport tags only on build.
pub(super) fn formats(bytes: &mut [u8], mapping: &mut Value) -> Result<()> {
    let metrics = mapping["metrics"].as_object_mut().context("Нет метрик")?;
    let original = metrics.clone();
    let fmt = |r: &[u8]| r[0] == 0x92 && r[46..48] == *b"MD";
    let rows = bytes[64..4096].chunks_exact(64);
    if !rows.clone().any(fmt) {
        return Ok(());
    }
    metrics.retain(|_, m| {
        rows.clone()
            .any(|r| matches!(r[0], 0x92 | 0x8b) && !fmt(r) && m["tag"] == r[2])
    });
    for r in bytes[64..4096].chunks_exact_mut(64).filter(|r| fmt(r)) {
        let (name, b) = original
            .iter()
            .find(|(_, v)| v["tag"] == r[2])
            .context("Нет датчика числа")?;
        let key = b["source"].as_str().unwrap_or(name);
        let f = json!([r[48], r[49]]);
        ensure!(r[48] <= 5 && r[49] <= 2, "Формат числа");
        let tag = if let Some(v) = metrics
            .values()
            .find(|v| v["source"] == key && v["format"] == f)
        {
            v["tag"].as_u64().context("Тег")? as u8
        } else {
            let t = (1u8..=63)
                .find(|t| {
                    *t != 21
                        && !metrics.contains_key(&format!("fmt_{t}"))
                        && !metrics.values().any(|v| v["tag"] == *t)
                })
                .context("Нет тега для дробной части")?;
            metrics.insert(
                format!("fmt_{t}"),
                json!({"tag":t,"source":key,"signed":b["signed"]==true,"format":f}),
            );
            t
        };
        r[2] = tag;
        r[14] = 0;
        r[46..50].fill(0)
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dir(name: &str) -> Result<PathBuf> {
        let root = std::env::temp_dir().join(format!(
            "md-widgets-{name}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir_all(root.join("Themes"))?;
        Ok(root)
    }
    fn verify(e: &Editor) -> Result<()> {
        let build = e.build_device()?;
        validate_theme(&build.bytes)?;
        let pic = render(
            &build.bytes,
            &build.mapping,
            None,
            &["zero", "sample", "max"],
        )?;
        if build.mapping["metrics"].as_object().unwrap().is_empty() {
            let photo = Photo {
                tags: Default::default(),
                date: "2027-12-10".into(),
                time: "17:35:12".into(),
            };
            let live = render(&build.bytes, &build.mapping, Some(&photo), &["snapshot"])?;
            assert!(live.screens[0].0 != pic.screens[0].0);
        } else {
            assert!(pic.screens[0].0 != pic.screens[2].0);
        }
        let map = Map::parse(&serde_json::to_vec(&build.mapping)?)?;
        for p in [0, 42, 100] {
            map.encode(&json!({"cpu.load_percent":p}))?;
        }
        Ok(())
    }
    #[test]
    fn all_plots() -> Result<()> {
        let root = dir("plot")?;
        for k in 0..6 {
            let mut e = Editor::blank()?;
            e.plot(k, "cpu.load_percent")?;
            verify(&e)?;
            let file = root.join(format!("{k}.mdtheme"));
            e.export_project(&file)?;
            let ed = Editor::import_project(&file)?;
            verify(&ed)?;
            assert!(ed.build_device()?.bytes == e.build_device()?.bytes);
            if k == 0 {
                e.plot_set(6, 10);
                assert_eq!(e.build_device()?.records, 31);
                verify(&e)?;
            }
        }
        Ok(())
    }
    #[test]
    fn stepped_history() -> Result<()> {
        let mut e = Editor::blank()?;
        e.plot(0, "cpu.load_percent")?;
        e.plot_click(700, 470);
        assert_eq!(e.row()[42], 5);
        e.plot_set(6, 10);
        verify(&e)?;
        let b = e.build_device()?;
        let map = Map::parse(&serde_json::to_vec(&b.mapping)?)?;
        let values = [100, 93, 81, 62, 50, 45, 33, 12, 4, 0];
        let mut heights = [0u8; 10];
        for packet in
            map.encode(&json!({"cpu.load_percent":100,"_history":{"cpu.load_percent":values}}))?
        {
            for t in packet[3..].chunks_exact(3).take(packet[2] as usize) {
                let plot = &b.mapping["metrics"]
                    .as_object()
                    .unwrap()
                    .values()
                    .find(|m| m["tag"] == t[0])
                    .unwrap()["plot"];
                heights[plot[2].as_u64().unwrap() as usize - 1] += t[2];
            }
        }
        assert_eq!(heights, [18, 17, 15, 11, 9, 8, 6, 2, 1, 0]);
        e.plot_click(700, 470);
        assert_eq!(e.row()[42], 6);
        e.plot_set(6, 16);
        verify(&e)?;
        e.plot_click(700, 470);
        assert_eq!(e.row()[42], 1);
        Ok(())
    }
    #[test]
    fn history_and_banks() -> Result<()> {
        let mut e = Editor::blank()?;
        e.plot(0, "cpu.load_percent")?;
        let b = e.build_device()?;
        let m = Map::parse(&serde_json::to_vec(&b.mapping)?)?;
        let packet = m.encode(
            &json!({"cpu.load_percent":100,"_history":{"cpu.load_percent":[100,75,50,25,0,50]}}),
        )?;
        let mut codes = vec![0; 5];
        for r in packet {
            for triple in r[3..].chunks_exact(3).take(r[2] as usize) {
                let v = b.mapping["metrics"]
                    .as_object()
                    .unwrap()
                    .values()
                    .find(|m| m["tag"] == triple[0])
                    .unwrap();
                if triple[2] != 0 {
                    let at = v["plot"][2].as_u64().unwrap() as usize - 1;
                    assert_eq!(codes[at], 0);
                    codes[at] = v["plot"][1].as_u64().unwrap() * 9 + triple[2] as u64;
                }
            }
        }
        assert_eq!(codes, [20, 14, 8, 2, 11]);
        Ok(())
    }
    #[test]
    fn formatted_group_replaces_parts() -> Result<()> {
        let mut e = Editor::blank()?;
        e.add_metric(false, "cpu.clock_mhz")?;
        e.format_number(5)?;
        assert_eq!(e.draft.slots.len(), 4);
        let b = e.build_device()?;
        let m = Map::parse(&serde_json::to_vec(&b.mapping)?)?;
        let pkt = m.encode(&json!({"cpu.clock_mhz":5528}))?;
        assert_eq!(pkt[0][2], 2);
        assert_eq!((pkt[0][5], pkt[0][8]), (5, 5));
        e.format_number(2)?;
        assert_eq!(e.draft.slots.len(), 2);
        e.format_number(0)?;
        assert_eq!(e.draft.slots.len(), 1);
        Ok(())
    }
    #[test]
    fn png_and_clock_roundtrip() -> Result<()> {
        let root = dir("png")?;
        let mut e = Editor::blank()?;
        let path = root.join("alpha.png");
        image::RgbaImage::from_pixel(32, 32, image::Rgba([255, 0, 0, 128])).save(&path)?;
        e.png(&path, false)?;
        e.scale_clip(2, 48)?;
        let b = e.build_device()?;
        let pic = render(&b.bytes, &b.mapping, None, &["sample"])?;
        assert!(pic.screens[0].0.chunks_exact(3).any(|p| p == [128, 0, 0]));
        e.widget(Tool::More, 6)?;
        for i in 0..CLOCKS.len() {
            e.widget(Tool::Clock, i)?;
            verify(&e)?
        }
        e.widget(Tool::More, 7)?;
        let name = e.save_copy(&root)?;
        let ed = Editor::open(&root, &name)?;
        assert_eq!(ed.draft.slots.len(), 3);
        verify(&ed)
    }
}
