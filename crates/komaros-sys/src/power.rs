use std::time::Duration;

use komaros_core::config::PowerConfig;
use komaros_core::resources::BatteryInfo;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
use crate::util::first_number;
use crate::util::run_command;

/// Read the battery from the OS. Never guesses: `present=false` when no battery
/// object exists, which is the normal case on servers.
pub fn read_battery() -> BatteryInfo {
    #[cfg(target_os = "linux")]
    {
        return read_battery_linux();
    }
    #[cfg(target_os = "windows")]
    {
        return read_battery_windows();
    }
    #[cfg(target_os = "macos")]
    {
        return read_battery_macos();
    }
    #[allow(unreachable_code)]
    BatteryInfo::default()
}

#[cfg(target_os = "linux")]
fn read_battery_linux() -> BatteryInfo {
    let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
        return BatteryInfo::default();
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("BAT") {
            continue;
        }
        let base = entry.path();
        let read = |file: &str| -> Option<String> {
            std::fs::read_to_string(base.join(file))
                .ok()
                .map(|s| s.trim().to_string())
        };
        let percent = read("capacity")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.0);
        let status = read("status").unwrap_or_default().to_ascii_lowercase();
        let charging = status.contains("charging") || status.contains("full");
        let power_now_uw = read("power_now").and_then(|v| v.parse::<f64>().ok());
        let current_ua = read("current_now").and_then(|v| v.parse::<f64>().ok());
        let voltage_uv = read("voltage_now").and_then(|v| v.parse::<f64>().ok());
        let power_w = power_now_uw
            .map(|uw| (uw / 1_000_000.0) as f32)
            .or_else(|| match (current_ua, voltage_uv) {
                (Some(i), Some(v)) => Some(((i.abs() * v) / 1e12) as f32),
                _ => None,
            });
        let energy_now = read("energy_now").and_then(|v| v.parse::<f64>().ok());
        let energy_full = read("energy_full").and_then(|v| v.parse::<f64>().ok());
        let health = match (
            read("energy_full").and_then(|v| v.parse::<f64>().ok()),
            read("energy_full_design").and_then(|v| v.parse::<f64>().ok()),
        ) {
            (Some(full), Some(design)) if design > 0.0 => Some((full / design * 100.0) as f32),
            _ => None,
        };
        let time_to_empty = match (energy_now, power_now_uw) {
            (Some(e), Some(p)) if p > 0.0 && !charging => Some((e / p * 60.0) as u32),
            _ => None,
        };
        return BatteryInfo {
            present: true,
            percent,
            charging,
            time_to_empty_min: time_to_empty,
            power_draw_w: power_w,
            temperature_c: read("temp")
                .and_then(|v| v.parse::<f32>().ok())
                .map(|t| t / 10.0)
                .filter(|t| *t > 0.0 && *t < 100.0),
            health_percent: health,
        };
    }
    BatteryInfo::default()
}

#[cfg(target_os = "windows")]
fn read_battery_windows() -> BatteryInfo {
    let script = "Get-CimInstance Win32_Battery | Select-Object EstimatedChargeRemaining,BatteryStatus,EstimatedRunTime | ConvertTo-Json -Compress";
    let out = run_command(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
        Duration::from_secs(8),
    );
    if !out.success || out.stdout.trim().is_empty() {
        return BatteryInfo::default();
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&out.stdout) else {
        return BatteryInfo::default();
    };
    let item = value
        .as_array()
        .and_then(|a| a.first().cloned())
        .unwrap_or(value);
    let percent = item
        .get("EstimatedChargeRemaining")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0) as f32;
    let status = item
        .get("BatteryStatus")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    // 2 = AC power, 1 = discharging, 6/7/8/9 = charging variants.
    let charging = matches!(status, 2 | 6 | 7 | 8 | 9);
    let runtime = item
        .get("EstimatedRunTime")
        .and_then(|v| v.as_u64())
        .filter(|v| *v > 0 && *v < 71_582)
        .map(|v| v as u32);
    BatteryInfo {
        present: true,
        percent,
        charging,
        time_to_empty_min: runtime,
        power_draw_w: None,
        temperature_c: None,
        health_percent: None,
    }
}

