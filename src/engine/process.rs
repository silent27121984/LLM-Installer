use super::{API_PORT, BASE};
use crate::{net, types::Launch};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    fs,
    io::Write,
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
#[cfg(windows)]
use windows::{
    Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{
            GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
            WaitForSingleObject,
        },
    },
    core::PWSTR,
};

pub(super) fn write_atomic(path: &Path, contents: &[u8]) -> Result<()> {
    let temp = path.with_extension(format!("{}.new", std::process::id()));
    fs::write(&temp, contents)?;
    fs::rename(&temp, path)?;
    Ok(())
}

pub(super) fn server_file() -> PathBuf {
    crate::state_dir().join("server.json")
}

#[derive(Serialize, Deserialize)]
pub(super) struct Server {
    pub pid: u32,
    pub path: PathBuf,
    started: u64,
    #[serde(default)]
    pub launch: Option<Launch>,
}

#[cfg(windows)]
struct Process(HANDLE);
#[cfg(windows)]
impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
impl Process {
    fn open(pid: u32, stop: bool) -> Result<Self> {
        let mut flags = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        if stop {
            flags |= PROCESS_TERMINATE;
        }
        let handle = unsafe { OpenProcess(flags, false, pid)? };
        Ok(Self(handle))
    }

    fn identity(&self) -> Result<(PathBuf, u64)> {
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let mut started = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        unsafe {
            ensure!(
                WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT,
                "Процесс уже завершён"
            );
            QueryFullProcessImageNameW(
                self.0,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut len,
            )?;
            GetProcessTimes(self.0, &mut started, &mut exit, &mut kernel, &mut user)?;
        }
        // The PowerShell launcher recorded DateTime.UtcTicks, measured from 0001.
        let windows_ticks =
            (u64::from(started.dwHighDateTime) << 32) | u64::from(started.dwLowDateTime);
        Ok((
            PathBuf::from(String::from_utf16(&path[..len as usize])?),
            windows_ticks + 504911232000000000,
        ))
    }
}

#[cfg(windows)]
impl Server {
    pub fn capture(pid: u32, launch: &Launch) -> Result<Self> {
        let (path, started) = Process::open(pid, false)?.identity()?;
        Ok(Self {
            pid,
            path,
            started,
            launch: Some(launch.clone()),
        })
    }

    pub fn save(&self) -> Result<()> {
        write_atomic(&server_file(), &serde_json::to_vec(self)?)
    }

    pub fn current() -> Option<Self> {
        let record: Self = serde_json::from_slice(&fs::read(server_file()).ok()?).ok()?;
        record.validated(false).ok()?;
        Some(record)
    }

    fn validated(&self, stop: bool) -> Result<Process> {
        let proc = Process::open(self.pid, stop)?;
        let (path, started) = proc.identity()?;
        ensure!(
            path == self.path && started == self.started,
            "Сервер уже сменился"
        );
        Ok(proc)
    }

    pub fn terminate(&self) -> Result<()> {
        // Hold one handle from identity verification through termination to avoid PID reuse.
        let proc = self.validated(true)?;
        unsafe {
            TerminateProcess(proc.0, 0)?;
            ensure!(
                WaitForSingleObject(proc.0, 10000) == WAIT_OBJECT_0,
                "Сервер ещё останавливается"
            );
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
#[path = "mac_process.rs"]
mod mac_process;
#[cfg(target_os = "macos")]
pub(super) use mac_process::listener_pid;

pub(super) fn listening() -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], API_PORT));
    TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok()
}

#[cfg(windows)]
pub(super) fn listener_pid() -> Result<u32> {
    listener_pid_on(API_PORT)
}
#[cfg(windows)]
pub(super) fn listener_pid_on(port: u16) -> Result<u32> {
    let program = PathBuf::from(std::env::var_os("SystemRoot").context("Windows")?)
        .join("System32/netstat.exe");
    let output = Command::new(program)
        .args(["-ano", "-p", "tcp"])
        .creation_flags(0x08000000)
        .output()?;
    let listener = format!("127.0.0.1:{port}");
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        if fields.len() == 5 && fields[1] == listener && fields[2] == "0.0.0.0:0" {
            return Ok(fields[4].parse()?);
        }
    }
    bail!("Windows не подтвердила процесс локального сервера")
}

pub(super) fn request(path: &str, body: Option<Value>, timeout: u32) -> Result<Vec<u8>> {
    let mut command = net::curl();
    command
        .args([
            "--noproxy",
            "*",
            "--connect-timeout",
            "1",
            "--max-time",
            &timeout.to_string(),
        ])
        .arg(format!("{BASE}{path}"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if body.is_some() {
        command
            .args([
                "-H",
                "Content-Type: application/json",
                "--data-binary",
                "@-",
            ])
            .stdin(Stdio::piped());
    }
    let mut process = command.spawn()?;
    if let Some(data) = body {
        process
            .stdin
            .take()
            .context("Ввод curl")?
            .write_all(&serde_json::to_vec(&data)?)?;
    }
    let response = process.wait_with_output()?;
    ensure!(
        response.status.success(),
        "Локальный сервер {path} · {}",
        String::from_utf8_lossy(&response.stderr).trim()
    );
    Ok(response.stdout)
}

pub(super) fn get(path: &str, timeout: u32) -> Result<Value> {
    Ok(serde_json::from_slice(&request(path, None, timeout)?)?)
}

pub(super) fn unload_llama() -> Result<()> {
    let catalog = get("/models", 5)?;
    let models = catalog["data"]
        .as_array()
        .context("Не удалось прочитать каталог сервера")?;
    for model in models {
        let status = model["status"]["value"].as_str().unwrap_or("");
        ensure!(
            !matches!(status, "loading" | "unloading"),
            "Подождите завершения смены модели"
        );
        if matches!(status, "loaded" | "sleeping") {
            let id = model["id"].as_str().context("Модель без имени")?;
            if status == "loaded" {
                let query = url::form_urlencoded::byte_serialize(id.as_bytes()).collect::<String>();
                check_slots(&format!("/slots?autoload=false&model={query}"))?;
            }
            let body = request("/models/unload", Some(json!({"model":id})), 40)?;
            let response: Value = serde_json::from_slice(&body)?;
            ensure!(
                response["success"] == true,
                "Не удалось выгрузить модель {id}"
            );
        } else if status.is_empty() {
            check_slots("/slots")?;
        }
    }
    Ok(())
}

fn check_slots(url: &str) -> Result<()> {
    let data = get(url, 5)?;
    let slots = data
        .as_array()
        .context("Не удалось проверить загрузку сервера")?;
    ensure!(
        !slots.is_empty() && slots.iter().all(|slot| slot["is_processing"] == false),
        "Модель обрабатывает запрос. Дождитесь окончания генерации."
    );
    Ok(())
}
