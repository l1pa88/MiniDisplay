use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};
use theme_inspector::{Photo, compiler, inspect, samples::CASES};
fn load(path: &Path, limit: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= limit, "file too large");
    Ok(data)
}
fn main() -> Result<()> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if let [op, input, output] = args.as_slice() {
        if op == Path::new("compile") || op == Path::new("extract") {
            return compiler::run(op == Path::new("extract"), input, output);
        }
    }
    ensure!(
        (2..=3).contains(&args.len()),
        "theme-inspector <theme or collection> <output folder> [tags.json for one theme]"
    );
    let mut dirs = vec![];
    if args[0].join("mapping.json").is_file() {
        dirs.push(args[0].clone())
    } else {
        for item in fs::read_dir(&args[0])? {
            let dir = item?.path();
            if dir.join("mapping.json").is_file() {
                dirs.push(dir)
            }
        }
    }
    ensure!(!dirs.is_empty(), "no themes");
    dirs.sort();
    let mut errors = 0;
    let mut gallery = String::from(
        r#"<!doctype html><meta charset="utf-8"><title>MiniDisplay</title>
<style>body{background:#12151b;color:#eff4ff;font:16px Segoe UI;margin:32px}main{display:grid;grid-template-columns:repeat(auto-fit,minmax(480px,1fr));gap:20px}article{padding:16px;background:#1e242e;border-radius:12px}img{display:block;margin:12px 0}a{color:#8de2ef}select{font:inherit;padding:6px}header{position:sticky;top:0;background:#12151b;padding:12px 0}</style>
<header>MiniDisplay · 480×320 &nbsp; <select onchange="for(const img of document.images)img.src=img.dataset.dir+'/'+this.value+'.png'">
<option value="sample">Пример</option><option value="zero">0% · 00:05</option><option value="nine">9%</option><option value="ten">10%</option><option value="high">99%</option><option value="max">100% · 23:59 · −25 °C · 2500 Мбит/с</option><option value="missing">Без показаний</option></select> &nbsp; Расчётное изображение · первый кадр</header><main>"#,
    );
    let snapshot: Option<Photo> = if let Some(path) = args.get(2) {
        ensure!(
            args[0].join("mapping.json").is_file(),
            "snapshot needs a single theme"
        );
        gallery = gallery.replace(
            "</select>",
            r#"<option value="snapshot">Показания с фото</option></select>"#,
        );
        Some(Photo::parse(&load(path, 16384)?)?)
    } else {
        None
    };
    for dir in &dirs {
        let name = dir.file_name().context("folder name")?;
        let target = args[1].join(name);
        match inspect(dir, &target, snapshot.as_ref()) {
            Ok(n) => {
                let title = name
                    .to_string_lossy()
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
                    .replace('"', "&quot;");
                let url = title
                    .replace('%', "%25")
                    .replace('#', "%23")
                    .replace('?', "%3F");
                gallery.push_str(&format!(r#"<article>{title}<img data-dir="{url}" src="{url}/sample.png" width="480" height="320"><a href="{url}/report.json">Отчёт · замечаний {n}</a></article>"#));
            }
            Err(e) => {
                errors += 1;
                eprintln!("{}: {e:#}", name.to_string_lossy())
            }
        }
    }
    gallery.push_str("</main>");
    fs::create_dir_all(&args[1])?;
    fs::write(args[1].join("index.html"), gallery)?;
    println!(
        "Rendered {} themes, {} scenarios each",
        dirs.len() - errors,
        CASES.len() + usize::from(snapshot.is_some())
    );
    ensure!(errors == 0, "{errors} failed out of {}", dirs.len());
    Ok(())
}
