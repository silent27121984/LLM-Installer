//! Known standalone apps. Never take package IDs, flags or commands from a feed.
use crate::library::operation;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

const PACKAGES: &[(&str, &str, &str)] = &[
    (
        "cherryhq/cherry-studio",
        "kangfenmao.CherryStudio",
        "cherry-studio",
    ),
    ("janhq/jan", "Jan.Jan", "jan"),
    ("ollama/ollama", "Ollama.Ollama", "ollama-app"),
    (
        "chatboxai/chatbox",
        "Bin-Huang.Chatbox.CommunityEdition",
        "chatbox",
    ),
    ("nomic-ai/gpt4all", "nomic.gpt4all", "gpt4all"),
    ("mintplex-labs/anything-llm", "", "anythingllm"),
];

fn package(repo: &str, mac: bool) -> Option<&'static str> {
    PACKAGES
        .iter()
        .find(|(key, _, _)| key.eq_ignore_ascii_case(repo))
        .map(|&(_, win, brew)| if mac { brew } else { win })
        .filter(|id| !id.is_empty())
}

fn executable() -> Option<PathBuf> {
    #[cfg(windows)]
    let exe = dirs::data_local_dir()?.join("Microsoft/WindowsApps/winget.exe");
    #[cfg(target_os = "macos")]
    let exe = PathBuf::from(if cfg!(target_arch = "aarch64") {
        "/opt/homebrew/bin/brew"
    } else {
        "/usr/local/bin/brew"
    });
    exe.is_file().then_some(exe)
}

pub fn options() -> Value {
    let mut list = json!({});
    if executable().is_some() {
        for &(repo, _, _) in PACKAGES {
            if let Some(id) = package(repo, cfg!(target_os = "macos")) {
                list[repo] = json!(id)
            }
        }
    }
    list
}

fn arguments(id: &str, mac: bool) -> Vec<&str> {
    if mac {
        vec!["install", "--cask", id]
    } else {
        vec![
            "install",
            "--id",
            id,
            "--exact",
            "--source",
            "winget",
            "--no-upgrade",
            "--silent",
            "--disable-interactivity",
        ]
    }
}

pub fn install(repo: &str) -> Result<Value> {
    let mac = cfg!(target_os = "macos");
    let id = package(repo, mac).context("Не удалось подтвердить источник")?;
    let exe = executable().context("Установка не удалась")?;
    let _guard = operation()?;
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    #[cfg(target_os = "macos")]
    {
        cmd.env("HOMEBREW_NO_AUTO_UPDATE", "1")
            .env("HOMEBREW_NO_INSTALL_UPGRADE", "1")
            .env("HOMEBREW_NO_INSTALL_CLEANUP", "1");
    }
    let status = cmd
        .args(arguments(id, mac))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("Установка не удалась")?;
    Ok(json!({"ok":status.success(),"code":status.code().map(|n|format!("0x{:08X}",n as u32))}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn package_manager_only_uses_known_identifiers() {
        for repo in [
            "someone/jan",
            "janhq/jan --force",
            "ollama/ollama/..",
            "anything",
            "",
        ] {
            assert_eq!(package(repo, false), None);
            assert_eq!(package(repo, true), None);
        }
        assert_eq!(package("Mintplex-Labs/anything-llm", false), None);
        assert_eq!(
            package("Mintplex-Labs/anything-llm", true),
            Some("anythingllm")
        );
        let win = arguments(package("CherryHQ/cherry-studio", false).unwrap(), false);
        assert_eq!(
            &win[0..6],
            &[
                "install",
                "--id",
                "kangfenmao.CherryStudio",
                "--exact",
                "--source",
                "winget"
            ]
        );
        assert!(
            win.contains(&"--no-upgrade") && !win.iter().any(|arg| arg.starts_with("--accept"))
        );
        assert_eq!(
            arguments(package("Ollama/Ollama", true).unwrap(), true),
            ["install", "--cask", "ollama-app"]
        );
    }
    #[test]
    #[ignore = "requires local package manager"]
    fn manager_probe() {
        let options = options();
        println!("{options}");
        assert!(options["janhq/jan"].is_string());
    }
}
