use std::io::{self, Write};
use std::path::PathBuf;

use komaros_installer::{
    detect_disks, execute, plan, plan_from_file, plan_to_file, Firmware, InstallMode, PlanRequest,
};

fn ask(prompt: &str, default: &str) -> String {
    print!(
        "{prompt}{}",
        if default.is_empty() {
            String::new()
        } else {
            format!(" [{default}]")
        }
    );
    print!(": ");
    let _ = io::stdout().flush();
    let mut line = String::new();
    if io::stdin().read_line(&mut line).is_err() {
        return default.to_string();
    }
    let value = line.trim().to_string();
    if value.is_empty() {
        default.to_string()
    } else {
        value
    }
}

fn confirm(prompt: &str) -> bool {
    ask(prompt, "no").to_ascii_lowercase().starts_with('y')
}

fn print_disks() -> Vec<komaros_installer::DiskInfo> {
    let disks = detect_disks();
    println!("\nDetected disks:\n");
    for (i, disk) in disks.iter().enumerate() {
        println!("  [{}] {}", i + 1, disk.summary());
        println!(
            "      size {:.1} GB · transport {} · partitions {}",
            disk.size_gb(),
            if disk.transport.is_empty() {
                "?"
            } else {
                &disk.transport
            },
            disk.partitions.len()
        );
        for part in &disk.partitions {
            println!(
                "        {}  {:.1} GB  {}",
                part.device,
                part.size_bytes as f64 / 1e9,
                part.mount.clone().unwrap_or_else(|| "not mounted".into())
            );
        }
        if disk.contains_root {
            println!("      !! this disk hosts the running system and cannot be selected");
        }
    }
    println!();
    disks
}

