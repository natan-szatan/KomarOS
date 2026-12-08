use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use komaros_core::error::{KomarError, Result};

use crate::backend::{backend_capabilities, AiBackend};
use crate::openai::OpenAiBackend;
use crate::types::{BackendKind, BackendStatus, ChatRequest, ChatResponse, ModelInfo, StreamChunk};

/// Managed Pithos CORE backend: LFM3 written in x86-64 assembly, started as a
/// child process and reached through its own OpenAI-compatible HTTP server.
///
/// Constraints verified against the upstream README before integration:
/// * the server exists for LFM3-1.7B only (LFM2.5-350M is chat-only);
/// * the GGUF must stay unchanged and `tokenizer.bin` must sit next to the
///   executable;
/// * the CPU needs AVX2, FMA and F16C; Secure Boot must be off for bare metal;
/// * requests are serialised by the server, and there is no TLS.
///
/// KomarOS keeps the original engine untouched and uses only this HTTP surface.
pub struct PithosBackend {
    id: String,
    endpoint: String,
    binary: PathBuf,
    model_path: PathBuf,
    api_key: Option<String>,
    threads: usize,
    context: u32,
    log_file: Option<PathBuf>,
    child: Mutex<Option<tokio::process::Child>>,
    inner: OpenAiBackend,
}

impl PithosBackend {
    pub fn new(
        id: impl Into<String>,
        endpoint: &str,
        binary: impl Into<PathBuf>,
        model_path: impl Into<PathBuf>,
        api_key: Option<String>,
    ) -> Result<Self> {
        let id = id.into();
        let endpoint = endpoint.trim_end_matches('/').to_string();
        let inner =
            OpenAiBackend::new(id.clone(), &endpoint, api_key.clone(), BackendKind::Pithos)?;
        let threads = default_threads();
        Ok(Self {
            id,
            endpoint,
            binary: binary.into(),
            model_path: model_path.into(),
            api_key,
            threads,
            context: 8192,
            log_file: None,
            child: Mutex::new(None),
            inner,
        })
    }

    pub fn with_workers(mut self, threads: usize, context: u32) -> Self {
        self.threads = threads.clamp(1, 16);
        self.context = context.clamp(256, 32768);
        self
    }

    pub fn with_log_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.log_file = Some(path.into());
        self
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    pub fn binary(&self) -> &Path {
        &self.binary
    }

    fn model_info(&self) -> ModelInfo {
        let mut info = ModelInfo::new(
            self.model_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "lfm3-1.7b".into()),
            self.id.clone(),
        );
        info.path = self.model_path.display().to_string();
        info.format = "gguf".into();
        info.quant = "Q4_K_M".into();
        info.context = self.context;
        info.capabilities = vec!["text".into()];
        info.behaviour = "direct".into();
        info.source = "https://github.com/benmaster82/Pith_OS".into();
        info.license = "MIT (runtime); model weights: LiquidAI licence".into();
        info.size_bytes = std::fs::metadata(&self.model_path)
            .map(|m| m.len())
            .unwrap_or(0);
        info.ram_mb = info.size_bytes / (1024 * 1024) + 512;
        info
    }

    /// Checks that can be done without starting the process. Returned as a list
    /// so `komaros doctor` and `/v1/system/status` can show every problem.
    pub fn preflight(&self) -> Vec<String> {
        let mut problems = vec![];
        if !self.binary.exists() {
            problems.push(format!(
                "Pithos executable not found at {} (build it from the Pith_OS repository: make lfm3)",
                self.binary.display()
            ));
        }
        let tokenizer = self
            .binary
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("tokenizer.bin");
        if !tokenizer.exists() {
            problems.push(format!(
                "tokenizer.bin missing next to {}; Pithos refuses to start without it",
                self.binary.display()
            ));
        }
        if !self.model_path.exists() {
            problems.push(format!(
                "LFM3 GGUF not found at {}",
                self.model_path.display()
            ));
        } else if self
            .model_path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase().contains("lfm2"))
            .unwrap_or(false)
        {
            problems.push(
                "Pithos serves LFM3 over HTTP only; LFM2.5-350M builds expose the local chat, not --server"
                    .into(),
            );
        }
        #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
        {
            if !std::is_x86_feature_detected!("avx2") {
                problems.push("CPU lacks AVX2; the Pithos kernels will fault".into());
            }
            if !std::is_x86_feature_detected!("fma") {
                problems.push("CPU lacks FMA".into());
            }
            if !std::is_x86_feature_detected!("f16c") {
                problems.push("CPU lacks F16C".into());
            }
        }
        problems
    }

    fn host_port(&self) -> (String, u16) {
        parse_host_port(&self.endpoint).unwrap_or_else(|| ("127.0.0.1".into(), 8081))
    }

    pub async fn is_serving(&self) -> bool {
        let client = match reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
        {
            Ok(c) => c,
            Err(_) => return false,
        };
        let mut req = client.get(format!("{}/v1/models", self.endpoint));
        if let Some(key) = &self.api_key {
            if !key.is_empty() {
                req = req.bearer_auth(key);
            }
        }
        matches!(req.send().await, Ok(r) if r.status().is_success())
    }

    /// Start the server and wait until it answers `/v1/models`.
    pub async fn start(&self) -> Result<()> {
        if self.is_serving().await {
            return Ok(());
        }
        let fatal: Vec<String> = self
            .preflight()
            .into_iter()
            .filter(|p| p.contains("not found") || p.contains("missing") || p.contains("only"))
            .collect();
        if !fatal.is_empty() {
            return Err(KomarError::Backend(format!(
                "Pithos cannot start: {}",
                fatal.join("; ")
            )));
        }
        let (host, port) = self.host_port();
        let mut cmd = tokio::process::Command::new(&self.binary);
        cmd.arg(&self.model_path)
            .arg("--server")
            .arg(format!("{host}:{port}"))
            .env("LFM_THREADS", self.threads.to_string())
            .env("LFM_CONTEXT", self.context.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(key) = &self.api_key {
            if !key.is_empty() {
                cmd.env("LFM_API_KEY", key);
            }
        }
        tracing::info!(binary = %self.binary.display(), port, "starting Pithos CORE");
        let mut child = cmd
            .spawn()
            .map_err(|e| KomarError::Backend(format!("cannot start Pithos: {e}")))?;

        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            if self.is_serving().await {
                *self.child.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
                tracing::info!("Pithos CORE is serving");
                return Ok(());
            }
            if let Ok(Some(status)) = child.try_wait() {
                return Err(KomarError::Backend(format!(
                    "Pithos exited during startup ({status}); check the model path, tokenizer.bin and CPU features"
                )));
            }
            if Instant::now() > deadline {
                let _ = child.kill().await;
                return Err(KomarError::Timeout(
                    "Pithos did not open its API port within 90s".into(),
                ));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
}

fn parse_host_port(endpoint: &str) -> Option<(String, u16)> {
    let rest = endpoint
        .strip_prefix("http://")
        .or_else(|| endpoint.strip_prefix("https://"))?;
    let authority = rest.split('/').next()?;
    match authority.rsplit_once(':') {
        Some((host, port)) => Some((host.to_string(), port.parse().ok()?)),
        None => Some((authority.to_string(), 80)),
    }
}

fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().min(16))
        .unwrap_or(4)
}

