//! Catalog entries contain data files only. Repository-provided commands,
//! templates and executable assets are deliberately outside the model format.
use crate::{
    net,
    types::{Asset, Model},
};
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use url::Url;

const GALLERY: &str =
    "https://raw.githubusercontent.com/mudler/LocalAI/master/gallery/models/index.yaml";
const HUB: &str = "https://huggingface.co";
const NEMOTRON_ULTRA: &str = "unsloth/NVIDIA-Nemotron-3-Ultra-550B-A55B-GGUF";
const GITHUB: &str = "https://api.github.com";
const QUERIES_PER_PAGE: usize = 4;
static SHARD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(.*)-(\d{5})-of-(\d{5})\.(gguf|safetensors)$").unwrap());
static BASALT_SPLIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(.*)-(0[12])\.basalt$").unwrap());
static QUANT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)(?:^|[^a-z0-9])((?:(?:UD|AD|HC)-)?(?:I?Q[0-9](?:_[0-9KMLSX]+|_NL)*|TQ[12]_0|BF16|FP?16|FP?32|FP8|INT[48]|[1-8]-?BIT|MXFP4|NVFP4|MXFP8))(?:$|[^a-z0-9])"
).unwrap()
});
static PARAMETERS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^a-z0-9])(\d+(?:\.\d+)?)([bm])(?:$|[^a-z0-9])").unwrap()
});
static ACTIVE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[^a-z0-9])a(\d+(?:\.\d+)?)b(?:$|[^a-z0-9])").unwrap());

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn digest(key: &str) -> String {
    format!("{:x}", Sha256::digest(key.as_bytes()))[..16].to_owned()
}

pub fn valid_repo(repo: &str) -> bool {
    let parts: Vec<_> = repo.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|part| {
            !part.is_empty()
                && *part != "."
                && *part != ".."
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        })
}

fn weight(name: &str) -> bool {
    if name.len() >= 240 || net::safe_name(name).is_err() {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".gguf")
        || lower.ends_with(".safetensors")
        || lower.ends_with(".onnx")
        || lower.ends_with(".ggml")
        || lower.ends_with(".strata")
        || lower.ends_with(".basalt")
        || (lower.ends_with(".bin")
            && (lower.starts_with("ggml-") || lower.starts_with("whisper-")))
}

fn companion(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".strata")
        && ["-vision", "-mtp.", "-mtp-", "-draft", "-dspark"]
            .iter()
            .any(|k| lower.contains(k))
    {
        return true;
    }
    [
        "mmproj",
        "imatrix",
        "lora",
        "adapter_model",
        "projector",
        "vision_encoder",
        "text_encoder",
        "token_embd",
        "tokenizer",
        "mtp-",
        "dflash-",
        "draft-",
        "clip_l.",
        "clip_g.",
        "t5xxl",
        "vae.",
        "ae.",
        "vocab",
        "ggml-vocab",
    ]
    .iter()
    .any(|key| lower.contains(key))
}

fn quant(name: &str) -> String {
    QUANT
        .captures(name)
        .map(|m| m[1].to_ascii_uppercase())
        .unwrap_or_default()
}

// Gallery bundles can list the text encoder first. Preserve the order and local
// filenames since both are part of the installed version's signature.
pub struct ZImageParts<'a> {
    pub diffusion: &'a Asset,
    pub llm: &'a Asset,
    pub vae: &'a Asset,
}

pub fn z_image_parts(m: &Model) -> Option<ZImageParts<'_>> {
    if m.kind != "image" || m.files.len() != 3 {
        return None;
    }
    let (mut diffusion, mut llm, mut vae) = (None, None, None);
    for f in &m.files {
        net::safe_name(&f.name).ok()?;
        let name = f.name.to_ascii_lowercase().replace('_', "-");
        if name.starts_with("z-image-turbo")
            && (name.ends_with(".gguf") || name.ends_with(".safetensors"))
            && !name.contains("lora")
            && !name.contains("control")
            && !SHARD.is_match(&name)
        {
            diffusion = Some(f);
        } else if name.starts_with("qwen3-4b")
            && (name.ends_with(".gguf") || name.ends_with(".safetensors"))
            && !SHARD.is_match(&name)
        {
            llm = Some(f);
        } else if matches!(name.as_str(), "ae.safetensors" | "flux-ae.safetensors") {
            vae = Some(f);
        }
    }
    Some(ZImageParts {
        diffusion: diffusion?,
        llm: llm?,
        vae: vae?,
    })
}

pub fn primary_index(m: &Model) -> usize {
    z_image_parts(m)
        .and_then(|parts| {
            m.files
                .iter()
                .position(|f| std::ptr::eq(f, parts.diffusion))
        })
        .unwrap_or(0)
}

pub fn fix_image_metadata(m: &mut Model) {
    let Some(parts) = z_image_parts(m) else {
        return;
    };
    let Some((repo, rev, path)) = source_path(&parts.diffusion.url, "huggingface") else {
        return;
    };
    // The LocalAI recipe saves the upstream Q4_K file under a Q4_0 alias.
    let q = quant(path.rsplit('/').next().unwrap_or(""));
    if !q.is_empty() {
        m.quant = q;
    }
    m.params_b = 6.0;
    if m.repo != repo {
        m.url = format!("{HUB}/{repo}");
        m.repo = repo;
        m.revision = rev;
        m.published.clear();
        m.modified.clear();
        m.file_date.clear();
    }
}

