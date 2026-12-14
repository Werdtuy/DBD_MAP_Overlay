//! Side-by-side installs keep the active binary and the Python installation intact.
use super::*;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

pub const FILES: &[&str] = &[
    "DBDCompanionOverlay.exe",
    "dbdqt.dll",
    "Qt6Core.dll",
    "Qt6Gui.dll",
    "Qt6Widgets.dll",
    "libgcc_s_seh-1.dll",
    "libstdc++-6.dll",
    "libwinpthread-1.dll",
    "platforms/qwindows.dll",
    "assets/campfire.png",
    "assets/oak.png",
    "version.json",
];
fn version(s: &str) -> Result<f64> {
    let normalized = s.trim().to_lowercase();
    let n = normalized
        .strip_prefix("beta ")
        .context("Unsupported version")?
        .parse::<f64>()?;
    ensure!(n.is_finite() && n > 0., "Invalid version");
    Ok(n)
}
pub fn offer(v: &Value) -> Result<bool> {
    let latest = text(&v["version"]);
    let newer = version(latest)? > 2.63;
    set("version", format!("Latest: {latest}"));
    let notes = format!(
        "Current: Beta 2.63\nLatest: {latest}\n\n{}",
        text(&v["changelog"])
    );
    if !newer || v["runtime"] != "rust-qt6" || text(&v["sha256"]).len() != 64 {
        let status = if newer {
            "This package isn't a compatible Rust release. The current installation will stay unchanged."
        } else {
            "You are up to date."
        };
        q("info", "App updates", format!("{notes}\n\n{status}"));
        return Ok(false);
    }
    Ok(q(
        "confirm",
        "App updates",
        format!(
            "{notes}\n\nInstall this Rust release in a separate folder with a copy of your settings and maps?"
        ),
    ) == "1")
}
fn extract(bytes: &[u8], root: &Path, expected: &str) -> Result<()> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut remaining = 320u64 * 1024 * 1024;
    let launcher = [
        "DBDCompanionOverlay.exe",
        "version.json",
        "license_config.json",
        "streak_config.json",
        "updater_config.json",
    ];
    let files = if cfg!(feature = "migration") && !archive.file_names().any(|n| n == "dbdqt.dll") {
        &launcher[..]
    } else {
        FILES
    };
    for &name in files {
        let entry = archive
            .by_name(name)
            .with_context(|| format!("Missing {name}"))?;
        ensure!(
            entry.is_file() && !entry.is_symlink() && entry.size() <= remaining,
            "Invalid package entry"
        );
        let size = entry.size();
        remaining -= size;
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        let mut file = fs::File::create_new(path)?;
        ensure!(
            std::io::copy(&mut entry.take(size + 1), &mut file)? == size,
            "Incorrect file length"
        );
    }
    let info: Value = serde_json::from_slice(&fs::read(root.join("version.json"))?)?;
    ensure!(
        info["runtime"] == "rust-qt6" && info["version"] == expected,
        "Release version mismatch"
    );
    Ok(())
}
fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = dst.join(entry.file_name());
        let ty = entry.file_type()?;
        if ty.is_file() {
            fs::copy(entry.path(), path)?;
        } else if ty.is_dir() {
            copy_tree(&entry.path(), &path)?;
        }
    }
    Ok(())
}
pub fn stage(v: &Value) -> Result<Value> {
    let url = text(&v["package_url"]);
    ensure!(
        url.starts_with("https://github.com/") || url.starts_with("https://api.github.com/"),
        "Unexpected package host"
    );
    let token = if url.starts_with("https://api.github.com/") {
        services::update_token()
    } else {
        String::new()
    };
    let bytes = services::http("GET", url, None, &token)?;
    ensure!(
        hex::encode(Sha256::digest(&bytes)).eq_ignore_ascii_case(text(&v["sha256"])),
        "Update checksum mismatch"
    );
    let id = uuid::Uuid::new_v4().simple().to_string();
    let parent = std::env::current_dir()?.join("updates");
    fs::create_dir_all(&parent)?;
    let tmp = parent.join(format!(".partial-{id}"));
    fs::create_dir(&tmp)?;
    let latest = text(&v["version"]);
    extract(&bytes, &tmp, latest)?;
    copy_tree(Path::new("config"), &tmp.join("config"))?;
    for file in [
        "license_config.json",
        "streak_config.json",
        "updater_config.json",
    ] {
        if Path::new(file).is_file() {
            let path = tmp.join(file);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::copy(file, path)?;
        }
    }
    copy_tree(Path::new("Maps"), &tmp.join("Maps"))?;
    let dest = parent.join(format!("Rust-{}-{}", version(latest)?, &id[..8]));
    fs::rename(tmp, &dest)?;
    Ok(json!(dest))
}
#[test]
fn allowlisted_update() -> Result<()> {
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    for name in FILES
        .iter()
        .copied()
        .chain(["../outside", "config/settings.json"])
    {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(br#"{"runtime":"rust-qt6","version":"Beta 2.63"}"#)?;
    }
    let buf = zip.finish()?.into_inner();
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&root)?;
    extract(&buf, &root, "Beta 2.63")?;
    assert!(!root.join("config").exists());
    assert!(root.join("platforms/qwindows.dll").is_file());
    for name in FILES {
        fs::remove_file(root.join(name))?;
    }
    for dir in ["assets", "platforms"] {
        fs::remove_dir(root.join(dir))?;
    }
    fs::remove_dir(root)?;
    Ok(())
}
