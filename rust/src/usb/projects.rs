use super::*;
use std::io::{Read, Write};
use windows_sys::Win32::UI::Controls::Dialogs::*;

const MAX: usize = 18 * 1024 * 1024;
const MAGIC: &[u8; 8] = b"MDTHEME1";
fn stamp() -> String {
    let [y, m, d, h, min, s, _] = hid::local();
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();
    format!("{y:04}-{m:02}-{d:02} {h:02}-{min:02}-{s:02}-{suffix:09}")
}
fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("Нет папки")?;
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(".md-{}.tmp", stamp()));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let res = (|| -> Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}
fn strip_paths(meta: &mut Value) {
    if let Some(labels) = meta["labels"].as_object_mut() {
        for l in labels.values_mut() {
            if let Some(m) = l.as_object_mut() {
                m.remove("font");
            }
        }
    }
}
#[derive(Default)]
pub(super) struct Journal {
    pub changed: Option<Instant>,
    pub draft: Option<PathBuf>,
    pub restored: bool,
    pub saved: bool,
}
impl Editor {
    pub(super) fn dirty(&mut self) {
        self.journal.changed = Some(Instant::now());
        self.journal.saved = false;
    }
    fn pack(&self, portable: bool) -> Result<Vec<u8>> {
        let (layout, sizes) = self.compact()?;
        let mut meta = self.draft.meta.clone();
        meta["sizes"] = sizes;
        if portable {
            strip_paths(&mut meta)
        }
        let pending = if portable {
            Value::Null
        } else {
            json!({"index":self.draft.index,"text":self.input,"title":self.view.naming,"renamed":self.view.renamed,"rename":self.layers.rename})
        };
        let head = serde_json::to_vec(
            &json!({"pending":pending,"name":self.name,"fresh":self.view.fresh,"meta":meta,"mapping":self.draft.mapping}),
        )?;
        ensure!(
            head.len() <= 1024 * 1024 && layout.len() <= 16777216,
            "Проект слишком велик"
        );
        let mut data = Vec::with_capacity(layout.len() + head.len() + 44);
        data.extend(MAGIC);
        data.extend((head.len() as u32).to_le_bytes());
        data.extend(head);
        data.extend(layout);
        let digest = Sha256::digest(&data);
        data.extend(digest);
        Ok(data)
    }
    fn unpack(path: &Path, portable: bool) -> Result<Self> {
        let mut data = vec![];
        fs::File::open(path)?
            .take(MAX as u64 + 1)
            .read_to_end(&mut data)?;
        ensure!(
            (4140..=MAX).contains(&data.len()) && data.starts_with(MAGIC),
            "Неверный формат .mdtheme"
        );
        let (raw, check) = data.split_at(data.len() - 32);
        ensure!(&Sha256::digest(raw)[..] == check, "Файл темы повреждён");
        let n = u32::from_le_bytes(raw[8..12].try_into()?) as usize;
        ensure!(
            n <= 1024 * 1024 && n + 12 + 4096 <= raw.len(),
            "Неверная длина данных"
        );
        let mut info: Value = serde_json::from_slice(&raw[12..12 + n])?;
        let b = raw[12 + n..].to_vec();
        validate_theme(&b)?;
        let mut meta = info["meta"].take();
        let mapping = info["mapping"].take();
        let name = info["name"].as_str().context("Нет имени темы")?;
        ensure!(
            !name.trim().is_empty()
                && name.chars().count() <= 180
                && !name
                    .chars()
                    .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
                && !name.ends_with(['.', ' ']),
            "Недопустимое имя"
        );
        if portable {
            strip_paths(&mut meta)
        }
        for row in b[64..4096].chunks_exact(64).filter(|r| r[0] != 0) {
            ensure!(
                matches!(row[0], 0x81 | 0x84 | 0x8b | 0x8e | 0x92 | 0x93 | 0x94),
                "Неизвестный виджет"
            );
            let rec = Record::parse(row)?;
            let off = rec.asset();
            if off != 0 {
                ensure!((4096..b.len()).contains(&off), "Повреждён ресурс");
            }
            if row[0] == 0x84 || row[0] == 0x81 {
                let j = if row[0] == 0x84 { 15 } else { 18 };
                ensure!(off != 0 || row[0] == 0x81, "Нет изображения");
                if off != 0 {
                    ensure!(
                        off + rec.w
                            * rec.h
                            * row[j].max(1) as usize
                            * (2 + usize::from(row[j + 1] != 0))
                            <= b.len(),
                        "Повреждены кадры"
                    );
                }
            }
        }
        ensure!(
            meta.is_object() && mapping["metrics"].is_object(),
            "Неверный проект"
        );
        for key in ["labels", "layers"] {
            ensure!(
                meta[key]
                    .as_object()
                    .is_none_or(|m| m.values().all(|v| v.is_object())),
                "Повреждены слои"
            );
        }
        for r in b[64..4096].chunks_exact(64).filter(|r| r[0] != 0) {
            let rec = Record::parse(r)?;
            let len = match r[0] {
                0x93 => rec.w * rec.h,
                0x92 => rec.word(20) * (0..12).map(|j| rec.word(22 + j * 2)).sum::<usize>(),
                // Native vendor clocks may use a compact atlas.
                0x8e => rec.word(19) * rec.word(21),
                _ => 0,
            };
            ensure!(
                len == 0 || rec.asset() >= 4096 && rec.asset() + len <= b.len(),
                "Повреждён атлас"
            );
        }
        let mut ed = Self::from_parts(name, b, mapping, meta)?;
        if portable || info["fresh"] == true {
            ed.personal = false;
            ed.view.fresh = true;
            ed.name = name
                .trim_start_matches("Моя тема · ")
                .chars()
                .take(48)
                .collect();
        }
        if !portable {
            let state = &info["pending"];
            ed.view.renamed = state["renamed"].as_str().map(str::to_owned);
            if let Some(title) = state["title"].as_str() {
                ed.view.naming = Some(title.to_owned());
            }
            if let Some(i) = state["index"]
                .as_u64()
                .map(|n| n as usize)
                .filter(|&n| n < ed.draft.slots.len())
            {
                ed.pick_layer(i, false, false, true);
                if ed.row()[0] == 0x93
                    && let Some(t) = state["text"].as_str()
                {
                    ed.input = Some(t.to_owned());
                }
                if let Some(t) = state["rename"].as_str() {
                    ed.layers.open = true;
                    ed.layers.rename = Some(t.to_owned());
                }
            }
        }
        if portable {
            let built = ed.build_device()?;
            render(&built.bytes, &built.mapping, None, &["sample", "max"])?;
        }
        ed.journal.restored = true;
        Ok(ed)
    }
    pub(in super::super) fn checkpoint(&mut self, root: &Path, force: bool) {
        if self
            .journal
            .changed
            .is_none_or(|t| !force && t.elapsed() < Duration::from_millis(900))
            || self.drag.is_some()
        {
            return;
        }
        let path = self
            .journal
            .draft
            .clone()
            .unwrap_or_else(|| root.join("Drafts").join(format!("{}.mdtheme", stamp())));
        match self.pack(false).and_then(|b| atomic(&path, &b)) {
            Ok(()) => {
                self.journal.draft = Some(path);
                self.journal.changed = None;
                self.journal.saved = true;
            }
            Err(e) => {
                self.message = format!("Черновик не сохранён. {e}");
                self.journal.changed = Some(Instant::now());
            }
        }
    }
    pub(in super::super) fn keep_draft(&mut self, root: &Path) -> bool {
        self.dirty();
        self.checkpoint(root, true);
        self.journal.saved
    }
    pub(in super::super) fn discard_checkpoint(&mut self) {
        if let Some(p) = self.journal.draft.take() {
            let _ = fs::remove_file(p);
        }
        self.journal.changed = None;
    }
    pub(super) fn rename_saved(&self, root: &Path, name: &str) -> Result<()> {
        let old = &self.name;
        let paths = |d: &str| (root.join(d).join(old), root.join(d).join(name));
        let (src, dst) = paths("Themes");
        let (h, j) = paths("History");
        let settings = root.join(APP);
        let fav = root.join("Favorites.json");
        let mut cfg = if settings.exists() {
            read_json(&settings)?
        } else {
            Value::Null
        };
        let mut stars = if fav.exists() {
            read_json(&fav)?
        } else {
            Value::Null
        };
        let before = stars.clone();
        let active = cfg["activeTheme"].as_str() == Some(old);
        if let Some(items) = stars.as_array_mut() {
            for v in items {
                if v.as_str() == Some(old) {
                    *v = json!(name)
                }
            }
        }
        fs::rename(&src, &dst)?;
        if let Err(err) = fs::rename(&h, &j) {
            fs::rename(&dst, &src)?;
            return Err(err.into());
        }
        let result = (|| -> Result<()> {
            if stars != before {
                save(&fav, &serde_json::to_vec(&stars)?)?;
            }
            if active {
                cfg["activeTheme"] = json!(name);
                save(&settings, &serde_json::to_vec(&cfg)?)?;
            }
            Ok(())
        })();
        if let Err(err) = result {
            fs::rename(&dst, &src)?;
            fs::rename(&j, &h)?;
            if stars != before {
                save(&fav, &serde_json::to_vec(&before)?)?;
            }
            return Err(err);
        }
        Ok(())
    }
    pub(super) fn archive(&self, root: &Path, dest: &Path, stage: &Path) -> Result<()> {
        let dir = root.join("History").join(&self.name);
        fs::create_dir_all(&dir)?;
        let backup = dir.join(stamp());
        let marker = dir.join("pending.json");
        save(
            &marker,
            &serde_json::to_vec(&json!({"backup":backup.file_name().unwrap().to_string_lossy()}))?,
        )?;
        fs::rename(dest, &backup)?;
        if let Err(e) = fs::rename(stage, dest) {
            fs::rename(&backup, dest)?;
            let _ = fs::remove_file(&marker);
            return Err(e.into());
        }
        let _ = fs::remove_file(&marker);
        Ok(())
    }
    pub(in super::super) fn export_project(&self, path: &Path) -> Result<()> {
        ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("mdtheme")),
            "Выберите расширение .mdtheme"
        );
        atomic(path, &self.pack(true)?)
    }
    pub(in super::super) fn import_project(path: &Path) -> Result<Self> {
        let mut ed = Self::unpack(path, true)?;
        ed.message = "Импортировано. Сохраните как новую тему.".into();
        ed.dirty();
        Ok(ed)
    }
    pub(in super::super) fn recover(root: &Path, path: &Path) -> Result<Self> {
        let mut ed = Self::unpack(path, false)?;
        if !root.join("Themes").join(&ed.name).is_dir() {
            ed.personal = false;
            ed.view.fresh = true;
        }
        ed.journal.draft = Some(path.to_owned());
        ed.journal.saved = true;
        ed.message = "Открыт черновик. Проверьте проект перед сохранением.".into();
        Ok(ed)
    }
    pub(in super::super) fn version(name: &str, dir: &Path) -> Result<Self> {
        let mut ed = Self::open_dir(dir, name)?;
        ed.journal.restored = true;
        ed.dirty();
        ed.message =
            "Открыта предыдущая версия. Сохраните для отката или выйдите без сохранения.".into();
        Ok(ed)
    }
}
pub(crate) fn repair(root: &Path) -> Result<()> {
    for d in fs::read_dir(root.join("History"))
        .into_iter()
        .flatten()
        .flatten()
    {
        if !d.file_type()?.is_dir() {
            continue;
        }
        let marker = d.path().join("pending.json");
        if !marker.is_file() {
            continue;
        }
        let dest = root.join("Themes").join(d.file_name());
        if !dest.exists() {
            let v = read_json(&marker)?;
            let name = v["backup"].as_str().context("Нет версии")?;
            ensure!(
                name.len() == 29
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b' ' | b'-')),
                "Неверная версия"
            );
            let backup = d.path().join(name);
            package(&backup)?;
            fs::rename(backup, dest)?;
        }
        fs::remove_file(marker)?;
    }
    Ok(())
}
pub(in super::super) fn files(root: &Path, name: Option<&str>) -> Vec<(String, PathBuf)> {
    let dir = match name {
        Some(n) => root.join("History").join(n),
        None => root.join("Drafts"),
    };
    let mut out = vec![];
    for item in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = item.path();
        let stamp = item.file_name().to_string_lossy().to_string();
        let Some(time) = stamp.get(..19) else {
            continue;
        };
        let mut label = format!(
            "{} {}",
            &time.get(..10).unwrap_or(""),
            time.get(11..).unwrap_or("").replace('-', ":")
        );
        if name.is_some() {
            if !p.join("theme.dat").is_file() {
                continue;
            }
        } else {
            if p.extension().is_none_or(|x| x != "mdtheme") {
                continue;
            }
            if let Ok(mut f) = fs::File::open(&p) {
                let mut first = [0u8; 12];
                if f.read_exact(&mut first).is_ok() && first.starts_with(MAGIC) {
                    let n = u32::from_le_bytes(first[8..].try_into().unwrap()) as usize;
                    if n <= 1024 * 1024 {
                        let mut head = vec![0; n];
                        if f.read_exact(&mut head).is_ok()
                            && let Ok(v) = serde_json::from_slice::<Value>(&head)
                        {
                            label.push_str("   ·   ");
                            label.push_str(v["name"].as_str().unwrap_or("Проект"));
                        }
                    }
                }
            }
        }
        out.push((label, p));
    }
    out.sort_by(|a, b| b.1.cmp(&a.1));
    if let Some(n) = name {
        let p = root.join("Previous").join(n);
        if p.join("theme.dat").is_file() {
            out.push(("Предыдущая версия из старого редактора".into(), p))
        }
    }
    out
}
pub(in super::super) fn picker(h: HWND, export: bool) -> Option<PathBuf> {
    unsafe {
        let mut buf = [0u16; 4096];
        let mut file: OPENFILENAMEW = zeroed();
        file.lStructSize = std::mem::size_of_val(&file) as u32;
        file.hwndOwner = h;
        file.lpstrFilter = if export {
            w!("Тема MiniDisplay\0*.mdtheme\0")
        } else {
            w!("Темы MiniDisplay и YAML\0*.mdtheme;*.yaml;*.yml\0")
        };
        file.lpstrDefExt = w!("mdtheme");
        file.lpstrFile = buf.as_mut_ptr();
        file.nMaxFile = buf.len() as u32;
        file.Flags = OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if export {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            };
        if (if export {
            GetSaveFileNameW(&mut file)
        } else {
            GetOpenFileNameW(&mut file)
        }) == 0
        {
            return None;
        }
        Some(PathBuf::from(String::from_utf16_lossy(
            &buf[..buf.iter().position(|v| *v == 0)?],
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dir() -> Result<PathBuf> {
        let root = std::env::temp_dir().join(format!("md-projects-{}", stamp()));
        fs::create_dir_all(root.join("Themes"))?;
        Ok(root)
    }
    fn pip() -> Result<Editor> {
        Editor::open(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/legacy"),
            "Fallout Pip-Boy - Wasteland Monitor",
        )
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn interrupted_save() -> Result<()> {
        let root = dir()?;
        let name = pip()?.save_copy(&root)?;
        let dir = root.join("History").join(&name);
        fs::create_dir_all(&dir)?;
        let backup = stamp();
        fs::write(
            dir.join("pending.json"),
            serde_json::to_vec(&json!({"backup":backup}))?,
        )?;
        fs::rename(root.join("Themes").join(&name), dir.join(backup))?;
        repair(&root)?;
        Editor::open(&root, &name)?.build_device()?;
        assert!(!dir.join("pending.json").exists());
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn recover_and_rollback() -> Result<()> {
        let root = dir()?;
        let mut ed = pip()?;
        let name = ed.save_copy(&root)?;
        let mut e = Editor::open(&root, &name)?;
        let old = e.build_device()?.bytes;
        let before = e.draft.clone();
        e.change(0, 7);
        e.remember(before);
        e.checkpoint(&root, true);
        let p = files(&root, None).remove(0).1;
        e.change(1, 3);
        e.dirty();
        e.checkpoint(&root, true);
        let new = e.build_device()?.bytes;
        drop(e);
        assert!(new != old);
        let mut e = Editor::recover(&root, &p)?;
        assert!(e.build_device()?.bytes == new);
        assert_eq!(e.save_copy(&root)?, name);
        assert!(!p.exists());
        let mut prev = Editor::version(&name, &files(&root, Some(&name))[0].1)?;
        assert!(prev.build_device()?.bytes == old);
        assert!(Editor::open(&root, &name)?.build_device()?.bytes == new);
        prev.save_copy(&root)?;
        assert_eq!(files(&root, Some(&name)).len(), 2);
        assert!(Editor::open(&root, &name)?.build_device()?.bytes == old);
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn portable_library() -> Result<()> {
        let root = dir()?;
        let mut ed = pip()?;
        ed.new_row(0x93)?;
        ed.row_mut()[15..18].fill(255);
        ed.label("Пример", &studio::default_font(), 18)?;
        let expected = ed.build_device()?.bytes;
        let path = root.join("перенос.mdtheme");
        ed.export_project(&path)?;
        let mut buf = fs::read(&path)?;
        assert!(
            !String::from_utf8_lossy(
                &buf[..12 + u32::from_le_bytes(buf[8..12].try_into()?) as usize]
            )
            .contains("Windows")
        );
        let mut ed = Editor::import_project(&path)?;
        let name = ed.save_copy(&root)?;
        assert!(is_copy(&name));
        assert!(Editor::open(&root, &name)?.build_device()?.bytes == expected);
        assert_ne!(Editor::import_project(&path)?.save_copy(&root)?, name);
        buf[200] ^= 1;
        fs::write(&path, buf)?;
        assert!(Editor::import_project(&path).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "requires external device theme fixtures"]
    fn portable_vendor() -> Result<()> {
        let root = dir()?;
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for d in fs::read_dir(src.join("themes"))? {
            let d = d?;
            if !d.path().join("theme.dat").is_file() {
                continue;
            }
            let name = d.file_name().to_string_lossy().to_string();
            let ed = Editor::open(&src, &name)?;
            let p = root.join("test.mdtheme");
            ed.export_project(&p)?;
            let new = Editor::import_project(&p).with_context(|| name.clone())?;
            assert!(
                ed.build_device()?.bytes == new.build_device()?.bytes,
                "{name}"
            );
        }
        Ok(())
    }
}
