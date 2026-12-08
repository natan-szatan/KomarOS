use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use komaros_core::error::{KomarError, Result};
use komaros_core::paths::AppPaths;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub available: bool,
    pub channel: String,
    pub notes: String,
    pub download_url: String,
    pub sha256: String,
    pub checked_from: String,
}

/// Remote feed format:
/// `{"version":"0.2.0","channel":"stable","notes":"...","url":"https://.../komaros-0.2.0.zip","sha256":"..."}`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateFeed {
    pub version: String,
    #[serde(default = "default_channel")]
    pub channel: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha256: String,
}

fn default_channel() -> String {
    "stable".into()
}

/// Compare dotted versions. Returns true when `candidate` is newer.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    fn parse(v: &str) -> Vec<u64> {
        v.trim_start_matches('v')
            .split(['.', '-', '+'])
            .take(3)
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    }
    let a = parse(current);
    let b = parse(candidate);
    for i in 0..3 {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if y != x {
            return y > x;
        }
    }
    false
}

/// Read a feed from a local path or an https URL. A missing feed is not an
/// error: it means "no update channel configured".
pub fn check(current: &str, channel: &str, feed: &str) -> Result<UpdateInfo> {
    if feed.trim().is_empty() {
        return Ok(UpdateInfo {
            current: current.into(),
            latest: current.into(),
            available: false,
            channel: channel.into(),
            notes: "no update feed configured (updates.channel / KOMAROS_UPDATE_FEED)".into(),
            download_url: String::new(),
            sha256: String::new(),
            checked_from: "none".into(),
        });
    }
    let raw = if feed.starts_with("http://") || feed.starts_with("https://") {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| KomarError::Config(e.to_string()))?;
        let resp = client
            .get(feed)
            .send()
            .map_err(|e| KomarError::Backend(format!("update feed: {e}")))?;
        if !resp.status().is_success() {
            return Err(KomarError::Backend(format!(
                "update feed returned {}",
                resp.status()
            )));
        }
        resp.text()
            .map_err(|e| KomarError::Backend(format!("update feed: {e}")))?
    } else {
        std::fs::read_to_string(feed)
            .map_err(|e| KomarError::Config(format!("cannot read update feed {feed}: {e}")))?
    };
    let parsed: UpdateFeed = serde_json::from_str(&raw)
        .map_err(|e| KomarError::Config(format!("invalid update feed: {e}")))?;
    Ok(UpdateInfo {
        current: current.into(),
        latest: parsed.version.clone(),
        available: is_newer(current, &parsed.version),
        channel: parsed.channel,
        notes: parsed.notes,
        download_url: parsed.url,
        sha256: parsed.sha256,
        checked_from: feed.into(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StagedUpdate {
    pub version: String,
    pub archive: String,
    pub staging_dir: String,
    pub files: Vec<String>,
    pub verified: bool,
}

/// Download an update archive (if `source` is an URL) or copy it, verify its
/// SHA-256, and unpack it into the staging directory. Activation is deliberately
/// separate: replacing a running binary is the package manager's job on Linux
/// and is refused on Windows.
pub fn stage(paths: &AppPaths, source: &str, expected_sha: &str) -> Result<StagedUpdate> {
    let cache = paths.cache_dir.join("updates");
    std::fs::create_dir_all(&cache)?;
    let archive_path: PathBuf = if source.starts_with("http://") || source.starts_with("https://") {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(600))
            .build()
            .map_err(|e| KomarError::Config(e.to_string()))?;
        let mut resp = client
            .get(source)
            .send()
            .map_err(|e| KomarError::Backend(format!("download: {e}")))?;
        if !resp.status().is_success() {
            return Err(KomarError::Backend(format!(
                "download returned {}",
                resp.status()
            )));
        }
        let name = source.rsplit('/').next().unwrap_or("komaros-update.zip");
        let target = cache.join(name);
        let mut file = File::create(&target)?;
        std::io::copy(&mut resp, &mut file)?;
        target
    } else {
        let src = Path::new(source);
        let target = cache.join(
            src.file_name()
                .ok_or_else(|| KomarError::BadRequest("update source has no file name".into()))?,
        );
        std::fs::copy(src, &target)?;
        target
    };

    let actual = sha256_file(&archive_path)?;
    if !expected_sha.is_empty() && !actual.eq_ignore_ascii_case(expected_sha) {
        return Err(KomarError::BadRequest(format!(
            "checksum mismatch: feed says {expected_sha}, file is {actual}"
        )));
    }

    let file = File::open(&archive_path)?;
    let mut zip = ZipArchive::new(file).map_err(|e| KomarError::Storage(format!("zip: {e}")))?;
    let manifest = match zip.by_name("manifest.json") {
        Ok(mut m) => {
            let mut raw = String::new();
            m.read_to_string(&mut raw)?;
            serde_json::from_str::<serde_json::Value>(&raw).ok()
        }
        Err(_) => None,
    };
    let version = manifest
        .as_ref()
        .and_then(|m| m.get("version"))
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();

    let staging = cache.join(format!("staging-{version}"));
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?;
    }
    std::fs::create_dir_all(&staging)?;
    let mut files = vec![];
    for idx in 0..zip.len() {
        let mut entry = zip
            .by_index(idx)
            .map_err(|e| KomarError::Storage(format!("zip entry: {e}")))?;
        let Some(name) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        if name.to_string_lossy() == "manifest.json" {
            continue;
        }
        let target = staging.join(&name);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        std::io::copy(&mut entry, &mut out)?;
        files.push(name.to_string_lossy().to_string());
    }
    Ok(StagedUpdate {
        version,
        archive: archive_path.display().to_string(),
        staging_dir: staging.display().to_string(),
        files,
        verified: !expected_sha.is_empty(),
    })
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn version_comparison() {
        assert!(is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("0.1.9", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("v1.0.0", "1.0.1"));
    }

    #[test]
    fn missing_feed_is_not_an_error() {
        let info = check("0.1.0", "stable", "").unwrap();
        assert!(!info.available);
    }

    #[test]
    fn local_feed_is_parsed() {
        let dir = tempfile::tempdir().unwrap();
        let feed = dir.path().join("feed.json");
        std::fs::write(
            &feed,
            r#"{"version":"0.2.0","channel":"stable","notes":"faster","url":"x.zip","sha256":"abc"}"#,
        )
        .unwrap();
        let info = check("0.1.0", "stable", &feed.display().to_string()).unwrap();
        assert!(info.available);
        assert_eq!(info.latest, "0.2.0");
        assert_eq!(info.notes, "faster");
    }

    #[test]
    fn staging_verifies_and_unpacks() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path().join("home"));
        paths.ensure().unwrap();
        let archive = dir.path().join("komaros-0.2.0.zip");
        {
            let f = File::create(&archive).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            zip.start_file("manifest.json", opts).unwrap();
            zip.write_all(br#"{"version":"0.2.0"}"#).unwrap();
            zip.start_file("bin/komaros", opts).unwrap();
            zip.write_all(b"binary").unwrap();
            zip.finish().unwrap();
        }
        let sha = sha256_file(&archive).unwrap();
        let staged = stage(&paths, &archive.display().to_string(), &sha).unwrap();
        assert_eq!(staged.version, "0.2.0");
        assert!(staged.verified);
        assert!(Path::new(&staged.staging_dir).join("bin/komaros").exists());

        let bad = stage(&paths, &archive.display().to_string(), "deadbeef");
        assert!(bad.is_err(), "checksum mismatch must stop the update");
    }
}
