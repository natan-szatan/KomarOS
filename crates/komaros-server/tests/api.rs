use std::sync::Arc;

use axum::Router;
use komaros_core::config::Config;
use komaros_core::paths::AppPaths;
use komaros_server::state::AppState;
use serde_json::{json, Value};

struct TestServer {
    base: String,
    token: String,
    state: Arc<AppState>,
    _dir: tempfile::TempDir,
}

async fn spawn_server() -> TestServer {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::new(dir.path().join("home"));
    paths.ensure().unwrap();
    let mut config = Config::default();
    config.security.require_auth = true;
    config.security.session_ttl_hours = 1;
    for backend in &mut config.ai.backends {
        backend.enabled = false;
    }
    config.ai.allow_mock = true;
    config.ai.default_model = "mock-small".into();
    config.server.rate_limit_per_minute = 100_000;
    let state = Arc::new(AppState::load(paths, config).unwrap());

    // An admin API token created directly in the store; the HTTP login flow is
    // tested separately.
    let (plain, hash, label) = komaros_core::auth::generate_api_token();
    state
        .store
        .create_api_token(&komaros_store::ApiTokenRecord {
            id: "tok_test".into(),
            label,
            token_hash: hash,
            role: "admin".into(),
            created_at: chrono::Utc::now().to_rfc3339(),
            last_used: None,
            revoked: false,
        })
        .unwrap();

    let app: Router = komaros_server::app(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    TestServer {
        base: format!("http://{addr}"),
        token: plain,
        state,
        _dir: dir,
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap()
}

async fn get(server: &TestServer, path: &str) -> (u16, Value) {
    let resp = client()
        .get(format!("{}{}", server.base, path))
        .bearer_auth(&server.token)
        .send()
        .await
        .unwrap();
    let status = resp.status().as_u16();
    let body = resp.json().await.unwrap_or(Value::Null);
    (status, body)
}

async fn post(server: &TestServer, path: &str, body: Value) -> (u16, Value) {
    let resp = client()
        .post(format!("{}{}", server.base, path))
        .bearer_auth(&server.token)
        .json(&body)
        .send()
        .await
        .unwrap();
    let status = resp.status().as_u16();
    let value = resp.json().await.unwrap_or(Value::Null);
    (status, value)
}

#[tokio::test]
async fn health_is_public_but_api_requires_auth() {
    let server = spawn_server().await;
    let health = client()
        .get(format!("{}/healthz", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(health.status(), 200);
    let body: Value = health.json().await.unwrap();
    assert_eq!(body["ok"], true);

    let unauthorized = client()
        .get(format!("{}/v1/models", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), 401);

    let (status, models) = get(&server, "/v1/models").await;
    assert_eq!(status, 200);
    assert_eq!(models["object"], "list");
    let names: Vec<&str> = models["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert!(names.contains(&"mock-small"), "{names:?}");
}

#[tokio::test]
async fn login_flow_creates_a_session_token() {
    let server = spawn_server().await;
    // Create a known user (the seeded admin has a random password).
    let hash = komaros_core::auth::hash_password("test-password-123").unwrap();
    server
        .state
        .store
        .create_user(&komaros_store::UserRecord {
            id: "usr_test".into(),
            username: "tester".into(),
            password_hash: hash,
            role: "user".into(),
            created_at: chrono::Utc::now().to_rfc3339(),
            last_login: None,
            failed_attempts: 0,
            locked_until: None,
        })
        .unwrap();

    let resp = client()
        .post(format!("{}/api/auth/login", server.base))
        .json(&json!({"username":"tester","password":"test-password-123"}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    let token = body["token"].as_str().unwrap().to_string();
    assert!(token.starts_with("kss_"));

    let me = client()
        .get(format!("{}/api/auth/me", server.base))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(me.status(), 200);
    let me: Value = me.json().await.unwrap();
    assert_eq!(me["principal"]["name"], "tester");

    let wrong = client()
        .post(format!("{}/api/auth/login", server.base))
        .json(&json!({"username":"tester","password":"nope"}))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), 401);
}

#[tokio::test]
async fn first_run_setup_creates_admin_and_session() {
    let server = spawn_server().await;

    let status = client()
        .get(format!("{}/api/auth/status", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(status.status(), 200);
    let status: Value = status.json().await.unwrap();
    assert_eq!(status["setup_required"], true, "{status}");
    assert_eq!(status["user_count"], 0);

    let resp = client()
        .post(format!("{}/api/auth/setup", server.base))
        .json(&json!({"username":"natan","password":"komaros-live"}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["role"], "admin");
    let token = body["token"].as_str().unwrap().to_string();
    assert!(token.starts_with("kss_"));

    let me = client()
        .get(format!("{}/api/auth/me", server.base))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(me.status(), 200);
    let me: Value = me.json().await.unwrap();
    assert_eq!(me["principal"]["name"], "natan");
    assert!(me["principal"]["level"]
        .as_str()
        .unwrap()
        .eq_ignore_ascii_case("admin"));

    // Setup is a one-shot door: a second call must not add another admin.
    let again = client()
        .post(format!("{}/api/auth/setup", server.base))
        .json(&json!({"username":"intruder","password":"komaros-live"}))
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), 409);

    let status = client()
        .get(format!("{}/api/auth/status", server.base))
        .send()
        .await
        .unwrap();
    let status: Value = status.json().await.unwrap();
    assert_eq!(status["setup_required"], false);
    assert_eq!(status["user_count"], 1);
}

#[tokio::test]
async fn chat_completion_runs_on_the_local_mock_backend() {
    let server = spawn_server().await;
    let (status, body) = post(
        &server,
        "/v1/chat/completions",
        json!({
            "model": "mock-small",
            "messages": [{"role":"user","content":"hello from the test"}]
        }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["object"], "chat.completion");
    assert!(body["choices"][0]["message"]["content"]
        .as_str()
        .unwrap()
        .contains("[mock]"));
    assert!(body["usage"]["total_tokens"].as_u64().unwrap() > 0);
    assert_eq!(body["komaros"]["backend"], "mock");
}

#[tokio::test]
async fn streaming_chat_emits_sse_and_done() {
    let server = spawn_server().await;
    let resp = client()
        .post(format!("{}/v1/chat/completions", server.base))
        .bearer_auth(&server.token)
        .json(&json!({
            "model": "mock-small",
            "stream": true,
            "messages": [{"role":"user","content":"stream please"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let text = resp.text().await.unwrap();
    assert!(text.contains("chat.completion.chunk"), "{text}");
    assert!(text.contains("[DONE]"));
    let mut content = String::new();
    for line in text.lines() {
        let Some(data) = line.strip_prefix("data: ") else {
            continue;
        };
        if data == "[DONE]" {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<Value>(data) {
            if let Some(piece) = value["choices"][0]["delta"]["content"].as_str() {
                content.push_str(piece);
            }
        }
    }
    assert!(
        content.contains("stream please"),
        "accumulated: {content:?}"
    );
}

#[tokio::test]
async fn sessions_persist_both_turns() {
    let server = spawn_server().await;
    let (status, created) = post(
        &server,
        "/api/sessions",
        json!({"title":"API test","model":"mock-small","agent":"main"}),
    )
    .await;
    assert_eq!(status, 200);
    let session = created["session"]["id"].as_str().unwrap().to_string();

    let (status, _) = post(
        &server,
        "/v1/chat/completions",
        json!({
            "model": "mock-small",
            "komaros_session": session,
            "messages": [{"role":"user","content":"remember this"}]
        }),
    )
    .await;
    assert_eq!(status, 200);
    let (status, detail) = get(&server, &format!("/api/sessions/{session}")).await;
    assert_eq!(status, 200);
    let messages = detail["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2, "{detail}");
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[1]["role"], "assistant");
}

#[tokio::test]
async fn read_only_tokens_cannot_import_models() {
    let server = spawn_server().await;
    let (plain, hash, label) = komaros_core::auth::generate_api_token();
    server
        .state
        .store
        .create_api_token(&komaros_store::ApiTokenRecord {
            id: "tok_ro".into(),
            label,
            token_hash: hash,
            role: "readonly".into(),
            created_at: chrono::Utc::now().to_rfc3339(),
            last_used: None,
            revoked: false,
        })
        .unwrap();
    let resp = client()
        .post(format!("{}/api/models/import", server.base))
        .bearer_auth(&plain)
        .json(&json!({"path":"/tmp/whatever.gguf"}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 403);
}

#[tokio::test]
async fn code_map_and_impact_over_the_api() {
    let server = spawn_server().await;
    let repo = server._dir.path().join("repo");
    std::fs::create_dir_all(repo.join("crates/api/src")).unwrap();
    std::fs::create_dir_all(repo.join("crates/store/src")).unwrap();
    std::fs::write(
        repo.join("Cargo.toml"),
        "[workspace]\nmembers=[\"crates/api\",\"crates/store\"]\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("crates/api/Cargo.toml"),
        "[package]\nname=\"api\"\n[dependencies]\nstore={path=\"../store\"}\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("crates/store/Cargo.toml"),
        "[package]\nname=\"store\"\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("crates/api/src/lib.rs"),
        "use store::save;\npub fn run() { save(); }\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("crates/store/src/lib.rs"),
        "use rusqlite::Connection;\npub fn save() {}\n",
    )
    .unwrap();

    let (status, body) = post(
        &server,
        "/api/code/map",
        json!({"path": repo.display().to_string(), "write": true}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["map"]["project"]["source"], "komaros-indexer");
    assert!(body["map"]["nodes"].as_array().unwrap().len() >= 2);
    assert!(body["validation"].as_array().unwrap().is_empty());

    let (status, body) = post(
        &server,
        "/api/code/impact",
        json!({"path": repo.display().to_string(), "files": ["crates/store/src/lib.rs"]}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(!body["impact"]["direct_dependents"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn file_upload_and_text_extraction() {
    let server = spawn_server().await;
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.encode(b"hello dokument");
    let (status, body) = post(
        &server,
        "/api/files/upload",
        json!({"name":"note.txt","data_base64": data}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let id = body["file"]["id"].as_str().unwrap().to_string();
    let (status, body) = get(&server, &format!("/api/files/{id}/text")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["document"]["text"], "hello dokument");
}

#[tokio::test]
async fn memory_write_and_search() {
    let server = spawn_server().await;
    let (status, _) = post(
        &server,
        "/api/memory",
        json!({"scope":"long","key":"build","content":"cargo test --workspace","tags":["rust"],"importance":0.9}),
    )
    .await;
    assert_eq!(status, 200);
    let (status, body) = get(&server, "/api/memory?scope=long&q=cargo").await;
    assert_eq!(status, 200);
    let hits = body["hits"].as_array().unwrap();
    assert!(!hits.is_empty(), "{body}");
    assert_eq!(hits[0]["record"]["key"], "build");
}

#[tokio::test]
async fn tools_are_listed_and_permissions_are_enforced() {
    let server = spawn_server().await;
    let (status, body) = get(&server, "/v1/tools").await;
    assert_eq!(status, 200);
    assert!(body["tools"].as_array().unwrap().len() > 20);

    // A read-only token cannot run an admin-level tool.
    let (plain, hash, label) = komaros_core::auth::generate_api_token();
    server
        .state
        .store
        .create_api_token(&komaros_store::ApiTokenRecord {
            id: "tok_tool".into(),
            label,
            token_hash: hash,
            role: "readonly".into(),
            created_at: chrono::Utc::now().to_rfc3339(),
            last_used: None,
            revoked: false,
        })
        .unwrap();
    let resp = client()
        .post(format!("{}/v1/tools/execute", server.base))
        .bearer_auth(&plain)
        .json(&json!({"tool":"tcpdump","args":["-h"],"level":"ROOT"}))
        .send()
        .await
        .unwrap();
    assert!(
        resp.status() == 403 || resp.status() == 422,
        "unexpected status {}",
        resp.status()
    );
}

#[tokio::test]
async fn agent_job_runs_to_completion() {
    let server = spawn_server().await;
    let (status, body) = post(
        &server,
        "/v1/agents/run",
        json!({"task":"say hello to the test","model":"mock-small","agents":["main"],"level":"USER"}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let job = body["job"].as_str().unwrap().to_string();

    let mut last = Value::Null;
    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let (status, body) = get(&server, &format!("/v1/jobs/{job}")).await;
        assert_eq!(status, 200);
        let state = body["job"]["status"].as_str().unwrap_or("").to_string();
        last = body;
        if state == "done" || state == "failed" || state == "cancelled" {
            break;
        }
    }
    assert_eq!(last["job"]["status"], "done", "{last}");
    assert!(last["job"]["output"].as_str().unwrap().contains("[mock]"));
    assert!(!last["events"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn settings_are_admin_only_and_roundtrip() {
    let server = spawn_server().await;
    let (status, body) = get(&server, "/api/settings").await;
    assert_eq!(status, 200, "{body}");
    let mut config = body["config"].clone();
    config["ai"]["temperature"] = json!(0.25);
    let resp = client()
        .put(format!("{}/api/settings", server.base))
        .bearer_auth(&server.token)
        .json(&config)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let (_, body) = get(&server, "/api/settings").await;
    assert_eq!(body["config"]["ai"]["temperature"], 0.25);
}

#[tokio::test]
async fn openapi_and_panel_are_served() {
    let server = spawn_server().await;
    let (status, spec) = get(&server, "/openapi.json").await;
    assert_eq!(status, 200);
    assert_eq!(spec["openapi"], "3.1.0");
    assert!(spec["paths"]["/v1/chat/completions"].is_object());

    let panel = client()
        .get(format!("{}/", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(panel.status(), 200);
    let html = panel.text().await.unwrap();
    assert!(html.to_ascii_lowercase().contains("komaros"), "{html:.200}");
}
