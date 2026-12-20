use super::{process::write_atomic, releases};
use crate::{net, types::*};
use anyhow::{Context, Result, bail, ensure};
use serde_json::json;
use std::{fs, os::windows::process::CommandExt, path::Path, process::Command};

pub(super) fn basalt_gpu(hw: &Hardware) -> String {
    let name = hw.gpu.to_ascii_uppercase();
    if !name.contains("NVIDIA") {
        return "Basalt для Windows x64 требует NVIDIA Blackwell (sm_120), CUDA 13 и cuBLAS".into();
    }
    static GPU_CAP: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    if let Some(cap) = GPU_CAP.get_or_init(|| {
        Command::new("nvidia-smi.exe")
            .args([
                "--query-gpu=compute_cap",
                "--format=csv,noheader",
                "-i",
                "0",
            ])
            .creation_flags(0x08000000)
            .output()
            .ok()
            .filter(|r| r.status.success())
            .map(|r| String::from_utf8_lossy(&r.stdout).to_string())
    }) {
        if cap.trim() == "12.0" {
            return String::new();
        }
        if cap.trim().parse::<f32>().is_ok() {
            return format!(
                "Нужна архитектура sm_120. У первого адаптера NVIDIA вычислительная возможность {}",
                cap.trim()
            );
        }
    }
    if name.contains("RTX 50") || name.contains("BLACKWELL") {
        String::new()
    } else {
        "Официальная сборка требует NVIDIA Blackwell (sm_120) и CUDA 13".into()
    }
}

pub fn supports_mtp(id: &str) -> bool {
    id.starts_with("llama-")
        || id.starts_with("qw-")
        || id.starts_with("kobold-")
        || id.starts_with("inferssd-")
        || matches!(id, "strata" | "polystrata" | "basalt")
}

pub(super) fn hardware_limit(id: &str, hw: &Hardware) -> String {
    if id == "basalt" {
        return basalt_gpu(hw);
    }
    if id.ends_with("-cuda") && !hw.gpu.to_ascii_uppercase().contains("NVIDIA") {
        return "Нужна NVIDIA с поддержкой CUDA".into();
    }
    if id.ends_with("-vulkan") && hw.gpu.is_empty() {
        return "Не обнаружен адаптер Vulkan".into();
    }
    if (id.starts_with("qw-") || id.starts_with("inferssd-")) && !is_x86_feature_detected!("avx2") {
        return "Процессору требуется AVX2".into();
    }
    String::new()
}

pub(super) fn model_limit(id: &str, m: &Model, name: &str) -> String {
    let tag = format!("{} {} {name}", m.repo, m.name).to_ascii_lowercase();
    let q4 = tag.contains("qwen4") || tag.contains("qwen-4");
    if id == "basalt" {
        if !name.ends_with(".basalt") {
            return "Для этой версии нужен файл .basalt. Найти его можно в каталоге по слову Basalt"
                .into();
        }
        return String::new();
    }
    if id.starts_with("qw-")
        && !(q4 || tag.contains("qwen3") || tag.contains("qwen-3") || tag.contains("inkling-2"))
    {
        return "Профиль для семейства Qwen3, Qwen4 и Inkling 2 в GGUF".into();
    }
    if id == "llamafile-cpu" && (q4 || tag.contains("qwen3.8")) {
        return "Эта версия Llamafile не поддерживает архитектуру модели".into();
    }
    if id.starts_with("inferssd-")
        && !(m.active_b > 0.0
            || q4
            || ["moe", "deepseek-v", "qwen3.8-flash", "inkling-2", "glm-5"]
                .iter()
                .any(|k| tag.contains(k)))
    {
        return "Профиль для MoE с подгрузкой экспертов с накопителя".into();
    }
    String::new()
}

