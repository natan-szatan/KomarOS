use std::collections::HashMap;

use komaros_core::config::Config;
use komaros_core::paths::AppPaths;
use komaros_core::resources::GpuVendor;
use komaros_sys::driver;
use serde_json::Value;

mod firstboot;
mod update_cmd;

struct Opts {
    raw: Vec<String>,
    positionals: Vec<String>,
    flags: HashMap<String, String>,
    switches: Vec<String>,
}

impl Opts {
    fn parse() -> Self {
        let raw: Vec<String> = std::env::args().skip(1).collect();
        let mut positionals = vec![];
        let mut flags = HashMap::new();
        let mut switches = vec![];
        let mut i = 0;
        while i < raw.len() {
            let arg = &raw[i];
            if let Some(rest) = arg.strip_prefix("--") {
                if let Some((key, value)) = rest.split_once('=') {
                    flags.insert(key.to_string(), value.to_string());
                } else if matches!(
                    rest,
                    "help" | "yes" | "json" | "models" | "tests" | "dry-run" | "quiet"
                ) {
                    switches.push(rest.to_string());
                } else if i + 1 < raw.len() && !raw[i + 1].starts_with("--") {
                    flags.insert(rest.to_string(), raw[i + 1].clone());
                    i += 1;
                } else {
                    switches.push(rest.to_string());
                }
            } else {
                positionals.push(arg.clone());
            }
            i += 1;
        }
        Self {
            raw,
            positionals,
            flags,
            switches,
        }
    }

    fn flag(&self, name: &str) -> Option<&str> {
        self.flags.get(name).map(String::as_str)
    }

    fn switch(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }
}

fn base_url(paths: &AppPaths) -> String {
    if let Ok(url) = std::env::var("KOMAROS_URL") {
        if !url.is_empty() {
            return url.trim_end_matches('/').to_string();
        }
    }
    let config = Config::load_or_default(&paths.config_file).unwrap_or_default();
    format!("http://127.0.0.1:{}", config.server.port)
}

fn token(paths: &AppPaths) -> Option<String> {
    if let Ok(token) = std::env::var("KOMAROS_TOKEN") {
        if !token.is_empty() {
            return Some(token);
        }
    }
    std::fs::read_to_string(paths.home.join("cli-token"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

struct Client {
    http: reqwest::Client,
    base: String,
    token: Option<String>,
}

impl Client {
    fn new(paths: &AppPaths) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(900))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new()),
            base: base_url(paths),
            token: token(paths),
        }
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let mut builder = self.http.request(method, format!("{}{}", self.base, path));
        if let Some(token) = &self.token {
            builder = builder.bearer_auth(token);
        }
        builder
    }

    async fn get(&self, path: &str) -> Result<Value, String> {
        self.send(self.request(reqwest::Method::GET, path)).await
    }

    async fn post(&self, path: &str, body: Value) -> Result<Value, String> {
        self.send(self.request(reqwest::Method::POST, path).json(&body))
            .await
    }

    async fn put(&self, path: &str, body: Value) -> Result<Value, String> {
        self.send(self.request(reqwest::Method::PUT, path).json(&body))
            .await
    }

    async fn delete(&self, path: &str) -> Result<Value, String> {
        self.send(self.request(reqwest::Method::DELETE, path)).await
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> Result<Value, String> {
        let resp = request
            .send()
            .await
            .map_err(|e| format!("cannot reach {}: {e}. Is komarosd running?", self.base))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::String(text.clone()));
        if !status.is_success() {
            let message = value
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(|m| m.as_str())
                .unwrap_or(&text);
            return Err(format!("HTTP {status}: {message}"));
        }
        Ok(value)
    }
}

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
    );
}

fn table(headers: &[&str], rows: Vec<Vec<String>>) {
    let mut widths: Vec<usize> = headers.iter().map(|h| h.len()).collect();
    for row in &rows {
        for (i, cell) in row.iter().enumerate() {
            if i < widths.len() {
                widths[i] = widths[i].max(cell.chars().count());
            }
        }
    }
    let line = |cells: &[String]| {
        cells
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{:<width$}", c, width = widths[i]))
            .collect::<Vec<_>>()
            .join("  ")
    };
    println!(
        "{}",
        line(&headers.iter().map(|h| h.to_string()).collect::<Vec<_>>())
    );
    println!(
        "{}",
        widths
            .iter()
            .map(|w| "-".repeat(*w))
            .collect::<Vec<_>>()
            .join("  ")
    );
    for row in rows {
        println!("{}", line(&row));
    }
}

fn info(text: impl AsRef<str>) {
    println!("{}", text.as_ref());
}

fn ok(label: &str, detail: impl AsRef<str>) {
    println!("  [ok]   {label:<22} {}", detail.as_ref());
}

fn warn(label: &str, detail: impl AsRef<str>) {
    println!("  [warn] {label:<22} {}", detail.as_ref());
}

