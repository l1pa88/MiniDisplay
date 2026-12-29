//! Device-only planning. Draft records and original pixels are never modified.
use super::*;
use theme_inspector::display::{H, W};
use theme_inspector::gauges as planner;
const ROWS: usize = 63;
const SOFT_ROWS: usize = planner::PROFILE_ROWS;
const SOFT_TAGS: usize = 28;
const LIMIT: usize = 16 * 1024 * 1024;

pub(super) struct Build {
    pub bytes: Vec<u8>,
    pub mapping: Value,
    pub baked: Vec<usize>,
    pub levels: u8,
    pub records: usize,
    tags: usize,
    free_tags: usize,
    high_tag: u64,
}
impl Build {
    pub fn risk(&self) -> Option<&'static str> {
        if self.records > SOFT_ROWS {
            Some("Слишком много записей для профиля. Возможны пропуски полей.")
        } else if self.tags > SOFT_TAGS || self.high_tag > 29 {
            Some("Теги вне проверенного диапазона. Возможны пропуски полей.")
        } else {
            None
        }
    }
    pub fn available(&self) -> String {
        format!(
            "Запас по профилю   ·   записи  {}   ·   теги  {}   ·   размер файла  {:.2} МиБ",
            SOFT_ROWS.saturating_sub(self.records),
            SOFT_TAGS.saturating_sub(self.tags),
            (LIMIT - self.bytes.len()) as f64 / 1048576.
        )
    }
    pub fn report(&self) -> Value {
        json!({"records":self.records,"free_records":ROWS-self.records,"tags":self.tags,
        "free_editor_tags":self.free_tags,"highest_tag":self.high_tag,"bytes":self.bytes.len(),
        "free_bytes":LIMIT-self.bytes.len(),"baked_labels":self.baked.len(),
        "estimated_safe_records":SOFT_ROWS,"tested_tags":SOFT_TAGS,"warning":self.risk()})
    }
    pub fn paint(&self, c: &Canvas) {
        let s = format!(
            "Записи {}/{}     Теги {}/{}     Файл {:.2}/16 МиБ     В фоне {}",
            self.records,
            SOFT_ROWS,
            self.tags,
            SOFT_TAGS,
            self.bytes.len() as f64 / 1048576.,
            self.baked.len()
        );
        c.text(
            24,
            514,
            600,
            22,
            &s,
            14,
            if self.risk().is_some() { RED } else { MUTED },
            DT_CENTER,
        );
    }
}
// Only editor-generated fields are aliases. Keep vendor IDs, modifiers and the
// editable bindings intact. A ring sector is not equal to its source percent.
fn share_tags(bytes: &mut [u8], mapping: &mut Value) -> Result<()> {
    let metrics = mapping["metrics"].as_object_mut().context("Нет метрик")?;
    let mut keys = std::collections::BTreeMap::new();
    let mut aliases = vec![];
    for (name, m) in metrics.iter() {
        let tag = m["tag"].as_u64().context("Нет тега")? as u8;
        if !matches!(tag, 1..=63)
            || tag == 21
            || m["gauge"] == true
            || !m["plot"].is_null()
            || !m["format"].is_null()
            || !rows().any(|i| matches!(bytes[i], 0x92 | 0x8b) && bytes[i + 2] == tag)
        {
            continue;
        }
        let source = m["source"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(name);
        let key = (source.to_owned(), m["signed"] == true);
        let first = *keys.entry(key).or_insert(tag);
        if first != tag
            && name == &format!("field_{tag}")
            && !rows()
                .any(|i| bytes[i] != 0 && !matches!(bytes[i], 0x92 | 0x8b) && bytes[i + 2] == tag)
        {
            aliases.push((name.clone(), tag, first));
        }
    }
    for (name, old, new) in aliases {
        for i in rows() {
            if matches!(bytes[i], 0x92 | 0x8b) && bytes[i + 2] == old {
                bytes[i + 2] = new
            }
        }
        metrics.remove(&name);
    }
    Ok(())
}
fn overlaps(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}
fn rows() -> impl Iterator<Item = usize> {
    (64..4096).step_by(64)
}
fn background(t: &[u8]) -> Option<usize> {
    let root = rows().find(|&i| t[i] == 0x81)?;
    let next = root + 64;
    let (at, j) = if next < 4096 && t[next] == 0x84 && rect(&t[next..]) == [0, 0, 480, 320] {
        (next, 15)
    } else {
        (root, 18)
    };
    let r = &t[at..at + 64];
    if rect(r) != [0, 0, 480, 320] || r[j] > 1 || r[j + 1] != 0 {
        return None;
    }
    let offset = Record::parse(r).ok()?.asset();
    if offset < 4096 {
        return None;
    }
    for other in rows().filter(|&i| i != at && t[i] != 0) {
        let rec = Record::parse(&t[other..other + 64]).ok()?;
        if (offset..offset + W * H * 2).contains(&rec.asset()) {
            return None;
        }
    }
    Some(at)
}
fn composite(dst: &mut [u8], r: &Record, mask: &[u8]) {
    let ink = rgb(r.word(15));
    for (i, &m) in mask.iter().enumerate() {
        let a = m as u32 * r.raw[17] as u32 / 255;
        if a == 0 {
            continue;
        }
        let at = 2 * ((r.y + i / r.w) * W + r.x + i % r.w);
        let old = rgb(u16::from_le_bytes([dst[at], dst[at + 1]]) as usize);
        let ch = |j: usize, n: u32| {
            ((old[j] as u32 * (255 - a) + ink[j] as u32 * a) * n + 32512) / 65025
        };
        let v = ((ch(0, 31) << 11) | (ch(1, 63) << 5) | ch(2, 31)) as u16;
        dst[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
}
impl Editor {
    pub(super) fn build_device(&self) -> Result<Build> {
        let mut table = self.draft.table.clone();
        let mut hidden = false;
        for &i in &self.draft.slots {
            if self.hidden(i) {
                table[i..i + 64].fill(0);
                hidden = true;
            }
        }
        let mut baked = vec![];
        let mut bg = None;
        if self.draft.meta["labels"].is_object()
            && let Some(back) = background(&table)
        {
            for i in rows().filter(|&i| i > back) {
                if table[i] != 0x93 || !self.draft.meta["labels"][i.to_string()]["text"].is_string()
                {
                    continue;
                }
                let p = rect(&table[i..]);
                if p[0] < 0 || p[1] < 0 || p[0] + p[2] > 480 || p[1] + p[3] > 320 {
                    continue;
                }
                // Do not move text behind an earlier widget or an unmerged label.
                if (back + 64..i)
                    .step_by(64)
                    .any(|k| table[k] != 0 && overlaps(p, rect(&table[k..])))
                {
                    continue;
                }
                table[i..i + 64].fill(0);
                baked.push(i);
            }
            bg = Some(back);
        }
        let (mut bytes, _) = self.compact_table(&table)?;
        if let Some(back) = bg
            && !baked.is_empty()
        {
            let start = Record::parse(&bytes[back..back + 64])?.asset();
            let dst = bytes
                .get_mut(start..start + W * H * 2)
                .context("Повреждён фон")?;
            for &i in &baked {
                let r = Record::parse(&self.draft.table[i..i + 64])?;
                let mask = self
                    .base
                    .get(r.asset()..r.asset() + r.w * r.h)
                    .context("Повреждена подпись")?;
                composite(dst, &r, mask);
            }
        }
        if hidden || !baked.is_empty() {
            let mut to = 64;
            for i in rows() {
                if bytes[i] != 0 {
                    bytes.copy_within(i..i + 64, to);
                    to += 64;
                }
            }
            bytes[to..4096].fill(0);
        }
        let levels = planner::resolution(&bytes);
        let mut mapping = if planner::needed(&bytes) {
            let (out, map) = planner::compile(&bytes, &self.draft.mapping)?;
            bytes = out;
            map
        } else {
            theme_inspector::gauges::prioritize_animations(&mut bytes)?;
            self.draft.mapping.clone()
        };
        ensure!(
            bytes.len() <= LIMIT,
            "Сборка больше 16 МиБ. Уменьшите GIF или удалите тяжёлые виджеты."
        );
        if hidden {
            let metrics = mapping["metrics"].as_object_mut().context("Нет метрик")?;
            metrics.retain(|_, m| {
                rows().any(|i| matches!(bytes[i], 0x92 | 0x8b) && m["tag"] == bytes[i + 2])
            });
        }
        widgets::formats(&mut bytes, &mut mapping)?;
        share_tags(&mut bytes, &mut mapping)?;
        let records = rows().filter(|&i| bytes[i] != 0).count();
        let metrics = mapping["metrics"].as_object().context("Нет метрик")?;
        let tags = metrics.len();
        let high_tag = metrics
            .values()
            .filter_map(|m| m["tag"].as_u64())
            .max()
            .unwrap_or(0);
        let free_tags = (1..=63)
            .filter(|&t| {
                t != 21
                    && !metrics.values().any(|m| m["tag"] == t)
                    && !rows().any(|i| bytes[i] != 0 && bytes[i + 2] == t)
            })
            .count();
        Ok(Build {
            bytes,
            mapping,
            baked,
            levels,
            records,
            tags,
            free_tags,
            high_tag,
        })
    }
    pub(super) fn refresh_build(&mut self) -> Result<()> {
        if self.cache.as_ref().is_some_and(|(key, _)| {
            key.table == self.draft.table
                && key.mapping == self.draft.mapping
                && key.meta == self.draft.meta
        }) {
            return Ok(());
        }
        self.cache = None;
        self.cache = Some((self.draft.clone(), self.build_device()?));
        Ok(())
    }
    pub(super) fn divisions(&self) -> u8 {
        self.cache
            .as_ref()
            .map(|(_, b)| b.levels)
            .unwrap_or_else(|| planner::resolution(&self.draft.table))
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
    fn add(e: &mut Editor, x: i32, y: i32) -> Result<()> {
        e.new_row(0x93)?;
        set_rect(e.row_mut(), [x, y, 1, 1]);
        e.row_mut()[15..18].fill(255);
        e.label("RAM", &studio::default_font(), 14)
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn editable_after_bake() -> Result<()> {
        let mut e = project()?;
        let original = e.build_device()?;
        let root = std::env::temp_dir().join(format!(
            "mini-bake-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir_all(root.join("Themes"))?;
        add(&mut e, 170, 260)?;
        let built = e.build_device()?;
        assert_eq!(built.baked.len(), 1);
        assert_eq!((built.records, built.tags, built.levels), (31, 25, 27));
        assert_eq!(built.bytes.len(), original.bytes.len());
        assert!(built.bytes != original.bytes);
        let name = e.save_copy(&root)?;
        let mut saved = Editor::open(&root, &name)?;
        saved.draft.index = saved.draft.slots.len() - 1;
        assert_eq!(saved.label_text(), Some("RAM"));
        assert!(saved.build_device()?.bytes == built.bytes);
        saved.label("CPU", &studio::default_font(), 14)?;
        assert!(saved.build_device()?.bytes != built.bytes);
        saved.save_copy(&root)?;
        let mut again = Editor::open(&root, &name)?;
        again.draft.index = again.draft.slots.len() - 1;
        assert_eq!(again.label_text(), Some("CPU"));
        again.delete_widget()?;
        assert!(again.build_device()?.bytes == original.bytes);
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn preserve_layer_order_and_animated_background() -> Result<()> {
        let mut e = project()?;
        add(&mut e, 380, 273)?;
        assert!(e.build_device()?.baked.is_empty());
        let mut e = Editor::open(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join(".."),
            "SmartMonitor - Simple",
        )?;
        add(&mut e, 0, 0)?;
        assert!(e.build_device()?.baked.is_empty());
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn capacity_and_undo() -> Result<()> {
        let mut e = project()?;
        for _ in 0..3 {
            add(&mut e, 380, 273)?;
        }
        assert!(e.build_device()?.risk().is_some() || e.build_device()?.levels < 27);
        for _ in 0..3 {
            e.delete_widget()?;
        }
        let before = e.draft.clone();
        for _ in 0..10 {
            add(&mut e, 180, 270)?;
        }
        let built = e.build_device()?;
        assert_eq!(built.baked.len(), 10);
        assert_eq!(built.levels, 27);
        assert!(built.risk().is_none());
        e.remember(before);
        e.refresh_build()?;
        e.history(false);
        e.refresh_build()?;
        assert!(e.cache.as_ref().unwrap().1.baked.is_empty());
        e.history(true);
        e.refresh_build()?;
        assert_eq!(e.cache.as_ref().unwrap().1.baked.len(), 10);
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn same_source_retains_draft_bindings() -> Result<()> {
    let mut b = vec![0; 4096];
    for (slot, tag) in [(3, 1), (4, 2), (5, 3), (6, 4)] {
        b[64 * slot] = 0x92;
        b[64 * slot + 2] = tag;
    }
    let mut map = json!({"metrics":{"cpu.load_percent":{"tag":1},"field_2":{"tag":2,"source":"cpu.load_percent"},"field_3":{"tag":3,"source":"cpu.load_percent","signed":true},"field_4":{"tag":4,"source":"cpu.load_percent","gauge":true}}});
    share_tags(&mut b, &mut map)?;
    assert_eq!([b[258], b[322], b[386]], [1, 3, 4]);
    assert_eq!(map["metrics"].as_object().unwrap().len(), 3);
    Ok(())
}