fn categorise(title: &str, tags: &[&str], asset: &str) -> (String, Vec<String>) {
    let text = format!("{} {} {}", title, tags.join(" "), asset).to_lowercase();
    let has = |hints: &[&str]| hints.iter().any(|s| text.contains(s));
    let (kind, primary) = if has(&[
        "text-to-video",
        "image-to-video",
        "video-generation",
        "wan-2.",
        "ltx-video",
        "wan2.",
    ]) {
        ("video", "Видео")
    } else if has(&["3d-generation", "3d_animation", "text-to-3d", "image-to-3d"]) {
        ("other", "3D")
    } else if has(&[
        "whisper",
        "automatic-speech-recognition",
        "transcription",
        "speech-recognition",
        "crispasr",
        "-asr",
        "speech-to-text",
    ]) {
        ("audio", "Распознавание речи")
    } else if has(&["text-to-speech", "tts", "kokoro", "piper-"]) {
        ("audio", "Синтез речи")
    } else if has(&[
        "text-to-audio",
        "audio-generation",
        "musicgen",
        "music-generation",
        "acestep",
        "sound-generation",
    ]) {
        ("audio", "Музыка и звук")
    } else if has(&[
        "text-to-image",
        "image-generation",
        "image-to-image",
        "stable-diffusion",
        "sdxl",
        "flux.1",
        "flux1-",
        "flux.2",
        "z-image",
        "qwen-image",
    ]) {
        ("image", "Генерация изображений")
    } else if has(&[
        "embedding",
        "feature-extraction",
        "sentence-similarity",
        "rerank",
        "bge-",
        "nomic-embed",
        "e5-base",
    ]) {
        ("embedding", "Эмбеддинги")
    } else if has(&[
        "depth-estimation",
        "object-detection",
        "face-detect",
        "image-classification",
        "image-segmentation",
    ]) {
        ("other", "Зрение")
    } else if asset.to_lowercase().ends_with(".gguf")
        || has(&["text-generation", " chat", " llm", "instruct"])
    {
        ("text", "Чат")
    } else {
        ("other", "Другие")
    };
    let mut categories = vec![primary.to_owned()];
    for (name, hints) in [
        (
            "Программирование",
            &[
                "coder",
                "coding",
                "codegen",
                "code-",
                " code ",
                "starcoder",
                "devstral",
                "codeqwen",
            ][..],
        ),
        (
            "Без цензуры",
            &[
                "uncensored",
                "unfiltered",
                "abliterat",
                "heretic",
                "unrestricted",
            ],
        ),
        (
            "Рассуждения",
            &["reasoning", "thinking", "deepseek-r1", "qwq-"],
        ),
        (
            "Перевод",
            &["translation", "translate", "hy-mt", "translategemma"],
        ),
        (
            "Зрение",
            &[
                "vision",
                "image-text-to-text",
                "-vl-",
                "multimodal",
                "llava",
                "moondream",
            ],
        ),
        (
            "Инструменты",
            &[
                "tool-use",
                "tools",
                "tool-calling",
                "function-calling",
                "agentic",
                " agent ",
            ],
        ),
        (
            "Ролевые игры",
            &[
                "roleplay",
                "role-play",
                " role-playing",
                "-rp-",
                "creative-writing",
            ],
        ),
        ("Математика", &["math", "mathematics"]),
    ] {
        if name != primary && has(hints) {
            categories.push(name.to_owned());
        }
    }
    (kind.into(), categories)
}

fn derive_info(model: &mut Model, tags: &[&str]) {
    let main_file = &model.files[0].name;
    let title = format!("{} {}", model.name, model.repo);
    (model.kind, model.categories) = categorise(&title, tags, main_file);
    model.quant = quant(main_file);
    if main_file.to_ascii_lowercase().ends_with(".strata") {
        model.kind = "text".into();
        model.categories.retain(|s| s != "Другие");
        if !model.categories.iter().any(|v| v == "Чат") {
            model.categories.insert(0, "Чат".into());
        }
    }
    if main_file.to_ascii_lowercase().ends_with(".basalt") {
        model.kind = "text".into();
        model.categories.retain(|s| s != "Другие");
        if !model.categories.iter().any(|v| v == "Чат") {
            model.categories.insert(0, "Чат".into())
        }
        if BASALT_SPLIT.is_match(main_file)
            && title
                .to_ascii_lowercase()
                .contains("deepseek-v4.1-flash-1214")
            && model
                .repo
                .eq_ignore_ascii_case("jesdga/DeepSeek-V4.1-Flash-1214-Basalt")
        {
            model.quant = "MXFP4".into();
        }
        if title.to_lowercase().contains("qwen4") {
            model.mtp = true;
        }
        if let Some((_, tail)) = main_file.split_once("-STQ-")
            && let Some((bpw, _)) = tail.split_once("bpw")
            && let Ok(value) = bpw.parse::<f64>()
        {
            model.quant = format!("STQ {value}");
        }
    }
    if model.quant.is_empty() {
        model.quant = quant(&title);
    }
    if model.params_b == 0.0 {
        if let Some(matches) = PARAMETERS.captures(&title) {
            model.params_b = matches[1].parse().unwrap_or_default();
            if matches[2].eq_ignore_ascii_case("m") {
                model.params_b /= 1000.0;
            }
        }
    }
    if let Some(matches) = ACTIVE.captures(&title) {
        model.active_b = matches[1].parse().unwrap_or_default();
    }
    if model.files.iter().all(|file| file.size > 0) {
        model.size = model.files.iter().map(|file| file.size).sum();
    }
}

