//! File identity is the original repository and exact remote path, including
//! any subdirectory. A repository commit alone does not mean weights changed.
use crate::{catalog, library, net, types::*};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use url::Url;

fn decode(s: &str) -> Result<String> {
    // Decode percent escapes as URL path data without treating '+' as space.
    let encoded = format!("p={}", s.replace('+', "%2B").replace('&', "%26"));
    let v = url::form_urlencoded::parse(encoded.as_bytes())
        .next()
        .context("Пустой путь")?
        .1
        .into_owned();
    ensure!(!v.contains('\0'), "Ошибка пути");
    Ok(v)
}
fn hub(f: &Asset) -> Result<(String, String, String)> {
    let (repo, rev, path) = catalog::source_path(&f.url, "huggingface")
        .filter(|(_, r, p)| !p.is_empty() && !r.is_empty())
        .context("Источник не указал путь к файлу Hugging Face")?;
    Ok((repo, rev, decode(&path)?))
}
fn valid_hash(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit())
}
fn signature(m: &Model) -> Result<String> {
    ensure!(!m.files.is_empty(), "Нет файлов модели");
    let mut sha = Sha256::new();
    for f in &m.files {
        ensure!(
            valid_hash(&f.sha256),
            "Для файла {} не опубликована SHA-256. Автоматическое обновление недоступно.",
            f.name
        );
        sha.update(f.name.as_bytes());
        sha.update([0]);
        sha.update(f.sha256.to_ascii_lowercase());
    }
    Ok(format!("{:x}", sha.finalize()))
}

pub fn date(m: &Model) -> Result<String> {
    let f = m
        .files
        .get(catalog::primary_index(m))
        .context("Нет файлов")?;
    if f.url.starts_with("https://raw.githubusercontent.com/") {
        ensure!(catalog::valid_repo(&m.repo), "Нет репозитория");
        let u = Url::parse(&f.url)?;
        let mut path = u.path_segments().context("Путь")?.skip(2);
        let revision = path.next().context("Версия")?;
        let mut uri = Url::parse(&format!("https://api.github.com/repos/{}/commits", m.repo))?;
        uri.query_pairs_mut()
            .append_pair("sha", revision)
            .append_pair("path", &decode(&path.collect::<Vec<_>>().join("/"))?)
            .append_pair("per_page", "1");
        let rows: Value = serde_json::from_str(&net::get(uri.as_str())?)?;
        return Ok(rows[0]["commit"]["committer"]["date"]
            .as_str()
            .unwrap_or("")
            .into());
    }
    let (repo, rev, _) = hub(f)?;
    let mut paths = Vec::new();
    for file in &m.files {
        let (r, t, p) = hub(file)?;
        if r == repo && t == rev {
            paths.push(p);
        }
    }
    let data = net::hub_paths(&repo, &rev, &paths)?;
    let rows = data
        .as_array()
        .context("Источник не передал данные о файлах")?;
    let mut date = String::new();
    for file in &m.files {
        let (r, t, path) = hub(file)?;
        if r != repo || t != rev {
            continue;
        }
        let row = rows
            .iter()
            .find(|row| row["path"] == path)
            .context("Дата файла недоступна")?;
        if valid_hash(&file.sha256) && row["lfs"]["oid"] != file.sha256.to_ascii_lowercase() {
            bail!("Изменилась версия файла")
        }
        if let Some(value) = row["lastCommit"]["date"].as_str() {
            if value > date.as_str() {
                date = value.into();
            }
        }
    }
    Ok(date)
}

