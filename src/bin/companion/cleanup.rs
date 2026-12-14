use super::*;
use std::{os::windows::fs::MetadataExt, path::PathBuf};
fn collect(root: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if meta.file_attributes() & 0x400 != 0 {
            continue;
        } // Never traverse Windows reparse points
        let path = entry.path();
        if meta.is_dir() {
            collect(&path, files)?;
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
        let interpreter = name
            .strip_prefix("python")
            .and_then(|s| s.split_once('.'))
            .is_some_and(|(v, e)| {
                matches!(e, "dll" | "exe" | "zip")
                    && v.chars()
                        .all(|c| c.is_ascii_digit() || matches!(c, 'w' | 't' | '_'))
            });
        if meta.is_file()
            && (interpreter
                || matches!(
                    ext,
                    "py" | "pyw" | "pyi" | "pyo" | "pyc" | "pyd" | "pyz" | "pyzw"
                )
                || name == "pyvenv.cfg")
        {
            files.push(path);
        }
    }
    Ok(())
}
fn clean(root: &Path, approve: impl FnOnce(&[PathBuf]) -> bool) -> Result<()> {
    let mut files = vec![];
    collect(root, &mut files)?;
    if !files.is_empty() && approve(&files) {
        for file in files {
            fs::remove_file(file)?;
        }
    }
    Ok(())
}
pub fn offer() -> Result<()> {
    let root = std::env::current_dir()?;
    let marker = root.join(".runtime/cleanup-2.62");
    // The legacy archive's dedicated folder only. Never recurse through a shared Downloads or Desktop.
    if marker.exists()
        || !root.ends_with("DBDCompanionOverlay")
        || !root.join("config/migration-backup-2.61").is_dir()
    {
        return Ok(());
    }
    clean(&root, |files| {
        let list = files
            .iter()
            .take(10)
            .map(|p| p.strip_prefix(&root).unwrap().display().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        q(
            "confirm",
            "Remove Python files?",
            format!(
                "Permanently delete all {} Python files under {} including custom scripts and plugins?\n\n{}\n\nChoose No to keep them.",
                files.len(),
                root.display(),
                list
            ),
        ) == "1"
    })?;
    fs::write(marker, b"checked")?;
    Ok(())
}
#[test]
fn isolated_cleanup() -> Result<()> {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let cache = dir.join("plugins/__pycache__");
    fs::create_dir_all(&cache)?;
    let paths = [
        "main.PY",
        "plugins/test.pyw",
        "plugins/__pycache__/test.pyc",
        "python311.dll",
        "module.pyd",
        "python.exe",
    ];
    let keep = [
        "settings.json",
        "license.json",
        "python_notes.txt",
        "map.png",
        "plugins/other.dll",
    ];
    for f in paths.iter().chain(keep.iter()) {
        fs::write(dir.join(f), "fixture")?;
    }
    clean(&dir, |_| false)?;
    assert!(paths.iter().all(|f| dir.join(f).exists()));
    clean(&dir, |files| {
        assert_eq!(files.len(), paths.len());
        true
    })?;
    assert!(paths.iter().all(|f| !dir.join(f).exists()));
    for f in keep {
        fs::remove_file(dir.join(f))?;
    }
    fs::remove_dir(cache)?;
    fs::remove_dir(dir.join("plugins"))?;
    fs::remove_dir(dir)?;
    Ok(())
}
