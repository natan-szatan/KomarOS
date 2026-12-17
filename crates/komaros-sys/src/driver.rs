use std::time::Duration;

use komaros_core::resources::GpuVendor;
use serde::{Deserialize, Serialize};

use crate::util::{command_exists, run_command, truncate};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriverStep {
    pub label: String,
    pub command: String,
    pub requires_root: bool,
    pub risk: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriverPlan {
    pub vendor: String,
    pub detections: Vec<String>,
    pub current_driver: Option<String>,
    pub steps: Vec<DriverStep>,
    pub backups: Vec<String>,
    pub verification: Vec<String>,
    pub rollback: Vec<DriverStep>,
    pub requires_restart: bool,
    pub automated: bool,
    pub warnings: Vec<String>,
    pub confirmation_token: String,
}

impl DriverPlan {
    pub fn empty(vendor: &str, reason: &str) -> Self {
        Self {
            vendor: vendor.into(),
            detections: vec![],
            current_driver: None,
            steps: vec![],
            backups: vec![],
            verification: vec![],
            rollback: vec![],
            requires_restart: false,
            automated: false,
            warnings: vec![reason.into()],
            confirmation_token: "INSTALL-GPU-DRIVER".into(),
        }
    }
}

/// Build a driver plan. This never installs anything; `execute` is a separate,
/// explicitly confirmed operation.
pub fn plan(vendor: GpuVendor) -> DriverPlan {
    let os = std::env::consts::OS;
    match os {
        "linux" => plan_linux(vendor),
        "windows" => DriverPlan::empty(
            vendor_name(vendor),
            "Automatic GPU driver installation on Windows is intentionally not implemented: \
             vendor installers change system state in ways that cannot be rolled back safely \
             from here. Download the driver from the vendor's official site or Windows Update.",
        ),
        "macos" => DriverPlan::empty(
            vendor_name(vendor),
            "macOS ships its own GPU drivers; there is nothing to install.",
        ),
        _ => DriverPlan::empty(vendor_name(vendor), "Unsupported operating system"),
    }
}

fn vendor_name(vendor: GpuVendor) -> &'static str {
    match vendor {
        GpuVendor::Nvidia => "nvidia",
        GpuVendor::Amd => "amd",
        GpuVendor::Intel => "intel",
        GpuVendor::Apple => "apple",
        GpuVendor::Unknown => "unknown",
    }
}

fn distro() -> (String, String) {
    let text = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let mut id = String::new();
    let mut codename = String::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("ID=") {
            id = v.trim_matches('"').to_ascii_lowercase();
        }
        if let Some(v) = line.strip_prefix("VERSION_CODENAME=") {
            codename = v.trim_matches('"').to_ascii_lowercase();
        }
    }
    // WSL has no GPU driver to install; the host driver is used.
    if std::env::var("WSL_DISTRO_NAME").is_ok() {
        id = format!("{id}-wsl");
    }
    (id, codename)
}