fn fail(label: &str, detail: impl AsRef<str>) {
    println!("  [fail] {label:<22} {}", detail.as_ref());
}

async fn doctor(paths: &AppPaths) -> Result<(), String> {
    info(format!("KomarOS {} Â· doctor", komaros_core::VERSION));
    info(format!("data directory: {}", paths.home.display()));
    match Config::load_or_default(&paths.config_file) {
        Ok(_) => ok("configuration", paths.config_file.display().to_string()),
        Err(e) => fail("configuration", e.to_string()),
    }
    match komaros_store::Store::open(&paths.db_file) {
        Ok(store) => ok(
            "database",
            format!(
                "schema v{}, {} tables, {} sessions",
                store.schema_version().unwrap_or(-1),
                store.health().unwrap_or(-1),
                store.list_sessions(1).map(|s| s.len()).unwrap_or(0)
            ),
        ),
        Err(e) => fail("database", e.to_string()),
    }
    match komaros_ai::ModelManager::new(&paths.models_dir).scan() {
        Ok(models) => ok("models", format!("{} local file(s)", models.len())),
        Err(e) => warn("models", e.to_string()),
    }
    let config = Config::load_or_default(&paths.config_file).unwrap_or_default();
    match komaros_core::secrets::SecretStore::open(&paths.home) {
        Ok(secrets) => match komaros_ai::build_registry(&config, paths, &secrets) {
            Ok(registry) => {
                let statuses = registry.refresh().await;
                if statuses.is_empty() {
                    warn("backends", "none configured");
                }
                for status in statuses {
                    let label = format!("backend:{}", status.id);
                    if status.available {
                        ok(&label, status.detail);
                    } else {
                        warn(&label, status.detail);
                    }
                }
            }
            Err(e) => fail("backends", e.to_string()),
        },
        Err(e) => fail("secrets", e.to_string()),
    }
    let snapshot = komaros_sys::snapshot();
    ok(
        "cpu",
        format!(
            "{} cores Â· {:.0}% Â· {}",
            snapshot.cpu.logical_cores,
            snapshot.cpu.usage_percent,
            if snapshot.cpu.simd.is_empty() {
                "no SIMD flags".to_string()
            } else {
                snapshot.cpu.simd.join(",")
            }
        ),
    );
    ok(
        "memory",
        format!(
            "{} MB available of {} MB",
            snapshot.memory.available_mb, snapshot.memory.total_mb
        ),
    );
    if snapshot.gpus.is_empty() {
        warn("gpu", "none detected; CPU inference only");
    }
    for gpu in &snapshot.gpus {
        ok(
            "gpu",
            format!(
                "{} Â· {} MB VRAM Â· {:?}{}",
                gpu.name,
                gpu.vram_total_mb,
                gpu.compute_backends,
                gpu.problem
                    .as_ref()
                    .map(|p| format!(" Â· {p}"))
                    .unwrap_or_default()
            ),
        );
    }
    let battery = komaros_sys::power::read_battery();
    if battery.present {
        ok(
            "battery",
            format!(
                "{:.0}% Â· {}",
                battery.percent,
                if battery.charging {
                    "charging"
                } else {
                    "discharging"
                }
            ),
        );
    } else {
        ok("battery", "no battery (mains)");
    }
    let ts = komaros_sys::tailscale::status();
    if ts.running {
        ok(
            "tailscale",
            format!(
                "{} Â· {}",
                ts.hostname.unwrap_or_default(),
                ts.ipv4.unwrap_or_default()
            ),
        );
    } else {
        warn("tailscale", ts.detail);
    }
    let tools = komaros_tools::ToolManager::new(
        std::sync::Arc::new(komaros_core::audit::MemoryAudit::default()),
        paths.workspace_dir.clone(),
        64 * 1024,
        30,
    );
    let statuses = tools.statuses(false);
    ok(
        "tools",
        format!(
            "{} of {} catalog tools installed",
            statuses.iter().filter(|t| t.installed).count(),
            statuses.len()
        ),
    );
    if komaros_tools::ocr::available() {
        ok("ocr", "tesseract present");
    } else {
        warn(
            "ocr",
            "tesseract not installed; vision needs a multimodal model",
        );
    }
    info("\nHTTP API: start it with `komaros serve` (or systemctl start komarosd).");
    Ok(())
}

async fn login(paths: &AppPaths, opts: &Opts) -> Result<(), String> {
    let user = opts
        .flag("user")
        .map(str::to_string)
        .or_else(|| std::env::var("KOMAROS_USER").ok())
        .unwrap_or_else(|| "admin".into());
    let password = opts
        .flag("password")
        .map(str::to_string)
        .or_else(|| std::env::var("KOMAROS_PASSWORD").ok())
        .unwrap_or_else(|| {
            eprint!("password for {user}: ");
            let mut line = String::new();
            let _ = std::io::stdin().read_line(&mut line);
            line.trim().to_string()
        });
    let client = Client {
        token: None,
        ..Client::new(paths)
    };
    let value = client
        .post(
            "/api/auth/login",
            serde_json::json!({"username": user, "password": password}),
        )
        .await?;
    let token = value["token"]
        .as_str()
        .ok_or("login response has no token")?;
    let path = paths.home.join("cli-token");
    std::fs::write(&path, token).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    ok("login", format!("token stored in {}", path.display()));
    Ok(())
}

