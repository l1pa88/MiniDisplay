//! Read-only GitHub catalogue. Only data files referenced by the YAML are fetched.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const REPOS: [&str; 2] = [
    "mathoudebine/turing-smart-screen-python",
    "thairc-dev/turing-smart-screen-custom-themes",
];
#[derive(Serialize, Deserialize, Clone)]
pub struct Blob {
    sha: String,
    size: usize,
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Index {
    pub repo: usize,
    pub rev: String,
    pub files: BTreeMap<String, Blob>,
}
#[derive(Clone)]
pub struct Entry {
    pub index: Arc<Index>,
    pub name: String,
}
fn get(domain: &str, path: &str, max: usize) -> Result<Vec<u8>> {
    weather::https(domain, &wide(path), max, "MiniDisplay/2 theme library")
}
pub fn safe(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 190
        && p.split('/').all(|s| {
            let base = s.split('.').next().unwrap().trim().to_ascii_uppercase();
            !s.is_empty()
                && !s.starts_with('.')
                && !s.ends_with([' ', '.'])
                && !s
                    .chars()
                    .any(|c| c.is_control() || r#"\:*?"<>|"#.contains(c))
                && !matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                && !((base.starts_with("COM") || base.starts_with("LPT"))
                    && base.len() == 4
                    && base.ends_with(|c: char| c.is_ascii_digit()))
        })
}
fn url(path: &str) -> String {
    path.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn valid_hash(h: &str) -> bool {
    h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn index(root: &Path, repo: usize, refresh: bool) -> Result<Vec<Entry>> {
    let dir = root.join("Catalog");
    fs::create_dir_all(&dir)?;
    let cache = dir.join(format!("index-{repo}.json"));
    let idx: Index = if cache.is_file() && !refresh {
        serde_json::from_slice(&fs::read(&cache)?)?
    } else {
        let raw = get(
            "api.github.com",
            &format!("/repos/{}/git/trees/main?recursive=1", REPOS[repo]),
            8 << 20,
        )?;
        let tree: Value = serde_json::from_slice(&raw)?;
        ensure!(tree["truncated"] != true, "Неполный список GitHub");
        let mut files = BTreeMap::new();
        for f in tree["tree"].as_array().context("Нет списка GitHub")? {
            let p = f["path"].as_str().unwrap_or("");
            if f["type"] != "blob"
                || !(p.starts_with("res/themes/") || p.starts_with("res/fonts/"))
                || !safe(p)
            {
                continue;
            }
            files.insert(
                p.into(),
                Blob {
                    sha: f["sha"].as_str().unwrap_or("").into(),
                    size: f["size"].as_u64().unwrap_or(0) as usize,
                },
            );
        }
        let idx = Index {
            repo,
            rev: tree["sha"].as_str().context("Нет версии")?.into(),
            files,
        };
        ensure!(
            idx.files.keys().any(|s| s.ends_with("/theme.yaml")),
            "Нет тем"
        );
        save(&cache, &serde_json::to_vec(&idx)?)?;
        idx
    };
    ensure!(idx.repo == repo && valid_hash(&idx.rev), "Повреждён индекс");
    let idx = Arc::new(idx);
    let mut entries: Vec<_> = idx
        .files
        .keys()
        .filter_map(|s| {
            let name = s.strip_prefix("res/themes/")?.strip_suffix("/theme.yaml")?;
            (safe(name) && !name.contains('/')).then(|| Entry {
                index: idx.clone(),
                name: name.into(),
            })
        })
        .collect();
    entries.sort_by_key(|e| (!e.name.starts_with("Landscape"), e.name.to_lowercase()));
    Ok(entries)
}
impl Entry {
    pub fn prefix(&self) -> String {
        format!("res/themes/{}/", self.name)
    }
    pub fn source(&self) -> String {
        format!(
            "https://github.com/{}/tree/{}/{}",
            REPOS[self.index.repo],
            self.index.rev,
            url(&self.prefix())
        )
    }
    pub fn has(&self, p: &str) -> bool {
        self.index.files.contains_key(p)
    }
    fn blob(&self, p: &str) -> Result<&Blob> {
        let b = self
            .index
            .files
            .get(p)
            .context("Ресурс отсутствует в репозитории")?;
        ensure!(
            safe(p) && valid_hash(&b.sha) && b.size > 0 && b.size <= 8 << 20,
            "Недопустимый ресурс"
        );
        Ok(b)
    }
    pub fn fetch(&self, root: &Path, p: &str) -> Result<PathBuf> {
        let b = self.blob(p)?;
        let dir = root.join("Catalog/blobs");
        fs::create_dir_all(&dir)?;
        let file = dir.join(&b.sha);
        let verify = |v: &[u8]| {
            v.len() == b.size
                && format!(
                    "{:x}",
                    sha1::Sha1::new()
                        .chain_update(format!("blob {}\0", v.len()))
                        .chain_update(v)
                        .finalize()
                ) == b.sha
        };
        if fs::metadata(&file).is_ok_and(|m| m.len() == b.size as u64) && verify(&fs::read(&file)?)
        {
            return Ok(file);
        }
        let bytes = get(
            "raw.githubusercontent.com",
            &format!("/{}/{}/{}", REPOS[self.index.repo], self.index.rev, url(p)),
            b.size,
        )?;
        ensure!(verify(&bytes), "Контрольная сумма GitHub не совпадает");
        let tmp = dir.join(format!("{}-{:?}.tmp", b.sha, thread::current().id()));
        fs::write(&tmp, &bytes)?;
        fs::rename(&tmp, &file)?;
        Ok(file)
    }
    pub fn preview(&self) -> String {
        format!("{}preview.png", self.prefix())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths() {
        for p in [
            "../x", "/a", "a/b:ads", "a\\x", "con.ttf", "nul", "LPT3.png", "a./b",
        ] {
            assert!(!safe(p))
        }
        assert!(safe("res/themes/3.5 inch/background.png"));
    }
}
