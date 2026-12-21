#[cfg(windows)]
use crate::net;
use crate::types::{Asset, Launch, OptionInfo, Progress};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::{Duration, Instant};
use std::{env, fs};
#[cfg(target_os = "macos")]
include!("clients/mac.rs");
#[cfg(windows)]
use walkdir::WalkDir;

#[cfg(windows)]
const HIDDEN: u32 = 0x0800_0000;
#[cfg(windows)]
const NEW_CONSOLE: u32 = 0x0000_0010;

#[derive(Deserialize)]
struct Client {
    id: String,
    name: String,
    repo: String,
    description: String,
    #[cfg(windows)]
    desktop_exe: Option<String>,
    asset: Option<Asset>,
}

fn clients() -> &'static [Client] {
    static LIST: OnceLock<Vec<Client>> = OnceLock::new();
    LIST.get_or_init(|| {
        #[cfg(windows)]
        let manifest = include_str!("clients/releases.json");
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        let manifest = include_str!("clients/mac-arm64.json");
        #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
        let manifest = include_str!("clients/mac-x64.json");
        serde_json::from_str(manifest).expect("client manifest")
    })
}

fn home() -> PathBuf {
    crate::state_dir().with_file_name("clients")
}

#[cfg(windows)]
fn system_exe(name: &str) -> PathBuf {
    let root = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root).join("System32").join(name)
}

#[cfg(windows)]
fn on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|file| file.is_file())
}

// Keep existing Pi sessions and reuse the copy installed by Qwen4 Local.
#[cfg(windows)]
fn node_pi() -> Option<(PathBuf, PathBuf)> {
    let local = home().join("node-v24.14.0-win-x64/node.exe");
    let node = if local.is_file() {
        local
    } else {
        on_path("node.exe")?
    };
    let entry = "node_modules/@earendil-works/pi-coding-agent/dist/bundle/cli.js";
    let mut script = home().join("pi").join(entry);
    if !script.is_file() {
        script = on_path("pi.cmd")?.parent()?.join(entry);
    }
    script.is_file().then_some((node, script))
}

#[cfg(windows)]
fn portable_exe(dir: &Path, name: &str) -> Option<PathBuf> {
    WalkDir::new(dir)
        .max_depth(4)
        .into_iter()
        .filter_map(Result::ok)
        .find(|entry| entry.file_type().is_file() && entry.file_name().eq_ignore_ascii_case(name))
        .map(|entry| entry.into_path())
}

pub fn artifacts(id: &str) -> Vec<Asset> {
    clients()
        .iter()
        .find(|c| c.id == id)
        .and_then(|c| c.asset.clone())
        .into_iter()
        .collect()
}
#[cfg(windows)]
fn portable_name(id: &str) -> String {
    match id {
        "qwencode" => "node.exe".into(),
        "codex" => "codex-x86_64-pc-windows-msvc.exe".into(),
        _ => format!("{id}.exe"),
    }
}
#[cfg(windows)]
fn installed_exe(client: &Client) -> Option<PathBuf> {
    if let Some(path) = &client.desktop_exe {
        let exe = dirs::data_local_dir()?.join(path);
        return exe.is_file().then_some(exe);
    }
    let name = portable_name(&client.id);
    let bundled = portable_exe(&home().join("bin").join(&client.id), &name);
    if client.id == "qwencode" {
        return bundled;
    }
    bundled.or_else(|| on_path(&format!("{}.exe", client.id)))
}

#[cfg(windows)]
fn ubuntu() -> Option<String> {
    if !system_exe("wsl.exe").is_file() {
        return None;
    }
    // Enumerating the registry avoids waking up a stopped WSL VM just to draw the list.
    let result = Command::new(system_exe("reg.exe"))
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss",
            "/s",
            "/v",
            "DistributionName",
        ])
        .creation_flags(HIDDEN)
        .output()
        .ok()?;
    String::from_utf8_lossy(&result.stdout)
        .lines()
        .filter_map(|line| line.split_once("REG_SZ").map(|(_, value)| value.trim()))
        .find(|name| {
            name.starts_with("Ubuntu")
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        })
        .map(str::to_owned)
}

