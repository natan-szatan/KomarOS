use std::time::Duration;

use komaros_core::resources::{GpuInfo, GpuVendor};
use serde::{Deserialize, Serialize};

use crate::util::{command_exists, run_command, truncate};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuDetection {
    pub gpus: Vec<GpuInfo>,
    pub probes: Vec<String>,
    pub notes: Vec<String>,
}

/// Detect GPUs and which compute APIs are actually available.
///
/// Every probe is a real command with a timeout. When a probe is missing the
/// GPU is still listed (from the OS listing) but `compute_backends` stays empty
/// and `problem` explains why, so the scheduler will not try to use it.
pub fn detect() -> GpuDetection {
    let mut detection = GpuDetection {
        gpus: vec![],
        probes: vec![],
        notes: vec![],
    };

    if command_exists("nvidia-smi") {
        detection.probes.push("nvidia-smi".into());
        match detect_nvidia() {
            Ok(mut gpus) => detection.gpus.append(&mut gpus),
            Err(note) => detection.notes.push(note),
        }
    }

    if command_exists("rocm-smi") {
        detection.probes.push("rocm-smi".into());
        match detect_amdgpu() {
            Ok(mut gpus) => detection.gpus.append(&mut gpus),
            Err(note) => detection.notes.push(note),
        }
    }

    // Fill gaps with what the OS reports, without inventing compute support.
    let os_gpus = detect_from_os();
    for os in os_gpus {
        let known = detection.gpus.iter().any(|g| {
            normalise(&g.name).contains(&normalise(&os.name))
                || normalise(&os.name).contains(&normalise(&g.name))
        });
        if !known {
            detection.gpus.push(os);
        }
    }

    // Mark the compute APIs we can prove are installed.
    let has_cuda_libs = command_exists("nvcc") || cfg!(windows) && command_exists("nvidia-smi");
    let has_rocm = std::path::Path::new("/opt/rocm").exists() || command_exists("hipcc");
    let has_vulkan = command_exists("vulkaninfo");
    for gpu in &mut detection.gpus {
        if gpu.compute_backends.is_empty() || gpu.compute_backends == ["none"] {
            let mut backends = vec![];
            match gpu.vendor {
                GpuVendor::Nvidia if gpu.problem.is_none() => backends.push("cuda".to_string()),
                GpuVendor::Amd if has_rocm => backends.push("rocm".to_string()),
                _ => {}
            }
            if has_vulkan {
                backends.push("vulkan".to_string());
            }
            if backends.is_empty() {
                backends.push("none".into());
            }
            gpu.compute_backends = backends;
        }
        if gpu.compute_backends.contains(&"cuda".to_string())
            && !has_cuda_libs
            && gpu.problem.is_none()
        {
            gpu.problem =
                Some("nvidia-smi works but the CUDA runtime for llama.cpp was not verified".into());
        }
    }
    detection
}

fn normalise(s: &str) -> String {
    s.to_ascii_lowercase()
        .replace("nvidia", "")
        .replace("corporation", "")
        .replace("advanced micro devices", "amd")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

fn detect_nvidia() -> std::result::Result<Vec<GpuInfo>, String> {
    let out = run_command(
        "nvidia-smi",
        &[
            "--query-gpu=index,name,memory.total,memory.used,utilization.gpu,temperature.gpu,driver_version,compute_cap",
            "--format=csv,noheader,nounits",
        ],
        Duration::from_secs(6),
    );
    if !out.success {
        return Err(format!("nvidia-smi failed: {}", truncate(&out.stderr, 300)));
    }
    let mut gpus = vec![];
    for line in out.stdout.lines() {
        let parts: Vec<&str> = line.split(',').map(str::trim).collect();
        if parts.len() < 7 {
            continue;
        }
        let num = |s: &str| s.parse::<u64>().unwrap_or(0);
        let flt = |s: &str| s.parse::<f32>().ok();
        gpus.push(GpuInfo {
            index: num(parts[0]) as u32,
            vendor: GpuVendor::Nvidia,
            name: parts[1].to_string(),
            driver_version: parts[6].to_string(),
            vram_total_mb: num(parts[2]),
            vram_used_mb: num(parts[3]),
            utilisation_percent: flt(parts[4]).unwrap_or(0.0),
            temperature_c: flt(parts[5]).filter(|t| *t > 0.0),
            compute_capability: parts
                .get(7)
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty()),
            compute_backends: vec!["cuda".into()],
            problem: None,
        });
    }
    if gpus.is_empty() {
        return Err("nvidia-smi reported no GPUs".into());
    }
    Ok(gpus)
}

