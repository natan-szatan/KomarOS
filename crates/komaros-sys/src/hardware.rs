use std::time::Duration;

use komaros_core::resources::{
    CpuInfo, DiskInfo, InterfaceInfo, MemoryInfo, NetworkInfo, ResourceSnapshot,
};
use sysinfo::{Components, Disks, Networks, System};

use crate::gpu;
use crate::power;
use crate::tailscale;

/// Collect a full hardware snapshot. Every field is either measured or left at
/// its "unknown" default; nothing is padded with plausible-looking numbers.
pub fn snapshot() -> ResourceSnapshot {
    let mut sys = System::new_all();
    sys.refresh_all();
    // sysinfo needs a second sample for a meaningful global CPU reading; a short
    // sleep keeps the probe under 400 ms.
    std::thread::sleep(Duration::from_millis(250));
    sys.refresh_cpu_usage();

    let cpu = cpu_info(&sys);
    let memory = MemoryInfo {
        total_mb: sys.total_memory() / 1024 / 1024,
        used_mb: sys.used_memory() / 1024 / 1024,
        available_mb: sys.available_memory() / 1024 / 1024,
        swap_total_mb: sys.total_swap() / 1024 / 1024,
        swap_used_mb: sys.used_swap() / 1024 / 1024,
    };

    let disks = disk_info();
    let load = System::load_average();
    let network = NetworkInfo {
        interfaces: interface_info(),
        tailscale: Some(tailscale::status()),
    };
    let detection = gpu::detect();

    let mut snapshot = ResourceSnapshot {
        taken_at: chrono::Utc::now().to_rfc3339(),
        hostname: System::host_name().unwrap_or_else(|| "komaros".into()),
        os: format!(
            "{} {}",
            System::name().unwrap_or_else(|| std::env::consts::OS.into()),
            System::os_version().unwrap_or_default()
        )
        .trim()
        .to_string(),
        kernel: System::kernel_version().unwrap_or_default(),
        uptime_secs: System::uptime(),
        cpu,
        memory,
        gpus: detection.gpus,
        battery: power::read_battery(),
        disks,
        network,
        load_average: [load.one as f32, load.five as f32, load.fifteen as f32],
    };
    if snapshot.cpu.temperature_c.is_none() {
        snapshot.cpu.temperature_c = read_temperature();
    }
    snapshot
}

fn cpu_info(sys: &System) -> CpuInfo {
    let cpus = sys.cpus();
    let first = cpus.first();
    CpuInfo {
        model: first
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_default(),
        physical_cores: sys.physical_core_count().unwrap_or(cpus.len()),
        logical_cores: cpus.len(),
        simd: simd_features(),
        frequency_mhz: first.map(|c| c.frequency()).unwrap_or(0),
        usage_percent: sys.global_cpu_usage(),
        temperature_c: None,
    }
}

fn simd_features() -> Vec<String> {
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    {
        let mut f = vec![];
        if std::is_x86_feature_detected!("sse4.2") {
            f.push("sse4.2".to_string());
        }
        if std::is_x86_feature_detected!("avx") {
            f.push("avx".to_string());
        }
        if std::is_x86_feature_detected!("avx2") {
            f.push("avx2".to_string());
        }
        if std::is_x86_feature_detected!("fma") {
            f.push("fma".to_string());
        }
        if std::is_x86_feature_detected!("f16c") {
            f.push("f16c".to_string());
        }
        if std::is_x86_feature_detected!("avx512f") {
            f.push("avx512f".to_string());
        }
        f
    }
    #[cfg(target_arch = "aarch64")]
    {
        vec!["neon".to_string()]
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86", target_arch = "aarch64")))]
    {
        vec![]
    }
}

/// Best-effort temperature: sysinfo components first, then Linux thermal zones
/// and the NVMe/hwmon hints. Returns `None` when nothing reliable exists.
fn read_temperature() -> Option<f32> {
    let components = Components::new_with_refreshed_list();
    let max = components
        .iter()
        .filter_map(|c| c.temperature())
        .filter(|t| *t > 0.0 && *t < 150.0)
        .fold(None::<f32>, |acc, t| Some(acc.map_or(t, |a: f32| a.max(t))));
    if max.is_some() {
        return max;
    }
    #[cfg(target_os = "linux")]
    {
        let mut hottest: Option<f32> = None;
        for zone in 0..16 {
            let path = format!("/sys/class/thermal/thermal_zone{zone}/temp");
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(milli) = text.trim().parse::<f32>() {
                    let c = milli / 1000.0;
                    if c > 0.0 && c < 150.0 {
                        hottest = Some(hottest.map_or(c, |h: f32| h.max(c)));
                    }
                }
            }
        }
        return hottest;
    }
    #[allow(unreachable_code)]
    None
}

