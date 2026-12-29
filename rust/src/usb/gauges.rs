use super::*;

pub(super) use theme_inspector::gauges::ring;
use theme_inspector::gauges::{CLEAR, RING, special, thickness};
#[cfg(test)]
use theme_inspector::gauges::{compile, masks, segment};
pub(super) fn square(p: &mut [i32; 4], axis: usize) {
    let size = p[axis].clamp(16, 320);
    p[2] = size;
    p[3] = size;
}
pub(super) fn toggle_shape(r: &mut [u8]) {
    let [x, y, w, h] = rect(r);
    let (nw, nh) = if ring(r) {
        r[RING] = 0;
        r[62] = 0;
        let dims = [
            u16::from_be_bytes([r[56], r[57]]) as i32,
            u16::from_be_bytes([r[58], r[59]]) as i32,
        ];
        r[56..60].fill(0);
        (dims[0].clamp(1, 480), dims[1].clamp(1, 320))
    } else {
        r[RING] = 1;
        r.copy_within(7..11, 56);
        let d = w.clamp(32, 160);
        (d, d)
    };
    set_rect(r, [x + (w - nw) / 2, y + (h - nh) / 2, nw, nh]);
}
impl Editor {
    pub(super) fn gauge_controls(&self, c: &Canvas) {
        let r = self.row();
        for (i, t) in ["Заливка", "Фон", "Рамка"].iter().enumerate() {
            c.button(654 + i as i32 * 87, 356, 82, t, self.part == i);
        }
        self.colors(c);
        c.button(654, 468, 122, "Прямая", !ring(r));
        c.button(788, 468, 122, "Круговая", ring(r));
        c.button(654, 513, 122, "Без фона", r[CLEAR] != 0);
        c.button(
            788,
            513,
            122,
            if r[63] == 1 {
                "Прозрачная"
            } else if r[11] == 1 {
                "С рамкой"
            } else {
                "Без рамки"
            },
            r[11] == 1 || r[63] == 1,
        );
        if ring(r) {
            c.panel(654, 555, 256, 26, 8, SOFT);
            c.text(654, 555, 36, 26, "−", 17, GREEN, DT_CENTER);
            c.text(
                690,
                555,
                184,
                26,
                &format!("{} px   ·   Настроить…", thickness(r)),
                14,
                WHITE,
                DT_CENTER,
            );
            c.text(874, 555, 36, 26, "+", 17, GREEN, DT_CENTER);
        } else {
            c.text(
                654,
                555,
                256,
                26,
                &format!(
                    "Настроить…   ·   {} дел.",
                    if special(r) { self.divisions() } else { 100 }
                ),
                14,
                GREEN,
                DT_CENTER,
            );
        }
    }
    pub(super) fn gauge_click(&mut self, x: i32, y: i32) {
        let r = self.row_mut();
        match y {
            356..=394 => self.part = ((x - 654) / 87) as usize,
            434..=457 => self.palette(x),
            468..=506 if ring(r) != (x >= 788) => {
                toggle_shape(r);
                if theme_inspector::gauges::styled(r) && matches!(r[42], 1 | 2) {
                    r[42] = 0
                }
            }
            513..=551 if x < 788 => r[CLEAR] ^= 1,
            513..=551 => {
                if r[11] == 1 {
                    r[11] = 0;
                    r[63] = 1;
                } else if r[63] == 1 {
                    r[63] = 0;
                } else {
                    r[11] = 1;
                }
            }
            555..=581 if ring(r) && !(690..874).contains(&x) => {
                let delta = if unsafe { GetKeyState(VK_SHIFT as i32) < 0 } {
                    5
                } else {
                    1
                };
                r[62] = (thickness(r) + if x < 690 { -delta } else { delta }).clamp(
                    if r[11] == 1 || r[63] == 1 { 3 } else { 1 },
                    rect(r)[2] / 2 - 1,
                ) as u8;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn pip_three_rings() -> Result<()> {
        let mut ed = Editor::open(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/legacy"),
            "Fallout Pip-Boy - Wasteland Monitor",
        )?;
        for (index, x) in [27, 191, 351].into_iter().enumerate() {
            ed.draft.index = 20 + index;
            assert!(ring(ed.row()));
            assert_eq!(rect(ed.row()), [x, 39, 104, 104]);
            assert_eq!(thickness(ed.row()), 9);
            assert_eq!(ed.row()[63], 1);
            let (_, track, steps) = masks(ed.row(), 100)?;
            assert!(track.iter().all(|v| *v == 0));
            assert_eq!(steps[54], 0);
        }
        let (src, _) = ed.compact()?;
        let (bytes, map) = compile(&src, &ed.draft.mapping)?;
        let reports = Map::parse(&serde_json::to_vec(&map)?)?
            .encode(&json!({"cpu.load_percent":42,"gpu.load_percent":67,"ram.load_percent":58}))?;
        assert_eq!(reports.iter().map(|p| p[2]).collect::<Vec<_>>(), [12]);
        assert_eq!(map["metrics"].as_object().unwrap().len(), 25);
        let scene = render(&bytes, &map, None, &["sample", "zero", "max"])?;
        let next = theme_inspector::render_at(&bytes, &map, None, &["sample"], 300)?;
        let mut diff = 0;
        for (i, (a, b)) in scene.screens[0]
            .0
            .chunks_exact(3)
            .zip(next.screens[0].0.chunks_exact(3))
            .enumerate()
        {
            if a != b {
                assert!((380..438).contains(&(i % 480)) && (273..319).contains(&(i / 480)));
                diff += 1;
            }
        }
        assert!(diff > 60);
        assert!(scene.screens[0].0 != scene.screens[1].0);
        assert!(scene.screens[0].0 != scene.screens[2].0);
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/legacy/themes/Fallout Pip-Boy - Wasteland Monitor");
        assert!(bytes == fs::read(folder.join("theme.dat"))?);
        for (i, cx) in [79, 243, 403].into_iter().enumerate() {
            ed.draft.index = i;
            let [x, y, w, _] = rect(ed.row());
            assert_eq!(x + w / 2, cx);
            assert_eq!(y + 14, 91);
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn ring_roundtrip() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut ed = Editor::open(&root, "CyberArasaka-Yellow")?;
        ed.draft.index = ed
            .draft
            .slots
            .iter()
            .position(|&i| ed.draft.table[i] == 0x8b)
            .unwrap();
        let raw_tag = ed.row()[2];
        let mut previous = ed.row().to_vec();
        for (x, at) in [(670, 14usize), (755, 12), (860, 16)] {
            ed.gauge_click(x, 370);
            ed.gauge_click(670 + at as i32 * 7, 440);
            assert_ne!(previous[at..at + 2], ed.row()[at..at + 2]);
            previous[at..at + 2].copy_from_slice(&ed.row()[at..at + 2]);
            assert_eq!(ed.row(), previous);
        }
        ed.gauge_click(840, 480);
        assert!(ring(ed.row()));
        ed.gauge_click(685, 530);
        let target = std::env::temp_dir().join(format!(
            "MiniDisplay-ring-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&target)?;
        fs::create_dir(target.join("Themes"))?;
        let name = ed.save_copy(&target)?;
        let dir = target.join("Themes").join(&name);
        let (b, _) = package(&dir)?;
        let m = read_json(&dir.join("mapping.json"))?;
        let encoded =
            Map::parse(&serde_json::to_vec(&m)?)?.encode(&json!({"cpu.load_percent":67}))?;
        let encoded = encoded[0];
        assert_eq!(encoded[2], 1 + ed.build_device()?.levels.div_ceil(9));
        let mut pairs = encoded[3..3 + 3 * encoded[2] as usize].chunks_exact(3);
        assert!(pairs.clone().any(|v| v == [raw_tag, 0, 67]));
        assert!(pairs.any(|v| v[0] != raw_tag && v[2] == 9));
        let mut again = Editor::open(&target, &name)?;
        again.draft.index = ed.draft.index;
        assert_eq!(again.row(), ed.row());
        assert_eq!(again.save_copy(&target)?, name);
        assert!(fs::read(dir.join("theme.dat"))? == b);
        render(&b, &m, None, &["zero", "sample", "max"])?;
        fs::remove_dir_all(target)?;
        Ok(())
    }
    #[test]
    fn transparent_pixels() -> Result<()> {
        let mut r = [0; 64];
        r[0] = 0x8b;
        r[CLEAR] = 1;
        set_rect(&mut r, [0, 0, 80, 80]);
        for shape in [0, 1] {
            r[RING] = shape;
            let (edge, track, steps) = masks(&r, 100)?;
            assert!(edge.iter().chain(&track).all(|&v| v == 0));
            if shape == 1 {
                assert_eq!(steps[40 * 80 + 40], 0);
                for i in 1..=100 {
                    assert!(steps.contains(&i));
                }
            }
            for start in (0..100).step_by(9) {
                if let Some(([x, y, w, h], atlas)) = segment(&r, &steps, start) {
                    for percentage in 0..=100 {
                        let level =
                            theme_inspector::arc_level(percentage, Some(start), 100) as usize;
                        for k in 0..(w * h) as usize {
                            let p =
                                steps[(y * 80 + x) as usize + k / w as usize * 80 + k % w as usize];
                            assert_eq!(
                                atlas[level * (w * h) as usize + k] > 0,
                                p > start && p <= start + 9 && p as i32 <= percentage
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
