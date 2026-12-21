#[cfg(windows)]
mod expanded;
#[cfg(windows)]
pub use expanded::{artifacts, supports_mtp};
#[cfg(windows)]
pub mod bridge;
#[cfg(windows)]
pub mod images;
#[cfg(windows)]
pub mod router;
mod process;
#[cfg(windows)]
mod releases;
#[cfg(target_os = "macos")]
#[path = "engine/mac.rs"]
mod releases;
use crate::{net, types::*};
use anyhow::{Context, Result, bail, ensure};
use process::{Server, write_atomic};
#[cfg(target_os = "macos")]
pub use releases::{artifacts, supports_mtp};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
pub const BASE: &str = "http://127.0.0.1:18084";
const API_PORT: u16 = 18084;
pub fn timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
pub fn options(hw: &Hardware) -> Vec<OptionInfo> {
    releases::available(hw)
}

// Only rank profiles that have passed the model and hardware checks.
pub fn recommend<'a>(hw: &Hardware, profiles: &'a [serde_json::Value]) -> Option<&'a str> {
    #[cfg(windows)]
    let (cuda, vulkan) = {
        let system = std::env::var_os("SystemRoot").map(|root| Path::new(&root).join("System32"));
        let present = |name| system.as_ref().is_some_and(|p| p.join(name).is_file());
        (present("nvcuda.dll"), present("vulkan-1.dll"))
    };
    #[cfg(not(windows))]
    let (cuda, vulkan) = (false, false);
    let available = profiles
        .iter()
        .filter(|e| e["blocked"] == "")
        .filter_map(|e| e["id"].as_str());
    pick_engine(hw, cuda, vulkan, available)
}

fn pick_engine<'a>(
    hw: &Hardware,
    cuda: bool,
    vulkan: bool,
    available: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    let gpu = hw.gpu.to_ascii_uppercase();
    let discrete = hw.vram >= 4 * 1024 * 1024 * 1024
        && (gpu.contains("NVIDIA") || gpu.contains("RADEON RX") || gpu.contains("ARC"));
    available.min_by_key(|id| match *id {
        "llama-metal" => 0,
        "llama-cuda" if discrete && cuda && gpu.contains("NVIDIA") => 1,
        "llama-vulkan" | "sd-vulkan" if discrete && vulkan => 2,
        "llama-cpu" | "sd-cpu" | "whisper" => 3,
        _ => 4,
    })
}

