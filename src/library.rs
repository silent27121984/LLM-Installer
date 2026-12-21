use crate::{catalog, engine, hardware, net, state_dir, types::*, updates};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, atomic::Ordering},
    time::Instant,
};
use walkdir::WalkDir;

pub fn root() -> PathBuf {
    state_dir().parent().unwrap().to_owned()
}
pub fn read<T: DeserializeOwned>(file: &Path) -> Option<T> {
    let s = fs::read_to_string(file).ok()?;
    serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()
}
pub fn write(path: &Path, data: &impl Serialize) -> Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, serde_json::to_vec(data)?)?;
    fs::rename(&temp, path)?;
    Ok(())
}
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Prefs {
    pub root: PathBuf,
    pub client: String,
    pub engine: String,
    pub auto_engine: bool,
    pub model: String,
    pub decode: String,
    pub context: u32,
    roots: Vec<PathBuf>,
    imports: Vec<PathBuf>,
}
impl Prefs {
    fn load() -> Self {
        let mut p: Self = read(&state_dir().join("llm-preferences.json"))
            .or_else(|| read(&state_dir().join("preferences.json")))
            .unwrap_or_default();
        if !p.root.is_absolute() {
            p.root = root()
        }

        if p.engine.is_empty() {
            p.auto_engine = true;
            p.engine = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
                "llama-metal"
            } else {
                "llama-cpu"
            }
            .into()
        }
        if p.client.is_empty() {
            p.client = "chat".into()
        }
        if p.context < 2048 || p.context > 524288 {
            p.context = 32768
        }
        for path in read::<Vec<PathBuf>>(&state_dir().join("install-roots.json"))
            .unwrap_or_default()
            .into_iter()
            .chain([root(), p.root.clone()])
        {
            if !p.roots.contains(&path) {
                p.roots.push(path)
            }
        }
        p
    }
    fn save(&self) -> Result<()> {
        write(&state_dir().join("llm-preferences.json"), self)
    }
}
pub fn sender_id(id: &str) -> String {
    match id {
        "atomic" => "qwen4-local".into(),
        "heabsy" | "huawei" | "gsq" => format!("qwen4-{id}"),
        _ => id.into(),
    }
}
fn install_entry(m: Model, path: PathBuf) -> Installed {
    Installed {
        server_id: sender_id(&m.id),
        model: m,
        path,
    }
}
fn scan(p: &Prefs) -> Vec<Installed> {
    let known = catalog::bundled();
    let mut list = Vec::new();
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    let mut ids = HashSet::new();
    for dir in &p.roots {
        let models = dir.join("models");
        for e in WalkDir::new(models)
            .max_depth(5)
            .into_iter()
            .filter_entry(|e| e.file_name() != ".llm-versions")
            .flatten()
            .filter(|e| e.file_type().is_file())
        {
            let file = e.path();
            let folder = file.parent().unwrap();
            let model = if e.file_name() == "llm-model.json" {
                read::<Model>(file)
            } else {
                paths.push(file.to_owned());
                known
                    .iter()
                    .find(|m| folder.ends_with(&m.folder) && file.ends_with(&m.files[0].name))
                    .cloned()
            };
            let Some(m) = model else { continue };
            if m.files.is_empty()
                || net::safe_name(&m.id).is_err()
                || !m.files.iter().all(|f| {
                    net::safe_name(&f.name).is_ok()
                        && folder
                            .join(&f.name)
                            .metadata()
                            .is_ok_and(|v| v.len() >= 1024 && (f.size == 0 || v.len() == f.size))
                })
            {
                continue;
            }
            for f in &m.files {
                seen.insert(folder.join(&f.name));
            }
            if ids.insert(m.id.clone()) {
                let (mut m, location) =
                    updates::selected(folder, &m.id).unwrap_or((m, folder.to_path_buf()));
                if m.file_date.is_empty() {
                    if let Some(seed) = known
                        .iter()
                        .find(|seed| seed.id == m.id && same_weights(seed, &m))
                    {
                        copy_dates(&mut m, seed);
                    }
                }
                catalog::fix_image_metadata(&mut m);
                let path = location.join(&m.files[catalog::primary_index(&m)].name);
                list.push(install_entry(m, path));
            }
        }
    }
    paths.extend(p.imports.iter().cloned());
    for path in paths {
        if seen.insert(path.clone())
            && let Some(m) = catalog::identify_local(&path)
        {
            list.push(install_entry(m, path))
        }
    }
    list.sort_by(|a, b| a.server_id.cmp(&b.server_id));
    list
}
fn same_weights(a: &Model, b: &Model) -> bool {
    a.files.len() == b.files.len()
        && a.files.iter().zip(&b.files).all(|(f, g)| {
            (!f.sha256.is_empty() && f.sha256.eq_ignore_ascii_case(&g.sha256))
                || f.url == g.url
                    && f.url.contains("/resolve/")
                    && !f.url.contains("/resolve/main/")
                    && (f.sha256.is_empty() || g.sha256.is_empty())
        })
}
fn copy_dates(m: &mut Model, src: &Model) {
    if m.file_date.is_empty() {
        m.file_date.clone_from(&src.file_date);
    }
    if m.published.is_empty() {
        m.published.clone_from(&src.published);
    }
    if m.modified.is_empty() {
        m.modified.clone_from(&src.modified);
    }
    if m.revision.is_empty() {
        m.revision.clone_from(&src.revision);
    }
}
struct Library {
    prefs: Prefs,
    hw: Hardware,
    installed: Vec<Installed>,
    models: HashMap<String, Model>,
    order: Vec<String>,
}
impl Library {
    fn add(&mut self, models: Vec<Model>) {
        for mut m in models {
            catalog::fix_image_metadata(&mut m);
            if let Some(old) = self.models.get(&m.id) {
                if same_weights(old, &m) {
                    if old.size > 0 && m.size == 0 {
                        continue;
                    }
                    copy_dates(&mut m, old);
                } else if old.size > 0
                    && m.size == 0
                    && old.source == "github"
                    && m.files
                        .first()
                        .is_some_and(|f| f.url.contains("/resolve/main/"))
                {
                    continue;
                }
            } else {
                self.order.push(m.id.clone());
            }
            if let Some(item) = self.installed.iter().find(|i| i.model.id == m.id) {
                m = item.model.clone();
            }
            self.models.insert(m.id.clone(), m);
        }
    }
    fn refresh(&mut self) {
        self.hw = hardware::detect(&self.prefs.root);
        self.installed = scan(&self.prefs);
        self.models.retain(|_, m| m.source != "local");
        self.order.retain(|k| self.models.contains_key(k));
        self.add(self.installed.iter().map(|i| i.model.clone()).collect());
    }
    fn row(&self, m: &Model) -> Value {
        let fit = hardware::estimate(m, &self.hw, &self.prefs.engine, self.prefs.context, false);
        let installed = self.installed.iter().any(|i| i.model.id == m.id);
        let mut row = json!({"id":m.id,"name":m.name,"repo":m.repo,"source":m.source,"kind":m.kind,"categories":m.categories,
        "launchable":(if m.files.first().is_some_and(|f| f.name.ends_with(".basalt")){engine::blocked("basalt",m,&self.hw).is_empty()}else{["llama-cpu","sd-cpu","whisper","strata"].iter().any(|e|engine::blocked(e,m,&self.hw).is_empty())}),
        "file_date":m.file_date,"published":m.published,"modified":m.modified,
        "approx":if m.size==0 && !m.quant.is_empty() && m.params_b>0.0 && hardware::bits(&m.quant)>0.0 {m.params_b*1e9*(hardware::bits(&m.quant)+0.65)/8.}else{0.},
        "size":m.size,"quant":m.quant,"bits":hardware::bits(&m.quant),"fit":fit.fit,"installed":installed,"mtp":m.mtp,"gated":m.gated});
        if let Some(f) = m.files.get(catalog::primary_index(m)) {
            row["ext"] = json!(f.name.rsplit('.').next().unwrap_or("").to_ascii_uppercase());
        }
        row
    }
    fn info(&self) -> Value {
        let rows: Vec<_> = self
            .order
            .iter()
            .filter_map(|id| self.models.get(id))
            .map(|m| self.row(m))
            .collect();
        let mut clients = crate::clients::options();
        for (id, name, description) in [
            (
                "chat",
                "Встроенный чат",
                "Диалоги в окне LLM Installer. История сохраняется на этом ПК.",
            ),
            (
                "api",
                "Только API",
                "Локальный сервер для приложений с поддержкой OpenAI API.",
            ),
        ] {
            clients.push(OptionInfo {
                id: id.into(),
                name: name.into(),
                description: description.into(),
                installed: true,
                kinds: vec!["text".into()],
                ..Default::default()
            })
        }
        json!({"root":self.prefs.root,"defaultRoot":root(),"model":self.prefs.model,"engine":self.prefs.engine,"client":self.prefs.client,"context":self.prefs.context,
            "autoEngine":self.prefs.auto_engine,"mtp":self.prefs.decode=="mtp","hw":self.hw,"rows":rows,"active":status(),"engines":engine::options(&self.hw),"clients":clients,"managed":crate::discovery::managed::options()})
    }
}
pub fn status() -> Value {
    engine::active().map(|l|json!({"id":l.selected.model.id,"name":l.selected.model.name,"engine":l.engine,"context":l.context,"mtp":l.mtp,"kind":l.selected.model.kind,"imageStudio":catalog::z_image_parts(&l.selected.model).is_some(),"serverId":l.selected.server_id,"api":format!("{}/v1",engine::BASE)})).unwrap_or(Value::Null)
}
pub struct App {
    lib: Mutex<Library>,
}
pub fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
pub fn operation() -> Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.create(true).write(true).truncate(false);
    #[cfg(windows)]
    options.share_mode(0);
    let lock = options
        .open(state_dir().join("operation.lock"))
        .context("Дождись завершения текущей операции в установщике")?;
    #[cfg(target_os = "macos")]
    fs2::FileExt::try_lock_exclusive(&lock)
        .context("Дождись завершения текущей операции в установщике")?;
    net::CANCEL.store(false, Ordering::Relaxed);
    Ok(lock)
}
impl App {
    pub fn new() -> Self {
        let prefs = Prefs::load();
        let mut l = Library {
            prefs,
            hw: Hardware::default(),
            installed: Vec::new(),
            order: Vec::new(),
            models: HashMap::new(),
        };
        l.add(catalog::bundled());
        for source in [
            "github",
            "huggingface",
            "huggingface-recent",
            "huggingface-popular",
            "huggingface-basalt",
            "huggingface-strata",
        ] {
            if let Some(cached) = read(&state_dir().join(format!("llm-{source}.json"))) {
                l.add(cached)
            }
        }
        l.refresh();
        if l.prefs.model.is_empty() {
            l.prefs.model = l
                .installed
                .first()
                .map(|i| i.model.id.clone())
                .or_else(|| {
                    l.models
                        .values()
                        .find(|m| m.name.eq_ignore_ascii_case("gemma-3-1b-it-q4_k_m"))
                        .map(|m| m.id.clone())
                })
                .unwrap_or_default();
        }
        Self { lib: Mutex::new(l) }
    }
    fn get(&self) -> std::sync::MutexGuard<'_, Library> {
        self.lib.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn model(&self, id: &str) -> Result<Model> {
        self.get()
            .models
            .get(id)
            .cloned()
            .context("Выбери модель из каталога")
    }
    pub fn dispatch(
        &self,
        v: &Value,
        progress: &Progress,
        delta: impl FnMut(&str),
    ) -> Result<Value> {
        let op = field(v, "op");
        let id = field(v, "model");
        let ctx = (v["context"].as_u64().unwrap_or(32768)).clamp(2048, 524288) as u32;
        let mtp = v["mtp"] == true;
        match op {
            "init" => return Ok(self.get().info()),
            "status" => return Ok(status()),
            name if name.starts_with("skill") => {
                if name == "skillInstall" {
                    let m = self.model(id)?;
                    ensure!(m.kind == "text", "Скиллы доступны для текстовых моделей");
                }
                return crate::skills::dispatch(v);
            }
            "engineModels" => {
                let key = field(v, "key");
                let l = self.get();
                let ids: Vec<_> = l
                    .models
                    .values()
                    .filter(|m| engine::format_limit(key, m).is_empty())
                    .map(|m| &m.id)
                    .collect();
                return Ok(json!(ids));
            }
            "projects" => {
                return crate::discovery::projects(field(v, "section"), v["online"] == true);
            }
            "projectSearch" => {
                return Ok(json!(crate::discovery::github(
                    field(v, "section"),
                    field(v, "q"),
                    v["page"].as_u64().unwrap_or(1)
                )?));
            }
            "installManaged" => return crate::discovery::managed::install(field(v, "repo")),
            "releasePackages" => {
                let (tag, files) = crate::discovery::setup::latest(field(v, "repo"))?;
                return Ok(json!({"tag":tag, "files":files}));
            }
            "saveRelease" => return crate::discovery::setup::save(v, progress),
            "packages" => {
                return Ok(json!(crate::discovery::packages(
                    field(v, "section"),
                    field(v, "key")
                )?));
            }
            "export" => {
                return crate::discovery::export(field(v, "section"), field(v, "key"), progress);
            }
            "stop" => {
                let _lock = operation()?;
                engine::stop(progress)?;
                return Ok(Value::Null);
            }
            "cancel" => {
                net::CANCEL.store(true, Ordering::Relaxed);
                return Ok(Value::Null);
            }
            "refresh" => {
                let mut l = self.get();
                l.refresh();
                return Ok(l.info());
            }
            "browse" | "default" | "import" => {
                let dir = self.get().prefs.root.clone();
                let dialog = rfd::FileDialog::new().set_directory(&dir);
                let path = match op {
                    "default" => Some(root()),
                    "import" => dialog
                        .add_filter(
                            "LLM Installer",
                            &[
                                "gguf",
                                "safetensors",
                                "bin",
                                "onnx",
                                "ggml",
                                "basalt",
                                "strata",
                            ],
                        )
                        .pick_file(),
                    _ => dialog.set_title(field(v, "caption")).pick_folder(),
                };
                let Some(path) = path else {
                    return Ok(Value::Null);
                };
                let mut l = self.get();
                let previous = l.prefs.clone();
                if op == "import" {
                    let model = catalog::identify_local(&path)
                        .context("Выбери файл модели или первую часть полного набора")?;
                    if !l.prefs.imports.contains(&path) {
                        l.prefs.imports.push(path.clone())
                    }
                    l.prefs.model = l
                        .installed
                        .iter()
                        .find(|i| i.path == path)
                        .map(|i| i.model.id.clone())
                        .unwrap_or(model.id);
                } else {
                    if !l.prefs.roots.contains(&path) {
                        l.prefs.roots.push(path.clone());
                    }
                    l.prefs.root = path;
                }
                if let Err(error) = l.prefs.save() {
                    l.prefs = previous;
                    return Err(error);
                }
                l.refresh();
                return Ok(l.info());
            }
            "explore" => {
                let l = self.get();
                let folder = l
                    .installed
                    .iter()
                    .find(|i| i.model.id == id)
                    .and_then(|i| i.path.parent())
                    .unwrap_or(&l.prefs.root);
                std::process::Command::new(crate::OPEN)
                    .arg(folder)
                    .spawn()?;
                return Ok(Value::Null);
            }
            "source" => {
                let link = field(v, "url");
                let uri = url::Url::parse(link)?;
                ensure!(
                    uri.scheme() == "https"
                        && matches!(
                            uri.host_str(),
                            Some("github.com" | "huggingface.co" | "clawhub.ai" | "skills.sh")
                        ),
                    "Недопустимый адрес"
                );
                std::process::Command::new(crate::OPEN)
                    .arg(uri.as_str())
                    .spawn()?;
                return Ok(Value::Null);
            }
            "repositories" => {
                return catalog::repositories(
                    field(v, "source"),
                    field(v, "q"),
                    field(v, "format"),
                    field(v, "sort"),
                    v["page"].as_u64().unwrap_or(1) as u32,
                );
            }
            "checkUpdate" | "update" | "rollback" => {
                let _lock = operation()?;
                let item = self
                    .get()
                    .installed
                    .iter()
                    .find(|i| i.model.id == id)
                    .cloned()
                    .context("Выбери установленную модель")?;
                ensure!(
                    item.model.source != "local",
                    "У импортированных файлов нет источника обновлений"
                );
                net::set_token(field(v, "token").trim().to_owned());
                if op == "checkUpdate" {
                    return updates::check(&item, progress);
                }
                ensure!(
                    engine::active().is_none(),
                    "Сначала останови локальный сервер, чтобы он перечитал список моделей"
                );
                if op == "update" {
                    updates::apply(&item, field(v, "key"), progress)?;
                } else {
                    updates::rollback(&item, progress)?;
                }
                let mut l = self.get();
                l.refresh();
                return Ok(
                    json!({"message":if op=="update"{"Обновление установлено. Предыдущая версия сохранена."}else{"Версия модели переключена."}}),
                );
            }
            "search" => {
                let source = field(v, "source");
                let q = field(v, "q");
                let page = v["page"].as_u64().unwrap_or(1) as u32;
                let category = field(v, "category");
                let rows = catalog::search(source, q, page, category)?;
                if source == "huggingface"
                    && matches!(category, "@recent" | "@popular" | "@basalt" | "@strata")
                    && page == 1
                    && q.is_empty()
                    && !rows.is_empty()
                {
                    let _ = write(
                        &state_dir().join(format!("llm-huggingface-{}.json", &category[1..])),
                        &rows,
                    );
                }
                if q.is_empty() && page == 1 && field(v, "category").is_empty() && !rows.is_empty()
                {
                    let _ = write(&state_dir().join(format!("llm-{source}.json")), &rows);
                }
                let keys: Vec<_> = rows.iter().map(|m| m.id.clone()).collect();
                let mut l = self.get();
                if q.is_empty() && page == 1 && field(v, "category").is_empty() && !rows.is_empty()
                {
                    let new_ids: HashSet<&String> = keys.iter().collect();
                    let installed: HashSet<_> =
                        l.installed.iter().map(|i| i.model.id.clone()).collect();
                    l.models.retain(|id, _| {
                        !id.starts_with("gallery-")
                            || source != "github"
                            || new_ids.contains(id)
                            || installed.contains(id)
                    });
                    let live: HashSet<_> = l.models.keys().cloned().collect();
                    l.order.retain(|id| live.contains(id));
                }
                l.add(rows);
                return Ok(json!(
                    keys.iter()
                        .filter_map(|k| l.models.get(k))
                        .map(|m| l.row(m))
                        .collect::<Vec<_>>()
                ));
            }
            "details" | "resolve" => {
                let mut m = self.model(id)?;
                if op == "resolve" {
                    if self.get().installed.iter().all(|i| i.model.id != id) {
                        m = catalog::resolve(&m)?;
                    }
                    if m.file_date.is_empty() {
                        m.file_date = updates::date(&m).unwrap_or_default();
                    }
                    let mut l = self.get();
                    if let Some(item) = l.installed.iter_mut().find(|i| i.model.id == id) {
                        if same_weights(&item.model, &m) {
                            copy_dates(&mut item.model, &m);
                        }
                        m = item.model.clone();
                    }
                    l.add(vec![m.clone()]);
                }
                let l = self.get();
                let engines = engine::options(&l.hw)
                    .iter()
                    .map(|e| {
                        json!({"id":e.id,"blocked":engine::blocked(&e.id,&m,&l.hw),
                        "mtp":engine::supports_mtp(&e.id),"estimate":hardware::estimate(&m,&l.hw,&e.id,ctx,mtp&&m.mtp&&engine::supports_mtp(&e.id))})
                    })
                    .collect::<Vec<_>>();
                let recommended = engine::recommend(&l.hw, &engines);
                let path = l
                    .installed
                    .iter()
                    .find(|i| i.model.id == id)
                    .map(|i| &i.path);
                let previous = l
                    .installed
                    .iter()
                    .find(|i| i.model.id == id)
                    .is_some_and(updates::has_previous);
                return Ok(
                    json!({"model":m,"row":l.row(&m),"engines":engines,"recommended":recommended,"path":path,"previous":previous,"imageStudio":catalog::z_image_parts(&m).is_some()}),
                );
            }
            #[cfg(windows)]
            "generateImage" => {
                let _lock = operation()?;
                return engine::images::generate(v);
            }
            #[cfg(windows)]
            "imageFolder" => return engine::images::open_folder(),
            #[cfg(windows)]
            "stopImage" => return engine::images::interrupt(),
            "messages" | "chat" | "clear" => {
                return chat(op, field(v, "text"), field(v, "skill"), delta);
            }
            "scores" => return Ok(json!(scores())),
            "benchmark" => {
                let _lock = operation()?;
                return benchmark(progress);
            }
            "install" | "start" => {}
            _ => bail!("Неизвестная команда"),
        }
        let _lock = operation()?;
        let mut m = self.model(id)?;
        let (root, installed, hw) = {
            let l = self.get();
            (l.prefs.root.clone(), l.installed.clone(), l.hw.clone())
        };
        net::set_token(field(v, "token").trim().to_owned());
        let installed = installed.iter().find(|i| i.model.id == m.id);
        let engine = field(v, "engine");
        let client = field(v, "client");
        if op == "start" {
            let reason = engine::blocked(engine, &m, &hw);
            ensure!(reason.is_empty(), "{reason}");
            ensure!(
                m.kind != "text" || client != "codex" || engine.starts_with("llama-"),
                "Для Codex CLI выбери llama.cpp с Responses API"
            );
            ensure!(
                !mtp || engine::supports_mtp(engine),
                "MTP не поддерживается движком"
            );
            if m.kind == "text" && !matches!(client, "chat" | "api") {
                let c = crate::clients::options()
                    .into_iter()
                    .find(|c| c.id == client)
                    .context("Выбери чат")?;
                ensure!(c.blocked.is_empty(), "{}", c.blocked)
            }
        }
        if installed.is_none() {
            ensure!(m.source != "local", "Файл больше не найден, обнови список");
            progress("Проверка данных источника", 0, 0);
            m = catalog::resolve(&m).or_else(|e| {
                if m.files.iter().all(|f| !f.sha256.is_empty()) {
                    Ok(m.clone())
                } else {
                    Err(e)
                }
            })?;
            if m.file_date.is_empty() {
                m.file_date = updates::date(&m).unwrap_or_default();
            }
            net::safe_name(&m.folder)?;
            let dir = root.join("models").join(&m.folder);
            ensure!(
                !dir.is_symlink() && !root.join("models").is_symlink(),
                "Укажи папку без символических ссылок"
            );
            for file in &mut m.files {
                let path = net::download(file, &dir, progress)?;
                file.size = path.metadata()?.len();
            }
            m.size = m.files.iter().map(|f| f.size).sum();
            write(&dir.join("llm-model.json"), &m)?;
        } else if m.source != "local" {
            for f in &m.files {
                let dir = installed.unwrap().path.parent().unwrap();
                ensure!(
                    dir.join(&f.name).is_file(),
                    "Файлы модели изменились, обнови список"
                );
                net::download(f, dir, progress)?;
            }
        }
        let mut launch = {
            let mut l = self.get();
            l.refresh();
            l.prefs.model = m.id.clone();
            if op == "start" {
                l.prefs.engine = engine.into();
                l.prefs.auto_engine = v["autoEngine"] == true;
                if m.kind == "text" {
                    l.prefs.client = client.into()
                }
                l.prefs.context = ctx;
                l.prefs.decode = if mtp && m.mtp { "mtp" } else { "standard" }.into();
            }
            l.prefs.save()?;
            if op == "install" {
                return Ok(json!({"message":"Загрузка завершена"}));
            }
            let selected = l
                .installed
                .iter()
                .find(|i| i.model.id == id)
                .context("Не удалось прочитать все части модели")?
                .clone();
            let available = if m.kind == "text" && engine.starts_with("llama-") {
                l.installed
                    .iter()
                    .filter(|i| {
                        i.model.kind == "text"
                            && engine::blocked(engine, &i.model, &l.hw).is_empty()
                    })
                    .cloned()
                    .collect()
            } else {
                vec![selected.clone()]
            };
            Launch {
                root,
                engine: engine.into(),
                client: client.into(),
                context: ctx,
                mtp: mtp && m.mtp,
                selected,
                installed: available,
                hardware: l.hw.clone(),
            }
        };
        let api = engine::start(&mut launch, progress)?;
        let studio = catalog::z_image_parts(&m).is_some();
        let message = match (m.kind.as_str(), client) {
            ("image", _) if studio => "Z-Image-Turbo готова".into(),
            ("image" | "audio", _) => {
                std::process::Command::new(crate::OPEN)
                    .arg(engine::BASE)
                    .spawn()?;
                format!("Открыт интерфейс · {}", engine::BASE)
            }
            ("embedding", _) | (_, "api") => format!("Сервер готов · {api}"),
            (_, "chat") => "Модель готова к диалогу".into(),
            _ => format!("Открыт {}", crate::clients::open(&launch, &api, progress)?),
        };
        Ok(json!({"message":message,"chat":client=="chat"&&m.kind=="text","imageStudio":studio}))
    }
}