#[cfg(windows)]
pub fn options() -> Vec<OptionInfo> {
    clients().iter().map(|client| {
        let mut blocked = String::new();
        let installed = match client.id.as_str() {
            "freehand" => {
                if ubuntu().is_none() {
                    blocked = "Требуется Ubuntu в WSL 2. Установка в терминале Windows — wsl --install -d Ubuntu-24.04".into();
                }
                blocked.is_empty() && home().join("freehand/installed").exists()
            }
            "pi" => node_pi().is_some() || installed_exe(client).is_some(),
            _ => installed_exe(client).is_some(),
        };
        OptionInfo {
            id: client.id.clone(),
            name: client.name.clone(),
            repo: client.repo.clone(),
            description: client.description.clone(),
            kinds: vec!["text".into()],
            blocked,
            installed,
        }
    }).collect()
}

#[cfg(windows)]
fn resolve(client: &Client, progress: &Progress) -> Result<PathBuf> {
    if let Some(path) = installed_exe(client) {
        return Ok(path);
    }
    let asset = client.asset.as_ref().context("Не найден пакет клиента")?;
    let archive = net::download(asset, &home().join("downloads"), progress)?;
    progress(&format!("Установка {}", client.name), 0, 0);
    if client.desktop_exe.is_some() {
        let status = Command::new(archive)
            .arg("/S")
            .creation_flags(HIDDEN)
            .status()?;
        ensure!(
            status.success(),
            "Установщик {} завершился с кодом {status}",
            client.name
        );
    } else {
        let bin = home().join("bin");
        let stage = bin.join(format!(".{}-{}", client.id, std::process::id()));
        net::unzip(&archive, &stage)?;
        ensure!(
            portable_exe(&stage, &portable_name(&client.id)).is_some(),
            "В архиве отсутствует программа {}",
            client.name
        );
        fs::rename(&stage, bin.join(&client.id)).context("Не удалось установить клиент")?;
    }
    installed_exe(client).with_context(|| format!("Не найден файл программы {}", client.name))
}

fn write_atomic(file: &Path, bytes: &[u8]) -> Result<()> {
    fs::create_dir_all(file.parent().context("Отсутствует папка профиля")?)?;
    if fs::read(file).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    if file.is_file() {
        let backup = file.with_file_name(format!(
            "{}.before-llm-installer",
            file.file_name().unwrap().to_string_lossy()
        ));
        if !backup.exists() {
            fs::copy(file, backup)?;
        }
    }
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, bytes)?;
    fs::rename(temp, file)?;
    Ok(())
}

fn write_json(file: &Path, data: &Value) -> Result<()> {
    write_atomic(file, &serde_json::to_vec_pretty(data)?)
}

fn load_or(file: &Path, fallback: Value) -> Result<Value> {
    if !file.exists() {
        return Ok(fallback);
    }
    let data = fs::read_to_string(file)?;
    let text = data.trim_start_matches('\u{feff}');
    serde_json::from_str(text)
        .or_else(|_| serde_yaml_ng::from_str(text))
        .with_context(|| format!("Проверь настройки клиента в {}", file.display()))
}

struct Profile<'a> {
    api: &'a str,
    selected: &'a str,
    names: BTreeMap<&'a str, &'a str>,
    images: std::collections::BTreeSet<&'a str>,
    context: u32,
    output: u32,
    workspace: PathBuf,
    skill_dirs: Vec<PathBuf>,
}

impl<'a> Profile<'a> {
    fn new(launch: &'a Launch, api: &'a str) -> Result<Self> {
        let parsed = url::Url::parse(api)?;
        ensure!(
            parsed.scheme() == "http"
                && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost"))
                && parsed.username().is_empty()
                && parsed.password().is_none()
                && parsed.path().trim_end_matches('/') == "/v1"
                && parsed.query().is_none()
                && parsed.fragment().is_none(),
            "Для клиента нужен локальный адрес API /v1"
        );
        ensure!(
            matches!(launch.selected.model.kind.as_str(), "text" | "image"),
            "Для этого формата нужен другой клиент"
        );
        let mut names = BTreeMap::new();
        let mut images = std::collections::BTreeSet::new();
        for item in launch
            .installed
            .iter()
            .chain(std::iter::once(&launch.selected))
        {
            if !matches!(item.model.kind.as_str(), "text" | "image")
                || (item.model.kind != launch.selected.model.kind && launch.client != "opencode")
            {
                continue;
            }
            ensure!(
                !item.server_id.is_empty()
                    && item
                        .server_id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.:/ +()".contains(&b)),
                "Некорректный идентификатор модели"
            );
            names.insert(item.server_id.as_str(), item.model.name.as_str());
            if item.model.kind == "image" {
                images.insert(item.server_id.as_str());
            }
        }
        let skill_dirs = if launch.selected.model.kind == "text" {
            crate::skills::active_dirs(&launch.selected.model.id, &launch.client)?
        } else {
            Vec::new()
        };
        let workspace = if !skill_dirs.is_empty()
            && matches!(
                launch.client.as_str(),
                "codex" | "goose" | "qwencode" | "deepseek"
            ) {
            crate::skills::profile_workspace(
                &launch.selected.model.id,
                &launch.client,
                &skill_dirs,
            )?
        } else {
            home().join("workspace")
        };
        Ok(Self {
            api: api.trim_end_matches('/'),
            selected: &launch.selected.server_id,
            names,
            images,
            context: launch.context,
            output: 4096.min(launch.context / 4),
            workspace,
            skill_dirs,
        })
    }

