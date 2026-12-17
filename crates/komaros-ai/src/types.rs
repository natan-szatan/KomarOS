use std::fmt;
use std::str::FromStr;

use komaros_core::error::KomarError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendKind {
    /// Pithos CORE: LFM3 in NASM, reached through its OpenAI-compatible server
    /// or launched as a supervised child process.
    Pithos,
    Ollama,
    /// Any server speaking the OpenAI chat-completions protocol
    /// (llama.cpp, vLLM, LocalAI, KoboldCpp in OpenAI mode, Pithos, ...).
    OpenAi,
    Mock,
}

impl BackendKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BackendKind::Pithos => "pithos",
            BackendKind::Ollama => "ollama",
            BackendKind::OpenAi => "openai",
            BackendKind::Mock => "mock",
        }
    }

    pub fn from_config_kind(kind: &str) -> Self {
        match kind.trim().to_ascii_lowercase().as_str() {
            "pithos" => BackendKind::Pithos,
            "ollama" => BackendKind::Ollama,
            "mock" => BackendKind::Mock,
            _ => BackendKind::OpenAi,
        }
    }
}

impl fmt::Display for BackendKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BackendKind {
    type Err = KomarError;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "pithos" => Ok(BackendKind::Pithos),
            "ollama" => Ok(BackendKind::Ollama),
            "openai" | "llamacpp" | "llama.cpp" | "vllm" | "localai" | "koboldcpp" | "kobold" => {
                Ok(BackendKind::OpenAi)
            }
            "mock" => Ok(BackendKind::Mock),
            other => Err(KomarError::BadRequest(format!(
                "unknown backend kind {other}"
            ))),
        }
    }
}

/// A model as reported by a backend or found in the model directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub backend: String,
    pub size_bytes: u64,
    pub context: u32,
    pub quant: String,
    pub format: String,
    pub license: String,
    pub source: String,
    pub capabilities: Vec<String>,
    pub behaviour: String,
    pub ram_mb: u64,
    pub vram_mb: u64,
    pub path: String,
}

impl ModelInfo {
    pub fn new(name: impl Into<String>, backend: impl Into<String>) -> Self {
        Self {
            id: String::new(),
            name: name.into(),
            backend: backend.into(),
            size_bytes: 0,
            context: 0,
            quant: String::new(),
            format: String::new(),
            license: String::new(),
            source: String::new(),
            capabilities: vec!["text".into()],
            behaviour: "balanced".into(),
            ram_mb: 0,
            vram_mb: 0,
            path: String::new(),
        }
    }

    pub fn supports(&self, capability: &str) -> bool {
        self.capabilities.iter().any(|c| c == capability)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    #[serde(default)]
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Data URLs (`data:image/png;base64,...`) or plain http(s) URLs. Only
    /// forwarded to backends that declare the `vision` capability.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self::text("system", content)
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self::text("user", content)
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self::text("assistant", content)
    }

