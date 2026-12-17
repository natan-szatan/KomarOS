use std::collections::HashMap;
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

    // Mark the compute APIs we can prove are installed. Vulkan is only claimed
    // for GPUs that actually match a non-software Vulkan device; the presence
    // of vulkaninfo alone (often with only llvmpipe) is not enough.
    let has_cuda_libs = command_exists("nvcc") || cfg!(windows) && command_exists("nvidia-smi");
    let has_rocm = std::path::Path::new("/opt/rocm").exists() || command_exists("hipcc");
    let vulkan_names = vulkan_hardware_devices();
    if command_exists("vulkaninfo") {
        detection.probes.push("vulkaninfo".into());
    }
    if vulkan_names.is_empty() {
        detection
            .notes
            .push("no hardware Vulkan device found (llvmpipe/software only or vulkaninfo missing)".into());
    } else {
        detection.notes.push(format!(
            "hardware Vulkan devices: {}",
            vulkan_names.join(", ")
        ));
    }
    for gpu in &mut detection.gpus {
        if gpu.compute_backends.is_empty() || gpu.compute_backends == ["none"] {
            let mut backends = vec![];
            match gpu.vendor {
                GpuVendor::Nvidia if gpu.problem.is_none() => backends.push("cuda".to_string()),
                GpuVendor::Amd if has_rocm => backends.push("rocm".to_string()),
                _ => {}
            }
            gpu.compute_backends = backends;
        }
        if vulkan_matches_gpu(gpu, &vulkan_names)
            && !gpu.compute_backends.iter().any(|b| b == "vulkan")
        {
            gpu.compute_backends.push("vulkan".to_string());
        }
        gpu.compute_backends.retain(|b| !b.is_empty());
        if gpu.compute_backends.is_empty() {
            gpu.compute_backends.push("none".into());
        }
        if gpu.compute_backends.contains(&"cuda".to_string())
            && !has_cuda_libs
            && gpu.problem.is_none()
        {
            gpu.problem =
                Some("nvidia-smi works but the CUDA runtime for llama.cpp was not verified".into());
        }
        if gpu.compute_backends == ["none"] && gpu.problem.is_none() {
            gpu.problem = Some(match gpu.vendor {
                GpuVendor::Intel => {
                    "no hardware Vulkan device matched this Intel GPU; install mesa-vulkan-drivers and firmware-intel-graphics".into()
                }
                GpuVendor::Amd => {
                    "no usable Vulkan/ROCm device matched this AMD GPU; install firmware-amd-graphics and mesa-vulkan-drivers".into()
                }
                GpuVendor::Nvidia => {
                    "NVIDIA GPU detected but no CUDA/Vulkan backend is usable".into()
                }
                _ => "no usable compute backend detected".into(),
            });
        }
    }
    detection
}

fn vulkan_hardware_devices() -> Vec<String> {
    if !command_exists("vulkaninfo") {
        return vec![];
    }
    let out = run_command("vulkaninfo", &["--summary"], Duration::from_secs(8));
    if !out.success {
        return vec![];
    }
    let mut names: Vec<String> = vec![];
    for line in out.stdout.lines() {
        let Some((_, rest)) = line.split_once("deviceName") else {
            continue;
        };
        let Some((_, value)) = rest.split_once('=') else {
            continue;
        };
        let name = value.trim();
        if name.is_empty() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if ["llvmpipe", "swiftshader", "lavapipe", "software", "null"]
            .iter()
            .any(|software| lower.contains(software))
        {
            continue;
        }
        if !names.iter().any(|existing| existing == name) {
            names.push(name.to_string());
        }
    }
    names
}