async fn models(client: &Client, opts: &Opts) -> Result<(), String> {
    match opts.positionals.get(1).map(String::as_str) {
        None | Some("list") => {
            let data = client.get("/api/models").await?;
            let mut rows = vec![];
            if let Some(models) = data["runtime"].as_array() {
                for m in models {
                    rows.push(vec![
                        m["name"].as_str().unwrap_or("?").to_string(),
                        m["backend"].as_str().unwrap_or("?").to_string(),
                        m["context"].as_u64().unwrap_or(0).to_string(),
                        m["quant"].as_str().unwrap_or("").to_string(),
                        format!("{:.1} GB", m["size_bytes"].as_f64().unwrap_or(0.0) / 1e9),
                    ]);
                }
            }
            if rows.is_empty() {
                info("no models. Import one with `komaros models import <path.gguf>` or pull with `komaros models pull <name>`.");
            } else {
                table(&["NAME", "BACKEND", "CTX", "QUANT", "SIZE"], rows);
            }
            let active = &data["active"];
            info(format!(
                "\nactive: {} ({})",
                active["model"].as_str().unwrap_or("-"),
                active["backend"].as_str().unwrap_or("-")
            ));
            Ok(())
        }
        Some("import") => {
            let path = opts
                .positionals
                .get(2)
                .ok_or("usage: komaros models import <path>")?;
            let data = client
                .post("/api/models/import", serde_json::json!({"path": path}))
                .await?;
            print_json(&data);
            Ok(())
        }
        Some("pull") => {
            let name = opts
                .positionals
                .get(2)
                .ok_or("usage: komaros models pull <name>")?;
            let data = client
                .post("/api/models/pull", serde_json::json!({"model": name}))
                .await?;
            let job = data["job"].as_str().unwrap_or_default().to_string();
            info(format!("pull job {job}; waitingâ€¦"));
            wait_job(client, &job).await
        }
        Some("verify") => {
            let name = opts
                .positionals
                .get(2)
                .ok_or("usage: komaros models verify <name>")?;
            let data = client
                .post(
                    &format!("/api/models/{}/verify", urlencode(name)),
                    Value::Null,
                )
                .await?;
            print_json(&data["verification"]);
            Ok(())
        }
        Some("activate") => {
            let name = opts
                .positionals
                .get(2)
                .ok_or("usage: komaros models activate <name>")?;
            let backend = opts.flag("backend");
            let data = client
                .post(
                    "/api/models/activate",
                    serde_json::json!({"model": name, "backend": backend}),
                )
                .await?;
            print_json(&data);
            Ok(())
        }
        Some("profiles") => {
            let data = client.get("/api/models/profiles").await?;
            print_json(&data["profiles"]);
            Ok(())
        }
        Some(other) => Err(format!("unknown models subcommand {other}")),
    }
}

fn urlencode(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            other => format!("%{:02X}", other as u32 & 0xff),
        })
        .collect()
}

async fn wait_job(client: &Client, job: &str) -> Result<(), String> {
    for _ in 0..600 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let data = client.get(&format!("/v1/jobs/{job}")).await?;
        let status = data["job"]["status"].as_str().unwrap_or("");
        let stage = data["job"]["stage"].as_str().unwrap_or("");
        let progress = data["job"]["progress"].as_f64().unwrap_or(0.0);
        eprint!("\r{status:<10} {stage:<20} {:>3.0}%", progress * 100.0);
        if matches!(status, "done" | "failed" | "cancelled") {
            eprintln!();
            if status == "done" {
                let output = data["job"]["output"].as_str().unwrap_or("");
                if !output.is_empty() {
                    println!("{output}");
                } else {
                    info("job finished");
                }
                return Ok(());
            }
            return Err(format!(
                "job {status}: {}",
                data["job"]["error"].as_str().unwrap_or("no detail")
            ));
        }
    }
    Err("job did not finish within five minutes".into())
}