#[cfg(test)]
mod auto_tests {
    use super::*;
    #[test]
    fn recommendations_respect_drivers_memory_and_format() {
        let mut hw = Hardware {
            gpu: "NVIDIA RTX 3060".into(),
            vram: 12 << 30,
            ..Hardware::default()
        };
        let profiles = ["llama-cpu", "llama-vulkan", "llama-cuda"];
        assert_eq!(
            pick_engine(&hw, true, true, profiles.into_iter()),
            Some("llama-cuda")
        );
        assert_eq!(
            pick_engine(&hw, false, true, profiles.into_iter()),
            Some("llama-vulkan")
        );
        assert_eq!(
            pick_engine(&hw, false, false, profiles.into_iter()),
            Some("llama-cpu")
        );
        hw.gpu = "AMD Radeon RX 6600".into();
        assert_eq!(
            pick_engine(&hw, true, true, profiles.into_iter()),
            Some("llama-vulkan")
        );
        assert_eq!(
            pick_engine(&hw, false, true, ["sd-cpu", "sd-vulkan"].into_iter()),
            Some("sd-vulkan")
        );
        hw.gpu = "AMD Radeon Vega 11".into();
        hw.vram = 2 << 30;
        assert_eq!(
            pick_engine(&hw, false, true, profiles.into_iter()),
            Some("llama-cpu")
        );
        assert_eq!(
            pick_engine(&hw, false, false, ["llama-cpu", "llama-metal"].into_iter()),
            Some("llama-metal")
        );
        assert_eq!(
            recommend(
                &hw,
                &[
                    serde_json::json!({"id":"llama-cpu","blocked":"format"}),
                    serde_json::json!({"id":"strata","blocked":""})
                ]
            ),
            Some("strata")
        );
        assert_eq!(recommend(&hw, &[]), None);
    }
}
#[cfg(windows)]
fn gpu_restriction(id: &str, hw: &Hardware) -> String {
    let limit = expanded::hardware_limit(id, hw);
    if !limit.is_empty() {
        return limit;
    }
    let gpu = hw.gpu.to_ascii_uppercase();
    let nv = gpu.contains("NVIDIA");
    let amd = gpu.contains("RADEON")
        && ["RX 6", "RX 7", "RX 9", "R9700"]
            .iter()
            .any(|key| gpu.contains(key));
    match id {
        "llama-cuda" if !nv => "Требуется видеокарта NVIDIA с CUDA",
        "llama-vulkan" | "sd-vulkan" if gpu.is_empty() => "Графический адаптер не найден",
        "strata" if hw.vram < 7 * 1024 * 1024 * 1024 || !(nv || amd || gpu.contains("ARC")) => {
            "Для этого профиля нужна совместимая дискретная карта с 8 ГБ памяти или больше"
        }
        "polystrata" if hw.vram < 7 * 1024 * 1024 * 1024 || !(nv && gpu.contains("RTX") || amd) => {
            "Для этого профиля нужны NVIDIA RTX или AMD с HIP, от 8 ГБ видеопамяти"
        }
        _ => "",
    }
    .into()
}
pub fn blocked(id: &str, m: &Model, hw: &Hardware) -> String {
    let mismatch = format_limit(id, m);
    if !mismatch.is_empty() {
        return mismatch;
    }
    #[cfg(windows)]
    {
        gpu_restriction(id, hw)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = hw;
        String::new()
    }
}
#[cfg(target_os = "macos")]
pub use releases::format_limit;
#[cfg(windows)]
pub fn format_limit(id: &str, m: &Model) -> String {
    let Some(spec) = releases::find(id) else {
        return "Неизвестный движок".into();
    };
    if !spec.kinds.contains(&m.kind.as_str()) {
        return "Другой тип модели".into();
    }

    let Some(file) = m.files.first() else {
        return "Нет весов".into();
    };
    let name = file.name.to_lowercase();
    if id == "whisper" {
        return if name.ends_with(".bin") && (name.starts_with("ggml-") || name.contains("whisper"))
        {
            ""
        } else {
            "Нужны веса Whisper в формате GGML .bin"
        }
        .into();
    }
    if id.starts_with("sd-") {
        if crate::catalog::z_image_parts(m).is_some() {
            return String::new();
        }
        let family = format!("{} {} {name}", m.name, m.repo)
            .to_ascii_lowercase()
            .replace('_', "-");
        if family.contains("z-image") {
            return "Для Z-Image-Turbo нужен комплект из генератора, Qwen3 4B и VAE (ae.safetensors)".into();
        }
        let full_gguf =
            name.starts_with("stable-diffusion-v1-5-pruned-emaonly-") && name.ends_with(".gguf");
        return if (full_gguf || name.ends_with(".safetensors"))
            && m.files.len() == 1
            && !["flux", "unet", "diffusion_pytorch", "qwen-image", "z-image"]
                .iter()
                .any(|x| name.contains(x) || m.repo.to_lowercase().contains(x))
        {
            ""
        } else {
            "Нужен полный чекпойнт Stable Diffusion с декодером и энкодером"
        }
        .into();
    }
    let limit = expanded::model_limit(id, m, &name);
    if !limit.is_empty() || id == "basalt" {
        return limit;
    }
    if id == "strata" || id == "polystrata" {
        if !name.ends_with(".gguf") && !(id == "strata" && name.ends_with(".strata")) {
            return if id == "strata" {
                "Нужен файл GGUF или Strata"
            } else {
                "Нужен файл GGUF"
            }
            .into();
        }
        let tag = format!("{} {} {name}", m.repo, m.name)
            .to_ascii_lowercase()
            .replace(['.', '-', '_', ' '], "");
        let matches = |keys: &[&str]| keys.iter().any(|k| tag.contains(k));
        let common = (tag.contains("qwen4") && tag.contains("35b"))
            || matches(&["inkling2mini", "ornith15", "qwen3635b", "qwen38flashnext"]);
        if id == "strata"
            && !(common || matches(&["nemochonk", "mistral5nano", "hy4flash", "ling32air"]))
        {
            return "Профиль Strata не распознал семейство этой сборки. Проверь список моделей движка.".into();
        }
        if id == "polystrata"
            && !(common
                || matches(&[
                    "gemma426b",
                    "glm53flash",
                    "deepseekv4flash",
                    "lfm2524b",
                    "flint40b",
                    "clover35b",
                    "tielcoder",
                    "kolibri1",
                ]))
        {
            return "Семейство этой сборки не поддерживается профилем PolyStrata".into();
        }
        return String::new();
    }
    if !name.ends_with(".gguf") {
        return "Для запуска потребуется файл GGUF".into();
    }
    String::new()
}
pub fn verify(l: &Launch) -> Result<()> {
    let reason = blocked(&l.engine, &l.selected.model, &l.hardware);
    ensure!(reason.is_empty(), "{reason}");
    ensure!(
        (2048..=524288).contains(&l.context),
        "Контекст выходит за пределы профиля"
    );
    if l.engine.ends_with("strata") {
        ensure!(l.context >= 8192, "Для Strata выбери от 8K");
    }
    ensure!(
        !l.mtp || l.selected.model.mtp && supports_mtp(&l.engine),
        "MTP не подтверждён для этой сборки"
    );
    Ok(())
}
pub fn active() -> Option<Launch> {
    Server::current()?.launch
}
pub fn stop(progress: &Progress) -> Result<()> {
    let Some(record) = Server::current() else {
        ensure!(
            !process::listening(),
            "Порт 18084 занят другим приложением. Закрой его вручную."
        );
        return Ok(());
    };
    progress("Остановка сервера", 0, 0);
    if record
        .path
        .file_name()
        .is_some_and(|x| x.eq_ignore_ascii_case("llama-server.exe") || x == "llama-server")
        && process::listening()
    {
        process::unload_llama()?;
    }
    record.terminate()?;
    let _ = fs::remove_file(process::server_file());
    Ok(())
}
fn llama(exe: &Path, l: &Launch) -> Result<Command> {
    let mut cmd = Command::new(exe);
    let ngl = match l.engine.as_str() {
        "llama-cpu" => "0",
        "llama-vulkan" if l.hardware.vram < 3 * 1024 * 1024 * 1024 => "2",
        _ => "auto",
    };
    cmd.args([
        "--host",
        "127.0.0.1",
        "--port",
        "18084",
        "--load-mode",
        "mmap",
        "--lazy-mode",
        "on",
        "--no-warmup",
        "-ngl",
        ngl,
        "-t",
        &l.hardware.cores.to_string(),
        "-tb",
        &l.hardware.threads.to_string(),
        "-b",
        "512",
        "-ub",
        "128",
        "-np",
        "1",
    ]);
    if l.selected.model.kind == "embedding" {
        cmd.args(["--embedding", "-m"]).arg(&l.selected.path).args([
            "--alias",
            &l.selected.server_id,
            "-c",
            &l.context.min(8192).to_string(),
        ]);
        return Ok(cmd);
    }
    let mut text = format!("[*]\nctx-size = {}\n", l.context);
    for item in &l.installed {
        let path = item.path.to_string_lossy();
        ensure!(
            !path.contains(['\n', '\r'])
                && item
                    .server_id
                    .bytes()
                    .all(|v| v.is_ascii_alphanumeric() || b"_-.".contains(&v)),
            "Проверь имя и путь к модели"
        );
        text.push_str(&format!("\n[{}]\nmodel = {path}\n", item.server_id));
        if item.model.name.to_lowercase().contains("qwen4") {
            text.push_str("flash-attn = on\ncache-type-k = q8_0\ncache-type-v = q8_0\n");
        }
        if l.mtp && item.model.mtp {
            text.push_str("spec-type = draft-mtp\nspec-draft-n-max = 1\n");
        }
        if let Some(mm) = item
            .model
            .files
            .iter()
            .find(|f| f.name.to_lowercase().contains("mmproj"))
        {
            net::safe_name(&mm.name)?;
            text.push_str(&format!(
                "mmproj = {}\n",
                item.path.with_file_name(&mm.name).display()
            ));
        }
    }
    let preset = crate::state_dir().join("llm-models.ini");
    write_atomic(&preset, text.as_bytes())?;
    cmd.args(["--jinja", "--reasoning", "off", "--models-preset"])
        .arg(&preset)
        .args(["--models-max", "1"]);
    Ok(cmd)
}
#[cfg(target_os = "macos")]
fn command(exe: &Path, l: &Launch, _progress: &Progress) -> Result<Command> {
    let mut cmd = llama(exe, l)?;
    cmd.current_dir(exe.parent().context("llama.cpp")?);
    Ok(cmd)
}
#[cfg(windows)]
fn command(exe: &Path, l: &Launch, progress: &Progress) -> Result<Command> {
    let mut cmd = Command::new(exe);
    let weights = &l.selected.path;
    let strata_input = if l.selected.model.files.len() > 1
        && weights
            .file_name()
            .is_some_and(|s| s.to_string_lossy().contains("-00001-of-"))
    {
        weights
            .parent()
            .context("Не найдена папка с частями модели")?
    } else {
        weights.as_path()
    };
    match l.engine.as_str() {
        "strata" => {
            let root = exe.parent().unwrap().parent().unwrap();
            cmd = Command::new(root.join("python/python.exe"));
            cmd.current_dir(root)
                .env("PYTHONUTF8", "1")
                .args([
                    "strata.py",
                    "launch",
                    "--yes",
                    "--no-tui",
                    "--access",
                    "local",
                    "--port",
                    "18084",
                    "--parallel",
                    "1",
                    "--model-path",
                ])
                .arg(strata_input);
        }
        "polystrata" => {
            // All variable arguments passed through cmd.exe are generated numbers or the
            // model path. Reject shell expansion in custom installation directories.
            ensure!(
                !weights
                    .to_string_lossy()
                    .contains(['%', '!', '^', '&', '|', '<', '>', '\r', '\n', '"']),
                "Выбери папку без специальных символов для PolyStrata"
            );
            cmd.current_dir(exe.parent().unwrap())
                .args([
                    "--yes",
                    "--no-browser",
                    "--host",
                    "127.0.0.1",
                    "--port",
                    "18084",
                    "--custom-gguf",
                ])
                .arg(strata_input);
        }
        "sd-cpu" | "sd-vulkan" => {
            cmd.args(["--listen-ip", "127.0.0.1", "--listen-port", "18084"]);
            if let Some(parts) = crate::catalog::z_image_parts(&l.selected.model) {
                let dir = weights.parent().context("Нет папки Z-Image-Turbo")?;
                for (flag, asset) in [
                    ("--diffusion-model", parts.diffusion),
                    ("--llm", parts.llm),
                    ("--vae", parts.vae),
                ] {
                    let file = dir.join(&asset.name);
                    ensure!(file.is_file(), "Не найден файл {}", asset.name);
                    cmd.arg(flag).arg(file);
                }
                let output = l.root.join("images");
                fs::create_dir_all(&output)?;
                cmd.current_dir(exe.parent().context("Нет папки движка")?)
                    .arg("--output-dir")
                    .arg(output)
                    .arg("--model-dir")
                    .arg(dir)
                    .args(["--width", "320", "--height", "320"])
                    .args(["--cfg-scale", "1.0", "--steps", "8", "--mmap", "--threads"])
                    .arg(l.hardware.cores.max(1).to_string());
            } else {
                cmd.arg("-m").arg(weights);
            }
            return Ok(cmd);
        }
        "whisper" => {
            cmd.args(["--host", "127.0.0.1", "--port", "18084", "-m"])
                .arg(weights);
            return Ok(cmd);
        }
        id if id.starts_with("llama-") => return llama(exe, l),
        _ => return expanded::cmd(exe, l, progress),
    }
    cmd.args([
        "--context",
        &l.context.to_string(),
        "--mtp",
        if l.mtp { "on" } else { "off" },
    ]);
    Ok(cmd)
}
fn ready(l: &mut Launch, progress: &Progress) -> Result<()> {
    let m = &l.selected.model;
    #[cfg(windows)]
    if let Some(parts) = crate::catalog::z_image_parts(m) {
        let options = process::get("/sdapi/v1/options", 15)?;
        let expected = Path::new(&parts.diffusion.name)
            .file_stem()
            .and_then(|s| s.to_str());
        ensure!(
            expected.is_some() && options["sd_model_checkpoint"].as_str() == expected,
            "Движок не подтвердил загрузку Z-Image-Turbo"
        );
        return Ok(());
    }
    if m.kind == "image" || m.kind == "audio" {
        return Ok(());
    }
    progress("Загрузка модели в память", 0, 0);
    if l.engine.starts_with("llama-") && m.kind == "text" {
        let status = process::get(&format!("/props?model={}", l.selected.server_id), 360)?;
        ensure!(
            status["model_alias"] == l.selected.server_id
                && status["model_path"].as_str().map(Path::new) == Some(l.selected.path.as_path()),
            "Не подтверждён путь загруженной модели"
        );
        ensure!(
            status["default_generation_settings"]["n_ctx"] == l.context,
            "Движок изменил размер контекста"
        );
    }
    let limit = Instant::now() + Duration::from_secs(if l.engine == "basalt" { 600 } else { 180 });
    let list = loop {
        net::cancelled()?;
        if l.engine == "basalt" && process::get("/health", 3).is_ok_and(|v| v["loaded"] == false) {
            ensure!(Instant::now() < limit, "Basalt не завершил загрузку");
        } else {
            match process::get("/v1/models", 8) {
                Ok(data) if data["data"][0]["id"].is_string() => break data,
                _ if Instant::now() >= limit || !process::listening() => {
                    bail!("Сервер не подтвердил готовность модели")
                }
                _ => {}
            }
        }
        thread::sleep(Duration::from_millis(450))
    };
    if l.engine.ends_with("strata")
        || l.engine.starts_with("qw-")
        || l.engine.starts_with("kobold-")
    {
        l.selected.server_id = list["data"][0]["id"]
            .as_str()
            .context("Сервер не вернул имя модели")?
            .to_owned();
        l.installed = vec![l.selected.clone()];
    } else {
        ensure!(
            list["data"]
                .as_array()
                .is_some_and(|a| a.iter().any(|m| m["id"] == l.selected.server_id)),
            "Сервер не подтвердил выбранную модель"
        )
    }
    Ok(())
}
pub fn start(l: &mut Launch, progress: &Progress) -> Result<String> {
    verify(l)?;
    ensure!(l.selected.path.is_file(), "Файл модели отсутствует");
    let url = format!("{BASE}/v1");
    if let Some(old) = active().filter(|old| {
        old.engine == l.engine
            && old.selected.path == l.selected.path
            && old.context == l.context
            && old.mtp == l.mtp
            && old
                .installed
                .iter()
                .map(|m| &m.path)
                .eq(l.installed.iter().map(|m| &m.path))
    }) {
        if process::listening() {
            l.selected.server_id = old.selected.server_id;
            ready(l, progress)?;
            return Ok(url);
        }
    }
    let exe = releases::prepare(&l.engine, progress)?;
    let dir = l.root.join("logs");
    fs::create_dir_all(&dir)?;
    let log_file = dir.join(format!("llm-{}.log", timestamp()));
    let log = fs::File::create(&log_file)?;
    let mut cmd = command(&exe, l, progress)?;
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .env_remove("HF_TOKEN");
    net::cancelled()?;
    stop(progress)?;
    ensure!(!process::listening(), "Порт 18084 занят");
    progress("Запуск локального сервера", 0, 0);
    let mut child = cmd.spawn().context("Не удалось запустить движок")?;
    let strata = l.engine.ends_with("strata");
    let mut run = || -> Result<()> {
        let until = Instant::now() + Duration::from_secs(if strata { 1500 } else { 240 });
        let pid = loop {
            net::cancelled()?;
            if process::listening() {
                let pid = process::listener_pid()?;
                if !strata {
                    #[cfg(target_os = "macos")]
                    ensure!(pid == child.id(), "Обнаружен другой процесс на порту 18084");
                    #[cfg(windows)]
                    ensure!(
                        pid == child.id()
                            || (l.engine == "basalt" || l.engine.starts_with("kobold-"))
                                && expanded::descendant(pid, child.id())?,
                        "Обнаружен другой процесс на порту 18084"
                    )
                }
                break pid;
            }
            if let Some(code) = child.try_wait()? {
                if !strata || !code.success() {
                    bail!("Движок завершился с кодом {code}")
                }
            }
            ensure!(Instant::now() < until, "Сервер не ответил вовремя");
            thread::sleep(Duration::from_millis(350));
        };
        let mut record = Server::capture(pid, l)?;
        if l.engine.starts_with("kobold-") {
            ensure!(record.path == exe, "Не подтверждён сервер KoboldCpp")
        }
        if strata {
            ensure!(
                record.path.file_name().is_some_and(|s| {
                    let v = s.to_string_lossy().to_lowercase();
                    v.contains("strata") || v.starts_with("python")
                }),
                "Не подтверждён процесс Strata"
            );
        }
        record.save()?;
        if let Err(e) = ready(l, progress) {
            let _ = record.terminate();
            let _ = fs::remove_file(process::server_file());
            return Err(e);
        }
        record.launch = Some(l.clone());
        record.save()?;
        Ok(())
    };
    if let Err(e) = run() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e).with_context(|| {
            format!(
                "Не удалось запустить модель. Журнал в {}",
                log_file.display()
            )
        });
    }
    #[cfg(target_os = "macos")]
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(url)
}
