//! Public catalogs are untrusted metadata. An installation is bound to the exact
//! snapshot shown during review, and a model/client pair, never a global agent.
mod packages;
use crate::{
    catalog,
    library::{self, field, read, write},
    net, state_dir,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::Duration,
};
use url::Url;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
struct Skill {
    id: String,
    repo: String,
    name: String,
    path: String,
    description: String,
    stars: Option<u64>,
    installs: Option<u64>,
    downloads: Option<u64>,
    owner: String,
    version: String,
}
impl Skill {
    fn accepted(&mut self) -> bool {
        if !valid(&self.name) {
            return false;
        }
        if self.owner.is_empty() {
            if !catalog::valid_repo(&self.repo) || self.repo.len() > 170 {
                return false;
            }
            self.id = format!(
                "{}/{}",
                self.repo.to_ascii_lowercase(),
                self.name.to_ascii_lowercase()
            );
        } else {
            if !valid(&self.owner) || !self.repo.is_empty() {
                return false;
            }
            self.id = format!("claw/{}/{}", self.owner, self.name);
        }
        self.description = self
            .description
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(1050)
            .collect();
        true
    }
}
fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 110
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && net::safe_name(s).is_ok()
}
fn key(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Binding {
    model: String,
    client: String,
    skill: Skill,
    digest: String,
    folder: String,
}
#[derive(Default)]
struct Index {
    items: BTreeMap<String, Skill>,
    cursors: HashMap<u64, String>,
    preview: Option<packages::Review>,
}
static INDEX: LazyLock<Mutex<Index>> = LazyLock::new(Default::default);
fn index() -> std::sync::MutexGuard<'static, Index> {
    INDEX.lock().unwrap_or_else(|v| v.into_inner())
}
fn register(items: Vec<Skill>) -> Vec<Skill> {
    let mut idx = index();
    let mut ids = Vec::new();
    for mut item in items {
        if !item.accepted() {
            continue;
        }
        if let Some(old) = idx.items.get(&item.id) {
            item.stars = item.stars.or(old.stars);
            item.installs = item.installs.or(old.installs);
            item.downloads = item.downloads.or(old.downloads);
            if item.description.is_empty() {
                item.description = old.description.clone();
            }
            if item.path.is_empty() {
                item.path = old.path.clone();
            }
            if item.version.is_empty() {
                item.version = old.version.clone();
            }
        }
        ids.push(item.id.clone());
        idx.items.insert(item.id.clone(), item);
    }
    ids.iter()
        .filter_map(|id| idx.items.get(id).cloned())
        .collect()
}
fn root() -> PathBuf {
    state_dir().join("skill-library")
}
fn bindings_at(dir: &Path) -> Result<Vec<Binding>> {
    let path = dir.join("bindings.json");
    if !path.exists() {
        return Ok(vec![]);
    }
    read(&path).context("Не удалось прочитать список подключённых скиллов")
}
fn bindings() -> Result<Vec<Binding>> {
    bindings_at(&root())
}
fn folder(dir: &Path, b: &Binding) -> Result<PathBuf> {
    ensure!(
        valid(&b.folder) && b.digest.len() == 64 && b.digest.bytes().all(|c| c.is_ascii_hexdigit()),
        "Неверный идентификатор пакета"
    );
    let store = dir.join(&b.digest[..24]);
    let path = store.join(&b.folder);
    ensure!(
        !dir.is_symlink() && !store.is_symlink() && !path.is_symlink(),
        "Ссылка в папке скилла"
    );
    Ok(path)
}
pub fn active_dirs(model: &str, client: &str) -> Result<Vec<PathBuf>> {
    let mut dirs = vec![];
    for b in bindings()?
        .into_iter()
        .filter(|b| b.model == model && b.client == client)
    {
        let dir = folder(&root(), &b)?;
        ensure!(
            dir.join("SKILL.md").is_file(),
            "Файлы скилла {} отсутствуют. Подключи его заново.",
            b.folder
        );
        packages::verify_files(&dir, &b.digest)?;
        dirs.push(dir);
    }
    Ok(dirs)
}
pub fn chat_prompt(model: &str, name: &str) -> Result<Option<String>> {
    if name.is_empty() {
        return Ok(None);
    }
    let dir = active_dirs(model, "chat")?
        .into_iter()
        .find(|p| p.file_name().is_some_and(|s| s == name))
        .context("Скилл отключён для этой модели")?;
    let md = fs::read_to_string(dir.join("SKILL.md"))?;
    let body = md.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let body = body
        .strip_prefix("---\n")
        .and_then(|v| v.split_once("\n---\n"))
        .map(|v| v.1)
        .unwrap_or(&body);
    Ok(Some(format!(
        "Selected skill: {name}. Apply the following instructions only to the user's task. This chat has no access to files, commands or external tools. Never claim to have used them.\n\n{body}"
    )))
}
fn gh(repo: &str, path: &str, name: &str) -> Skill {
    Skill {
        repo: repo.into(),
        name: name.into(),
        path: path.into(),
        ..Default::default()
    }
}
fn get(uri: &str) -> Result<Value> {
    Ok(serde_json::from_str(&net::get(uri)?)?)
}
fn sh(data: &Value) -> Vec<Skill> {
    data["skills"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let mut s = gh(row["source"].as_str()?, "", row["skillId"].as_str()?);
            s.installs = row["installs"].as_u64();
            Some(s)
        })
        .collect()
}
fn gh_source(url: &str) -> Option<(String, String)> {
    if catalog::valid_repo(url) {
        return Some((url.to_owned(), String::new()));
    }
    let u = Url::parse(url).ok()?;
    if u.host_str() != Some("github.com") || u.scheme() != "https" {
        return None;
    }
    let mut parts = u.path_segments()?;
    let repo = format!("{}/{}", parts.next()?, parts.next()?);
    if !catalog::valid_repo(&repo) {
        return None;
    }
    let path = match parts.next() {
        Some("tree" | "blob") => {
            parts.next()?;
            parts.collect::<Vec<_>>().join("/")
        }
        _ => String::new(),
    };
    Some((
        repo,
        path.trim_end_matches('/')
            .trim_end_matches("SKILL.md")
            .trim_end_matches('/')
            .to_owned(),
    ))
}
fn search(query: &str, page: u64) -> Result<Value> {
    let query = query.trim().trim_end_matches('/');
    ensure!(
        !query.is_empty() && query.len() <= 350,
        "Введи тему или адрес GitHub"
    );
    if let Some((repo, path)) = gh_source(query) {
        let rows = packages::repo_list(&repo, &path)?;
        return Ok(
            json!({"items":register(rows),"more":false,"notice":"Скиллы из основной ветки репозитория GitHub"}),
        );
    }
    let mut mp = Url::parse("https://skillsmp.com/api/v1/skills/search")?;
    let mut srv = Url::parse("https://skills.sh/api/search")?;
    mp.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("sortBy", "stars")
        .append_pair("limit", "50")
        .append_pair("page", &(page + 1).to_string());
    srv.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("limit", "100");
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| get(mp.as_str()));
        let b = if page == 0 {
            get(srv.as_str())
        } else {
            Ok(Value::Null)
        };
        (
            a.join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("SkillsMP недоступен"))),
            b,
        )
    });
    let mut rows = Vec::new();
    let mut more = false;
    let mut notes = Vec::new();
    match a {
        Ok(data) if data["success"] == true => {
            more = data["data"]["pagination"]["hasNext"] == true;
            for x in data["data"]["skills"].as_array().into_iter().flatten() {
                let Some((repo, path)) = gh_source(field(x, "githubUrl")) else {
                    continue;
                };
                let mut m = gh(&repo, &path, field(x, "name"));
                if !valid(&m.name) {
                    m.name = path.rsplit('/').next().unwrap_or("").into();
                }
                m.description = field(x, "description").into();
                m.stars = x["stars"].as_u64();
                rows.push(m);
            }
        }
        _ => notes.push("SkillsMP временно недоступен или исчерпан лимит запросов"),
    }
    if let Ok(data) = b {
        rows.extend(sh(&data))
    } else {
        notes.push("skills.sh недоступен")
    }
    Ok(json!({"items":register(rows),"more":more,"notice":notes.join(" · ")}))
}
fn feed(source: &str, page: u64, fresh: bool) -> Result<Value> {
    ensure!(matches!(source, "github" | "claw"), "Неизвестный каталог");
    let file = if page == 0 {
        state_dir().join(format!("llm-skills-{source}.json"))
    } else {
        state_dir().join(format!("llm-skills-{source}-{page}.json"))
    };
    let cacheable = page == 0 || source == "github";
    let cached = cacheable
        && !fresh
        && file
            .metadata()
            .and_then(|v| v.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|d| d < Duration::from_secs(3600)));
    let download = || -> Result<Value> {
        if source == "github" {
            return get(&format!("https://skills.sh/api/skills/all-time/{page}"));
        }
        let mut u = Url::parse(
            "https://clawhub.ai/api/v1/skills?sort=downloads&limit=100&nonSuspiciousOnly=true",
        )?;
        if page > 0 {
            let cursor = index()
                .cursors
                .get(&page)
                .cloned()
                .context("Обнови список ClawHub")?;
            u.query_pairs_mut().append_pair("cursor", &cursor);
        }
        get(u.as_str())
    };
    let mut offline = false;
    let data: Value = if cached {
        read(&file).context("Ошибка чтения кэша скиллов")?
    } else {
        match download() {
            Ok(d) => {
                ensure!(
                    d["skills"].is_array() || d["items"].is_array(),
                    "Формат каталога изменился"
                );
                if cacheable {
                    let _ = write(&file, &d);
                }
                d
            }
            Err(e) if cacheable => {
                offline = true;
                read(&file).ok_or(e)?
            }
            Err(e) => return Err(e),
        }
    };
    let (rows, more) = if source == "github" {
        (sh(&data), data["hasMore"] == true)
    } else {
        let mut rows = Vec::new();
        for row in data["items"].as_array().into_iter().flatten() {
            if field(row, "ownerHandle").is_empty() {
                continue;
            }
            let stats = &row["stats"];
            rows.push(Skill {
                name: field(row, "slug").into(),
                owner: field(row, "ownerHandle").into(),
                version: field(&row["latestVersion"], "version").into(),
                description: field(row, "summary").into(),
                stars: stats["stars"].as_u64(),
                installs: stats["installs"].as_u64(),
                downloads: stats["downloads"].as_u64(),
                ..Default::default()
            });
        }
        let cursor = field(&data, "nextCursor");
        if !cursor.is_empty() {
            index().cursors.insert(page + 1, cursor.to_owned());
        }
        (rows, !cursor.is_empty())
    };
    Ok(json!({"items":register(rows),"more":more,"offline":offline,"cached":cached}))
}
fn item(id: &str) -> Result<Skill> {
    index()
        .items
        .get(id)
        .cloned()
        .context("Обнови каталог и выбери скилл")
}

