//! KomarOS tool layer: catalog, permissioned execution, Kali groups, plugins,
//! document extraction, web search and OCR.

pub mod catalog;
pub mod documents;
pub mod manager;
pub mod ocr;
pub mod plugins;
pub mod search;

/// Reuse the system crate's bounded command runner so every module applies the
/// same timeout and output handling.
pub use komaros_sys::util;

pub use catalog::{Category, ToolSpec, CATALOG};
pub use manager::{
    detect_package_manager, ExecutionRequest, ExecutionResult, InstallPlan, ToolManager, ToolStatus,
};
pub use plugins::{PluginCallResult, PluginKind, PluginManifest};