fn replace_hub(file: &mut Asset, repo: &str, path: &str, data: &Value) -> Result<()> {
    let sha = data["sha"].as_str().context("Нет идентификатора версии")?;
    ensure!(
        sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()),
        "Неверная версия репозитория"
    );
    let entry = data["siblings"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["rfilename"] == path)
        .or_else(|| {
            // A relocated file is equivalent only if both its basename and
            // SHA-256 are identical. Never switch to a different quant or fork.
            let basename = path.rsplit('/').next()?;
            data["siblings"].as_array()?.iter().find(|f| {
                valid_hash(&file.sha256)
                    && f["lfs"]["sha256"] == file.sha256.to_ascii_lowercase()
                    && f["rfilename"].as_str().and_then(|p| p.rsplit('/').next()) == Some(basename)
            })
        })
        .with_context(|| format!("Файл {path} перемещён или удалён. Выбери сборку вручную."))?;
    file.url = catalog::resolve_url(repo, sha, library::field(entry, "rfilename"))
        .context("Путь к файлу изменился")?;
    file.sha256 = entry["lfs"]["sha256"].as_str().unwrap_or("").into();
    file.size = entry["size"].as_u64().context("Неизвестен размер файла")?;
    Ok(())
}
pub fn latest(old: &Model) -> Result<Model> {
    signature(old)?;
    let mut m = old.clone();
    m.file_date.clear();
    let mut cache: HashMap<String, Value> = HashMap::new();
    let primary = catalog::primary_index(&m);
    for (idx, file) in m.files.iter_mut().enumerate() {
        net::safe_name(&file.name)?;
        if file.url.starts_with("https://huggingface.co/") {
            let (repo, _, path) = hub(file)?;
            let url = format!("https://huggingface.co/api/models/{repo}?blobs=true");
            if !cache.contains_key(&url) {
                cache.insert(url.clone(), serde_json::from_str(&net::get(&url)?)?);
            }
            let data = &cache[&url];
            replace_hub(file, &repo, &path, data)?;
            if idx == primary {
                m.published = library::field(data, "createdAt").into();
                m.modified = library::field(data, "lastModified").into();
                m.revision = library::field(data, "sha").into();
            }
        } else if file
            .url
            .starts_with(&format!("https://github.com/{}/releases/download/", m.repo))
            && catalog::valid_repo(&m.repo)
        {
            let url = format!("https://api.github.com/repos/{}/releases/latest", m.repo);
            if !cache.contains_key(&url) {
                cache.insert(url.clone(), serde_json::from_str(&net::get(&url)?)?);
            }
            let release = &cache[&url];
            let asset = release["assets"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|f| f["name"] == file.name)
                .context(
                    "В последнем релизе отсутствует файл с таким именем. Выбери сборку вручную.",
                )?;
            let url = library::field(asset, "browser_download_url");
            ensure!(
                url.starts_with(&format!("https://github.com/{}/releases/download/", m.repo)),
                "Ссылка на другой источник"
            );
            file.url = url.into();
            file.size = asset["size"].as_u64().context("Неизвестен размер файла")?;
            file.sha256 = library::field(asset, "digest")
                .strip_prefix("sha256:")
                .unwrap_or("")
                .into();
            m.revision = library::field(release, "tag_name").into();
            m.file_date = m.file_date.max(library::field(asset, "created_at").into());
        } else {
            bail!("У этой модели нет поддерживаемого источника обновлений")
        }
        ensure!(file.size >= 1024, "Неизвестен размер файла");
    }
    signature(&m)?;
    m.size = m
        .files
        .iter()
        .try_fold(0u64, |sum, f| sum.checked_add(f.size))
        .context("Слишком большой размер")?;
    if m.file_date.is_empty() {
        m.file_date = date(&m).unwrap_or_default()
    }
    Ok(m)
}