fn chat(op: &str, text: &str, skill: &str, mut delta: impl FnMut(&str)) -> Result<Value> {
    let l = engine::active().context("Выбери текстовую модель и нажми «Старт»")?;
    ensure!(
        l.selected.model.kind == "text",
        "Для диалога нужна текстовая модель"
    );
    net::safe_name(&l.selected.model.id)?;
    let path = state_dir().join(format!("dialog-{}.json", l.selected.model.id));
    let mut messages: Vec<Value> = read(&path).unwrap_or_default();
    if op == "messages" {
        return Ok(json!(messages));
    }
    let _lock = operation()?;
    if op == "clear" {
        write(&path, &Vec::<Value>::new())?;
        return Ok(json!([]));
    }
    ensure!(!text.trim().is_empty(), "Введи сообщение");
    let instruction = crate::skills::chat_prompt(&l.selected.model.id, skill)?;
    let limit = (l.context as usize * 3 / 4)
        .saturating_sub(128)
        .saturating_sub(instruction.as_ref().map_or(0, |s| s.len() + 16));
    ensure!(
        text.len() + 16 <= limit,
        "Сообщение и инструкции не помещаются в окно. Увеличь контекст, отключи скилл или сократи текст."
    );
    messages.push(json!({"role":"user","content":text}));
    let mut used = 0;
    let mut at = messages.len();
    for msg in messages.iter().rev() {
        used += field(msg, "content").len() + 16;
        if used > limit {
            break;
        }
        at -= 1;
    }
    if messages[at]["role"] == "assistant" {
        at += 1
    }
    let mut answer = String::new();
    let mut request = Vec::new();
    if let Some(prompt) = instruction {
        request.push(json!({"role":"system","content":prompt}));
    }
    request.extend_from_slice(&messages[at..]);
    let body = json!({"model":l.selected.server_id,"messages":request,"temperature":0.6,"stream":true,"max_tokens":2048.min(l.context/4)});
    let reply = net::local(
        &format!("{}/v1", engine::BASE),
        "/chat/completions",
        Some(&body),
        |s| {
            answer.push_str(s);
            delta(s)
        },
    )?;
    if answer.is_empty() {
        answer = field(&reply["choices"][0]["message"], "content").into()
    }
    ensure!(
        !answer.trim().is_empty(),
        "Модель не вернула текст. Проверь шаблон диалога."
    );
    messages.push(json!({"role":"assistant","content":answer}));
    write(&path, &messages)?;
    Ok(json!({"answer":answer,"omitted":at,"rate":reply["timings"]["predicted_per_second"]}))
}
fn scores() -> Vec<Value> {
    read(&state_dir().join("llm-bench.json")).unwrap_or_default()
}
fn benchmark(progress: &Progress) -> Result<Value> {
    let l = engine::active().context("Сначала запусти текстовую модель")?;
    ensure!(
        l.selected.model.kind == "text",
        "Тест токенов доступен для текста"
    );
    let long =
        "Project information: the app stores local documents and has a list of user actions.\n"
            .repeat(72)
            + "Summarize what the app stores in one short sentence.";
    let tests = [
        (
            "Короткий",
            "Explain in about 70 words why a software project uses unit tests.",
            64,
            "",
        ),
        ("Длинный", long.as_str(), 64, ""),
        (
            "Python",
            "What does print(sum(x*x for x in [1,2,3] if x%2)) print? Reply with only the number.",
            12,
            "10",
        ),
        (
            "JavaScript",
            r#"What does console.log([1,2,3].map(x=>x+1).filter(x=>x>2).join(",")) print? Reply with the output only."#,
            12,
            "3,4",
        ),
        (
            "SQL",
            "Given a table t with rows x=1, x=NULL, x=1, what exact number does SELECT COUNT(DISTINCT x) FROM t return? Reply with only the number.",
            12,
            "1",
        ),
    ];
    let mut outputs = Vec::new();
    for (i, (name, prompt, n, expected)) in tests.iter().enumerate() {
        net::cancelled()?;
        progress(&format!("Тест {} из 5 · {name}", i + 1), i as u64, 5);
        let body = json!({"model":l.selected.server_id,"temperature":0,"max_tokens":n,"cache_prompt":false,"messages":[{"role":"user","content":prompt}]});
        let start = Instant::now();
        let reply = net::local(
            &format!("{}/v1", engine::BASE),
            "/chat/completions",
            Some(&body),
            |_| {},
        )?;
        let seconds = start.elapsed().as_secs_f64();
        let rate = reply["timings"]["predicted_per_second"].as_f64();
        let tokens = reply["usage"]["completion_tokens"]
            .as_u64()
            .unwrap_or_default();
        let answer = field(&reply["choices"][0]["message"], "content").trim();
        ensure!(
            !answer.is_empty() || tokens > 0,
            "Нет ответа на тест {name}"
        );
        outputs.push(json!({"name":name,"rate":rate,"tokens":tokens,"seconds":seconds,"expected":expected,"answer":answer,"correct":answer.trim_matches(['\x60',' ','.'])==*expected}));
    }
    let report = json!({"ts":engine::timestamp() as u64,"name":l.selected.model.name,"id":l.selected.model.id,"engine":l.engine,"context":l.context,"mtp":l.mtp,"tests":outputs,"weights":l.selected.model.files.iter().map(|f|f.sha256.as_str()).collect::<Vec<_>>().join(","),"cpu":l.hardware.cpu,"gpu":l.hardware.gpu});
    let mut list = scores();
    list.insert(0, report.clone());
    list.truncate(100);
    write(&state_dir().join("llm-bench.json"), &list)?;
    Ok(report)
}
