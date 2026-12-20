// Repository metadata is used only for discovery. Launchable adapters and their
// signed-off file digests live in the compiled engine/client manifests.
use crate::{
    catalog, clients, engine,
    library::{read, write},
    net, state_dir,
    types::*,
};
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use url::Url;

pub mod managed;
pub mod setup;

type Index = BTreeMap<String, Value>;
const EXTRA: &[(&str, &str, &str, &str)] = &[
    (
        "engines",
        "Basalt · RTX 3060",
        "ildargiv/basalt-3060-12gb",
        "Отдельная сборка для RTX 3060 12 ГБ. На Windows нужна компиляция из исходников.",
    ),
    (
        "engines",
        "Basalt-Ada",
        "KurrynDev13/Basalt-Ada",
        "Вариант для видеокарт NVIDIA Ada (sm_89).",
    ),
    (
        "engines",
        "Basalt-Ampere",
        "dunkman/Basalt-Ampere",
        "Отдельный проект для NVIDIA Ampere (sm_86).",
    ),
    (
        "engines",
        "Caldera",
        "yassinsolim/caldera",
        "Порт Basalt для AMD RDNA с HIP и ROCm.",
    ),
    (
        "engines",
        "Atomic Engine",
        "AtomicBot-ai/atomic-engine",
        "Движок для MoE с кэшем экспертов и частичной выгрузкой.",
    ),
    (
        "engines",
        "Magnitude",
        "magnitudedev/magnitude",
        "Размещение моделей на CPU, GPU, в ОЗУ и на SSD.",
    ),
    (
        "engines",
        "Ollama",
        "ollama/ollama",
        "Менеджер и сервер локальных моделей для Windows, Linux и macOS.",
    ),
    (
        "engines",
        "vLLM",
        "vllm-project/vllm",
        "Сервер вывода моделей для Linux, в том числе через WSL.",
    ),
    (
        "engines",
        "SGLang",
        "sgl-project/sglang",
        "Сервер для параллельной обработки запросов.",
    ),
    (
        "engines",
        "KTransformers",
        "kvcache-ai/ktransformers",
        "Гибридное выполнение на CPU и GPU.",
    ),
    (
        "engines",
        "MLX LM",
        "ml-explore/mlx-lm",
        "Модели и генерация текста на Apple Silicon.",
    ),
    (
        "engines",
        "LocalAI",
        "mudler/LocalAI",
        "Сервер для разных типов моделей.",
    ),
    (
        "clients",
        "GPT4All",
        "nomic-ai/gpt4all",
        "Настольный чат для локальных моделей и документов.",
    ),
    (
        "clients",
        "Cherry Studio",
        "CherryHQ/cherry-studio",
        "Настольный клиент с несколькими провайдерами.",
    ),
    (
        "clients",
        "Chatbox",
        "chatboxai/chatbox",
        "Чат для Windows, macOS и Linux.",
    ),
    (
        "clients",
        "Open WebUI",
        "open-webui/open-webui",
        "Локальный веб-интерфейс с поддержкой OpenAI API.",
    ),
    (
        "clients",
        "Jan",
        "janhq/jan",
        "Настольный клиент и собственная среда локальных моделей.",
    ),
    (
        "clients",
        "AnythingLLM",
        "Mintplex-Labs/anything-llm",
        "Чат с документами и локальными хранилищами.",
    ),
    (
        "clients",
        "Aider",
        "Aider-AI/aider",
        "Терминальный помощник для программирования.",
    ),
    (
        "clients",
        "Cline",
        "cline/cline",
        "Агент для работы с кодом в редакторе и терминале.",
    ),
    (
        "clients",
        "Roo Code",
        "RooCodeInc/Roo-Code",
        "Ассистент для редактора кода. Проверь актуальность проекта.",
    ),
    (
        "clients",
        "Hermes Agent",
        "NousResearch/hermes-agent",
        "Агент с локальным провайдером и инструментами.",
    ),
    (
        "clients",
        "OpenClaw",
        "openclaw/openclaw",
        "Агент с поддержкой разных каналов и провайдеров.",
    ),
    (
        "clients",
        "LibreChat",
        "danny-avila/LibreChat",
        "Веб-интерфейс для нескольких провайдеров.",
    ),
    (
        "clients",
        "Witsy",
        "nbonamy/witsy",
        "Настольный чат с локальными провайдерами.",
    ),
    (
        "clients",
        "LobeHub",
        "lobehub/lobehub",
        "Интерфейс для диалогов и агентов.",
    ),
];
fn insert(index: &mut Index, repo: &str, name: &str, desc: &str, origin: &str) {
    if !catalog::valid_repo(repo) || name.is_empty() {
        return;
    }
    let mut repo = repo.trim_end_matches(".git");
    if repo.eq_ignore_ascii_case("kangfenmao/cherry-studio") {
        repo = "CherryHQ/cherry-studio"
    }
    if repo.eq_ignore_ascii_case("ggerganov/llama.cpp") {
        repo = "ggml-org/llama.cpp"
    }
    index.entry(repo.to_ascii_lowercase()).or_insert_with(|| {
        json!({
        "name":name.chars().take(80).collect::<String>(),"repo":repo,"origin":origin,
        "description":desc.chars().take(220).collect::<String>()})
    });
}
fn markdown(index: &mut Index, text: &str, section: &str, origin: &str) {
    let link = Regex::new(
        r"\[([^\]]{1,100})\]\(https://github\.com/([a-zA-Z0-9._-]+/[a-zA-Z0-9._-]+)(?:/[^)]*)?\)",
    )
    .unwrap();
    let mut heading = "";
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            heading = line.trim_start_matches('#').trim();
            continue;
        }
        let keep = match (section, origin) {
            ("engines", "Local AI") => heading == "Inference Engines",
            ("clients", "Local AI") => heading == "Desktop & Web UIs",
            ("clients", "Ollama") => {
                matches!(heading, "Web" | "Desktop" | "Code Editors & Development")
            }
            _ => false,
        };
        if !keep || !(line.starts_with("- ") || line.starts_with('|')) {
            continue;
        }
        let Some(cap) = link.captures(line) else {
            continue;
        };
        let tail = line[cap.get(0).unwrap().end()..]
            .trim_start_matches([' ', '-', '|'])
            .split('|')
            .next()
            .unwrap_or("")
            .trim();
        insert(index, &cap[2], &cap[1], tail, origin);
    }
}
pub fn projects(section: &str, online: bool) -> Result<Value> {
    ensure!(
        matches!(section, "engines" | "clients"),
        "Неизвестный раздел"
    );
    let file = state_dir().join(format!("llm-projects-{section}.json"));
    let mut results = Index::new();
    for &(k, name, repo, desc) in EXTRA {
        if k == section {
            insert(&mut results, repo, name, desc, "GitHub")
        }
    }
    let mut success = 0;
    let mut sources = 0;
    if online {
        let list = if section == "engines" {
            "https://raw.githubusercontent.com/mudler/LocalAI/master/gallery/backends/index.yaml"
        } else {
            "https://raw.githubusercontent.com/ollama/ollama/main/README.md"
        };
        std::thread::scope(|s| {
            let other=s.spawn(||net::get("https://raw.githubusercontent.com/awesome-ai-tools/curated-local-ai/main/README.md"));
            if section == "engines" {
                if let Ok(rows) = catalog::backends() {
                    success += 1;
                    for v in rows {
                        insert(
                            &mut results,
                            v["repo"].as_str().unwrap_or(""),
                            v["name"].as_str().unwrap_or(""),
                            v["description"].as_str().unwrap_or(""),
                            "LocalAI",
                        );
                    }
                }
            } else if let Ok(data) = net::get(list) {
                success += 1;
                markdown(&mut results, &data, section, "Ollama");
            }
            if let Ok(Ok(data)) = other.join() {
                success += 1;
                markdown(&mut results, &data, section, "Local AI");
            }
            sources = 2;
        });
    }
    if !online || success < sources {
        if let Some(old) = read::<Index>(&file) {
            for (k, v) in old {
                results.entry(k).or_insert(v);
            }
        }
    }
    if online && success > 0 {
        let _ = write(&file, &results);
    }
    Ok(
        json!({"projects":results.into_values().collect::<Vec<_>>(),"sources":sources,"updated":success}),
    )
}

