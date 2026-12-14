#![windows_subsystem = "windows"]
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/target/migration/payload.rs"
));
fn backup() -> Result<()> {
    let dest = Path::new("config/migration-backup-2.61");
    if dest.is_dir() || !Path::new("config").is_dir() {
        return Ok(());
    }
    let tmp = Path::new("config").join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&tmp)?;
    for name in ["settings.json", "license.json"] {
        let src = Path::new("config").join(name);
        if src.try_exists()? {
            fs::copy(src, tmp.join(name))?;
        }
    }
    if let Err(e) = fs::rename(tmp, dest) {
        if !dest.is_dir() {
            return Err(e.into());
        }
    }
    Ok(())
}
fn runtime(info: &serde_json::Value) -> Result<std::path::PathBuf> {
    if let Some(active) = info["active"].as_str() {
        let dir = Path::new(".runtime").join(uuid::Uuid::parse_str(active)?.to_string());
        for &(name, _, _) in FILES {
            ensure!(
                info["components"][name] == hex::encode(Sha256::digest(fs::read(dir.join(name))?)),
                "Invalid runtime component {name}"
            );
        }
        return Ok(dir);
    }
    let dir = Path::new(".runtime").join(TAG);
    for &(name, data, hash) in FILES {
        let path = dir.join(name);
        let valid = |p: &Path| fs::read(p).is_ok_and(|v| hex::encode(Sha256::digest(v)) == hash);
        if valid(&path) {
            continue;
        }
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension(uuid::Uuid::new_v4().to_string());
        fs::write(&tmp, data)?;
        ensure!(valid(&tmp), "Invalid runtime file {name}");
        if let Err(e) = fs::rename(&tmp, &path) {
            if !valid(&path) {
                return Err(e.into());
            }
            fs::remove_file(tmp)?;
        }
    }
    Ok(dir)
}
fn run() -> Result<i32> {
    let exe = std::env::current_exe()?;
    std::env::set_current_dir(exe.parent().unwrap())?;
    backup()?;
    let version = Path::new("version.json");
    let mut rollback = None;
    loop {
        let info: serde_json::Value = serde_json::from_slice(&fs::read(version)?)?;
        let session = uuid::Uuid::new_v4().to_string();
        let launch = (|| -> Result<_> {
            let dir = runtime(&info)?;
            Ok(Command::new(dir.canonicalize()?.join("companion.exe"))
                .env("DBD_UPDATE_SESSION", &session)
                .args(std::env::args_os().skip(1))
                .spawn()?)
        })();
        let status = launch.and_then(|mut child| Ok(child.wait()?));
        if let Some(old) = rollback.take() {
            if !matches!(&status,Ok(s) if s.success()||s.code()==Some(73)) {
                fs::rename(old, version)?;
                fs::write(
                    "update_error.log",
                    "Update failed to start. Previous version restored.",
                )?;
                continue;
            }
        }
        let code = status?.code().unwrap_or(1);
        if code != 73 {
            return Ok(code);
        }
        let next = Path::new(".runtime").join(&session);
        let ready = next.join("ready.json");
        let candidate: serde_json::Value = serde_json::from_slice(&fs::read(&ready)?)?;
        ensure!(candidate["active"] == session, "Wrong update session");
        runtime(&candidate)?;
        let old = next.join("previous.json");
        fs::copy(version, &old)?;
        fs::rename(&ready, version)?;
        rollback = Some(old);
    }
}
fn main() {
    match run() {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            let _ = fs::write("migration_error.log", format!("{e:#}"));
            if !std::env::args().any(|a| a == "--verify-migration" || a == "--smoke") {
                unsafe {
                    use windows_sys::Win32::UI::WindowsAndMessaging::*;
                    let msg: Vec<_> = format!("Could not start DBD Companion Overlay. {e:#}")
                        .encode_utf16()
                        .chain([0])
                        .collect();
                    MessageBoxW(
                        std::ptr::null_mut(),
                        msg.as_ptr(),
                        std::ptr::null(),
                        MB_ICONERROR,
                    );
                }
            }
            std::process::exit(1)
        }
    }
}
