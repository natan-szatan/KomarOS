use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::IntoResponse;

/// Upgrade to a WebSocket carrying live system events used by the dashboard.
pub async fn handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<crate::state::AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| run(socket, state))
}

async fn run(mut socket: WebSocket, state: Arc<crate::state::AppState>) {
    let mut rx = state.events.subscribe();
    let hello = serde_json::json!({
        "type": "hello",
        "product": komaros_core::PRODUCT,
        "version": komaros_core::VERSION,
        "edition": state.edition.as_str(),
        "at": chrono::Utc::now().to_rfc3339(),
    });
    if socket
        .send(Message::Text(hello.to_string().into()))
        .await
        .is_err()
    {
        return;
    }
    let mut heartbeat = tokio::time::interval(Duration::from_secs(20));
    loop {
        tokio::select! {
            event = rx.recv() => {
                match event {
                    Ok(event) => {
                        let text = match serde_json::to_string(&event) {
                            Ok(t) => t,
                            Err(_) => continue,
                        };
                        if socket.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        let notice = serde_json::json!({
                            "type": "log", "level": "warning",
                            "message": format!("{skipped} events were dropped because the client was slow")
                        });
                        let _ = socket.send(Message::Text(notice.to_string().into())).await;
                    }
                    Err(_) => break,
                }
            }
            _ = heartbeat.tick() => {
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                }
            }
        }
    }
}
