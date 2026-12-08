use komaros_core::audit::AuditRecord;
use komaros_core::auth::{ApiTokenRecord, UserRecord};
use komaros_core::error::{KomarError, Result};
use rusqlite::{params, OptionalExtension};

use crate::{now, row_to_audit, storage, Store};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub model: String,
    pub agent: String,
    pub created_at: String,
    pub updated_at: String,
    pub message_count: i64,
    pub meta: serde_json::Value,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Message {
    pub id: String,
    pub session_id: String,
    pub role: String,
    pub content: String,
    pub name: Option<String>,
    pub tool_calls: Option<serde_json::Value>,
    pub created_at: String,
    pub tokens: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ModelRecord {
    pub id: String,
    pub name: String,
    pub backend: String,
    pub path: String,
    pub format: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub license: String,
    pub source: String,
    pub context: i64,
    pub ram_mb: i64,
    pub vram_mb: i64,
    pub quant: String,
    pub capabilities: Vec<String>,
    pub behaviour: String,
    pub verified: bool,
}

impl ModelRecord {
    pub fn new(name: impl Into<String>, backend: impl Into<String>) -> Self {
        Self {
            id: String::new(),
            name: name.into(),
            backend: backend.into(),
            path: String::new(),
            format: String::new(),
            size_bytes: 0,
            sha256: String::new(),
            license: String::new(),
            source: String::new(),
            context: 0,
            ram_mb: 0,
            vram_mb: 0,
            quant: String::new(),
            capabilities: vec!["text".into()],
            behaviour: "balanced".into(),
            verified: false,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AgentRecord {
    pub id: String,
    pub name: String,
    pub role: String,
    pub model: String,
    pub tools: Vec<String>,
    pub level: String,
    pub enabled: bool,
    pub system_prompt: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct JobRecord {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub priority: i64,
    pub agent: String,
    pub session: String,
    pub parent: Option<String>,
    pub input: serde_json::Value,
    pub output: String,
    pub error: Option<String>,
    pub progress: f64,
    pub stage: String,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MemoryRecord {
    pub id: String,
    pub scope: String,
    pub key: String,
    pub content: String,
    pub tags: String,
    pub importance: f64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PluginRecord {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: String,
    pub manifest: serde_json::Value,
    pub enabled: bool,
    pub source: String,
    pub installed_at: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SkillRecord {
    pub id: String,
    pub name: String,
    pub path: String,
    pub description: String,
    pub source: String,
    pub enabled: bool,
    pub tags: String,
    pub content_hash: String,
    pub installed_at: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FileRecord {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: i64,
    pub sha256: String,
    pub path: String,
    pub meta: serde_json::Value,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct UsageTotals {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub millis: u64,
    pub requests: u64,
}

fn parse_json(raw: String) -> serde_json::Value {
    serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null)
}

impl Store {
    // --------------------------------------------------------------- sessions

    pub fn create_session(
        &self,
        id: &str,
        title: &str,
        model: &str,
        agent: &str,
    ) -> Result<Session> {
        let ts = now();
        {
            let conn = self.lock_conn();
            conn.execute(
                "INSERT INTO sessions(id, title, model, agent, created_at, updated_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?5)",
                params![id, title, model, agent, ts],
            )
            .map_err(storage)?;
        }
        self.get_session(id)?
            .ok_or_else(|| KomarError::NotFound(id.into()))
    }

    pub fn get_session(&self, id: &str) -> Result<Option<Session>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, title, model, agent, created_at, updated_at, message_count, meta
             FROM sessions WHERE id=?1",
            [id],
            |r| {
                Ok(Session {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    model: r.get(2)?,
                    agent: r.get(3)?,
                    created_at: r.get(4)?,
                    updated_at: r.get(5)?,
                    message_count: r.get(6)?,
                    meta: parse_json(r.get(7)?),
                })
            },
        )
        .optional()
        .map_err(storage)
    }

    pub fn list_sessions(&self, limit: usize) -> Result<Vec<Session>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT id, title, model, agent, created_at, updated_at, message_count, meta
                 FROM sessions ORDER BY updated_at DESC LIMIT ?1",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map([limit as i64], |r| {
                Ok(Session {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    model: r.get(2)?,
                    agent: r.get(3)?,
                    created_at: r.get(4)?,
                    updated_at: r.get(5)?,
                    message_count: r.get(6)?,
                    meta: parse_json(r.get(7)?),
                })
            })
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    pub fn rename_session(&self, id: &str, title: &str) -> Result<()> {
        let conn = self.lock_conn();
        let n = conn
            .execute(
                "UPDATE sessions SET title=?2, updated_at=?3 WHERE id=?1",
                params![id, title, now()],
            )
            .map_err(storage)?;
        if n == 0 {
            return Err(KomarError::NotFound(id.into()));
        }
        Ok(())
    }

    pub fn set_session_model(&self, id: &str, model: &str, agent: &str) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE sessions SET model=?2, agent=?3, updated_at=?4 WHERE id=?1",
            params![id, model, agent, now()],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn delete_session(&self, id: &str) -> Result<bool> {
        let conn = self.lock_conn();
        let n = conn
            .execute("DELETE FROM sessions WHERE id=?1", [id])
            .map_err(storage)?;
        Ok(n > 0)
    }

    pub fn touch_session(&self, id: &str) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE sessions SET updated_at=?2, message_count=message_count+1 WHERE id=?1",
            params![id, now()],
        )
        .map_err(storage)?;
        Ok(())
    }

    // --------------------------------------------------------------- messages

    pub fn add_message(
        &self,
        id: &str,
        session_id: &str,
        role: &str,
        content: &str,
        name: Option<&str>,
        tool_calls: Option<&serde_json::Value>,
        tokens: i64,
    ) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO messages(id, session_id, role, content, name, tool_calls, created_at, tokens)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                session_id,
                role,
                content,
                name,
                tool_calls.map(|v| v.to_string()),
                now(),
                tokens
            ],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn list_messages(&self, session_id: &str, limit: usize) -> Result<Vec<Message>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, role, content, name, tool_calls, created_at, tokens
                 FROM messages WHERE session_id=?1 ORDER BY created_at ASC, rowid ASC LIMIT ?2",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map(params![session_id, limit as i64], |r| {
                Ok(Message {
                    id: r.get(0)?,
                    session_id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    name: r.get(4)?,
                    tool_calls: r.get::<_, Option<String>>(5)?.map(parse_json),
                    created_at: r.get(6)?,
                    tokens: r.get(7)?,
                })
            })
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    /// Full-text search over all stored messages, newest first.
    pub fn search_messages(&self, query: &str, limit: usize) -> Result<Vec<Message>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT m.id, m.session_id, m.role, m.content, m.name, m.tool_calls, m.created_at, m.tokens
                 FROM messages_fts f JOIN messages m ON m.rowid = f.rowid
                 WHERE messages_fts MATCH ?1
                 ORDER BY m.created_at DESC LIMIT ?2",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map(params![fts_query(query), limit as i64], |r| {
                Ok(Message {
                    id: r.get(0)?,
                    session_id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    name: r.get(4)?,
                    tool_calls: r.get::<_, Option<String>>(5)?.map(parse_json),
                    created_at: r.get(6)?,
                    tokens: r.get(7)?,
                })
            })
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    // ----------------------------------------------------------------- models

    pub fn upsert_model(&self, m: &ModelRecord) -> Result<()> {
        let id = if m.id.is_empty() {
            format!("mdl_{}", &crate::hash_short(&m.name))
        } else {
            m.id.clone()
        };
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO models(id, name, backend, path, format, size_bytes, sha256, license,
                                source, context, ram_mb, vram_mb, quant, capabilities,
                                behaviour, verified, created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)
             ON CONFLICT(id) DO UPDATE SET
                name=excluded.name, backend=excluded.backend, path=excluded.path,
                format=excluded.format, size_bytes=excluded.size_bytes, sha256=excluded.sha256,
                license=excluded.license, source=excluded.source, context=excluded.context,
                ram_mb=excluded.ram_mb, vram_mb=excluded.vram_mb, quant=excluded.quant,
                capabilities=excluded.capabilities, behaviour=excluded.behaviour,
                verified=excluded.verified",
            params![
                id,
                m.name,
                m.backend,
                m.path,
                m.format,
                m.size_bytes,
                m.sha256,
                m.license,
                m.source,
                m.context,
                m.ram_mb,
                m.vram_mb,
                m.quant,
                serde_json::to_string(&m.capabilities)?,
                m.behaviour,
                if m.verified { 1 } else { 0 },
                now()
            ],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn list_models(&self) -> Result<Vec<ModelRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT id, name, backend, path, format, size_bytes, sha256, license, source,
                        context, ram_mb, vram_mb, quant, capabilities, behaviour, verified
                 FROM models ORDER BY name",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ModelRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    backend: r.get(2)?,
                    path: r.get(3)?,
                    format: r.get(4)?,
                    size_bytes: r.get(5)?,
                    sha256: r.get(6)?,
                    license: r.get(7)?,
                    source: r.get(8)?,
                    context: r.get(9)?,
                    ram_mb: r.get(10)?,
                    vram_mb: r.get(11)?,
                    quant: r.get(12)?,
                    capabilities: serde_json::from_str(&r.get::<_, String>(13)?)
                        .unwrap_or_default(),
                    behaviour: r.get(14)?,
                    verified: r.get::<_, i64>(15)? != 0,
                })
            })
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    pub fn get_model(&self, name: &str) -> Result<Option<ModelRecord>> {
        Ok(self
            .list_models()?
            .into_iter()
            .find(|m| m.name == name || m.id == name))
    }

    pub fn delete_model(&self, name: &str) -> Result<bool> {
        let conn = self.lock_conn();
        let n = conn
            .execute("DELETE FROM models WHERE name=?1 OR id=?1", [name])
            .map_err(storage)?;
        Ok(n > 0)
    }

    pub fn mark_model_used(&self, name: &str) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE models SET last_used=?2 WHERE name=?1 OR id=?1",
            params![name, now()],
        )
        .map_err(storage)?;
        Ok(())
    }

    // ----------------------------------------------------------------- agents

    pub fn upsert_agent(&self, a: &AgentRecord) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO agents(id, name, role, model, tools, level, enabled, system_prompt, created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(name) DO UPDATE SET
                role=excluded.role, model=excluded.model, tools=excluded.tools,
                level=excluded.level, enabled=excluded.enabled,
                system_prompt=excluded.system_prompt",
            params![
                a.id,
                a.name,
                a.role,
                a.model,
                serde_json::to_string(&a.tools)?,
                a.level,
                if a.enabled { 1 } else { 0 },
                a.system_prompt,
                now()
            ],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn list_agents(&self) -> Result<Vec<AgentRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT id, name, role, model, tools, level, enabled, system_prompt
                 FROM agents ORDER BY name",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(AgentRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    role: r.get(2)?,
                    model: r.get(3)?,
                    tools: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                    level: r.get(5)?,
                    enabled: r.get::<_, i64>(6)? != 0,
                    system_prompt: r.get(7)?,
                })
            })
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    pub fn get_agent(&self, name: &str) -> Result<Option<AgentRecord>> {
        Ok(self
            .list_agents()?
            .into_iter()
            .find(|a| a.name == name || a.id == name))
    }

    pub fn set_agent_enabled(&self, name: &str, enabled: bool) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE agents SET enabled=?2 WHERE name=?1 OR id=?1",
            params![name, if enabled { 1 } else { 0 }],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn delete_agent(&self, name: &str) -> Result<bool> {
        let conn = self.lock_conn();
        let n = conn
            .execute("DELETE FROM agents WHERE name=?1 OR id=?1", [name])
            .map_err(storage)?;
        Ok(n > 0)
    }

    // ------------------------------------------------------------------- jobs

    pub fn create_job(&self, job: &JobRecord) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO jobs(id, kind, status, priority, agent, session, parent, input, output,
                              error, progress, stage, created_at, started_at, finished_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![
                job.id,
                job.kind,
                job.status,
                job.priority,
                job.agent,
                job.session,
                job.parent,
                job.input.to_string(),
                job.output,
                job.error,
                job.progress,
                job.stage,
                job.created_at,
                job.started_at,
                job.finished_at
            ],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn job_started(&self, id: &str) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE jobs SET status='running', started_at=?2, stage='running' WHERE id=?1",
            params![id, now()],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn job_progress(&self, id: &str, progress: f64, stage: &str) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE jobs SET progress=?2, stage=?3 WHERE id=?1",
            params![id, progress.clamp(0.0, 1.0), stage],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn job_finished(
        &self,
        id: &str,
        status: &str,
        output: &str,
        error: Option<&str>,
    ) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE jobs SET status=?2, output=?3, error=?4, finished_at=?5, progress=1.0, stage=?2
             WHERE id=?1",
            params![id, status, output, error, now()],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn get_job(&self, id: &str) -> Result<Option<JobRecord>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, kind, status, priority, agent, session, parent, input, output, error,
                    progress, stage, created_at, started_at, finished_at
             FROM jobs WHERE id=?1",
            [id],
            |r| {
                Ok(JobRecord {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    status: r.get(2)?,
                    priority: r.get(3)?,
                    agent: r.get(4)?,
                    session: r.get(5)?,
                    parent: r.get(6)?,
                    input: parse_json(r.get(7)?),
                    output: r.get(8)?,
                    error: r.get(9)?,
                    progress: r.get(10)?,
                    stage: r.get(11)?,
                    created_at: r.get(12)?,
                    started_at: r.get(13)?,
                    finished_at: r.get(14)?,
                })
            },
        )
        .optional()
        .map_err(storage)
    }

    pub fn list_jobs(&self, status: Option<&str>, limit: usize) -> Result<Vec<JobRecord>> {
        let conn = self.lock_conn();
        let sql = if status.is_some() {
            "SELECT id, kind, status, priority, agent, session, parent, input, output, error,
                    progress, stage, created_at, started_at, finished_at
             FROM jobs WHERE status=?1 ORDER BY created_at DESC LIMIT ?2"
        } else {
            "SELECT id, kind, status, priority, agent, session, parent, input, output, error,
                    progress, stage, created_at, started_at, finished_at
             FROM jobs ORDER BY created_at DESC LIMIT ?2"
        };
        let mut stmt = conn.prepare(sql).map_err(storage)?;
        let map_row = |r: &rusqlite::Row<'_>| {
            Ok(JobRecord {
                id: r.get(0)?,
                kind: r.get(1)?,
                status: r.get(2)?,
                priority: r.get(3)?,
                agent: r.get(4)?,
                session: r.get(5)?,
                parent: r.get(6)?,
                input: parse_json(r.get(7)?),
                output: r.get(8)?,
                error: r.get(9)?,
                progress: r.get(10)?,
                stage: r.get(11)?,
                created_at: r.get(12)?,
                started_at: r.get(13)?,
                finished_at: r.get(14)?,
            })
        };
        let rows = if let Some(status) = status {
            stmt.query_map(params![status, limit as i64], map_row)
                .map_err(storage)?
                .collect::<std::result::Result<Vec<_>, _>>()
        } else {
            stmt.query_map(params![rusqlite::types::Null, limit as i64], map_row)
                .map_err(storage)?
                .collect::<std::result::Result<Vec<_>, _>>()
        };
        rows.map_err(storage)
    }

    pub fn add_job_event(
        &self,
        job_id: &str,
        kind: &str,
        payload: &serde_json::Value,
    ) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO job_events(job_id, at, kind, payload) VALUES(?1,?2,?3,?4)",
            params![job_id, now(), kind, payload.to_string()],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn list_job_events(&self, job_id: &str) -> Result<Vec<serde_json::Value>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare("SELECT at, kind, payload FROM job_events WHERE job_id=?1 ORDER BY id")
            .map_err(storage)?;
        let rows = stmt
            .query_map([job_id], |r| {
                Ok(serde_json::json!({
                    "at": r.get::<_, String>(0)?,
                    "kind": r.get::<_, String>(1)?,
                    "payload": parse_json(r.get::<_, String>(2)?),
                }))
            })
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    // --------------------------------------------------------------- memories

    pub fn memory_put(
        &self,
        id: &str,
        scope: &str,
        key: &str,
        content: &str,
        tags: &str,
        importance: f64,
        embedding: Option<&[f32]>,
    ) -> Result<String> {
        let blob = embedding.map(embedding_to_blob);
        let ts = now();
        let conn = self.lock_conn();
        let existing: Option<String> = conn
            .query_row(
                "SELECT id FROM memories WHERE scope=?1 AND key=?2",
                params![scope, key],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage)?;
        let id = existing.unwrap_or_else(|| id.to_string());
        conn.execute(
            "INSERT INTO memories(id, scope, key, content, tags, importance, embedding, created_at, updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8)
             ON CONFLICT(scope, key) DO UPDATE SET
                content=excluded.content, tags=excluded.tags, importance=excluded.importance,
                embedding=excluded.embedding, updated_at=excluded.updated_at",
            params![id, scope, key, content, tags, importance, blob, ts],
        )
        .map_err(storage)?;
        Ok(id)
    }

    pub fn memory_get(&self, scope: &str, key: &str) -> Result<Option<MemoryRecord>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, scope, key, content, tags, importance, created_at, updated_at
             FROM memories WHERE scope=?1 AND key=?2",
            params![scope, key],
            row_to_memory,
        )
        .optional()
        .map_err(storage)
    }

    pub fn memory_list(&self, scope: &str, limit: usize) -> Result<Vec<MemoryRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT id, scope, key, content, tags, importance, created_at, updated_at
                 FROM memories WHERE scope=?1 ORDER BY importance DESC, updated_at DESC LIMIT ?2",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map(params![scope, limit as i64], row_to_memory)
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    pub fn memory_search(
        &self,
        scope: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<MemoryRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT m.id, m.scope, m.key, m.content, m.tags, m.importance, m.created_at, m.updated_at
                 FROM memories_fts f JOIN memories m ON m.rowid=f.rowid
                 WHERE m.scope=?1 AND memories_fts MATCH ?2
                 ORDER BY m.importance DESC LIMIT ?3",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map(
                params![scope, fts_query(query), limit as i64],
                row_to_memory,
            )
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    /// Brute-force cosine search. Fine for tens of thousands of memories, which
    /// is far beyond what a single KomarOS instance accumulates.
    pub fn memory_semantic(
        &self,
        scope: &str,
        query: &[f32],
        limit: usize,
    ) -> Result<Vec<(MemoryRecord, f32)>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT id, scope, key, content, tags, importance, created_at, updated_at, embedding
                 FROM memories WHERE scope=?1 AND embedding IS NOT NULL",
            )
            .map_err(storage)?;
        let mut scored: Vec<(MemoryRecord, f32)> = stmt
            .query_map([scope], |r| {
                let rec = row_to_memory(r)?;
                let blob: Vec<u8> = r.get(8)?;
                Ok((rec, blob))
            })
            .map_err(storage)?
            .filter_map(|row| row.ok())
            .filter_map(|(rec, blob)| {
                let emb = blob_to_embedding(&blob);
                cosine(query, &emb).map(|s| (rec, s))
            })
            .collect();
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.truncate(limit);
        Ok(scored)
    }

    pub fn memory_delete(&self, scope: &str, key: &str) -> Result<bool> {
        let conn = self.lock_conn();
        let n = conn
            .execute(
                "DELETE FROM memories WHERE scope=?1 AND key=?2",
                params![scope, key],
            )
            .map_err(storage)?;
        Ok(n > 0)
    }

    pub fn memory_delete_by_id(&self, id: &str) -> Result<bool> {
        let conn = self.lock_conn();
        let n = conn
            .execute("DELETE FROM memories WHERE id=?1", [id])
            .map_err(storage)?;
        Ok(n > 0)
    }

    pub fn memory_scopes(&self) -> Result<Vec<(String, i64)>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare("SELECT scope, COUNT(*) FROM memories GROUP BY scope ORDER BY scope")
            .map_err(storage)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    // ------------------------------------------------------------------ audit

    pub fn record_audit(&self, rec: &AuditRecord) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO audit(at, actor, action, target, level, allowed, environment, detail, outcome)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                rec.at,
                rec.actor,
                rec.action,
                rec.target,
                rec.level.as_str(),
                if rec.allowed { 1 } else { 0 },
                rec.environment,
                rec.detail,
                rec.outcome
            ],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn list_audit(&self, limit: usize) -> Result<Vec<AuditRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT at, actor, action, target, level, allowed, environment, detail, outcome
                 FROM audit ORDER BY id DESC LIMIT ?1",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map([limit as i64], row_to_audit)
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    // ------------------------------------------------------------------ users

    pub fn create_user(&self, u: &UserRecord) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO users(id, username, password_hash, role, created_at, last_login,
                               failed_attempts, locked_until)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                u.id,
                u.username,
                u.password_hash,
                u.role,
                u.created_at,
                u.last_login,
                u.failed_attempts,
                u.locked_until
            ],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _)
                if err.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                KomarError::Conflict(format!("user {} already exists", u.username))
            }
            other => storage(other),
        })?;
        Ok(())
    }

    pub fn find_user(&self, username: &str) -> Result<Option<UserRecord>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, username, password_hash, role, created_at, last_login,
                    failed_attempts, locked_until
             FROM users WHERE username=?1",
            [username],
            |r| {
                Ok(UserRecord {
                    id: r.get(0)?,
                    username: r.get(1)?,
                    password_hash: r.get(2)?,
                    role: r.get(3)?,
                    created_at: r.get(4)?,
                    last_login: r.get(5)?,
                    failed_attempts: r.get(6)?,
                    locked_until: r.get(7)?,
                })
            },
        )
        .optional()
        .map_err(storage)
    }

    pub fn user_count(&self) -> Result<i64> {
        let conn = self.lock_conn();
        conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
            .map_err(storage)
    }

    pub fn list_users(&self) -> Result<Vec<UserRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT id, username, password_hash, role, created_at, last_login,
                        failed_attempts, locked_until
                 FROM users ORDER BY username",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(UserRecord {
                    id: r.get(0)?,
                    username: r.get(1)?,
                    password_hash: r.get(2)?,
                    role: r.get(3)?,
                    created_at: r.get(4)?,
                    last_login: r.get(5)?,
                    failed_attempts: r.get(6)?,
                    locked_until: r.get(7)?,
                })
            })
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    pub fn update_login(&self, username: &str, success: bool) -> Result<()> {
        let conn = self.lock_conn();
        if success {
            conn.execute(
                "UPDATE users SET last_login=?2, failed_attempts=0, locked_until=NULL WHERE username=?1",
                params![username, now()],
            )
            .map_err(storage)?;
        } else {
            conn.execute(
                "UPDATE users SET failed_attempts=failed_attempts+1 WHERE username=?1",
                [username],
            )
            .map_err(storage)?;
        }
        Ok(())
    }

    // ----------------------------------------------------------------- tokens

    pub fn create_api_token(&self, t: &ApiTokenRecord) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO api_tokens(id, label, token_hash, role, created_at, last_used, revoked)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                t.id,
                t.label,
                t.token_hash,
                t.role,
                t.created_at,
                t.last_used,
                if t.revoked { 1 } else { 0 }
            ],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn find_token(&self, token_hash: &str) -> Result<Option<ApiTokenRecord>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, label, token_hash, role, created_at, last_used, revoked
             FROM api_tokens WHERE token_hash=?1",
            [token_hash],
            |r| {
                Ok(ApiTokenRecord {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    token_hash: r.get(2)?,
                    role: r.get(3)?,
                    created_at: r.get(4)?,
                    last_used: r.get(5)?,
                    revoked: r.get::<_, i64>(6)? != 0,
                })
            },
        )
        .optional()
        .map_err(storage)
    }

    pub fn touch_token(&self, id: &str) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE api_tokens SET last_used=?2 WHERE id=?1",
            params![id, now()],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn list_tokens(&self) -> Result<Vec<ApiTokenRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT id, label, token_hash, role, created_at, last_used, revoked
                 FROM api_tokens ORDER BY created_at DESC",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ApiTokenRecord {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    token_hash: r.get(2)?,
                    role: r.get(3)?,
                    created_at: r.get(4)?,
                    last_used: r.get(5)?,
                    revoked: r.get::<_, i64>(6)? != 0,
                })
            })
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    pub fn revoke_token(&self, id: &str) -> Result<bool> {
        let conn = self.lock_conn();
        let n = conn
            .execute("UPDATE api_tokens SET revoked=1 WHERE id=?1", [id])
            .map_err(storage)?;
        Ok(n > 0)
    }

    // ----------------------------------------------------------------- plugins

    pub fn upsert_plugin(&self, p: &PluginRecord) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO plugins(id, name, version, kind, manifest, enabled, source, installed_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, version=excluded.version,
                kind=excluded.kind, manifest=excluded.manifest, source=excluded.source",
            params![
                p.id,
                p.name,
                p.version,
                p.kind,
                p.manifest.to_string(),
                if p.enabled { 1 } else { 0 },
                p.source,
                p.installed_at
            ],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn list_plugins(&self) -> Result<Vec<PluginRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare("SELECT id, name, version, kind, manifest, enabled, source, installed_at FROM plugins ORDER BY name")
            .map_err(storage)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(PluginRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    version: r.get(2)?,
                    kind: r.get(3)?,
                    manifest: parse_json(r.get(4)?),
                    enabled: r.get::<_, i64>(5)? != 0,
                    source: r.get(6)?,
                    installed_at: r.get(7)?,
                })
            })
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    pub fn set_plugin_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE plugins SET enabled=?2 WHERE id=?1",
            params![id, if enabled { 1 } else { 0 }],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn delete_plugin(&self, id: &str) -> Result<bool> {
        let conn = self.lock_conn();
        Ok(conn
            .execute("DELETE FROM plugins WHERE id=?1", [id])
            .map_err(storage)?
            > 0)
    }

    // ------------------------------------------------------------------ skills

    pub fn upsert_skill(&self, s: &SkillRecord) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO skills(id, name, path, description, source, enabled, tags, content_hash, installed_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(name) DO UPDATE SET path=excluded.path, description=excluded.description,
                source=excluded.source, tags=excluded.tags, content_hash=excluded.content_hash",
            params![
                s.id,
                s.name,
                s.path,
                s.description,
                s.source,
                if s.enabled { 1 } else { 0 },
                s.tags,
                s.content_hash,
                s.installed_at
            ],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn list_skills(&self) -> Result<Vec<SkillRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT id, name, path, description, source, enabled, tags, content_hash, installed_at
                 FROM skills ORDER BY name",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SkillRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    path: r.get(2)?,
                    description: r.get(3)?,
                    source: r.get(4)?,
                    enabled: r.get::<_, i64>(5)? != 0,
                    tags: r.get(6)?,
                    content_hash: r.get(7)?,
                    installed_at: r.get(8)?,
                })
            })
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    pub fn set_skill_enabled(&self, name: &str, enabled: bool) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE skills SET enabled=?2 WHERE name=?1",
            params![name, if enabled { 1 } else { 0 }],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn delete_skill(&self, name: &str) -> Result<bool> {
        let conn = self.lock_conn();
        Ok(conn
            .execute("DELETE FROM skills WHERE name=?1", [name])
            .map_err(storage)?
            > 0)
    }

    // ------------------------------------------------------------------- files

    pub fn insert_file(&self, f: &FileRecord) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO files(id, name, mime, size, sha256, path, meta, created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                f.id,
                f.name,
                f.mime,
                f.size,
                f.sha256,
                f.path,
                f.meta.to_string(),
                f.created_at
            ],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn list_files(&self, limit: usize) -> Result<Vec<FileRecord>> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                "SELECT id, name, mime, size, sha256, path, meta, created_at
                 FROM files ORDER BY created_at DESC LIMIT ?1",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map([limit as i64], |r| {
                Ok(FileRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    mime: r.get(2)?,
                    size: r.get(3)?,
                    sha256: r.get(4)?,
                    path: r.get(5)?,
                    meta: parse_json(r.get(6)?),
                    created_at: r.get(7)?,
                })
            })
            .map_err(storage)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    pub fn get_file(&self, id: &str) -> Result<Option<FileRecord>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, name, mime, size, sha256, path, meta, created_at FROM files WHERE id=?1",
            [id],
            |r| {
                Ok(FileRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    mime: r.get(2)?,
                    size: r.get(3)?,
                    sha256: r.get(4)?,
                    path: r.get(5)?,
                    meta: parse_json(r.get(6)?),
                    created_at: r.get(7)?,
                })
            },
        )
        .optional()
        .map_err(storage)
    }

    pub fn delete_file(&self, id: &str) -> Result<bool> {
        let conn = self.lock_conn();
        Ok(conn
            .execute("DELETE FROM files WHERE id=?1", [id])
            .map_err(storage)?
            > 0)
    }

    // ------------------------------------------------------------ search cache

    pub fn cache_search(
        &self,
        hash: &str,
        provider: &str,
        results: &serde_json::Value,
    ) -> Result<()> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO search_cache(query_hash, provider, results, created_at) VALUES(?1,?2,?3,?4)
             ON CONFLICT(query_hash) DO UPDATE SET results=excluded.results, created_at=excluded.created_at",
            params![hash, provider, results.to_string(), now()],
        )
        .map_err(storage)?;
        Ok(())
    }

    pub fn cached_search(
        &self,
        hash: &str,
        max_age_secs: i64,
    ) -> Result<Option<serde_json::Value>> {
        let conn = self.lock_conn();
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT results, created_at FROM search_cache WHERE query_hash=?1",
                [hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(storage)?;
        let Some((results, created_at)) = row else {
            return Ok(None);
        };
        let Ok(ts) = chrono::DateTime::parse_from_rfc3339(&created_at) else {
            return Ok(None);
        };
        if (chrono::Utc::now() - ts.with_timezone(&chrono::Utc)).num_seconds() > max_age_secs {
            return Ok(None);
        }
        Ok(Some(parse_json(results)))
    }
}

