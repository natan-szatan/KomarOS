//! Integration tests for the GitHub Releases update source.
//!
//! Everything runs against a local mock HTTP server; the real endpoint is only
//! used at runtime. `KOMAROS_GITHUB_API` is process-global, so tests that set it
//! take a shared lock.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use komaros_sys::updates::{
    channel_accepts, check, check_github, check_github_prefixed, release_version, select_release,
    select_release_for, verify_ed25519, GhRelease, UpdateFeed,
};
use ring::signature::KeyPair;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;
static ENV_LOCK: Mutex<()> = Mutex::new(());

fn keypair() -> (ring::signature::Ed25519KeyPair, String) {
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let keypair = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let public = B64.encode(keypair.public_key().as_ref());
    (keypair, public)
}

fn release(tag: &str, prerelease: bool, draft: bool) -> GhRelease {
    GhRelease {
        tag_name: tag.into(),
        name: tag.into(),
        draft,
        prerelease,
        body: String::new(),
        assets: vec![],
    }
}

/// Bind a listener and return it with its base URL. Keeping the listener lets
/// the caller build absolute asset URLs before the server starts.
fn listener_and_base() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, format!("http://127.0.0.1:{port}"))
}

/// Serve `requests` connections. `handler` receives the request path and
/// returns (status, body). Stops after `requests` connections or 20 seconds.
fn serve(
    listener: TcpListener,
    handler: impl Fn(&str) -> (u16, Vec<u8>) + Send + 'static,
    requests: usize,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut handled = 0;
        while handled < requests && Instant::now() < deadline {
            match listener.accept() {
                Ok((mut socket, _)) => {
                    socket.set_read_timeout(Some(Duration::from_secs(2))).ok();
                    let mut buf = [0u8; 8192];
                    let n = socket.read(&mut buf).unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let (status, body) = handler(&path);
                    let header = format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nETag: \"etag-1\"\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(header.as_bytes());
                    let _ = socket.write_all(&body);
                    handled += 1;
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    })
}

#[test]
fn version_and_channel_selection() {
    assert_eq!(release_version("v1.2.3"), "1.2.3");
    assert_eq!(release_version("1.2.3"), "1.2.3");

    let releases = vec![
        release("v0.2.0", false, false),
        release("v0.3.0-rc1", true, false),
        release("v0.4.0-nightly", true, false),
        release("v0.9.0", false, true), // draft is ignored
    ];
    assert_eq!(
        select_release(&releases, "stable").unwrap().tag_name,
        "v0.2.0"
    );
    assert_eq!(
        select_release(&releases, "beta").unwrap().tag_name,
        "v0.3.0-rc1"
    );
    assert_eq!(
        select_release(&releases, "nightly").unwrap().tag_name,
        "v0.4.0-nightly"
    );
    assert!(!channel_accepts(
        "stable",
        &release("v0.3.0-rc1", true, false)
    ));
    assert!(channel_accepts("beta", &release("v0.3.0-rc1", true, false)));
}

#[test]
fn server_release_tags_are_selected_with_prefix() {
    assert_eq!(release_version("server-v0.3.4"), "0.3.4");
    assert_eq!(release_version("server-0.3.4"), "0.3.4");
    let releases = vec![
        release("v0.9.0", false, false),
        release("server-v0.3.3", true, false),
        release("server-v0.3.4", true, false),
    ];
    assert_eq!(
        select_release_for(&releases, "beta", "server-v")
            .unwrap()
            .tag_name,
        "server-v0.3.4"
    );
    assert_eq!(
        select_release(&releases, "beta").unwrap().tag_name,
        "v0.9.0"
    );
}

#[test]
fn github_check_accepts_server_tag_with_manifest_version() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (pair, public) = keypair();
    let (listener, base) = listener_and_base();
    let manifest = format!(
        r#"{{"version":"0.3.4","channel":"beta","notes":"server","url":"{base}/komaros_0.3.4_amd64.deb","sha256":"{}"}}"#,
        "c".repeat(64)
    );
    let signature = B64.encode(pair.sign(manifest.as_bytes()).as_ref());
    let releases = format!(
        r#"[{{"tag_name":"server-v0.3.4","name":"server-v0.3.4","draft":false,"prerelease":true,"body":"notes","assets":[{{"name":"update-manifest.json","browser_download_url":"{base}/manifest.json"}},{{"name":"update-manifest.json.sig","browser_download_url":"{base}/manifest.json.sig"}}]}}]"#
    );
    let manifest_for_server = manifest.clone();
    let signature_for_server = signature.clone();
    let releases_for_server = releases.clone();
    let handle = serve(
        listener,
        move |path| {
            if path.starts_with("/repos/") {
                (200, releases_for_server.as_bytes().to_vec())
            } else if path.ends_with(".sig") {
                (200, signature_for_server.as_bytes().to_vec())
            } else {
                (200, manifest_for_server.as_bytes().to_vec())
            }
        },
        3,
    );
    std::env::set_var("KOMAROS_GITHUB_API", &base);
    let check = check_github_prefixed(
        "0.3.3",
        "owner",
        "KomarOS",
        "beta",
        &public,
        None,
        "server-v",
    )
    .unwrap();
    std::env::remove_var("KOMAROS_GITHUB_API");
    let _ = handle.join();
    assert!(check.info.available);
    assert_eq!(check.info.latest, "0.3.4");
    assert!(check.signed);
}

