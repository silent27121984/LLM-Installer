use crate::{mac, types::*};
use anyhow::{Result, ensure};
use std::path::PathBuf;
fn package() -> Asset {
    let (arch, size, sha) = if cfg!(target_arch = "aarch64") {
        (
            "arm64",
            17239529,
            "2a67bba7a36e5be7a5ce371c7b78e6825ea11fc65e5c6d660bc57e7b8e4a087c",
        )
    } else {
        (
            "x64",
            12819701,
            "4c7a54face5d5a35f72b16c0b99ecd2acc711cd92da7057f0969540b98c9cb04",
        )
    };
    let name = format!("llama-b13098-bin-macos-{arch}.tar.gz");
    Asset {
        url: format!("https://github.com/ggml-org/llama.cpp/releases/download/b13098/{name}"),
        name,
        size,
        sha256: sha.into(),
    }
}
fn available_id(id: &str) -> bool {
    id == "llama-cpu" || cfg!(target_arch = "aarch64") && id == "llama-metal"
}
pub fn supports_mtp(id: &str) -> bool {
    available_id(id)
}
pub fn artifacts(id: &str) -> Result<Vec<Asset>> {
    ensure!(available_id(id), "Неизвестный движок");
    Ok(vec![package()])
}
pub fn available(_hw: &Hardware) -> Vec<OptionInfo> {
    let installed = mac::installed(&package(), "llama-server").is_some();
    ["llama-metal", "llama-cpu"]
        .iter()
        .filter(|id| available_id(id))
        .map(|&id| {
            let metal = id == "llama-metal";
            OptionInfo {
                id: id.into(),
                repo: "ggml-org/llama.cpp".into(),
                name: if metal {
                    "llama.cpp · Metal"
                } else {
                    "llama.cpp · CPU"
                }
                .into(),
                description: if metal {
                    "Apple Silicon · Metal · GGUF · mmap"
                } else {
                    "CPU · GGUF · mmap"
                }
                .into(),
                installed,
                kinds: vec!["text".into(), "embedding".into()],
                ..Default::default()
            }
        })
        .collect()
}
pub fn format_limit(id: &str, m: &Model) -> String {
    if !available_id(id) {
        return "Неизвестный движок".into();
    }
    if !matches!(m.kind.as_str(), "text" | "embedding") {
        return "Другой тип модели".into();
    }
    if !m
        .files
        .first()
        .is_some_and(|f| f.name.to_ascii_lowercase().ends_with(".gguf"))
    {
        return "Для запуска потребуется файл GGUF".into();
    }
    String::new()
}
pub fn prepare(id: &str, progress: &Progress) -> Result<PathBuf> {
    ensure!(available_id(id), "Неизвестный движок");
    mac::prepare(&package(), "llama-server", progress)
}
