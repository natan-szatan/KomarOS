//! KomarOS system layer: hardware discovery, GPU/driver management, power,
//! Tailscale, services, backups, updates and benchmarking.
//!
//! Everything here is measured from the host. When a probe is unavailable the
//! result says so instead of inventing a value.

pub mod backup;
pub mod benchmark;
pub mod driver;
pub mod gpu;
pub mod hardware;
pub mod power;
pub mod server_power;
pub mod services;
pub mod tailscale;
pub mod updates;
pub mod util;

pub use hardware::{snapshot, summary};
pub use power::{PowerAction, PowerDecision, PowerManager, PowerProfile, Thresholds};