#[test]
fn feed_exposes_the_signed_live_iso() {
    let path = std::env::temp_dir().join(format!(
        "komaros-feed-{}-{}.json",
        std::process::id(),
        Instant::now().elapsed().as_nanos()
    ));
    std::fs::write(
        &path,
        r#"{
          "version": "0.2.0",
          "channel": "stable",
          "url": "https://example.invalid/komaros_0.2.0_amd64.deb",
          "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
          "iso_url": "https://example.invalid/KomarOS-Live-x86_64.iso",
          "iso_sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
        }"#,
    )
    .unwrap();
    let info = check("0.1.2", "stable", path.to_str().unwrap()).unwrap();
    assert!(info.available);
    assert_eq!(
        info.iso_url,
        "https://example.invalid/KomarOS-Live-x86_64.iso"
    );
    assert_eq!(info.iso_sha256, "b".repeat(64));
    let _ = std::fs::remove_file(path);
}

#[test]
fn manifest_validation() {
    let mut feed = UpdateFeed {
        version: "0.2.0".into(),
        channel: "stable".into(),
        notes: String::new(),
        url: "https://example.invalid/komaros.deb".into(),
        sha256: "abc".into(),
        appimage_url: String::new(),
        appimage_sha256: String::new(),
        iso_url: String::new(),
        iso_sha256: String::new(),
    };
    assert!(feed.validate().is_err(), "short checksum must be rejected");
    feed.sha256 = "a".repeat(64);
    assert!(feed.validate().is_ok());
    feed.iso_url = "https://example.invalid/live.iso".into();
    assert!(
        feed.validate().is_err(),
        "an ISO URL without a checksum must be rejected"
    );
    feed.iso_sha256 = "b".repeat(64);
    assert!(feed.validate().is_ok());
    feed.url.clear();
    assert!(feed.validate().is_err(), "missing URL must be rejected");
}

#[test]
fn signature_roundtrip_and_tampering() {
    let (pair, public) = keypair();
    let message = br#"{"version":"0.2.0"}"#;
    let signature = B64.encode(pair.sign(message).as_ref());
    verify_ed25519(message, &signature, &public).unwrap();
    assert!(verify_ed25519(b"tampered", &signature, &public).is_err());
    assert!(verify_ed25519(message, "", &public).is_err());
    let (_, other) = keypair();
    assert!(verify_ed25519(message, &signature, &other).is_err());
}

#[test]
fn github_check_verifies_the_signed_manifest() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (pair, public) = keypair();
    let (listener, base) = listener_and_base();

    let manifest = format!(
        r#"{{"version":"0.2.0","channel":"stable","notes":"faster","url":"{base}/komaros_0.2.0_amd64.deb","sha256":"{}"}}"#,
        "b".repeat(64)
    );
    let signature = B64.encode(pair.sign(manifest.as_bytes()).as_ref());
    let releases = format!(
        r#"[{{"tag_name":"v0.2.0","name":"0.2.0","draft":false,"prerelease":false,"body":"notes","assets":[{{"name":"update-manifest.json","browser_download_url":"{base}/manifest.json"}},{{"name":"update-manifest.json.sig","browser_download_url":"{base}/manifest.json.sig"}}]}}]"#
    );

    let manifest_for_server = manifest.clone();
    let signature_for_server = signature.clone();
    let releases_for_server = releases.clone();
    let handle = serve(
        listener,
        move |path| {
            if path.starts_with("/repos/") {
                (200, releases_for_server.as_bytes().to_vec())
            } else if path.ends_with(".sig") {
                (200, signature_for_server.as_bytes().to_vec())
            } else {
                (200, manifest_for_server.as_bytes().to_vec())
            }
        },
        3,
    );

    std::env::set_var("KOMAROS_GITHUB_API", &base);
    let check = check_github("0.1.0", "owner", "KomarOS", "stable", &public, None).unwrap();
    std::env::remove_var("KOMAROS_GITHUB_API");
    let _ = handle.join();

    assert!(check.info.available);
    assert_eq!(check.info.latest, "0.2.0");
    assert_eq!(check.info.notes, "faster");
    assert!(
        check.signed,
        "signed manifest must report signature_verified"
    );
    assert_eq!(check.etag.as_deref(), Some("\"etag-1\""));
    assert_eq!(check.info.sha256, "b".repeat(64));
}

#[test]
fn github_rate_limit_is_reported() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (listener, base) = listener_and_base();
    let handle = serve(
        listener,
        |_| (429, b"{\"message\":\"rate limited\"}".to_vec()),
        1,
    );
    std::env::set_var("KOMAROS_GITHUB_API", &base);
    let error = check_github("0.1.0", "owner", "KomarOS", "stable", "key", None).unwrap_err();
    std::env::remove_var("KOMAROS_GITHUB_API");
    let _ = handle.join();
    let text = error.to_string();
    assert!(
        text.contains("rate limit") || text.contains("429"),
        "unexpected error: {text}"
    );
}

#[test]
fn unsigned_release_is_rejected() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (_, public) = keypair();
    let releases = r#"[{"tag_name":"v0.2.0","draft":false,"prerelease":false,"assets":[]}]"#;
    let body = releases.as_bytes().to_vec();
    let (listener, base) = listener_and_base();
    let handle = serve(listener, move |_| (200, body.clone()), 1);
    std::env::set_var("KOMAROS_GITHUB_API", &base);
    let error = check_github("0.1.0", "owner", "KomarOS", "stable", &public, None).unwrap_err();
    std::env::remove_var("KOMAROS_GITHUB_API");
    let _ = handle.join();
    assert!(error.to_string().contains("unsigned releases are refused"));
}
