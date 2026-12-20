//! Third-party releases are downloads only. Never run a repository's install scripts.
use crate::{
    catalog,
    library::{field, operation},
    net,
    types::{Asset, Progress},
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::process::Command;

fn matches_host(name: &str, mac: bool, arm: bool) -> bool {
    if name.len() > 160
        || net::safe_name(name).is_err()
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c))
    {
        return false;
    }
    let n = name
        .to_ascii_lowercase()
        .replace("x86_64", "x64")
        .replace("x86-64", "x64");
    let parts: Vec<_> = n.split(['-', '_', '.', '+']).collect();
    let has = |words: &[&str]| parts.iter().any(|s| words.contains(s));
    if has(&[
        "x86",
        "i386",
        "i686",
        "ia32",
        "win32",
        "linux",
        "android",
        "armv7",
        "armhf",
        "portable",
        "debug",
        "symbols",
        "update",
        "updater",
        "uninstall",
        "uninstaller",
        "delta",
        "source",
        "cli",
    ]) {
        return false;
    }
    let intel = has(&["x64", "intel", "amd64", "win64"]);
    let silicon = has(&["arm", "arm64", "aarch64", "silicon", "arm64ec", "arm64e"]);
    if mac {
        (n.ends_with(".dmg") || n.ends_with(".pkg"))
            && !has(&["win", "windows", "win64"])
            && (has(&["universal", "universal2"]) || if arm { !intel } else { !silicon })
    } else {
        !silicon
            && !has(&["mac", "darwin", "macos", "osx"])
            && (n.ends_with(".msi")
                || (n.ends_with(".exe")
                    && (n.contains("setup")
                        || n.contains("installer")
                        || has(&["windows", "win", "win64"]))))
    }
}

fn candidates(repo: &str, data: &Value, mac: bool, arm: bool) -> Vec<Asset> {
    if data["draft"] != false || data["prerelease"] != false || field(data, "tag_name").is_empty() {
        return vec![];
    }
    let prefix = format!("https://github.com/{repo}/releases/download/").to_ascii_lowercase();
    data["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let name = field(row, "name");
            let url = field(row, "browser_download_url");
            let digest = field(row, "digest").strip_prefix("sha256:")?;
            let size = row["size"].as_u64()?;
            if row["state"] != "uploaded"
                || !matches_host(name, mac, arm)
                || size == 0
                || digest.len() != 64
                || !digest.bytes().all(|b| b.is_ascii_hexdigit())
                || !url.to_ascii_lowercase().starts_with(&prefix)
            {
                return None;
            }
            let (tag, leaf) = url[prefix.len()..].rsplit_once('/')?;
            if leaf != name
                || tag.split('/').any(|p| matches!(p, "" | "." | ".."))
                || !tag
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"@-_.+%/".contains(&c))
                || tag.replace("%40", "@").replace("%2B", "+") != field(data, "tag_name")
                || field(data, "tag_name").contains('%')
            {
                return None;
            }
            Some(Asset {
                name: name.into(),
                url: url.into(),
                size,
                sha256: digest.to_ascii_lowercase(),
            })
        })
        .collect()
}

fn release(repo: &str) -> Result<Value> {
    ensure!(catalog::valid_repo(repo), "Недопустимый адрес");
    Ok(serde_json::from_str(&net::get(&format!(
        "https://api.github.com/repos/{repo}/releases/latest"
    ))?)?)
}

pub fn latest(repo: &str) -> Result<(String, Vec<Asset>)> {
    let data = release(repo)?;
    let files = candidates(
        repo,
        &data,
        cfg!(target_os = "macos"),
        cfg!(target_arch = "aarch64"),
    );
    Ok((field(&data, "tag_name").into(), files))
}

