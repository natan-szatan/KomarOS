use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use komaros_agents::memory::MemoryFacade;
use komaros_agents::roles;
use komaros_ai::{BackendRegistry, ModelManager};
use komaros_core::audit::{AuditSink, FanoutAudit, FileAudit};
use komaros_core::config::Config;
use komaros_core::error::Result;
use komaros_core::events::EventBus;
use komaros_core::paths::{AppPaths, ProductEdition};
use komaros_core::resources::ResourceSnapshot;
use komaros_core::secrets::SecretStore;
use komaros_store::{AgentRecord, SqliteAudit, Store, UserRecord};
use komaros_sys::power::PowerManager;
use komaros_tools::ToolManager;

use crate::auth::Principal;

pub struct SessionToken {
    pub principal: Principal,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

pub struct AppState {
    pub paths: AppPaths,
    pub edition: ProductEdition,
    pub config: RwLock<Config>,
    pub store: Arc<Store>,
    pub secrets: Arc<SecretStore>,
    pub registry: Arc<BackendRegistry>,
    pub models: ModelManager,
    pub events: EventBus,
    pub audit: Arc<dyn AuditSink>,
    pub tools: Arc<ToolManager>,
    pub memory: Arc<MemoryFacade>,
    pub sessions: Mutex<HashMap<String, SessionToken>>,
    /// Serialises first-run account creation so two requests cannot both
    /// become the administrator.
    pub setup: Mutex<()>,
    pub throttle: komaros_core::auth::LoginThrottle,
    pub power: Mutex<PowerManager>,
    pub hardware: Mutex<Option<(Instant, ResourceSnapshot)>>,
    pub cancelled_jobs: Mutex<HashSet<String>>,
    /// Limits how many `/v1/agents/run` jobs execute at once; further jobs
    /// wait in the persistent `queued` state so the queue is real and visible.
    pub agent_job_slots: Arc<tokio::sync::Semaphore>,
    pub rate: Mutex<HashMap<String, (Instant, u32)>>,
    pub started_at: Instant,
    pub model_cache: Mutex<Option<(Instant, Vec<komaros_ai::ModelInfo>)>>,
}

impl AppState {
    pub fn load(paths: AppPaths, config: Config) -> Result<Self> {
        paths.ensure()?;
        let store = Arc::new(Store::open(&paths.db_file)?);
        // Jobs left queued/running by a previous API process have no worker to
        // run them; mark them failed so the monitor does not show a phantom
        // task or a permanently growing queue after a restart.
        for job in store.list_jobs(None, 500).unwrap_or_default() {
            if matches!(job.status.as_str(), "queued" | "running" | "cancelling") {
                let _ = store.job_finished(
                    &job.id,
                    "failed",
                    "",
                    Some("interrupted by service restart"),
                );
            }
        }
        let secrets = Arc::new(SecretStore::open(&paths.home)?);
        let file_audit = FileAudit::new(paths.logs_dir.join("audit.jsonl"))?;
        let audit: Arc<dyn AuditSink> = Arc::new(FanoutAudit::new(vec![
            Box::new(file_audit),
            Box::new(SqliteAudit(store.clone())),
        ]));
        let registry = Arc::new(komaros_ai::build_registry(&config, &paths, &secrets)?);
        let tools = Arc::new(ToolManager::new(
            audit.clone(),
            paths.workspace_dir.clone(),
            config.tools.max_output_bytes,
            config.tools.default_timeout_secs,
        ));
        let memory = Arc::new(MemoryFacade::new(store.clone()));
        let power = PowerManager::new(komaros_sys::Thresholds::from(&config.power));
        let job_slots = config.agents.max_parallel.max(1);
        let state = Self {
            edition: ProductEdition::detect(),
            paths: paths.clone(),
            config: RwLock::new(config),
            store,
            secrets,
            registry,
            models: ModelManager::new(&paths.models_dir),
            events: EventBus::default(),
            audit,
            tools,
            memory,
            sessions: Mutex::new(HashMap::new()),
            setup: Mutex::new(()),
            throttle: Default::default(),
            power: Mutex::new(power),
            hardware: Mutex::new(None),
            cancelled_jobs: Mutex::new(HashSet::new()),
            agent_job_slots: Arc::new(tokio::sync::Semaphore::new(job_slots)),
            rate: Mutex::new(HashMap::new()),
            started_at: Instant::now(),
            model_cache: Mutex::new(None),
        };
        state.seed_defaults()?;
        Ok(state)
    }

