use std::sync::Arc;

use axum::Router;
use komaros_core::config::{BackendConfig, Config};
use komaros_core::paths::AppPaths;
use komaros_server::state::AppState;
use serde_json::{json, Value};

struct TestServer {
    base: String,
    token: String,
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
    config.ai.default_backend = "cpu".into();
    for id in ["cpu", "gpu"] {
        config.ai.backends.push(BackendConfig {
            id: id.into(),
            kind: "mock".into(),
            enabled: true,
            endpoint: String::new(),
            binary: String::new(),
            model_path: String::new(),
            api_key_env: String::new(),
            extra_args: vec![],
        });
    }
    config.server.rate_limit_per_minute = 100_000;
    let state = Arc::new(AppState::load(paths, config).unwrap());
    let (plain, hash, label) = komaros_core::auth::generate_api_token();
    state
        .store
        .create_api_token(&komaros_store::ApiTokenRecord {
            id: "tok_edge".into(),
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
        _dir: dir,
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .unwrap()
}

#[tokio::test]
async fn v1_requires_auth_and_serves_system_and_agents() {
    let server = spawn_server().await;
    let anon = client()
        .get(format!("{}/api/v1/system", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(anon.status(), 401);

    let system = client()
        .get(format!("{}/api/v1/system", server.base))
        .bearer_auth(&server.token)
        .send()
        .await
        .unwrap();
    assert_eq!(system.status(), 200);
    let body: Value = system.json().await.unwrap();
    assert_eq!(body["edition"], "server");
    assert!(body["cpu"]["model"].is_string());
    assert!(body["memory"]["total_mb"].is_number());

    for path in [
        "/api/v1/system/cpu",
        "/api/v1/system/ram",
        "/api/v1/system/gpu",
        "/api/v1/system/temperatures",
        "/api/v1/system/storage",
        "/api/v1/system/network",
    ] {
        let resp = client()
            .get(format!("{}{}", server.base, path))
            .bearer_auth(&server.token)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200, "{path}");
    }

    let agents = client()
        .get(format!("{}/api/v1/agents", server.base))
        .bearer_auth(&server.token)
        .send()
        .await
        .unwrap();
    assert_eq!(agents.status(), 200);
    let body: Value = agents.json().await.unwrap();
    let list = body["agents"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["agent"], "gpu");
    assert_eq!(list[1]["agent"], "cpu");
}

#[tokio::test]
async fn v1_chat_routes_are_separate() {
    let server = spawn_server().await;
    for (path, backend) in [("/api/v1/chat/gpu", "gpu"), ("/api/v1/chat/cpu", "cpu")] {
        let resp = client()
            .post(format!("{}{}", server.base, path))
            .bearer_auth(&server.token)
            .json(&json!({
                "model": "mock-small",
                "messages": [{"role": "user", "content": "hello"}],
                "max_tokens": 32
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200, "{path}");
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["backend"], backend);
        assert!(body["choices"][0]["message"]["content"]
            .as_str()
            .unwrap()
            .contains("[mock]"));
        assert!(body["acceleration"].is_string());
    }
}

#[tokio::test]
async fn v1_images_generate_is_honestly_unsupported() {
    let server = spawn_server().await;
    let resp = client()
        .post(format!("{}/api/v1/images/generate", server.base))
        .bearer_auth(&server.token)
        .json(&json!({"prompt": "a cat"}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 422);
    let body: Value = resp.json().await.unwrap();
    let text = body.to_string();
    assert!(text.contains("UNSUPPORTED_CAPABILITY"), "{text}");
}

#[tokio::test]
async fn v1_battery_policy_roundtrip_and_actions() {
    let server = spawn_server().await;
    let battery = client()
        .get(format!("{}/api/v1/battery", server.base))
        .bearer_auth(&server.token)
        .send()
        .await
        .unwrap();
    assert_eq!(battery.status(), 200);
    let body: Value = battery.json().await.unwrap();
    assert_eq!(body["level"], "normal");

    let policy = client()
        .get(format!("{}/api/v1/battery/policy", server.base))
        .bearer_auth(&server.token)
        .send()
        .await
        .unwrap();
    assert_eq!(policy.status(), 200);
    let mut policy: Value = policy.json().await.unwrap();
    assert_eq!(policy["policy"]["normal_min"], 61);
    policy["policy"]["hysteresis"] = json!(3.0);
    let put = client()
        .put(format!("{}/api/v1/battery/policy", server.base))
        .bearer_auth(&server.token)
        .json(&policy["policy"])
        .send()
        .await
        .unwrap();
    assert_eq!(
        put.status(),
        200,
        "{}",
        put.text().await.unwrap_or_default()
    );

    let bad = client()
        .post(format!("{}/api/v1/battery/actions", server.base))
        .bearer_auth(&server.token)
        .json(&json!({"action": "definitely-not-allowed"}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 400);

    let action = client()
        .post(format!("{}/api/v1/battery/actions", server.base))
        .bearer_auth(&server.token)
        .json(&json!({"action": "stop_gpu"}))
        .send()
        .await
        .unwrap();
    assert_eq!(action.status(), 200);

    let events = client()
        .get(format!("{}/api/v1/battery/events", server.base))
        .bearer_auth(&server.token)
        .send()
        .await
        .unwrap();
    assert_eq!(events.status(), 200);
}

#[tokio::test]
async fn v1_files_and_code_require_auth_and_validate_input() {
    let server = spawn_server().await;
    let upload = client()
        .post(format!(
            "{}/api/v1/files/upload?name=hello.txt",
            server.base
        ))
        .bearer_auth(&server.token)
        .body("hello server edition")
        .send()
        .await
        .unwrap();
    assert_eq!(upload.status(), 200);
    let body: Value = upload.json().await.unwrap();
    let id = body["file"]["id"].as_str().unwrap().to_string();

    let meta = client()
        .get(format!("{}/api/v1/files/{}", server.base, id))
        .bearer_auth(&server.token)
        .send()
        .await
        .unwrap();
    assert_eq!(meta.status(), 200);

    let anon = client()
        .post(format!("{}/api/v1/code/run", server.base))
        .json(&json!({"language": "python", "code": "print(1)"}))
        .send()
        .await
        .unwrap();
    assert_eq!(anon.status(), 401);

    let bad_lang = client()
        .post(format!("{}/api/v1/code/run", server.base))
        .bearer_auth(&server.token)
        .json(&json!({"language": "brainfuck", "code": "+"}))
        .send()
        .await
        .unwrap();
    // bwrap may be absent on Windows; either explicit unsupported or bad request
    // is acceptable, but never a successful host execution.
    assert!(matches!(bad_lang.status().as_u16(), 400 | 422 | 503));

    let openapi = client()
        .get(format!("{}/api/v1/openapi.json", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(openapi.status(), 200);
    let spec: Value = openapi.json().await.unwrap();
    assert!(spec["paths"]["/api/v1/battery/policy"].is_object());
    assert!(spec["paths"]["/api/v1/chat/cpu"].is_object());
}
