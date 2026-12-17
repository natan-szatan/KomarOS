//! `komaros update ...` commands.
//!
//! check    -> asks the configured source (GitHub Releases or a JSON feed)
//! download -> downloads and verifies the artifact (SHA-256 from a signed manifest)
//! apply    -> installs the verified .deb as root, with a health check and rollback
//! rollback -> restores the previous binaries from the last update backup

use std::path::{Path, PathBuf};

use komaros_core::config::Config;
use komaros_core::paths::AppPaths;
use komaros_sys::updates;

fn config(paths: &AppPaths) -> Config {
    Config::load_or_default(&paths.config_file).unwrap_or_default()
}

fn status_path(paths: &AppPaths) -> PathBuf {
    paths.home.join("update-status.json")
}

fn download_path(paths: &AppPaths) -> PathBuf {
    paths.home.join("update-download.json")
}

fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let body = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(path, body).map_err(|e| e.to_string())?;
    // Root may run `komaros update --install`, while the periodic updater
    // service runs as the `komaros` user. The parent directory is 0750, so
    // make the status files writable by that service too.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o666));
    }
    Ok(())
}

/// Query the update source and persist the result for the panel and the timer.
pub fn check(paths: &AppPaths) -> Result<(), String> {
    paths.ensure().map_err(|e| e.to_string())?;
    let config = config(paths);
    let result = updates::check_with_config(komaros_core::VERSION, &config.updates)
        .map_err(|e| e.to_string())?;
    let info = result.info.clone();
    let state = serde_json::json!({
        "current": info.current,
        "latest": info.latest,
        "available": info.available,
        "channel": info.channel,
        "notes": info.notes,
        "download_url": info.download_url,
        "sha256": info.sha256,
        "iso_url": info.iso_url,
        "iso_sha256": info.iso_sha256,
        "checked_from": info.checked_from,
        "source": config.updates.source,
        "signature_verified": result.signed,
        "not_modified": result.not_modified,
        "checked_at": chrono::Utc::now().to_rfc3339(),
    });
    write_json(&status_path(paths), &state)?;

    if info.available {
        println!(
            "update available: {} -> {} (channel {})",
            info.current, info.latest, info.channel
        );
        if !info.notes.is_empty() {
            println!("{}", info.notes);
        }
        println!(
            "signature verified: {}",
            if result.signed { "yes" } else { "no" }
        );
    } else {
        println!(
            "no newer version (current {}, channel {})",
            info.current, info.channel
        );
    }
    println!("status written to {}", status_path(paths).display());
    Ok(())
}

/// Download and verify the artifact announced by the last successful check.
pub fn download(paths: &AppPaths) -> Result<(), String> {
    paths.ensure().map_err(|e| e.to_string())?;
    let raw = std::fs::read_to_string(status_path(paths))
        .map_err(|_| "run `komaros update --check` first".to_string())?;
    let state: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    if state.get("available").and_then(|v| v.as_bool()) != Some(true) {
        println!("no update available to download");
        return Ok(());
    }
    let info = updates::UpdateInfo {
        current: state["current"].as_str().unwrap_or_default().to_string(),
        latest: state["latest"].as_str().unwrap_or_default().to_string(),
        available: true,
        channel: state["channel"].as_str().unwrap_or_default().to_string(),
        notes: state["notes"].as_str().unwrap_or_default().to_string(),
        download_url: state["download_url"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        sha256: state["sha256"].as_str().unwrap_or_default().to_string(),
        checked_from: state["checked_from"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        iso_url: state["iso_url"].as_str().unwrap_or_default().to_string(),
        iso_sha256: state["iso_sha256"].as_str().unwrap_or_default().to_string(),
    };
    let downloaded = updates::download_verified(paths, &info).map_err(|e| e.to_string())?;
    let record = serde_json::json!({
        "version": downloaded.version,
        "path": downloaded.path,
        "sha256": downloaded.sha256,
        "downloaded_at": chrono::Utc::now().to_rfc3339(),
    });
    write_json(&download_path(paths), &record)?;
    println!(
        "downloaded {} (sha256 verified) to {}",
        downloaded.version, downloaded.path
    );
    Ok(())
}

/// Install the verified artifact. Requires root on Linux.
pub fn apply(paths: &AppPaths) -> Result<(), String> {
    let raw = std::fs::read_to_string(download_path(paths))
        .map_err(|_| "no downloaded update; run `komaros update --download` first".to_string())?;
    let state: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let file = state["path"]
        .as_str()
        .ok_or_else(|| "download record has no path".to_string())?;
    let sha = state["sha256"]
        .as_str()
        .ok_or_else(|| "download record has no checksum".to_string())?;
    if !Path::new(file).exists() {
        return Err(format!("downloaded artifact is missing: {file}"));
    }
    let config = config(paths);
    let version = state["version"].as_str().unwrap_or_default();
    let result = if version.is_empty() {
        updates::apply_deb(paths, Path::new(file), sha, config.server.port)
    } else {
        updates::apply_deb_checked(paths, Path::new(file), sha, config.server.port, version)
    }
    .map_err(|e| e.to_string())?;
    println!(
        "update installed{}; health ok: {}",
        if result.version.is_empty() {
            String::new()
        } else {
            format!(" ({})", result.version)
        },
        result.health_ok
    );
    println!("previous binaries: {}", result.backup_dir);
    println!("rollback: sudo komaros update --rollback");
    Ok(())
}

/// One-shot command for administrators: check, download, verify and install.
pub fn install(paths: &AppPaths) -> Result<(), String> {
    paths.ensure().map_err(|e| e.to_string())?;
    check(paths)?;
    let raw = std::fs::read_to_string(status_path(paths))
        .map_err(|_| "update check did not write update-status.json".to_string())?;
    let state: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    if state.get("available").and_then(|v| v.as_bool()) != Some(true) {
        println!(
            "system is up to date ({}); nothing installed",
            state["current"].as_str().unwrap_or("?")
        );
        return Ok(());
    }
    download(paths)?;
    apply(paths)
}

/// Restore the binaries saved before the last update.
pub fn rollback(paths: &AppPaths) -> Result<(), String> {
    let config = config(paths);
    let result = updates::rollback(paths, config.server.port).map_err(|e| e.to_string())?;
    println!("restored from {}", result.restored_from);
    println!("health ok: {}", result.health_ok);
    Ok(())
}