pub(super) fn cmd(exe: &Path, l: &Launch, progress: &Progress) -> Result<Command> {
    let id = l.engine.as_str();
    let mut cmd = Command::new(exe);
    let ctx = l.context.to_string();
    let threads = l.hardware.cores.max(1).to_string();
    let item = &l.selected;
    let host = ["--host", "127.0.0.1", "--port", "18084"];
    cmd.current_dir(exe.parent().context("Нет папки движка")?);
    if id.starts_with("qw-") {
        cmd.args(host).arg("-m").arg(&item.path).args([
            "--n-ctx",
            &ctx,
            "--experts",
            if id == "qw-cpu" && item.model.size > l.hardware.available.saturating_sub(4 << 30) {
                "ssd"
            } else {
                "auto"
            },
            "--reasoning",
            "off",
        ]);
        if id == "qw-cpu" {
            cmd.arg("--cpu");
        }
        if id == "qw-vulkan" && l.hardware.vram < 3 * 1024 * 1024 * 1024 {
            cmd.args(["--vram-budget", "1.2"]);
        }
        if l.mtp {
            cmd.args(["--mtp", "--draft", "1"]);
        }
    } else if id.starts_with("inferssd-") {
        cmd.args(host).arg("-m").arg(&item.path).args([
            "--alias",
            &item.server_id,
            "--ctx-size",
            &ctx,
            "-np",
            "1",
            "--threads",
            &threads,
            "-tb",
            &l.hardware.threads.max(1).to_string(),
            "--jinja",
            "--reasoning",
            "off",
            "--no-warmup",
            "--defer-experts",
            "--ssd-host-headroom-mib",
            "4096",
        ]);
        if id == "inferssd-cpu" {
            cmd.args(["--device", "none", "-ngl", "0", "--ssd-vram-budget", "0"]);
        }
        if l.mtp {
            cmd.args(["--spec-type", "draft-mtp", "--spec-draft-n-max", "1"]);
        }
    } else if id.starts_with("kobold-") {
        cmd.args(host).arg("--model").arg(&item.path).args([
            "--skiplauncher",
            "--quiet",
            "--usemmap",
            "--jinja",
            "--jinjathink",
            "false",
            "--contextsize",
            &ctx,
            "--threads",
            &threads,
        ]);
        match id {
            "kobold-vulkan" => {
                cmd.arg("--usevulkan");
                if l.hardware.vram < 3 * 1024 * 1024 * 1024 {
                    cmd.args(["--gpulayers", "2"]);
                }
            }
            "kobold-cuda" => {
                cmd.arg("--usecuda");
            }
            _ => {
                cmd.arg("--usecpu");
            }
        }
        if l.mtp {
            cmd.arg("--usemtp");
        }
    } else if id == "llamafile-cpu" {
        cmd.args(host).arg("--model").arg(&item.path).args([
            "--server",
            "--gpu",
            "disable",
            "--no-warmup",
            "--n-gpu-layers",
            "0",
            "--jinja",
            "--ctx-size",
            &ctx,
            "--threads",
            &threads,
            "--alias",
            &item.server_id,
        ]);
    } else if id == "basalt" {
        let dir = exe
            .parent()
            .and_then(Path::parent)
            .context("Не найден корень Basalt")?;
        let root = crate::state_dir()
            .with_file_name("setup-runtime")
            .join("basalt");
        let uv = walkdir::WalkDir::new(&root)
            .max_depth(3)
            .into_iter()
            .flatten()
            .find(|f| f.file_name() == "uv.exe")
            .context("Не найден uv для установки Basalt")?
            .into_path();
        if !dir.join(".venv/Scripts/python.exe").is_file()
            || !dir.join(".installer-synced").is_file()
        {
            progress("Подготовка Python и зависимостей Basalt", 0, 0);
            let result = Command::new(uv)
                .current_dir(dir)
                .args(["sync", "--frozen", "--no-dev"])
                .creation_flags(0x08000000)
                .env_remove("HF_TOKEN")
                .output()?;
            ensure!(
                result.status.success(),
                "Не удалось настроить Basalt через uv sync. Проверь доступ к пакетам Python и наличие uv.lock"
            );
            fs::write(dir.join(".installer-synced"), "v0.10.0")?;
        }
        net::cancelled()?;
        let check = Command::new(exe)
            .current_dir(dir)
            .arg("doctor")
            .creation_flags(0x08000000)
            .output()?;
        if !check.status.success() {
            let log = crate::state_dir().join("basalt-doctor.log");
            fs::write(&log, [check.stdout, check.stderr].concat())?;
            bail!(
                "Basalt не прошёл диагностику. Проверь NVIDIA Blackwell, драйвер R580+ и cuBLAS 13. Подробности в {}",
                log.display()
            );
        }
        let config = dir.join("llm-installer-config.json");
        let mut entry = json!({"model":item.path,"alias":item.server_id,"gpu":0,"kv":if item.model.quant.starts_with("STQ"){"nvfp4"}else{"int8"},"max-context":l.context});
        if l.mtp {
            entry["drafter"] = json!("mtp");
        } else {
            entry["spec"] = json!(0);
        }
        let settings =
            json!({"version":2,"models":[entry],"server":{"host":"127.0.0.1","port":18084}});
        write_atomic(&config, &serde_json::to_vec_pretty(&settings)?)?;
        cmd.current_dir(dir)
            .args(["serve", "--config"])
            .arg(&config);
    } else {
        bail!("Неизвестный движок")
    }
    Ok(cmd)
}

pub fn artifacts(id: &str) -> Result<Vec<Asset>> {
    Ok(releases::packages(
        releases::find(id).context("Нет такой сборки")?,
    ))
}

pub(super) fn descendant(pid: u32, launcher: u32) -> Result<bool> {
    use std::collections::HashMap;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut tree = HashMap::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut e).is_ok() {
            loop {
                tree.insert(e.th32ProcessID, e.th32ParentProcessID);
                if Process32NextW(snapshot, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    let mut child = pid;
    for _ in 0..10 {
        if child == launcher {
            return Ok(true);
        }
        if let Some(parent) = tree.get(&child) {
            child = *parent
        } else {
            break;
        }
    }
    Ok(false)
}