    /// Seed the default agent roster. The first administrator is created by
    /// the panel's first-run setup instead of a random password the desktop
    /// user cannot read. `KOMAROS_ADMIN_PASSWORD` is kept for unattended
    /// installs and tests.
    fn seed_defaults(&self) -> Result<()> {
        if self.store.user_count()? == 0 {
            if let Ok(password) = std::env::var("KOMAROS_ADMIN_PASSWORD") {
                if password.len() >= 8 {
                    let hash = komaros_core::auth::hash_password(&password)?;
                    self.store.create_user(&UserRecord {
                        id: komaros_core::ids::new_id("usr"),
                        username: "admin".into(),
                        password_hash: hash,
                        role: "admin".into(),
                        created_at: chrono::Utc::now().to_rfc3339(),
                        last_login: None,
                        failed_attempts: 0,
                        locked_until: None,
                    })?;
                } else {
                    tracing::warn!(
                        "KOMAROS_ADMIN_PASSWORD is shorter than 8 characters; first-run setup is required"
                    );
                }
            } else {
                tracing::info!(
                    "no users exist; the panel will offer first-run administrator registration"
                );
            }
        }
        if self.store.list_agents()?.is_empty() {
            for spec in roles::default_agents() {
                self.store.upsert_agent(&AgentRecord {
                    id: komaros_core::ids::new_id("agt"),
                    name: spec.name,
                    role: spec.role,
                    model: String::new(),
                    tools: spec.tools,
                    level: spec.level.as_str().to_string(),
                    enabled: true,
                    system_prompt: spec.system_prompt,
                })?;
            }
        }
        Ok(())
    }

    pub fn config_snapshot(&self) -> Config {
        self.config
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn update_config(&self, config: Config) -> Result<()> {
        config.validate()?;
        config.save(&self.paths.config_file)?;
        *self.config.write().unwrap_or_else(|e| e.into_inner()) = config.clone();
        let mut power = self.power.lock().unwrap_or_else(|e| e.into_inner());
        *power = PowerManager::new(komaros_sys::Thresholds::from(&config.power));
        Ok(())
    }

    /// Cached hardware snapshot (2 s), because probing shells out to vendor
    /// tools and must not run on every dashboard poll.
    pub fn snapshot(&self) -> ResourceSnapshot {
        {
            let cache = self.hardware.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, snap)) = cache.as_ref() {
                if at.elapsed() < Duration::from_secs(10) {
                    return snap.clone();
                }
            }
        }
        let snap = komaros_sys::snapshot();
        let mut cache = self.hardware.lock().unwrap_or_else(|e| e.into_inner());
        *cache = Some((Instant::now(), snap.clone()));
        snap
    }

    pub fn invalidate_hardware(&self) {
        *self.hardware.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub async fn models_cached(&self) -> Vec<komaros_ai::ModelInfo> {
        {
            let cache = self.model_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, models)) = cache.as_ref() {
                if at.elapsed() < Duration::from_secs(5) {
                    return models.clone();
                }
            }
        }
        let local = self
            .models
            .scan()
            .map(|list| list.into_iter().map(|m| m.info).collect::<Vec<_>>())
            .unwrap_or_default();
        let mut all = local;
        all.extend(self.registry.all_models().await);
        let mut cache = self.model_cache.lock().unwrap_or_else(|e| e.into_inner());
        *cache = Some((Instant::now(), all.clone()));
        all
    }

    pub fn invalidate_models(&self) {
        *self.model_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn is_cancelled(&self, job: &str) -> bool {
        self.cancelled_jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(job)
    }

    pub fn cancel(&self, job: &str) {
        self.cancelled_jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(job.to_string());
    }

    /// Naive fixed-window limiter keyed by principal or IP.
    pub fn check_rate(&self, key: &str, per_minute: u32) -> bool {
        if per_minute == 0 {
            return true;
        }
        let mut map = self.rate.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let entry = map.entry(key.to_string()).or_insert((now, 0));
        if entry.0.elapsed() > Duration::from_secs(60) {
            *entry = (now, 0);
        }
        entry.1 += 1;
        entry.1 <= per_minute
    }

    pub fn purge_expired_sessions(&self) {
        let now = chrono::Utc::now();
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.retain(|_, s| s.expires_at > now);
    }
}

/// Open the state, keeping the data directory as the single source of truth.
pub fn open(paths: AppPaths) -> Result<AppState> {
    let config = Config::init(&paths, ProductEdition::detect())?;
    AppState::load(paths, config)
}