#[cfg(target_os = "macos")]
fn read_battery_macos() -> BatteryInfo {
    let out = run_command("pmset", &["-g", "batt"], Duration::from_secs(5));
    if !out.success {
        return BatteryInfo::default();
    }
    let line = out.stdout.lines().find(|l| l.contains('%')).unwrap_or("");
    let percent = first_number(line).unwrap_or(0.0) as f32;
    let charging = line.contains("charging") || line.contains("charged");
    BatteryInfo {
        present: !line.is_empty(),
        percent,
        charging,
        time_to_empty_min: line
            .split("remaining present:")
            .nth(1)
            .and_then(|s| s.split(':').next())
            .and_then(|h| h.trim().parse::<u32>().ok())
            .map(|h| h * 60),
        ..Default::default()
    }
}

/// Power profiles, ordered from least to most restrictive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PowerProfile {
    Normal,
    Eco,
    Saver,
    Conserve,
    Critical,
}

impl PowerProfile {
    pub fn as_str(self) -> &'static str {
        match self {
            PowerProfile::Normal => "normal",
            PowerProfile::Eco => "eco",
            PowerProfile::Saver => "saver",
            PowerProfile::Conserve => "conserve",
            PowerProfile::Critical => "critical",
        }
    }

    pub fn from_str_loose(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "normal" => PowerProfile::Normal,
            "eco" => PowerProfile::Eco,
            "saver" => PowerProfile::Saver,
            "conserve" => PowerProfile::Conserve,
            "critical" => PowerProfile::Critical,
            _ => return None,
        })
    }

    /// What the system does at this profile. The daemon executes these; the
    /// manager only decides.
    pub fn actions(self) -> Vec<PowerAction> {
        match self {
            PowerProfile::Normal => vec![PowerAction::ResumeJobs],
            PowerProfile::Eco => vec![PowerAction::ReduceAgents(2)],
            PowerProfile::Saver => vec![PowerAction::ReduceAgents(1), PowerAction::PauseHeavyJobs],
            PowerProfile::Conserve => vec![
                PowerAction::ReduceAgents(1),
                PowerAction::PauseHeavyJobs,
                PowerAction::UnloadIdleModels,
            ],
            PowerProfile::Critical => vec![
                PowerAction::PauseHeavyJobs,
                PowerAction::UnloadAllModels,
                PowerAction::StopOptionalServices,
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PowerAction {
    ReduceAgents(usize),
    PauseHeavyJobs,
    UnloadIdleModels,
    UnloadAllModels,
    StopOptionalServices,
    ResumeJobs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerDecision {
    pub profile: PowerProfile,
    pub previous: PowerProfile,
    pub changed: bool,
    pub actions: Vec<PowerAction>,
    pub reasons: Vec<String>,
    pub battery: BatteryInfo,
    pub thresholds: Thresholds,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Thresholds {
    pub normal: f32,
    pub saver: f32,
    pub conserve: f32,
    pub critical: f32,
    pub shutdown: f32,
}

impl From<&PowerConfig> for Thresholds {
    fn from(c: &PowerConfig) -> Self {
        Self {
            normal: c.normal_percent as f32,
            saver: c.saver_percent as f32,
            conserve: c.conserve_percent as f32,
            critical: c.critical_percent as f32,
            shutdown: c.shutdown_percent as f32,
        }
    }
}

impl Thresholds {
    /// Classify a battery percentage.
    pub fn classify(&self, percent: f32) -> PowerProfile {
        if percent >= self.normal {
            PowerProfile::Normal
        } else if percent >= self.saver {
            PowerProfile::Eco
        } else if percent >= self.conserve {
            PowerProfile::Saver
        } else if percent >= self.critical {
            PowerProfile::Conserve
        } else {
            PowerProfile::Critical
        }
    }
}

/// Stateful power manager with hysteresis so a battery hovering at a threshold
/// does not flap services on and off.
pub struct PowerManager {
    pub thresholds: Thresholds,
    profile: PowerProfile,
    last_battery: BatteryInfo,
    hysteresis: f32,
    last_change: Option<chrono::DateTime<chrono::Utc>>,
}

impl PowerManager {
    pub fn new(thresholds: Thresholds) -> Self {
        Self {
            thresholds,
            profile: PowerProfile::Normal,
            last_battery: BatteryInfo::default(),
            hysteresis: 2.0,
            last_change: None,
        }
    }

    pub fn profile(&self) -> PowerProfile {
        self.profile
    }

    pub fn last_battery(&self) -> &BatteryInfo {
        &self.last_battery
    }

    pub fn last_change(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        self.last_change
    }

    /// Feed a fresh reading and return the decision for this tick.
    pub fn update(&mut self, battery: BatteryInfo) -> PowerDecision {
        let previous = self.profile;
        let mut reasons = vec![];

        if !battery.present {
            reasons.push("no battery detected; assuming mains power".into());
            self.profile = PowerProfile::Normal;
        } else if battery.charging {
            reasons.push(format!("on AC power, battery at {:.0}%", battery.percent));
            self.profile = PowerProfile::Normal;
        } else {
            let target = self.thresholds.classify(battery.percent);
            // Hysteresis: adopting a *less* restrictive profile requires 2%
            // above the band edge; a more restrictive one applies immediately,
            // because protecting the battery must not wait.
            if target > self.profile {
                self.profile = target;
                reasons.push(format!(
                    "battery {:.0}% below {:.0}%",
                    battery.percent,
                    self.thresholds_for(previous)
                ));
            } else if target < self.profile
                && battery.percent >= self.thresholds_for(target) + self.hysteresis
            {
                self.profile = target;
                reasons.push(format!("battery recovered to {:.0}%", battery.percent));
            }
            if reasons.is_empty() {
                reasons.push(format!(
                    "battery {:.0}%, profile unchanged",
                    battery.percent
                ));
            }
        }

        let changed = self.profile != previous;
        if changed {
            self.last_change = Some(chrono::Utc::now());
            tracing::info!(
                from = previous.as_str(),
                to = self.profile.as_str(),
                "power profile changed"
            );
        }
        self.last_battery = battery.clone();
        PowerDecision {
            profile: self.profile,
            previous,
            changed,
            actions: if changed {
                self.profile.actions()
            } else {
                vec![]
            },
            reasons,
            battery,
            thresholds: self.thresholds,
        }
    }

    fn thresholds_for(&self, profile: PowerProfile) -> f32 {
        match profile {
            PowerProfile::Normal => self.thresholds.normal,
            PowerProfile::Eco => self.thresholds.saver,
            PowerProfile::Saver => self.thresholds.conserve,
            PowerProfile::Conserve => self.thresholds.critical,
            PowerProfile::Critical => 0.0,
        }
    }

    /// Should the machine shut down? Never true unless the operator configured a
    /// non-zero shutdown threshold and the battery is below it while discharging.
    pub fn should_shutdown(&self, battery: &BatteryInfo) -> bool {
        self.thresholds.shutdown > 0.0
            && battery.present
            && !battery.charging
            && battery.percent <= self.thresholds.shutdown
    }
}

/// Text description of what a profile stops, used by the UI and audit log.
pub fn describe_profile(profile: PowerProfile) -> &'static str {
    match profile {
        PowerProfile::Normal => "all services enabled, models may load",
        PowerProfile::Eco => "limited parallelism, lighter background work",
        PowerProfile::Saver => "one agent at a time, heavy jobs paused",
        PowerProfile::Conserve => "heavy AI stopped, idle models unloaded",
        PowerProfile::Critical => "heavy AI stopped, all models unloaded, optional services off",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battery(percent: f32, charging: bool) -> BatteryInfo {
        BatteryInfo {
            present: true,
            percent,
            charging,
            ..Default::default()
        }
    }

    fn thresholds() -> Thresholds {
        Thresholds {
            normal: 60.0,
            saver: 40.0,
            conserve: 25.0,
            critical: 15.0,
            shutdown: 0.0,
        }
    }

    #[test]
    fn classification_bands() {
        let t = thresholds();
        assert_eq!(t.classify(95.0), PowerProfile::Normal);
        assert_eq!(t.classify(60.0), PowerProfile::Normal);
        assert_eq!(t.classify(59.0), PowerProfile::Eco);
        assert_eq!(t.classify(40.0), PowerProfile::Eco);
        assert_eq!(t.classify(39.0), PowerProfile::Saver);
        assert_eq!(t.classify(25.0), PowerProfile::Saver);
        assert_eq!(t.classify(24.0), PowerProfile::Conserve);
        assert_eq!(t.classify(15.0), PowerProfile::Conserve);
        assert_eq!(t.classify(14.0), PowerProfile::Critical);
        assert_eq!(t.classify(0.0), PowerProfile::Critical);
    }

    #[test]
    fn critical_unloads_models_and_stops_services() {
        let actions = PowerProfile::Critical.actions();
        assert!(actions.contains(&PowerAction::UnloadAllModels));
        assert!(actions.contains(&PowerAction::StopOptionalServices));
    }

    #[test]
    fn manager_escalates_down_and_resumes_on_ac() {
        let mut m = PowerManager::new(thresholds());
        let d = m.update(battery(55.0, false));
        assert_eq!(d.profile, PowerProfile::Eco);
        assert!(d.changed);

        let d = m.update(battery(52.0, false));
        assert!(!d.changed, "no flapping inside a band");

        let d = m.update(battery(30.0, false));
        assert_eq!(d.profile, PowerProfile::Saver);
        assert!(d.changed);

        let d = m.update(battery(10.0, false));
        assert_eq!(d.profile, PowerProfile::Critical);
        assert!(d.actions.contains(&PowerAction::UnloadAllModels));

        let d = m.update(battery(12.0, true));
        assert_eq!(d.profile, PowerProfile::Normal);
        assert!(d.actions.contains(&PowerAction::ResumeJobs));
    }

    #[test]
    fn hysteresis_prevents_upward_flapping() {
        let mut m = PowerManager::new(thresholds());
        m.update(battery(39.0, false)); // Saver
        assert_eq!(m.profile(), PowerProfile::Saver);
        // 40.5 would classify as Eco, but we need threshold + 2% to go back up.
        let d = m.update(battery(40.5, false));
        assert_eq!(d.profile, PowerProfile::Saver);
        let d = m.update(battery(42.5, false));
        assert_eq!(d.profile, PowerProfile::Eco);
    }

    #[test]
    fn no_battery_means_mains() {
        let mut m = PowerManager::new(thresholds());
        let d = m.update(BatteryInfo::default());
        assert_eq!(d.profile, PowerProfile::Normal);
        assert!(d.reasons[0].contains("no battery"));
    }

    #[test]
    fn shutdown_requires_explicit_threshold() {
        let mut t = thresholds();
        let m = PowerManager::new(t);
        assert!(!m.should_shutdown(&battery(1.0, false)));
        t.shutdown = 5.0;
        let m = PowerManager::new(t);
        assert!(m.should_shutdown(&battery(4.0, false)));
        assert!(!m.should_shutdown(&battery(4.0, true)));
    }

    #[test]
    fn read_battery_is_safe_on_any_host() {
        let b = read_battery();
        if b.present {
            assert!((0.0..=100.0).contains(&b.percent));
        }
    }
}