    fn common_models(&self) -> Vec<Value> {
        self.names
            .iter()
            .map(|(id, name)| {
                json!({
                    "id": id, "name": name, "contextWindow": self.context, "maxTokens": self.output
                })
            })
            .collect()
    }

    fn opencode(&self) -> Result<(PathBuf, String)> {
        let dir = home().with_file_name("opencode-local");
        let file = dir.join("opencode.json");
        let template: Value = serde_json::from_str(include_str!("clients/opencode.json"))?;
        let mut profile = load_or(&file, template.clone())?;
        ensure!(profile.is_object(), "Неверный формат профиля OpenCode");
        let provider = &mut profile["providers"]["qwen-local"];
        if provider.is_null() {
            *provider = template["providers"]["qwen-local"].clone();
        }
        provider["name"] = json!("LLM Installer");
        provider["settings"]["baseURL"] = json!(self.api);
        let models = provider["models"]
            .as_object_mut()
            .context("Проверь список моделей OpenCode")?;
        models.retain(|key, model| {
            let Some((id, kind)) = key.rsplit_once('-') else {
                return true;
            };
            !matches!(kind, "code" | "fast") || model["modelID"] != opencode_server_id(id)
        });
        for (&id, &label) in &self.names {
            for (suffix, mode, max) in [("fast", "Chat", 1024), ("code", "Code", 2048)] {
                let picture = self.images.contains(id);
                if picture && suffix == "code" {
                    continue;
                }
                let mut model = template["providers"]["qwen-local"]["models"]
                    [format!("qwen4-{suffix}")]
                .clone();
                model["modelID"] = json!(id);
                model["name"] = if picture {
                    json!(label)
                } else {
                    json!(format!("{label} · {mode}"))
                };
                model["limit"] = json!({"context": self.context, "output": self.output.min(max)});
                models.insert(format!("{}-{suffix}", opencode_key(id)), model);
            }
        }
        let suffix = if self.skill_dirs.is_empty() {
            "fast"
        } else {
            "code"
        };
        let active = format!("qwen-local/{}-{suffix}", opencode_key(self.selected));
        let managed = dir.join("llm-managed-skills.json");
        let previous = load_or(&managed, json!({}))?;
        let mut original = previous["agent"].clone();
        if previous["paths"].is_array() || !self.skill_dirs.is_empty() {
            if profile["skills"].is_null() {
                profile["skills"] = json!([]);
            }
            let paths = if profile["skills"].is_object() {
                if profile["skills"]["paths"].is_null() {
                    profile["skills"]["paths"] = json!([]);
                }
                &mut profile["skills"]["paths"]
            } else {
                &mut profile["skills"]
            };
            let paths = paths
                .as_array_mut()
                .context("Проверь формат списка skills в профиле OpenCode")?;
            paths.retain(|p| !previous["paths"].as_array().is_some_and(|a| a.contains(p)));
            let additions = self
                .skill_dirs
                .iter()
                .filter_map(|s| s.parent())
                .map(|p| json!(p))
                .collect::<Vec<_>>();
            paths.extend(additions.clone());
            let mut grants = Vec::new();
            if profile["agents"]["qwen-code"].is_null() {
                profile["agents"]["qwen-code"] = template["agents"]["qwen-code"].clone();
            }
            let rules = &mut profile["agents"]["qwen-code"]["permissions"];
            if rules.is_null() {
                *rules = json!([])
            }
            let rules = rules
                .as_array_mut()
                .context("Проверь разрешения агента Code")?;
            if let Some(old) = previous["grants"].as_array() {
                for rule in old {
                    if let Some(i) = rules.iter().rposition(|r| r == rule) {
                        rules.remove(i);
                    }
                }
            }
            for d in &self.skill_dirs {
                let name = d.file_name().unwrap().to_string_lossy();
                if !rules
                    .iter()
                    .any(|r| r["action"] == "skill" && r["resource"] == name.as_ref())
                {
                    let grant = json!({"action":"skill","resource":name,"effect":"allow"});
                    rules.push(grant.clone());
                    grants.push(grant);
                }
            }
            if self.skill_dirs.is_empty() {
                if profile["default_agent"] == "qwen-code" && original.is_string() {
                    profile["default_agent"] = original.clone();
                }
            } else {
                if original.is_null() {
                    original = profile["default_agent"].clone();
                }
                profile["default_agent"] = json!("qwen-code");
            }
            write_json(
                &managed,
                &if self.skill_dirs.is_empty() {
                    json!({})
                } else {
                    json!({"paths":additions,"grants":grants,"agent":original})
                },
            )?;
        }
        profile["model"] = json!(active);
        profile.as_object_mut().unwrap().remove("small_model");
        for id in ["qwen", "qwen-code", "compaction"] {
            if let Some(agent) = profile["agents"][id].as_object_mut() {
                if agent
                    .get("model")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.starts_with("qwen-local/"))
                {
                    agent.remove("model");
                }
            }
        }
        profile["compaction"] = json!({"auto":true, "background":false,
            "buffer": self.output.min(2048), "keep":{"tokens": self.context / 4}});
        profile["share"] = json!("disabled");
        write_json(&file, &profile)?;
        Ok((dir, active))
    }

    fn pi(&self) -> Result<PathBuf> {
        let dir = home().join("pi-profile");
        let file = dir.join("models.json");
        let mut data = load_or(&file, json!({}))?;
        let mut models = self.common_models();
        for model in &mut models {
            model["input"] = json!(["text"]);
            model["reasoning"] = json!(false);
        }
        data["providers"]["qwen-local"] = json!({
            "baseUrl": self.api, "api":"openai-completions", "apiKey":"local-only",
            "models": models, "compat":{"supportsStore":false,"supportsDeveloperRole":false,
                "supportsReasoningEffort":false, "maxTokensField":"max_tokens"}
        });
        write_json(&file, &data)?;
        let settings = dir.join("settings.json");
        let mut data = load_or(&settings, json!({}))?;
        data["compaction"]["reserveTokens"] = json!(self.output);
        data["compaction"]["keepRecentTokens"] = json!(5000.min(self.context / 3));
        if data["compaction"]["enabled"].is_null() {
            data["compaction"]["enabled"] = json!(true);
        }
        write_json(&settings, &data)?;
        Ok(dir)
    }

    fn deepseek(&self) -> Result<PathBuf> {
        let dir = home().join("deepseek-profile");
        let file = dir.join("cordis.patch.yml");
        let mut value = load_or(&file, json!([]))?;
        let rows = value
            .as_array_mut()
            .context("Неверный формат профиля DeepSeek Harness")?;
        for id in ["llm-pi-ai", "agent-default-model"] {
            if !rows.iter().any(|r| r["id"] == id) {
                rows.push(json!({"id":id,"config":{}}));
            }
        }
        for row in rows {
            match row["id"].as_str() {
                Some("llm-pi-ai") => {
                    row["config"]["providers"]["qwen4-local"] = json!({
                        "displayName":"LLM Installer", "apiKeyEnv":"QWEN4_LOCAL_TOKEN",
                        "api":"openai-completions","baseURL":self.api,"models":self.common_models(),
                        "compat":{"maxTokensField":"max_tokens","supportsDeveloperRole":false}
                    });
                }
                Some("agent-default-model") => {
                    row["config"]["provider"] = json!("qwen4-local");
                    row["config"]["model"] = json!(self.selected);
                }
                _ => {}
            }
        }
        write_json(&file, &value)?;
        Ok(dir)
    }

    fn aichat(&self, command: &mut Command) -> Result<()> {
        let dir = home().join("aichat-profile");
        let models: Vec<_> = self
            .names
            .keys()
            .map(|id| {
                json!({
                    "name":id, "max_input_tokens":self.context, "max_output_tokens":self.output
                })
            })
            .collect();
        let model = format!("local:{}", self.selected);
        write_json(
            &dir.join("config.yaml"),
            &json!({
                "model":model, "clients":[{"name":"local","type":"openai-compatible",
                    "api_base":self.api,"api_key":"local-only","models":models}]
            }),
        )?;
        if !self.skill_dirs.is_empty() {
            let role = crate::skills::instructions(&self.skill_dirs, self.context)?;
            write_atomic(&dir.join("roles/llm-enabled.md"), role.as_bytes())?;
            command.args(["--role", "llm-enabled"]);
        }
        command
            .env("AICHAT_CONFIG_DIR", dir)
            .env("AICHAT_MODEL", model);
        Ok(())
    }

    fn goose(&self, command: &mut Command) -> Result<()> {
        let dir = home().join("goose-profile");
        let models: Vec<_> = self
            .names
            .keys()
            .map(|id| {
                json!({
                    "name":id, "context_limit":self.context
                })
            })
            .collect();
        write_json(
            &dir.join("config/custom_providers/custom_local.json"),
            &json!({
                "name":"custom_local", "engine":"openai","display_name":"LLM Installer",
                "description":"Local API", "api_key_env":"QWEN4_LOCAL_TOKEN",
                "base_url":format!("{}/chat/completions", self.api), "models":models,
                "headers":{}, "supports_streaming":true, "requires_auth":true
            }),
        )?;
        command
            .env("GOOSE_PATH_ROOT", dir)
            .env("GOOSE_PROVIDER", "custom_local")
            .env("GOOSE_MODEL", self.selected)
            .env("GOOSE_MODE", "approve")
            .args([
                "session",
                "--provider",
                "custom_local",
                "--model",
                self.selected,
            ]);
        Ok(())
    }

    fn crush(&self, command: &mut Command) -> Result<()> {
        let dir = home().join("crush-profile");
        let chosen = json!({"model":self.selected,"provider":"local"});
        // Crush evaluates shell substitutions in configuration strings.
        let models: Vec<_> = self
            .names
            .iter()
            .map(|(id, name)| {
                json!({
                    "id":id, "name":name.replace('$', "＄"), "context_window":self.context,
                    "default_max_tokens": self.output
                })
            })
            .collect();
        write_json(
            &dir.join("crush.json"),
            &json!({
                "models":{"large":chosen,"small":chosen},
                "providers":{"local":{"name":"LLM Installer","type":"completions",
                    "api_key":"local-only", "base_url":self.api, "models":models, "discover_models":false}},
                "options":{"skills_paths":self.skill_dirs.iter().filter_map(|p|p.parent()).collect::<Vec<_>>(),"disable_provider_auto_update":true,"disable_default_providers":true,"disable_metrics":true}
            }),
        )?;
        command
            .env("CRUSH_GLOBAL_CONFIG", &dir)
            .env("CRUSH_GLOBAL_DATA", dir.join("data"));
        Ok(())
    }
}