fn detect_amdgpu() -> std::result::Result<Vec<GpuInfo>, String> {
    let out = run_command("rocm-smi", &["--json"], Duration::from_secs(8));
    if !out.success {
        return Err(format!("rocm-smi failed: {}", truncate(&out.stderr, 300)));
    }
    let value: serde_json::Value =
        serde_json::from_str(&out.stdout).map_err(|e| format!("rocm-smi JSON: {e}"))?;
    let mut gpus = vec![];
    if let Some(obj) = value.as_object() {
        for (key, card) in obj {
            if !key.starts_with("card") {
                continue;
            }
            let index = key.trim_start_matches("card").parse::<u32>().unwrap_or(0);
            let get = |needle: &str| -> Option<&str> {
                card.as_object()?.iter().find_map(|(k, v)| {
                    if k.to_ascii_lowercase().contains(needle) {
                        v.as_str()
                    } else {
                        None
                    }
                })
            };
            let name = get("card series")
                .or_else(|| get("product name"))
                .unwrap_or("AMD GPU")
                .to_string();
            let vram_total = get("vram total memory")
                .and_then(crate::util::first_number)
                .map(|b| (b / 1024.0 / 1024.0) as u64)
                .unwrap_or(0);
            let vram_used = get("vram total used")
                .and_then(crate::util::first_number)
                .map(|b| (b / 1024.0 / 1024.0) as u64)
                .unwrap_or(0);
            let util = get("gpu use")
                .and_then(crate::util::first_number)
                .unwrap_or(0.0) as f32;
            let temp = get("temperature")
                .and_then(crate::util::first_number)
                .map(|t| t as f32);
            gpus.push(GpuInfo {
                index,
                vendor: GpuVendor::Amd,
                name,
                driver_version: String::new(),
                vram_total_mb: vram_total,
                vram_used_mb: vram_used,
                utilisation_percent: util,
                temperature_c: temp.filter(|t| *t > 0.0),
                compute_capability: None,
                compute_backends: vec!["rocm".into()],
                problem: None,
            });
        }
    }
    if gpus.is_empty() {
        return Err("rocm-smi reported no cards".into());
    }
    Ok(gpus)
}