pub fn github(section: &str, q: &str, page: u64) -> Result<Vec<Value>> {
    ensure!(
        matches!(section, "engines" | "clients") && q.len() <= 150 && (1..=33).contains(&page),
        "Проверь поисковый запрос"
    );
    let q = q.trim();
    let repo = q
        .strip_prefix("https://github.com/")
        .unwrap_or(q)
        .trim_end_matches('/');
    let endpoint = if catalog::valid_repo(repo) {
        if page > 1 {
            return Ok(vec![]);
        }
        format!("https://api.github.com/repos/{repo}")
    } else {
        let default = if section == "engines" {
            "LLM inference engine"
        } else {
            "OpenAI compatible chat client"
        };
        let mut url = Url::parse("https://api.github.com/search/repositories")?;
        url.query_pairs_mut()
            .append_pair(
                "q",
                &format!(
                    "{} archived:false fork:false",
                    if q.is_empty() { default } else { q }
                ),
            )
            .append_pair("per_page", "30")
            .append_pair("page", &page.to_string());
        url.to_string()
    };
    let data: Value = serde_json::from_str(&net::get(&endpoint)?)?;
    let items = data["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(&data));
    Ok(items.iter().filter_map(|row|{
        let repo=row["full_name"].as_str()?;
        if !catalog::valid_repo(repo){return None}
        Some(json!({"repo":repo,"name":row["name"],"description":row["description"].as_str().unwrap_or("").chars().take(240).collect::<String>(),"origin":"GitHub","stars":row["stargazers_count"],"archived":row["archived"]}))
    }).collect())
}
pub fn packages(section: &str, id: &str) -> Result<Vec<Asset>> {
    match section {
        "engines" => engine::artifacts(id),
        "clients" => Ok(clients::artifacts(id)),
        _ => bail!("Нет такого раздела"),
    }
}

pub fn export(section: &str, id: &str, progress: &Progress) -> Result<Value> {
    let files = packages(section, id)?;
    ensure!(!files.is_empty(), "Отдельных пакетов нет");
    net::safe_name(id)?;
    let Some(base) = rfd::FileDialog::new()
        .set_title(if cfg!(target_os = "macos") {
            "macOS · LLM Installer"
        } else {
            "Сохранить дистрибутивы для Windows x64"
        })
        .pick_folder()
    else {
        return Ok(Value::Null);
    };
    let _guard = crate::library::operation()?;
    let folder = base.join(format!("LLM-{id}"));
    ensure!(!folder.is_symlink(), "Выбери обычную папку");
    fs_create(&folder)?;
    for item in &files {
        ensure!(
            item.sha256.len() == 64 && item.url.starts_with("https://"),
            "Не удалось подтвердить источник"
        );
        net::download(item, &folder, progress)?;
    }
    write(&folder.join("packages.json"), &files)?;
    Ok(json!({"path":folder}))
}
fn fs_create(folder: &std::path::Path) -> Result<()> {
    std::fs::create_dir_all(folder).context("Не удалось создать папку для дистрибутивов")
}