fn opencode_key(id: &str) -> &str {
    if id == "qwen4-local" { "qwen4" } else { id }
}

fn opencode_server_id(key: &str) -> &str {
    if key == "qwen4" { "qwen4-local" } else { key }
}

fn local_command(file: &Path, workspace: &Path) -> Command {
    let mut cmd = Command::new(file);
    let proxy = env::var("NO_PROXY").unwrap_or_default();
    cmd.current_dir(workspace)
        .env("NO_PROXY", format!("{proxy},localhost,127.0.0.1"))
        .env_remove("HF_TOKEN")
        .env("QWEN4_LOCAL_TOKEN", "local-only");
    cmd
}

#[cfg(windows)]
fn open_opencode(exe: &Path, profile: &Profile) -> Result<String> {
    let (dir, model) = profile.opencode()?;
    let cli = exe.with_file_name("resources").join("opencode-cli.exe");
    let command = |file: &Path| {
        let mut cmd = local_command(file, &dir);
        cmd.env("OPENCODE_CONFIG_DIR", &dir)
            .env("OPENCODE_DISABLE_EXTERNAL_SKILLS", "1");
        cmd
    };
    command(exe).spawn()?;
    if cli.is_file() {
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            let status = command(&cli)
                .creation_flags(HIDDEN)
                .args(["service", "status"])
                .output()?;
            if status.status.success()
                && String::from_utf8_lossy(&status.stdout).contains("http://127.0.0.1:")
            {
                let _ = command(&cli).creation_flags(HIDDEN).arg("reload").output();
                let result = command(&cli)
                    .creation_flags(HIDDEN)
                    .arg("models")
                    .output()?;
                let names = String::from_utf8_lossy(&result.stdout);
                if profile.names.keys().all(|id| {
                    ["fast", "code"].iter().all(|kind| {
                        if *kind == "code" && profile.images.contains(id) {
                            return true;
                        }
                        let name = format!("qwen-local/{}-{kind}", opencode_key(id));
                        names.lines().any(|line| line.trim() == name)
                    })
                }) {
                    return Ok("OpenCode Desktop".into());
                }
                break;
            }
            thread::sleep(Duration::from_secs(1));
        }
        command(&cli)
            .creation_flags(NEW_CONSOLE)
            .args([
                "--standalone",
                "mini",
                "--agent",
                if profile.skill_dirs.is_empty() {
                    "qwen"
                } else {
                    "qwen-code"
                },
                "--model",
                &model,
            ])
            .spawn()?;
        return Ok("OpenCode · терминал".into());
    }
    Ok("OpenCode Desktop".into())
}