fn plan_linux(vendor: GpuVendor) -> DriverPlan {
    let (id, codename) = distro();
    let mut plan = DriverPlan {
        vendor: vendor_name(vendor).into(),
        detections: vec![format!("distro={id} codename={codename}")],
        current_driver: current_kernel_driver(),
        steps: vec![],
        backups: vec![
            "/etc/apt/sources.list".into(),
            "/etc/apt/sources.list.d".into(),
            "/etc/modprobe.d".into(),
            "/etc/X11/xorg.conf.d".into(),
        ],
        verification: vec![
            "nvidia-smi".into(),
            "glxinfo -B".into(),
            "vulkaninfo --summary".into(),
        ],
        rollback: vec![],
        requires_restart: false,
        automated: false,
        warnings: vec![],
        confirmation_token: "INSTALL-GPU-DRIVER".into(),
    };
    if id.contains("wsl") {
        plan.warnings.push(
            "WSL detected: GPU drivers are installed on Windows, not inside the distribution."
                .into(),
        );
        return plan;
    }

    let apt =
        id.contains("debian") || id.contains("ubuntu") || id.contains("mint") || id.contains("pop");
    let fedora = id.contains("fedora") || id.contains("rhel") || id.contains("centos");
    let arch = id.contains("arch") || id.contains("manjaro");
    plan.automated = apt || fedora || arch;
    if !plan.automated {
        plan.warnings.push(format!(
            "No automated plan for distribution '{id}'. Use the distribution documentation."
        ));
        return plan;
    }

    match vendor {
        GpuVendor::Nvidia => {
            if id.contains("ubuntu") || id.contains("mint") || id.contains("pop") {
                plan.steps.push(step(
                    "Check the recommended driver",
                    "ubuntu-drivers devices",
                    false,
                ));
                plan.steps.push(step(
                    "Install the recommended NVIDIA driver",
                    "ubuntu-drivers install",
                    true,
                ));
                plan.requires_restart = true;
            } else if apt {
                plan.steps.push(step(
                    "Enable contrib and non-free (Debian)",
                    "sed -i 's/^deb \\(.*\\) main$/deb \\1 main contrib non-free non-free-firmware/' /etc/apt/sources.list",
                    true,
                ));
                plan.steps
                    .push(step("Update package lists", "apt-get update", true));
                plan.steps.push(step(
                    "Install the NVIDIA driver and firmware",
                    "DEBIAN_FRONTEND=noninteractive apt-get install -y nvidia-driver firmware-misc-nonfree",
                    true,
                ));
                plan.requires_restart = true;
            } else if fedora {
                plan.steps.push(step("Enable RPM Fusion", "dnf install -y https://download1.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm https://download1.rpmfusion.org/nonfree/fedora/rpmfusion-nonfree-release-$(rpm -E %fedora).noarch.rpm", true));
                plan.steps.push(step(
                    "Install the NVIDIA akmod driver",
                    "dnf install -y akmod-nvidia xorg-x11-drv-nvidia-cuda",
                    true,
                ));
                plan.requires_restart = true;
            } else if arch {
                plan.steps.push(step(
                    "Install NVIDIA packages",
                    "pacman -S --needed --noconfirm nvidia nvidia-utils",
                    true,
                ));
                plan.requires_restart = true;
            }
            plan.rollback = vec![
                step("Remove the NVIDIA driver", "apt-get remove -y '^nvidia-.*' || dnf remove -y 'nvidia*' || pacman -Rns --noconfirm nvidia nvidia-utils", true),
                step("Restore the open-source driver", "apt-get install -y xserver-xorg-video-nouveau || dnf install -y xorg-x11-drv-nouveau || true", true),
            ];
            plan.warnings.push(
                "Secure Boot must be disabled or the module signed, otherwise the driver will not load."
                    .into(),
            );
            plan.warnings.push(
                "A running Pithos/llama.cpp process must be stopped before the driver changes."
                    .into(),
            );
        }
        GpuVendor::Amd => {
            let install = if fedora {
                "dnf install -y mesa-dri-drivers mesa-vulkan-drivers".to_string()
            } else if arch {
                "pacman -S --needed --noconfirm mesa vulkan-radeon".to_string()
            } else {
                // Try the locally cached/bundled packages first so an
                // offline-first Server install works without network; only
                // fall back to apt-get update when a package is missing.
                let packages = "mesa-vulkan-drivers firmware-amd-graphics firmware-misc-nonfree vulkan-tools libvulkan1 clinfo";
                format!(
                    "DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends {packages} || (apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends {packages})"
                )
            };
            plan.steps
                .push(step("Install the AMD userspace stack", &install, true));
            plan.warnings.push(
                "The amdgpu/radeon kernel driver ships with the kernel; firmware and the Mesa Vulkan driver are installed here. Old GCN 1.0 mobile chips may still have no usable Vulkan; CPU Chat stays available."
                    .into(),
            );
            plan.rollback = vec![step(
                "Remove the AMD userspace stack",
                "apt-get remove -y mesa-vulkan-drivers firmware-amd-graphics firmware-misc-nonfree || dnf remove -y mesa-vulkan-drivers || true",
                true,
            )];
        }
        GpuVendor::Intel => {
            let install = if fedora {
                "dnf install -y mesa-dri-drivers mesa-vulkan-drivers intel-media-driver".to_string()
            } else if arch {
                "pacman -S --needed --noconfirm mesa vulkan-intel intel-media-driver".to_string()
            } else {
                let packages = "mesa-vulkan-drivers firmware-intel-graphics firmware-misc-nonfree vulkan-tools libvulkan1 clinfo";
                format!(
                    "DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends {packages} || (apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends {packages})"
                )
            };
            plan.steps.push(step(
                "Install the Intel Vulkan/firmware stack",
                &install,
                true,
            ));
            plan.rollback = vec![step(
                "Remove the Intel user-space drivers",
                "apt-get remove -y mesa-vulkan-drivers firmware-intel-graphics firmware-misc-nonfree || true",
                true,
            )];
        }
        GpuVendor::Apple | GpuVendor::Unknown => {
            plan.automated = false;
            plan.warnings
                .push("No automatic driver plan for this vendor.".into());
        }
    }
    plan
}