async fn agents(client: &Client, opts: &Opts) -> Result<(), String> {
    match opts.positionals.get(1).map(String::as_str) {
        None | Some("list") => {
            let data = client.get("/v1/agents").await?;
            let agents = data["agents"].as_array().cloned().unwrap_or_default();
            table(
                &["NAME", "ROLE", "MODEL", "LEVEL", "ENABLED"],
                agents
                    .iter()
                    .map(|a| {
                        vec![
                            a["name"].as_str().unwrap_or("?").to_string(),
                            a["role"].as_str().unwrap_or("").to_string(),
                            a["model"].as_str().unwrap_or("").to_string(),
                            a["level"].as_str().unwrap_or("").to_string(),
                            a["enabled"].as_bool().unwrap_or(false).to_string(),
                        ]
                    })
                    .collect(),
            );
            Ok(())
        }
        Some("run") => {
            let task = opts
                .positionals
                .get(2)
                .cloned()
                .ok_or("usage: komaros agents run \"task\" [--model NAME] [--agents a,b] [--workspace PATH] [--tests]")?;
            let body = serde_json::json!({
                "task": task,
                "model": opts.flag("model"),
                "agents": opts.flag("agents").map(|a| a.split(',').map(str::trim).collect::<Vec<_>>()).unwrap_or_default(),
                "workspace": opts.flag("workspace"),
                "run_tests": opts.switch("tests"),
                "level": opts.flag("level"),
            });
            let data = client.post("/v1/agents/run", body).await?;
            let job = data["job"].as_str().unwrap_or_default().to_string();
            info(format!("agent job {job}"));
            wait_job(client, &job).await
        }
        Some(other) => Err(format!("unknown agents subcommand {other}")),
    }
}

async fn tools(client: &Client, opts: &Opts) -> Result<(), String> {
    match opts.positionals.get(1).map(String::as_str) {
        None | Some("list") => {
            let data = client.get("/v1/tools").await?;
            let list = data["tools"].as_array().cloned().unwrap_or_default();
            table(
                &["ID", "CATEGORY", "LEVEL", "INSTALLED"],
                list.iter()
                    .map(|t| {
                        vec![
                            t["id"].as_str().unwrap_or("?").to_string(),
                            t["category"].as_str().unwrap_or("").to_string(),
                            t["level"].as_str().unwrap_or("").to_string(),
                            t["installed"].as_bool().unwrap_or(false).to_string(),
                        ]
                    })
                    .collect(),
            );
            Ok(())
        }
        Some("install") => {
            let profile = opts
                .positionals
                .get(2)
                .ok_or("usage: komaros tools install <profile> [--yes]")?;
            let dry = !opts.switch("yes");
            let data = client
                .post(
                    "/api/tools/install",
                    serde_json::json!({"profile": profile, "dry_run": dry, "confirmation": if dry { None } else { Some("INSTALL-TOOLS") }}),
                )
                .await?;
            print_json(&data);
            Ok(())
        }
        Some("run") => {
            let tool = opts
                .positionals
                .get(2)
                .cloned()
                .ok_or("usage: komaros tools run <tool> [argsâ€¦] [--confirm]")?;
            let args: Vec<String> = opts.positionals.iter().skip(3).cloned().collect();
            let data = client
                .post(
                    "/v1/tools/execute",
                    serde_json::json!({
                        "tool": tool,
                        "args": args,
                        "level": opts.flag("level").unwrap_or("user"),
                        "confirm": opts.switch("confirm"),
                    }),
                )
                .await?;
            print_json(&data["result"]);
            Ok(())
        }
        Some("profiles") => {
            let data = client.get("/api/tools/profiles").await?;
            print_json(&data["profiles"]);
            Ok(())
        }
        Some(other) => Err(format!("unknown tools subcommand {other}")),
    }
}