const VERSIONS: &str = ".llm-versions";
#[derive(Default, Serialize, Deserialize)]
struct Choice {
    current: String,
    previous: String,
}
fn base(i: &Installed) -> Result<PathBuf> {
    let mut dir = i.path.parent().context("Не найдена папка модели")?;
    if let Some(parent) = dir.parent().filter(|p| p.ends_with(VERSIONS)) {
        dir = parent
            .parent()
            .context("Папка исходной модели не найдена")?;
    }
    ensure!(
        !dir.is_symlink() && !dir.join(VERSIONS).is_symlink(),
        "Ссылка вместо папки версий"
    );
    Ok(dir.into())
}
fn pointer(dir: &Path) -> PathBuf {
    dir.join(VERSIONS).join("active.json")
}
pub fn has_previous(i: &Installed) -> bool {
    base(i).is_ok_and(|d| pointer(&d).is_file())
}
fn version(dir: &Path, key: &str, id: &str) -> Option<(Model, PathBuf)> {
    if !valid_hash(key) {
        return None;
    }
    let path = dir.join(VERSIONS).join(&key[..16]);
    if path.is_symlink() || dir.join(VERSIONS).is_symlink() {
        return None;
    }
    let m: Model = library::read(&path.join("llm-model.json"))?;
    if m.id != id
        || signature(&m).ok()? != key
        || !m.files.iter().all(|f| {
            net::safe_name(&f.name).is_ok()
                && !path.join(&f.name).is_symlink()
                && path
                    .join(&f.name)
                    .metadata()
                    .is_ok_and(|v| v.is_file() && v.len() == f.size)
        })
    {
        return None;
    }
    Some((m, path))
}
pub fn selected(dir: &Path, id: &str) -> Option<(Model, PathBuf)> {
    let c: Choice = library::read(&pointer(dir))?;
    version(dir, &c.current, id)
}
pub fn check(i: &Installed, progress: &Progress) -> Result<Value> {
    let m = latest(&i.model)?;
    let folder = i.path.parent().context("Нет папки модели")?;
    for f in &i.model.files {
        net::safe_name(&f.name)?;
        ensure!(
            folder.join(&f.name).is_file(),
            "Файлы на диске изменились. Обнови список."
        );
        // Re-hash only when the size, timestamp or saved SHA-256 changed.
        net::download(f, folder, progress)?;
    }
    let tag = signature(&m)?;
    let changed = tag != signature(&i.model)?;
    let dir = base(i)?;
    Ok(
        json!({"changed":changed,"key":tag,"size":m.size,"date":m.file_date,
    "revision":m.revision,"modified":m.modified,"available":fs2::available_space(&dir).ok(),
    "files":m.files.iter().zip(&i.model.files).filter(|(a,b)| !a.sha256.eq_ignore_ascii_case(&b.sha256)).map(|(a,_)|&a.name).collect::<Vec<_>>() }),
    )
}
fn install(i: &Installed, m: &Model, key: &str, progress: &Progress) -> Result<()> {
    let dir = base(i)?;
    let original = signature(&i.model)?;
    ensure!(
        m.id == i.model.id && signature(m)? == key && original != key,
        "Список версий изменился. Повтори проверку."
    );
    let versions = dir.join(VERSIONS);
    let dst = versions.join(&key[..16]);
    ensure!(!dst.is_symlink(), "Ссылка в папке версий");
    for file in &m.files {
        net::download(file, &dst, progress)?;
    }
    net::cancelled()?;
    library::write(&dst.join("llm-model.json"), m)?;
    ensure!(
        version(&dir, key, &m.id).is_some(),
        "Не удалось подтвердить новую версию"
    );
    let previous = if i.path.parent() == Some(dir.as_path()) {
        String::new()
    } else {
        original
    };
    library::write(
        &pointer(&dir),
        &Choice {
            current: key.into(),
            previous,
        },
    )
}
pub fn apply(i: &Installed, key: &str, progress: &Progress) -> Result<()> {
    progress("Повторная проверка файлов в источнике", 0, 0);
    install(i, &latest(&i.model)?, key, progress)
}
pub fn rollback(i: &Installed, progress: &Progress) -> Result<()> {
    let dir = base(i)?;
    let mut c: Choice = library::read(&pointer(&dir)).context("Предыдущая версия не найдена")?;
    ensure!(
        c.current.is_empty() || signature(&i.model)? == c.current,
        "Модель изменилась. Обнови список."
    );
    let (m, path) = if c.previous.is_empty() {
        let model = library::read::<Model>(&dir.join("llm-model.json"))
            .or_else(|| catalog::bundled().into_iter().find(|m| m.id == i.model.id))
            .context("Не найдены исходные файлы")?;
        ensure!(model.id == i.model.id, "Другая сборка в папке");
        (model, dir.clone())
    } else {
        version(&dir, &c.previous, &i.model.id).context("Предыдущая версия повреждена")?
    };
    signature(&m)?;
    for f in &m.files {
        net::safe_name(&f.name)?;
        ensure!(
            path.join(&f.name).is_file(),
            "Файлы предыдущей версии не найдены"
        );
        net::download(f, &path, progress)?;
    }
    std::mem::swap(&mut c.current, &mut c.previous);
    library::write(&pointer(&dir), &c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn exact_path_and_revision() {
        let mut f = Asset {
            name: "model.gguf".into(),
            ..Default::default()
        };
        let meta = json!({"sha":"a".repeat(40),"siblings":[
            {"rfilename":"model.gguf","size":1200,"lfs":{"sha256":"0".repeat(64)}},
            {"rfilename":"dir/model.gguf","size":1250,"lfs":{"sha256":"1".repeat(64)}}]});
        replace_hub(&mut f, "a/b", "dir/model.gguf", &meta).unwrap();
        assert_eq!(f.size, 1250);
        assert!(f.url.ends_with("/dir/model.gguf"));
        assert_eq!(f.sha256, "1".repeat(64));
        // Relocations are only allowed for a byte-for-byte identical file.
        replace_hub(&mut f, "a/b", "old/model.gguf", &meta).unwrap();
        assert!(f.url.ends_with("/dir/model.gguf"));
        f.sha256 = "2".repeat(64);
        assert!(replace_hub(&mut f, "a/b", "wrong/model.gguf", &meta).is_err());
    }
    #[test]
    fn safe_update_and_rollback() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "llm-vers-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&dir)?;
        let make = |data: &[u8]| Model {
            id: "example".into(),
            files: vec![Asset {
                name: "model.onnx".into(),
                sha256: format!("{:x}", Sha256::digest(data)),
                size: data.len() as u64,
                ..Default::default()
            }],
            ..Default::default()
        };
        let prev = vec![42u8; 1234];
        let next = vec![77u8; 1221];
        let first = make(&prev);
        let second = make(&next);
        let path = dir.join("model.onnx");
        fs::write(&path, &prev)?;
        library::write(&dir.join("llm-model.json"), &first)?;
        let i = Installed {
            model: first,
            path: path.clone(),
            ..Default::default()
        };
        let key = signature(&second)?;
        let dst = dir.join(VERSIONS).join(&key[..16]);
        fs::create_dir_all(&dst)?;
        let newfile = dst.join("model.onnx");
        fs::write(&newfile, vec![89u8; next.len()])?;
        assert!(install(&i, &second, &key, &|_, _, _| {}).is_err());
        assert!(!has_previous(&i));
        assert_eq!(fs::read(&path)?, prev);
        fs::write(&newfile, &next)?;
        assert!(install(&i, &second, "wrong", &|_, _, _| {}).is_err());
        install(&i, &second, &key, &|_, _, _| {})?;
        assert_eq!(selected(&dir, "example").unwrap().1, dst);
        let updated = Installed {
            model: second,
            path: newfile.clone(),
            ..Default::default()
        };
        rollback(&updated, &|_, _, _| {})?;
        assert!(selected(&dir, "example").is_none());
        assert_eq!(fs::read(&path)?, prev);
        rollback(&i, &|_, _, _| {})?;
        assert_eq!(selected(&dir, "example").unwrap().1, dst);
        assert_eq!(fs::read(&newfile)?, next);
        assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
        fs::remove_dir_all(dir)?;
        Ok(())
    }
    #[test]
    #[ignore]
    fn online_update() -> Result<()> {
        use std::fs;
        let dir = std::env::temp_dir().join(format!(
            "llm-transfer-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&dir)?;
        let name = "stories260K.gguf";
        let old = [b"GGUF".as_slice(), &vec![0u8; 1230]].concat();
        let original = Model {
            id: "demo".into(),
            source: "huggingface".into(),
            repo: "ggml-org/models".into(),
            files: vec![Asset {
                name: name.into(),
                url: format!(
                    "https://huggingface.co/ggml-org/models/resolve/main/tinyllamas/{name}"
                ),
                sha256: format!("{:x}", Sha256::digest(&old)),
                size: old.len() as u64,
            }],
            ..Default::default()
        };
        let path = dir.join(name);
        fs::write(&path, &old)?;
        library::write(&dir.join("llm-model.json"), &original)?;
        let first = Installed {
            model: original,
            path: path.clone(),
            ..Default::default()
        };
        let show = |_: &str, _: u64, _: u64| {};
        let result = check(&first, &show)?;
        assert_eq!(result["changed"], true);
        ensure!(
            result["size"].as_u64().unwrap_or_default() < 2_000_000,
            "Unexpected size"
        );
        apply(&first, library::field(&result, "key"), &show)?;
        let (second, version_path) = selected(&dir, "demo").unwrap();
        assert_eq!(fs::metadata(version_path.join(name))?.len(), second.size);
        let installed = Installed {
            model: second,
            path: version_path.join(name),
            ..Default::default()
        };
        assert_eq!(check(&installed, &show)?["changed"], false);
        rollback(&installed, &show)?;
        assert_eq!(fs::read(path)?, old);
        assert!(selected(&dir, "demo").is_none());
        assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
        fs::remove_dir_all(dir)?;
        Ok(())
    }
    #[test]
    #[ignore]
    fn online_metadata() -> Result<()> {
        let rows = catalog::bundled();
        for m in &rows[..4] {
            let info = latest(m)?;
            println!(
                "{} old {} current {} changed {}",
                m.id,
                m.file_date,
                info.file_date,
                signature(&info)? != signature(m)?
            );
            assert!(!info.file_date.is_empty());
        }
        let mut prev = String::new();
        for page in [1, 2] {
            let result = catalog::repositories("huggingface", "", "gguf", "created", page)?;
            let r = &result["items"][0];
            println!("repos {} {} {}", page, r["repo"], r["created"]);
            assert!(r["created"].is_string() && r["modified"].is_string());
            assert_ne!(r["repo"], prev);
            prev = r["repo"].as_str().unwrap().into();
        }
        let gh = catalog::repositories("github", "whisper", "", "updated", 1)?;
        assert!(gh["items"][0]["created"].is_string());
        for group in ["@popular", "@recent", "@basalt", "@strata"] {
            let options = catalog::search("huggingface", "", 1, group)?;
            assert!(!options.is_empty());
            println!("{} variants {}", group, options.len());
        }
        Ok(())
    }
}