fn wizard() -> Option<(PlanRequest, PathBuf)> {
    println!(
        "KomarOS Installer {}\n\
         This writes a disk. Every existing partition on the target will be destroyed.\n\
         Booted in {} mode.",
        komaros_core::VERSION,
        if std::path::Path::new("/sys/firmware/efi").exists() {
            "UEFI"
        } else {
            "BIOS"
        }
    );
    let disks = print_disks();
    let usable: Vec<&komaros_installer::DiskInfo> =
        disks.iter().filter(|d| !d.contains_root).collect();
    if usable.is_empty() {
        eprintln!("No installable disk found. The running system's disk is excluded.");
        return None;
    }
    let choice = ask("Select disk number", "1");
    let index = choice.parse::<usize>().unwrap_or(0);
    let disk = if index >= 1 && index <= disks.len() {
        disks[index - 1].clone()
    } else {
        eprintln!("Invalid selection");
        return None;
    };
    if disk.contains_root {
        eprintln!("Refusing: this disk hosts the running system.");
        return None;
    }
    let mode = match ask("Install mode (desktop/server/usb)", "desktop")
        .to_ascii_lowercase()
        .as_str()
    {
        "server" | "s" => InstallMode::Server,
        "usb" | "persistent" => InstallMode::UsbPersistent,
        _ => InstallMode::Desktop,
    };
    let firmware = if std::path::Path::new("/sys/firmware/efi").exists() {
        Firmware::Uefi
    } else if confirm("UEFI firmware is not active. Continue with a BIOS plan") {
        Firmware::Bios
    } else {
        return None;
    };
    let hostname = ask("Hostname", "komaros");
    let username = ask("First user", "operator");
    let timezone = ask("Timezone", "Europe/Warsaw");
    let filesystem = ask("Filesystem (ext4/btrfs/xfs)", "ext4");
    let tailscale = confirm("Install Tailscale");
    let request = PlanRequest {
        disk: disk.device.clone(),
        mode,
        firmware,
        hostname,
        username,
        timezone,
        locale: "en_US.UTF-8".into(),
        filesystem,
        kali_profile: None,
        ai_components: true,
        tailscale,
        encryption: false,
        swap: true,
        suite: "bookworm".into(),
    };
    let plan = match plan(&request) {
        Ok(plan) => plan,
        Err(e) => {
            eprintln!("Cannot build a plan: {e}");
            return None;
        }
    };
    println!(
        "\nPlan for {} ({})\n",
        plan.target.device,
        plan.target.summary()
    );
    for (i, step) in plan.steps.iter().enumerate() {
        println!(
            "  {:>2}. {}{}",
            i + 1,
            step.label,
            if step.destructive {
                "  [destructive]"
            } else {
                ""
            }
        );
    }
    for warning in &plan.warnings {
        println!("\n  warning: {warning}");
    }
    println!(
        "\nThe first step erases every partition on {}.\nType the device path ({}) to continue:",
        plan.target.device, plan.target.device
    );
    let typed = ask("device", "");
    if typed != plan.target.device {
        eprintln!("Device path did not match; nothing was written.");
        return None;
    }
    let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/tmp"));
    let path = dir.join("komaros-install-plan.json");
    if let Err(e) = plan_to_file(&plan, &path) {
        eprintln!("Cannot write the plan: {e}");
        return None;
    }
    println!("Plan saved to {}", path.display());
    if !confirm("Start the installation now") {
        println!(
            "Installation cancelled. Run `komaros-installer install --plan {} --confirm {}` later.",
            path.display(),
            plan.requires_confirmation
        );
        return None;
    }
    Some((request, path))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("wizard");
    let value = |name: &str| -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
            .or_else(|| {
                args.iter()
                    .find_map(|a| a.strip_prefix(&format!("{name}=")).map(str::to_string))
            })
    };
    match command {
        "wizard" => {
            let plan_path = wizard().map(|(_, p)| p);
            if let Some(path) = plan_path {
                let plan = match plan_from_file(&path) {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                };
                let report = execute(
                    &plan,
                    &plan.requires_confirmation,
                    false,
                    |step, ok, out| {
                        println!(
                            "[{}] {}\n{}",
                            if ok { "ok" } else { "fail" },
                            step.label,
                            out
                        );
                    },
                );
                match report {
                    Ok(report) => {
                        println!("\n{}", report.message);
                        std::process::exit(if report.completed { 0 } else { 1 });
                    }
                    Err(e) => {
                        eprintln!("Installation failed: {e}");
                        std::process::exit(1);
                    }
                }
            }
        }
        "disks" | "list" => {
            print_disks();
        }
        "plan" => {
            let disk = value("--disk").unwrap_or_default();
            let mode = InstallMode::parse(&value("--mode").unwrap_or_else(|| "desktop".into()))
                .unwrap_or(InstallMode::Desktop);
            let firmware = Firmware::parse(&value("--firmware").unwrap_or_else(|| {
                if std::path::Path::new("/sys/firmware/efi").exists() {
                    "uefi".into()
                } else {
                    "bios".into()
                }
            }))
            .unwrap_or(Firmware::Uefi);
            let request = PlanRequest {
                disk,
                mode,
                firmware,
                hostname: value("--hostname").unwrap_or_else(|| "komaros".into()),
                username: value("--user").unwrap_or_else(|| "operator".into()),
                timezone: value("--timezone").unwrap_or_else(|| "Europe/Warsaw".into()),
                locale: value("--locale").unwrap_or_else(|| "en_US.UTF-8".into()),
                filesystem: value("--filesystem").unwrap_or_else(|| "ext4".into()),
                kali_profile: value("--kali"),
                ai_components: true,
                tailscale: args.iter().any(|a| a == "--tailscale"),
                encryption: args.iter().any(|a| a == "--encrypt"),
                swap: !args.iter().any(|a| a == "--no-swap"),
                suite: value("--suite").unwrap_or_else(|| "bookworm".into()),
            };
            match plan(&request) {
                Ok(plan) => {
                    let out = value("--out").unwrap_or_else(|| "komaros-install-plan.json".into());
                    match plan_to_file(&plan, std::path::Path::new(&out)) {
                        Ok(path) => {
                            println!("Plan written to {}", path.display());
                            println!("Confirmation token: {}", plan.requires_confirmation);
                            for warning in &plan.warnings {
                                println!("warning: {warning}");
                            }
                        }
                        Err(e) => {
                            eprintln!("{e}");
                            std::process::exit(1);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        "install" => {
            let plan_path = value("--plan").unwrap_or_default();
            let token = value("--confirm").unwrap_or_default();
            let dry_run = args.iter().any(|a| a == "--dry-run");
            let plan = match plan_from_file(std::path::Path::new(&plan_path)) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
            let report = execute(&plan, &token, dry_run, |step, ok, out| {
                println!(
                    "[{}] {}\n{}",
                    if ok { "ok" } else { "fail" },
                    step.label,
                    out
                );
            });
            match report {
                Ok(report) => {
                    println!("\n{}", report.message);
                    std::process::exit(if report.completed { 0 } else { 1 });
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        "help" | "--help" | "-h" => {
            println!(
                "KomarOS Installer {}\n\n\
                 Usage:\n\
                   komaros-installer                     interactive wizard\n\
                   komaros-installer disks               list block devices\n\
                   komaros-installer plan --disk /dev/sdX --mode desktop|server|usb \\\n\
                      --firmware uefi|bios --user NAME --hostname H [--tailscale] \\\n\
                      [--encrypt] [--no-swap] [--kali PROFILE] [--out plan.json]\n\
                   komaros-installer install --plan plan.json --confirm WIPE-sdX [--dry-run]\n\n\
                 The installer refuses the disk that hosts the running system and requires the\n\
                 exact WIPE-* token printed in the plan. Boot the target machine from the\n\
                 KomarOS Installer ISO before running it.",
                komaros_core::VERSION
            );
        }
        other => {
            eprintln!("Unknown command {other}; run `komaros-installer help`");
            std::process::exit(2);
        }
    }
}