pub fn bundled() -> Vec<Model> {
    let manifest: Value =
        serde_json::from_str(include_str!("../assets/qwen4.json")).expect("bundled model manifest");
    let mut models = Vec::new();
    for entry in manifest["models"].as_array().expect("bundled models") {
        let repo = string(&entry["repo"]);
        let revision = string(&entry["revision"]);
        let mut model = Model {
            id: string(&entry["id"]).to_owned(),
            name: format!("Qwen4 35B-A3B · {}", string(&entry["label"])),
            repo: repo.into(),
            url: format!("{HUB}/{repo}"),
            source: "huggingface".into(),
            folder: string(&entry["folder"]).into(),
            published: string(&entry["createdAt"]).into(),
            modified: string(&entry["lastModified"]).into(),
            revision: revision.into(),
            file_date: entry["files"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| f["date"].as_str())
                .max()
                .unwrap_or("")
                .into(),
            params_b: 35.0,
            active_b: 3.0,
            gated: entry["gated"] == true,
            mtp: entry["mtp"] == true,
            description: "Гибридная модель MoE. На каждом шаге активны около 3 млрд параметров."
                .into(),
            ..Default::default()
        };
        for file in entry["files"].as_array().expect("bundled weights") {
            let name = string(&file["name"]);
            let path = file["remote"].as_str().unwrap_or(name);
            model.files.push(Asset {
                name: name.into(),
                size: file["size"].as_u64().unwrap_or_default(),
                sha256: string(&file["sha"]).into(),
                url: format!("{HUB}/{repo}/resolve/{revision}/{path}"),
            });
        }
        derive_info(&mut model, &["reasoning", "coding", "tools"]);
        models.push(model);
    }
    let seeds: Vec<Value> = serde_json::from_str(include_str!("../assets/catalog-seeds.json"))
        .expect("bundled catalog");
    for repo in seeds {
        models.extend(hub_models(&repo, ""));
    }
    let ultra = serde_json::from_str(include_str!("../assets/nemotron-ultra.json"))
        .expect("Nemotron Ultra manifest");
    let mut variants = hub_models(&ultra, "");
    variants.sort_by_key(|model| model.size);
    models.extend(variants);
    models
}

// Each split GGUF or SafeTensors series must install as a unit. Retain the
// original remote directory in the identity to distinguish alternate builds.
fn variants(
    repo: &str,
    source: &str,
    files: Vec<(String, Asset)>,
    tags: &[&str],
    path: &str,
) -> Vec<Model> {
    let mut groups: BTreeMap<String, Vec<Asset>> = BTreeMap::new();
    for (relative, file) in files {
        if !weight(&file.name) || companion(&file.name) || (file.size > 0 && file.size < 1024) {
            continue;
        }
        let key = SHARD.replace(&relative, "$1.$4").to_string();
        let key = BASALT_SPLIT.replace(&key, "$1.basalt").to_string();
        groups.entry(key).or_default().push(file);
    }
    let mut models = Vec::new();
    for (key, mut files) in groups {
        if !path.is_empty()
            && !key.starts_with(path)
            && !files.iter().any(|file| path.ends_with(&file.name))
        {
            continue;
        }
        files.sort_by(|a, b| a.name.cmp(&b.name));
        if !complete_series(&files) {
            continue;
        }
        let id = format!(
            "{}-{}",
            if source == "github" { "gh" } else { "hf" },
            digest(&format!("{repo}/{key}"))
        );
        let title = key
            .rsplit('/')
            .next()
            .unwrap_or(&key)
            .rsplit_once('.')
            .map(|v| v.0)
            .unwrap_or(&key);
        let name = if repo == "ggerganov/whisper.cpp" {
            format!("Whisper {}", title.trim_start_matches("ggml-"))
        } else if title.starts_with("v1-5-pruned") {
            "Stable Diffusion 1.5 · EMA".into()
        } else if ["model", "pytorch_model", "diffusion_pytorch_model"].contains(&title) {
            repo.split('/').next_back().unwrap_or(repo).to_owned()
        } else {
            title.into()
        };
        let name = if let Some((parent, _)) = key.rsplit_once('/') {
            if source == "github"
                || !title
                    .to_ascii_lowercase()
                    .contains(&parent.to_ascii_lowercase())
            {
                format!("{name} · {parent}")
            } else {
                name
            }
        } else {
            name
        };
        let mut model = Model {
            folder: id.clone(),
            id,
            source: source.into(),
            repo: repo.into(),
            name,
            files,
            url: format!(
                "{}/{repo}",
                if source == "github" {
                    "https://github.com"
                } else {
                    HUB
                }
            ),
            ..Default::default()
        };
        derive_info(&mut model, tags);
        if repo.eq_ignore_ascii_case(NEMOTRON_ULTRA) {
            model.params_b = 550.0;
            model.active_b = 55.0;
            if title.ends_with("-MXFP4_MOE") {
                model.quant = "MXFP4_MOE".into();
            }
            model.name = format!("NVIDIA Nemotron 3 Ultra 550B-A55B · {}", model.quant);
            for category in ["Программирование", "Рассуждения", "Инструменты"]
            {
                if !model.categories.iter().any(|c| c == category) {
                    model.categories.push(category.into());
                }
            }
        }
        if repo.eq_ignore_ascii_case("unsloth/Qwen4-35B-A3B-GGUF") {
            model.params_b = 35.0;
            model.active_b = 3.0;
            model
                .categories
                .extend(["Программирование".into(), "Рассуждения".into()]);
            model.mtp = true;
        }
        models.push(model);
    }
    models
}

fn complete_series(files: &[Asset]) -> bool {
    if files.is_empty() {
        return false;
    }
    if BASALT_SPLIT.is_match(&files[0].name) {
        return files.len() == 2
            && files[0].name.ends_with("-01.basalt")
            && files[1].name == files[0].name.replace("-01.basalt", "-02.basalt");
    }
    if SHARD.is_match(&files[0].name) {
        return files.iter().enumerate().all(|(index, file)| {
            SHARD.captures(&file.name).is_some_and(|c| {
                c[2].parse::<usize>() == Ok(index + 1) && c[3].parse::<usize>() == Ok(files.len())
            })
        });
    }
    files.len() == 1
}

