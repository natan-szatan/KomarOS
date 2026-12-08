//! First-boot setup. Runs on tty1 after installation (or manually), configures
//! the Linux paths, backend and optional model, verifies the result and writes
//! the completion marker.

use std::io::{self, IsTerminal, Write};
use std::path::Path;

use komaros_core::config::Config;
use komaros_core::paths::{AppPaths, ProductEdition};
use komaros_core::secrets::SecretStore;
use komaros_sys::hardware;

pub struct Options {
    pub assume_yes: bool,
    pub force: bool,
    pub model: Option<String>,
    pub backend: Option<String>,
    pub skip_network: bool,
}

fn ask(prompt: &str, default: &str) -> String {
    print!("{prompt}");
    if !default.is_empty() {
        print!(" [{default}]");
    }
    print!(": ");
    let _ = io::stdout().flush();
    let mut line = String::new();
    if io::stdin().read_line(&mut line).is_err() {
        return default.to_string();
    }
    let value = line.trim();
    if value.is_empty() {
        default.to_string()
    } else {
        value.to_string()
    }
}

fn confirm(prompt: &str, default_yes: bool) -> bool {
    if !io::stdin().is_terminal() {
        return default_yes;
    }
    let answer = ask(prompt, if default_yes { "yes" } else { "no" });
    answer.to_ascii_lowercase().starts_with('y')
}

fn banner() {
    println!();
    println!("  KomarOS {}", komaros_core::VERSION);
    println!("  LOCAL AI \u{2022} OFFLINE FIRST");
    println!("  First boot setup");
    println!("  ------------------------------------------------------------");
}