pub fn save(v: &Value, progress: &Progress) -> Result<Value> {
    let repo = field(v, "repo");
    // Re-resolve on the native side. IPC never supplies a URL or a destination path.
    let (tag, files) = latest(repo)?;
    let Some(file) = files.iter().find(|f| {
        f.name == field(v, "name") && f.sha256 == field(v, "sha256") && tag == field(v, "tag")
    }) else {
        anyhow::bail!("Не удалось подтвердить источник");
    };
    let Some(base) = rfd::FileDialog::new()
        .set_title("LLM Installer · GitHub")
        .pick_folder()
    else {
        return Ok(Value::Null);
    };
    let _guard = operation()?;
    let dir = format!("LLM-{}-{}", repo.replace('/', "-"), &file.sha256[..12]);
    net::safe_name(&dir)?;
    let folder = base.join(dir);
    ensure!(!folder.is_symlink(), "Выбери обычную папку");
    let path = net::download_verified(file, &folder, progress)?;
    // Preserve the OS's warning for files obtained outside the trusted bundle.
    #[cfg(windows)]
    {
        let mut zone = path.as_os_str().to_os_string();
        zone.push(":Zone.Identifier");
        let _ = std::fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(target_os = "macos")]
    let _ = Command::new("/usr/bin/xattr")
        .args(["-w", "com.apple.quarantine", "0083;00000000;LLM Installer;"])
        .arg(&path)
        .status();
    let _ = Command::new(crate::OPEN).arg(&folder).spawn();
    Ok(json!({"path":path}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn package_names_are_platform_specific() {
        for n in [
            "Cherry-Studio-2.2.9-win-x64-setup.exe",
            "Jan_0.8.8_x64-setup.exe",
            "OllamaSetup.exe",
            "magnitude-desktop-windows-x64-0.3.44.exe",
            "LLM-Installer-Setup-Windows-x64.exe",
            "Client-x86_64.msi",
        ] {
            assert!(matches_host(n, false, false), "{n}");
            assert!(!matches_host(n, true, false));
        }
        for n in [
            "setup-arm64.exe",
            "app-ia32.msi",
            "portable-setup.exe",
            "AppUpdater.exe",
            "app.zip",
            "../setup.exe",
            "linux-x64.msi",
            "tool.exe",
            "x86-setup.exe",
            "CON.msi",
        ] {
            assert!(!matches_host(n, false, false), "{n}");
        }
        for arm in [true, false] {
            assert_eq!(matches_host("app-apple-silicon.pkg", true, arm), arm);
            assert_eq!(matches_host("darwin-arm64.dmg", true, arm), arm);
            assert_eq!(matches_host("app-mac-x64.dmg", true, arm), !arm);
            assert_eq!(matches_host("app-intel.pkg", true, arm), !arm);
            assert!(matches_host("app-universal.dmg", true, arm));
        }
    }
    #[test]
    fn check_release_origin_and_digest() {
        let mut data = json!({"tag_name":"v1","draft":false,"prerelease":false,"assets":[{"state":"uploaded","name":"Setup.exe","size":1000,"digest":format!("sha256:{}","a".repeat(64)),"browser_download_url":"https://github.com/Owner/Project/releases/download/v1/Setup.exe"}]});
        let count = |v: &Value| candidates("owner/project", v, false, false).len();
        assert_eq!(count(&data), 1);
        for key in ["draft", "prerelease"] {
            data[key] = json!(true);
            assert_eq!(count(&data), 0);
            data[key] = json!(false);
        }
        for (k, v) in [
            ("size", json!(0)),
            ("digest", json!("sha256:abcd")),
            (
                "browser_download_url",
                json!("https://github.com/other/project/releases/download/v1/Setup.exe"),
            ),
            (
                "browser_download_url",
                json!("https://github.com/owner/project/releases/download/../Setup.exe"),
            ),
            ("name", json!("OtherSetup.exe")),
        ] {
            let mut bad = data.clone();
            bad["assets"][0][k] = v;
            assert_eq!(count(&bad), 0);
        }
    }
    #[test]
    #[ignore = "requires public GitHub access"]
    fn github_release_probe() {
        for repo in [
            "CherryHQ/cherry-studio",
            "janhq/jan",
            "magnitudedev/magnitude",
            "ollama/ollama",
        ] {
            let data = release(repo).unwrap();
            for (mac, arm) in [(false, false), (true, false), (true, true)] {
                let files = candidates(repo, &data, mac, arm);
                println!(
                    "{repo} mac={mac} arm={arm} {:?}",
                    files.iter().map(|f| &f.name).collect::<Vec<_>>()
                );
                assert!(!files.is_empty());
            }
        }
    }
}