fn tags(data: &Value) -> Vec<&str> {
    data["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .chain(data["pipeline_tag"].as_str())
        .collect()
}

fn is_gated(data: &Value) -> bool {
    data["gated"] == true || matches!(string(&data["gated"]), "manual" | "auto")
}

pub(crate) fn resolve_url(repo: &str, revision: &str, path: &str) -> Option<String> {
    if !valid_repo(repo)
        || path
            .split('/')
            .any(|p| p.is_empty() || p == ".." || p == ".")
    {
        return None;
    }
    let mut url = Url::parse(&format!("{HUB}/{repo}/resolve")).ok()?;
    url.path_segments_mut()
        .ok()?
        .push(revision)
        .extend(path.split('/'));
    Some(url.into())
}

fn hub_models(data: &Value, path: &str) -> Vec<Model> {
    let repo = string(&data["id"]);
    let revision = data["sha"].as_str().unwrap_or("main");
    if !valid_repo(repo) {
        return Vec::new();
    }
    let files = data["siblings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let relative = file["rfilename"].as_str()?;
            let name = relative.rsplit('/').next()?;
            // The individual UNet, VAE and encoder tensors of a Diffusers directory
            // are not standalone models. Single-file checkpoints are handled below.
            if !weight(name)
                || (relative.contains('/')
                    && name.ends_with(".safetensors")
                    && [
                        "unet/",
                        "transformer/",
                        "vae/",
                        "safety_checker/",
                        "text_encoder",
                        "controlnet/",
                    ]
                    .iter()
                    .any(|s| relative.starts_with(s)))
            {
                return None;
            }
            let url = resolve_url(repo, revision, relative)?;
            Some((
                relative.to_owned(),
                Asset {
                    name: name.into(),
                    url,
                    size: file["size"].as_u64().unwrap_or(0),
                    sha256: string(&file["lfs"]["sha256"]).into(),
                },
            ))
        })
        .collect();
    let mut models = variants(repo, "huggingface", files, &tags(data), path);
    for model in &mut models {
        model.gated = is_gated(data);
        model.published = string(&data["createdAt"]).into();
        model.modified = string(&data["lastModified"]).into();
        model.revision = revision.into();
        if let Some(files) = data["siblings"]
            .as_array()
            .filter(|a| a.first().is_some_and(|f| f["date"].is_string()))
        {
            model.file_date = files
                .iter()
                .filter(|f| {
                    model
                        .files
                        .iter()
                        .any(|a| a.name == string(&f["rfilename"]).rsplit('/').next().unwrap_or(""))
                })
                .filter_map(|f| f["date"].as_str())
                .max()
                .unwrap_or("")
                .into();
        }
        if model.params_b == 0.0 {
            model.params_b = data["gguf"]["total"].as_f64().unwrap_or_default() / 1e9;
        }
    }
    models
}

pub fn identify_local(path: &std::path::Path) -> Option<Model> {
    let name = path.file_name()?.to_str()?;
    if !weight(name) || companion(name) || !path.is_file() {
        return None;
    }
    let mut names = vec![name.to_owned()];
    if let Some(c) = BASALT_SPLIT.captures(name) {
        if &c[2] != "01" {
            return None;
        }
        names.push(format!("{}-02.basalt", &c[1]));
    }
    if let Some(matches) = SHARD.captures(name) {
        let total: usize = matches[3].parse().ok()?;
        if &matches[2] != "00001" || !(1..=500).contains(&total) {
            return None;
        }
        names = (1..=total)
            .map(|i| format!("{}-{i:05}-of-{total:05}.{}", &matches[1], &matches[4]))
            .collect();
    }
    let mut files = Vec::new();
    for member in names {
        let size = path.with_file_name(&member).metadata().ok()?.len();
        if size < 1024 {
            return None;
        }
        files.push(Asset {
            name: member,
            size,
            ..Default::default()
        });
    }
    let mut model = Model {
        id: format!("local-{}", digest(&path.to_string_lossy().to_lowercase())),
        name: SHARD
            .replace(name, "$1")
            .split_once(".gguf")
            .map(|v| v.0.to_owned())
            .unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            }),
        source: "local".into(),
        files,
        folder: path.parent()?.file_name()?.to_string_lossy().to_string(),
        ..Default::default()
    };
    derive_info(&mut model, &[]);
    Some(model)
}

fn gallery_file(file: &Value) -> Option<Asset> {
    let name = file["filename"].as_str()?.rsplit('/').next()?;
    if !weight(name) {
        return None;
    }
    let raw = file["uri"].as_str()?;
    let url = if let Some(value) = raw
        .strip_prefix("huggingface://")
        .or_else(|| raw.strip_prefix("hf://"))
    {
        let mut parts = value.splitn(3, '/');
        let repo = format!("{}/{}", parts.next()?, parts.next()?);
        resolve_url(&repo, "main", parts.next()?)?
    } else {
        let uri = Url::parse(raw).ok()?;
        if uri.scheme() != "https"
            || !matches!(
                uri.host_str()?,
                "github.com" | "raw.githubusercontent.com" | "huggingface.co"
            )
        {
            return None;
        }
        uri.to_string()
    };
    let sha256 = string(&file["sha256"]).to_owned();
    if !sha256.is_empty() && (sha256.len() != 64 || !sha256.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return None;
    }
    Some(Asset {
        name: name.into(),
        url,
        sha256,
        size: file["size"].as_u64().unwrap_or_default(),
    })
}

