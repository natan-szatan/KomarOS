use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use komaros_core::error::{KomarError, Result};
use komaros_core::paths::AppPaths;
use ring::signature::{UnparsedPublicKey, ED25519};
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
    /// Live ISO published next to the application package. Empty for older
    /// releases; the live updater then falls back to the release page.
    #[serde(default)]
    pub iso_url: String,
    #[serde(default)]
    pub iso_sha256: String,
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
    #[serde(default)]
    pub appimage_url: String,
    #[serde(default)]
    pub appimage_sha256: String,
    /// Signed Live ISO entry so live media can download and verify a new image
    /// without trusting an unauthenticated checksum file.
    #[serde(default)]
    pub iso_url: String,
    #[serde(default)]
    pub iso_sha256: String,
}

impl UpdateFeed {
    /// Reject manifests that cannot be verified or acted on. A signed manifest
    /// with a malformed checksum is treated as hostile, not as "best effort".
    pub fn validate(&self) -> Result<()> {
        if self.version.trim().is_empty() {
            return Err(KomarError::Config("update manifest has no version".into()));
        }
        if self.url.trim().is_empty() {
            return Err(KomarError::Config(
                "update manifest has no package URL".into(),
            ));
        }
        for (label, value) in [
            ("sha256", &self.sha256),
            ("appimage_sha256", &self.appimage_sha256),
            ("iso_sha256", &self.iso_sha256),
        ] {
            if value.is_empty() {
                continue;
            }
            if value.len() != 64 || !value.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(KomarError::Config(format!(
                    "update manifest has an invalid {label}"
                )));
            }
        }
        if self.sha256.is_empty() && self.appimage_url.is_empty() {
            return Err(KomarError::Config(
                "update manifest has no checksum for any artifact".into(),
            ));
        }
        if !self.iso_url.trim().is_empty() && self.iso_sha256.is_empty() {
            return Err(KomarError::Config(
                "update manifest has an ISO URL without a SHA-256".into(),
            ));
        }
        Ok(())
    }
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
            iso_url: String::new(),
            iso_sha256: String::new(),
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
        iso_url: parsed.iso_url,
        iso_sha256: parsed.iso_sha256,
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

// ---------------------------------------------------------------------------
// GitHub Releases source
// ---------------------------------------------------------------------------

pub const GITHUB_API_DEFAULT: &str = "https://api.github.com";
pub const MANIFEST_ASSET: &str = "update-manifest.json";
pub const MANIFEST_SIG_ASSET: &str = "update-manifest.json.sig";

