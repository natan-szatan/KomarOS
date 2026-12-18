use std::sync::Arc;

use komaros_core::paths::AppPaths;
use komaros_server::state;
use tracing::{error, info, warn};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let role = args
        .iter()
        .position(|a| a == "--role")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .or_else(|| {
            args.iter()
                .find_map(|a| a.strip_prefix("--role=").map(str::to_string))
        });
    if let Some(role) = role {
        let backend = args
            .iter()
            .position(|a| a == "--backend" || a == "--agent")
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_else(|| "cpu".into());
        let result = match role.as_str() {
            "battery-manager" => komaros_server::battery::run_battery_manager().await,
            "hardware-monitor" => komaros_server::battery::run_hardware_monitor().await,
            "agent" => komaros_server::battery::run_agent_worker(&backend).await,
            other => {
                eprintln!("KomarOS: unknown role {other}");
                std::process::exit(2);
            }
        };
        if let Err(e) = result {
            eprintln!("KomarOS role {role} stopped: {e}");
            std::process::exit(1);
        }
        return;
    }
    let paths = match AppPaths::discover() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("KomarOS: cannot determine the data directory: {e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = komaros_core::logging::init(Some(&paths)) {
        eprintln!("KomarOS: logging initialisation failed: {e}");
    }
    if let Err(e) = paths.ensure() {
        error!(error = %e, "cannot create the data directories");
        std::process::exit(2);
    }

    // A second instance would corrupt the SQLite state; fail early and clearly.
    let lock_path = paths.home.join("komarosd.lock");
    let _lock = match acquire_lock(&lock_path) {
        Ok(lock) => lock,
        Err(e) => {
            eprintln!("KomarOS: {e}");
            std::process::exit(3);
        }
    };

    let state = match state::open(paths.clone()) {
        Ok(state) => Arc::new(state),
        Err(e) => {
            error!(error = %e, "cannot open KomarOS state");
            eprintln!("KomarOS: cannot start: {e}");
            std::process::exit(1);
        }
    };
    let config = state.config_snapshot();
    let mut bind = config.server.bind.clone();
    if config.server.tailscale_bind && (bind == "127.0.0.1" || bind == "localhost") {
        warn!("server.tailscale_bind is enabled; listening on all interfaces");
        bind = "0.0.0.0".into();
    }
    let addr = format!("{bind}:{}", config.server.port);
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(listener) => listener,
        Err(e) => {
            error!(%addr, error = %e, "cannot bind the HTTP listener");
            eprintln!("KomarOS: cannot bind {addr}: {e}");
            std::process::exit(1);
        }
    };

    println!(
        "\n  KomarOS {} · edition {}\n  panel:  http://{}:{}\n  api:    http://{}:{}/v1\n  data:   {}\n",
        komaros_core::VERSION,
        state.edition.as_str(),
        if bind == "0.0.0.0" { "127.0.0.1" } else { &bind },
        config.server.port,
        if bind == "0.0.0.0" { "127.0.0.1" } else { &bind },
        config.server.port,
        paths.home.display()
    );
    info!(%addr, edition = state.edition.as_str(), "KomarOS daemon starting");

    let monitor_state = state.clone();
    tokio::spawn(async move {
        komaros_server::job_monitor::writer_loop(monitor_state).await;
    });
    let app = komaros_server::app(state.clone());
    let server = axum::serve(listener, app).with_graceful_shutdown(shutdown_signal());
    if let Err(e) = server.await {
        error!(error = %e, "HTTP server stopped with an error");
    }
    info!("KomarOS daemon stopped");
    println!("KomarOS daemon stopped.");
}

/// Held for the lifetime of the process. The file is removed on shutdown.
struct LockFile(std::path::PathBuf);

impl Drop for LockFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn acquire_lock(path: &std::path::Path) -> Result<LockFile, String> {
    use std::io::Write;
    if let Ok(existing) = std::fs::read_to_string(path) {
        if let Ok(pid) = existing.trim().parse::<u32>() {
            if process_alive(pid) && pid != std::process::id() {
                return Err(format!(
                    "another komarosd is already running (pid {pid}); stop it first"
                ));
            }
        }
    }
    let mut file =
        std::fs::File::create(path).map_err(|e| format!("cannot write lock file: {e}"))?;
    write!(file, "{}", std::process::id()).map_err(|e| e.to_string())?;
    Ok(LockFile(path.to_path_buf()))
}

fn process_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(target_os = "windows")]
    {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string()))
            .unwrap_or(false)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = pid;
        false
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("cannot install Ctrl+C handler");
    };
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("cannot install SIGTERM handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    println!("\nKomarOS: shutting down…");
}
