//! Shared hardware snapshot types.
//!
//! `komaros-sys` produces them, `komaros-ai` and the scheduler consume them.
//! Keeping the types in the core avoids a dependency cycle between the two.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CpuInfo {
    pub model: String,
    pub physical_cores: usize,
    pub logical_cores: usize,
    /// SIMD feature flags detected at runtime (avx2, avx512f, fma, neon, ...).
    pub simd: Vec<String>,
    pub frequency_mhz: u64,
    pub usage_percent: f32,
    pub temperature_c: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MemoryInfo {
    pub total_mb: u64,
    pub used_mb: u64,
    pub available_mb: u64,
    pub swap_total_mb: u64,
    pub swap_used_mb: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Apple,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuInfo {
    pub index: u32,
    pub vendor: GpuVendor,
    pub name: String,
    pub driver_version: String,
    pub vram_total_mb: u64,
    pub vram_used_mb: u64,
    pub utilisation_percent: f32,
    pub temperature_c: Option<f32>,
    pub compute_capability: Option<String>,
    /// Backends that can actually use this GPU, from what was detected.
    pub compute_backends: Vec<String>,
    pub problem: Option<String>,
}

impl Default for GpuInfo {
    fn default() -> Self {
        Self {
            index: 0,
            vendor: GpuVendor::Unknown,
            name: "unknown".into(),
            driver_version: String::new(),
            vram_total_mb: 0,
            vram_used_mb: 0,
            utilisation_percent: 0.0,
            temperature_c: None,
            compute_capability: None,
            compute_backends: vec![],
            problem: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryInfo {
    pub present: bool,
    pub percent: f32,
    pub charging: bool,
    pub time_to_empty_min: Option<u32>,
    pub power_draw_w: Option<f32>,
    pub temperature_c: Option<f32>,
    pub health_percent: Option<f32>,
}

impl Default for BatteryInfo {
    fn default() -> Self {
        Self {
            present: false,
            percent: 100.0,
            charging: true,
            time_to_empty_min: None,
            power_draw_w: None,
            temperature_c: None,
            health_percent: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub total_mb: u64,
    pub available_mb: u64,
    pub removable: bool,
    pub kind: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetworkInfo {
    pub interfaces: Vec<InterfaceInfo>,
    pub tailscale: Option<TailscaleInfo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InterfaceInfo {
    pub name: String,
    pub addresses: Vec<String>,
    pub up: bool,
    pub speed_mbps: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TailscaleInfo {
    pub installed: bool,
    pub running: bool,
    pub ipv4: Option<String>,
    pub hostname: Option<String>,
    pub tailnet: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResourceSnapshot {
    pub taken_at: String,
    pub hostname: String,
    pub os: String,
    pub kernel: String,
    pub uptime_secs: u64,
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub gpus: Vec<GpuInfo>,
    pub battery: BatteryInfo,
    pub disks: Vec<DiskInfo>,
    pub network: NetworkInfo,
    pub load_average: [f32; 3],
}

impl ResourceSnapshot {
    /// Usable VRAM across all GPUs that have a working compute backend.
    pub fn usable_vram_mb(&self) -> u64 {
        self.gpus
            .iter()
            .filter(|g| g.compute_backends.iter().any(|b| b != "none"))
            .map(|g| g.vram_total_mb.saturating_sub(g.vram_used_mb))
            .sum()
    }

    pub fn is_laptop_on_battery(&self) -> bool {
        self.battery.present && !self.battery.charging
    }

    pub fn hottest_celsius(&self) -> f32 {
        let cpu = self.cpu.temperature_c.unwrap_or(0.0);
        self.gpus
            .iter()
            .filter_map(|g| g.temperature_c)
            .fold(cpu, f32::max)
    }
}