fn gallery_model(row: &Value) -> Option<Model> {
    let item = &row["model"];
    let mut seen = HashSet::new();
    let mut files: Vec<_> = item["files"]
        .as_array()?
        .iter()
        .filter_map(gallery_file)
        .filter(|f| seen.insert(f.name.to_lowercase()))
        .collect();
    // Keep an optional projector or decoder after the main weights. Some
    // gallery templates list the projector as their first file.
    let configured = string(&item["overrides"]["parameters"]["model"])
        .rsplit('/')
        .next()?;
    files.sort_by_key(|file| (companion(&file.name), file.name != configured));
    if files.is_empty() || companion(&files[0].name) {
        return None;
    }
    if let Some(m) = SHARD.captures(&files[0].name) {
        let prefix = format!("{}-", &m[1]);
        let mut parts: Vec<_> = files
            .iter()
            .filter(|f| f.name.starts_with(&prefix) && SHARD.is_match(&f.name))
            .cloned()
            .collect();
        parts.sort_by(|a, b| a.name.cmp(&b.name));
        if !complete_series(&parts) {
            return None;
        }
        files.retain(|f| !f.name.starts_with(&prefix) || !SHARD.is_match(&f.name));
        parts.append(&mut files);
        files = parts;
    }
    let primary = Url::parse(&files[0].url).ok()?;
    let repo = primary
        .path_segments()?
        .take(2)
        .collect::<Vec<_>>()
        .join("/");
    if !valid_repo(&repo) {
        return None;
    }
    let home = if primary.host_str() == Some("huggingface.co") {
        HUB
    } else {
        "https://github.com"
    };
    let name = row["name"].as_str()?;
    let id = format!("gallery-{}", digest(name));
    let mut model = Model {
        folder: id.clone(),
        id,
        source: "github".into(),
        url: format!("{home}/{repo}"),
        repo,
        name: name.to_owned(),
        files,
        description: string(&row["description"])
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(360)
            .collect(),
        size: string(&item["size"])
            .trim_end_matches('B')
            .parse()
            .unwrap_or_default(),
        ..Default::default()
    };
    derive_info(&mut model, &tags(row));
    fix_image_metadata(&mut model);
    Some(model)
}

static GALLERY_CACHE: Mutex<Option<(Instant, Vec<Model>)>> = Mutex::new(None);

fn gallery() -> Result<Vec<Model>> {
    let mut cache = GALLERY_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((updated, models)) = cache.as_ref()
        && updated.elapsed() < Duration::from_secs(900)
    {
        return Ok(models.clone());
    }
    let text = net::get(GALLERY)?;
    let rows: Vec<Value> =
        serde_yaml_ng::from_str(&text).context("Не удалось разобрать каталог LocalAI с GitHub")?;
    let mut models: Vec<_> = rows.iter().filter_map(gallery_model).collect();
    if let Ok(other) = gpt4all() {
        models.extend(other);
    }
    ensure!(
        !models.is_empty(),
        "В каталоге GitHub нет доступных файлов моделей"
    );
    *cache = Some((Instant::now(), models.clone()));
    Ok(models)
}

/// Handle owner/repo, a repository URL, or a full web URL to a file.
pub(crate) fn source_path(query: &str, source: &str) -> Option<(String, String, String)> {
    let value = query.trim().trim_end_matches('/');
    let mut revision = "main".to_owned();
    if valid_repo(value) {
        return Some((value.into(), revision, String::new()));
    }
    let url = Url::parse(value).ok()?;
    let host = url.host_str()?;
    if !(matches!(host, "huggingface.co" | "hf.co") && source == "huggingface"
        || host == "github.com" && source == "github")
    {
        return None;
    }
    let mut parts = url.path_segments()?;
    let repo = format!("{}/{}", parts.next()?, parts.next()?);
    if !valid_repo(&repo) {
        return None;
    }
    let mut path = String::new();
    match parts.next() {
        Some("blob" | "resolve" | "tree" | "raw") => {
            revision = parts.next()?.into();
            path = parts.collect::<Vec<_>>().join("/");
        }
        Some("releases") => {
            if matches!(parts.next(), Some("download" | "tag")) {
                revision = parts.next()?.into();
                path = parts.collect::<Vec<_>>().join("/");
            }
        }
        _ => {}
    }
    Some((repo, revision, path))
}

fn github_repo(repo: &str, revision: &str, path: &str, full: bool) -> Result<Vec<Model>> {
    ensure!(valid_repo(repo), "Проверь название репозитория GitHub");
    let root = format!("{GITHUB}/repos/{repo}");
    let mut results = Vec::new();
    let release_url = if revision != "main" && !revision.is_empty() {
        format!("{root}/releases/tags/{revision}")
    } else {
        format!("{root}/releases?per_page={}", if full { 30 } else { 3 })
    };
    let release_result = net::get(&release_url);
    if let Ok(body) = &release_result {
        let data: Value = serde_json::from_str(body)?;
        let releases = data
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_else(|| std::slice::from_ref(&data));
        for release in releases {
            let files = release["assets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|asset| {
                    let name = asset["name"].as_str()?;
                    let url = asset["browser_download_url"].as_str()?;
                    if !url.starts_with(&format!("https://github.com/{repo}/releases/download/")) {
                        return None;
                    }
                    let sha256 = string(&asset["digest"])
                        .strip_prefix("sha256:")
                        .unwrap_or("");
                    let key = format!("{}/{}", string(&release["tag_name"]), name);
                    Some((
                        key,
                        Asset {
                            name: name.into(),
                            url: url.into(),
                            size: asset["size"].as_u64()?,
                            sha256: sha256.into(),
                        },
                    ))
                })
                .collect();
            for mut m in variants(repo, "github", files, &[], path) {
                m.revision = string(&release["tag_name"]).into();
                m.file_date = release["assets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|a| m.files.iter().any(|f| f.name == string(&a["name"])))
                    .filter_map(|a| a["created_at"].as_str())
                    .max()
                    .unwrap_or_else(|| string(&release["published_at"]))
                    .into();
                results.push(m);
            }
        }
    }
    if full {
        let git_ref = if revision == "main" { "HEAD" } else { revision };
        let tree = || -> Result<(String, String)> {
            // A tree object ID cannot be used as a revision on raw.githubusercontent.com.
            let commit: Value =
                serde_json::from_str(&net::get(&format!("{root}/commits/{git_ref}"))?)?;
            let sha = string(&commit["sha"]);
            ensure!(
                sha.len() == 40 && sha.bytes().all(|c| c.is_ascii_hexdigit()),
                "Не удалось получить версию GitHub"
            );
            Ok((
                sha.into(),
                net::get(&format!("{root}/git/trees/{sha}?recursive=1"))?,
            ))
        };
        match tree() {
            Ok((sha, body)) => {
                let data: Value = serde_json::from_str(&body)?;
                let sha = sha.as_str();
                let files = data["tree"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| {
                        let relative = entry["path"].as_str()?;
                        let name = relative.rsplit('/').next()?;
                        if entry["type"] != "blob" || !weight(name) {
                            return None;
                        }
                        let mut raw =
                            Url::parse(&format!("https://raw.githubusercontent.com/{repo}/{sha}"))
                                .ok()?;
                        raw.path_segments_mut().ok()?.extend(relative.split('/'));
                        Some((
                            relative.into(),
                            Asset {
                                name: name.into(),
                                url: raw.into(),
                                size: entry["size"].as_u64()?,
                                ..Default::default()
                            },
                        ))
                    })
                    .collect();
                for mut m in variants(repo, "github", files, &[], path) {
                    m.revision = sha.into();
                    results.push(m);
                }
            }
            Err(error) if results.is_empty() => return Err(error),
            _ => {}
        }
    } else {
        release_result?;
    }
    Ok(results)
}