fn github_api_base() -> String {
    // Tests point this at a local mock server; production uses api.github.com.
    std::env::var("KOMAROS_GITHUB_API").unwrap_or_else(|_| GITHUB_API_DEFAULT.into())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GhAsset {
    pub name: String,
    #[serde(default)]
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GhRelease {
    pub tag_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub assets: Vec<GhAsset>,
}

pub fn release_version(tag: &str) -> String {
    let tag = tag.trim();
    let lower = tag.to_ascii_lowercase();
    for prefix in ["server-v", "server-"] {
        if lower.starts_with(prefix) {
            return tag[prefix.len()..]
                .trim_start_matches(['v', 'V'])
                .to_string();
        }
    }
    tag.trim_start_matches(['v', 'V']).to_string()
}

/// stable: only final tags (no prerelease flag, no -rc/-beta suffix).
/// beta:   prereleases included; nightlies excluded.
/// nightly: prereleases/nightly tags only.
pub fn channel_accepts(channel: &str, release: &GhRelease) -> bool {
    if release.draft {
        return false;
    }
    let tag = release.tag_name.to_ascii_lowercase();
    let nightly = release.prerelease && tag.contains("nightly") || tag.contains("-nightly");
    match channel {
        "nightly" => nightly,
        "beta" => !tag.contains("nightly"),
        _ => !release.prerelease && !tag.contains('-'),
    }
}

pub fn select_release(releases: &[GhRelease], channel: &str) -> Option<GhRelease> {
    select_release_for(releases, channel, "")
}

/// Select the newest release for a channel, optionally restricted to tags with
/// a prefix (for example `server-v` so Server Edition ignores desktop tags).
pub fn select_release_for(
    releases: &[GhRelease],
    channel: &str,
    tag_prefix: &str,
) -> Option<GhRelease> {
    let prefix = tag_prefix.trim().to_ascii_lowercase();
    let mut best: Option<GhRelease> = None;
    for release in releases
        .iter()
        .filter(|r| prefix.is_empty() || r.tag_name.to_ascii_lowercase().starts_with(&prefix))
        .filter(|r| channel_accepts(channel, r))
        .filter(|r| !release_version(&r.tag_name).is_empty())
    {
        match &best {
            None => best = Some(release.clone()),
            Some(current) => {
                if is_newer(
                    &release_version(&current.tag_name),
                    &release_version(&release.tag_name),
                ) {
                    best = Some(release.clone());
                }
            }
        }
    }
    best
}

fn asset_url(release: &GhRelease, name: &str) -> Option<String> {
    release
        .assets
        .iter()
        .find(|a| a.name == name)
        .map(|a| a.browser_download_url.clone())
        .filter(|u| !u.trim().is_empty())
}

pub fn verify_ed25519(message: &[u8], signature_b64: &str, public_key_b64: &str) -> Result<()> {
    let engine = base64::engine::general_purpose::STANDARD;
    let signature = engine
        .decode(signature_b64.trim())
        .map_err(|_| KomarError::BadRequest("update signature is not valid base64".into()))?;
    let key = engine
        .decode(public_key_b64.trim())
        .map_err(|_| KomarError::Config("updates.public_key is not valid base64".into()))?;
    if signature.len() != 64 {
        return Err(KomarError::BadRequest(
            "update signature has the wrong length".into(),
        ));
    }
    if key.len() != 32 {
        return Err(KomarError::Config(
            "updates.public_key must be a 32-byte Ed25519 key".into(),
        ));
    }
    UnparsedPublicKey::new(&ED25519, key)
        .verify(message, &signature)
        .map_err(|_| KomarError::BadRequest("update signature does not match the manifest".into()))
}

fn http_client(timeout: Duration) -> Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| KomarError::Config(e.to_string()))
}

fn fetch_bytes(client: &reqwest::blocking::Client, url: &str) -> Result<Vec<u8>> {
    let resp = client
        .get(url)
        .header(
            "User-Agent",
            format!("KomarOS-updater/{}", komaros_core::VERSION),
        )
        .send()
        .map_err(|e| KomarError::Backend(format!("update download: {e}")))?;
    if !resp.status().is_success() {
        return Err(KomarError::Backend(format!(
            "update download returned {}",
            resp.status()
        )));
    }
    resp.bytes()
        .map(|b| b.to_vec())
        .map_err(|e| KomarError::Backend(format!("update download: {e}")))
}

#[derive(Debug, Clone)]
pub struct GitHubCheck {
    pub info: UpdateInfo,
    pub etag: Option<String>,
    pub not_modified: bool,
    pub releases_seen: usize,
    /// True only when a signed manifest was fetched and its Ed25519 signature
    /// was verified. A JSON feed is never reported as signed.
    pub signed: bool,
}

/// Check GitHub Releases for the configured channel. The release must carry a
/// signed `update-manifest.json`; an unsigned release is refused.
pub fn check_github(
    current: &str,
    owner: &str,
    repo: &str,
    channel: &str,
    public_key: &str,
    etag: Option<&str>,
) -> Result<GitHubCheck> {
    check_github_prefixed(current, owner, repo, channel, public_key, etag, "")
}

