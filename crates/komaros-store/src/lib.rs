//! SQLite persistence for KomarOS.
//!
//! The schema is versioned with `PRAGMA user_version` and migrated forward in
//! `MIGRATIONS`. Every table is created by a migration; there is no implicit
//! schema creation elsewhere.
//!
//! Articles, messages and memories are indexed with FTS5 for keyword search and
//! with optional float32 embeddings for semantic search.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use komaros_core::audit::{AuditRecord, AuditSink};
use komaros_core::error::{KomarError, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};

pub mod models;
pub use komaros_core::auth::{ApiTokenRecord, UserRecord};
pub use models::*;

const MIGRATIONS: &[&str] = &[
    // 1: core schema
    r#"
CREATE TABLE users (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'user',
    created_at TEXT NOT NULL,
    last_login TEXT,
    failed_attempts INTEGER NOT NULL DEFAULT 0,
    locked_until TEXT
);

CREATE TABLE api_tokens (
    id TEXT PRIMARY KEY,
    label TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    role TEXT NOT NULL DEFAULT 'user',
    created_at TEXT NOT NULL,
    last_used TEXT,
    revoked INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL DEFAULT 'New conversation',
    model TEXT NOT NULL DEFAULT '',
    agent TEXT NOT NULL DEFAULT 'main',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    meta TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE messages (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    name TEXT,
    tool_calls TEXT,
    created_at TEXT NOT NULL,
    tokens INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_messages_session ON messages(session_id, created_at);

CREATE TABLE models (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    backend TEXT NOT NULL,
    path TEXT NOT NULL DEFAULT '',
    format TEXT NOT NULL DEFAULT '',
    size_bytes INTEGER NOT NULL DEFAULT 0,
    sha256 TEXT NOT NULL DEFAULT '',
    license TEXT NOT NULL DEFAULT '',
    source TEXT NOT NULL DEFAULT '',
    context INTEGER NOT NULL DEFAULT 0,
    ram_mb INTEGER NOT NULL DEFAULT 0,
    vram_mb INTEGER NOT NULL DEFAULT 0,
    quant TEXT NOT NULL DEFAULT '',
    capabilities TEXT NOT NULL DEFAULT '[]',
    behaviour TEXT NOT NULL DEFAULT 'balanced',
    verified INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE agents (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    role TEXT NOT NULL,
    model TEXT NOT NULL DEFAULT '',
    tools TEXT NOT NULL DEFAULT '[]',
    level TEXT NOT NULL DEFAULT 'USER',
    enabled INTEGER NOT NULL DEFAULT 1,
    system_prompt TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE jobs (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'queued',
    priority INTEGER NOT NULL DEFAULT 5,
    agent TEXT NOT NULL DEFAULT '',
    session TEXT NOT NULL DEFAULT '',
    parent TEXT,
    input TEXT NOT NULL DEFAULT '{}',
    output TEXT NOT NULL DEFAULT '',
    error TEXT,
    progress REAL NOT NULL DEFAULT 0,
    stage TEXT NOT NULL DEFAULT 'queued',
    created_at TEXT NOT NULL,
    started_at TEXT,
    finished_at TEXT
);
CREATE INDEX idx_jobs_status ON jobs(status, priority);

CREATE TABLE job_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    at TEXT NOT NULL,
    kind TEXT NOT NULL,
    payload TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE memories (
    id TEXT PRIMARY KEY,
    scope TEXT NOT NULL,
    key TEXT NOT NULL,
    content TEXT NOT NULL,
    tags TEXT NOT NULL DEFAULT '',
    importance REAL NOT NULL DEFAULT 0.5,
    embedding BLOB,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE UNIQUE INDEX idx_memories_scope_key ON memories(scope, key);

CREATE TABLE audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    target TEXT NOT NULL,
    level TEXT NOT NULL,
    allowed INTEGER NOT NULL,
    environment TEXT NOT NULL,
    detail TEXT NOT NULL DEFAULT '',
    outcome TEXT NOT NULL DEFAULT ''
);
CREATE INDEX idx_audit_at ON audit(at);

CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE plugins (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    kind TEXT NOT NULL,
    manifest TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 0,
    source TEXT NOT NULL DEFAULT '',
    installed_at TEXT NOT NULL
);

CREATE TABLE skills (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    path TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    source TEXT NOT NULL DEFAULT 'local',
    enabled INTEGER NOT NULL DEFAULT 1,
    tags TEXT NOT NULL DEFAULT '',
    content_hash TEXT NOT NULL DEFAULT '',
    installed_at TEXT NOT NULL
);

CREATE TABLE files (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    mime TEXT NOT NULL,
    size INTEGER NOT NULL,
    sha256 TEXT NOT NULL,
    path TEXT NOT NULL,
    meta TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);

CREATE TABLE search_cache (
    query_hash TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    results TEXT NOT NULL,
    created_at TEXT NOT NULL
);
"#,
    // 2: full-text search
    r#"
CREATE VIRTUAL TABLE messages_fts USING fts5(content, content='messages', content_rowid='rowid');
CREATE TRIGGER messages_ai AFTER INSERT ON messages BEGIN
  INSERT INTO messages_fts(rowid, content) VALUES (new.rowid, new.content);
END;
CREATE TRIGGER messages_ad AFTER DELETE ON messages BEGIN
  INSERT INTO messages_fts(messages_fts, rowid, content) VALUES('delete', old.rowid, old.content);
END;
CREATE TRIGGER messages_au AFTER UPDATE ON messages BEGIN
  INSERT INTO messages_fts(messages_fts, rowid, content) VALUES('delete', old.rowid, old.content);
  INSERT INTO messages_fts(rowid, content) VALUES (new.rowid, new.content);
END;

CREATE VIRTUAL TABLE memories_fts USING fts5(content, tags, content='memories', content_rowid='rowid');
CREATE TRIGGER memories_ai AFTER INSERT ON memories BEGIN
  INSERT INTO memories_fts(rowid, content, tags) VALUES (new.rowid, new.content, new.tags);
END;
CREATE TRIGGER memories_ad AFTER DELETE ON memories BEGIN
  INSERT INTO memories_fts(memories_fts, rowid, content, tags) VALUES('delete', old.rowid, old.content, old.tags);
END;
CREATE TRIGGER memories_au AFTER UPDATE ON memories BEGIN
  INSERT INTO memories_fts(memories_fts, rowid, content, tags) VALUES('delete', old.rowid, old.content, old.tags);
  INSERT INTO memories_fts(rowid, content, tags) VALUES (new.rowid, new.content, new.tags);
END;
"#,
    // 3: usage counters for models and sessions
    r#"
ALTER TABLE models ADD COLUMN last_used TEXT;
ALTER TABLE sessions ADD COLUMN message_count INTEGER NOT NULL DEFAULT 0;
CREATE TABLE usage (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL,
    model TEXT NOT NULL,
    backend TEXT NOT NULL,
    prompt_tokens INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    millis INTEGER NOT NULL DEFAULT 0,
    source TEXT NOT NULL DEFAULT 'api'
);
CREATE INDEX idx_usage_at ON usage(at);
"#,
];

pub struct Store {
    conn: Mutex<Connection>,
    path: String,
}

impl Store {
    /// Open (and migrate) a database file.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(KomarError::Io)?;
        }
        let conn = Connection::open(path).map_err(storage)?;
        Self::configure(&conn)?;
        let store = Self {
            conn: Mutex::new(conn),
            path: path.display().to_string(),
        };
        store.migrate()?;
        Ok(store)
    }

    /// In-memory database, used by tests and by `--ephemeral` runs.
    pub fn open_memory() -> Result<Self> {
        let conn = Connection::open_in_memory().map_err(storage)?;
        Self::configure(&conn)?;
        let store = Self {
            conn: Mutex::new(conn),
            path: ":memory:".into(),
        };
        store.migrate()?;
        Ok(store)
    }

    fn configure(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=ON;
             PRAGMA busy_timeout=5000;
             PRAGMA temp_store=MEMORY;",
        )
        .map_err(storage)
    }

    fn migrate(&self) -> Result<()> {
        let conn = self.lock();
        let current: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(storage)?;
        for (idx, sql) in MIGRATIONS.iter().enumerate() {
            let version = idx as i64 + 1;
            if version > current {
                conn.execute_batch(sql)
                    .map_err(|e| KomarError::Storage(format!("migration {version} failed: {e}")))?;
                conn.pragma_update(None, "user_version", version)
                    .map_err(storage)?;
                tracing::info!(version, "applied migration");
            }
        }
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn schema_version(&self) -> Result<i64> {
        let conn = self.lock();
        conn.query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(storage)
    }

    /// Cheap health check used by `/v1/system/status` and `komaros doctor`.
    pub fn health(&self) -> Result<i64> {
        let conn = self.lock();
        let n: i64 = conn
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))
            .map_err(storage)?;
        Ok(n)
    }

    pub fn vacuum(&self) -> Result<()> {
        let conn = self.lock();
        conn.execute_batch("VACUUM").map_err(storage)
    }

    // ---------------------------------------------------------------- settings

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.lock();
        conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
            r.get(0)
        })
        .optional()
        .map_err(storage)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )
        .map_err(storage)?;
        Ok(())
    }

    // ------------------------------------------------------------------- usage

    pub fn record_usage(
        &self,
        model: &str,
        backend: &str,
        prompt_tokens: u32,
        completion_tokens: u32,
        millis: u64,
        source: &str,
    ) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO usage(at, model, backend, prompt_tokens, completion_tokens, millis, source)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                now(),
                model,
                backend,
                prompt_tokens as i64,
                completion_tokens as i64,
                millis as i64,
                source
            ],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn usage_totals(&self) -> Result<UsageTotals> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare(
                "SELECT COALESCE(SUM(prompt_tokens),0), COALESCE(SUM(completion_tokens),0),
                        COALESCE(SUM(millis),0), COUNT(*)
                 FROM usage",
            )
            .map_err(storage)?;
        stmt.query_row([], |r| {
            Ok(UsageTotals {
                prompt_tokens: r.get::<_, i64>(0)? as u64,
                completion_tokens: r.get::<_, i64>(1)? as u64,
                millis: r.get::<_, i64>(2)? as u64,
                requests: r.get::<_, i64>(3)? as u64,
            })
        })
        .map_err(storage)
    }

    /// Drop rows older than `days` from audit and usage. Returns rows removed.
    pub fn prune(&self, audit_days: u32) -> Result<usize> {
        let conn = self.lock();
        let cutoff = (chrono::Utc::now() - chrono::Duration::days(audit_days as i64)).to_rfc3339();
        let mut removed = 0;
        removed += conn
            .execute("DELETE FROM audit WHERE at < ?1", [&cutoff])
            .map_err(storage)?;
        removed += conn
            .execute("DELETE FROM usage WHERE at < ?1", [&cutoff])
            .map_err(storage)?;
        removed += conn
            .execute("DELETE FROM search_cache WHERE created_at < ?1", [&cutoff])
            .map_err(storage)?;
        Ok(removed)
    }
}

