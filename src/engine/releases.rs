use crate::{
    net,
    types::{Asset, Hardware, OptionInfo, Progress},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

pub(super) struct Engine {
    pub id: &'static str,
    name: &'static str,
    repo: &'static str,
    description: &'static str,
    entry: &'static str,
    pub kinds: &'static [&'static str],
}

const LLAMA: &str = "ggml-org/llama.cpp";
const SD: &str = "leejet/stable-diffusion.cpp";
const ENGINES: &[Engine] = &[
    Engine {
        id: "llama-cpu",
        name: "llama.cpp · CPU",
        repo: LLAMA,
        description: "Процессор, подгрузка с SSD через mmap. Работает без видеокарты.",
        entry: "llama-server.exe",
        kinds: &["text", "embedding"],
    },
    Engine {
        id: "llama-vulkan",
        name: "llama.cpp · Vulkan",
        repo: LLAMA,
        description: "Совместимые видеокарты AMD, Intel и NVIDIA, включая встроенную графику.",
        entry: "llama-server.exe",
        kinds: &["text", "embedding"],
    },
    Engine {
        id: "llama-cuda",
        name: "llama.cpp · CUDA",
        repo: LLAMA,
        description: "Ускорение на NVIDIA с CUDA 12.4. Часть модели можно хранить в ОЗУ.",
        entry: "llama-server.exe",
        kinds: &["text", "embedding"],
    },
    Engine {
        id: "basalt",
        name: "Basalt",
        repo: "jesdga95/basalt",
        description: "Windows x64 · NVIDIA Blackwell (sm_120), CUDA 13. Пакеты .basalt, MTP и DFlash 2.",
        entry: "basalt.exe",
        kinds: &["text"],
    },
    Engine {
        id: "qw-cpu",
        name: "Questwend · CPU",
        repo: "kishida/questwend",
        description: "Qwen3 и Qwen4 в GGUF. Автоматический выбор между ОЗУ и SSD для экспертов.",
        entry: "qw-server.exe",
        kinds: &["text"],
    },
    Engine {
        id: "inferssd-cpu",
        name: "InferSSD · CPU",
        repo: "wici-ai/inferssd",
        description: "Потоковая загрузка экспертов MoE с SSD. В пакете Vulkan можно отключить GPU.",
        entry: "inferssd-server.exe",
        kinds: &["text"],
    },
    Engine {
        id: "kobold-cpu",
        name: "KoboldCpp · CPU",
        repo: "LostRuins/koboldcpp",
        description: "Локальный сервер GGUF, поддержка MTP и собственный интерфейс Kobold Lite.",
        entry: "koboldcpp-nocuda.exe",
        kinds: &["text"],
    },
    Engine {
        id: "qw-vulkan",
        name: "Questwend · Vulkan",
        repo: "kishida/questwend",
        description: "Qwen3 и Qwen4 в GGUF. Автоматический выбор между ОЗУ и SSD для экспертов.",
        entry: "qw-server.exe",
        kinds: &["text"],
    },
    Engine {
        id: "inferssd-vulkan",
        name: "InferSSD · Vulkan",
        repo: "wici-ai/inferssd",
        description: "Потоковая загрузка экспертов MoE с SSD. Видеопамять используется для кэша.",
        entry: "inferssd-server.exe",
        kinds: &["text"],
    },
    Engine {
        id: "kobold-vulkan",
        name: "KoboldCpp · Vulkan",
        repo: "LostRuins/koboldcpp",
        description: "Локальный сервер GGUF, поддержка MTP и собственный интерфейс Kobold Lite.",
        entry: "koboldcpp-nocuda.exe",
        kinds: &["text"],
    },
    Engine {
        id: "qw-cuda",
        name: "Questwend · CUDA",
        repo: "kishida/questwend",
        description: "Qwen3 и Qwen4 в GGUF. Автоматический выбор между ОЗУ и SSD для экспертов.",
        entry: "qw-server.exe",
        kinds: &["text"],
    },
    Engine {
        id: "inferssd-cuda",
        name: "InferSSD · CUDA",
        repo: "wici-ai/inferssd",
        description: "Потоковая загрузка экспертов MoE с SSD. Видеопамять используется для кэша.",
        entry: "inferssd-server.exe",
        kinds: &["text"],
    },
    Engine {
        id: "kobold-cuda",
        name: "KoboldCpp · CUDA",
        repo: "LostRuins/koboldcpp",
        description: "Локальный сервер GGUF, поддержка MTP и собственный интерфейс Kobold Lite.",
        entry: "koboldcpp.exe",
        kinds: &["text"],
    },
    Engine {
        id: "llamafile-cpu",
        name: "Llamafile · CPU",
        repo: "mozilla-ai/llamafile",
        description: "Компактный сервер Mozilla для ранних GGUF. Qwen4 требует более новой версии llama.cpp.",
        entry: "llamafile-0.10.7.exe",
        kinds: &["text"],
    },
    Engine {
        id: "strata",
        name: "Strata",
        repo: "Niko1221/Strata",
        description: "GGUF и .strata для Inkling 2 Mini, NemoChonk, Qwen4, Hy4 и других семейств.",
        entry: "strata.cmd",
        kinds: &["text"],
    },
    Engine {
        id: "polystrata",
        name: "PolyStrata",
        repo: "simplexai-labs/PolyStrata",
        description: "GGUF для Gemma 4 26B, GLM 5.3 Flash, DeepSeek V4 Flash, Qwen и других. Проверяет заголовки при старте.",
        entry: "START-HERE.bat",
        kinds: &["text"],
    },
    Engine {
        id: "sd-cpu",
        name: "stable-diffusion.cpp · CPU",
        repo: SD,
        description: "Генерация изображений на процессоре, локальный веб-интерфейс.",
        entry: "sd-server.exe",
        kinds: &["image"],
    },
    Engine {
        id: "sd-vulkan",
        name: "stable-diffusion.cpp · Vulkan",
        repo: SD,
        description: "Генерация изображений на видеокарте с поддержкой Vulkan.",
        entry: "sd-server.exe",
        kinds: &["image"],
    },
    Engine {
        id: "whisper",
        name: "whisper.cpp",
        repo: "ggml-org/whisper.cpp",
        description: "Расшифровка аудио на процессоре через локальный веб-интерфейс.",
        entry: "whisper-server.exe",
        kinds: &["audio"],
    },
];