/// Like [`check_github`], but only considers release tags starting with
/// `tag_prefix`. Server Edition uses `server-v` to stay on its own release line.
pub fn check_github_prefixed(
    current: &str,
    owner: &str,
    repo: &str,
    channel: &str,
    public_key: &str,
    etag: Option<&str>,
    tag_prefix: &str,
) -> Result<GitHubCheck> {
    if owner.trim().is_empty() || repo.trim().is_empty() {
        return Err(KomarError::Config(
            "updates.repo must be set to owner/repository".into(),
        ));
    }
    let client = http_client(Duration::from_secs(25))?;
    let url = format!(
        "{}/repos/{}/{}/releases?per_page=30",
        github_api_base().trim_end_matches('/'),
        owner.trim(),
        repo.trim()
    );
    let mut request = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header(
            "User-Agent",
            format!("KomarOS-updater/{}", komaros_core::VERSION),
        );
    if let Some(tag) = etag.filter(|t| !t.trim().is_empty()) {
        request = request.header("If-None-Match", tag);
    }
    let resp = request
        .send()
        .map_err(|e| KomarError::Backend(format!("github releases: {e}")))?;
    let status = resp.status();
    let new_etag = resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    if status.as_u16() == 304 {
        return Ok(GitHubCheck {
            info: UpdateInfo {
                current: current.into(),
                latest: current.into(),
                available: false,
                channel: channel.into(),
                notes: "not modified (ETag)".into(),
                download_url: String::new(),
                sha256: String::new(),
                checked_from: url,
                iso_url: String::new(),
                iso_sha256: String::new(),
            },
            etag: new_etag.or_else(|| etag.map(str::to_string)),
            not_modified: true,
            releases_seen: 0,
            signed: false,
        });
    }
    if status.as_u16() == 403 || status.as_u16() == 429 {
        let reset = resp
            .headers()
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("unknown");
        return Err(KomarError::Backend(format!(
            "github rate limit reached (HTTP {}); retry after unix {reset}",
            status.as_u16()
        )));
    }
    if !status.is_success() {
        return Err(KomarError::Backend(format!(
            "github releases returned HTTP {}",
            status.as_u16()
        )));
    }

    let releases: Vec<GhRelease> = resp
        .json()
        .map_err(|e| KomarError::Config(format!("invalid github releases payload: {e}")))?;
    let seen = releases.len();
    let Some(release) = select_release_for(&releases, channel, tag_prefix) else {
        return Ok(GitHubCheck {
            info: UpdateInfo {
                current: current.into(),
                latest: current.into(),
                available: false,
                channel: channel.into(),
                notes: format!("no release for channel {channel}"),
                download_url: String::new(),
                sha256: String::new(),
                checked_from: url,
                iso_url: String::new(),
                iso_sha256: String::new(),
            },
            etag: new_etag,
            not_modified: false,
            releases_seen: seen,
            signed: false,
        });
    };

    let manifest_url = asset_url(&release, MANIFEST_ASSET).ok_or_else(|| {
        KomarError::BadRequest(format!(
            "release {} has no {MANIFEST_ASSET}; unsigned releases are refused",
            release.tag_name
        ))
    })?;
    if public_key.trim().is_empty() {
        return Err(KomarError::Config(
            "updates.public_key is empty: refusing an unverifiable update".into(),
        ));
    }
    let sig_url = asset_url(&release, MANIFEST_SIG_ASSET).ok_or_else(|| {
        KomarError::BadRequest(format!(
            "release {} has no {MANIFEST_SIG_ASSET}; unsigned releases are refused",
            release.tag_name
        ))
    })?;

    let manifest_bytes = fetch_bytes(&client, &manifest_url)?;
    let signature = String::from_utf8(fetch_bytes(&client, &sig_url)?)
        .map_err(|_| KomarError::BadRequest("signature asset is not text".into()))?;
    verify_ed25519(&manifest_bytes, &signature, public_key)?;

    let feed: UpdateFeed = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| KomarError::Config(format!("invalid update manifest: {e}")))?;
    feed.validate()?;
    let version = release_version(&release.tag_name);
    if feed.version != version {
        return Err(KomarError::BadRequest(format!(
            "manifest version {} does not match release tag {}",
            feed.version, release.tag_name
        )));
    }

    let download_url = if feed.url.trim().is_empty() {
        asset_url(&release, "komaros-x86_64.zip").unwrap_or_default()
    } else {
        feed.url.clone()
    };
    Ok(GitHubCheck {
        info: UpdateInfo {
            current: current.into(),
            latest: feed.version.clone(),
            available: is_newer(current, &feed.version),
            channel: if feed.channel.is_empty() {
                channel.into()
            } else {
                feed.channel.clone()
            },
            notes: if feed.notes.is_empty() {
                release.body
            } else {
                feed.notes.clone()
            },
            download_url,
            sha256: feed.sha256.clone(),
            checked_from: manifest_url,
            iso_url: feed.iso_url.clone(),
            iso_sha256: feed.iso_sha256.clone(),
        },
        etag: new_etag,
        not_modified: false,
        releases_seen: seen,
        signed: true,
    })
}

