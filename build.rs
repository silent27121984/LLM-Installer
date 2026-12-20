use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default() != "msvc" {
        return;
    }
    let Some(base) = env::var_os("ProgramFiles(x86)") else {
        return;
    };
    let kit = PathBuf::from(base).join("Windows Kits/10/bin");
    let Some(rc) = fs::read_dir(kit)
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path().join("x64/rc.exe"))
        .filter(|p| p.exists())
        .max()
    else {
        return;
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let source = out.join("installer.rc");
    let file = out.join("installer.res");
    fs::write(&source, "1 ICON \"assets/icon.ico\"\r\n").unwrap();
    if Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&file)
        .arg(source)
        .status()
        .is_ok_and(|s| s.success())
    {
        println!("cargo:rustc-link-arg={}", file.display());
    }
}
