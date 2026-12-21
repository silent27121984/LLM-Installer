//! OpenCode sees one catalog. Only a client-selected local model may replace
//! the active worker, under the same exclusive lock as an installer launch.
use super::{Server, blocked, options, process, recommend, start, supports_mtp};
use crate::{
    library,
    types::{Installed, Launch, OptionInfo},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::{Mutex, TryLockError},
    time::Duration,
};
use tiny_http::Request;

fn compatible(base: &Launch, model: &Installed, engines: &[OptionInfo]) -> Option<String> {
    if !matches!(model.model.kind.as_str(), "text" | "image") {
        return None;
    }
    let accepts = |id: &str| {
        blocked(id, &model.model, &base.hardware).is_empty()
            && (!id.ends_with("strata") || base.context >= 8192)
    };
    if accepts(&base.engine) {
        return Some(base.engine.clone());
    }
    let choices: Vec<_> = engines
        .iter()
        .filter(|e| accepts(&e.id))
        .map(|e| json!({"id":e.id,"blocked":""}))
        .collect();
    recommend(&base.hardware, &choices).map(str::to_owned)
}

pub fn catalog(base: &Launch, mut installed: Vec<Installed>) -> Launch {
    let mut menu = base.clone();
    menu.selected.server_id = library::sender_id(&menu.selected.model.id);
    menu.client = "opencode".into();
    let engines = options(&base.hardware);
    installed.retain(|i| {
        i.server_id != menu.selected.server_id
            && i.path != menu.selected.path
            && compatible(base, i, &engines).is_some()
    });
    installed.push(menu.selected.clone());
    installed.sort_by(|a, b| a.server_id.cmp(&b.server_id));
    installed.dedup_by(|a, b| a.server_id == b.server_id);
    menu.installed = installed;
    menu
}

pub fn needs_router(active: &Launch, menu: &Launch) -> bool {
    active.selected.model.kind == "image"
        || menu.installed.iter().any(|m| {
            !active
                .installed
                .iter()
                .any(|v| v.path == m.path && v.server_id == m.server_id)
        })
}

fn plan(base: &Launch, selected: &Installed, engines: &[OptionInfo]) -> Result<Launch> {
    let mut job = base.clone();
    job.selected = selected.clone();
    job.engine = compatible(base, selected, engines).context("Нет совместимого движка")?;
    job.mtp = base.mtp && selected.model.mtp && supports_mtp(&job.engine);
    if job.engine.starts_with("llama-") {
        job.installed.retain(|i| {
            i.model.kind == "text" && blocked(&job.engine, &i.model, &job.hardware).is_empty()
        });
    } else {
        job.installed = vec![selected.clone()];
    }
    Ok(job)
}

pub struct Session {
    pub menu: Launch,
    pub mixed: bool,
    pid: Mutex<u32>,
}
impl Session {
    pub fn new(pid: u32, mixed: bool) -> Result<Self> {
        let active = Server::current()
            .filter(|s| s.pid == pid)
            .and_then(|s| s.launch)
            .context("Сервер выключен")?;
        let menu = if mixed {
            library::opencode_catalog(&active)
        } else {
            ensure!(
                active.selected.model.kind == "image",
                "Нужна модель изображений"
            );
            Launch {
                installed: vec![active.selected.clone()],
                ..active
            }
        };
        Ok(Self {
            pid: Mutex::new(pid),
            mixed,
            menu,
        })
    }
    pub fn alive(&self) -> bool {
        match self.pid.try_lock() {
            Ok(pid) => Server::current().is_some_and(|s| s.pid == *pid),
            Err(TryLockError::WouldBlock) => true,
            Err(_) => false,
        }
    }

    /// Caller holds library::operation() until the entire response has been sent.
    pub fn select(&self, selected: &Installed) -> Result<String> {
        let mut pid = self.pid.lock().unwrap();
        let current = Server::current()
            .filter(|s| s.pid == *pid)
            .and_then(|s| s.launch)
            .context("Сервер сменился")?;
        ensure!(process::listener_pid()? == *pid, "Сервер сменился");
        if current.selected.path == selected.path {
            return Ok(current.selected.server_id);
        }
        ensure!(self.mixed, "Сервер сменился");
        let mut next = plan(&self.menu, selected, &options(&self.menu.hardware))?;
        ensure!(
            next.selected.path.is_file()
                && next.selected.model.files.iter().all(|asset| next
                    .selected
                    .path
                    .with_file_name(&asset.name)
                    .is_file()),
            "Файлы модели изменились. Обнови список в LLM Installer."
        );
        start(&mut next, &|_, _, _| {})?;
        *pid = Server::current().context("Сервер выключен")?.pid;
        ensure!(process::listener_pid()? == *pid, "Сервер сменился");
        Ok(next.selected.server_id)
    }
}

/// Pass through the local engine's HTTP status, tool calls and SSE chunks.
/// Never forward the client's credentials, destination or arbitrary headers.
pub fn forward(r: Request, mut body: Value, id: String, responses: bool) -> Result<()> {
    body["model"] = json!(id);
    let bytes = serde_json::to_vec(&body)?;
    let path = if responses {
        "/v1/responses"
    } else {
        "/v1/chat/completions"
    };
    let mut worker = TcpStream::connect_timeout(
        &([127, 0, 0, 1], super::API_PORT).into(),
        Duration::from_secs(3),
    )?;
    worker.set_read_timeout(Some(Duration::from_secs(3600)))?;
    worker.set_write_timeout(Some(Duration::from_secs(30)))?;
    write!(
        worker,
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        super::API_PORT,
        bytes.len()
    )?;
    worker.write_all(&bytes)?;
    let mut writer = r.into_writer();
    let mut buf = [0; 16384];
    loop {
        let n = worker.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        writer.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Asset, Model};
    fn installed(id: &str, kind: &str, file: &str) -> Installed {
        Installed {
            model: Model {
                id: id.into(),
                kind: kind.into(),
                name: id.into(),
                files: vec![Asset {
                    name: file.into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            server_id: library::sender_id(id),
            path: file.into(),
        }
    }
    #[test]
    fn both_directions_keep_one_catalog_and_separate_workers() {
        let text = installed("atomic", "text", "chat.gguf");
        let image = installed("sd", "image", "sd-v1.safetensors");
        let broken = installed("incomplete", "image", "z_image_turbo-Q4_0.gguf");
        let other = installed("whisper", "audio", "ggml-a.bin");
        for (engine, first) in [("llama-cpu", &text), ("sd-cpu", &image)] {
            let base = Launch {
                selected: first.clone(),
                installed: vec![first.clone()],
                engine: engine.into(),
                context: 32768,
                ..Default::default()
            };
            let input = vec![image.clone(), text.clone(), broken.clone(), other.clone()];
            let menu = catalog(&base, input);
            assert!(needs_router(&base, &menu));
            assert_eq!(
                menu.installed
                    .iter()
                    .map(|m| m.server_id.as_str())
                    .collect::<Vec<_>>(),
                ["qwen4-local", "sd"]
            );
            let engines = options(&menu.hardware);
            for (item, expected) in [(&text, "llama-cpu"), (&image, "sd-cpu")] {
                let job = plan(&menu, item, &engines).unwrap();
                assert_eq!(job.engine, expected);
                assert_eq!(job.installed.len(), 1);
                assert_eq!(job.installed[0].path, item.path);
            }
        }
    }
}