    pub fn tool(call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".into(),
            content: content.into(),
            name: None,
            images: vec![],
            tool_calls: vec![],
            tool_call_id: Some(call_id.into()),
        }
    }

    fn text(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            name: None,
            images: vec![],
            tool_calls: vec![],
            tool_call_id: None,
        }
    }

    pub fn with_images(mut self, images: Vec<String>) -> Self {
        self.images = images;
        self
    }

    pub fn estimated_tokens(&self) -> u32 {
        // ~4 characters per token is a decent cross-model estimate.
        ((self.content.chars().count() as u32) / 4).max(1)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamplingParams {
    pub temperature: f32,
    pub top_p: f32,
    pub top_k: u32,
    pub max_tokens: u32,
    pub stop: Vec<String>,
    pub seed: Option<i64>,
    pub repeat_penalty: f32,
    /// Number of recent tokens considered by the repetition penalty.
    #[serde(default = "default_repeat_last_n")]
    pub repeat_last_n: u32,
    /// Penalty for tokens that already appeared in the prompt/output.
    #[serde(default = "default_presence_penalty")]
    pub presence_penalty: f32,
    /// Penalty proportional to how often a token already appeared.
    #[serde(default = "default_frequency_penalty")]
    pub frequency_penalty: f32,
}

fn default_repeat_last_n() -> u32 {
    128
}

fn default_presence_penalty() -> f32 {
    0.1
}

fn default_frequency_penalty() -> f32 {
    0.1
}

impl Default for SamplingParams {
    fn default() -> Self {
        Self {
            temperature: 0.3,
            top_p: 0.8,
            top_k: 20,
            max_tokens: 512,
            stop: vec![],
            seed: None,
            repeat_penalty: 1.05,
            repeat_last_n: default_repeat_last_n(),
            presence_penalty: default_presence_penalty(),
            frequency_penalty: default_frequency_penalty(),
        }
    }
}

#[cfg(test)]
mod sampling_tests {
    use super::*;

    #[test]
    fn sampling_defaults_penalise_repetition_without_over_penalising() {
        let params = SamplingParams::default();
        assert_eq!(params.repeat_penalty, 1.05);
        assert_eq!(params.repeat_last_n, 128);
        assert_eq!(params.presence_penalty, 0.1);
        assert_eq!(params.frequency_penalty, 0.1);
        assert!(params.temperature > 0.0 && params.temperature <= 0.5);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub sampling: SamplingParams,
    #[serde(default)]
    pub tools: Vec<ToolDef>,
    #[serde(default)]
    pub json_mode: bool,
    /// Ask the backend to keep the model resident for this many seconds.
    #[serde(default)]
    pub keep_alive_secs: Option<u64>,
}

impl ChatRequest {
    pub fn new(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self {
            model: model.into(),
            messages,
            sampling: SamplingParams::default(),
            tools: vec![],
            json_mode: false,
            keep_alive_secs: None,
        }
    }

    pub fn prompt_tokens_estimate(&self) -> u32 {
        self.messages.iter().map(|m| m.estimated_tokens() + 4).sum()
    }

    /// Replace the final user turn with a single instruction. Used by agents and
    /// by the summariser.
    pub fn with_instruction(mut self, instruction: impl Into<String>) -> Self {
        self.messages.push(ChatMessage::user(instruction));
        self
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Usage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
    #[serde(default)]
    pub cached_tokens: u32,
}

impl Usage {
    pub fn new(prompt: u32, completion: u32) -> Self {
        Self {
            prompt_tokens: prompt,
            completion_tokens: completion,
            total_tokens: prompt + completion,
            cached_tokens: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatResponse {
    pub id: String,
    pub model: String,
    pub backend: String,
    pub content: String,
    #[serde(default)]
    pub reasoning: String,
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
    pub usage: Usage,
    pub finish_reason: String,
    pub latency_ms: u64,
    /// Set when the backend produced no text and the reason matters
    /// (e.g. content filter, empty response).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamChunk {
    #[serde(default)]
    pub delta: String,
    #[serde(default)]
    pub reasoning: String,
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
}

impl StreamChunk {
    pub fn text(s: impl Into<String>) -> Self {
        Self {
            delta: s.into(),
            ..Default::default()
        }
    }

    pub fn finish(reason: &str) -> Self {
        Self {
            done: true,
            finish_reason: Some(reason.into()),
            ..Default::default()
        }
    }
}

impl Default for StreamChunk {
    fn default() -> Self {
        Self {
            delta: String::new(),
            reasoning: String::new(),
            tool_calls: vec![],
            done: false,
            finish_reason: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendStatus {
    pub id: String,
    pub kind: String,
    pub available: bool,
    pub detail: String,
    pub model_count: usize,
    pub latency_ms: u64,
    pub managed: bool,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullProgress {
    pub model: String,
    pub status: String,
    pub completed_bytes: u64,
    pub total_bytes: u64,
}

impl PullProgress {
    pub fn percent(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            (self.completed_bytes as f32 / self.total_bytes as f32).clamp(0.0, 1.0)
        }
    }
}

/// Compute mode selected by the user or by AUTO.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ComputeMode {
    CpuOnly,
    GpuOnly,
    Hybrid,
    Auto,
}

impl ComputeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ComputeMode::CpuOnly => "CPU_ONLY",
            ComputeMode::GpuOnly => "GPU_ONLY",
            ComputeMode::Hybrid => "HYBRID",
            ComputeMode::Auto => "AUTO",
        }
    }
}

impl FromStr for ComputeMode {
    type Err = KomarError;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim().to_ascii_uppercase().as_str() {
            "CPU_ONLY" | "CPU" => Ok(ComputeMode::CpuOnly),
            "GPU_ONLY" | "GPU" => Ok(ComputeMode::GpuOnly),
            "HYBRID" | "CPU_GPU" => Ok(ComputeMode::Hybrid),
            "AUTO" | "" => Ok(ComputeMode::Auto),
            other => Err(KomarError::BadRequest(format!(
                "unknown compute mode {other}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_roundtrip() {
        for k in [
            BackendKind::Pithos,
            BackendKind::Ollama,
            BackendKind::OpenAi,
            BackendKind::Mock,
        ] {
            assert_eq!(k.to_string().parse::<BackendKind>().unwrap(), k);
        }
        assert_eq!(
            BackendKind::from_config_kind("llamacpp"),
            BackendKind::OpenAi
        );
    }

    #[test]
    fn token_estimate_is_monotonic() {
        let short = ChatMessage::user("hi");
        let long = ChatMessage::user("a".repeat(400));
        assert!(long.estimated_tokens() > short.estimated_tokens());
    }

    #[test]
    fn compute_modes_parse() {
        assert_eq!("auto".parse::<ComputeMode>().unwrap(), ComputeMode::Auto);
        assert_eq!(
            "gpu_only".parse::<ComputeMode>().unwrap(),
            ComputeMode::GpuOnly
        );
        assert!("turbo".parse::<ComputeMode>().is_err());
    }
}
