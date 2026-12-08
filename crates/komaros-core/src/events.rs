use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::ids::new_id;

/// Events published on the in-process bus. The web UI consumes them over
/// WebSocket; the audit log consumes the ones that matter.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SystemEvent {
    ModelLoaded {
        model: String,
        backend: String,
    },
    ModelUnloaded {
        model: String,
        reason: String,
    },
    AgentStarted {
        agent: String,
        job: String,
    },
    AgentFinished {
        agent: String,
        job: String,
        ok: bool,
        summary: String,
    },
    ToolStarted {
        tool: String,
        job: String,
    },
    ToolFinished {
        tool: String,
        ok: bool,
        exit_code: Option<i32>,
        duration_ms: u64,
    },
    PowerProfileChanged {
        from: String,
        to: String,
        battery_percent: Option<u8>,
    },
    ServiceStateChanged {
        service: String,
        running: bool,
    },
    JobProgress {
        job: String,
        progress: f32,
        stage: String,
    },
    Log {
        level: String,
        message: String,
    },
    SystemNotice {
        severity: String,
        message: String,
    },
}

impl SystemEvent {
    pub fn kind(&self) -> &'static str {
        match self {
            SystemEvent::ModelLoaded { .. } => "model_loaded",
            SystemEvent::ModelUnloaded { .. } => "model_unloaded",
            SystemEvent::AgentStarted { .. } => "agent_started",
            SystemEvent::AgentFinished { .. } => "agent_finished",
            SystemEvent::ToolStarted { .. } => "tool_started",
            SystemEvent::ToolFinished { .. } => "tool_finished",
            SystemEvent::PowerProfileChanged { .. } => "power_profile_changed",
            SystemEvent::ServiceStateChanged { .. } => "service_state_changed",
            SystemEvent::JobProgress { .. } => "job_progress",
            SystemEvent::Log { .. } => "log",
            SystemEvent::SystemNotice { .. } => "system_notice",
        }
    }
}

/// A small wrapper around `broadcast` that never fails on publish: slow or
/// missing subscribers must not break the producer.
#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<SystemEvent>,
}

impl EventBus {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(16));
        Self { tx }
    }

    pub fn publish(&self, event: SystemEvent) {
        let _ = self.tx.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SystemEvent> {
        self.tx.subscribe()
    }

    pub fn notice(&self, severity: &str, message: impl Into<String>) {
        self.publish(SystemEvent::SystemNotice {
            severity: severity.into(),
            message: message.into(),
        });
    }

    pub fn progress(&self, job: &str, progress: f32, stage: impl Into<String>) {
        self.publish(SystemEvent::JobProgress {
            job: job.to_string(),
            progress: progress.clamp(0.0, 1.0),
            stage: stage.into(),
        });
    }

    pub fn new_correlation_id(&self) -> String {
        new_id("evt")
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(1024)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn publish_reaches_subscribers() {
        let bus = EventBus::new(16);
        let mut rx = bus.subscribe();
        bus.notice("info", "hello");
        let ev = rx.recv().await.unwrap();
        assert_eq!(ev.kind(), "system_notice");
    }

    #[tokio::test]
    async fn publish_without_subscribers_is_ok() {
        let bus = EventBus::default();
        bus.progress("job_1", 0.5, "half");
    }
}
