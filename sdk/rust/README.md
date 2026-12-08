# Rust SDK

There is no separate crate: the daemon is written in Rust, and the HTTP types are
plain JSON. Use `reqwest` directly; this example is intentionally small.

```toml
# Cargo.toml
[dependencies]
reqwest = { version = "0.12", features = ["json", "stream", "rustls-tls"] }
serde_json = "1"
tokio = { version = "1", features = ["full"] }
futures-util = "0.3"
```

```rust
use futures_util::StreamExt;
use serde_json::json;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let base = std::env::var("KOMAROS_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into());
    let token = std::env::var("KOMAROS_TOKEN")?;
    let client = reqwest::Client::new();

    let models: serde_json::Value = client
        .get(format!("{base}/v1/models"))
        .bearer_auth(&token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    println!("{} model(s)", models["data"].as_array().map(|a| a.len()).unwrap_or(0));

    let response: serde_json::Value = client
        .post(format!("{base}/v1/chat/completions"))
        .bearer_auth(&token)
        .json(&json!({
            "model": "llama3.1:8b",
            "messages": [{"role": "user", "content": "hello"}]
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    println!("{}", response["choices"][0]["message"]["content"]);

    // Streaming: read the SSE body and print deltas.
    let mut stream = client
        .post(format!("{base}/v1/chat/completions"))
        .bearer_auth(&token)
        .json(&json!({
            "model": "llama3.1:8b",
            "stream": true,
            "messages": [{"role": "user", "content": "count to five"}]
        }))
        .send()
        .await?
        .bytes_stream();
    let mut buffer = String::new();
    while let Some(chunk) = stream.next().await {
        buffer.push_str(&String::from_utf8_lossy(&chunk?));
        while let Some(pos) = buffer.find("\n\n") {
            let frame: String = buffer.drain(..pos + 2).collect();
            for line in frame.lines() {
                if let Some(data) = line.strip_prefix("data: ") {
                    if data == "[DONE]" { return Ok(()); }
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(data) {
                        if let Some(text) = value["choices"][0]["delta"]["content"].as_str() {
                            print!("{text}");
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
```

For typed access, deserialize into your own structs; the daemon guarantees the
OpenAI-compatible fields listed in `docs/API.md` and documents KomarOS extensions
under `komaros` objects and `komaros_*` request fields.

Potentially useful crates from this workspace when embedding locally instead of
over HTTP: `komaros-ai` (backends), `komaros-agents` (orchestrator), `komaros-code`
(index/map), `komaros-store` (SQLite).