#[cfg(windows)]
fn open_freehand(profile: &Profile, progress: &Progress) -> Result<()> {
    let distro = ubuntu().context("Для FreeHand требуется Ubuntu в WSL 2")?;
    let dir = home().join("freehand");
    let script = "llm-freehand.py";
    write_atomic(&dir.join(script), include_bytes!("clients/freehand.py"))?;
    let config = format!("launch-{}.json", std::process::id());
    write_json(
        &dir.join(&config),
        &json!({
            "names":profile.names, "model":profile.selected, "context":profile.context,
            "base":profile.api, "work_dir":profile.workspace,"skill_text":crate::skills::instructions(&profile.skill_dirs,profile.context)?
        }),
    )?;
    let command = |action: &str| {
        let mut cmd = local_command(&system_exe("wsl.exe"), &dir);
        cmd.env("WSL_UTF8", "1")
            .args(["-d", &distro, "--cd"])
            .arg(&dir)
            .args(["--exec", "python3", script, action, &config]);
        cmd
    };
    progress("Проверка FreeHand и подключения из Ubuntu", 0, 0);
    let result = command("prepare").creation_flags(HIDDEN).output()?;
    if !result.status.success() {
        let log = dir.join("prepare.log");
        fs::write(&log, [result.stdout, result.stderr].concat())?;
        bail!(
            "Проверь Ubuntu, python3-venv и доступ к модели. Журнал — {}",
            log.display()
        );
    }
    write_atomic(&dir.join("installed"), distro.as_bytes())?;
    command("start").creation_flags(NEW_CONSOLE).spawn()?;
    Ok(())
}