/// OS-level listing that works even without vendor utilities.
pub fn detect_from_os() -> Vec<GpuInfo> {
    let mut gpus = vec![];
    #[cfg(target_os = "windows")]
    {
        let script = "Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion,AdapterRAM | ConvertTo-Json -Compress";
        let out = run_command(
            "powershell",
            &["-NoProfile", "-NonInteractive", "-Command", script],
            Duration::from_secs(10),
        );
        if out.success {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&out.stdout) {
                let arr = value
                    .as_array()
                    .cloned()
                    .unwrap_or_else(|| vec![value.clone()]);
                for (i, item) in arr.iter().enumerate() {
                    let name = item
                        .get("Name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("GPU")
                        .to_string();
                    let vendor = vendor_from_name(&name);
                    let vram = item
                        .get("AdapterRAM")
                        .and_then(|v| v.as_u64())
                        .map(|b| b / 1024 / 1024)
                        .unwrap_or(0);
                    if name
                        .to_ascii_lowercase()
                        .contains("microsoft basic display")
                    {
                        continue;
                    }
                    gpus.push(GpuInfo {
                        index: i as u32,
                        vendor,
                        name,
                        driver_version: item
                            .get("DriverVersion")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string(),
                        vram_total_mb: vram,
                        vram_used_mb: 0,
                        utilisation_percent: 0.0,
                        temperature_c: None,
                        compute_capability: None,
                        compute_backends: vec![],
                        problem: Some(
                            "listed by Windows only; no vendor telemetry, compute support unverified"
                                .into(),
                        ),
                    });
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        let out = run_command("lspci", &["-mm"], Duration::from_secs(5));
        if out.success {
            for (i, line) in out.stdout.lines().enumerate() {
                let lower = line.to_ascii_lowercase();
                if !(lower.contains("vga")
                    || lower.contains("3d controller")
                    || lower.contains("display"))
                {
                    continue;
                }
                let name = line.split('"').nth(3).unwrap_or("GPU").to_string();
                let vendor = vendor_from_name(&name);
                gpus.push(GpuInfo {
                    index: i as u32,
                    vendor,
                    name,
                    driver_version: kernel_driver_for(&out.stdout, i).unwrap_or_default(),
                    vram_total_mb: 0,
                    vram_used_mb: 0,
                    utilisation_percent: 0.0,
                    temperature_c: None,
                    compute_capability: None,
                    compute_backends: vec![],
                    problem: Some(
                        "no vendor utility found (install nvidia-smi or rocm-smi)".into(),
                    ),
                });
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let out = run_command(
            "system_profiler",
            &["SPDisplaysDataType", "-json"],
            Duration::from_secs(15),
        );
        if out.success {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&out.stdout) {
                if let Some(arr) = value.get("SPDisplaysDataType").and_then(|v| v.as_array()) {
                    for (i, item) in arr.iter().enumerate() {
                        let name = item
                            .get("sppci_model")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Apple GPU")
                            .to_string();
                        gpus.push(GpuInfo {
                            index: i as u32,
                            vendor: GpuVendor::Apple,
                            name,
                            driver_version: String::new(),
                            vram_total_mb: 0,
                            vram_used_mb: 0,
                            utilisation_percent: 0.0,
                            temperature_c: None,
                            compute_capability: None,
                            compute_backends: vec!["metal".into()],
                            problem: Some(
                                "Apple GPUs share system memory; VRAM is the Metal working set"
                                    .into(),
                            ),
                        });
                    }
                }
            }
        }
    }
    gpus
}

#[cfg(target_os = "linux")]
fn kernel_driver_for(_lspci: &str, _index: usize) -> Option<String> {
    // `lspci -k` would be needed for the driver name; probing it separately
    // keeps the main listing fast.
    let out = run_command("lspci", &["-k"], Duration::from_secs(3));
    if !out.success {
        return None;
    }
    let mut current = String::new();
    for line in out.stdout.lines() {
        if !line.starts_with(char::is_whitespace) && !line.contains("Kernel driver in use") {
            if line.to_ascii_lowercase().contains("vga")
                || line.to_ascii_lowercase().contains("3d controller")
            {
                current = line.to_string();
            }
        }
        if line.contains("Kernel driver in use:") {
            return Some(
                line.split("Kernel driver in use:")
                    .nth(1)
                    .unwrap_or("")
                    .trim()
                    .to_string(),
            );
        }
        let _ = &current;
    }
    None
}

fn vendor_from_name(name: &str) -> GpuVendor {
    let n = name.to_ascii_lowercase();
    if n.contains("nvidia") || n.contains("geforce") || n.contains("quadro") || n.contains("tesla")
    {
        GpuVendor::Nvidia
    } else if n.contains("amd") || n.contains("radeon") || n.contains("ati ") {
        GpuVendor::Amd
    } else if n.contains("intel") || n.contains("arc ") || n.contains("iris") {
        GpuVendor::Intel
    } else if n.contains("apple") {
        GpuVendor::Apple
    } else {
        GpuVendor::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_detection() {
        assert_eq!(
            vendor_from_name("NVIDIA GeForce RTX 3060"),
            GpuVendor::Nvidia
        );
        assert_eq!(vendor_from_name("AMD Radeon RX 6800"), GpuVendor::Amd);
        assert_eq!(vendor_from_name("Intel Arc A770"), GpuVendor::Intel);
        assert_eq!(vendor_from_name("Apple M3 Max"), GpuVendor::Apple);
        assert_eq!(vendor_from_name("Matrox G200"), GpuVendor::Unknown);
    }

    #[test]
    fn detection_never_panics_and_is_honest() {
        let d = detect();
        for gpu in &d.gpus {
            assert!(
                !gpu.compute_backends.is_empty(),
                "backends must say something"
            );
            if gpu.problem.is_some() {
                assert!(!gpu.compute_backends.iter().any(|b| b == "cuda"));
            }
        }
    }
}