pub(super) fn find(id: &str) -> Option<&'static Engine> {
    ENGINES.iter().find(|spec| spec.id == id)
}

pub(super) fn available(hw: &Hardware) -> Vec<OptionInfo> {
    ENGINES
        .iter()
        .map(|spec| OptionInfo {
            id: spec.id.into(),
            name: spec.name.into(),
            repo: spec.repo.into(),
            description: spec.description.into(),
            blocked: super::gpu_restriction(spec.id, hw),
            kinds: spec.kinds.iter().map(|v| v.to_string()).collect(),
            installed: installed(spec).is_some(),
        })
        .collect()
}

fn runtime_dir() -> PathBuf {
    crate::state_dir()
        .parent()
        .expect("setup-state")
        .join("setup-runtime")
}

fn locate(folder: &Path, spec: &Engine) -> Option<PathBuf> {
    WalkDir::new(folder)
        .max_depth(4)
        .into_iter()
        .filter_map(Result::ok)
        .find(|f| f.file_type().is_file() && f.file_name().eq_ignore_ascii_case(spec.entry))
        .map(|f| f.into_path())
}

fn folder_id(id: &str) -> &str {
    match id {
        "inferssd-cpu" => "inferssd-vulkan",
        "kobold-vulkan" => "kobold-cpu",
        _ => id,
    }
}
fn installed(spec: &Engine) -> Option<PathBuf> {
    let runtime = runtime_dir();
    if let Some(exe) = locate(&runtime.join(folder_id(spec.id)), spec) {
        return Some(exe);
    }
    if let Some(family) = spec.id.strip_prefix("llama-") {
        // The PowerShell launcher installed its CPU and Vulkan bundles in these paths.
        let bundle = format!("llama-b13098-{family}");
        for dir in [runtime.as_path(), runtime.parent()?] {
            let exe = dir.join(&bundle).join(spec.entry);
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

// Keep the app's command-line contracts paired with known release binaries. All
// executable archives have a non-optional SHA-256, including GitHub source snapshots.
pub(super) fn packages(spec: &Engine) -> Vec<Asset> {
    let github = |version: &str, name: &str, size: u64, hash: &str| Asset {
        name: name.into(),
        size,
        url: format!(
            "https://github.com/{}/releases/download/{version}/{name}",
            spec.repo
        ),
        sha256: hash.into(),
    };
    match spec.id {
        "llama-cpu" => vec![github("b13098", "llama-b13098-bin-win-cpu-x64.zip", 25644888,
            "edb9bea2c1365f09508dbe6e1090e31c20ba4c3af64540494da4bef56b120283")],
        "llama-vulkan" => vec![github("b13098", "llama-b13098-bin-win-vulkan-x64.zip", 38725587,
            "5db8455b6047fc7a17524b5244c9e1f5a3855bfeff9e889a4c4b7eeb37ea4a95")],
        "llama-cuda" => vec![
            github("b13098", "llama-b13098-bin-win-cuda-12.4-x64.zip", 377014662,
                "40c89baee4527e60255b8d58d7ebe471c86ddbfac220e85d9ce7815ec3762c48"),
            github("b13098", "cudart-llama-bin-win-cuda-12.4-x64.zip", 391443627,
                "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6"),
        ],
        "basalt" => vec![Asset { name:"basalt-v0.10.0-windows-x64.zip".into(),url:"https://github.com/jesdga95/basalt/releases/download/v0.10.0/basalt-v0.10.0-windows-x64.zip".into(),size:98286673,sha256:"4b73a23ae413702caa71bf60c27fcbc089a5cdb1756b135b4dc9d1ab848a19b6".into()},Asset { name:"uv-0.14.0-windows-x64.zip".into(),url:"https://github.com/astral-sh/uv/releases/download/0.14.0/uv-x86_64-pc-windows-msvc.zip".into(),size:15809813,sha256:"4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f".into()}],
        "qw-cpu" => vec![Asset { name:"questwend-win-cpu-x64-b008.zip".into(),url:"https://github.com/kishida/questwend/releases/download/b008/questwend-win-cpu-x64-b008.zip".into(),size:1803187,sha256:"a5ab9145efc281b3ed1a1102b508de93745cd4f586986cdf622c48b0e29e60ba".into()}],
        "inferssd-cpu" => vec![Asset { name:"inferssd-261218.696-windows-x64-vulkan.zip".into(),url:"https://github.com/wici-ai/inferssd/releases/download/261218.696/inferssd-261218.696-windows-x64-vulkan.zip".into(),size:57869635,sha256:"e5e8aa8bdbe19ba5f943a04ae4f64ea3879b4d12ffa7a9458d72f23521d9aac3".into()}],
        "kobold-cpu" => vec![Asset { name:"koboldcpp-nocuda.exe".into(),url:"https://github.com/LostRuins/koboldcpp/releases/download/v1.126.2/koboldcpp-nocuda.exe".into(),size:91750726,sha256:"6943814a54ffdbf7b28d9097882cce866bbca237c35598ba91881932bf2234ac".into()}],
        "qw-vulkan" => vec![Asset { name:"questwend-win-vulkan-x64-b008.zip".into(),url:"https://github.com/kishida/questwend/releases/download/b008/questwend-win-vulkan-x64-b008.zip".into(),size:14860151,sha256:"8bc5782335d7b9646d3a9b1d84935c23dfad156dc82ecc852995d4bb4370af0d".into()}],
        "inferssd-vulkan" => vec![Asset { name:"inferssd-261218.696-windows-x64-vulkan.zip".into(),url:"https://github.com/wici-ai/inferssd/releases/download/261218.696/inferssd-261218.696-windows-x64-vulkan.zip".into(),size:57869635,sha256:"e5e8aa8bdbe19ba5f943a04ae4f64ea3879b4d12ffa7a9458d72f23521d9aac3".into()}],
        "kobold-vulkan" => vec![Asset { name:"koboldcpp-nocuda.exe".into(),url:"https://github.com/LostRuins/koboldcpp/releases/download/v1.126.2/koboldcpp-nocuda.exe".into(),size:91750726,sha256:"6943814a54ffdbf7b28d9097882cce866bbca237c35598ba91881932bf2234ac".into()}],
        "qw-cuda" => vec![Asset { name:"questwend-win-cuda-x64-b008.zip".into(),url:"https://github.com/kishida/questwend/releases/download/b008/questwend-win-cuda-x64-b008.zip".into(),size:122931345,sha256:"a52124ab54e9e2c8056ce269d6884f3c5ab698cafa567c60e10cb3fa832ba2c9".into()},Asset { name:"cudart-win-x64-cu12.9.2.zip".into(),url:"https://github.com/kishida/questwend/releases/download/b008/cudart-win-x64-cu12.9.2.zip".into(),size:549515579,sha256:"06a018248d84f6dc39123e4c3e6902564cf43900ed66e5461fed8cbd10eab6a1".into()}],
        "inferssd-cuda" => vec![Asset { name:"inferssd-261218.696-windows-x64-cuda.zip".into(),url:"https://github.com/wici-ai/inferssd/releases/download/261218.696/inferssd-261218.696-windows-x64-cuda.zip".into(),size:737753108,sha256:"3b4ac8f7c4045875bfa40e20c952600e61f10302ca91f780a0084cc53d19cb29".into()}],
        "kobold-cuda" => vec![Asset { name:"koboldcpp.exe".into(),url:"https://github.com/LostRuins/koboldcpp/releases/download/v1.126.2/koboldcpp.exe".into(),size:660626255,sha256:"2307290b5dd7d8a2c37975344627a10af892393c8dcf9a565ebe49b3e4406847".into()}],
        "llamafile-cpu" => vec![Asset { name:"llamafile-0.10.7.exe".into(),url:"https://github.com/mozilla-ai/llamafile/releases/download/0.10.7/llamafile-0.10.7-thin".into(),size:47128540,sha256:"ee84f603ad131458cb4c9be6c272286660ddff0b5dde09b19c132cd0f95a1e47".into()}],
        "strata" => vec![github("v0.2.35", "strata-control-0.1.85-windows-x86_64.zip", 63938706,
            "f31c7dc6de6d907797736df7f40160b2a53d430ef9b95dd7ed3a5656678fd1e0")],
        "polystrata" => vec![Asset {
            name: "PolyStrata-v0.2.20-poly.16.zip".into(),
            size: 65671775,
            url: "https://codeload.github.com/simplexai-labs/PolyStrata/zip/bb3381bda362cfac82dd15ae5ff791f95672f9ce".into(),
            sha256: "649df0881ff681ae3bcd8264b2832f535f152f995aae6e6193be1ecf35f9ae38".into(),
        }],
        "sd-cpu" => vec![github("master-1269-91cca69", "sd-master-91cca69-bin-win-cpu-x64.zip", 20698504,
            "928e465de687a8b67a71211b5bb9a0e40815a625fc960047bc24bbdd61ea318f")],
        "sd-vulkan" => vec![github("master-1269-91cca69", "sd-master-91cca69-bin-win-vulkan-x64.zip", 32772358,
            "81d41af13cab04640e16625d3be3f9c2e29e11a5318b7b04cabb5cdc4dc92f25")],
        "whisper" => vec![github("b5907", "whisper-bin-x64.zip", 9168428,
            "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b")],
        _ => unreachable!("engine in ENGINES"),
    }
}

pub(super) fn prepare(id: &str, progress: &Progress) -> Result<PathBuf> {
    let spec = find(id).context("Неизвестный движок")?;
    if let Some(exe) = installed(spec) {
        return Ok(exe);
    }
    let runtime = runtime_dir();
    let dir = runtime.join(folder_id(id));
    ensure!(
        !dir.exists(),
        "Неполная установка {} в {}. Переместите папку и повторите.",
        spec.name,
        dir.display()
    );
    let stage = runtime.join(format!(
        ".{}-{}-{}",
        id,
        std::process::id(),
        super::timestamp()
    ));
    let transfer = || -> Result<()> {
        for asset in packages(spec) {
            let zip = net::download(&asset, &runtime.join("downloads"), progress)?;
            progress(&format!("Распаковка {}", spec.name), 0, 0);
            fs::create_dir_all(&stage)?;
            if asset.name.ends_with(".zip") {
                net::unzip(&zip, &stage)?;
            } else if asset.name.ends_with(".exe") {
                fs::copy(&zip, stage.join(&asset.name))?;
            } else {
                bail!("Неизвестный формат дистрибутива")
            }
        }
        if locate(&stage, spec).is_none() {
            bail!("В архиве {} отсутствует {}", spec.name, spec.entry);
        }
        fs::rename(&stage, &dir)?;
        Ok(())
    };
    if let Err(error) = transfer() {
        let _ = fs::remove_dir_all(&stage);
        return Err(error).with_context(|| format!("Установка {}", spec.name));
    }
    locate(&dir, spec).context("Движок не найден после распаковки")
}
