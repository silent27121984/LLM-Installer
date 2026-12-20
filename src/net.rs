use crate::types::{Asset, Progress};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::{fs, thread, time::Duration};
use url::Url;

pub static CANCEL: AtomicBool = AtomicBool::new(false);
static SERIAL: AtomicU64 = AtomicU64::new(0);
thread_local! { static ACCESS:RefCell<String> = const {RefCell::new(String::new())}; }
pub fn set_token(s: String) {
    ACCESS.with(|v| *v.borrow_mut() = s);
}

fn curl_command() -> Command {
    #[cfg(windows)]
    let path =
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
            .join("System32/curl.exe");
    #[cfg(windows)]
    {
        let mut c = Command::new(path);
        c.creation_flags(0x08000000);
        c
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("/usr/bin/curl")
    }
}
pub fn curl() -> Command {
    let mut c = curl_command();
    c.args([
        "-q",
        "--silent",
        "--show-error",
        "--fail",
        "--connect-timeout",
        "12",
        "--user-agent",
        concat!("LLM-Installer/", env!("CARGO_PKG_VERSION")),
    ]);
    c
}
fn secure(url: &str) -> Result<Command> {
    let parsed = Url::parse(url)?;
    ensure!(
        parsed.scheme() == "https" && parsed.username().is_empty() && parsed.password().is_none(),
        "Загрузка требует адрес HTTPS"
    );
    let mut c = curl();
    c.args([
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-redirs",
        "8",
    ]);
    Ok(c)
}
fn temp_id() -> String {
    format!(
        "llm-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    )
}
fn net_error(code: Option<i32>, raw: &[u8]) -> anyhow::Error {
    let s = String::from_utf8_lossy(raw);
    let note = if s.contains(" 403") || s.contains(" 429") {
        "Сервис ограничил запросы или доступ к файлу. Повтори позже."
    } else if s.contains(" 401") {
        "Нужен доступ к модели и токен Hugging Face для чтения."
    } else if s.contains(" 404") {
        "Файл или репозиторий не найден."
    } else if code == Some(28) {
        "Время ожидания истекло. Проверь подключение и повтори."
    } else {
        "Не удалось получить данные. Проверь соединение и источник."
    };
    anyhow::anyhow!("{note} (curl {})", code.unwrap_or(-1))
}
pub fn get_page(url: &str) -> Result<(String, Option<String>)> {
    let headers = std::env::temp_dir().join(temp_id());
    let out = secure(url)?
        .args([
            "--max-time",
            "50",
            "--retry",
            "1",
            "--max-filesize",
            "52428800",
            "--dump-header",
        ])
        .arg(&headers)
        .arg(url)
        .output()?;
    let header = fs::read_to_string(&headers).unwrap_or_default();
    let _ = fs::remove_file(headers);
    if !out.status.success() {
        return Err(net_error(out.status.code(), &out.stderr));
    }
    let next = header
        .lines()
        .rev()
        .find(|line| line.to_lowercase().starts_with("link:"))
        .and_then(|line| line.split(',').find(|field| field.contains("rel=\"next\"")))
        .and_then(|field| {
            field
                .split_once('<')?
                .1
                .split_once('>')
                .map(|v| v.0.to_owned())
        })
        .filter(|next| {
            Url::parse(next).ok().is_some_and(|p| {
                p.host_str()
                    == Url::parse(url)
                        .ok()
                        .and_then(|q| q.host_str().map(str::to_owned))
                        .as_deref()
            })
        });
    Ok((String::from_utf8(out.stdout)?, next))
}
pub fn get(url: &str) -> Result<String> {
    Ok(get_page(url)?.0)
}

pub fn safe_name(s: &str) -> Result<()> {
    ensure!(
        !s.is_empty()
            && !s.ends_with(['.', ' '])
            && !s.contains(['\\', '/', ':', '?', '*', '"', '<', '>', '|'])
            && !s.chars().any(|c| c.is_control())
            && Path::new(s).file_name().is_some(),
        "Недопустимое имя файла в каталоге"
    );
    let stem = s.split('.').next().unwrap_or("").trim().to_uppercase();
    ensure!(
        !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            && !((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4),
        "Зарезервированное имя Windows"
    );
    Ok(())
}
pub fn cancelled() -> Result<()> {
    if CANCEL.load(Ordering::Relaxed) {
        bail!("Загрузка приостановлена. Нажми «Старт», чтобы продолжить.")
    }
    Ok(())
}
fn token_for(asset: &Asset) -> Option<String> {
    if !asset.url.starts_with("https://huggingface.co/") {
        return None;
    }
    let mut token = ACCESS.with(|v| v.borrow().clone());
    if token.is_empty() {
        token = std::env::var("HF_TOKEN").unwrap_or_default()
    }
    if token.is_empty() {
        let home = std::env::var_os("HF_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::home_dir()
                    .unwrap_or_default()
                    .join(".cache/huggingface")
            });
        token = fs::read_to_string(home.join("token"))
            .unwrap_or_default()
            .trim()
            .to_string()
    }
    (token.starts_with("hf_") && token.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .then_some(token)
}
fn check(path: &Path, asset: &Asset, progress: &Progress) -> Result<()> {
    let size = path.metadata()?.len();
    ensure!(
        size > 0 && (asset.size == 0 || asset.size == size),
        "Неполный файл {}. Повтори загрузку.",
        asset.name
    );
    let mut f = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 2 * 1024 * 1024];
    let mut read = 0;
    let message = format!("Проверка SHA-256 · {}", asset.name);
    loop {
        cancelled()?;
        let n = f.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        if read == 0 {
            ensure!(
                !buffer.starts_with(b"version https://git-lfs.")
                    && !String::from_utf8_lossy(&buffer[..n.min(60)])
                        .trim_start()
                        .to_lowercase()
                        .starts_with("<!doctype html"),
                "Вместо весов получена страница или ссылка Git LFS"
            );
            if asset.name.to_lowercase().ends_with(".gguf") {
                ensure!(buffer.starts_with(b"GGUF"), "Некорректный заголовок GGUF")
            }
            if asset.sha256.is_empty() {
                break;
            }
        }
        hasher.update(&buffer[..n]);
        read += n as u64;
        progress(&message, read, size);
    }
    if !asset.sha256.is_empty() {
        let digest = format!("{:x}", hasher.finalize());
        ensure!(
            digest.eq_ignore_ascii_case(asset.sha256.trim_start_matches("sha256:")),
            "Контрольная сумма {} не совпала",
            asset.name
        );
    }
    Ok(())
}
fn signature(file: &Path, asset: &Asset) -> Result<String> {
    let meta = file.metadata()?;
    let ticks = meta
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos()
        / 100
        + 621355968000000000;
    Ok(format!("{}:{}:{}", meta.len(), ticks, asset.sha256))
}
pub fn download(asset: &Asset, folder: &Path, progress: &Progress) -> Result<PathBuf> {
    transfer(asset, folder, progress, true, true)
}
pub fn download_verified(asset: &Asset, folder: &Path, progress: &Progress) -> Result<PathBuf> {
    ensure!(!asset.sha256.is_empty(), "Не удалось подтвердить источник");
    transfer(asset, folder, progress, false, true)
}
fn transfer(
    asset: &Asset,
    folder: &Path,
    progress: &Progress,
    trust_receipt: bool,
    retry_range: bool,
) -> Result<PathBuf> {
    cancelled()?;
    safe_name(&asset.name)?;
    fs::create_dir_all(folder)?;
    let file = folder.join(&asset.name);
    let part = folder.join(format!("{}.part", asset.name));
    let receipt = folder.join(format!("{}.verified", asset.name));
    for path in [&file, &part, &receipt] {
        ensure!(!path.is_symlink(), "Недопустимая ссылка в папке загрузки")
    }
    if file.exists() {
        let wanted = signature(&file, asset)?;
        if trust_receipt
            && (asset.size == 0 || file.metadata()?.len() == asset.size)
            && fs::read_to_string(&receipt).is_ok_and(|s| s == wanted)
        {
            return Ok(file);
        }
        check(&file, asset, progress).context("Проверь существующий файл в папке модели")?;
        fs::write(receipt, wanted)?;
        return Ok(file);
    }
    let mut before = part.metadata().map_or(0, |m| m.len());
    if asset.size > 0 && before > asset.size {
        fs::remove_file(&part)?;
        before = 0;
    }
    if asset.size == 0 || !part.exists() || before != asset.size {
        if asset.size > 0 {
            ensure!(
                fs2::available_space(folder)? >= asset.size.saturating_sub(before),
                "На диске недостаточно места"
            )
        }
        let label = format!("Загрузка · {}", asset.name);
        progress(&label, before, asset.size);
        let mut cmd = secure(&asset.url)?;
        cmd.args([
            "--retry",
            "3",
            "--retry-delay",
            "2",
            "--speed-limit",
            "1024",
            "--speed-time",
            "90",
            "--continue-at",
            "-",
            "--output",
        ])
        .arg(&part);
        let token = token_for(asset);
        if token.is_some() {
            cmd.args(["--config", "-"]).stdin(Stdio::piped());
        }
        let mut child = cmd
            .arg(&asset.url)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(t) = token {
            if let Some(mut input) = child.stdin.take() {
                let _ = writeln!(input, "header = \"Authorization: Bearer {t}\"");
            }
        }
        loop {
            if child.try_wait()?.is_some() {
                break;
            }
            if CANCEL.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                cancelled()?;
            }
            progress(&label, part.metadata().map_or(0, |m| m.len()), asset.size);
            thread::sleep(Duration::from_millis(240));
        }
        let result = child.wait_with_output()?;
        if !result.status.success() {
            if result.status.code() == Some(33) && before > 0 && retry_range {
                // This host refuses Range requests. Start over once, after a fresh disk check.
                fs::remove_file(&part)?;
                return transfer(asset, folder, progress, trust_receipt, false);
            }
            return Err(net_error(result.status.code(), &result.stderr));
        }
    }
    if let Err(e) = check(&part, asset, progress) {
        if !CANCEL.load(Ordering::Relaxed) {
            let _ = fs::remove_file(&part);
        }
        return Err(e);
    }
    fs::rename(&part, &file)?;
    fs::write(receipt, signature(&file, asset)?)?;
    Ok(file)
}
#[cfg(windows)]
pub fn unzip(file: &Path, dir: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(file)?)?;
    fs::create_dir_all(dir)?;
    for i in 0..zip.len() {
        cancelled()?;
        let mut entry = zip.by_index(i)?;
        ensure!(!entry.is_symlink(), "Архив содержит ссылку");
        let target = dir.join(
            entry
                .enclosed_name()
                .context("Некорректный путь в архиве")?,
        );
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        std::io::copy(&mut entry, &mut fs::File::create(target)?)?;
    }
    Ok(())
}
pub fn local(
    base: &str,
    route: &str,
    payload: Option<&serde_json::Value>,
    mut on_delta: impl FnMut(&str),
) -> Result<serde_json::Value> {
    let addr = Url::parse(base)?;
    ensure!(
        addr.scheme() == "http" && matches!(addr.host_str(), Some("127.0.0.1" | "localhost")),
        "Требуется локальный сервер"
    );
    let mut c = curl_command();
    c.args([
        "-q",
        "-sS",
        "--no-buffer",
        "--noproxy",
        "*",
        "--connect-timeout",
        "3",
        "--max-time",
        "1200",
        "-H",
        "Content-Type: application/json",
    ]);
    if payload.is_some() {
        c.args(["--data-binary", "@-"]).stdin(Stdio::piped());
    }
    let mut child = c
        .arg(format!("{}{route}", base.trim_end_matches('/')))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(body) = payload {
        serde_json::to_writer(child.stdin.take().unwrap(), body)?;
    }
    let stdout = child.stdout.take().unwrap();
    let completion = thread::spawn(move || -> Result<()> {
        loop {
            if let Some(status) = child.try_wait()? {
                ensure!(status.success(), "Проверь, что локальная модель запущена.");
                return Ok(());
            }
            if CANCEL.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                bail!("Запрос остановлен")
            }
            thread::sleep(Duration::from_millis(40));
        }
    });
    let mut raw = String::new();
    let mut result = serde_json::Value::Null;
    let mut streamed = false;
    for line in BufReader::new(stdout).lines() {
        let line = line?;
        if let Some(data) = line.strip_prefix("data:") {
            if data.trim() == "[DONE]" {
                continue;
            }
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(data) {
                streamed = true;
                if let Some(s) = value["choices"][0]["delta"]["content"].as_str() {
                    on_delta(s);
                }
                if value.get("timings").is_some() || value.get("error").is_some() {
                    result = value;
                }
            }
        } else {
            raw.push_str(&line)
        }
    }
    completion
        .join()
        .map_err(|_| anyhow::anyhow!("Обрыв соединения"))??;
    if !streamed {
        result = serde_json::from_str(&raw).context("Сервер не вернул ответ в формате OpenAI")?;
    }
    if let Some(err) = result.get("error").filter(|e| !e.is_null()) {
        bail!("{}", err.get("message").unwrap_or(err));
    }
    Ok(result)
}

pub fn hub_paths(repo: &str, revision: &str, files: &[String]) -> Result<serde_json::Value> {
    ensure!(
        crate::catalog::valid_repo(repo)
            && !revision.is_empty()
            && revision
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            && !matches!(revision, "." | ".."),
        "Неизвестная версия репозитория"
    );
    let uri = format!("https://huggingface.co/api/models/{repo}/paths-info/{revision}");
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("expand", "true")
        .extend_pairs(files.iter().map(|f| ("paths", f)))
        .finish();
    let mut process = secure(&uri)?
        .args([
            "--max-time",
            "25",
            "--max-filesize",
            "12582912",
            "--data-binary",
            "@-",
            &uri,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    process.stdin.take().unwrap().write_all(form.as_bytes())?;
    let out = process.wait_with_output()?;
    if !out.status.success() {
        return Err(net_error(out.status.code(), &out.stderr));
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}