// Implementations that need access to the private connection handle.
impl Store {
    pub(crate) fn lock_conn(&self) -> std::sync::MutexGuard<'_, rusqlite::Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn row_to_memory(r: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryRecord> {
    Ok(MemoryRecord {
        id: r.get(0)?,
        scope: r.get(1)?,
        key: r.get(2)?,
        content: r.get(3)?,
        tags: r.get(4)?,
        importance: r.get(5)?,
        created_at: r.get(6)?,
        updated_at: r.get(7)?,
    })
}

/// Turn free text into a safe FTS5 MATCH expression: keep alphanumerics, join
/// tokens with OR and quote each one to neutralise operators.
fn fts_query(input: &str) -> String {
    let tokens: Vec<String> = input
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|t| t.len() >= 2)
        .map(|t| format!("\"{t}\""))
        .collect();
    if tokens.is_empty() {
        format!("\"{}\"", input.replace('"', " "))
    } else {
        tokens.join(" OR ")
    }
}

fn embedding_to_blob(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for f in v {
        out.extend_from_slice(&f.to_le_bytes());
    }
    out
}

fn blob_to_embedding(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

pub fn cosine(a: &[f32], b: &[f32]) -> Option<f32> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        return None;
    }
    Some(dot / (na.sqrt() * nb.sqrt()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::open_memory().unwrap()
    }

    #[test]
    fn session_and_messages() {
        let s = store();
        s.create_session("ses_1", "Test", "m", "main").unwrap();
        s.add_message("m1", "ses_1", "user", "hello world", None, None, 2)
            .unwrap();
        s.add_message("m2", "ses_1", "assistant", "hi there", None, None, 2)
            .unwrap();
        s.touch_session("ses_1").unwrap();
        let msgs = s.list_messages("ses_1", 10).unwrap();
        assert_eq!(msgs.len(), 2);
        let session = s.get_session("ses_1").unwrap().unwrap();
        assert_eq!(session.message_count, 1);
        assert!(s.delete_session("ses_1").unwrap());
        assert!(s.list_messages("ses_1", 10).unwrap().is_empty());
    }

    #[test]
    fn message_full_text_search() {
        let s = store();
        s.create_session("ses_1", "T", "", "main").unwrap();
        s.add_message(
            "m1",
            "ses_1",
            "user",
            "diagnose the kernel panic",
            None,
            None,
            0,
        )
        .unwrap();
        s.add_message("m2", "ses_1", "user", "write a poem", None, None, 0)
            .unwrap();
        let hits = s.search_messages("kernel", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "m1");
        // FTS operators from user input must not break the query
        assert!(s.search_messages("kernel OR \"", 10).is_ok());
    }

    #[test]
    fn models_upsert_and_lookup() {
        let s = store();
        let mut m = ModelRecord::new("lfm3-1.7b", "pithos");
        m.context = 32768;
        m.capabilities = vec!["text".into(), "tools".into()];
        s.upsert_model(&m).unwrap();
        s.upsert_model(&m).unwrap();
        let all = s.list_models().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].context, 32768);
        assert!(s.get_model("lfm3-1.7b").unwrap().is_some());
        assert!(s.delete_model("lfm3-1.7b").unwrap());
    }

    #[test]
    fn jobs_lifecycle() {
        let s = store();
        let job = JobRecord {
            id: "job_1".into(),
            kind: "agent".into(),
            status: "queued".into(),
            priority: 5,
            agent: "coder".into(),
            session: String::new(),
            parent: None,
            input: serde_json::json!({"task":"fix"}),
            output: String::new(),
            error: None,
            progress: 0.0,
            stage: "queued".into(),
            created_at: now(),
            started_at: None,
            finished_at: None,
        };
        s.create_job(&job).unwrap();
        s.job_started("job_1").unwrap();
        s.job_progress("job_1", 0.5, "testing").unwrap();
        s.job_finished("job_1", "done", "ok", None).unwrap();
        let got = s.get_job("job_1").unwrap().unwrap();
        assert_eq!(got.status, "done");
        assert_eq!(got.progress, 1.0);
        assert_eq!(s.list_jobs(Some("done"), 10).unwrap().len(), 1);
        assert_eq!(s.list_jobs(Some("running"), 10).unwrap().len(), 0);
        s.add_job_event("job_1", "stage", &serde_json::json!({"name":"test"}))
            .unwrap();
        assert_eq!(s.list_job_events("job_1").unwrap().len(), 1);
    }

    #[test]
    fn memory_keyword_and_semantic_search() {
        let s = store();
        s.memory_put(
            "m1",
            "project:komaros",
            "build",
            "Build with cargo",
            "rust,ci",
            0.8,
            Some(&[1.0, 0.0]),
        )
        .unwrap();
        s.memory_put(
            "m2",
            "project:komaros",
            "deploy",
            "Deploy to Debian server",
            "linux",
            0.6,
            Some(&[0.0, 1.0]),
        )
        .unwrap();
        assert_eq!(s.memory_list("project:komaros", 10).unwrap().len(), 2);
        assert_eq!(
            s.memory_search("project:komaros", "cargo", 10)
                .unwrap()
                .len(),
            1
        );
        let sem = s
            .memory_semantic("project:komaros", &[0.9, 0.1], 1)
            .unwrap();
        assert_eq!(sem.len(), 1);
        assert_eq!(sem[0].0.key, "build");
        assert!(sem[0].1 > 0.9);
        // upsert same key updates instead of duplicating
        s.memory_put(
            "x",
            "project:komaros",
            "build",
            "Build with cargo nextest",
            "rust",
            0.9,
            None,
        )
        .unwrap();
        assert_eq!(s.memory_list("project:komaros", 10).unwrap().len(), 2);
        assert!(s.memory_delete("project:komaros", "build").unwrap());
        assert_eq!(s.memory_scopes().unwrap().len(), 1);
    }

    #[test]
    fn audit_and_users() {
        let s = store();
        let rec = AuditRecord::new(
            "alice",
            "tool.run",
            "nmap",
            komaros_core::AccessLevel::Admin,
            true,
        );
        s.record_audit(&rec).unwrap();
        assert_eq!(s.list_audit(10).unwrap().len(), 1);

        let user = UserRecord {
            id: "usr_1".into(),
            username: "alice".into(),
            password_hash: "hash".into(),
            role: "admin".into(),
            created_at: now(),
            last_login: None,
            failed_attempts: 0,
            locked_until: None,
        };
        s.create_user(&user).unwrap();
        assert!(s.create_user(&user).is_err());
        assert_eq!(s.user_count().unwrap(), 1);
        assert!(s.find_user("alice").unwrap().is_some());
        s.update_login("alice", true).unwrap();
    }

    #[test]
    fn plugins_skills_files_cache() {
        let s = store();
        let p = PluginRecord {
            id: "plug_1".into(),
            name: "hello".into(),
            version: "1.0.0".into(),
            kind: "process".into(),
            manifest: serde_json::json!({"entry":"run.sh"}),
            enabled: false,
            source: "local".into(),
            installed_at: now(),
        };
        s.upsert_plugin(&p).unwrap();
        s.set_plugin_enabled("plug_1", true).unwrap();
        assert!(s.list_plugins().unwrap()[0].enabled);

        let sk = SkillRecord {
            id: "skl_1".into(),
            name: "repomap".into(),
            path: "/skills/repomap".into(),
            description: "map".into(),
            source: "ecc".into(),
            enabled: true,
            tags: "code".into(),
            content_hash: "abc".into(),
            installed_at: now(),
        };
        s.upsert_skill(&sk).unwrap();
        assert_eq!(s.list_skills().unwrap().len(), 1);
        s.set_skill_enabled("repomap", false).unwrap();

        let f = FileRecord {
            id: "file_1".into(),
            name: "a.txt".into(),
            mime: "text/plain".into(),
            size: 5,
            sha256: "00".into(),
            path: "/tmp/a.txt".into(),
            meta: serde_json::json!({}),
            created_at: now(),
        };
        s.insert_file(&f).unwrap();
        assert!(s.get_file("file_1").unwrap().is_some());

        s.cache_search("h", "ddg", &serde_json::json!([{"t":"x"}]))
            .unwrap();
        assert!(s.cached_search("h", 60).unwrap().is_some());
        assert!(s.cached_search("h", -1).unwrap().is_none());
    }
}
