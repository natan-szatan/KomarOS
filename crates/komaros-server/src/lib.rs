//! KomarOS daemon library: HTTP API, OpenAI-compatible surface and web panel.

pub mod auth;
pub mod battery;
pub mod error;
pub mod job_monitor;
pub mod routes;
pub mod state;
pub mod web;
pub mod ws;

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use komaros_core::auth::hash_token;
use serde_json::json;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{Any, CorsLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use routes::{agents, chat, code, files, misc, models, system, tools, v1, v1_code};
use state::AppState;

/// Build the complete HTTP application.
pub fn app(state: Arc<AppState>) -> Router {
    let config = state.config_snapshot();
    let api = Router::new()
        // --- system -------------------------------------------------------
        .route("/system/status", get(system::status))
        .route("/system/summary", get(system::summary))
        .route("/system/hardware", get(system::hardware))
        .route("/system/network", get(system::network))
        .route(
            "/system/power",
            get(system::power_get).put(system::power_put),
        )
        .route("/system/logs", get(system::logs))
        .route("/system/audit", get(system::audit))
        .route("/system/gpu", get(system::gpu))
        .route("/system/gpu/plan", post(system::gpu_plan))
        .route("/system/gpu/driver", post(system::gpu_driver))
        .route("/system/services", get(system::services_list))
        .route(
            "/system/services/{name}/action",
            post(system::service_action),
        )
        .route("/system/updates", get(system::updates_get))
        .route("/system/update/check", post(system::updates_check))
        .route("/system/backup", post(system::backup_create))
        .route("/system/restore", post(system::backup_restore))
        .route("/system/benchmark", get(system::benchmark_run))
        .route("/system/tailscale", get(system::tailscale_info))
        .route("/system/tailscale/install", post(system::tailscale_install))
        .route("/system/tailscale/up", post(system::tailscale_up))
        .route(
            "/system/compute-mode",
            get(system::compute_mode_get).put(system::compute_mode_put),
        )
        // --- models -------------------------------------------------------
        .route("/models", get(models::list_models))
        .route("/models/import", post(models::import_model))
        .route("/models/pull", post(models::pull_model))
        .route("/models/profiles", get(models::profiles))
        .route("/models/activate", post(models::activate))
        .route("/models/{name}", delete(models::delete_model))
        .route("/models/{name}/verify", post(models::verify_model))
        .route("/models/{name}/load", post(models::load_model))
        .route("/models/{name}/unload", post(models::unload_model))
        .route("/backends", get(models::backends))
        // --- chat ---------------------------------------------------------
        .route("/chat/completions", post(chat::chat_completions))
        .route("/responses", post(chat::responses))
        .route("/embeddings", post(chat::embeddings))
        .route("/images/analyze", post(chat::analyze_image))
        // --- sessions -----------------------------------------------------
        .route(
            "/sessions",
            get(chat::list_sessions).post(chat::create_session),
        )
        .route("/sessions/search", get(chat::search_sessions))
        .route(
            "/sessions/{id}",
            get(chat::get_session)
                .patch(chat::patch_session)
                .delete(chat::delete_session),
        )
        .route("/sessions/{id}/messages", get(chat::session_messages))
        // --- agents -------------------------------------------------------
        .route("/agents", get(agents::list).post(agents::create))
        .route("/agents/roles", get(agents::role_catalog))
        .route("/agents/run", post(agents::run))
        .route(
            "/agents/{name}",
            patch(agents::patch).delete(agents::delete),
        )
        .route("/agents/create", post(agents::create))
        .route("/jobs", get(agents::jobs))
        .route("/jobs/{id}", get(agents::job))
        .route("/jobs/{id}/cancel", post(agents::cancel))
        // --- code ---------------------------------------------------------
        .route("/code/map", post(code::build_map))
        .route("/code/impact", post(code::analyse_impact))
        .route("/code/search", post(code::search))
        .route("/code/read", post(code::read))
        .route("/code/edit", post(code::apply_edit))
        .route("/code/write", post(code::write_file))
        .route("/code/revert", post(code::revert))
        .route("/code/backups", post(code::backups))
        .route("/code/test", post(code::run_tests))
        .route("/code/projects", get(code::projects))
        .route("/code/project", post(code::create_project))
        .route("/code/git/status", post(code::git_status))
        .route("/code/git/log", post(code::git_log))
        .route("/code/git/commit", post(code::git_commit))
        // --- tools --------------------------------------------------------
        .route("/tools", get(tools::list))
        .route("/tools/execute", post(tools::execute))
        .route("/tools/profiles", get(tools::profiles))
        .route("/tools/kali/categories", get(tools::kali_categories))
        .route("/tools/confirmation/{tool}", get(tools::confirmation))
        .route("/tools/install", post(tools::install))
        .route("/tools/kali/install", post(tools::install))
        .route("/tools/history", get(tools::history))
        .route("/plugins", get(tools::plugins_list))
        .route("/plugins/install", post(tools::plugins_install))
        .route(
            "/plugins/{name}",
            patch(tools::plugins_enable).delete(tools::plugins_remove),
        )
        .route("/plugins/{name}/call", post(tools::plugins_call))
        // --- files --------------------------------------------------------
        .route("/files", get(files::list).post(files::upload_json))
        .route("/files/upload", post(files::upload_json))
        .route("/files/upload/raw", post(files::upload_raw))
        .route("/files/{id}", delete(files::delete))
        .route("/files/{id}/content", get(files::content))
        .route("/files/{id}/text", get(files::text))
        .route("/vision/ocr", post(files::ocr))
        .route("/vision/status", get(files::vision_status))
        // --- memory -------------------------------------------------------
        .route(
            "/memory",
            get(misc::memory_list)
                .post(misc::memory_write)
                .delete(misc::memory_delete),
        )
        .route("/memory/scopes", get(misc::memory_scopes))
        .route("/memory/summarise", post(misc::memory_summarise))
        .route("/memory/{id}", delete(misc::memory_delete_by_id))
        // --- search -------------------------------------------------------
        .route("/search/web", post(misc::web_search))
        .route("/search/fetch", post(misc::fetch_page))
        // --- skills -------------------------------------------------------
        .route("/skills", get(misc::skills_list))
        .route("/skills/import", post(misc::skills_import))
        .route("/skills/create", post(misc::skills_create))
        .route(
            "/skills/{name}",
            get(misc::skills_get)
                .patch(misc::skills_patch)
                .delete(misc::skills_delete),
        )
        // --- settings and identity ---------------------------------------
        .route("/settings", get(misc::settings_get).put(misc::settings_put))
        .route("/settings/secret", post(misc::secret_set))
        .route("/settings/secret/{key}", delete(misc::secret_delete))
        .route("/users", get(misc::users))
        .route("/auth/status", get(auth::status))
        .route("/auth/setup", post(auth::setup))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route("/auth/users", post(auth::create_user))
        .route("/tokens", get(auth::list_tokens).post(auth::create_token))
        .route("/tokens/{id}", delete(auth::revoke_token))
        .route("/tokens/{id}/revoke", post(auth::revoke_token))
        .with_state(state.clone());

    // Server Edition API (`/api/v1`). Existing `/api` and `/v1` routes remain
    // available for compatibility.
    let api_v1 = Router::new()
        .route("/chat/gpu", post(v1::chat_gpu))
        .route("/chat/cpu", post(v1::chat_cpu))
        .route("/images/analyze", post(chat::analyze_image))
        .route("/images/generate", post(v1::images_generate))
        .route("/images/models", get(v1::images_models))
        .route("/system", get(v1::system_status))
        .route("/system/cpu", get(v1::system_cpu))
        .route("/system/ram", get(v1::system_ram))
        .route("/system/gpu", get(v1::system_gpu))
        .route("/system/temperatures", get(v1::system_temperatures))
        .route("/system/storage", get(v1::system_storage))
        .route("/system/network", get(v1::system_network_api))
        .route("/battery", get(v1::battery_get))
        .route(
            "/battery/policy",
            get(v1::battery_policy_get).put(v1::battery_policy_put),
        )
        .route("/battery/actions", post(v1::battery_actions))
        .route("/battery/events", get(v1::battery_events))
        .route("/battery/stream", get(v1::battery_stream))
        .route("/agents", get(v1::agents_all))
        .route("/agents/tasks", get(v1::agents_tasks))
        .route("/agents/gpu", get(v1::agent_gpu))
        .route("/agents/cpu", get(v1::agent_cpu))
        .route("/agents/gpu/start", post(v1::agent_gpu_start))
        .route("/agents/gpu/stop", post(v1::agent_gpu_stop))
        .route("/agents/cpu/start", post(v1::agent_cpu_start))
        .route("/agents/cpu/stop", post(v1::agent_cpu_stop))
        .route(
            "/files/upload",
            post(v1::files_upload).layer(DefaultBodyLimit::max(25 * 1024 * 1024)),
        )
        .route("/files/{id}", get(files::get_meta).delete(files::delete))
        .route("/code/run", post(v1_code::run_code))
        .route("/code/test", post(v1_code::test_code))
        .route("/code/jobs/{id}", get(v1_code::job_get))
        .route("/tools", get(tools::list))
        .route("/tools/install", post(tools::install))
        .route("/tools/run", post(tools::execute))
        .route("/tools/jobs/{id}", get(v1::tool_job))
        .route("/tools/{name}", get(v1::tool_get))
        .route("/openapi.json", get(v1::openapi_v1))
        .route("/docs", get(v1::docs_html))
        .with_state(state.clone());

    let origins: Vec<HeaderValue> = config
        .server
        .cors_origins
        .iter()
        .filter_map(|o| o.parse().ok())
        .collect();
    let cors = if origins.is_empty() {
        CorsLayer::new()
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
            ])
            .allow_headers(Any)
    } else {
        CorsLayer::new()
            .allow_origin(origins)
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
            ])
            .allow_headers(Any)
    };

    Router::new()
        .route("/healthz", get(misc::healthz))
        .route("/openapi.json", get(misc::openapi))
        .nest("/api", api.clone())
        .nest("/api/v1", api_v1)
        .nest("/v1", v1_routes(state.clone()))
        .route("/ws", get(ws::handler))
        .fallback(get(web::serve))
        .layer(DefaultBodyLimit::max(25 * 1024 * 1024))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            rate_limit,
        ))
        .layer(axum::middleware::from_fn(security_headers))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(config.server.request_timeout_secs.max(30)),
        ))
        .layer(CompressionLayer::new())
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// The OpenAI-compatible surface, plus the system endpoints that clients use.
fn v1_routes(state: Arc<AppState>) -> Router<Arc<AppState>> {
    Router::new()
        .route("/models", get(models::v1_models))
        .route("/chat/completions", post(chat::chat_completions))
        .route("/responses", post(chat::responses))
        .route("/embeddings", post(chat::embeddings))
        .route("/images/analyze", post(chat::analyze_image))
        .route("/files", get(files::list).post(files::upload_json))
        .route("/files/{id}", delete(files::delete))
        .route("/files/{id}/content", get(files::content))
        .route("/files/{id}/text", get(files::text))
        .route("/tools", get(tools::list))
        .route("/tools/execute", post(tools::execute))
        .route("/tools/run", post(tools::execute))
        .route("/tools/{tool}/run", post(tools::execute_named))
        .route("/agents", get(agents::list))
        .route("/agents/run", post(agents::run))
        .route("/jobs", get(agents::jobs))
        .route("/jobs/{id}", get(agents::job))
        .route("/system/status", get(system::status))
        .route("/system/summary", get(system::summary))
        .route("/system/hardware", get(system::hardware))
        .route("/system/network", get(system::network))
        .route(
            "/system/power",
            get(system::power_get).put(system::power_put),
        )
        .route("/system/gpu", get(system::gpu))
        .route("/system/gpu/plan", post(system::gpu_plan))
        .route("/system/gpu/execute", post(system::gpu_driver))
        .route("/system/services", get(system::services_list))
        .route("/system/tailscale", get(system::tailscale_info))
        .route("/system/tailscale/install", post(system::tailscale_install))
        .route("/system/tailscale/up", post(system::tailscale_up))
        .route("/system/updates", get(system::updates_get))
        .route("/system/update/check", post(system::updates_check))
        .route("/system/backup", post(system::backup_create))
        .route("/system/restore", post(system::backup_restore))
        .route("/system/audit", get(system::audit))
        .route("/system/logs", get(system::logs))
        .route("/system/users", get(misc::users))
        .route("/system/benchmark", get(system::benchmark_run))
        .with_state(state)
}

