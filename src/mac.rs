//! Installation of pinned, architecture-specific macOS releases.
use crate::{
    net, state_dir,
    types::{Asset, Progress},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};
use walkdir::WalkDir;

fn directory(asset: &Asset) -> PathBuf {
    state_dir().with_file_name("runtime").join(&asset.sha256)
}
fn find(dir: &Path, file: &str) -> Option<PathBuf> {
    WalkDir::new(dir)
        .max_depth(5)
        .into_iter()
        .flatten()
        .find(|e| e.file_type().is_file() && e.file_name() == file)
        .map(|e| e.into_path())
}
pub fn installed(asset: &Asset, file: &str) -> Option<PathBuf> {
    let dir = directory(asset);
    let rel = fs::read_to_string(dir.join(".llm-executable")).ok()?;
    let path = dir.join(rel);
    (path.file_name()? == file
        && path.is_file()
        && !path.is_symlink()
        && path
            .canonicalize()
            .ok()?
            .starts_with(dir.canonicalize().ok()?))
    .then_some(path)
}
pub fn prepare(asset: &Asset, file: &str, progress: &Progress) -> Result<PathBuf> {
    ensure!(
        asset.sha256.len() == 64
            && asset.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            && asset.url.starts_with("https://github.com/"),
        "Не удалось подтвердить источник"
    );
    if let Some(exe) = installed(asset, file) {
        return Ok(exe);
    }
    let dest = directory(asset);
    let root = dest.parent().unwrap();
    fs::create_dir_all(root)?;
    ensure!(
        !root.is_symlink() && !dest.exists(),
        "Проверь каталог компонентов {}",
        dest.display()
    );
    let archive = net::download(asset, &root.join("downloads"), progress)?;
    net::cancelled()?;
    let tmp = root.join(format!(
        ".stage-{}-{}",
        std::process::id(),
        crate::engine::timestamp()
    ));
    fs::create_dir(&tmp)?;
    let result = (|| -> Result<PathBuf> {
        let status = if asset.name.ends_with(".zip") {
            Command::new("/usr/bin/ditto")
                .args(["-x", "-k"])
                .arg(&archive)
                .arg(&tmp)
                .status()?
        } else {
            ensure!(asset.name.ends_with(".tar.gz"), "Формат архива");
            Command::new("/usr/bin/tar")
                .arg("-xzf")
                .arg(&archive)
                .arg("-C")
                .arg(&tmp)
                .status()?
        };
        ensure!(status.success(), "Не удалось распаковать {}", asset.name);
        let exe = find(&tmp, file).with_context(|| format!("{} · {file}", asset.name))?;
        ensure!(
            exe.canonicalize()?.starts_with(tmp.canonicalize()?),
            "Проверь путь {file}"
        );
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755))?;
        let rel = exe.strip_prefix(&tmp)?;
        fs::write(tmp.join(".llm-executable"), rel.to_str().context("UTF-8")?)?;
        net::cancelled()?;
        fs::rename(&tmp, &dest)?;
        Ok(dest.join(rel))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&tmp);
    }
    result
}