async fn run(paths: AppPaths) -> Result<(), String> {
    let opts = Opts::parse();
    let command = opts
        .positionals
        .first()
        .map(String::as_str)
        .unwrap_or("help");
    match command {
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        "version" | "--version" => {
            println!(
                "{} {} ({})",
                komaros_core::PRODUCT,
                komaros_core::VERSION,
                paths.home.display()
            );
            Ok(())
        }
        "init" => {
            paths.ensure().map_err(|e| e.to_string())?;
            let config = Config::init(&paths, komaros_core::paths::ProductEdition::detect())
                .map_err(|e| e.to_string())?;
            ok("data", paths.home.display().to_string());
            ok("config", paths.config_file.display().to_string());
            info(format!(
                "bind: {}:{}",
                config.server.bind, config.server.port
            ));
            info("next: `komaros serve` (or systemctl start komarosd) and open the panel in a browser.");
            Ok(())
        }
        "serve" => {
            paths.ensure().map_err(|e| e.to_string())?;
            let state = komaros_server::state::open(paths.clone()).map_err(|e| e.to_string())?;
            info(format!(
                "KomarOS {} starting on {}:{} (Ctrl+C to stop)",
                komaros_core::VERSION,
                state.config_snapshot().server.bind,
                state.config_snapshot().server.port
            ));
            komaros_server::serve(std::sync::Arc::new(state))
                .await
                .map_err(|e| e.to_string())
        }
        "doctor" => doctor(&paths).await,
        "firstboot" => {
            let options = firstboot::Options {
                assume_yes: opts.switch("yes"),
                force: opts.switch("force"),
                model: opts.flag("model").map(str::to_string),
                backend: opts.flag("backend").map(str::to_string),
                skip_network: opts.switch("skip-network"),
            };
            firstboot::run(&paths, options).await
        }
        "motd" => firstboot::motd(&paths),
        "update" => {
            let rollback = opts.switch("rollback");
            let apply = opts.switch("apply");
            let download = opts.switch("download");
            let install = opts.switch("install");
            let paths = paths.clone();
            // The update implementation uses reqwest's blocking client. Calling
            // it directly from the async main runtime panics when the client's
            // runtime is dropped, so give it a dedicated blocking thread.
            tokio::task::spawn_blocking(move || {
                if rollback {
                    update_cmd::rollback(&paths)
                } else if install {
                    update_cmd::install(&paths)
                } else if apply {
                    update_cmd::apply(&paths)
                } else if download {
                    update_cmd::download(&paths)
                } else {
                    update_cmd::check(&paths)
                }
            })
            .await
            .map_err(|e| format!("update task failed: {e}"))?
        }
        "config" => {
            if opts.positionals.get(1).map(String::as_str) == Some("init-linux") {
                let target = opts
                    .flag("path")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| paths.config_file.clone());
                firstboot::write_linux_config(&target).map(|_| {
                    println!("wrote default Linux configuration to {}", target.display());
                })
            } else {
                Err("usage: komaros config init-linux [--path FILE]".into())
            }
        }
        "login" => login(&paths, &opts).await,
        "logout" => {
            let _ = std::fs::remove_file(paths.home.join("cli-token"));
            ok("logout", "token removed");
            Ok(())
        }
        "status" => {
            let client = Client::new(&paths);
            let data = client.get("/v1/system/status").await?;
            if opts.switch("json") {
                print_json(&data);
                return Ok(());
            }
            info(format!(
                "{} {} Â· {} Â· uptime {}s",
                data["product"].as_str().unwrap_or("KomarOS"),
                data["version"].as_str().unwrap_or("?"),
                data["edition"].as_str().unwrap_or("?"),
                data["uptime_secs"].as_u64().unwrap_or(0)
            ));
            info(format!(
                "model: {} Â· backend: {} Â· compute: {}",
                data["model"]["active"].as_str().unwrap_or("-"),
                data["model"]["backend"].as_str().unwrap_or("-"),
                data["model"]["compute_mode"].as_str().unwrap_or("-")
            ));
            info(format!(
                "jobs: {} running, {} queued Â· tools: {}/{} installed",
                data["jobs"]["running"].as_u64().unwrap_or(0),
                data["jobs"]["queued"].as_u64().unwrap_or(0),
                data["tools"]["installed"].as_u64().unwrap_or(0),
                data["tools"]["total"].as_u64().unwrap_or(0)
            ));
            info(format!(
                "power: {} Â· battery: {}%",
                data["power"]["profile"].as_str().unwrap_or("-"),
                data["power"]["battery"]["percent"].as_f64().unwrap_or(-1.0)
            ));
            Ok(())
        }
        "models" => models(&Client::new(&paths), &opts).await,
        "backends" => {
            let data = Client::new(&paths).get("/api/backends").await?;
            let backends = data["backends"].as_array().cloned().unwrap_or_default();
            table(
                &["ID", "KIND", "AVAILABLE", "MODELS", "DETAIL"],
                backends
                    .iter()
                    .map(|b| {
                        vec![
                            b["id"].as_str().unwrap_or("").to_string(),
                            b["kind"].as_str().unwrap_or("").to_string(),
                            b["available"].as_bool().unwrap_or(false).to_string(),
                            b["model_count"].as_u64().unwrap_or(0).to_string(),
                            b["detail"].as_str().unwrap_or("").to_string(),
                        ]
                    })
                    .collect(),
            );
            Ok(())
        }
        "agents" => agents(&Client::new(&paths), &opts).await,
        "jobs" => {
            let client = Client::new(&paths);
            match opts.positionals.get(1).map(String::as_str) {
                Some("get") => {
                    let id = opts
                        .positionals
                        .get(2)
                        .ok_or("usage: komaros jobs get <id>")?;
                    let data = client.get(&format!("/v1/jobs/{}", urlencode(id))).await?;
                    if let Some(output) = data["job"]["output"].as_str() {
                        if !output.is_empty() {
                            println!("{output}");
                        } else {
                            print_json(&data["job"]);
                        }
                    }
                    Ok(())
                }
                _ => {
                    let data = client.get("/v1/jobs?limit=20").await?;
                    let jobs = data["jobs"].as_array().cloned().unwrap_or_default();
                    table(
                        &["ID", "KIND", "STATUS", "PROGRESS", "STAGE"],
                        jobs.iter()
                            .map(|j| {
                                vec![
                                    j["id"].as_str().unwrap_or("").to_string(),
                                    j["kind"].as_str().unwrap_or("").to_string(),
                                    j["status"].as_str().unwrap_or("").to_string(),
                                    format!(
                                        "{:.0}%",
                                        j["progress"].as_f64().unwrap_or(0.0) * 100.0
                                    ),
                                    j["stage"].as_str().unwrap_or("").to_string(),
                                ]
                            })
                            .collect(),
                    );
                    Ok(())
                }
            }
        }
        "tools" => tools(&Client::new(&paths), &opts).await,
        "map" => {
            let root = opts
                .positionals
                .get(1)
                .cloned()
                .unwrap_or_else(|| paths.workspace_dir.display().to_string());
            let root_path = std::path::PathBuf::from(&root);
            let index = komaros_code::index::index(&root_path).map_err(|e| e.to_string())?;
            let map = komaros_code::map::build(&root_path, &index).map_err(|e| e.to_string())?;
            let (json_path, html_path) =
                komaros_code::map::write(&root_path, &map).map_err(|e| e.to_string())?;
            let issues = komaros_code::map::validate(&map);
            info(format!(
                "{} nodes Â· {} edges Â· {} files Â· {} symbols",
                map.nodes.len(),
                map.edges.len(),
                index.stats.files,
                index.symbols.len()
            ));
            if !issues.is_empty() {
                for issue in issues {
                    warn("validation", issue);
                }
            }
            ok("json", json_path.display().to_string());
            ok("html", html_path.display().to_string());
            Ok(())
        }
        "memory" => {
            let client = Client::new(&paths);
            match opts.positionals.get(1).map(String::as_str) {
                Some("add") => {
                    let key = opts
                        .positionals
                        .get(2)
                        .ok_or("usage: komaros memory add <key> <content>")?;
                    let content = opts
                        .positionals
                        .get(3)
                        .ok_or("usage: komaros memory add <key> <content>")?;
                    let data = client
                        .post(
                            "/api/memory",
                            serde_json::json!({
                                "scope": opts.flag("scope").unwrap_or("long"),
                                "key": key,
                                "content": content,
                                "importance": 0.6,
                            }),
                        )
                        .await?;
                    print_json(&data);
                    Ok(())
                }
                Some("search") | None => {
                    let query = opts.positionals.get(2).cloned().unwrap_or_default();
                    let scope = opts.flag("scope").unwrap_or("long");
                    let data = client
                        .get(&format!(
                            "/api/memory?scope={}&q={}",
                            urlencode(scope),
                            urlencode(&query)
                        ))
                        .await?;
                    let items = data["items"].as_array().cloned().unwrap_or_default();
                    if items.is_empty() {
                        info("no memories matched");
                    }
                    for item in items {
                        info(format!(
                            "[{}] {}: {}",
                            item["scope"].as_str().unwrap_or(""),
                            item["key"].as_str().unwrap_or(""),
                            item["content"]
                                .as_str()
                                .unwrap_or("")
                                .chars()
                                .take(160)
                                .collect::<String>()
                        ));
                    }
                    Ok(())
                }
                Some(other) => Err(format!("unknown memory subcommand {other}")),
            }
        }
        "search" => {
            let query = opts
                .positionals
                .get(1)
                .cloned()
                .ok_or("usage: komaros search <query>")?;
            let data = Client::new(&paths)
                .post("/api/search/web", serde_json::json!({"query": query}))
                .await?;
            for result in data["results"].as_array().cloned().unwrap_or_default() {
                info(format!(
                    "{} â€” {}\n  {}",
                    result["title"].as_str().unwrap_or(""),
                    result["url"].as_str().unwrap_or(""),
                    result["snippet"].as_str().unwrap_or("")
                ));
            }
            Ok(())
        }
        "skills" => {
            let client = Client::new(&paths);
            match opts.positionals.get(1).map(String::as_str) {
                Some("import") => {
                    let path = opts
                        .positionals
                        .get(2)
                        .ok_or("usage: komaros skills import <dir>")?;
                    let data = client
                        .post("/api/skills/import", serde_json::json!({"path": path}))
                        .await?;
                    print_json(&data);
                    Ok(())
                }
                _ => {
                    let data = client.get("/api/skills").await?;
                    let skills = data["skills"].as_array().cloned().unwrap_or_default();
                    table(
                        &["NAME", "SOURCE", "ENABLED", "DESCRIPTION"],
                        skills
                            .iter()
                            .map(|s| {
                                vec![
                                    s["name"].as_str().unwrap_or("").to_string(),
                                    s["source"].as_str().unwrap_or("").to_string(),
                                    s["enabled"].as_bool().unwrap_or(true).to_string(),
                                    s["description"]
                                        .as_str()
                                        .unwrap_or("")
                                        .chars()
                                        .take(60)
                                        .collect(),
                                ]
                            })
                            .collect(),
                    );
                    Ok(())
                }
            }
        }
        "plugins" => {
            let client = Client::new(&paths);
            match opts.positionals.get(1).map(String::as_str) {
                Some("install") => {
                    let path = opts
                        .positionals
                        .get(2)
                        .ok_or("usage: komaros plugins install <dir>")?;
                    let data = client
                        .post("/api/plugins/install", serde_json::json!({"path": path}))
                        .await?;
                    print_json(&data);
                    Ok(())
                }
                _ => {
                    let data = client.get("/api/plugins").await?;
                    print_json(&data["plugins"]);
                    Ok(())
                }
            }
        }
        "backup" => {
            let data = Client::new(&paths)
                .post(
                    "/v1/system/backup",
                    serde_json::json!({"include_models": opts.switch("models")}),
                )
                .await?;
            ok("backup", data["path"].as_str().unwrap_or("?"));
            Ok(())
        }
        "restore" => {
            let path = opts
                .positionals
                .get(1)
                .ok_or("usage: komaros restore <zip> --yes")?;
            if !opts.switch("yes") {
                return Err("restore is destructive; pass --yes after checking the archive".into());
            }
            let data = Client::new(&paths)
                .post(
                    "/v1/system/restore",
                    serde_json::json!({"path": path, "confirm": true}),
                )
                .await?;
            print_json(&data);
            Ok(())
        }
        "drivers" => {
            let detection = komaros_sys::gpu::detect();
            if opts.switch("json") && !opts.switch("install") {
                print_json(&serde_json::to_value(&detection).map_err(|e| e.to_string())?);
                return Ok(());
            }
            info(format!(
                "KomarOS {} GPU drivers and firmware",
                komaros_core::VERSION
            ));
            if detection.gpus.is_empty() {
                warn("gpu", "no GPU detected by lspci/vulkan");
            }
            for gpu in &detection.gpus {
                info(format!(
                    "  gpu: {} | vendor: {:?} | kernel driver: {} | VRAM: {} MB | backends: {}{}",
                    gpu.name,
                    gpu.vendor,
                    if gpu.driver_version.is_empty() {
                        "-"
                    } else {
                        &gpu.driver_version
                    },
                    gpu.vram_total_mb,
                    if gpu.compute_backends.is_empty() {
                        "none".to_string()
                    } else {
                        gpu.compute_backends.join(",")
                    },
                    gpu.problem
                        .as_ref()
                        .map(|p| format!(" | note: {p}"))
                        .unwrap_or_default()
                ));
            }
            #[cfg(target_os = "linux")]
            {
                info("Bundled driver/firmware packages:");
                for pkg in [
                    "firmware-amd-graphics",
                    "firmware-intel-graphics",
                    "firmware-misc-nonfree",
                    "firmware-iwlwifi",
                    "firmware-realtek",
                    "mesa-vulkan-drivers",
                    "vulkan-tools",
                    "libvulkan1",
                    "clinfo",
                ] {
                    let out = komaros_sys::util::run_command(
                        "dpkg-query",
                        &["-W", "-f=${Status}", pkg],
                        std::time::Duration::from_secs(5),
                    );
                    let installed = out.success && out.stdout.contains("install ok installed");
                    if installed {
                        ok(pkg, "installed");
                    } else {
                        warn(pkg, "missing");
                    }
                }
            }
            let mut vendors: Vec<GpuVendor> = vec![];
            for gpu in &detection.gpus {
                if matches!(
                    gpu.vendor,
                    GpuVendor::Intel | GpuVendor::Amd | GpuVendor::Nvidia
                ) && !vendors.contains(&gpu.vendor)
                {
                    vendors.push(gpu.vendor);
                }
            }
            if vendors.is_empty() {
                info("No Intel/AMD/NVIDIA GPU found; nothing to plan.");
                return Ok(());
            }
            if opts.switch("install") {
                #[cfg(target_os = "linux")]
                {
                    let uid = komaros_sys::util::run_command(
                        "id",
                        &["-u"],
                        std::time::Duration::from_secs(5),
                    );
                    if uid.stdout.trim() != "0" {
                        return Err(
                            "installing drivers requires root: sudo komaros drivers --install"
                                .into(),
                        );
                    }
                }
                for vendor in vendors {
                    let plan = driver::plan(vendor);
                    info(format!("Plan for {vendor:?}:"));
                    for step in &plan.steps {
                        info(format!("  $ {}", step.command));
                    }
                    for warning in &plan.warnings {
                        warn("note", warning);
                    }
                    if !plan.automated {
                        continue;
                    }
                    let execution = driver::execute(&plan, &plan.confirmation_token, false);
                    for result in &execution.steps {
                        if result.success {
                            ok(&result.label, "ok");
                        } else {
                            fail(
                                &result.label,
                                result.output.lines().last().unwrap_or("command failed"),
                            );
                        }
                    }
                    if !execution.success {
                        return Err("driver installation failed; see the message above".into());
                    }
                }
                info("Drivers/firmware installed. Reboot if the kernel driver changed.");
                Ok(())
            } else {
                for vendor in vendors {
                    let plan = driver::plan(vendor);
                    info(format!(
                        "Plan for {vendor:?} (apply with: sudo komaros drivers --install):"
                    ));
                    for step in &plan.steps {
                        info(format!("  $ {}", step.command));
                    }
                    for warning in &plan.warnings {
                        warn("note", warning);
                    }
                }
                Ok(())
            }
        }
        "power" => {
            let data = Client::new(&paths).get("/v1/system/power").await?;
            info(format!(
                "profile: {} Â· battery: {:.0}% Â· charging: {}",
                data["profile"].as_str().unwrap_or("-"),
                data["battery"]["percent"].as_f64().unwrap_or(-1.0),
                data["battery"]["charging"].as_bool().unwrap_or(false)
            ));
            info(format!(
                "thresholds: normal {} Â· saver {} Â· conserve {} Â· critical {}",
                data["thresholds"]["normal"],
                data["thresholds"]["saver"],
                data["thresholds"]["conserve"],
                data["thresholds"]["critical"]
            ));
            Ok(())
        }
        "hardware" => {
            let data = Client::new(&paths).get("/v1/system/hardware").await?;
            if opts.switch("json") {
                print_json(&data);
            } else {
                let snap = &data["snapshot"];
                info(format!(
                    "{} Â· {} Â· {} cores Â· {} MB RAM",
                    snap["hostname"].as_str().unwrap_or("-"),
                    snap["os"].as_str().unwrap_or("-"),
                    snap["cpu"]["logical_cores"].as_u64().unwrap_or(0),
                    snap["memory"]["total_mb"].as_u64().unwrap_or(0)
                ));
                for gpu in snap["gpus"].as_array().cloned().unwrap_or_default() {
                    info(format!(
                        "gpu: {} Â· {} MB VRAM Â· {:?}",
                        gpu["name"].as_str().unwrap_or("?"),
                        gpu["vram_total_mb"].as_u64().unwrap_or(0),
                        gpu["compute_backends"]
                    ));
                }
                info(format!(
                    "plan: {:?} Â· {}",
                    data["plan"]["effective_mode"],
                    data["plan"]["reason"].as_str().unwrap_or("")
                ));
            }
            Ok(())
        }
        other => Err(format!("unknown command {other}; run `komaros help`")),
    }
}

