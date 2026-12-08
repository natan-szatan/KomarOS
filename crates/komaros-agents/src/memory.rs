use std::sync::Arc;

use komaros_ai::mock::hash_embedding;
use komaros_core::error::Result;
use komaros_store::{MemoryRecord, Store};
use serde::{Deserialize, Serialize};

/// Memory scopes used across the system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Scope {
    /// Conversation working memory, keyed by session.
    ShortTerm(String),
    /// Durable user preferences and facts.
    LongTerm,
    /// Knowledge tied to a repository.
    Project(String),
    /// Per-agent notes.
    Agent(String),
    /// Any other user-defined scope, stored verbatim.
    Custom(String),
}

impl Scope {
    pub fn as_key(&self) -> String {
        match self {
            Scope::ShortTerm(session) => format!("short:{session}"),
            Scope::LongTerm => "long".into(),
            Scope::Project(path) => format!("project:{path}"),
            Scope::Agent(name) => format!("agent:{name}"),
            Scope::Custom(raw) => raw.clone(),
        }
    }

    pub fn parse(raw: &str) -> Scope {
        match raw.split_once(':') {
            Some(("short", id)) => Scope::ShortTerm(id.to_string()),
            Some(("project", id)) => Scope::Project(id.to_string()),
            Some(("agent", id)) => Scope::Agent(id.to_string()),
            Some(("long", _)) | None if raw == "long" => Scope::LongTerm,
            _ => Scope::Custom(raw.to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryHit {
    #[serde(flatten)]
    pub record: MemoryRecord,
    /// Combined keyword + lexical-vector relevance, 0..1.
    pub score: f32,
    pub matched_by: String,
}

/// High-level memory API. Embeddings default to the local hashing vectoriser so
/// memory search works with no model and no network; callers can supply real
/// embeddings when an embedding backend is available.
pub struct MemoryFacade {
    store: Arc<Store>,
    dim: usize,
}

impl MemoryFacade {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store, dim: 64 }
    }

    pub fn with_dim(mut self, dim: usize) -> Self {
        self.dim = dim.clamp(16, 1024);
        self
    }

    pub fn remember(
        &self,
        scope: &Scope,
        key: &str,
        content: &str,
        tags: &[&str],
        importance: f64,
    ) -> Result<String> {
        let embedding = hash_embedding(content, self.dim);
        self.remember_with_embedding(scope, key, content, tags, importance, Some(&embedding))
    }

    pub fn remember_with_embedding(
        &self,
        scope: &Scope,
        key: &str,
        content: &str,
        tags: &[&str],
        importance: f64,
        embedding: Option<&[f32]>,
    ) -> Result<String> {
        self.store.memory_put(
            &komaros_core::ids::new_id("mem"),
            &scope.as_key(),
            key,
            content,
            &tags.join(","),
            importance.clamp(0.0, 1.0),
            embedding,
        )
    }

    pub fn get(&self, scope: &Scope, key: &str) -> Result<Option<MemoryRecord>> {
        self.store.memory_get(&scope.as_key(), key)
    }

    pub fn list(&self, scope: &Scope, limit: usize) -> Result<Vec<MemoryRecord>> {
        self.store.memory_list(&scope.as_key(), limit)
    }

    /// Hybrid search: FTS5 keyword hits and lexical-vector similarity, merged
    /// with a stable ordering and a reason for each hit.
    pub fn search(&self, scope: &Scope, query: &str, limit: usize) -> Result<Vec<MemoryHit>> {
        let key = scope.as_key();
        let keyword = self
            .store
            .memory_search(&key, query, limit)
            .unwrap_or_default();
        let embedding = hash_embedding(query, self.dim);
        let semantic = self
            .store
            .memory_semantic(&key, &embedding, limit)
            .unwrap_or_default();
        let mut hits: Vec<MemoryHit> = vec![];
        for record in keyword {
            hits.push(MemoryHit {
                record,
                score: 0.6,
                matched_by: "keyword".into(),
            });
        }
        for (record, similarity) in semantic {
            if similarity <= 0.05 {
                continue;
            }
            if let Some(existing) = hits.iter_mut().find(|h| h.record.id == record.id) {
                existing.score = (existing.score + similarity * 0.5).min(1.0);
                existing.matched_by = "keyword+vector".into();
            } else {
                hits.push(MemoryHit {
                    record,
                    score: similarity * 0.8,
                    matched_by: "vector".into(),
                });
            }
        }
        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits.truncate(limit.clamp(1, 50));
        Ok(hits)
    }

    pub fn forget(&self, scope: &Scope, key: &str) -> Result<bool> {
        self.store.memory_delete(&scope.as_key(), key)
    }

    pub fn scopes(&self) -> Result<Vec<(String, i64)>> {
        self.store.memory_scopes()
    }

    /// Compact a conversation into a short-term memory entry. Used before a
    /// long session is trimmed from the context window.
    pub fn summarise_session(&self, session: &str) -> Result<Option<String>> {
        let messages = self.store.list_messages(session, 200)?;
        if messages.is_empty() {
            return Ok(None);
        }
        let mut summary = String::new();
        for m in &messages {
            let content = m.content.trim().replace('\n', " ");
            if content.is_empty() {
                continue;
            }
            summary.push_str(&format!(
                "{}: {}\n",
                m.role,
                content.chars().take(240).collect::<String>()
            ));
            if summary.len() > 6000 {
                break;
            }
        }
        self.remember(
            &Scope::ShortTerm(session.to_string()),
            "summary",
            &summary,
            &["summary", "session"],
            0.5,
        )?;
        Ok(Some(summary))
    }

    /// A prompt-ready block of the most relevant memories for a task.
    pub fn context_block(&self, scopes: &[Scope], query: &str, max_chars: usize) -> Result<String> {
        let mut out = String::new();
        for scope in scopes {
            for hit in self.search(scope, query, 4)? {
                let line = format!(
                    "- [{}] {}: {}\n",
                    hit.record.scope,
                    hit.record.key,
                    hit.record.content.chars().take(400).collect::<String>()
                );
                if out.len() + line.len() > max_chars {
                    return Ok(out);
                }
                out.push_str(&line);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facade() -> (tempfile::TempDir, MemoryFacade) {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(dir.path().join("k.db")).unwrap());
        (dir, MemoryFacade::new(store))
    }

    #[test]
    fn remember_and_search_hybrid() {
        let (_dir, memory) = facade();
        let scope = Scope::Project("/tmp/project".into());
        memory
            .remember(
                &scope,
                "build",
                "build with cargo test --workspace",
                &["rust", "ci"],
                0.8,
            )
            .unwrap();
        memory
            .remember(
                &scope,
                "deploy",
                "deploy the server to Debian with systemd",
                &["ops"],
                0.6,
            )
            .unwrap();

        let hits = memory.search(&scope, "cargo build", 5).unwrap();
        assert!(!hits.is_empty());
        assert_eq!(hits[0].record.key, "build");
        assert!(hits[0].matched_by.contains("keyword") || hits[0].matched_by.contains("vector"));

        assert_eq!(memory.list(&scope, 10).unwrap().len(), 2);
        assert!(memory.get(&scope, "build").unwrap().is_some());
        assert!(memory.forget(&scope, "build").unwrap());
        assert_eq!(memory.list(&scope, 10).unwrap().len(), 1);
        assert_eq!(memory.scopes().unwrap().len(), 1);
    }

    #[test]
    fn scopes_roundtrip() {
        for scope in [
            Scope::ShortTerm("ses_1".into()),
            Scope::LongTerm,
            Scope::Project("/x".into()),
            Scope::Agent("coder".into()),
            Scope::Custom("research".into()),
        ] {
            assert_eq!(Scope::parse(&scope.as_key()), scope);
        }
        assert_eq!(Scope::parse("long"), Scope::LongTerm);
    }

    #[test]
    fn session_summary_is_stored() {
        let (_dir, memory) = facade();
        let store = memory.store.clone();
        store.create_session("ses_1", "T", "m", "main").unwrap();
        store
            .add_message(
                "m1",
                "ses_1",
                "user",
                "remember the build command",
                None,
                None,
                0,
            )
            .unwrap();
        let summary = memory.summarise_session("ses_1").unwrap().unwrap();
        assert!(summary.contains("build command"));
        assert!(memory
            .get(&Scope::ShortTerm("ses_1".into()), "summary")
            .unwrap()
            .is_some());
        assert!(memory.summarise_session("missing").unwrap().is_none());
    }

    #[test]
    fn context_block_respects_budget() {
        let (_dir, memory) = facade();
        let scope = Scope::LongTerm;
        for i in 0..10 {
            memory
                .remember(
                    &scope,
                    &format!("k{i}"),
                    &format!("fact number {i} about cargo"),
                    &[],
                    0.5,
                )
                .unwrap();
        }
        let block = memory.context_block(&[scope], "cargo", 200).unwrap();
        assert!(block.len() <= 220);
    }
}
