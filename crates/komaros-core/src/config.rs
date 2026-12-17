use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{KomarError, Result};
use crate::paths::{AppPaths, ProductEdition};
use crate::permissions::AccessLevel;

pub const CONFIG_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub edition: String,
    pub language: String,
    pub timezone: String,
    pub server: ServerConfig,
    pub ai: AiConfig,
    pub agents: AgentConfig,
    pub tools: ToolsConfig,
    pub hardware: HardwareConfig,
    pub power: PowerConfig,
    pub security: SecurityConfig,
    pub search: SearchConfig,
    pub tailscale: TailscaleConfig,
    pub updates: UpdateConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    /// Loopback by default. Tailscale exposure is an explicit opt-in.
    pub bind: String,
    pub port: u16,
    /// Serve the panel and API on the Tailscale interface as well.
    pub tailscale_bind: bool,
    pub cors_origins: Vec<String>,
    pub request_timeout_secs: u64,
    pub rate_limit_per_minute: u32,
    pub openapi_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    /// Active backend id, e.g. "ollama", "llamacpp", "pithos".
    pub default_backend: String,
    /// Active model id as known to the model manager.
    pub default_model: String,
    pub compute_mode: String,
    pub context_tokens: u32,
    pub max_tokens: u32,
    pub temperature: f32,
    pub keep_alive_secs: u64,
    /// Register the deterministic mock backend when no real backend is
    /// configured. Off by default: fake answers must never look like a local
    /// model. Tests and demos opt in explicitly.
    pub allow_mock: bool,
    pub backends: Vec<BackendConfig>,
    pub profiles: Vec<ModelProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendConfig {
    pub id: String,
    pub kind: String,
    pub enabled: bool,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub binary: String,
    #[serde(default)]
    pub model_path: String,
    #[serde(default)]
    pub api_key_env: String,
    #[serde(default)]
    pub extra_args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelProfile {
    pub id: String,
    pub label: String,
    pub description: String,
    pub model: String,
    pub backend: String,
    pub temperature: f32,
    pub max_tokens: u32,
    pub behaviour: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentConfig {
    pub enabled: bool,
    pub max_parallel: usize,
    pub max_agents: usize,
    pub default_timeout_secs: u64,
    pub require_review_for_code: bool,
    pub skills_dirs: Vec<String>,
    pub hook_timeout_secs: u64,
    pub enable_hooks: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolsConfig {
    pub enabled: bool,
    pub default_level: AccessLevel,
    pub max_output_bytes: usize,
    pub default_timeout_secs: u64,
    pub sandbox_mode: String,
    pub audit_every_call: bool,
    pub allow_network_targets: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HardwareConfig {
    pub sample_interval_secs: u64,
    pub cpu_threads: usize,
    pub reserve_ram_mb: u64,
    pub max_temperature_c: u32,
    pub gpu_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerConfig {
    pub enabled: bool,
    pub sample_interval_secs: u64,
    pub normal_percent: u8,
    pub saver_percent: u8,
    pub conserve_percent: u8,
    pub critical_percent: u8,
    pub shutdown_percent: u8,
    pub unload_models_on_critical: bool,
    pub resume_on_ac: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SecurityConfig {
    pub require_auth: bool,
    pub session_ttl_hours: u64,
    pub max_login_attempts: u32,
    pub lockout_minutes: u64,
    pub allow_remote_registration: bool,
    pub agent_default_level: AccessLevel,
    pub max_agent_level: AccessLevel,
    pub audit_retention_days: u32,
    pub secrets_backend: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchConfig {
    pub enabled: bool,
    pub provider: String,
    pub max_results: usize,
    pub fetch_timeout_secs: u64,
    pub allow_private_networks: bool,
    pub user_agent: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TailscaleConfig {
    pub enabled: bool,
    pub hostname: String,
    pub auto_install: bool,
    pub serve_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    /// "feed" (JSON URL/path) or "github" (GitHub Releases API).
    pub source: String,
    /// "owner/repository" for source = "github".
    pub repo: String,
    /// Explicit JSON feed for source = "feed".
    pub feed: String,
    pub channel: String,
    pub auto_check: bool,
    pub auto_install: bool,
    pub check_interval_hours: u64,
    pub keep_backups: u32,
    /// Base64 Ed25519 public key that signs update-manifest.json.
    pub public_key: String,
    /// Optional release tag prefix (for example `server-v` for Server Edition).
    /// Empty means all release tags are considered.
    pub tag_prefix: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            edition: ProductEdition::detect().as_str().to_string(),
            language: "pl".into(),
            timezone: "Europe/Warsaw".into(),
            server: ServerConfig::default(),
            ai: AiConfig::default(),
            agents: AgentConfig::default(),
            tools: ToolsConfig::default(),
            hardware: HardwareConfig::default(),
            power: PowerConfig::default(),
            security: SecurityConfig::default(),
            search: SearchConfig::default(),
            tailscale: TailscaleConfig::default(),
            updates: UpdateConfig::default(),
        }
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1".into(),
            port: 8080,
            tailscale_bind: false,
            cors_origins: vec![
                "http://localhost:8080".into(),
                "http://127.0.0.1:8080".into(),
            ],
            request_timeout_secs: 600,
            rate_limit_per_minute: 240,
            openapi_enabled: true,
        }
    }
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            default_backend: "ollama".into(),
            default_model: String::new(),
            compute_mode: "AUTO".into(),
            context_tokens: 4096,
            max_tokens: 1024,
            temperature: 0.3,
            keep_alive_secs: 300,
            allow_mock: false,
            backends: default_backends(),
            profiles: default_profiles(),
        }
    }
}

pub fn default_backends() -> Vec<BackendConfig> {
    vec![
        BackendConfig {
            id: "pithos".into(),
            kind: "pithos".into(),
            enabled: false,
            endpoint: "http://127.0.0.1:8081".into(),
            binary: "lfm3-next".into(),
            model_path: String::new(),
            api_key_env: "LFM_API_KEY".into(),
            extra_args: vec![],
        },
        BackendConfig {
            id: "llamacpp".into(),
            kind: "openai".into(),
            enabled: false,
            endpoint: "http://127.0.0.1:8082".into(),
            binary: "llama-server".into(),
            model_path: String::new(),
            api_key_env: "KOMAROS_LLAMACPP_KEY".into(),
            extra_args: vec![],
        },
        BackendConfig {
            id: "ollama".into(),
            kind: "ollama".into(),
            enabled: true,
            endpoint: "http://127.0.0.1:11434".into(),
            binary: "ollama".into(),
            model_path: String::new(),
            api_key_env: String::new(),
            extra_args: vec![],
        },
        BackendConfig {
            id: "localai".into(),
            kind: "openai".into(),
            enabled: false,
            endpoint: "http://127.0.0.1:8083".into(),
            binary: "local-ai".into(),
            model_path: String::new(),
            api_key_env: "KOMAROS_LOCALAI_KEY".into(),
            extra_args: vec![],
        },
        BackendConfig {
            id: "vllm".into(),
            kind: "openai".into(),
            enabled: false,
            endpoint: "http://127.0.0.1:8000".into(),
            binary: "vllm".into(),
            model_path: String::new(),
            api_key_env: "KOMAROS_VLLM_KEY".into(),
            extra_args: vec![],
        },
        BackendConfig {
            id: "koboldcpp".into(),
            kind: "openai".into(),
            enabled: false,
            endpoint: "http://127.0.0.1:5001".into(),
            binary: "koboldcpp".into(),
            model_path: String::new(),
            api_key_env: "KOMAROS_KOBOLD_KEY".into(),
            extra_args: vec![],
        },
    ]
}

fn default_profiles() -> Vec<ModelProfile> {
    let profile =
        |id: &str, label: &str, description: &str, behaviour: &str, temp: f32, tokens: u32| {
            ModelProfile {
                id: id.into(),
                label: label.into(),
                description: description.into(),
                model: String::new(),
                backend: "ollama".into(),
                temperature: temp,
                max_tokens: tokens,
                behaviour: behaviour.into(),
            }
        };
    vec![
        profile(
            "fast",
            "Fast",
            "Smallest useful model, answers immediately.",
            "balanced",
            0.4,
            512,
        ),
        profile(
            "economy",
            "Economy",
            "Low RAM/VRAM footprint, short outputs.",
            "balanced",
            0.5,
            512,
        ),
        profile(
            "coding",
            "Coding",
            "Code generation and refactoring.",
            "direct",
            0.2,
            2048,
        ),
        profile(
            "reasoning",
            "Reasoning",
            "Step-by-step analysis for hard problems.",
            "analytical",
            0.3,
            4096,
        ),
        profile(
            "code-review",
            "Code review",
            "Finds bugs and design problems.",
            "critical",
            0.2,
            2048,
        ),
        profile(
            "vision",
            "Vision",
            "Multimodal models for images and screenshots.",
            "balanced",
            0.4,
            1024,
        ),
        profile(
            "tools",
            "Tools",
            "Reliable structured tool calls.",
            "precise",
            0.2,
            1024,
        ),
        profile(
            "multi-agent",
            "Multi-agent",
            "Coordinator role in a delegation run.",
            "direct",
            0.5,
            2048,
        ),
        profile(
            "unrestricted",
            "Unrestricted",
            "User-selected model without extra refusal layers.",
            "direct",
            0.7,
            2048,
        ),
    ]
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_parallel: 4,
            max_agents: 15,
            default_timeout_secs: 900,
            require_review_for_code: true,
            skills_dirs: vec![],
            hook_timeout_secs: 30,
            enable_hooks: false,
        }
    }
}

impl Default for ToolsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            default_level: AccessLevel::User,
            max_output_bytes: 512 * 1024,
            default_timeout_secs: 300,
            sandbox_mode: "none".into(),
            audit_every_call: true,
            allow_network_targets: false,
        }
    }
}

