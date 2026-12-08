use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use komaros_core::error::{KomarError, Result};
use komaros_core::paths::AppPaths;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub format_version: u32,
    pub created_at: String,
    pub product_version: String,
    pub includes_models: bool,
    pub files: Vec<FileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupInfo {
    pub path: String,
    pub size_bytes: u64,
    pub files: usize,
    pub includes_models: bool,
    pub created_at: String,
}

const CONFIRM_RESTORE: &str = "RESTORE-KOMAROS";

/// Create a zip with configuration, database, secrets, skills, plugins and
/// (optionally) models. A manifest with per-file SHA-256 is written first.
pub fn create(paths: &AppPaths, dest: &Path, include_models: bool) -> Result<BackupInfo> {
    paths.ensure()?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut entries: Vec<(PathBuf, String)> = vec![];
    if paths.config_file.exists() {
        entries.push((paths.config_file.clone(), "komaros.toml".into()));
    }
    for suffix in [
        "komaros.db",
        "komaros.db-wal",
        "komaros.db-shm",
        "secrets.enc",
        "secrets.key",
    ] {
        let p = paths.home.join(suffix);
        if p.exists() {
            entries.push((p, suffix.to_string()));
        }
    }
    for (dir, prefix) in [
        (&paths.skills_dir, "skills"),
        (&paths.plugins_dir, "plugins"),
        (&paths.workspace_dir, "workspace"),
    ] {
        collect_files(dir, prefix, &mut entries)?;
    }
    if include_models {
        collect_files(&paths.models_dir, "models", &mut entries)?;
    }

    let mut manifest = BackupManifest {
        format_version: 1,
        created_at: chrono::Utc::now().to_rfc3339(),
        product_version: komaros_core::VERSION.into(),
        includes_models: include_models,
        files: vec![],
    };

    let file = File::create(dest)?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for (source, name) in &entries {
        let mut data = Vec::new();
        File::open(source)?.read_to_end(&mut data)?;
        let mut hasher = Sha256::new();
        hasher.update(&data);
        manifest.files.push(FileEntry {
            path: name.clone(),
            size: data.len() as u64,
            sha256: hex::encode(hasher.finalize()),
        });
        zip.start_file(name, options)
            .map_err(|e| KomarError::Storage(format!("zip: {e}")))?;
        zip.write_all(&data)?;
    }

    let manifest_json = serde_json::to_vec_pretty(&manifest)?;
    zip.start_file("manifest.json", options)
        .map_err(|e| KomarError::Storage(format!("zip: {e}")))?;
    zip.write_all(&manifest_json)?;
    zip.finish()
        .map_err(|e| KomarError::Storage(format!("zip: {e}")))?;

    let size = std::fs::metadata(dest)?.len();
    Ok(BackupInfo {
        path: dest.display().to_string(),
        size_bytes: size,
        files: manifest.files.len(),
        includes_models: include_models,
        created_at: manifest.created_at,
    })
}

fn collect_files(dir: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in walkdir_lite(dir)? {
        let rel = entry
            .strip_prefix(dir)
            .map_err(|_| KomarError::Internal("backup path escaped its root".into()))?;
        let name = format!("{prefix}/{}", rel.to_string_lossy().replace('\\', "/"));
        out.push((entry.clone(), name));
    }
    Ok(())
}

/// Small recursive walker (avoids another dependency in this crate).
fn walkdir_lite(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current)? {
            let entry = entry?;
            let path = entry.path();
            let meta = entry.metadata()?;
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                out.push(path);
            }
        }
    }
    Ok(out)
}