pub fn open(launch: &Launch, base_url: &str, progress: &Progress) -> Result<String> {
    let client = clients()
        .iter()
        .find(|c| c.id == launch.client)
        .context("Неизвестный клиент")?;
    let profile = Profile::new(launch, base_url)?;
    fs::create_dir_all(&profile.workspace)?;
    progress(&format!("Подключение {}", client.name), 0, 0);
    #[cfg(windows)]
    if client.id == "freehand" {
        open_freehand(&profile, progress)?;
        return Ok(client.name.clone());
    }
    #[cfg(windows)]
    let node_pi = if client.id == "pi" { node_pi() } else { None };
    #[cfg(windows)]
    let mut cmd = if let Some((node, script)) = node_pi {
        let mut cmd = local_command(&node, &profile.workspace);
        cmd.arg(script);
        cmd
    } else {
        let exe = resolve(client, progress)?;
        if client.id == "opencode" {
            return open_opencode(&exe, &profile);
        }
        local_command(&exe, &profile.workspace)
    };
    #[cfg(target_os = "macos")]
    let mut cmd = mac_command(client, &profile, progress)?;
    match client.id.as_str() {
        #[cfg(target_os = "macos")]
        "opencode" => {
            let (dir, model) = profile.opencode()?;
            cmd.env("OPENCODE_CONFIG_DIR", &dir)
                .env("OPENCODE_DISABLE_EXTERNAL_SKILLS", "1")
                .args([
                    "--standalone",
                    "mini",
                    "--agent",
                    if profile.skill_dirs.is_empty() {
                        "qwen"
                    } else {
                        "qwen-code"
                    },
                    "--model",
                    &model,
                ]);
        }
        "deepseek" => {
            let dir = profile.deepseek()?;
            if !profile.skill_dirs.is_empty() {
                cmd.env("DSH_AGENTS_HOME", profile.workspace.join(".agents"));
            }
            cmd.env("DSH_HOME", &dir)
                .env("DSH_DESKTOP_USER_DATA_DIR", dir.join("desktop-data"));
        }
        "pi" => {
            for d in &profile.skill_dirs {
                cmd.arg("--skill").arg(d.join("SKILL.md"));
            }
            cmd.env("PI_CODING_AGENT_DIR", profile.pi()?)
                .arg("--model")
                .arg(format!("qwen-local/{}", profile.selected))
                .args(["--models", "qwen-local/*"]);
        }
        "qwencode" => {
            #[cfg(windows)]
            let script = Path::new(cmd.get_program())
                .parent()
                .and_then(Path::parent)
                .context("Не найден корень Qwen Code")?
                .join("lib/cli-entry.js");
            #[cfg(windows)]
            ensure!(script.is_file(), "В пакете не найден cli-entry.js");
            let dir = home().join("qwen-code-profile");
            fs::create_dir_all(&dir)?;
            let models=profile.names.iter().map(|(id,label)|json!({"id":id,"name":label,"baseUrl":profile.api,"envKey":"OPENAI_API_KEY"})).collect::<Vec<_>>();
            write_json(
                &dir.join("settings.json"),
                &json!({"security":{"auth":{"selectedType":"openai"}},"general":{"disableAutoUpdate":true},"model":{"name":profile.selected},"modelProviders":{"openai":models},"telemetry":{"enabled":false}}),
            )?;
            cmd.env("QWEN_HOME", &dir)
                .env("HOME", &dir)
                .env("USERPROFILE", &dir)
                .env("QWEN_CODE_DISABLE_AUTO_UPDATE", "1")
                .env("OPENAI_API_KEY", "local-only")
                .env("OPENAI_BASE_URL", profile.api)
                .env("OPENAI_MODEL", profile.selected);
            #[cfg(windows)]
            cmd.arg(script);
            cmd.args([
                "--telemetry",
                "false",
                "--auth-type",
                "openai",
                "--openai-base-url",
                profile.api,
                "--model",
                profile.selected,
            ]);
        }
        "codex" => {
            ensure!(
                launch.engine.starts_with("llama-") || launch.selected.model.kind == "image",
                "Для Codex CLI выбери llama.cpp с Responses API"
            );
            let dir = home().join("codex-local-profile");
            let config = format!(
                "model = {}\nmodel_provider = \"installer\"\nmodel_context_window = {}\n[model_providers.installer]\nname = \"LLM Installer\"\nbase_url = {}\nwire_api = \"responses\"\nrequires_openai_auth = false\n",
                serde_json::to_string(profile.selected)?,
                profile.context,
                serde_json::to_string(profile.api)?
            );
            write_atomic(&dir.join("config.toml"), config.as_bytes())?;
            cmd.env("CODEX_HOME", dir)
                .env_remove("OPENAI_API_KEY")
                .env_remove("OPENAI_BASE_URL")
                .env_remove("CODEX_API_KEY")
                .args(["--model", profile.selected]);
        }
        "kilo" => {
            let dir = home().join("kilo-local-profile");
            let config = dir.join("kilo.json");
            let models=profile.names.iter().map(|(id,label)| (id.to_string(),json!({"name":label,"limit":{"context":profile.context,"output":profile.output}}))).collect::<serde_json::Map<String,Value>>();
            let chosen = format!("installer/{}", profile.selected);
            write_json(
                &config,
                &json!({"skills":{"paths":profile.skill_dirs.iter().filter_map(|p|p.parent()).collect::<Vec<_>>()},"model":chosen,"enabled_providers":["installer"],"provider":{"installer":{"name":"LLM Installer","npm":"@ai-sdk/openai-compatible","options":{"baseURL":profile.api,"apiKey":"local-only"},"models":models}}}),
            )?;
            cmd.env("KILO_CONFIG", config)
                .env("KILO_DISABLE_MODELS_FETCH", "true")
                .env("XDG_CONFIG_HOME", dir.join("config"))
                .env("XDG_DATA_HOME", dir.join("data"))
                .env("XDG_STATE_HOME", dir.join("state"))
                .args(["--model", &chosen]);
        }
        "aichat" => profile.aichat(&mut cmd)?,
        "goose" => profile.goose(&mut cmd)?,
        "crush" => profile.crush(&mut cmd)?,
        _ => bail!("Неизвестный клиент"),
    }
    #[cfg(windows)]
    if client.desktop_exe.is_none() {
        cmd.creation_flags(NEW_CONSOLE);
    }
    #[cfg(windows)]
    cmd.spawn()
        .with_context(|| format!("Не удалось открыть {}", client.name))?;
    #[cfg(target_os = "macos")]
    launch_terminal(&cmd)?;
    Ok(client.name.clone())
}
#[cfg(all(test, windows))]
#[test]
fn opencode_keeps_text_and_image_models() -> Result<()> {
    let temp = env::temp_dir().join(format!(
        "llm-opencode-{}-{}",
        std::process::id(),
        crate::engine::timestamp()
    ));
    let state = temp.join("setup-state");
    fs::create_dir_all(&state)?;
    crate::TEST_STATE.with(|s| *s.borrow_mut() = Some(state));
    let entry = |kind: &str, id: &str, name: &str| crate::types::Installed {
        model: crate::types::Model {
            kind: kind.into(),
            id: id.into(),
            name: name.into(),
            ..Default::default()
        },
        server_id: crate::library::sender_id(id),
        ..Default::default()
    };
    let models = vec![
        entry("text", "atomic", "AtomicChat"),
        entry("image", "gallery-test", "Z-Image-Turbo"),
    ];
    for selected in &models {
        let launch = Launch {
            selected: selected.clone(),
            installed: models.clone(),
            client: "opencode".into(),
            context: 32768,
            ..Default::default()
        };
        let (dir, active) = Profile::new(&launch, "http://127.0.0.1:41415/v1")?.opencode()?;
        let config = load_or(&dir.join("opencode.json"), json!({}))?;
        let items = &config["providers"]["qwen-local"]["models"];
        assert_eq!(items.as_object().unwrap().len(), 3);
        assert_eq!(items["qwen4-fast"]["modelID"], "qwen4-local");
        assert_eq!(items["qwen4-code"]["name"], "AtomicChat · Code");
        assert_eq!(items["gallery-test-fast"]["name"], "Z-Image-Turbo");
        assert_eq!(
            items[active.strip_prefix("qwen-local/").unwrap()]["modelID"],
            selected.server_id
        );
    }
    crate::TEST_STATE.with(|s| *s.borrow_mut() = None);
    fs::remove_dir_all(temp)?;
    Ok(())
}
#[cfg(test)]
pub fn check_skill_profile(l: &Launch, enabled: bool) -> Result<()> {
    let p = Profile::new(l, "http://127.0.0.1:18084/v1")?;
    let mut command = Command::new("test.exe");
    assert_eq!(p.skill_dirs.len(), if enabled { 1 } else { 0 });
    match l.client.as_str() {
        "opencode" => {
            let (dir, model) = p.opencode()?;
            let data = load_or(&dir.join("opencode.json"), json!({}))?;
            assert_eq!(model.ends_with("-code"), enabled);
            assert_eq!(
                data["skills"].as_array().unwrap().len(),
                usize::from(enabled)
            );
            assert_eq!(
                data["agents"]["qwen-code"]["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["action"] == "skill"
                        && r["resource"] == "example"
                        && r["effect"] == "allow"),
                enabled
            );
        }
        "aichat" => {
            p.aichat(&mut command)?;
            assert_eq!(command.get_args().any(|x| x == "--role"), enabled);
        }
        "crush" => {
            p.crush(&mut command)?;
            let info = load_or(&home().join("crush-profile/crush.json"), json!({}))?;
            assert_eq!(
                info["options"]["skills_paths"].as_array().unwrap().len(),
                usize::from(enabled)
            );
        }
        "goose" | "codex" | "qwencode" | "deepseek" => {
            assert_eq!(
                p.workspace
                    .join(".agents/skills/example/SKILL.md")
                    .is_file(),
                enabled
            );
        }
        "freehand" => assert_eq!(
            crate::skills::instructions(&p.skill_dirs, 32000)?.contains("Say demo"),
            enabled
        ),
        "kilo" | "pi" => {
            if enabled {
                assert!(p.skill_dirs[0].join("SKILL.md").is_file());
            }
        }
        _ => bail!("Unknown client"),
    }
    Ok(())
}