fn step(label: &str, command: &str, requires_root: bool) -> DriverStep {
    DriverStep {
        label: label.into(),
        command: command.into(),
        requires_root,
        risk: if requires_root { "system" } else { "read-only" }.into(),
    }
}

fn current_kernel_driver() -> Option<String> {
    if !command_exists("lspci") {
        return None;
    }
    let out = run_command("lspci", &["-k"], Duration::from_secs(4));
    out.stdout.lines().find_map(|l| {
        l.split("Kernel driver in use:")
            .nth(1)
            .map(|d| d.trim().to_string())
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriverExecution {
    pub ran: bool,
    pub dry_run: bool,
    pub steps: Vec<StepResult>,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepResult {
    pub label: String,
    pub command: String,
    pub success: bool,
    pub output: String,
}

/// Execute a plan. Refuses unless the caller passes the exact confirmation
/// token, and honours `dry_run` by default. Commands are executed through the
/// shell because package managers need redirection and globbing; the plan is
/// generated by KomarOS itself, never by a model.
pub fn execute(plan: &DriverPlan, confirmation: &str, dry_run: bool) -> DriverExecution {
    if !plan.automated {
        return DriverExecution {
            ran: false,
            dry_run,
            steps: vec![],
            success: false,
            message: "this plan is not automated; follow the instructions manually".into(),
        };
    }
    if confirmation != plan.confirmation_token {
        return DriverExecution {
            ran: false,
            dry_run,
            steps: vec![],
            success: false,
            message: format!("confirmation must be exactly {:?}", plan.confirmation_token),
        };
    }
    let mut results = vec![];
    let mut success = true;
    for step in &plan.steps {
        if dry_run {
            results.push(StepResult {
                label: step.label.clone(),
                command: step.command.clone(),
                success: true,
                output: "(dry run)".into(),
            });
            continue;
        }
        #[cfg(unix)]
        let out = if step.requires_root && !is_root() {
            crate::util::CommandOutput {
                command: step.command.clone(),
                success: false,
                exit_code: None,
                stdout: String::new(),
                stderr: "this step needs root; re-run with sudo".into(),
                timed_out: false,
                duration_ms: 0,
            }
        } else {
            run_command("sh", &["-c", &step.command], Duration::from_secs(900))
        };
        #[cfg(not(unix))]
        let out = crate::util::CommandOutput {
            command: step.command.clone(),
            success: false,
            exit_code: None,
            stdout: String::new(),
            stderr: "driver steps are only executed on Linux".into(),
            timed_out: false,
            duration_ms: 0,
        };
        if !out.success {
            success = false;
        }
        results.push(StepResult {
            label: step.label.clone(),
            command: step.command.clone(),
            success: out.success,
            output: truncate(&format!("{}{}", out.stdout, out.stderr), 2000),
        });
        if !out.success {
            break;
        }
    }
    DriverExecution {
        ran: !dry_run,
        dry_run,
        steps: results,
        success,
        message: if dry_run {
            "dry run: nothing was executed".into()
        } else if success {
            "driver steps completed; verify and reboot if required".into()
        } else {
            "a step failed; use the rollback plan".into()
        },
    }
}

#[cfg(unix)]
fn is_root() -> bool {
    #[cfg(unix)]
    {
        std::fs::metadata("/proc/self")
            .map(|_| {
                let out = std::process::Command::new("id")
                    .arg("-u")
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0");
                out.unwrap_or(false)
            })
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_is_generated_without_execution() {
        let p = plan(GpuVendor::Nvidia);
        assert_eq!(p.vendor, "nvidia");
        assert_eq!(p.confirmation_token, "INSTALL-GPU-DRIVER");
        // On any OS the plan must either have steps or an explicit warning.
        assert!(!p.steps.is_empty() || !p.warnings.is_empty());
    }

    #[test]
    fn execution_requires_confirmation() {
        let p = plan(GpuVendor::Amd);
        let r = execute(&p, "yes", true);
        assert!(!r.ran);
        assert!(
            r.message.contains("confirmation") || r.message.contains("not automated"),
            "unexpected message: {}",
            r.message
        );
    }

    #[test]
    fn dry_run_executes_nothing() {
        let p = plan(GpuVendor::Intel);
        if !p.automated {
            return;
        }
        let r = execute(&p, &p.confirmation_token, true);
        assert!(r.dry_run);
        assert!(r.success);
        assert!(r.steps.iter().all(|s| s.output == "(dry run)"));
    }

    #[test]
    fn windows_plan_is_honest() {
        if cfg!(target_os = "windows") {
            let p = plan(GpuVendor::Nvidia);
            assert!(!p.automated);
            assert!(p.warnings[0].contains("not implemented"));
        }
    }
}