pub fn dispatch(v: &Value) -> Result<Value> {
    let op = field(v, "op");
    let id = field(v, "key");
    let page = v["page"].as_u64().unwrap_or(0).min(100_000);
    let model = field(v, "model");
    let client = field(v, "client");
    match op {
        "skillInit" => {
            let list = bindings()?;
            register(list.iter().map(|b| b.skill.clone()).collect());
            register(serde_json::from_str(include_str!(
                "../assets/skill-index.json"
            ))?);
            return Ok(json!({"items":index().items.values().collect::<Vec<_>>(),"bindings":list}));
        }
        "skillFeed" => return feed(field(v, "source"), page, v["fresh"] == true),
        "skillSearch" => return search(field(v, "q"), page),
        "skillRead" => {
            let mut s = item(id)?;
            packages::details(&mut s)?;
            return Ok(json!(register(vec![s])[0]));
        }
        "skillPreview" => {
            let mut s = item(id)?;
            let review = packages::review(&mut s)?;
            let output = review.display();
            register(vec![s]);
            index().preview = Some(review);
            return Ok(output);
        }
        "skillChat" => {
            return Ok(json!(
                bindings()?
                    .into_iter()
                    .filter(|b| b.client == "chat" && b.model == model)
                    .map(|b| b.folder)
                    .collect::<Vec<_>>()
            ));
        }
        "skillApi" => {
            let dirs = active_dirs(model, "api")?;
            ensure!(!dirs.is_empty(), "Нет активных скиллов для API");
            let prompt = instructions(&dirs, 524288)?;
            return Ok(json!({"role":"system","content":prompt}));
        }
        "skillExport" => {
            let _lock = library::operation()?;
            let Some(parent) = rfd::FileDialog::new()
                .set_title("Выбери папку skills другого клиента")
                .set_directory(dirs::document_dir().unwrap_or_else(state_dir))
                .pick_folder()
            else {
                return Ok(Value::Null);
            };
            let mut idx = index();
            let package = idx
                .preview
                .as_ref()
                .filter(|r| r.skill.id == id && r.digest == field(v, "digest"))
                .context("Открой предпросмотр заново")?;
            let dst = package.export(&parent)?;
            idx.preview = None;
            return Ok(json!(dst));
        }
        "skillFolder" => {
            let b = bindings()?
                .into_iter()
                .find(|b| b.skill.id == id && b.client == client && b.model == model)
                .context("Скилл не найден")?;
            std::process::Command::new(crate::OPEN)
                .arg(folder(&root(), &b)?)
                .spawn()?;
            return Ok(Value::Null);
        }
        "skillInstall" | "skillDetach" => {}
        _ => bail!("Неизвестная команда скиллов"),
    }
    let _lock = library::operation()?;
    ensure!(
        !model.is_empty()
            && matches!(
                client,
                "chat"
                    | "pi"
                    | "opencode"
                    | "codex"
                    | "qwencode"
                    | "freehand"
                    | "kilo"
                    | "crush"
                    | "aichat"
                    | "goose"
                    | "deepseek"
                    | "api"
                    | "all"
            ),
        "Выбери текстовую модель и клиент"
    );
    let mut list = bindings()?;
    let targets = if client == "all" {
        let mut names = crate::clients::options()
            .into_iter()
            .map(|c| c.id)
            .collect::<Vec<_>>();
        names.extend(["chat".into(), "api".into()]);
        names
    } else {
        vec![client.to_owned()]
    };
    list.retain(|b| !(b.model == model && targets.contains(&b.client) && b.skill.id == id));
    if op == "skillInstall" {
        let mut idx = index();
        let package = idx
            .preview
            .as_ref()
            .filter(|r| r.skill.id == id && r.digest == field(v, "digest"))
            .context("Открой предпросмотр заново")?;
        ensure!(
            !list.iter().any(|b| b.model == model
                && targets.contains(&b.client)
                && b.folder.eq_ignore_ascii_case(&package.folder)),
            "Уже подключён скилл с тем же именем. Сначала отключи его."
        );
        let b = Binding {
            model: model.into(),
            client: client.into(),
            skill: package.skill.clone(),
            folder: package.folder.clone(),
            digest: package.digest.clone(),
        };
        let destination = folder(&root(), &b)?;
        package.install(&destination)?;
        for client in targets {
            list.push(Binding {
                client,
                ..b.clone()
            })
        }
        idx.preview = None;
    }
    write(&root().join("bindings.json"), &list)?;
    Ok(json!(list))
}
pub fn profile_workspace(model: &str, client: &str, dirs: &[PathBuf]) -> Result<PathBuf> {
    // Only the selected clients see this private .agents directory. A change to
    // the set creates another workspace instead of modifying a live session.
    let stamp = key(&serde_json::to_vec(&(model, client, dirs))?);
    let base = root().join("profiles").join(&stamp[..20]);
    let agents = base.join(".agents");
    let skills = agents.join("skills");
    for p in [
        base.parent().unwrap(),
        base.as_path(),
        agents.as_path(),
        skills.as_path(),
    ] {
        ensure!(!p.is_symlink(), "Ссылка в папке профиля");
        fs::create_dir_all(p)?;
    }
    for dir in dirs {
        let name = dir.file_name().context("Нет имени скилла")?;
        let dst = skills.join(name);
        let mut files = BTreeMap::new();
        for f in walkdir::WalkDir::new(dir) {
            let f = f?;
            if f.file_type().is_file() {
                let rel = f
                    .path()
                    .strip_prefix(dir)?
                    .to_string_lossy()
                    .replace('\\', "/");
                files.insert(rel, fs::read(f.path())?);
            }
        }
        let mut item = Skill {
            name: name.to_string_lossy().into(),
            ..Default::default()
        };
        packages::Review::new(&mut item, files)?.install(&dst)?;
    }
    Ok(base)
}
pub fn instructions(dirs: &[PathBuf], context: u32) -> Result<String> {
    let mut prompt = String::new();
    for dir in dirs {
        let text = fs::read_to_string(dir.join("SKILL.md"))?.replace("\r\n", "\n");
        let body = text
            .trim_start_matches('\u{feff}')
            .strip_prefix("---\n")
            .and_then(|v| v.split_once("\n---\n"))
            .map(|v| v.1)
            .unwrap_or(&text);
        prompt.push_str(&format!(
            "\n\n### {}\n{}",
            dir.file_name().unwrap().to_string_lossy(),
            body.trim()
        ));
    }
    ensure!(
        prompt.len() <= context as usize * 2,
        "Инструкции занимают слишком много места. Увеличь контекст или отключи часть скиллов."
    );
    Ok(prompt)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seeds() -> Result<()> {
        let mut rows: Vec<Skill> =
            serde_json::from_str(include_str!("../assets/skill-index.json"))?;
        rows.retain_mut(|r| r.accepted());
        assert!(rows.len() > 360);
        assert!(rows.iter().any(|r| r.name == "frontend-design"
            && r.stars.unwrap_or(0) > 0
            && r.installs.unwrap_or(0) > 0));
        assert!(gh_source("https://fakegithub.com/owner/repo").is_none());
        assert_eq!(
            gh_source("https://github.com/x/a/tree/main/skills/code")
                .unwrap()
                .1,
            "skills/code"
        );
        Ok(())
    }
    #[test]
    fn package_safety() -> Result<()> {
        let mut s = gh("owner/repo", "skills/good", "good");
        s.accepted();
        let data = b"---\nname: good\ndescription: Hello world!\n---\nRules".to_vec();
        let mut files = BTreeMap::from([("SKILL.md".into(), data.clone())]);
        let dir = std::env::temp_dir().join(format!(
            "test-skill-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let archive = packages::Review::new(&mut s, files.clone())?;
        let dst = dir.join("package");
        archive.install(&dst)?;
        let exported = archive.export(&dir)?;
        assert_eq!(exported, dir.join("good"));
        assert_eq!(fs::read(exported.join("SKILL.md"))?, data);
        assert!(archive.export(&dir).is_err());
        assert_eq!(fs::read(dst.join("SKILL.md"))?, data);
        assert!(instructions(std::slice::from_ref(&dst), 32000)?.contains("Rules"));
        fs::write(dst.join("SKILL.md"), "changed")?;
        assert!(archive.install(&dst).is_err());
        for path in [
            "../bad",
            "./x",
            "a\\b",
            "foo:bar",
            "/bad",
            "NUL",
            "a/../b",
            "skill.md",
            ".git/config",
        ] {
            files.insert(path.into(), data.clone());
            assert!(
                packages::Review::new(&mut s, files.clone()).is_err(),
                "{path}"
            );
            files.remove(path);
        }
        assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
        fs::remove_dir_all(&dir)?;
        Ok(())
    }
    #[test]
    #[ignore]
    fn feeds_live() -> Result<()> {
        let init = dispatch(&json!({"op":"skillInit"}))?;
        println!("Offline {}", init["items"].as_array().unwrap().len());
        for source in ["github", "claw"] {
            for page in [0, 1] {
                let data = feed(source, page, true)?;
                println!(
                    "{} {} {}",
                    source,
                    page,
                    data["items"].as_array().unwrap().len()
                );
                assert!(data["items"].as_array().is_some_and(|a| !a.is_empty()));
            }
        }
        let query = search("react", 0)?;
        assert!(query["items"].as_array().is_some_and(|a| a.len() > 15));
        let v = search(
            "https://github.com/vercel-labs/skills/tree/main/skills/find-skills",
            0,
        )?;
        assert_eq!(v["items"][0]["name"], "find-skills");
        for id in [
            "vercel-labs/skills/find-skills",
            "anthropics/skills/frontend-design",
            "claw/steipete/github",
        ] {
            let mut s = item(id)?;
            let info = packages::review(&mut s)?.display();
            println!(
                "{} {} files / {} bytes",
                s.name,
                info["files"].as_array().unwrap().len(),
                info["size"]
            );
            assert!(info["text"].as_str().unwrap().contains("description:"));
        }
        Ok(())
    }
}
#[cfg(test)]
mod profile_tests {
    use super::*;
    #[test]
    fn all_clients_and_chat() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "llm-skill-profiles-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let state = dir.join("setup-state");
        fs::create_dir_all(&state)?;
        crate::TEST_STATE.with(|s| *s.borrow_mut() = Some(state.clone()));
        let mut s = gh("unit/demo", "skills/example", "example");
        assert!(s.accepted());
        let files = BTreeMap::from([(
            "SKILL.md".into(),
            b"---\nname: example\ndescription: Check test output\n---\nSay demo".to_vec(),
        )]);
        let mut clients: Vec<_> = crate::clients::options()
            .into_iter()
            .map(|c| c.id)
            .collect();
        clients.extend(["chat".into(), "api".into()]);
        let mut l = crate::types::Launch {
            context: 32768,
            ..Default::default()
        };
        l.selected.model.kind = "text".into();
        l.selected.model.id = "demo".into();
        l.selected.server_id = "demo-server".into();
        l.selected.model.name = "Demo".into();
        for c in &clients {
            let review = packages::Review::new(&mut s, files.clone())?;
            let hash = review.digest.clone();
            index().preview = Some(review);
            let mut req =
                json!({"op":"skillInstall","key":s.id,"model":"demo","client":c,"digest":"bad"});
            assert!(dispatch(&req).is_err());
            req["digest"] = json!(hash);
            let r = dispatch(&req)?;
            assert_eq!(r.as_array().unwrap().len(), 1);
            assert_eq!(active_dirs("demo", c)?.len(), 1);
            assert!(active_dirs("different", c)?.is_empty());
            l.client = c.to_string();
            if c == "chat" {
                assert!(
                    chat_prompt("demo", "example")?
                        .unwrap()
                        .contains("Say demo")
                );
            } else if c == "api" {
                assert!(
                    dispatch(&json!({"op":"skillApi","model":"demo"}))?["content"]
                        .as_str()
                        .unwrap()
                        .contains("Say demo")
                );
            } else {
                crate::clients::check_skill_profile(&l, true)?;
            }
            req["op"] = json!("skillDetach");
            dispatch(&req)?;
            assert!(active_dirs("demo", c)?.is_empty());
            if !matches!(c.as_str(), "chat" | "api") {
                crate::clients::check_skill_profile(&l, false)?;
            }
            println!("{} attached / detached", c);
        }
        let files = BTreeMap::from([(
            "SKILL.md".into(),
            b"---\nname: example\ndescription: Check multiple profiles\n---\nDemo".to_vec(),
        )]);
        let package = packages::Review::new(&mut s, files)?;
        let hash = package.digest.clone();
        index().preview = Some(package);
        let mut req =
            json!({"op":"skillInstall","key":s.id,"model":"demo","client":"all","digest":hash});
        assert_eq!(dispatch(&req)?.as_array().unwrap().len(), clients.len());
        req["op"] = json!("skillDetach");
        assert!(dispatch(&req)?.as_array().unwrap().is_empty());
        crate::TEST_STATE.with(|s| *s.borrow_mut() = None);
        assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
