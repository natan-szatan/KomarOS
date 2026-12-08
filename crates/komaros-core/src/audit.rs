use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::permissions::AccessLevel;

/// One audited operation. Written for every privileged tool call, agent run and
/// administrative change, as required by the security section of the design.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditRecord {
    pub at: String,
    pub actor: String,
    pub action: String,
    pub target: String,
    pub level: AccessLevel,
    pub allowed: bool,
    pub environment: String,
    pub detail: String,
    pub outcome: String,
}

impl AuditRecord {
    pub fn new(
        actor: impl Into<String>,
        action: impl Into<String>,
        target: impl Into<String>,
        level: AccessLevel,
        allowed: bool,
    ) -> Self {
        Self {
            at: Utc::now().to_rfc3339(),
            actor: actor.into(),
            action: action.into(),
            target: target.into(),
            level,
            allowed,
            environment: format!("{}/{}", std::env::consts::OS, std::env::consts::ARCH),
            detail: String::new(),
            outcome: if allowed { "allowed" } else { "denied" }.into(),
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn with_outcome(mut self, outcome: impl Into<String>) -> Self {
        self.outcome = outcome.into();
        self
    }
}

pub trait AuditSink: Send + Sync {
    fn record(&self, record: &AuditRecord);
}

/// Append-only JSON-lines audit file. Used before the database is open and as a
/// redundant trail on disk.
pub struct FileAudit {
    path: PathBuf,
    lock: Mutex<()>,
}

impl FileAudit {
    pub fn new(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Ok(Self {
            path,
            lock: Mutex::new(()),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn read_tail(&self, limit: usize) -> Result<Vec<AuditRecord>> {
        if !self.path.exists() {
            return Ok(vec![]);
        }
        let file = File::open(&self.path)?;
        let mut records: Vec<AuditRecord> = BufReader::new(file)
            .lines()
            .map_while(|l| l.ok())
            .filter_map(|line| serde_json::from_str(&line).ok())
            .collect();
        if records.len() > limit {
            records = records.split_off(records.len() - limit);
        }
        Ok(records)
    }
}

impl AuditSink for FileAudit {
    fn record(&self, record: &AuditRecord) {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let line = match serde_json::to_string(record) {
            Ok(l) => l,
            Err(_) => return,
        };
        if let Ok(mut f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// In-memory sink for tests and for builds without a writable data directory.
#[derive(Default)]
pub struct MemoryAudit {
    records: Mutex<Vec<AuditRecord>>,
}

impl MemoryAudit {
    pub fn snapshot(&self) -> Vec<AuditRecord> {
        self.records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl AuditSink for MemoryAudit {
    fn record(&self, record: &AuditRecord) {
        self.records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(record.clone());
    }
}

/// Fan-out sink so the same record reaches the database and the file.
pub struct FanoutAudit {
    sinks: Vec<Box<dyn AuditSink>>,
}

impl FanoutAudit {
    pub fn new(sinks: Vec<Box<dyn AuditSink>>) -> Self {
        Self { sinks }
    }
}

impl AuditSink for FanoutAudit {
    fn record(&self, record: &AuditRecord) {
        for sink in &self.sinks {
            sink.record(record);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_audit_appends_and_reads() {
        let dir = tempfile::tempdir().unwrap();
        let audit = FileAudit::new(dir.path().join("audit.jsonl")).unwrap();
        audit.record(&AuditRecord::new(
            "tester",
            "tool.run",
            "nmap",
            AccessLevel::Admin,
            true,
        ));
        audit.record(&AuditRecord::new(
            "tester",
            "disk.wipe",
            "/dev/sda",
            AccessLevel::Root,
            false,
        ));
        let tail = audit.read_tail(10).unwrap();
        assert_eq!(tail.len(), 2);
        assert_eq!(tail[1].target, "/dev/sda");
        assert!(!tail[1].allowed);
    }

    #[test]
    fn memory_sink_keeps_order() {
        let sink = MemoryAudit::default();
        sink.record(&AuditRecord::new("a", "x", "y", AccessLevel::User, true));
        assert_eq!(sink.snapshot().len(), 1);
    }
}
