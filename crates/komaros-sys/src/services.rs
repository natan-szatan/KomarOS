use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::tailscale;
use crate::util::{command_exists, run_command};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceState {
    pub name: String,
    pub display: String,
    pub kind: String,
    pub running: Option<bool>,
    pub detail: String,
    pub controllable: bool,
}

/// Probe the services KomarOS cares about. `running = None` means "could not be
/// determined", which is different from "stopped" and is shown as such.
pub fn detect() -> Vec<ServiceState> {
    let mut out = vec![];

    out.push(ServiceState {
        name: "komarosd".into(),
        display: "KomarOS daemon".into(),
        kind: "komaros".into(),
        running: Some(true),
        detail: format!("this process, pid {}", std::process::id()),
        controllable: true,
    });

    out.push(probe_unit(
        "komaros-power",
        "KomarOS Power Manager",
        "komaros",
    ));

    if let Some(state) = probe_tcp("ollama", "Ollama", "ai", "127.0.0.1", 11434) {
        out.push(state);
    } else {
        out.push(ServiceState {
            name: "ollama".into(),
            display: "Ollama".into(),
            kind: "ai".into(),
            running: Some(false),
            detail: if command_exists("ollama") {
                "installed, not answering on 127.0.0.1:11434".into()
            } else {
                "not installed".into()
            },
            controllable: false,
        });
    }

    let ts = tailscale::status();
    out.push(ServiceState {
        name: "tailscaled".into(),
        display: "Tailscale".into(),
        kind: "network".into(),
        running: Some(ts.running),
        detail: ts.detail,
        controllable: cfg!(target_os = "linux"),
    });

    out
}

fn probe_unit(name: &str, display: &str, kind: &str) -> ServiceState {
    if cfg!(target_os = "linux") && command_exists("systemctl") {
        let out = run_command("systemctl", &["is-active", name], Duration::from_secs(3));
        let state = out.stdout.trim();
        return ServiceState {
            name: name.into(),
            display: display.into(),
            kind: kind.into(),
            running: Some(state == "active"),
            detail: if state.is_empty() {
                "unit not found".into()
            } else {
                state.into()
            },
            controllable: true,
        };
    }
    ServiceState {
        name: name.into(),
        display: display.into(),
        kind: kind.into(),
        running: None,
        detail: "not managed by systemd on this platform".into(),
        controllable: false,
    }
}

fn probe_tcp(name: &str, display: &str, kind: &str, host: &str, port: u16) -> Option<ServiceState> {
    use std::net::{TcpStream, ToSocketAddrs};
    let addr = format!("{host}:{port}");
    let Ok(mut addrs) = addr.to_socket_addrs() else {
        return None;
    };
    let Some(socket) = addrs.next() else {
        return None;
    };
    let open = TcpStream::connect_timeout(&socket, Duration::from_millis(400)).is_ok();
    if open {
        Some(ServiceState {
            name: name.into(),
            display: display.into(),
            kind: kind.into(),
            running: Some(true),
            detail: format!("TCP {addr} is accepting connections"),
            controllable: false,
        })
    } else {
        None
    }
}

const CONTROLLABLE: &[&str] = &["komarosd", "komaros-power", "ollama", "tailscaled"];

/// Start or stop a service. Only the allowlist above can be touched, and on
/// Linux only through systemd.
pub fn control(name: &str, action: &str) -> Result<String, String> {
    if !CONTROLLABLE.contains(&name) {
        return Err(format!("service {name} is not controllable by KomarOS"));
    }
    if !matches!(action, "start" | "stop" | "restart") {
        return Err(format!("unsupported action {action}"));
    }
    if !cfg!(target_os = "linux") || !command_exists("systemctl") {
        return Err(format!(
            "service control requires systemd; {name} must be managed by the platform"
        ));
    }
    let out = run_command("systemctl", &[action, name], Duration::from_secs(30));
    if out.success {
        Ok(format!("systemctl {action} {name}: ok"))
    } else {
        Err(format!(
            "systemctl {action} {name} failed: {}",
            crate::util::truncate(&out.stderr, 300)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_services_without_panicking() {
        let services = detect();
        assert!(services.iter().any(|s| s.name == "komarosd"));
        for s in services {
            if s.running.is_none() {
                assert!(!s.detail.is_empty());
            }
        }
    }

    #[test]
    fn refuses_to_control_unknown_services() {
        assert!(control("sshd", "stop").is_err());
        assert!(control("komarosd", "wipe").is_err());
    }
}