fn storage(e: rusqlite::Error) -> KomarError {
    KomarError::Storage(e.to_string())
}

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Stable 16-hex-digit digest used to build readable ids from names.
pub fn hash_short(input: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(input.as_bytes());
    hex::encode(&digest[..8])
}

/// Adapter so the audit fan-out can write to SQLite.
pub struct SqliteAudit(pub Arc<Store>);

impl AuditSink for SqliteAudit {
    fn record(&self, record: &AuditRecord) {
        if let Err(e) = self.0.record_audit(record) {
            tracing::warn!(error = %e, "cannot write audit record");
        }
    }
}

pub fn row_to_audit(row: &Row<'_>) -> rusqlite::Result<AuditRecord> {
    Ok(AuditRecord {
        at: row.get("at")?,
        actor: row.get("actor")?,
        action: row.get("action")?,
        target: row.get("target")?,
        level: row
            .get::<_, String>("level")?
            .parse()
            .unwrap_or(komaros_core::AccessLevel::User),
        allowed: row.get::<_, i64>("allowed")? != 0,
        environment: row.get("environment")?,
        detail: row.get("detail")?,
        outcome: row.get("outcome")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_ordered_and_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k.db");
        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len() as i64);
        assert!(store.health().unwrap() > 5);
        drop(store);
        let reopened = Store::open(&path).unwrap();
        assert_eq!(reopened.schema_version().unwrap(), MIGRATIONS.len() as i64);
    }

    #[test]
    fn settings_roundtrip() {
        let s = Store::open_memory().unwrap();
        assert!(s.setting("x").unwrap().is_none());
        s.set_setting("x", "1").unwrap();
        s.set_setting("x", "2").unwrap();
        assert_eq!(s.setting("x").unwrap().as_deref(), Some("2"));
    }

    #[test]
    fn usage_totals_accumulate() {
        let s = Store::open_memory().unwrap();
        s.record_usage("m", "ollama", 10, 20, 500, "test").unwrap();
        s.record_usage("m", "ollama", 1, 2, 100, "test").unwrap();
        let t = s.usage_totals().unwrap();
        assert_eq!(t.prompt_tokens, 11);
        assert_eq!(t.completion_tokens, 22);
        assert_eq!(t.requests, 2);
    }
}
