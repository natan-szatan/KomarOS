//! KomarOS multi-agent layer: roles, skills, hooks, orchestration and memory.
//!
//! The orchestrator treats every model reply as untrusted: plans are validated,
//! unknown agents fall back to the roster, and nothing is executed by the model
//! itself. Tool execution remains a separate, permissioned operation.

pub mod brain;
pub mod hooks;
pub mod memory;
pub mod orchestrator;
pub mod roles;
pub mod skills;

pub use brain::{Brain, BrainReply, RegistryBrain, ScriptedBrain};
pub use hooks::{HookConfig, HookEvent, HookOutcome};
pub use memory::{MemoryFacade, MemoryHit, Scope};
pub use orchestrator::{
    NoopSink, Orchestrator, PlanStep, ProgressSink, StageReport, StepResult, TaskReport,
    TaskRequest,
};
pub use roles::{default_agents, AgentSpec};
pub use skills::Skill;