fn print_help() {
    print!(
        "\
KomarOS {} â€” local AI system

USAGE
  komaros <command> [options]

COMMANDS
  init                         create the data directory and configuration
  serve                        run the daemon (panel + API on port 8080)
  doctor                       check configuration, database, models, backends, hardware
  drivers [--install]          show GPU/Vulkan drivers or install bundled firmware/packages (root)
  firstboot [--yes] [--force] [--model PATH] [--backend ID]   post-install setup
  motd                         terminal status block (real service/model state)
  update --check               check the configured update feed locally
  update --install             check, download, verify and install (root)
  update --download|--apply    download/verify or apply a staged update (root)
  update --rollback            restore the previous binaries
  config init-linux [--path]   write the default /etc/komaros configuration
  login [--user U]             obtain a session token and store it locally
  logout                       remove the stored token
  status                       system status (needs the daemon)
  models [list|import PATH|pull NAME|verify NAME|activate NAME|profiles]
  backends                     backend availability
  agents [list|run \"task\" --model M --agents a,b --workspace P --tests]
  jobs [list|get ID]
  tools [list|run TOOL [args]|install PROFILE|profiles]
  map PATH                     build .komaros/repomap.json and .html
  memory [add KEY CONTENT|search QUERY] [--scope S]
  search QUERY                 web search through the local daemon
  skills [list|import DIR]     skills (ECC/SKILL.md format)
  plugins [list|install DIR]
  backup [--models]            create a zip backup
  restore PATH --yes           restore a backup (destructive)
  power | hardware [--json]
  version

ENVIRONMENT
  KOMAROS_HOME     data directory override
  KOMAROS_URL      daemon URL (default from config)
  KOMAROS_TOKEN    API or session token (overrides the stored one)
",
        komaros_core::VERSION
    );
}

#[tokio::main]
async fn main() {
    let paths = match AppPaths::discover() {
        Ok(paths) => paths,
        Err(e) => {
            eprintln!("komaros: {e}");
            std::process::exit(2);
        }
    };
    let _ = komaros_core::logging::init(None);
    if let Err(e) = run(paths).await {
        eprintln!("komaros: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urlencode_escapes_slashes_and_spaces() {
        assert_eq!(urlencode("a b/c"), "a%20b%2Fc");
        assert_eq!(urlencode("safe-name_1.2~3"), "safe-name_1.2~3");
    }
}