pub async fn run(paths: &AppPaths, options: Options) -> Result<(), String> {
    let marker = paths.home.join(".firstboot-done");
    if marker.exists() && !options.force {
        println!(
            "KomarOS first-boot already completed ({}).",
            marker.display()
        );
        println!("Use --force to run it again.");
        return Ok(());
    }
    paths.ensure().map_err(|e| e.to_string())?;
    let mut config = Config::init(paths, ProductEdition::detect()).map_err(|e| e.to_string())?;
    let interactive = io::stdin().is_terminal() && !options.assume_yes;

    banner();
    let snapshot = hardware::snapshot();
    println!(
        "  Hardware: {} cores, {} MB RAM, {}",
        snapshot.cpu.logical_cores,
        snapshot.memory.total_mb,
        if snapshot.gpus.is_empty() {
            "no GPU detected".to_string()
        } else {
            snapshot
                .gpus
                .iter()
                .map(|g| format!("{} ({} MB VRAM)", g.name, g.vram_total_mb))
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    println!("  Data:     {}", paths.home.display());
    println!("  Config:   {}", paths.config_file.display());
    println!();

    if interactive {
        let language = ask(
            "Language (pl/en)",
            if config.language.is_empty() {
                "pl"
            } else {
                &config.language
            },
        );
        config.language = language;
        let tz = ask(
            "Timezone",
            if config.timezone.is_empty() {
                "Europe/Warsaw"
            } else {
                &config.timezone
            },
        );
        config.timezone = tz;
    }

    if !options.skip_network {
        println!("Network interfaces:");
        if snapshot.network.interfaces.is_empty() {
            println!("  none detected");
        }
        for iface in &snapshot.network.interfaces {
            let up = snapshot.network.interfaces.iter().any(|i| {
                i.addresses
                    .iter()
                    .any(|a| !a.starts_with("127.") && !a.starts_with("::1"))
            });
            println!(
                "  {}  {}{}",
                iface.name,
                iface.addresses.join(", "),
                if up { "" } else { "  (link-local only)" }
            );
        }
        if interactive && confirm("Open the network settings (nmcli) after setup?", false) {
            println!("  Run: nmcli device status && nmcli device wifi list");
        }
    }

    let detection = komaros_sys::gpu::detect();
    if detection.gpus.is_empty() {
        println!("GPU: none usable; CPU inference will be used.");
    } else {
        for gpu in &detection.gpus {
            println!(
                "GPU: {} | {} MB VRAM | backends: {}{}",
                gpu.name,
                gpu.vram_total_mb,
                gpu.compute_backends.join(","),
                gpu.problem
                    .as_ref()
                    .map(|p| format!(" | {p}"))
                    .unwrap_or_default()
            );
        }
    }

    // Backend selection
    let secrets = SecretStore::open(&paths.home).map_err(|e| e.to_string())?;
    let registry =
        komaros_ai::build_registry(&config, paths, &secrets).map_err(|e| e.to_string())?;
    let statuses = registry.refresh().await;
    println!("\nAI backends:");
    for status in &statuses {
        println!(
            "  {:<10} {:<10} {}",
            status.id,
            if status.available {
                "available"
            } else {
                "unavailable"
            },
            status.detail
        );
    }
    let requested = options.backend.clone().or_else(|| {
        if interactive {
            let available: Vec<&str> = statuses
                .iter()
                .filter(|s| s.available)
                .map(|s| s.id.as_str())
                .collect();
            let default = available.first().copied().unwrap_or("mock");
            Some(ask(
                &format!(
                    "Backend ({})",
                    statuses
                        .iter()
                        .map(|s| s.id.as_str())
                        .collect::<Vec<_>>()
                        .join("/")
                ),
                default,
            ))
        } else {
            None
        }
    });
    if let Some(backend) = requested {
        if statuses.iter().any(|s| s.id == backend) || backend == "mock" {
            config.ai.default_backend = backend;
        } else {
            println!(
                "Unknown backend {backend}; keeping {}.",
                config.ai.default_backend
            );
        }
    }

    // Optional model import. Never download multi-gigabyte weights automatically.
    let model_path = options.model.clone().or_else(|| {
        if interactive {
            let value = ask("Path to a GGUF model (empty to skip)", "");
            (!value.is_empty()).then_some(value)
        } else {
            None
        }
    });
    if let Some(path) = model_path {
        let manager = komaros_ai::ModelManager::new(&paths.models_dir);
        match manager.import(Path::new(&path), false) {
            Ok(model) => {
                manager.write_manifest(&model).ok();
                config.ai.default_model = model.info.name.clone();
                config.ai.default_backend = "local".into();
                println!(
                    "Imported {} ({:.1} GB, {} context, {}).",
                    model.info.name,
                    model.info.size_bytes as f64 / 1e9,
                    model.info.context,
                    if model.info.quant.is_empty() {
                        "unknown quant"
                    } else {
                        &model.info.quant
                    }
                );
            }
            Err(e) => println!("Model import failed: {e}"),
        }
    }

    if config.ai.default_model.trim().is_empty() && config.ai.default_backend != "mock" {
        let any_available = statuses.iter().any(|s| s.available);
        if !any_available {
            config.ai.default_backend = "mock".into();
            config.ai.default_model = "mock-small".into();
            println!(
                "No backend is reachable and no model is configured; the deterministic mock backend is enabled \
                 so the panel is usable. Install Ollama or import a GGUF, then change it in Models."
            );
        }
    }

    config.validate().map_err(|e| e.to_string())?;
    config.save(&paths.config_file).map_err(|e| e.to_string())?;
    println!(
        "\nConfiguration written to {}.",
        paths.config_file.display()
    );

    // Diagnostics: verify the paths and the daemon state without claiming success
    // for something that was not checked.
    let db_path = &paths.db_file;
    let db_ok = komaros_store::Store::open(db_path).is_ok();
    println!(
        "Database:     {}",
        if db_ok { "ok" } else { "could not be opened" }
    );
    let server = format!("http://127.0.0.1:{}", config.server.port);
    let health = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()
    {
        Ok(client) => match client.get(format!("{server}/healthz")).send().await {
            Ok(response) => Some(response.status().is_success()),
            Err(_) => Some(false),
        },
        Err(_) => None,
    };
    println!(
        "Panel:        {} ({})",
        server,
        match health {
            Some(true) => "answering",
            Some(false) => "not answering yet",
            None => "not checked",
        }
    );
    println!("Models dir:   {}", paths.models_dir.display());
    println!("Logs dir:     {}", paths.logs_dir.display());

    if interactive {
        println!("\nNext steps:");
        println!(
            "  - open {server}/ and log in (admin credentials are in bootstrap-credentials.txt)"
        );
        println!("  - Models: import a GGUF or connect Ollama");
        println!("  - GPU: install a vendor driver only after reviewing the plan");
        if !confirm("Mark first boot as completed", true) {
            println!("Marker not written; first boot will run again.");
            return Ok(());
        }
    }
    std::fs::write(&marker, chrono::Utc::now().to_rfc3339()).map_err(|e| e.to_string())?;
    println!("\nFirst boot completed: {}", marker.display());
    Ok(())
}

/// Real terminal MOTD. It is printed by /etc/profile.d/komaros-motd.sh and only
/// reports what it can actually observe.
pub fn motd(paths: &AppPaths) -> Result<(), String> {
    let config = Config::load_or_default(&paths.config_file).unwrap_or_default();
    let green = if io::stdout().is_terminal() {
        "\x1b[38;5;78m"
    } else {
        ""
    };
    let dim = if io::stdout().is_terminal() {
        "\x1b[38;5;245m"
    } else {
        ""
    };
    let reset = if io::stdout().is_terminal() {
        "\x1b[0m"
    } else {
        ""
    };
    println!();
    println!(
        "{green}KomarOS{} {dim}LOCAL AI \u{2022} OFFLINE FIRST{reset}",
        komaros_core::VERSION
    );
    println!();

    let service = if cfg!(target_os = "linux") {
        std::process::Command::new("systemctl")
            .args(["is-active", "komaros.service"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unknown".into())
    } else {
        "not managed by systemd".into()
    };
    println!("  Core services: {}", service);

    let models = komaros_ai::ModelManager::new(&paths.models_dir)
        .scan()
        .map(|m| m.len())
        .unwrap_or(0);
    println!(
        "  AI backend:    {} ({}, {} local model file(s))",
        if config.ai.default_backend.is_empty() {
            "unset"
        } else {
            &config.ai.default_backend
        },
        if config.ai.default_model.is_empty() {
            "no model selected"
        } else {
            &config.ai.default_model
        },
        models
    );

    let snapshot = hardware::snapshot();
    println!(
        "  Hardware:      {} cores, {} MB RAM, {}",
        snapshot.cpu.logical_cores,
        snapshot.memory.total_mb,
        if snapshot.gpus.is_empty() {
            "no GPU".to_string()
        } else {
            snapshot
                .gpus
                .iter()
                .map(|g| g.name.clone())
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    println!(
        "  Panel:         http://127.0.0.1:{} / terminal: komaros doctor",
        config.server.port
    );
    println!();
    Ok(())
}

/// `komaros update --check` runs locally, so a systemd timer does not need a
/// session token.
pub fn update_check(paths: &AppPaths) -> Result<(), String> {
    let config = Config::load_or_default(&paths.config_file).unwrap_or_default();
    let feed = std::env::var("KOMAROS_UPDATE_FEED").unwrap_or_default();
    let info = komaros_sys::updates::check(komaros_core::VERSION, &config.updates.channel, &feed)
        .map_err(|e| e.to_string())?;
    let path = paths.home.join("update-status.json");
    let body = serde_json::to_vec_pretty(&info).map_err(|e| e.to_string())?;
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    if info.available {
        println!(
            "update available: {} -> {} (channel {})",
            info.current, info.latest, info.channel
        );
        if !info.notes.is_empty() {
            println!("{}", info.notes);
        }
    } else {
        println!(
            "no newer version (current {}, channel {})",
            info.current, info.channel
        );
    }
    println!("status written to {}", path.display());
    Ok(())
}

/// Write the default Linux configuration used by the packages when no file
/// exists. Called by the Debian postinst, never overwrites an existing file.
pub fn write_linux_config(path: &Path) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    let mut config = Config::default();
    config.edition = "desktop".into();
    config.server.bind = "127.0.0.1".into();
    config.server.port = 8080;
    config.ai.default_backend = "ollama".into();
    config.ai.default_model = String::new();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    config.save(path).map_err(|e| e.to_string())
}

/// Marker path shared with the systemd unit.
pub fn marker(paths: &AppPaths) -> std::path::PathBuf {
    paths.home.join(".firstboot-done")
}

/// Helper for tests: whether the first boot should run.
pub fn should_run(paths: &AppPaths) -> bool {
    !marker(paths).exists()
}