pub fn inspect(archive: &Path) -> Result<BackupManifest> {
    let file = File::open(archive)?;
    let mut zip = ZipArchive::new(file).map_err(|e| KomarError::Storage(format!("zip: {e}")))?;
    let mut manifest = zip
        .by_name("manifest.json")
        .map_err(|_| KomarError::BadRequest("archive has no manifest.json".into()))?;
    let mut raw = String::new();
    manifest.read_to_string(&mut raw)?;
    let parsed: BackupManifest = serde_json::from_str(&raw)?;
    Ok(parsed)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreInfo {
    pub restored_files: usize,
    pub safety_backup: Option<String>,
    pub skipped: Vec<String>,
}

/// Restore an archive into the KomarOS home. A safety copy of the current
/// config/database is made first. Requires the exact confirmation token.
pub fn restore(archive: &Path, paths: &AppPaths, confirmation: &str) -> Result<RestoreInfo> {
    if confirmation != CONFIRM_RESTORE {
        return Err(KomarError::PermissionDenied(format!(
            "restore requires confirmation {CONFIRM_RESTORE:?}"
        )));
    }
    let manifest = inspect(archive)?;
    if manifest.format_version != 1 {
        return Err(KomarError::Unsupported(format!(
            "backup format {} is not supported",
            manifest.format_version
        )));
    }

    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let safety_dir = paths.backups_dir.join(format!("pre-restore-{stamp}"));
    std::fs::create_dir_all(&safety_dir)?;
    for name in ["komaros.toml", "komaros.db", "secrets.enc", "secrets.key"] {
        let src = paths.home.join(name);
        if src.exists() {
            std::fs::copy(&src, safety_dir.join(name))?;
        }
    }

    let file = File::open(archive)?;
    let mut zip = ZipArchive::new(file).map_err(|e| KomarError::Storage(format!("zip: {e}")))?;
    let mut restored = 0usize;
    let mut skipped = vec![];
    for idx in 0..zip.len() {
        let mut entry = zip
            .by_index(idx)
            .map_err(|e| KomarError::Storage(format!("zip entry: {e}")))?;
        let Some(name) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            skipped.push("entry with unsafe path".into());
            continue;
        };
        let name_str = name.to_string_lossy().replace('\\', "/");
        if name_str == "manifest.json" {
            continue;
        }
        let Some(expected) = manifest.files.iter().find(|f| f.path == name_str) else {
            skipped.push(format!("{name_str}: not listed in manifest"));
            continue;
        };
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        let mut hasher = Sha256::new();
        hasher.update(&data);
        if hex::encode(hasher.finalize()) != expected.sha256 {
            skipped.push(format!("{name_str}: checksum mismatch"));
            continue;
        }
        let target = paths.home.join(&name);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, &data)?;
        restored += 1;
    }
    Ok(RestoreInfo {
        restored_files: restored,
        safety_backup: Some(safety_dir.display().to_string()),
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seeded_home() -> (tempfile::TempDir, AppPaths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path().join("home"));
        paths.ensure().unwrap();
        std::fs::write(&paths.config_file, "version = 1\n").unwrap();
        std::fs::write(paths.home.join("komaros.db"), b"fake database").unwrap();
        std::fs::write(paths.skills_dir.join("readme.md"), b"skill").unwrap();
        std::fs::create_dir_all(paths.plugins_dir.join("p1")).unwrap();
        std::fs::write(paths.plugins_dir.join("p1").join("run.sh"), b"echo hi").unwrap();
        (dir, paths)
    }

    #[test]
    fn backup_and_restore_roundtrip() {
        let (dir, paths) = seeded_home();
        let archive = dir.path().join("backup.zip");
        let info = create(&paths, &archive, false).unwrap();
        assert!(info.files >= 3);
        assert!(!info.includes_models);

        let manifest = inspect(&archive).unwrap();
        assert_eq!(manifest.files.len(), info.files);

        // Damage a file, restore, and check the original content is back.
        std::fs::write(&paths.config_file, "version = 999\n").unwrap();
        let restored = restore(&archive, &paths, CONFIRM_RESTORE).unwrap();
        assert!(restored.restored_files >= 3);
        assert!(restored.safety_backup.is_some());
        assert_eq!(
            std::fs::read_to_string(&paths.config_file).unwrap(),
            "version = 1\n"
        );
        assert_eq!(
            std::fs::read_to_string(paths.plugins_dir.join("p1").join("run.sh")).unwrap(),
            "echo hi"
        );
    }

    #[test]
    fn restore_requires_token() {
        let (dir, paths) = seeded_home();
        let archive = dir.path().join("backup.zip");
        create(&paths, &archive, false).unwrap();
        assert!(restore(&archive, &paths, "yes").is_err());
    }

    #[test]
    fn corrupt_archive_is_rejected() {
        let (dir, paths) = seeded_home();
        let archive = dir.path().join("bad.zip");
        std::fs::write(&archive, b"not a zip").unwrap();
        assert!(inspect(&archive).is_err());
        assert!(restore(&archive, &paths, CONFIRM_RESTORE).is_err());
    }

    #[test]
    fn manifest_lists_hashes() {
        let (dir, paths) = seeded_home();
        let archive = dir.path().join("backup.zip");
        create(&paths, &archive, false).unwrap();
        let manifest = inspect(&archive).unwrap();
        assert!(manifest.files.iter().all(|f| f.sha256.len() == 64));
        assert!(manifest.files.iter().any(|f| f.path == "komaros.toml"));
    }
}
