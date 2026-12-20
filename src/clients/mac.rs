// Uses the same profile writers as Windows. Mac CLI archives are pinned separately.
fn mac_entry(client: &Client) -> &str {
    match client.id.as_str() {
        "codex" if cfg!(target_arch = "aarch64") => "codex-aarch64-apple-darwin",
        "codex" => "codex-x86_64-apple-darwin",
        "qwencode" => "qwen",
        id => id,
    }
}
pub fn options() -> Vec<OptionInfo> {
    clients()
        .iter()
        .map(|client| OptionInfo {
            id: client.id.clone(),
            name: client.name.clone(),
            description: client.description.clone(),
            repo: client.repo.clone(),
            kinds: vec!["text".into()],
            installed: client
                .asset
                .as_ref()
                .and_then(|a| crate::mac::installed(a, mac_entry(client)))
                .is_some(),
            ..OptionInfo::default()
        })
        .collect()
}
fn mac_command(client: &Client, profile: &Profile, progress: &Progress) -> Result<Command> {
    let file = crate::mac::prepare(
        client.asset.as_ref().context("macOS")?,
        mac_entry(client),
        progress,
    )?;
    Ok(local_command(&file, &profile.workspace))
}

fn quote(value: &std::ffi::OsStr) -> Result<String> {
    let text = value.to_str().context("UTF-8")?;
    ensure!(
        !text.contains(['\n', '\r', '\0']),
        "Проверь имя и путь к модели"
    );
    Ok(format!("'{}'", text.replace('\'', "'\\''")))
}
fn launch_terminal(cmd: &Command) -> Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let mut script = String::from("#!/bin/sh\nset -eu\numask 077\n/bin/rm -f \"$0\"\n");
    if let Some(dir) = cmd.get_current_dir() {
        script.push_str(&format!("cd {} \n", quote(dir.as_os_str())?));
    }
    // Only environment entries explicitly configured by the isolated client profile.
    for (name, value) in cmd.get_envs() {
        let key = name.to_str().context("UTF-8")?;
        ensure!(
            key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
            "ENV"
        );
        if let Some(v) = value {
            script.push_str(&format!("export {key}={}\n", quote(v)?))
        } else {
            script.push_str(&format!("unset {key}\n"))
        }
    }
    script.push_str(&format!("exec {}", quote(cmd.get_program())?));
    for arg in cmd.get_args() {
        script.push(' ');
        script.push_str(&quote(arg)?);
    }
    script.push('\n');
    let dir = home().join("terminal");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!(
        "LLM-{}-{}.command",
        std::process::id(),
        crate::engine::timestamp()
    ));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o700)
        .open(&path)?;
    f.write_all(script.as_bytes())?;
    drop(f);
    let status = Command::new(crate::OPEN)
        .args(["-b", "com.apple.Terminal"])
        .arg(&path)
        .status()?;
    if !status.success() {
        let _ = fs::remove_file(path);
        bail!("Terminal.app")
    }
    Ok(())
}
