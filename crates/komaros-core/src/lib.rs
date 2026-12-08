//! KomarOS Core: configuration, paths, permissions, secrets, events and shared errors.
//!
//! Every other crate depends on this one. Keep it free of OS- or backend-specific
//! dependencies so that the same core runs on Linux, on Windows and inside the
//! server package.

pub mod audit;
pub mod auth;
pub mod config;
pub mod error;
pub mod events;
pub mod ids;
pub mod logging;
pub mod paths;
pub mod permissions;
pub mod resources;
pub mod secrets;

pub use error::{KomarError, Result};
pub use permissions::AccessLevel;

/// Version of the shared core, reported by the API and the CLI.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Product family name.
pub const PRODUCT: &str = "KomarOS";