#[async_trait]
impl AiBackend for PithosBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn kind(&self) -> BackendKind {
        BackendKind::Pithos
    }

    async fn status(&self) -> BackendStatus {
        let started = Instant::now();
        let serving = self.is_serving().await;
        let problems = self.preflight();
        let managed = self
            .child
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some();
        BackendStatus {
            id: self.id.clone(),
            kind: "pithos".into(),
            available: serving,
            detail: if serving {
                format!(
                    "serving {} with {} threads",
                    self.model_path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    self.threads
                )
            } else if problems.is_empty() {
                "ready to start".into()
            } else {
                problems.join("; ")
            },
            model_count: if serving { 1 } else { 0 },
            latency_ms: started.elapsed().as_millis() as u64,
            managed,
            capabilities: backend_capabilities(BackendKind::Pithos),
        }
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>> {
        Ok(vec![self.model_info()])
    }

    async fn load(&self, _model: &str) -> Result<()> {
        self.start().await
    }

    async fn unload(&self, _model: &str) -> Result<()> {
        let child = self.child.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut child) = child {
            let _ = child.kill().await;
            let _ = child.wait().await;
            tracing::info!("Pithos CORE stopped");
        }
        Ok(())
    }

    async fn generate(&self, request: ChatRequest) -> Result<ChatResponse> {
        self.inner.generate(request).await
    }

    async fn stream(
        &self,
        request: ChatRequest,
    ) -> Result<futures_util::stream::BoxStream<'static, Result<StreamChunk>>> {
        self.inner.stream(request).await
    }

    fn pid(&self) -> Option<u32> {
        self.child
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|c| c.id())
    }

    async fn shutdown(&self) -> Result<()> {
        self.unload("").await
    }
}

/// Report CPU features relevant to the Pithos kernels without pulling in the
/// full hardware module.
pub fn cpu_supports_pithos() -> bool {
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    {
        std::is_x86_feature_detected!("avx2")
            && std::is_x86_feature_detected!("fma")
            && std::is_x86_feature_detected!("f16c")
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_port_parsing() {
        assert_eq!(
            parse_host_port("http://127.0.0.1:8081"),
            Some(("127.0.0.1".into(), 8081))
        );
        assert_eq!(
            parse_host_port("http://example:9000/v1"),
            Some(("example".into(), 9000))
        );
        assert_eq!(parse_host_port("nonsense"), None);
    }

    #[test]
    fn missing_binary_is_reported_not_hidden() {
        let b = PithosBackend::new(
            "pithos",
            "http://127.0.0.1:8099",
            "/nonexistent/lfm3-next",
            "/nonexistent/model.gguf",
            None,
        )
        .unwrap();
        let problems = b.preflight();
        assert!(problems.iter().any(|p| p.contains("executable not found")));
        assert!(problems.iter().any(|p| p.contains("tokenizer.bin")));
        assert!(problems.iter().any(|p| p.contains("GGUF not found")));
    }

    #[test]
    fn lfm2_server_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("lfm-next");
        std::fs::write(&bin, b"x").unwrap();
        std::fs::write(dir.path().join("tokenizer.bin"), b"x").unwrap();
        let model = dir.path().join("LFM2.5-350M.safetensors");
        std::fs::write(&model, b"x").unwrap();
        let b = PithosBackend::new("pithos", "http://127.0.0.1:8099", &bin, &model, None).unwrap();
        assert!(b
            .preflight()
            .iter()
            .any(|p| p.contains("LFM3 over HTTP only")));
    }

    #[test]
    fn model_info_reads_size() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("LFM3-1.7B-Q4_K_M.gguf");
        std::fs::write(&model, vec![0u8; 1024]).unwrap();
        let b = PithosBackend::new(
            "pithos",
            "http://127.0.0.1:8099",
            dir.path().join("lfm3-next"),
            &model,
            None,
        )
        .unwrap();
        let info = b.model_info();
        assert_eq!(info.size_bytes, 1024);
        assert!(info.capabilities.contains(&"text".to_string()));
    }
}