fn vulkan_matches_gpu(gpu: &GpuInfo, vulkan_names: &[String]) -> bool {
    if vulkan_names.is_empty() {
        return false;
    }
    let stop = [
        "intel",
        "amd",
        "nvidia",
        "corporation",
        "advanced",
        "micro",
        "devices",
        "inc",
        "ati",
        "graphics",
        "controller",
        "compatible",
        "display",
        "vga",
        "3d",
        "llc",
        "technologies",
        "radeon",
        "geforce",
        "series",
    ];
    let lower_name = gpu.name.to_ascii_lowercase();
    let tokens: Vec<&str> = lower_name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() >= 2 && !stop.contains(t))
        .collect();
    if !tokens.is_empty()
        && vulkan_names.iter().any(|device| {
            let device_lower = device.to_ascii_lowercase();
            tokens.iter().any(|token| device_lower.contains(token))
        })
    {
        return true;
    }
    // Fallback for generic names: match by vendor only when exactly one
    // hardware Vulkan device of that vendor is present.
    let keys: &[&str] = match gpu.vendor {
        GpuVendor::Intel => &["intel"],
        GpuVendor::Amd => &["amd", "radeon", "ati"],
        GpuVendor::Nvidia => &["nvidia", "geforce", "quadro"],
        _ => return false,
    };
    let matching = vulkan_names
        .iter()
        .filter(|device| {
            let device_lower = device.to_ascii_lowercase();
            keys.iter().any(|key| device_lower.contains(key))
        })
        .count();
    matching == 1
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
        let out = run_command("lspci", &["-D", "-mm"], Duration::from_secs(5));
        if out.success {
            let drivers = lspci_drivers();
            for (i, entry) in parse_lspci_entries(&out.stdout).into_iter().enumerate() {
                if !is_gpu_class(&entry.class) {
                    continue;
                }
                let short_vendor = short_vendor_name(&entry.vendor);
                let name = compose_gpu_name(&short_vendor, &entry.device);
                let vendor = vendor_from_name(&format!("{} {}", entry.vendor, entry.device));
                let driver = drivers.get(&entry.slot).cloned().unwrap_or_default();
                gpus.push(GpuInfo {
                    index: i as u32,
                    vendor,
                    name,
                    driver_version: driver,
                    vram_total_mb: read_vram_mb(&entry.slot),
                    vram_used_mb: 0,
                    utilisation_percent: 0.0,
                    temperature_c: None,
                    compute_capability: None,
                    compute_backends: vec![],
                    problem: None,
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct LspciEntry {
    slot: String,
    class: String,
    vendor: String,
    device: String,
}

fn parse_lspci_entries(output: &str) -> Vec<LspciEntry> {
    let mut entries = vec![];
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(first_quote) = line.find('"') else {
            continue;
        };
        let slot = line[..first_quote].trim().to_string();
        let fields: Vec<&str> = line
            .split('"')
            .enumerate()
            .filter(|(index, _)| index % 2 == 1)
            .map(|(_, value)| value)
            .collect();
        if fields.len() < 3 {
            continue;
        }
        entries.push(LspciEntry {
            slot,
            class: fields[0].trim().to_string(),
            vendor: fields[1].trim().to_string(),
            device: fields[2].trim().to_string(),
        });
    }
    entries
}

fn parse_lspci_driver_output(output: &str) -> HashMap<String, String> {
    let mut drivers = HashMap::new();
    let mut current = String::new();
    for line in output.lines() {
        if !line.starts_with(char::is_whitespace) && !line.trim().is_empty() {
            current = line
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
            continue;
        }
        if let Some((_, driver)) = line.split_once("Kernel driver in use:") {
            if !current.is_empty() {
                drivers.insert(current.clone(), driver.trim().to_string());
            }
        }
    }
    drivers
}

#[cfg(target_os = "linux")]
fn lspci_drivers() -> HashMap<String, String> {
    let out = run_command("lspci", &["-D", "-k"], Duration::from_secs(5));
    if out.success {
        parse_lspci_driver_output(&out.stdout)
    } else {
        HashMap::new()
    }
}

fn is_gpu_class(class: &str) -> bool {
    let lower = class.to_ascii_lowercase();
    lower.contains("vga") || lower.contains("3d controller") || lower.contains("display")
}

fn short_vendor_name(vendor: &str) -> String {
    let lower = vendor.to_ascii_lowercase();
    if lower.contains("intel") {
        "Intel".into()
    } else if lower.contains("advanced micro devices")
        || lower.contains("amd")
        || lower.contains("ati")
    {
        "AMD".into()
    } else if lower.contains("nvidia") {
        "NVIDIA".into()
    } else {
        vendor.trim().to_string()
    }
}

fn compose_gpu_name(short_vendor: &str, device: &str) -> String {
    let device = device.trim();
    if device.is_empty() {
        return short_vendor.to_string();
    }
    let lower = device.to_ascii_lowercase();
    if lower.starts_with("intel")
        || lower.starts_with("amd")
        || lower.starts_with("nvidia")
        || lower.starts_with("radeon")
        || lower.starts_with("geforce")
    {
        if lower.starts_with("radeon") && short_vendor == "AMD" {
            return format!("AMD {device}");
        }
        return device.to_string();
    }
    format!("{short_vendor} {device}")
}

#[cfg(target_os = "linux")]
fn read_vram_mb(slot: &str) -> u64 {
    let path = format!("/sys/bus/pci/devices/{slot}/mem_info_vram_total");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(|bytes| bytes / (1024 * 1024))
        .unwrap_or(0)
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
    fn lspci_mm_parses_device_names_not_vendors() {
        let sample = concat!(
            "0000:00:02.0 \"VGA compatible controller\" \"Intel Corporation\" \"HD Graphics 5500\" -r09 \"Lenovo\" \"ThinkPad\"\n",
            "0000:01:00.0 \"Display controller\" \"Advanced Micro Devices, Inc. [AMD/ATI]\" \"Radeon R5 M330\" -r01 \"Lenovo\" \"ThinkPad\"\n",
            "0000:00:1f.3 \"Audio device\" \"Intel Corporation\" \"Broadwell-U Audio Controller\"\n"
        );
        let entries = parse_lspci_entries(sample);
        assert_eq!(entries.len(), 3);
        let gpus: Vec<_> = entries
            .iter()
            .filter(|entry| is_gpu_class(&entry.class))
            .map(|entry| {
                compose_gpu_name(&short_vendor_name(&entry.vendor), &entry.device)
            })
            .collect();
        assert_eq!(
            gpus,
            vec!["Intel HD Graphics 5500", "AMD Radeon R5 M330"]
        );
        let drivers = parse_lspci_driver_output(
            "0000:00:02.0 VGA compatible controller: Intel\n\tKernel driver in use: i915\n0000:01:00.0 Display controller: AMD\n\tKernel driver in use: radeon\n",
        );
        assert_eq!(drivers.get("0000:00:02.0").map(String::as_str), Some("i915"));
        assert_eq!(drivers.get("0000:01:00.0").map(String::as_str), Some("radeon"));
    }

    #[test]
    fn vulkan_matching_ignores_software_devices() {
        let intel = GpuInfo {
            name: "Intel HD Graphics 5500".into(),
            vendor: GpuVendor::Intel,
            ..GpuInfo::default()
        };
        let amd = GpuInfo {
            name: "AMD Radeon R5 M330".into(),
            vendor: GpuVendor::Amd,
            ..GpuInfo::default()
        };
        assert!(vulkan_matches_gpu(
            &intel,
            &["Intel(R) HD Graphics 5500 (BDW GT2)".into()]
        ));
        assert!(!vulkan_matches_gpu(
            &amd,
            &["Intel(R) HD Graphics 5500 (BDW GT2)".into()]
        ));
        assert!(vulkan_matches_gpu(
            &amd,
            &["AMD Radeon R5 M330 (RADV OLAND)".into()]
        ));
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