impl Default for HardwareConfig {
    fn default() -> Self {
        Self {
            sample_interval_secs: 5,
            cpu_threads: 0, // 0 = auto
            reserve_ram_mb: 1024,
            max_temperature_c: 95,
            gpu_enabled: true,
        }
    }
}

impl Default for PowerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            sample_interval_secs: 15,
            normal_percent: 60,
            saver_percent: 40,
            conserve_percent: 25,
            critical_percent: 15,
            shutdown_percent: 0,
            unload_models_on_critical: true,
            resume_on_ac: true,
        }
    }
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            require_auth: true,
            session_ttl_hours: 72,
            max_login_attempts: 8,
            lockout_minutes: 15,
            allow_remote_registration: false,
            agent_default_level: AccessLevel::User,
            max_agent_level: AccessLevel::Admin,
            audit_retention_days: 90,
            secrets_backend: "file".into(),
        }
    }
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            provider: "duckduckgo".into(),
            max_results: 8,
            fetch_timeout_secs: 20,
            allow_private_networks: false,
            user_agent: "KomarOS/0.1 (+local)".into(),
        }
    }
}

impl Default for TailscaleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            hostname: "komaros".into(),
            auto_install: false,
            serve_port: 8080,
        }
    }
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            source: "feed".into(),
            repo: String::new(),
            feed: String::new(),
            channel: "stable".into(),
            auto_check: true,
            auto_install: false,
            check_interval_hours: 24,
            keep_backups: 3,
            public_key: String::new(),
            tag_prefix: String::new(),
        }
    }
}