fn disk_info() -> Vec<DiskInfo> {
    let disks = Disks::new_with_refreshed_list();
    disks
        .iter()
        .map(|d| DiskInfo {
            name: d.name().to_string_lossy().to_string(),
            mount: d.mount_point().to_string_lossy().to_string(),
            total_mb: d.total_space() / 1024 / 1024,
            available_mb: d.available_space() / 1024 / 1024,
            removable: d.is_removable(),
            kind: format!("{:?}", d.kind()),
        })
        .collect()
}

fn interface_info() -> Vec<InterfaceInfo> {
    let networks = Networks::new_with_refreshed_list();
    let mut out = vec![];
    for (name, data) in networks.iter() {
        let addresses: Vec<String> = data
            .ip_networks()
            .iter()
            .map(|ip| format!("{}/{}", ip.addr, ip.prefix))
            .collect();
        if addresses.is_empty() {
            continue;
        }
        out.push(InterfaceInfo {
            name: name.clone(),
            addresses,
            up: data.total_received() > 0 || data.total_transmitted() > 0,
            speed_mbps: 0,
        });
    }
    out
}

/// A compact human-readable summary for the dashboard.
pub fn summary(snapshot: &ResourceSnapshot) -> serde_json::Value {
    serde_json::json!({
        "hostname": snapshot.hostname,
        "os": snapshot.os,
        "kernel": snapshot.kernel,
        "uptime_secs": snapshot.uptime_secs,
        "cpu": {
            "model": snapshot.cpu.model,
            "cores": snapshot.cpu.logical_cores,
            "usage_percent": snapshot.cpu.usage_percent,
            "temperature_c": snapshot.cpu.temperature_c,
            "simd": snapshot.cpu.simd,
        },
        "memory": snapshot.memory,
        "gpus": snapshot.gpus.iter().map(|g| serde_json::json!({
            "name": g.name,
            "vendor": g.vendor,
            "vram_total_mb": g.vram_total_mb,
            "vram_used_mb": g.vram_used_mb,
            "utilisation_percent": g.utilisation_percent,
            "temperature_c": g.temperature_c,
            "compute_backends": g.compute_backends,
            "problem": g.problem,
        })).collect::<Vec<_>>(),
        "battery": snapshot.battery,
        "disks": snapshot.disks.iter().map(|d| serde_json::json!({
            "name": d.name, "mount": d.mount, "total_mb": d.total_mb,
            "available_mb": d.available_mb, "removable": d.removable
        })).collect::<Vec<_>>(),
        "network": snapshot.network,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_has_measured_cpu_and_memory() {
        let s = snapshot();
        assert!(s.cpu.logical_cores >= 1);
        assert!(s.memory.total_mb > 0);
        assert!(s.memory.available_mb <= s.memory.total_mb);
        assert!(!s.hostname.is_empty());
        assert!(!s.os.is_empty());
    }

    #[test]
    fn summary_is_json_serialisable() {
        let s = snapshot();
        let value = summary(&s);
        assert!(value["cpu"]["cores"].as_u64().unwrap() >= 1);
        serde_json::to_string(&value).unwrap();
    }
}
