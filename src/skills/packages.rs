use super::*;
use std::io::{Cursor, Read};
use zip::ZipArchive;

const ARCHIVE_MAX: usize = 64 * 1024 * 1024;
const MAX_FILE: usize = 12 * 1024 * 1024;
const MAX_PACKAGE: usize = 32 * 1024 * 1024;
type Archive = ZipArchive<Cursor<Vec<u8>>>;
type Parts = BTreeMap<String, Vec<u8>>;
pub(super) struct Review {
    pub skill: Skill,
    pub digest: String,
    pub folder: String,
    files: Parts,
}
fn fetch(url: &str, limit: usize) -> Result<Vec<u8>> {
    let u = Url::parse(url)?;
    ensure!(
        u.scheme() == "https"
            && matches!(
                u.host_str(),
                Some("clawhub.ai" | "codeload.github.com" | "raw.githubusercontent.com")
            ),
        "Неизвестный источник"
    );
    let out = net::curl()
        .args([
            "-L",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--max-time",
            "55",
            "--max-filesize",
            &limit.to_string(),
            url,
        ])
        .output()?;
    ensure!(
        out.status.code() != Some(63) && out.stdout.len() <= limit,
        "Архив слишком большой. Открой папку скилла через GitHub."
    );
    ensure!(
        out.status.success(),
        "Не удалось скачать пакет. Проверь доступ к источнику и адрес скилла."
    );
    Ok(out.stdout)
}
fn parse(bytes: &[u8]) -> Result<(String, String)> {
    ensure!(bytes.len() <= 512 * 1024, "SKILL.md превышает 512 КиБ");
    let text = std::str::from_utf8(bytes)?
        .trim_start_matches('\u{feff}')
        .trim()
        .replace("\r\n", "\n");
    let header = text
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---").map(|v| v.0))
        .context("В SKILL.md отсутствует заголовок с именем и описанием")?;
    ensure!(header.len() <= 24000, "Слишком большой заголовок");
    let data: Value = serde_yaml_ng::from_str(header)?;
    let name = field(&data, "name").trim();
    let desc = field(&data, "description").trim();
    ensure!(
        !desc.is_empty() && !name.is_empty(),
        "В заголовке SKILL.md нет имени или описания"
    );
    Ok((
        name.into(),
        desc.split_whitespace().collect::<Vec<_>>().join(" "),
    ))
}
fn path_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() < 230
        && !s.contains('\\')
        && s.split('/').all(|c| {
            net::safe_name(c).is_ok()
                && !matches!(
                    c.to_ascii_lowercase().as_str(),
                    ".git" | ".svn" | ".hg" | "node_modules" | ".gitmodules"
                )
        })
}
fn extract_file(zip: &mut Archive, i: usize, limit: usize) -> Result<Vec<u8>> {
    let e = zip.by_index(i)?;
    ensure!(
        !e.is_symlink() && e.is_file() && e.size() <= limit as u64,
        "Недопустимый размер файла или ссылка в архиве"
    );
    let mut bytes = Vec::new();
    e.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "Файл слишком большой");
    Ok(bytes)
}
fn repo_zip(repo: &str) -> Result<Archive> {
    ensure!(catalog::valid_repo(repo), "Проверь адрес GitHub");
    let bytes = fetch(
        &format!("https://codeload.github.com/{repo}/zip/HEAD"),
        ARCHIVE_MAX,
    )?;
    Ok(ZipArchive::new(Cursor::new(bytes))?)
}
fn paths(zip: &Archive) -> Vec<(usize, String, String)> {
    zip.file_names()
        .enumerate()
        .filter_map(|(i, f)| {
            let (_, relative) = f.split_once('/')?;
            if !(relative == "SKILL.md" || relative.ends_with("/SKILL.md")) || !path_ok(relative) {
                return None;
            }
            let parent = relative
                .trim_end_matches("SKILL.md")
                .trim_end_matches('/')
                .to_owned();
            Some((i, parent, f.trim_end_matches("SKILL.md").to_owned()))
        })
        .collect()
}
fn stars(repo: &str) -> Option<u64> {
    get(&format!("https://api.github.com/repos/{repo}")).ok()?["stargazers_count"].as_u64()
}
fn raw(repo: &str, rev: &str, relative: &str) -> Result<String> {
    ensure!(
        catalog::valid_repo(repo) && path_ok(relative) && valid(rev),
        "Недопустимый адрес файла"
    );
    let mut uri = Url::parse(&format!("https://raw.githubusercontent.com/{repo}/{rev}"))?;
    uri.path_segments_mut().unwrap().extend(relative.split('/'));
    Ok(uri.to_string())
}
fn github_tree(repo: &str) -> Result<(String, Value)> {
    ensure!(catalog::valid_repo(repo), "Неверное имя репозитория");
    let commit = get(&format!("https://api.github.com/repos/{repo}/commits/HEAD"))?;
    let sha = field(&commit, "sha");
    ensure!(
        sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()),
        "Нет данных о версии"
    );
    let tree = get(&format!(
        "https://api.github.com/repos/{repo}/git/trees/{sha}?recursive=1"
    ))?;
    Ok((sha.into(), tree))
}
pub(super) fn repo_list(repo: &str, path: &str) -> Result<Vec<Skill>> {
    let mut rows = Vec::new();
    let matches =
        |dir: &str| path.is_empty() || path == dir || dir.starts_with(&format!("{path}/"));
    let count = stars(repo);
    if let Ok(mut zip) = repo_zip(repo) {
        let mut bytes = 0;
        for (i, p, _) in paths(&zip)
            .into_iter()
            .filter(|(_, p, _)| matches(p))
            .take(3000)
        {
            let Ok(md) = extract_file(&mut zip, i, 512 * 1024) else {
                continue;
            };
            bytes += md.len();
            if bytes > MAX_PACKAGE {
                break;
            }
            if let Ok((name, description)) = parse(&md) {
                let mut s = gh(repo, &p, &name);
                s.stars = count;
                s.description = description;
                if !valid(&name) {
                    s.name = p.rsplit('/').next().unwrap_or("").into()
                }
                rows.push(s);
            }
        }
    } else {
        let (_, tree) = github_tree(repo)?;
        for entry in tree["tree"].as_array().into_iter().flatten() {
            let file = field(entry, "path");
            if let Some(p) = file.strip_suffix("/SKILL.md").filter(|p| matches(p)) {
                let mut s = gh(repo, p, p.rsplit('/').next().unwrap_or(""));
                s.stars = count;
                rows.push(s);
            }
        }
    }
    ensure!(
        !rows.is_empty(),
        "В основной ветке не найдено подходящих SKILL.md"
    );
    Ok(rows)
}
fn same(s: &Skill, dir: &str, name: &str) -> bool {
    if !s.path.is_empty() {
        return dir == s.path;
    }
    name.eq_ignore_ascii_case(&s.name)
        || dir
            .rsplit('/')
            .next()
            .is_some_and(|p| p.eq_ignore_ascii_case(&s.name))
}
pub(super) fn details(s: &mut Skill) -> Result<()> {
    if !s.owner.is_empty() {
        return Ok(());
    }
    if s.stars.is_none() {
        s.stars = index()
            .items
            .values()
            .find(|row| row.repo == s.repo && row.stars.is_some())
            .and_then(|row| row.stars);
        if s.stars.is_none() {
            s.stars = stars(&s.repo);
        }
    }
    if s.description.is_empty() || s.path.is_empty() {
        let mut paths = if s.path.is_empty() {
            vec![
                format!("skills/{}", s.name),
                s.name.clone(),
                format!(".agents/skills/{}", s.name),
                String::new(),
            ]
        } else {
            vec![s.path.clone()]
        };
        for dir in paths.drain(..) {
            let file = if dir.is_empty() {
                "SKILL.md".to_string()
            } else {
                format!("{dir}/SKILL.md")
            };
            let Ok(data) = fetch(&raw(&s.repo, "HEAD", &file)?, 512 * 1024) else {
                continue;
            };
            if let Ok((name, desc)) = parse(&data)
                && same(s, &dir, &name)
            {
                s.path = dir;
                s.description = desc;
                break;
            }
        }
    }
    if s.description.is_empty()
        && let Ok(rows) = repo_list(&s.repo, "")
        && let Some(row) = rows.iter().find(|row| same(s, &row.path, &row.name))
    {
        s.description = row.description.clone();
        s.path = row.path.clone();
    }
    // Only count GitHub release assets explicitly named after this skill.
    if s.downloads.is_none()
        && let Ok(data) = get(&format!(
            "https://api.github.com/repos/{}/releases/latest",
            s.repo
        ))
    {
        let mut total = None;
        for a in data["assets"].as_array().into_iter().flatten() {
            let name = field(a, "name");
            if [".zip", ".skill", ".tar.gz"]
                .iter()
                .any(|ext| name.eq_ignore_ascii_case(&format!("{}{ext}", s.name)))
                && let Some(n) = a["download_count"].as_u64()
            {
                total = Some(total.unwrap_or(0u64).saturating_add(n))
            }
        }
        s.downloads = total;
    }
    Ok(())
}
fn from_zip(mut zip: Archive, s: &mut Skill) -> Result<Parts> {
    let mut prefix = String::new();
    if s.owner.is_empty() {
        let mut candidates = paths(&zip);
        candidates.sort_by_key(|(_, p, _)| {
            (
                !p.ends_with(&format!("/{}", s.name)),
                !p.starts_with("skills/"),
                p.len(),
            )
        });
        let mut found = false;
        let mut seen = 0;
        for (i, dir, pre) in candidates.into_iter().take(4000) {
            if !s.path.is_empty() && s.path != dir {
                continue;
            }
            let Ok(md) = extract_file(&mut zip, i, 512 * 1024) else {
                continue;
            };
            seen += md.len();
            ensure!(seen <= MAX_PACKAGE, "Слишком много описаний в репозитории");
            let Ok((name, desc)) = parse(&md) else {
                continue;
            };
            if same(s, &dir, &name) {
                prefix = pre;
                s.path = dir;
                s.description = desc;
                found = true;
                break;
            }
        }
        ensure!(
            found,
            "В основной ветке не найден этот SKILL.md. Открой репозиторий и выбери актуальный скилл."
        );
    }
    let mut files = Parts::new();
    let mut size = 0;
    for i in 0..zip.len() {
        let e = zip.by_index_raw(i)?;
        if e.is_dir() {
            continue;
        }
        let Some(relative) = e.name().strip_prefix(&prefix) else {
            continue;
        };
        if relative == "_meta.json" && !s.owner.is_empty() {
            continue;
        }
        ensure!(
            path_ok(relative) && !e.is_symlink(),
            "Недопустимый путь или ссылка в папке скилла"
        );
        ensure!(files.len() < 600, "Пакет содержит больше 600 файлов");
        let relative = relative.to_string();
        drop(e);
        let b = extract_file(&mut zip, i, MAX_FILE.min(MAX_PACKAGE - size))?;
        size += b.len();
        ensure!(files.insert(relative, b).is_none(), "Повторяющийся файл");
    }
    Ok(files)
}
fn from_tree(s: &mut Skill) -> Result<Parts> {
    let (sha, tree) = github_tree(&s.repo)?;
    let rows = tree["tree"].as_array().context("Нет дерева файлов")?;
    let entry = rows
        .iter()
        .find(|r| {
            let p = field(r, "path");
            if !s.path.is_empty() {
                return p == format!("{}/SKILL.md", s.path);
            }
            p == format!("{}/SKILL.md", s.name) || p.ends_with(&format!("/{}/SKILL.md", s.name))
        })
        .context("Уточни ссылку на папку скилла")?;
    let prefix = field(entry, "path").trim_end_matches("SKILL.md");
    s.path = prefix.trim_end_matches('/').into();
    let mut files = Parts::new();
    let mut total = 0;
    for r in rows {
        if r["type"] == "tree" {
            continue;
        }
        let path = field(r, "path");
        let Some(rel) = path.strip_prefix(prefix) else {
            continue;
        };
        ensure!(
            r["type"] == "blob" && r["mode"] != "120000" && path_ok(rel) && files.len() < 150,
            "Проверь файлы скилла на GitHub"
        );
        let data = fetch(
            &raw(&s.repo, &sha, path)?,
            MAX_FILE.min(MAX_PACKAGE - total),
        )?;
        total += data.len();
        files.insert(rel.into(), data);
    }
    Ok(files)
}
pub(super) fn review(s: &mut Skill) -> Result<Review> {
    let files = if s.owner.is_empty() {
        match repo_zip(&s.repo) {
            Ok(zip) => from_zip(zip, s)?,
            Err(_) => from_tree(s)?,
        }
    } else {
        let mut uri = Url::parse(&format!("https://clawhub.ai/api/v1/skills/{}", s.name))?;
        uri.query_pairs_mut().append_pair("owner", &s.owner);
        let data = get(uri.as_str())?;
        ensure!(
            field(&data["owner"], "handle").eq_ignore_ascii_case(&s.owner)
                && data["skill"]["slug"] == s.name,
            "Изменился владелец или имя скилла"
        );
        ensure!(
            data["moderation"]["isMalwareBlocked"] != true
                && data["moderation"]["isSuspicious"] != true,
            "Скилл отмечен каталогом как подозрительный"
        );
        let version = field(&data["latestVersion"], "version");
        ensure!(!version.is_empty(), "Нет опубликованной версии");
        s.version = version.into();
        let mut url = Url::parse("https://clawhub.ai/api/v1/download")?;
        url.query_pairs_mut()
            .append_pair("slug", &s.name)
            .append_pair("owner", &s.owner)
            .append_pair("version", version);
        let mut zip = ZipArchive::new(Cursor::new(fetch(url.as_str(), MAX_PACKAGE)?))?;
        let mut text = String::new();
        zip.by_name("_meta.json")?
            .take(64000)
            .read_to_string(&mut text)?;
        let meta: Value = serde_json::from_str(&text)?;
        ensure!(
            meta["slug"] == s.name && meta["version"] == version,
            "Проверь версию на ClawHub"
        );
        from_zip(zip, s)?
    };
    Review::new(s, files)
}
impl Review {
    pub(super) fn new(s: &mut Skill, files: Parts) -> Result<Self> {
        let md = files
            .get("SKILL.md")
            .context("В выбранной папке нет SKILL.md")?;
        let (name, description) = parse(md)?;
        let folder = if valid(&name) { name } else { s.name.clone() };
        ensure!(valid(&folder), "Имя скилла недопустимо");
        s.description = description;
        let mut h = Sha256::new();
        let mut unique = std::collections::HashSet::new();
        for (path, bytes) in &files {
            ensure!(
                path_ok(path) && unique.insert(path.to_lowercase()),
                "Недопустимое или повторяющееся имя файла"
            );
            h.update(path.as_bytes());
            h.update([0]);
            h.update(Sha256::digest(bytes));
        }
        let digest = format!("{:x}", h.finalize());
        Ok(Review {
            skill: s.clone(),
            folder,
            digest,
            files,
        })
    }
    pub(super) fn display(&self) -> Value {
        let size = self.files.values().map(Vec::len).sum::<usize>();
        json!({"skill":self.skill,"folder":self.folder,"digest":self.digest,"size":size,
          "files":self.files.keys().collect::<Vec<_>>(),"text":String::from_utf8_lossy(&self.files["SKILL.md"])})
    }
    pub(super) fn export(&self, parent: &Path) -> Result<PathBuf> {
        ensure!(
            parent.is_absolute() && parent.is_dir() && !parent.is_symlink() && valid(&self.folder),
            "Выбери обычную папку"
        );
        let target = parent.join(&self.folder);
        ensure!(
            !target.exists() && !target.is_symlink(),
            "Папка с таким именем уже существует. Выбери другое место."
        );
        self.install(&target)?;
        Ok(target)
    }
    pub(super) fn install(&self, dst: &Path) -> Result<()> {
        if dst.exists() {
            verify_files(dst, &self.digest)?;
            return Ok(());
        }
        let parent = dst.parent().context("Нет папки скилла")?;
        fs::create_dir_all(parent)?;
        let stage = parent.join(format!(
            ".stage-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&stage)?;
        let result = (|| -> Result<()> {
            for (file, bytes) in &self.files {
                let target = stage.join(file);
                fs::create_dir_all(target.parent().context("Проверь имя файла")?)?;
                fs::write(target, bytes)?;
            }
            verify_files(&stage, &self.digest)?;
            fs::rename(&stage, dst)?;
            Ok(())
        })();
        if result.is_err() && stage.parent() == Some(parent) && !stage.is_symlink() {
            let _ = fs::remove_dir_all(&stage);
        }
        result
    }
}
pub(super) fn verify_files(dir: &Path, digest: &str) -> Result<()> {
    let mut rows = BTreeMap::new();
    let mut size = 0;
    for entry in walkdir::WalkDir::new(dir).follow_links(false) {
        let entry = entry?;
        ensure!(!entry.file_type().is_symlink(), "Ссылка в пакете");
        if entry.file_type().is_dir() {
            continue;
        }
        size += entry.metadata()?.len();
        ensure!(
            size <= MAX_PACKAGE as u64 && rows.len() < 600,
            "Изменились файлы скилла"
        );
        let relative = entry
            .path()
            .strip_prefix(dir)?
            .to_string_lossy()
            .replace('\\', "/");
        rows.insert(relative, Sha256::digest(fs::read(entry.path())?));
    }
    let mut h = Sha256::new();
    for (name, hash) in rows {
        h.update(name.as_bytes());
        h.update([0]);
        h.update(hash);
    }
    ensure!(
        format!("{:x}", h.finalize()) == digest,
        "Содержимое папки скилла изменилось. Проверь файлы перед повторным подключением."
    );
    Ok(())
}