/// Check using the persisted configuration. `source = "github"` refuses
/// unsigned releases; `source = "feed"` keeps the original JSON feed path.
pub fn check_with_config(
    current: &str,
    cfg: &komaros_core::config::UpdateConfig,
) -> Result<GitHubCheck> {
    if cfg.source.eq_ignore_ascii_case("github") {
        let (owner, repo) = cfg
            .repo
            .split_once('/')
            .ok_or_else(|| KomarError::Config("updates.repo must be owner/repository".into()))?;
        return check_github_prefixed(
            current,
            owner,
            repo,
            &cfg.channel,
            &cfg.public_key,
            None,
            &cfg.tag_prefix,
        );
    }
    let feed = if !cfg.feed.trim().is_empty() {
        cfg.feed.clone()
    } else {
        std::env::var("KOMAROS_UPDATE_FEED").unwrap_or_default()
    };
    let info = check(current, &cfg.channel, &feed)?;
    Ok(GitHubCheck {
        info,
        etag: None,
        not_modified: false,
        releases_seen: 0,
        signed: false,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadedUpdate {
    pub version: String,
    pub path: String,
    pub sha256: String,
}

/// Download the artifact named in an update check and verify its checksum.
pub fn download_verified(paths: &AppPaths, info: &UpdateInfo) -> Result<DownloadedUpdate> {
    if info.download_url.trim().is_empty() {
        return Err(KomarError::BadRequest("update has no download URL".into()));
    }
    if info.sha256.len() != 64 || !info.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(KomarError::BadRequest(
            "update has no valid SHA-256; refusing to download".into(),
        ));
    }
    let cache = paths.cache_dir.join("updates");
    std::fs::create_dir_all(&cache)?;
    let name = info
        .download_url
        .rsplit('/')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or("komaros-update.deb")
        .to_string();
    let target = cache.join(format!("{}-{}", info.latest, name));
    let client = http_client(Duration::from_secs(900))?;
    let mut resp = client
        .get(&info.download_url)
        .header(
            "User-Agent",
            format!("KomarOS-updater/{}", komaros_core::VERSION),
        )
        .send()
        .map_err(|e| KomarError::Backend(format!("update download: {e}")))?;
    if !resp.status().is_success() {
        return Err(KomarError::Backend(format!(
            "update download returned HTTP {}",
            resp.status()
        )));
    }
    let mut file = File::create(&target)?;
    std::io::copy(&mut resp, &mut file)?;
    let actual = sha256_file(&target)?;
    if !actual.eq_ignore_ascii_case(&info.sha256) {
        let _ = std::fs::remove_file(&target);
        return Err(KomarError::BadRequest(format!(
            "checksum mismatch: expected {}, downloaded {}",
            info.sha256, actual
        )));
    }
    Ok(DownloadedUpdate {
        version: info.latest.clone(),
        path: target.display().to_string(),
        sha256: actual,
    })
}

#[cfg(target_os = "linux")]
fn wait_for_health_version(port: u16, seconds: u64, expected_version: Option<&str>) -> bool {
    let client = match http_client(Duration::from_secs(3)) {
        Ok(c) => c,
        Err(_) => return false,
    };
    let url = format!("http://127.0.0.1:{port}/healthz");
    for _ in 0..(seconds * 2) {
        if let Ok(resp) = client.get(&url).send() {
            if resp.status().is_success() {
                match expected_version {
                    None => return true,
                    Some(expected) => {
                        if let Ok(text) = resp.text() {
                            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                                if value.get("version").and_then(|v| v.as_str()) == Some(expected) {
                                    return true;
                                }
                            }
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    false
}

#[cfg(target_os = "linux")]
fn wait_for_health(port: u16, seconds: u64) -> bool {
    wait_for_health_version(port, seconds, None)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyResult {
    pub version: String,
    pub backup_dir: String,
    pub health_ok: bool,
}

#[cfg(target_os = "linux")]
fn restore_binaries(backup: &Path) -> Result<()> {
    for name in ["komarosd", "komaros"] {
        let saved = backup.join(name);
        if saved.exists() {
            std::fs::copy(&saved, Path::new("/usr/bin").join(name))?;
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn append_history(paths: &AppPaths, entry: &serde_json::Value) {
    use std::io::Write as _;
    let path = paths.home.join("update-history.jsonl");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{entry}");
    }
}

/// Server Edition runs separate units (komaros-api etc.) instead of the
/// desktop `komaros.service`; detect that from the active configuration.
#[cfg(target_os = "linux")]
fn is_server_install(paths: &AppPaths) -> bool {
    if let Ok(cfg) = komaros_core::config::Config::load_or_default(&paths.config_file) {
        if cfg.edition.eq_ignore_ascii_case("server") {
            return true;
        }
    }
    crate::util::run_command(
        "systemctl",
        &["is-enabled", "komaros-api.service"],
        Duration::from_secs(5),
    )
    .success
}

#[cfg(target_os = "linux")]
fn restart_services(server: bool) {
    if server {
        // Do not restart komaros-display.service here: an admin may be updating
        // from a login shell on tty1 and the login lives in that unit's cgroup.
        for unit in [
            "komaros-ai-cpu.service",
            "komaros-ai-gpu.service",
            "komaros-agent-cpu.service",
            "komaros-agent-gpu.service",
            "komaros-battery-manager.service",
            "komaros-hardware-monitor.service",
            "komaros-api.service",
        ] {
            let verb = if unit == "komaros-api.service" {
                "restart"
            } else {
                "try-restart"
            };
            let _ = crate::util::run_command("systemctl", &[verb, unit], Duration::from_secs(120));
        }
    } else {
        let _ = crate::util::run_command(
            "systemctl",
            &["restart", "komaros.service"],
            Duration::from_secs(120),
        );
    }
}

/// Install a verified .deb. Requires root. Keeps the previous binaries and
/// restores them (with a service restart) when the health check fails.
#[cfg(target_os = "linux")]
pub fn apply_deb(
    paths: &AppPaths,
    deb_path: &Path,
    expected_sha: &str,
    port: u16,
) -> Result<ApplyResult> {
    apply_deb_inner(paths, deb_path, expected_sha, port, None)
}

/// Like [`apply_deb`], but also requires `/healthz` to report
/// `expected_version` after the restart before the update is accepted.
#[cfg(target_os = "linux")]
pub fn apply_deb_checked(
    paths: &AppPaths,
    deb_path: &Path,
    expected_sha: &str,
    port: u16,
    expected_version: &str,
) -> Result<ApplyResult> {
    apply_deb_inner(
        paths,
        deb_path,
        expected_sha,
        port,
        Some(expected_version),
    )
}

#[cfg(target_os = "linux")]
fn apply_deb_inner(
    paths: &AppPaths,
    deb_path: &Path,
    expected_sha: &str,
    port: u16,
    expected_version: Option<&str>,
) -> Result<ApplyResult> {
    let whoami = crate::util::run_command("id", &["-u"], Duration::from_secs(5));
    if whoami.stdout.trim() != "0" {
        return Err(KomarError::BadRequest(
            "installing an update requires root: sudo komaros update --install".into(),
        ));
    }
    let actual = sha256_file(deb_path)?;
    if !actual.eq_ignore_ascii_case(expected_sha) {
        return Err(KomarError::BadRequest(
            "refusing to install an artifact with a mismatched checksum".into(),
        ));
    }
    let server = is_server_install(paths);
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let backup = paths.home.join("backups").join(format!("update-{stamp}"));
    std::fs::create_dir_all(&backup)?;
    for name in ["komarosd", "komaros"] {
        let bin = Path::new("/usr/bin").join(name);
        if bin.exists() {
            std::fs::copy(&bin, backup.join(name))?;
        }
    }

    let deb = deb_path
        .to_str()
        .ok_or_else(|| KomarError::BadRequest("package path is not UTF-8".into()))?;
    let install = crate::util::run_command(
        "env",
        &[
            "DEBIAN_FRONTEND=noninteractive",
            "apt-get",
            "install",
            "-y",
            "--allow-downgrades",
            "--no-install-recommends",
            deb,
        ],
        Duration::from_secs(900),
    );
    if !install.success {
        restore_binaries(&backup)?;
        return Err(KomarError::Backend(format!(
            "package installation failed: {}",
            install.summary()
        )));
    }
    restart_services(server);
    let health_ok = wait_for_health_version(port, 60, expected_version);
    let version = expected_version.unwrap_or_default().to_string();
    let result = ApplyResult {
        version: version.clone(),
        backup_dir: backup.display().to_string(),
        health_ok,
    };
    append_history(
        paths,
        &serde_json::json!({
            "action": "apply",
            "edition": if server { "server" } else { "desktop" },
            "version": version,
            "backup": result.backup_dir,
            "health_ok": health_ok,
            "at": stamp,
        }),
    );
    if !health_ok {
        restore_binaries(&backup)?;
        restart_services(server);
        return Err(KomarError::Backend(format!(
            "update installed but the health check failed{}; previous binaries restored",
            expected_version
                .map(|v| format!(" (expected version {v})"))
                .unwrap_or_default()
        )));
    }
    Ok(result)
}

#[cfg(not(target_os = "linux"))]
pub fn apply_deb(
    _paths: &AppPaths,
    _deb_path: &Path,
    _expected_sha: &str,
    _port: u16,
) -> Result<ApplyResult> {
    Err(KomarError::BadRequest(
        "installing packages is only supported on Linux".into(),
    ))
}

#[cfg(not(target_os = "linux"))]
pub fn apply_deb_checked(
    _paths: &AppPaths,
    _deb_path: &Path,
    _expected_sha: &str,
    _port: u16,
    _expected_version: &str,
) -> Result<ApplyResult> {
    Err(KomarError::BadRequest(
        "installing packages is only supported on Linux".into(),
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollbackResult {
    pub restored_from: String,
    pub health_ok: bool,
}

#[cfg(target_os = "linux")]
pub fn rollback(paths: &AppPaths, port: u16) -> Result<RollbackResult> {
    let backups = paths.home.join("backups");
    let mut newest: Option<PathBuf> = None;
    if let Ok(entries) = std::fs::read_dir(&backups) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir()
                && path
                    .file_name()
                    .map(|n| n.to_string_lossy().starts_with("update-"))
                    .unwrap_or(false)
            {
                newest = Some(match newest {
                    None => path,
                    Some(current) => {
                        if path > current {
                            path
                        } else {
                            current
                        }
                    }
                });
            }
        }
    }
    let Some(backup) = newest else {
        return Err(KomarError::BadRequest(
            "no update backup available to roll back to".into(),
        ));
    };
    let server = is_server_install(paths);
    restore_binaries(&backup)?;
    restart_services(server);
    let health_ok = wait_for_health(port, 30);
    append_history(
        paths,
        &serde_json::json!({
            "action": "rollback",
            "edition": if server { "server" } else { "desktop" },
            "from": backup.display().to_string(),
            "health_ok": health_ok,
        }),
    );
    Ok(RollbackResult {
        restored_from: backup.display().to_string(),
        health_ok,
    })
}

#[cfg(not(target_os = "linux"))]
pub fn rollback(_paths: &AppPaths, _port: u16) -> Result<RollbackResult> {
    Err(KomarError::BadRequest(
        "rollback is only supported on Linux".into(),
    ))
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
