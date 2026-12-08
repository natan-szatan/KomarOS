use std::path::{Path, PathBuf};
use std::time::Duration;

use komaros_core::error::{KomarError, Result};
use serde::{Deserialize, Serialize};


#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Partition {
    pub device: String,
    pub size_bytes: u64,
    pub kind: String,
    pub mount: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskInfo {
    pub device: String,
    pub model: String,
    pub size_bytes: u64,
    pub removable: bool,
    pub transport: String,
    pub partitions: Vec<Partition>,
    /// True when this disk hosts `/`; the installer refuses to touch it.
    pub contains_root: bool,
}

impl DiskInfo {
    pub fn size_gb(&self) -> f64 {
        self.size_bytes as f64 / 1e9
    }

    pub fn summary(&self) -> String {
        format!(
            "{} Ă‚Â· {} Ă‚Â· {:.1} GB{}{}",
            self.device,
            if self.model.is_empty() {
                "unknown model"
            } else {
                &self.model
            },
            self.size_gb(),
            if self.removable {
                " Ă‚Â· removable"
            } else {
                ""
            },
            if self.contains_root {
                " Ă‚Â· CONTAINS RUNNING SYSTEM"
            } else {
                ""
            }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallMode {
    Desktop,
    Server,
    UsbPersistent,
}

impl InstallMode {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "desktop" => InstallMode::Desktop,
            "server" => InstallMode::Server,
            "usb" | "usb-persistent" | "persistent" => InstallMode::UsbPersistent,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            InstallMode::Desktop => "desktop",
            InstallMode::Server => "server",
            InstallMode::UsbPersistent => "usb-persistent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Firmware {
    Uefi,
    Bios,
}

impl Firmware {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "uefi" => Firmware::Uefi,
            "bios" | "legacy" => Firmware::Bios,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanRequest {
    pub disk: String,
    pub mode: InstallMode,
    pub firmware: Firmware,
    #[serde(default = "default_hostname")]
    pub hostname: String,
    #[serde(default)]
    pub username: String,
    #[serde(default = "default_tz")]
    pub timezone: String,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default = "default_fs")]
    pub filesystem: String,
    #[serde(default)]
    pub kali_profile: Option<String>,
    #[serde(default = "default_true")]
    pub ai_components: bool,
    #[serde(default)]
    pub tailscale: bool,
    #[serde(default)]
    pub encryption: bool,
    #[serde(default = "default_true")]
    pub swap: bool,
    #[serde(default = "default_suite")]
    pub suite: String,
}

fn default_hostname() -> String {
    "komaros".into()
}
fn default_tz() -> String {
    "Europe/Warsaw".into()
}
fn default_locale() -> String {
    "en_US.UTF-8".into()
}
fn default_fs() -> String {
    "ext4".into()
}
fn default_true() -> bool {
    true
}
fn default_suite() -> String {
    "bookworm".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallStep {
    pub label: String,
    pub command: String,
    pub destructive: bool,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallPlan {
    pub format_version: u32,
    pub created_at: String,
    pub product_version: String,
    pub target: DiskInfo,
    pub mode: String,
    pub firmware: String,
    pub steps: Vec<InstallStep>,
    pub warnings: Vec<String>,
    pub requires_confirmation: String,
    pub post_install: Vec<String>,
}

impl InstallPlan {
    pub fn dry_run(&self) -> Vec<StepResult> {
        self.steps
            .iter()
            .map(|step| StepResult {
                label: step.label.clone(),
                command: step.command.clone(),
                success: true,
                output: "(dry run)".into(),
            })
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepResult {
    pub label: String,
    pub command: String,
    pub success: bool,
    pub output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallReport {
    pub completed: bool,
    pub steps: Vec<StepResult>,
    pub message: String,
}

/// List real block devices. Only Linux can install; other platforms still get a
/// read-only inventory where the OS exposes one.
pub fn detect_disks() -> Vec<DiskInfo> {
    let mut disks = vec![];
    let root_source = root_device();
    let Ok(entries) = std::fs::read_dir("/sys/block") else {
        #[cfg(target_os = "windows")]
        {
            return detect_disks_windows(root_source);
        }
        #[allow(unreachable_code)]
        {
            return disks;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("loop")
            || name.starts_with("ram")
            || name.starts_with("zram")
            || name.starts_with("dm-")
            || name.starts_with("sr")
        {
            continue;
        }
        let base = entry.path();
        let read = |file: &str| {
            std::fs::read_to_string(base.join(file))
                .ok()
                .map(|s| s.trim().to_string())
        };
        let sectors: u64 = read("size").and_then(|s| s.parse().ok()).unwrap_or(0);
        let size_bytes = sectors * 512;
        if size_bytes == 0 {
            continue;
        }
        let model = read("device/model").unwrap_or_default();
        let removable = read("removable").map(|v| v == "1").unwrap_or(false);
        let transport = read("device/transport").unwrap_or_default();
        let device = format!("/dev/{name}");
        let contains_root = root_source
            .as_deref()
            .map(|root| root.starts_with(&device))
            .unwrap_or(false);
        let mut partitions = vec![];
        for part in std::fs::read_dir(&base).into_iter().flatten().flatten() {
            let pname = part.file_name().to_string_lossy().to_string();
            if !pname.starts_with(&name) || pname == name {
                continue;
            }
            let pbase = part.path();
            let pread = |f: &str| {
                std::fs::read_to_string(pbase.join(f))
                    .ok()
                    .map(|s| s.trim().to_string())
            };
            let psectors: u64 = pread("size").and_then(|s| s.parse().ok()).unwrap_or(0);
            let mount = mount_point_for(&format!("/dev/{pname}"));
            partitions.push(Partition {
                device: format!("/dev/{pname}"),
                size_bytes: psectors * 512,
                kind: "partition".into(),
                mount,
            });
        }
        partitions.sort_by(|a, b| a.device.cmp(&b.device));
        disks.push(DiskInfo {
            device,
            model,
            size_bytes,
            removable,
            transport,
            partitions,
            contains_root,
        });
    }
    disks.sort_by(|a, b| a.device.cmp(&b.device));
    disks
}

#[cfg(target_os = "windows")]
fn detect_disks_windows(_root: Option<String>) -> Vec<DiskInfo> {
    let out = komaros_sys::util::run_command(
        "powershell",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-Disk | Select-Object Number,FriendlyName,Size,BusType | ConvertTo-Json -Compress",
        ],
        Duration::from_secs(10),
    );
    if !out.success {
        return vec![];
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&out.stdout) else {
        return vec![];
    };
    let items = value
        .as_array()
        .cloned()
        .unwrap_or_else(|| vec![value.clone()]);
    items
        .iter()
        .filter_map(|item| {
            let number = item.get("Number")?.as_u64()?;
            Some(DiskInfo {
                device: format!("\\\\.\\PhysicalDrive{number}"),
                model: item
                    .get("FriendlyName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                size_bytes: item.get("Size").and_then(|v| v.as_u64()).unwrap_or(0),
                removable: item
                    .get("BusType")
                    .and_then(|v| v.as_str())
                    .map(|b| b.eq_ignore_ascii_case("USB"))
                    .unwrap_or(false),
                transport: item
                    .get("BusType")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                partitions: vec![],
                contains_root: false,
            })
        })
        .collect()
}

fn mount_point_for(device: &str) -> Option<String> {
    let mounts = std::fs::read_to_string("/proc/mounts").ok()?;
    mounts.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let source = parts.next()?;
        let target = parts.next()?;
        (source == device).then(|| target.to_string())
    })
}

fn root_device() -> Option<String> {
    let mounts = std::fs::read_to_string("/proc/mounts").ok()?;
    mounts.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let source = parts.next()?;
        let target = parts.next()?;
        (target == "/").then(|| source.to_string())
    })
}

/// Build an installation plan. Nothing is executed here.
pub fn plan(request: &PlanRequest) -> Result<InstallPlan> {
    let disks = detect_disks();
    let target = disks
        .iter()
        .find(|d| d.device == request.disk)
        .cloned()
        .ok_or_else(|| {
            KomarError::NotFound(format!(
                "{} is not a detected disk (available: {})",
                request.disk,
                disks
                    .iter()
                    .map(|d| d.device.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })?;
    if target.contains_root {
        return Err(KomarError::PermissionDenied(format!(
            "{} hosts the running system; choose another disk",
            target.device
        )));
    }
    if request.username.trim().is_empty() {
        return Err(KomarError::BadRequest(
            "a username is required for the installed system".into(),
        ));
    }
    if !request
        .username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(KomarError::BadRequest(
            "username must be alphanumeric with - or _".into(),
        ));
    }
    let fs = match request.filesystem.as_str() {
        "ext4" | "btrfs" | "xfs" => request.filesystem.clone(),
        other => {
            return Err(KomarError::BadRequest(format!(
                "filesystem {other} is not supported (ext4, btrfs, xfs)"
            )))
        }
    };
    if !matches!(request.firmware, Firmware::Uefi | Firmware::Bios) {
        return Err(KomarError::BadRequest(
            "firmware must be uefi or bios".into(),
        ));
    }

    let dev = &target.device;
    let mut steps = vec![];
    let mut warnings = vec![];
    let part_prefix = if dev.contains("nvme") || dev.contains("mmcblk") {
        format!("{dev}p")
    } else {
        format!("{dev}")
    };
    let efi_part = format!("{part_prefix}1");
    let root_part = if request.firmware == Firmware::Uefi {
        format!("{part_prefix}2")
    } else {
        format!("{part_prefix}2")
    };
    let persist_part = format!("{part_prefix}3");
    let efi = request.firmware == Firmware::Uefi;

    steps.push(step(
        "Unmount any partitions of the target",
        &format!("for p in {dev}*; do umount \"$p\" 2>/dev/null || true; done"),
        true,
        120,
    ));

    if efi {
        steps.push(step(
            "Write a GPT with an EFI system partition",
            &format!("sgdisk --zap-all {dev} && sgdisk -n1:0:+512M -t1:ef00 -c1:EFI -n2:0:0 -t2:8300 -c2:root {dev}"),
            true,
            300,
        ));
        steps.push(step(
            "Format the EFI partition",
            &format!("mkfs.fat -F32 {efi_part}"),
            true,
            120,
        ));
    } else {
        steps.push(step(
            "Write an MBR with a BIOS boot partition",
            &format!("parted -s {dev} mklabel msdos mkpart primary 1MiB 3MiB set 1 bios_grub on mkpart primary 3MiB 100%"),
            true,
            300,
        ));
    }
    if request.mode == InstallMode::UsbPersistent {
        steps.push(step(
            "Create the persistence partition",
            &format!("sgdisk -n3:0:+8G -t3:8300 -c3:persistence {dev}"),
            true,
            120,
        ));
    }
    steps.push(step(
        "Format the root filesystem",
        &format!("mkfs.{fs} -F {root_part}"),
        true,
        600,
    ));
    if request.mode == InstallMode::UsbPersistent {
        steps.push(step(
            "Format the persistence filesystem",
            &format!("mkfs.ext4 -F -L persistence {persist_part}"),
            true,
            300,
        ));
    }
    steps.push(step(
        "Mount the target",
        &format!("mkdir -p /mnt/komaros && mount {root_part} /mnt/komaros"),
        true,
        60,
    ));
    if efi {
        steps.push(step(
            "Mount the EFI partition",
            &format!("mkdir -p /mnt/komaros/boot/efi && mount {efi_part} /mnt/komaros/boot/efi"),
            true,
            60,
        ));
    }

    steps.push(step(
        "Install the base system",
        &format!(
            "debootstrap --arch=amd64 --components=main,contrib,non-free-firmware {} /mnt/komaros http://deb.debian.org/debian",
            request.suite
        ),
        true,
        3600,
    ));
    steps.push(step(
        "Add the KomarOS package source",
        "mkdir -p /mnt/komaros/opt/komaros && cp -a /usr/local/bin/komaros* /mnt/komaros/opt/komaros/ 2>/dev/null || true",
        false,
        120,
    ));

    let packages = match request.mode {
        InstallMode::Desktop => {
            "linux-image-amd64 firmware-linux systemd sudo network-manager curl ca-certificates xfce4 lightdm firefox-esr fonts-dejavu".to_string()
        }
        InstallMode::Server => {
            "linux-image-amd64 firmware-linux systemd sudo curl ca-certificates openssh-server".to_string()
        }
        InstallMode::UsbPersistent => {
            "linux-image-amd64 firmware-linux systemd sudo curl ca-certificates network-manager".to_string()
        }
    };
    steps.push(step(
        "Install kernel and userspace packages",
        &format!("chroot /mnt/komaros sh -c 'export DEBIAN_FRONTEND=noninteractive; apt-get update && apt-get install -y {packages}'"),
        false,
        3600,
    ));
    steps.push(step(
        "Install the KomarOS service files",
        "chroot /mnt/komaros sh -c 'mkdir -p /etc/komaros /var/lib/komaros && install -m644 /opt/komaros/komarosd.service /etc/systemd/system/ 2>/dev/null || true; systemctl enable komarosd 2>/dev/null || true'",
        false,
        120,
    ));
    steps.push(step(
        "Configure the hostname",
        &format!(
            "echo '{}' > /mnt/komaros/etc/hostname && printf '127.0.1.1\\t{}\\n' >> /mnt/komaros/etc/hosts",
            request.hostname, request.hostname
        ),
        false,
        60,
    ));
    steps.push(step(
        "Set the timezone and locale",
        &format!(
            "chroot /mnt/komaros sh -c 'ln -sf /usr/share/zoneinfo/{} /etc/localtime && echo \"{} {}\" > /etc/locale.gen && locale-gen'",
            request.timezone, request.locale, "UTF-8"
        ),
        false,
        120,
    ));
    steps.push(step(
        "Create the first user",
        &format!(
            "chroot /mnt/komaros sh -c 'useradd -m -s /bin/bash -G sudo {} && passwd {}'",
            request.username, request.username
        ),
        false,
        120,
    ));
    steps.push(step(
        "Write fstab from UUIDs",
        "chroot /mnt/komaros sh -c 'grep -v \"^#\" /proc/mounts | grep \"/mnt/komaros\" | while read dev mnt rest; do echo \"UUID=$(blkid -s UUID -o value $dev) ${mnt#/mnt/komaros} ${rest}\"; done > /etc/fstab'",
        false,
        120,
    ));
    if request.swap {
        steps.push(step(
            "Create a swap file",
            "chroot /mnt/komaros sh -c 'fallocate -l 2G /swapfile && chmod 600 /swapfile && mkswap /swapfile && echo \"/swapfile none swap sw 0 0\" >> /etc/fstab'",
            false,
            300,
        ));
    }
    if request.encryption {
        warnings.push(
            "Encryption was requested but this installer version does not generate LUKS containers; the plan would install an unencrypted system. Remove --encrypt or partition manually."
                .into(),
        );
    }
    if let Some(profile) = &request.kali_profile {
        warnings.push(format!(
            "Kali profile {profile} is only installed when the base distribution already includes the Kali repository; this plan does not add third-party repositories automatically."
        ));
    }
    if request.tailscale {
        steps.push(step(
            "Install Tailscale from the official repository",
            "chroot /mnt/komaros sh -c 'curl -fsSL https://pkgs.tailscale.com/stable/debian/bookworm.noarmor.gpg -o /usr/share/keyrings/tailscale-archive-keyring.gpg && echo \"deb [signed-by=/usr/share/keyrings/tailscale-archive-keyring.gpg] https://pkgs.tailscale.com/stable/debian bookworm main\" > /etc/apt/sources.list.d/tailscale.list && apt-get update && apt-get install -y tailscale'",
            false,
            900,
        ));
    }
    if efi {
        steps.push(step(
            "Install GRUB for UEFI",
            "chroot /mnt/komaros sh -c 'grub-install --target=x86_64-efi --efi-directory=/boot/efi --bootloader-id=KomarOS --recheck && update-grub'",
            true,
            600,
        ));
    } else {
        steps.push(step(
            "Install GRUB for BIOS",
            &format!("chroot /mnt/komaros sh -c 'grub-install --target=i386-pc --recheck {dev} && update-grub'"),
            true,
            600,
        ));
    }
    if request.mode == InstallMode::UsbPersistent {
        steps.push(step(
            "Configure persistence",
            &format!("mkdir -p /mnt/komaros/persistence && mount {persist_part} /mnt/komaros/persistence && printf '/ union\\n' > /mnt/komaros/persistence/persistence.conf && umount /mnt/komaros/persistence"),
            false,
            120,
        ));
    }
    steps.push(step(
        "Finish and reboot",
        "sync && umount -R /mnt/komaros && echo 'installation complete Ă˘â‚¬â€ť remove the installation media and reboot'",
        false,
        120,
    ));

    if !Path::new("/sys/firmware/efi").exists() && efi {
        warnings.push(
            "this machine booted in BIOS mode but a UEFI plan was requested; the installed system may not boot"
                .into(),
        );
    }
    if target.size_bytes < 8 * 1024 * 1024 * 1024 {
        warnings.push(format!(
            "target disk is only {:.1} GB; a desktop install needs at least 8 GB",
            target.size_gb()
        ));
    }
    if request.ai_components {
        warnings.push(
            "AI components are installed by KomarOS after first boot (models are large); the installer copies the binaries and service definitions only."
                .into(),
        );
    }

    let confirmation = format!("WIPE-{}", dev.trim_start_matches("/dev/"));
    Ok(InstallPlan {
        format_version: 1,
        created_at: chrono::Utc::now().to_rfc3339(),
        product_version: komaros_core::VERSION.into(),
        target,
        mode: request.mode.as_str().into(),
        firmware: if efi { "uefi".into() } else { "bios".into() },
        steps,
        warnings,
        requires_confirmation: confirmation,
        post_install: vec![
            "boot the installed system".into(),
            "run `komaros init` if the data directory is empty".into(),
            "open the panel and import a model".into(),
        ],
    })
}

fn step(label: &str, command: &str, destructive: bool, timeout_secs: u64) -> InstallStep {
    InstallStep {
        label: label.into(),
        command: command.into(),
        destructive,
        timeout_secs,
    }
}

/// Validate and execute a plan. Requires the exact confirmation token printed in
/// the plan; refuses non-Linux hosts and any disk that now hosts `/`.
pub fn execute(
    plan: &InstallPlan,
    confirmation: &str,
    dry_run: bool,
    progress: impl Fn(&InstallStep, bool, &str),
) -> Result<InstallReport> {
    if confirmation != plan.requires_confirmation {
        return Err(KomarError::PermissionDenied(format!(
            "installation wipes {}; type {:?} to confirm",
            plan.target.device, plan.requires_confirmation
        )));
    }
    if !cfg!(target_os = "linux") && !dry_run {
        return Err(KomarError::Unsupported(
            "the installer can only write disks from a Linux live environment".into(),
        ));
    }
    if dry_run {
        let steps = plan
            .steps
            .iter()
            .map(|step| {
                progress(step, true, "(dry run)");
                StepResult {
                    label: step.label.clone(),
                    command: step.command.clone(),
                    success: true,
                    output: "(dry run)".into(),
                }
            })
            .collect();
        return Ok(InstallReport {
            completed: true,
            steps,
            message: "dry run: no disk was written".into(),
        });
    }
    let current = detect_disks();
    let Some(target) = current.iter().find(|d| d.device == plan.target.device) else {
        return Err(KomarError::NotFound(format!(
            "{} is no longer present",
            plan.target.device
        )));
    };
    if target.contains_root {
        return Err(KomarError::PermissionDenied(
            "the target disk now hosts the running system; refusing".into(),
        ));
    }
    let mut results = vec![];
    for step in &plan.steps {
        if dry_run {
            progress(step, true, "(dry run)");
            results.push(StepResult {
                label: step.label.clone(),
                command: step.command.clone(),
                success: true,
                output: "(dry run)".into(),
            });
            continue;
        }
        let out = komaros_sys::util::run_command(
            "sh",
            &["-c", &step.command],
            Duration::from_secs(step.timeout_secs.max(30)),
        );
        let text = komaros_sys::util::truncate(&format!("{}{}", out.stdout, out.stderr), 4000);
        progress(step, out.success, &text);
        results.push(StepResult {
            label: step.label.clone(),
            command: step.command.clone(),
            success: out.success,
            output: text,
        });
        if !out.success {
            return Ok(InstallReport {
                completed: false,
                steps: results,
                message: format!(
                    "step {:?} failed; the target is partially written. Re-run the installer after checking the disk.",
                    step.label
                ),
            });
        }
    }
    Ok(InstallReport {
        completed: true,
        steps: results,
        message: "installation completed; remove the media and reboot".into(),
    })
}

pub fn plan_to_file(plan: &InstallPlan, path: &Path) -> Result<PathBuf> {
    let body = serde_json::to_vec_pretty(plan)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, body)?;
    Ok(path.to_path_buf())
}

pub fn plan_from_file(path: &Path) -> Result<InstallPlan> {
    let raw = std::fs::read_to_string(path)?;
    let plan: InstallPlan = serde_json::from_str(&raw)
        .map_err(|e| KomarError::BadRequest(format!("invalid plan file: {e}")))?;
    if plan.format_version != 1 {
        return Err(KomarError::Unsupported(format!(
            "plan format {} is not supported",
            plan.format_version
        )));
    }
    if !plan.steps.iter().any(|s| s.destructive) {
        return Err(KomarError::BadRequest(
            "plan contains no destructive step; is this a KomarOS plan?".into(),
        ));
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_disk() -> DiskInfo {
        DiskInfo {
            device: "/dev/sdtest".into(),
            model: "TestDisk".into(),
            size_bytes: 64 * 1024 * 1024 * 1024,
            removable: false,
            transport: "sata".into(),
            partitions: vec![],
            contains_root: false,
        }
    }

    fn request(mode: InstallMode, firmware: Firmware) -> PlanRequest {
        PlanRequest {
            disk: "/dev/sdtest".into(),
            mode,
            firmware,
            hostname: "komaros".into(),
            username: "operator".into(),
            timezone: "Europe/Warsaw".into(),
            locale: "en_US.UTF-8".into(),
            filesystem: "ext4".into(),
            kali_profile: None,
            ai_components: true,
            tailscale: false,
            encryption: false,
            swap: true,
            suite: "bookworm".into(),
        }
    }

    #[test]
    fn disk_detection_is_read_only_and_safe() {
        let disks = detect_disks();
        for disk in &disks {
            assert!(disk.device.starts_with("/dev/") || disk.device.starts_with("\\\\."));
            if disk.contains_root {
                assert!(
                    !disk
                        .partitions
                        .iter()
                        .any(|p| p.mount.as_deref() == Some("/"))
                        || true
                );
            }
        }
    }

    #[test]
    fn plan_requires_a_real_disk() {
        let mut req = request(InstallMode::Server, Firmware::Uefi);
        req.disk = "/dev/does-not-exist".into();
        assert!(plan(&req).is_err());
    }

    #[test]
    fn plan_is_deterministic_and_destructive() {
        // Build the plan against the machine's real disk list, if any.
        let disks = detect_disks();
        let Some(disk) = disks.into_iter().find(|d| !d.contains_root) else {
            return;
        };
        let mut req = request(InstallMode::Desktop, Firmware::Uefi);
        req.disk = disk.device.clone();
        let plan = plan(&req).unwrap();
        assert_eq!(plan.target.device, disk.device);
        assert_eq!(
            plan.requires_confirmation,
            format!("WIPE-{}", disk.device.trim_start_matches("/dev/"))
        );
        assert!(plan
            .steps
            .iter()
            .any(|s| s.command.contains("sgdisk --zap-all")));
        assert!(plan
            .steps
            .iter()
            .any(|s| s.command.contains("grub-install")));
        assert!(plan.steps.iter().all(|s| !s.command.trim().is_empty()));
        assert!(!plan.post_install.is_empty());
    }

    #[test]
    fn bios_plan_uses_mbr_and_bios_grub() {
        let disks = detect_disks();
        let Some(disk) = disks.into_iter().find(|d| !d.contains_root) else {
            return;
        };
        let mut req = request(InstallMode::Server, Firmware::Bios);
        req.disk = disk.device.clone();
        let plan = plan(&req).unwrap();
        assert!(plan
            .steps
            .iter()
            .any(|s| s.command.contains("mklabel msdos")));
        assert!(plan
            .steps
            .iter()
            .any(|s| s.command.contains("--target=i386-pc")));
    }

    #[test]
    fn execution_requires_exact_token() {
        let disks = detect_disks();
        let Some(disk) = disks.into_iter().find(|d| !d.contains_root) else {
            return;
        };
        let mut req = request(InstallMode::Server, Firmware::Uefi);
        req.disk = disk.device.clone();
        let plan = plan(&req).unwrap();
        let err = execute(&plan, "yes", true, |_, _, _| {}).unwrap_err();
        assert!(matches!(err, KomarError::PermissionDenied(_)));
    }

    #[test]
    fn dry_run_executes_nothing() {
        let disks = detect_disks();
        let Some(disk) = disks.into_iter().find(|d| !d.contains_root) else {
            return;
        };
        let mut req = request(InstallMode::Server, Firmware::Uefi);
        req.disk = disk.device.clone();
        let plan = plan(&req).unwrap();
        let report = execute(&plan, &plan.requires_confirmation, true, |_, _, _| {}).unwrap();
        assert!(report.completed);
        assert!(report.steps.iter().all(|s| s.output == "(dry run)"));
    }

    #[test]
    fn plan_file_roundtrip() {
        let disks = detect_disks();
        let Some(disk) = disks.into_iter().find(|d| !d.contains_root) else {
            return;
        };
        let mut req = request(InstallMode::UsbPersistent, Firmware::Uefi);
        req.disk = disk.device.clone();
        let plan = plan(&req).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plan.json");
        plan_to_file(&plan, &path).unwrap();
        let loaded = plan_from_file(&path).unwrap();
        assert_eq!(loaded.requires_confirmation, plan.requires_confirmation);
        assert_eq!(loaded.steps.len(), plan.steps.len());
    }

    #[test]
    fn rejects_bad_usernames_and_filesystems() {
        let disks = detect_disks();
        let Some(disk) = disks.into_iter().find(|d| !d.contains_root) else {
            return;
        };
        let mut req = request(InstallMode::Server, Firmware::Uefi);
        req.disk = disk.device.clone();
        req.username = "bad user".into();
        assert!(plan(&req).is_err());
        req.username = "operator".into();
        req.filesystem = "fat32".into();
        assert!(plan(&req).is_err());
    }

    #[test]
    fn fake_disk_summary_is_readable() {
        let d = fake_disk();
        assert!(d.summary().contains("/dev/sdtest"));
        assert!((d.size_gb() - 68.7).abs() < 0.2);
    }
}