/// Bind and serve until Ctrl+C / SIGTERM. Shared by `komarosd` and `komaros serve`.
pub async fn serve(state: Arc<AppState>) -> std::io::Result<()> {
    let monitor_state = state.clone();
    tokio::spawn(async move {
        job_monitor::writer_loop(monitor_state).await;
    });
    let config = state.config_snapshot();
    let mut bind = config.server.bind.clone();
    if config.server.tailscale_bind && (bind == "127.0.0.1" || bind == "localhost") {
        bind = "0.0.0.0".into();
    }
    let addr = format!("{bind}:{}", config.server.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    let shown = if bind == "0.0.0.0" {
        "127.0.0.1"
    } else {
        &bind
    };
    println!(
        "\n  KomarOS {} · edition {}\n  panel:  http://{shown}:{}\n  api:    http://{shown}:{}/v1\n  data:   {}\n",
        komaros_core::VERSION,
        state.edition.as_str(),
        config.server.port,
        config.server.port,
        state.paths.home.display()
    );
    axum::serve(listener, app(state))
        .with_graceful_shutdown(async {
            let ctrl_c = async {
                let _ = tokio::signal::ctrl_c().await;
            };
            #[cfg(unix)]
            let terminate = async {
                if let Ok(mut signal) =
                    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                {
                    signal.recv().await;
                }
            };
            #[cfg(not(unix))]
            let terminate = std::future::pending::<()>();
            tokio::select! {
                _ = ctrl_c => {},
                _ = terminate => {},
            }
            println!("\nKomarOS: shutting down…");
        })
        .await
}

async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self' ws: wss:; font-src 'self' data:",
        ),
    );
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    response
}

async fn rate_limit(State(state): State<Arc<AppState>>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    if path == "/healthz" {
        return next.run(request).await;
    }
    let key = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(|v| hash_token(v))
        .unwrap_or_else(|| format!("anon:{path}"));
    let limit = state.config_snapshot().server.rate_limit_per_minute;
    if !state.check_rate(&key, limit) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({
                "error": {
                    "message": "rate limit exceeded; retry in a minute",
                    "type": "resource_exhausted",
                    "code": "rate_limited"
                }
            })),
        )
            .into_response();
    }
    next.run(request).await
}
