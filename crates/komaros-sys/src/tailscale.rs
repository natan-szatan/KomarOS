use std::time::Duration;

use komaros_core::resources::TailscaleInfo;

use crate::util::{command_exists, run_command};

/// Detect Tailscale and read its real state.
pub fn status() -> TailscaleInfo {
    if !command_exists("tailscale") {
        return TailscaleInfo {
            installed: false,
            running: false,
            detail: "tailscale CLI not found on PATH".into(),
            ..Default::default()
        };
    }
    let out = run_command("tailscale", &["status", "--json"], Duration::from_secs(6));
    if !out.success {
        let stderr = out.stderr.trim();
        return TailscaleInfo {
            installed: true,
            running: false,
            detail: if stderr.contains("not running") || stderr.contains("stopped") {
                "tailscaled is not running".into()
            } else {
                format!(
                    "tailscale status failed: {}",
                    crate::util::truncate(stderr, 200)
                )
            },
            ..Default::default()
        };
    }
    match parse_status_json(&out.stdout) {
        Ok(info) => info,
        Err(e) => TailscaleInfo {
            installed: true,
            running: true,
            detail: format!("cannot parse tailscale status: {e}"),
            ..Default::default()
        },
    }
}

/// Parse `tailscale status --json`. Extracted separately so it can be tested
/// with a recorded payload.
pub fn parse_status_json(raw: &str) -> Result<TailscaleInfo, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid JSON: {e}"))?;
    let backend_state = value
        .get("BackendState")
        .and_then(|v| v.as_str())
        .unwrap_or("Unknown");
    if backend_state != "Running" {
        return Ok(TailscaleInfo {
            installed: true,
            running: false,
            detail: format!("BackendState={backend_state}"),
            ..Default::default()
        });
    }
    let self_node = value.get("Self").cloned().unwrap_or_default();
    let mut ipv4 = None;
    if let Some(ips) = self_node.get("TailscaleIPs").and_then(|v| v.as_array()) {
        ipv4 = ips
            .iter()
            .filter_map(|v| v.as_str())
            .find(|s| s.contains('.') && !s.contains(':'))
            .map(str::to_string);
    }
    let hostname = self_node
        .get("HostName")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let tailnet = value
        .get("CurrentTailnet")
        .and_then(|t| t.get("Name"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    Ok(TailscaleInfo {
        installed: true,
        running: true,
        ipv4,
        hostname,
        tailnet,
        detail: "connected".into(),
    })
}

/// Activate this machine on the tailnet. Requires an auth key or interactive
/// login; the caller passes the key explicitly and it is never stored in logs.
pub fn up(hostname: &str, auth_key: Option<&str>) -> Result<String, String> {
    if !command_exists("tailscale") {
        return Err("tailscale is not installed".into());
    }
    let mut args = vec!["up", "--hostname", hostname];
    if let Some(key) = auth_key {
        if !key.is_empty() {
            args.push("--auth-key");
            args.push(key);
        }
    }
    let out = run_command("tailscale", &args, Duration::from_secs(60));
    if out.success {
        Ok(out.stdout)
    } else {
        Err(crate::util::truncate(
            if out.stderr.trim().is_empty() {
                &out.stdout
            } else {
                &out.stderr
            },
            500,
        ))
    }
}

/// Install Tailscale using the distribution's official package source.
/// Returned as a plan; nothing is executed here.
pub fn install_plan() -> serde_json::Value {
    #[cfg(target_os = "linux")]
    let steps = vec![
        ("Detect the distribution", "cat /etc/os-release"),
        (
            "Add the official repository key and source",
            "curl -fsSL https://pkgs.tailscale.com/stable/<distro>/<codename>.noarmor.gpg -o /usr/share/keyrings/tailscale-archive-keyring.gpg",
        ),
        ("Update the package index", "apt-get update"),
        ("Install tailscaled", "apt-get install -y tailscale"),
        ("Enable the service", "systemctl enable --now tailscaled"),
        ("Join the tailnet", "tailscale up --hostname komaros"),
    ];
    #[cfg(target_os = "windows")]
    let steps = vec![
        (
            "Download the official installer",
            "https://tailscale.com/download/windows",
        ),
        (
            "Install and sign in",
            "Tailscale MSI installer (manual sign-in required)",
        ),
    ];
    #[cfg(target_os = "macos")]
    let steps = vec![
        (
            "Install from the App Store or the standalone package",
            "https://tailscale.com/download/mac",
        ),
        ("Start Tailscale", "open -a Tailscale"),
    ];
    serde_json::json!({
        "installed": command_exists("tailscale"),
        "steps": steps.iter().map(|(label, cmd)| serde_json::json!({"label": label, "command": cmd})).collect::<Vec<_>>(),
        "notes": [
            "No port forwarding and no public IP are required.",
            "The panel binds to 127.0.0.1 unless server.tailscale_bind is enabled.",
            "Never expose the panel to the public Internet without authentication."
        ],
        "official_docs": "https://tailscale.com/download"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_running_status() {
        let raw = r#"{
            "BackendState": "Running",
            "Self": {
                "HostName": "komaros",
                "TailscaleIPs": ["100.101.102.103", "fd7a:115c:a1e0::1"]
            },
            "CurrentTailnet": {"Name": "example.ts.net"}
        }"#;
        let info = parse_status_json(raw).unwrap();
        assert!(info.running);
        assert_eq!(info.ipv4.as_deref(), Some("100.101.102.103"));
        assert_eq!(info.hostname.as_deref(), Some("komaros"));
        assert_eq!(info.tailnet.as_deref(), Some("example.ts.net"));
    }

    #[test]
    fn parses_stopped_status() {
        let info = parse_status_json(r#"{"BackendState":"Stopped"}"#).unwrap();
        assert!(!info.running);
        assert!(info.detail.contains("Stopped"));
    }

    #[test]
    fn invalid_json_is_an_error() {
        assert!(parse_status_json("not json").is_err());
    }

    #[test]
    fn install_plan_never_claims_installation() {
        let plan = install_plan();
        assert!(plan["steps"].as_array().unwrap().len() >= 2);
        assert!(plan["notes"][0]
            .as_str()
            .unwrap()
            .contains("port forwarding"));
    }
}
