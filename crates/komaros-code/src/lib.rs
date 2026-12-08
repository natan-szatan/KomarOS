//! KomarOS Code Intelligence: repository indexing, architecture maps, impact
//! analysis, safe edits, test execution and Git.
//!
//! Provenance is explicit everywhere: an import edge is `extracted` only when
//! the parser saw it, with a `file:line` evidence string.

pub mod edit;
pub mod git;
pub mod impact;
pub mod index;
pub mod map;
pub mod testrun;

pub use index::{index, read_file, RepoIndex, Symbol};
pub use map::{ArchMap, Edge, Node};
pub use util as _util;

/// Re-export the bounded command runner used by git and tests.
pub use komaros_sys::util;

pub use impact::ImpactReport;
pub use testrun::{TestPlan, TestRun};
