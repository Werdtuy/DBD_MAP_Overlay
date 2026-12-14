//! Fetch only changed runtime components. The installed launcher stays in place.
use super::*;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

pub const VERSION: &str = "Beta 2.75";
pub const FILES: &[&str] = &[
    "companion.exe",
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
    let newer = version(latest)? > version(VERSION)?;
    set("version", format!("Latest: {latest}"));
    let notes = format!(
        "Current: Beta 2.75\nLatest: {latest}\n\n{}",
        text(&v["changelog"])
    );
    if !newer || v["runtime"] != "rust-qt6" || !v["components"].is_object() {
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
            "{notes}\n\nDownload only changed files, install here and restart DBD Companion Overlay?"
        ),
    ) == "1")
}
fn matches(path: &Path, hash: &str) -> bool {
    fs::read(path).is_ok_and(|data| hex::encode(Sha256::digest(&data)) == hash)
}
fn prepare(
    current: &Path,
    next: &Path,
    components: &Value,
    mut fetch: impl FnMut(&str) -> Result<Vec<u8>>,
) -> Result<()> {
    for &name in FILES {
        let hash = text(&components[name]);
        ensure!(
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid checksum for {name}"
        );
        let src = current.join(name);
        let dst = next.join(name);
        fs::create_dir_all(dst.parent().unwrap())?;
        if matches(&src, hash) {
            if fs::hard_link(&src, &dst).is_err() {
                fs::copy(&src, &dst)?;
            }
        } else {
            let asset = format!("patch-{}.zip", name.replace('/', "-"));
            let bytes = fetch(&asset).with_context(|| format!("Could not download {name}"))?;
            let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
            ensure!(archive.len() == 1, "Unexpected patch entries");
            let entry = archive.by_index(0)?;
            ensure!(
                entry.is_file()
                    && !entry.is_symlink()
                    && entry.name() == name.rsplit('/').next().unwrap()
                    && entry.size() <= 128 * 1024 * 1024,
                "Invalid patch for {name}"
            );
            let mut f = fs::File::create_new(&dst)?;
            let len = entry.size();
            ensure!(
                std::io::copy(&mut entry.take(len + 1), &mut f)? == len,
                "Incomplete patch"
            );
            f.sync_all()?;
        }
        ensure!(matches(&dst, hash), "Update checksum mismatch for {name}");
    }
    Ok(())
}
pub fn stage(v: &Value) -> Result<Value> {
    let latest = text(&v["version"]);
    ensure!(
        version(latest)? > version(VERSION)? && v["runtime"] == "rust-qt6",
        "Invalid release"
    );
    let id = uuid::Uuid::parse_str(
        &std::env::var("DBD_UPDATE_SESSION").context("Open DBDCompanionOverlay.exe to update")?,
    )?;
    let current = std::env::current_exe()?.parent().unwrap().to_owned();
    let next = Path::new(".runtime").join(id.to_string());
    fs::create_dir(&next)?;
    let result = (|| -> Result<()> {
        prepare(&current, &next, &v["components"], |asset| {
            let url = text(&v["package_url"]);
            if url.starts_with("https://api.github.com/") {
                let link = text(&v["api_assets"][asset]);
                ensure!(
                    link.starts_with(
                        "https://api.github.com/repos/Werdtuy/DBD_MAP_Overlay/releases/assets/"
                    ),
                    "Invalid update asset"
                );
                services::http("GET", link, None, &services::update_token())
            } else {
                let base = url.rsplit_once('/').context("Invalid update source")?.0;
                ensure!(
                    base == "https://github.com/Werdtuy/DBD_MAP_Overlay/releases/download/latest-beta",
                    "Unexpected release channel"
                );
                services::http("GET", &format!("{base}/{asset}"), None, "")
            }
        })?;
        let status = std::process::Command::new(next.canonicalize()?.join("companion.exe"))
            .args(["--check-runtime", latest])
            .status()?;
        ensure!(
            status.success(),
            "The new version failed its startup check. Your current version is unchanged."
        );
        save(
            &next.join("ready.json"),
            &json!({"version":latest,"runtime":"rust-qt6","packaging":"bootstrap-v1","active":id.to_string(),"components":v["components"]}),
        )?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&next);
    }
    result?;
    Ok(json!(latest))
}
#[test]
fn changed_files_only() -> Result<()> {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let mut hashes = json!({});
    for &f in FILES {
        let path = dir.join(f);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, b"old")?;
        hashes[f] = json!(hex::encode(Sha256::digest(if f == "companion.exe" {
            b"new"
        } else {
            b"old"
        })));
    }
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    zip.start_file("companion.exe", zip::write::SimpleFileOptions::default())?;
    zip.write_all(b"new")?;
    let data = zip.finish()?.into_inner();
    let mut count = 0;
    prepare(&dir, &dir.join("next"), &hashes, |asset| {
        assert_eq!(asset, "patch-companion.exe.zip");
        count += 1;
        Ok(data.clone())
    })?;
    assert_eq!(count, 1);
    assert_eq!(fs::read(dir.join("next/companion.exe"))?, b"new");
    hashes["companion.exe"] = json!("0".repeat(64));
    assert!(prepare(&dir, &dir.join("fail"), &hashes, |_| Ok(data.clone())).is_err());
    assert_eq!(fs::read(dir.join("companion.exe"))?, b"old");
    fs::remove_dir_all(dir)?;
    Ok(())
}