impl Config {
    /// Load from disk, applying environment overrides. A missing file is an
    /// error: callers must run `Config::load_or_default` for first start.
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| KomarError::Config(format!("cannot read {}: {e}", path.display())))?;
        let mut cfg: Config = toml::from_str(&raw)
            .map_err(|e| KomarError::Config(format!("invalid {}: {e}", path.display())))?;
        cfg.apply_env();
        cfg.normalize_edition();
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn load_or_default(path: &Path) -> Result<Self> {
        if path.exists() {
            Self::load(path)
        } else {
            let mut cfg = Config::default();
            cfg.apply_env();
            cfg.normalize_edition();
            Ok(cfg)
        }
    }

    /// Server Edition releases use tags like `server-v0.3.4`; older configs
    /// did not carry `updates.tag_prefix`, so infer it from the edition.
    fn normalize_edition(&mut self) {
        if self.edition.eq_ignore_ascii_case("server") && self.updates.tag_prefix.trim().is_empty()
        {
            self.updates.tag_prefix = "server-v".into();
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self)
            .map_err(|e| KomarError::Config(format!("cannot serialise config: {e}")))?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn apply_env(&mut self) {
        if let Ok(v) = std::env::var("KOMAROS_BIND") {
            if !v.is_empty() {
                self.server.bind = v;
            }
        }
        if let Ok(v) = std::env::var("KOMAROS_PORT") {
            if let Ok(port) = v.parse() {
                self.server.port = port;
            }
        }
        if let Ok(v) = std::env::var("KOMAROS_DEFAULT_BACKEND") {
            if !v.is_empty() {
                self.ai.default_backend = v;
            }
        }
        if let Ok(v) = std::env::var("KOMAROS_DEFAULT_MODEL") {
            if !v.is_empty() {
                self.ai.default_model = v;
            }
        }
        if let Ok(v) = std::env::var("KOMAROS_COMPUTE_MODE") {
            if !v.is_empty() {
                self.ai.compute_mode = v.to_ascii_uppercase();
            }
        }
        if let Ok(v) = std::env::var("KOMAROS_REQUIRE_AUTH") {
            self.security.require_auth = !matches!(v.as_str(), "0" | "false" | "no");
        }
        if let Ok(v) = std::env::var("KOMAROS_TAILSCALE") {
            self.tailscale.enabled = matches!(v.as_str(), "1" | "true" | "yes");
        }
        if let Ok(v) = std::env::var("KOMAROS_LOG") {
            let _ = v; // consumed by logging initialiser
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.server.port == 0 {
            return Err(KomarError::Config("server.port cannot be 0".into()));
        }
        if self.agents.max_parallel == 0 {
            return Err(KomarError::Config(
                "agents.max_parallel must be >= 1".into(),
            ));
        }
        let p = &self.power;
        if !(p.critical_percent < p.conserve_percent
            && p.conserve_percent < p.saver_percent
            && p.saver_percent < p.normal_percent)
        {
            return Err(KomarError::Config(
                "power thresholds must satisfy critical < conserve < saver < normal".into(),
            ));
        }
        if self.ai.max_tokens == 0 {
            return Err(KomarError::Config("ai.max_tokens must be > 0".into()));
        }
        Ok(())
    }

    pub fn backend(&self, id: &str) -> Option<&BackendConfig> {
        self.ai.backends.iter().find(|b| b.id == id)
    }

    pub fn profile(&self, id: &str) -> Option<&ModelProfile> {
        self.ai.profiles.iter().find(|p| p.id == id)
    }

    pub fn init(paths: &AppPaths, edition: ProductEdition) -> Result<Self> {
        paths.ensure()?;
        if paths.config_file.exists() {
            return Self::load(&paths.config_file);
        }
        let mut cfg = Config::default();
        cfg.edition = edition.as_str().to_string();
        cfg.apply_env();
        cfg.normalize_edition();
        cfg.validate()?;
        cfg.save(&paths.config_file)?;
        Ok(cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_validate() {
        Config::default().validate().unwrap();
    }

    #[test]
    fn roundtrip_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("komaros.toml");
        let mut cfg = Config::default();
        cfg.server.port = 9090;
        cfg.save(&path).unwrap();
        let loaded = Config::load(&path).unwrap();
        assert_eq!(loaded.server.port, 9090);
        assert_eq!(loaded.version, CONFIG_VERSION);
    }

    #[test]
    fn server_edition_infers_update_tag_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("server.toml");
        std::fs::write(
            &path,
            "edition = \"server\"\n[updates]\nsource = \"github\"\n",
        )
        .unwrap();
        let cfg = Config::load(&path).unwrap();
        assert_eq!(cfg.updates.tag_prefix, "server-v");
    }

    #[test]
    fn rejects_bad_thresholds() {
        let mut cfg = Config::default();
        cfg.power.critical_percent = 50;
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn every_declared_backend_has_a_kind() {
        let cfg = Config::default();
        for b in &cfg.ai.backends {
            assert!(!b.kind.is_empty(), "{}", b.id);
        }
        assert!(cfg.backend("pithos").is_some());
    }
}
