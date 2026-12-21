//! Local Z-Image generation through the bundled sd-server. No browser or remote API.
use super::{Server, process, timestamp};
use crate::{catalog, library, types::Launch};
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{fs, io::Write, path::PathBuf, process::Command, sync::Mutex};

// Only the process running the current job may be interrupted. The normal
// operation lock prevents replacements while a generation request is active.
static JOB: Mutex<Option<Server>> = Mutex::new(None);

fn studio(server: &Server) -> Result<&Launch> {
    let l = server.launch.as_ref().context("Нажми «Старт»")?;
    ensure!(
        matches!(l.engine.as_str(), "sd-cpu" | "sd-vulkan") && l.selected.model.kind == "image",
        "Запусти модель для изображений"
    );
    Ok(l)
}

fn folder(l: &Launch) -> Result<PathBuf> {
    let path = l.root.join("images");
    fs::create_dir_all(&path)?;
    Ok(path)
}

pub fn open_folder() -> Result<Value> {
    let server = Server::current().context("Нажми «Старт»")?;
    Command::new(crate::OPEN)
        .arg(folder(studio(&server)?)?)
        .spawn()?;
    Ok(Value::Null)
}

pub fn interrupt() -> Result<Value> {
    let mut slot = JOB.lock().unwrap();
    if let Some(server) = slot.as_ref() {
        server.terminate()?;
        *slot = None;
    }
    Ok(Value::Null)
}

fn png_from_response(response: &[u8], side: u64) -> Result<(String, Vec<u8>)> {
    let value: Value = serde_json::from_slice(response)?;
    let b64 = value["images"][0]
        .as_str()
        .context("Движок не вернул изображение")?;
    let b64 = b64.strip_prefix("data:image/png;base64,").unwrap_or(b64);
    ensure!(b64.len() <= 16_000_000, "Слишком большой ответ движка");
    let png = STANDARD.decode(b64)?;
    let size = (side as u32).to_be_bytes();
    ensure!(
        png.len() > 32
            && png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
            && png[16..20] == size
            && png[20..24] == size
            && png.ends_with(b"IEND\xaeB\x60\x82"),
        "Некорректный PNG от движка"
    );
    Ok((b64.to_owned(), png))
}

pub fn generate(v: &Value) -> Result<Value> {
    let server = Server::current().context("Нажми «Старт»")?;
    let launch = studio(&server)?;
    ensure!(
        launch.selected.model.id == library::field(v, "model")
            && process::listener_pid()? == server.pid,
        "Модель сменилась. Нажми «Старт»"
    );
    let dir = folder(launch)?;
    let turbo = catalog::z_image_parts(&launch.selected.model).is_some();
    let prefix = if turbo { "Z-Image-Turbo" } else { "Image" };
    let prompt = library::field(v, "text").trim();
    let side = v["side"].as_u64().unwrap_or_default();
    let steps = v["steps"].as_u64().unwrap_or_default();
    ensure!(
        !prompt.is_empty() && prompt.chars().count() <= 1500,
        "Введи описание до 1500 символов"
    );
    ensure!(
        matches!(side, 256 | 320 | 512 | 768 | 1024) && matches!(steps, 4 | 8 | 20 | 30),
        "Проверь параметры изображения"
    );
    let req = json!({"prompt":prompt,"width":side,"height":side,"steps":steps,
        "cfg_scale":if turbo {1.0}else{7.0},"sampler_name":"Euler","batch_size":1,"seed":-1});
    *JOB.lock().unwrap() = Some(server);
    let reply = process::request("/sdapi/v1/txt2img", Some(req), 7200);
    ensure!(
        JOB.lock().unwrap().take().is_some(),
        "Генерация остановлена"
    );
    let (b64, png) = png_from_response(&reply?, side)?;
    let name = format!("{prefix}-{}.png", timestamp());
    let path = dir.join(&name);
    let mut output = fs::File::create_new(&path).context("Не удалось сохранить PNG")?;
    output.write_all(&png)?;
    Ok(json!({"png":b64,"name":name,"path":path}))
}
