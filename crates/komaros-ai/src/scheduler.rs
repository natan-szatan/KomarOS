//! Compute scheduling: decide where a model runs and how many resources it may
//! take. The planner is pure so it can be tested against synthetic hardware.
//!
//! It is intentionally conservative: it never promises more than the detected
//! hardware can do, and it reports *why* it fell back.

use komaros_core::resources::{GpuInfo, ResourceSnapshot};
use serde::{Deserialize, Serialize};

use crate::types::ComputeMode;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DevicePlan {
    /// Everything on the CPU.
    Cpu { threads: usize },
    /// All layers on one GPU.
    Gpu {
        gpu_index: u32,
        gpu_name: String,
        layers: u32,
        threads: usize,
    },
    /// Some layers on the GPU, the rest on the CPU.
    Hybrid {
        gpu_index: u32,
        gpu_name: String,
        gpu_layers: u32,
        total_layers: u32,
        threads: usize,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRequirement {
    pub model: String,
    /// Resident memory needed by the weights and runtime overhead.
    pub ram_mb: u64,
    /// VRAM needed if every layer is offloaded.
    pub vram_mb: u64,
    pub context_tokens: u32,
    /// Transformer depth, when known; 32 is a safe default for small LMs.
    pub layers: u32,
}

impl ModelRequirement {
    pub fn new(model: impl Into<String>, ram_mb: u64, vram_mb: u64) -> Self {
        Self {
            model: model.into(),
            ram_mb,
            vram_mb,
            context_tokens: 8192,
            layers: 32,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub requested_mode: ComputeMode,
    pub effective_mode: ComputeMode,
    pub device: DevicePlan,
    pub feasible: bool,
    pub reason: String,
    pub warnings: Vec<String>,
}

/// Inputs that are not part of the snapshot but influence the decision.
#[derive(Debug, Clone)]
pub struct PlannerPolicy {
    pub reserve_ram_mb: u64,
    pub max_temperature_c: f32,
    pub max_threads: usize,
    /// Keep one core free for the OS on machines with <= 4 cores.
    pub keep_ui_responsive: bool,
}

impl Default for PlannerPolicy {
    fn default() -> Self {
        Self {
            reserve_ram_mb: 1024,
            max_temperature_c: 95.0,
            max_threads: 0,
            keep_ui_responsive: true,
        }
    }
}

fn threads_for(snapshot: &ResourceSnapshot, policy: &PlannerPolicy, battery_saver: bool) -> usize {
    let logical = snapshot.cpu.logical_cores.max(1);
    let mut threads = if policy.max_threads > 0 {
        logical.min(policy.max_threads)
    } else {
        logical
    };
    if policy.keep_ui_responsive && threads > 2 {
        threads -= 1;
    }
    if battery_saver {
        threads = (threads / 2).max(1);
    }
    threads.max(1)
}

fn best_gpu(snapshot: &ResourceSnapshot) -> Option<&GpuInfo> {
    snapshot
        .gpus
        .iter()
        .filter(|g| {
            g.compute_backends.iter().any(|b| b != "none")
                && g.vram_total_mb > 0
                && g.problem.is_none()
        })
        .max_by_key(|g| g.vram_total_mb.saturating_sub(g.vram_used_mb))
}

fn free_vram(gpu: &GpuInfo) -> u64 {
    gpu.vram_total_mb.saturating_sub(gpu.vram_used_mb)
}

/// Choose a device for one model.
pub fn plan(
    requested: ComputeMode,
    snapshot: &ResourceSnapshot,
    need: &ModelRequirement,
    policy: &PlannerPolicy,
) -> Plan {
    let mut warnings = vec![];
    let battery_saver = snapshot.is_laptop_on_battery() && snapshot.battery.percent < 40.0;
    if snapshot.is_laptop_on_battery() {
        warnings.push(format!(
            "running on battery ({:.0}%), generation will be throttled",
            snapshot.battery.percent
        ));
    }

    let hottest = snapshot.hottest_celsius();
    let overheated = hottest > 0.0 && hottest >= policy.max_temperature_c;
    if overheated {
        warnings.push(format!(
            "temperature {hottest:.0}°C is at or above the {:.0}°C limit",
            policy.max_temperature_c
        ));
    }

    let available_for_model = snapshot
        .memory
        .available_mb
        .saturating_sub(policy.reserve_ram_mb);
    let ram_ok = available_for_model >= need.ram_mb;
    if !ram_ok {
        warnings.push(format!(
            "model needs about {} MB RAM but only {} MB are safely available",
            need.ram_mb, available_for_model
        ));
    }

    let threads = threads_for(snapshot, policy, battery_saver);
    let gpu = best_gpu(snapshot);

    let cpu_plan = DevicePlan::Cpu { threads };
    let mode = if requested == ComputeMode::Auto {
        ComputeMode::Auto
    } else {
        requested
    };

    // Overheating forces CPU with reduced threads regardless of the request.
    if overheated {
        let reduced = (threads / 2).max(1);
        return Plan {
            requested_mode: mode,
            effective_mode: ComputeMode::CpuOnly,
            device: DevicePlan::Cpu { threads: reduced },
            feasible: ram_ok,
            reason: "thermal limit reached; falling back to CPU and halving threads".into(),
            warnings,
        };
    }

    match requested {
        ComputeMode::CpuOnly => Plan {
            requested_mode: mode,
            effective_mode: ComputeMode::CpuOnly,
            device: cpu_plan,
            feasible: ram_ok,
            reason: "CPU_ONLY requested".into(),
            warnings,
        },
        ComputeMode::GpuOnly => match gpu {
            None => Plan {
                requested_mode: mode,
                effective_mode: ComputeMode::CpuOnly,
                device: cpu_plan,
                feasible: ram_ok,
                reason: "GPU_ONLY requested but no usable GPU was detected; running on CPU".into(),
                warnings,
            },
            Some(g) if free_vram(g) < need.vram_mb => {
                warnings.push(format!(
                    "GPU {} has {} MB free, model wants {} MB",
                    g.name,
                    free_vram(g),
                    need.vram_mb
                ));
                Plan {
                    requested_mode: mode,
                    effective_mode: ComputeMode::Hybrid,
                    device: partial_offload(g, need, threads, &mut warnings),
                    feasible: ram_ok || free_vram(g) > 0,
                    reason: "GPU_ONLY requested but VRAM is too small; offloading what fits".into(),
                    warnings,
                }
            }
            Some(g) => Plan {
                requested_mode: mode,
                effective_mode: ComputeMode::GpuOnly,
                device: DevicePlan::Gpu {
                    gpu_index: g.index,
                    gpu_name: g.name.clone(),
                    layers: need.layers,
                    threads,
                },
                feasible: true,
                reason: format!("model fits in {} MB of VRAM", free_vram(g)),
                warnings,
            },
        },
        ComputeMode::Hybrid => match gpu {
            None => Plan {
                requested_mode: mode,
                effective_mode: ComputeMode::CpuOnly,
                device: cpu_plan,
                feasible: ram_ok,
                reason: "HYBRID requested but no usable GPU was detected; running on CPU".into(),
                warnings,
            },
            Some(g) => Plan {
                requested_mode: mode,
                effective_mode: ComputeMode::Hybrid,
                device: partial_offload(g, need, threads, &mut warnings),
                feasible: ram_ok,
                reason: "split layers between GPU and CPU".into(),
                warnings,
            },
        },
        ComputeMode::Auto => match gpu {
            Some(g) if free_vram(g) >= need.vram_mb => Plan {
                requested_mode: mode,
                effective_mode: ComputeMode::GpuOnly,
                device: DevicePlan::Gpu {
                    gpu_index: g.index,
                    gpu_name: g.name.clone(),
                    layers: need.layers,
                    threads,
                },
                feasible: true,
                reason: format!(
                    "AUTO: {} has {} MB free, enough for the whole model",
                    g.name,
                    free_vram(g)
                ),
                warnings,
            },
            Some(g) if free_vram(g) >= 512 => Plan {
                requested_mode: mode,
                effective_mode: ComputeMode::Hybrid,
                device: partial_offload(g, need, threads, &mut warnings),
                feasible: ram_ok,
                reason: "AUTO: partial GPU offload, rest on CPU".into(),
                warnings,
            },
            _ => Plan {
                requested_mode: mode,
                effective_mode: ComputeMode::CpuOnly,
                device: cpu_plan,
                feasible: ram_ok,
                reason: if gpu.is_some() {
                    "AUTO: GPU has too little free VRAM; using CPU".into()
                } else {
                    "AUTO: no usable GPU; using CPU".into()
                },
                warnings,
            },
        },
    }
}

fn partial_offload(
    gpu: &GpuInfo,
    need: &ModelRequirement,
    threads: usize,
    warnings: &mut Vec<String>,
) -> DevicePlan {
    let free = free_vram(gpu);
    let per_layer = (need.vram_mb / need.layers.max(1) as u64).max(1);
    // Leave 256 MB headroom for the compositor and the runtime.
    let usable = free.saturating_sub(256);
    let layers = (usable / per_layer).min(need.layers as u64) as u32;
    if layers == 0 {
        warnings.push(format!(
            "not enough free VRAM on {} to offload even one layer",
            gpu.name
        ));
        return DevicePlan::Cpu { threads };
    }
    if layers < need.layers {
        warnings.push(format!(
            "offloading {layers}/{} layers; context and the rest of the model stay in RAM",
            need.layers
        ));
    }
    DevicePlan::Hybrid {
        gpu_index: gpu.index,
        gpu_name: gpu.name.clone(),
        gpu_layers: layers,
        total_layers: need.layers,
        threads,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komaros_core::resources::{BatteryInfo, CpuInfo, GpuVendor, MemoryInfo};

    fn snapshot(
        ram_available: u64,
        battery: Option<f32>,
        gpu_vram: Option<u64>,
    ) -> ResourceSnapshot {
        ResourceSnapshot {
            cpu: CpuInfo {
                logical_cores: 8,
                physical_cores: 8,
                ..Default::default()
            },
            memory: MemoryInfo {
                total_mb: 16_384,
                available_mb: ram_available,
                ..Default::default()
            },
            battery: match battery {
                Some(p) => BatteryInfo {
                    present: true,
                    percent: p,
                    charging: false,
                    ..Default::default()
                },
                None => BatteryInfo::default(),
            },
            gpus: gpu_vram
                .map(|vram| {
                    vec![GpuInfo {
                        index: 0,
                        vendor: GpuVendor::Nvidia,
                        name: "RTX test".into(),
                        vram_total_mb: vram,
                        vram_used_mb: 512,
                        compute_backends: vec!["cuda".into()],
                        ..Default::default()
                    }]
                })
                .unwrap_or_default(),
            ..Default::default()
        }
    }

    #[test]
    fn auto_uses_gpu_when_it_fits() {
        let snap = snapshot(12_000, None, Some(8_192));
        let need = ModelRequirement::new("m", 3_000, 3_000);
        let p = plan(ComputeMode::Auto, &snap, &need, &PlannerPolicy::default());
        assert!(matches!(p.device, DevicePlan::Gpu { .. }));
        assert!(p.feasible);
    }

    #[test]
    fn auto_falls_back_to_cpu_without_gpu() {
        let snap = snapshot(12_000, None, None);
        let p = plan(
            ComputeMode::Auto,
            &snapshot(12_000, None, None),
            &ModelRequirement::new("m", 2000, 2000),
            &PlannerPolicy::default(),
        );
        assert!(matches!(p.device, DevicePlan::Cpu { .. }));
        assert!(p.reason.contains("no usable GPU"));
        let _ = snap;
    }

    #[test]
    fn hybrid_offloads_part_of_a_too_big_model() {
        let snap = snapshot(16_000, None, Some(4_096));
        let need = ModelRequirement::new("m", 8_000, 8_000);
        let p = plan(ComputeMode::Hybrid, &snap, &need, &PlannerPolicy::default());
        match p.device {
            DevicePlan::Hybrid {
                gpu_layers,
                total_layers,
                ..
            } => {
                assert!(gpu_layers > 0 && gpu_layers < total_layers);
            }
            other => panic!("expected hybrid, got {other:?}"),
        }
    }

    #[test]
    fn gpu_only_falls_back_when_vram_is_short() {
        let snap = snapshot(16_000, None, Some(2_048));
        let p = plan(
            ComputeMode::GpuOnly,
            &snap,
            &ModelRequirement::new("m", 8_000, 8_000),
            &PlannerPolicy::default(),
        );
        assert_ne!(p.effective_mode, ComputeMode::GpuOnly);
        assert!(p
            .warnings
            .iter()
            .any(|w| w.contains("offloading") || w.contains("VRAM")));
    }

    #[test]
    fn battery_reduces_threads() {
        let snap = snapshot(12_000, Some(25.0), None);
        let p = plan(
            ComputeMode::CpuOnly,
            &snap,
            &ModelRequirement::new("m", 1000, 0),
            &PlannerPolicy::default(),
        );
        match p.device {
            DevicePlan::Cpu { threads } => assert!(threads <= 3, "threads = {threads}"),
            _ => panic!("expected CPU"),
        }
    }

    #[test]
    fn thermal_guard_forces_cpu() {
        let mut snap = snapshot(12_000, None, Some(16_384));
        snap.cpu.temperature_c = Some(99.0);
        let p = plan(
            ComputeMode::Auto,
            &snap,
            &ModelRequirement::new("m", 1000, 1000),
            &PlannerPolicy::default(),
        );
        assert_eq!(p.effective_mode, ComputeMode::CpuOnly);
        assert!(p.reason.contains("thermal"));
    }

    #[test]
    fn insufficient_ram_is_reported_not_hidden() {
        let snap = snapshot(1_200, None, None);
        let p = plan(
            ComputeMode::CpuOnly,
            &snap,
            &ModelRequirement::new("m", 8_000, 0),
            &PlannerPolicy::default(),
        );
        assert!(!p.feasible);
        assert!(p.warnings.iter().any(|w| w.contains("RAM")));
    }
}