fn search_github(query: &str, page: u32, category: &str) -> Result<Vec<Model>> {
    if let Some((repo, revision, path)) = source_path(query, "github") {
        return if page == 1 {
            github_repo(&repo, &revision, &path, true)
        } else {
            Ok(vec![])
        };
    }
    let mut results = Vec::new();
    if page == 1 {
        let needle = query.to_lowercase();
        match gallery() {
            Ok(items) => {
                results = items
                    .into_iter()
                    .filter(|m| {
                        if needle.is_empty() {
                            return true;
                        }
                        let searchable = format!(
                            "{} {} {} {} {}",
                            m.name,
                            m.repo,
                            m.quant,
                            m.description,
                            m.categories.join(" ")
                        )
                        .to_lowercase();
                        needle
                            .split_whitespace()
                            .all(|part| searchable.contains(part))
                    })
                    .collect()
            }
            Err(error) if query.is_empty() => return Err(error),
            _ => {}
        }
    }
    if query.is_empty() {
        return Ok(results);
    }
    let mut url = Url::parse(&format!("{GITHUB}/search/repositories"))?;
    let suffix = match category {
        "Генерация изображений" => "stable diffusion",
        "Распознавание речи" => "whisper",
        "Синтез речи" => "tts",
        _ if query.to_ascii_lowercase().contains("gguf") => "",
        _ => "GGUF",
    };
    url.query_pairs_mut()
        .append_pair("q", &format!("{query} {suffix}"))
        .append_pair("per_page", &QUERIES_PER_PAGE.to_string())
        .append_pair("page", &page.to_string());
    let body = match net::get(url.as_str()) {
        Ok(body) => body,
        Err(_) if !results.is_empty() => return Ok(results),
        Err(error) => return Err(error),
    };
    let data: Value = serde_json::from_str(&body)?;
    std::thread::scope(|scope| {
        let jobs: Vec<_> = data["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry["full_name"].as_str())
            .take(QUERIES_PER_PAGE)
            .map(|repo| scope.spawn(move || github_repo(repo, "main", "", false)))
            .collect();
        for task in jobs {
            if let Ok(Ok(found)) = task.join() {
                results.extend(found);
            }
        }
    });
    Ok(results)
}

static PAGES: LazyLock<Mutex<HashMap<(String, u32), String>>> = LazyLock::new(Default::default);
fn search_hub(query: &str, page: u32, category: &str) -> Result<Vec<Model>> {
    if let Some((repo, revision, path)) = source_path(query, "huggingface") {
        if page > 1 {
            return Ok(vec![]);
        }
        let mut uri = Url::parse(&format!("{HUB}/api/models/{repo}/revision/"))?;
        uri.path_segments_mut()
            .unwrap()
            .pop_if_empty()
            .push(&revision);
        uri.set_query(Some("blobs=true"));
        let data = net::get(uri.as_str())?;
        let data: Value = serde_json::from_str(&data)?;
        let mut rows = hub_models(&data, &path);
        // Get the dates of the files in a repository with one batched request.
        let files: Vec<String> = data["siblings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| f["rfilename"].as_str())
            .filter(|f| weight(f.rsplit('/').next().unwrap_or("")))
            .map(str::to_owned)
            .collect();
        if !files.is_empty()
            && files.len() <= 500
            && let Ok(meta) = net::hub_paths(string(&data["id"]), string(&data["sha"]), &files)
            && let Some(entries) = meta.as_array()
        {
            let dates: HashMap<_, _> = entries
                .iter()
                .filter_map(|e| {
                    Some((
                        resolve_url(
                            string(&data["id"]),
                            string(&data["sha"]),
                            e["path"].as_str()?,
                        )?,
                        e["lastCommit"]["date"].as_str()?,
                    ))
                })
                .collect();
            for r in &mut rows {
                r.file_date = r
                    .files
                    .iter()
                    .filter_map(|f| dates.get(&f.url).copied())
                    .max()
                    .unwrap_or("")
                    .into();
            }
        }
        return Ok(rows);
    }
    let mut url = Url::parse(&format!("{HUB}/api/models"))?;
    let (filter, tag) = match category {
        "Генерация изображений" => ("text-to-image", ""),
        "Распознавание речи" => ("automatic-speech-recognition", "whisper"),
        "Синтез речи" => ("text-to-speech", ""),
        "Музыка и звук" => ("text-to-audio", ""),
        "Видео" => ("text-to-video", ""),
        "3D" => ("text-to-3d", ""),
        "Зрение" => ("image-text-to-text", ""),
        "Эмбеддинги" => ("feature-extraction", ""),
        "Без цензуры" => ("gguf", "uncensored"),
        "Программирование" => ("gguf", "coder"),
        "Ролевые игры" => ("gguf", "roleplay"),
        "Рассуждения" => ("gguf", "reasoning"),
        "Математика" => ("gguf", "math"),
        "Перевод" => ("gguf", "translate"),
        "Инструменты" => ("gguf", "tools"),
        _ => ("gguf", ""),
    };
    let q = if query.is_empty() { tag } else { query };
    if !(filter == "gguf" && !q.is_empty())
        && !matches!(category, "@popular" | "@basalt" | "@strata")
    {
        url.query_pairs_mut().append_pair("filter", filter);
    }
    url.query_pairs_mut()
        .append_pair(
            "search",
            match category {
                "@basalt" => "basalt",
                "@strata" => "strata",
                _ => q,
            },
        )
        .append_pair(
            "sort",
            if category == "@recent" {
                "createdAt"
            } else {
                "downloads"
            },
        )
        .append_pair("direction", "-1")
        .append_pair("limit", if category.is_empty() { "60" } else { "40" })
        .append_pair("full", "true");
    let key = url.to_string();
    let request = if page == 1 {
        key.clone()
    } else {
        let Some(next) = PAGES.lock().unwrap().get(&(key.clone(), page)).cloned() else {
            return Ok(vec![]);
        };
        next
    };
    let (text, next) = net::get_page(&request)?;
    if let Some(next) = next {
        PAGES.lock().unwrap().insert((key, page + 1), next);
    }
    let entries: Vec<Value> = serde_json::from_str(&text)?;
    Ok(entries
        .iter()
        .flat_map(|data| hub_models(data, ""))
        .collect())
}

pub fn search(source: &str, query: &str, page: u32, category: &str) -> Result<Vec<Model>> {
    let query = query.trim();
    ensure!(query.len() < 1024 && page >= 1, "Проверь поисковый запрос");
    let mut rows = match source {
        "github" => search_github(query, page, category)?,
        "huggingface" => search_hub(query, page, category)?,
        _ => bail!("Неизвестный каталог"),
    };
    let mut ids = HashSet::new();
    rows.retain(|m| ids.insert(m.id.clone()));
    Ok(rows)
}

pub fn resolve(m: &Model) -> Result<Model> {
    let mut model = m.clone();
    if m.source == "local" || m.files.iter().all(|f| f.size > 0 && !f.sha256.is_empty()) {
        return Ok(model);
    }
    let mut meta: HashMap<String, Value> = HashMap::new();
    for file in &mut model.files {
        if file.size > 0 && !file.sha256.is_empty() {
            continue;
        }
        let Some(full) = file.url.strip_prefix("https://huggingface.co/") else {
            continue;
        };
        let Some((repo, rest)) = full.split_once("/resolve/") else {
            continue;
        };
        let Some((rev, path)) = rest.split_once('/') else {
            continue;
        };
        if !valid_repo(repo) || rev.is_empty() {
            continue;
        }
        let uri = format!("{HUB}/api/models/{repo}/revision/{rev}?blobs=true");
        if !meta.contains_key(&uri) {
            let response: Value = serde_json::from_str(&net::get(&uri)?)?;
            model.gated |= is_gated(&response);
            meta.insert(uri.clone(), response);
        }
        let info = &meta[&uri];
        if model.repo.eq_ignore_ascii_case(repo) {
            model.published = string(&info["createdAt"]).into();
            model.modified = string(&info["lastModified"]).into();
            model.revision = string(&info["sha"]).into();
        }
        for f in info["siblings"].as_array().into_iter().flatten() {
            let name = string(&f["rfilename"]);
            if name != path && resolve_url(repo, rev, name).as_deref() != Some(&file.url) {
                continue;
            }
            file.size = f["size"].as_u64().unwrap_or(file.size);
            if file.sha256.is_empty() {
                file.sha256 = string(&f["lfs"]["sha256"]).into()
            }
            if let Some(sha) = info["sha"].as_str() {
                if let Some(url) = resolve_url(repo, sha, name) {
                    file.url = url
                }
            }
            break;
        }
    }
    if model.files.iter().all(|f| f.size > 0) {
        model.size = model.files.iter().map(|f| f.size).sum();
    }
    Ok(model)
}

pub fn backends() -> Result<Vec<Value>> {
    let raw = net::get(
        "https://raw.githubusercontent.com/mudler/LocalAI/master/gallery/backends/index.yaml",
    )?;
    let data: Vec<Value> = serde_yaml_ng::from_str(&raw)?;
    let mut repos = BTreeMap::new();
    for row in data {
        if row["channel"] != "latest" {
            continue;
        }
        let Some(repo) = row["urls"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|s| s.strip_prefix("https://github.com/"))
            .map(|s| s.split('/').take(2).collect::<Vec<_>>().join("/"))
            .find(|s| valid_repo(s))
        else {
            continue;
        };
        if [
            "ggml-org/llama.cpp",
            "ggerganov/llama.cpp",
            "ggml-org/whisper.cpp",
            "Niko1221/Strata",
            "simplexai-labs/PolyStrata",
            "leejet/stable-diffusion.cpp",
        ]
        .contains(&repo.as_str())
        {
            continue;
        }
        let name = string(&row["name"]);
        if name.is_empty() {
            continue;
        }
        let description = string(&row["description"])
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        repos.entry(repo.clone()).or_insert_with(||serde_json::json!({"repo":repo,"name":name,"description":description.chars().take(185).collect::<String>()}));
    }
    ensure!(
        !repos.is_empty(),
        "Не удалось прочитать список движков LocalAI"
    );
    Ok(repos.into_values().collect())
}

// Search repositories separately so an unindexed model or a project with
// hundreds of weight variants does not crowd the other repositories out.
pub fn repositories(source: &str, q: &str, format: &str, sort: &str, page: u32) -> Result<Value> {
    use serde_json::json;
    ensure!(
        q.len() <= 256 && (1..=100000).contains(&page),
        "Проверь поисковый запрос"
    );
    let q = q.trim();
    let mut list = Vec::new();
    if source == "github" {
        ensure!(
            page <= 25,
            "GitHub отдаёт первые 1 000 совпадений. Уточни запрос."
        );
        let mut uri = Url::parse(&format!("{GITHUB}/search/repositories"))?;
        let words = match format {
            "gguf" => "gguf",
            "safetensors" => "safetensors",
            "onnx" => "onnx",
            "basalt" => "basalt",
            "strata" => "strata",
            _ if q.is_empty() => "topic:llm-models",
            _ => "",
        };
        let term = format!("{q} {words}").trim().to_owned();
        uri.query_pairs_mut()
            .append_pair("q", &term)
            .append_pair(
                "sort",
                if sort == "updated" {
                    "updated"
                } else {
                    "stars"
                },
            )
            .append_pair("order", "desc")
            .append_pair("page", &page.to_string())
            .append_pair("per_page", "40");
        let body: Value = serde_json::from_str(&net::get(uri.as_str())?)?;
        for entry in body["items"].as_array().into_iter().flatten() {
            let id = string(&entry["full_name"]);
            if !valid_repo(id) {
                continue;
            }
            list.push(json!({"repo":id,"created":entry["created_at"],"modified":entry["pushed_at"],"count":entry["stargazers_count"]}));
        }
        let count = body["total_count"].as_u64().unwrap_or_default();
        return Ok(json!({"items":list,"more":u64::from(page)*40<count.min(1000),"total":count}));
    }
    ensure!(source == "huggingface", "Неизвестный каталог");
    let mut uri = Url::parse(&format!("{HUB}/api/models"))?;
    if matches!(format, "gguf" | "safetensors" | "onnx") {
        uri.query_pairs_mut().append_pair("filter", format);
    }
    let mut text = q.to_owned();
    if let Some(author) = q.strip_prefix('@') {
        let (author, tail) = author.split_once(' ').unwrap_or((author, ""));
        uri.query_pairs_mut().append_pair("author", author);
        text = tail.into();
    }
    if matches!(format, "basalt" | "strata") && !text.to_ascii_lowercase().contains(format) {
        text = format!("{text} {format}").trim().to_owned();
    }
    uri.query_pairs_mut()
        .append_pair("search", &text)
        .append_pair(
            "sort",
            match sort {
                "created" => "createdAt",
                "updated" => "lastModified",
                _ => "downloads",
            },
        )
        .append_pair("direction", "-1")
        .append_pair("limit", "60")
        .append_pair("expand[]", "createdAt")
        .append_pair("expand[]", "lastModified")
        .append_pair("expand[]", "downloads");
    let key = uri.to_string();
    let request = if page == 1 {
        key.clone()
    } else {
        PAGES
            .lock()
            .unwrap()
            .get(&(key.clone(), page))
            .cloned()
            .context("Повтори поиск с первой страницы")?
    };
    let (body, next) = net::get_page(&request)?;
    let more = next.is_some();
    if let Some(next) = next {
        PAGES.lock().unwrap().insert((key, page + 1), next);
    }
    for entry in serde_json::from_str::<Vec<Value>>(&body)? {
        let repo = string(&entry["id"]);
        if valid_repo(repo) {
            list.push(json!({"repo":repo,"created":entry["createdAt"],"modified":entry["lastModified"],"count":entry["downloads"]}));
        }
    }
    Ok(json!({"items":list,"more":more}))
}

fn gpt4all() -> Result<Vec<Model>> {
    let url = "https://raw.githubusercontent.com/nomic-ai/gpt4all/main/gpt4all-chat/metadata/models3.json";
    let rows: Vec<Value> = serde_json::from_str(&net::get(url)?)?;
    let mut list = Vec::new();
    for row in rows {
        let name = string(&row["filename"]);
        let uri = string(&row["url"]);
        if !weight(name) || companion(name) || !name.to_ascii_lowercase().ends_with(".gguf") {
            continue;
        }
        let (repo, link) = if let Some((repo, _, path)) = source_path(uri, "huggingface")
            .filter(|(_, _, p)| !p.is_empty() && uri.starts_with("https://huggingface.co/"))
        {
            if !path.ends_with(name) {
                continue;
            }
            (repo.clone(), format!("{HUB}/{repo}"))
        } else if uri == format!("https://gpt4all.io/models/gguf/{name}") {
            (
                "nomic-ai/gpt4all".to_owned(),
                "https://github.com/nomic-ai/gpt4all/blob/main/gpt4all-chat/metadata/models3.json"
                    .to_owned(),
            )
        } else {
            continue;
        };
        let id = format!("gallery-{}", digest(&format!("gpt4all/{uri}")));
        let file = Asset {
            name: name.into(),
            url: uri.into(),
            size: string(&row["filesize"]).parse().unwrap_or_default(),
            ..Default::default()
        };
        let mut model = Model {
            folder: id.clone(),
            id,
            source: "github".into(),
            repo,
            url: link,
            name: format!("{} · GPT4All", string(&row["name"])),
            files: vec![file],
            ..Default::default()
        };
        derive_info(&mut model, &[]);
        list.push(model);
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basalt_parts_and_names() {
        let meta = serde_json::json!({"id":"test/weights","sha":"main","siblings":[
            {"rfilename":"x-01.basalt"},{"rfilename":"x-02.basalt"},
            {"rfilename":"y-02.basalt"},{"rfilename":"z-01.basalt"},
            {"rfilename":"v2/model-Q4_K_M.gguf"},{"rfilename":"model-Q4_K_M.gguf"},
            {"rfilename":"Inkling-2-Mini-Vision.strata"}]});
        let rows = hub_models(&meta, "");
        assert_eq!(rows.len(), 3);
        assert!(
            rows.iter()
                .any(|m| m.files.len() == 2 && m.files[0].name == "x-01.basalt")
        );
        assert!(rows.iter().any(|m| m.name.ends_with(" · v2")));
        assert!(rows.iter().any(|m| m.name == "model-Q4_K_M"));
    }
}
