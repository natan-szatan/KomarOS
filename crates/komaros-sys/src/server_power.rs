//! Server Edition battery model and policy.
//!
//! Values come from `/sys/class/power_supply`; anything the hardware does not
//! expose stays `None`. The policy has eight bands, immediate escalation,
//! hysteresis on recovery and explicit shutdown/cancel rules.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::util::run_command;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BatteryReading {
    pub present: bool,
    pub percent: Option<f32>,
    pub status: Option<String>,
    pub ac_online: Option<bool>,
    pub charging: bool,
    pub voltage_v: Option<f32>,
    pub current_a: Option<f32>,
    pub power_w: Option<f32>,
    pub temperature_c: Option<f32>,
    pub capacity_design_mah: Option<f32>,
    pub capacity_full_mah: Option<f32>,
    pub capacity_now_mah: Option<f32>,
    pub energy_design_wh: Option<f32>,
    pub energy_full_wh: Option<f32>,
    pub energy_now_wh: Option<f32>,
    pub health_percent: Option<f32>,
    pub time_to_empty_min: Option<u32>,
    pub time_to_full_min: Option<u32>,
    pub cycle_count: Option<u32>,
    pub unavailable: Vec<String>,
}

impl BatteryReading {
    pub fn unavailable_fields(&mut self) {
        self.unavailable.clear();
        let mut add = |name: &str, missing: bool| {
            if missing {
                self.unavailable.push(name.to_string());
            }
        };
        add("percent", self.percent.is_none());
        add("status", self.status.is_none());
        add("ac_online", self.ac_online.is_none());
        add("voltage_v", self.voltage_v.is_none());
        add("current_a", self.current_a.is_none());
        add("power_w", self.power_w.is_none());
        add("temperature_c", self.temperature_c.is_none());
        add("capacity_design_mah", self.capacity_design_mah.is_none());
        add("capacity_full_mah", self.capacity_full_mah.is_none());
        add("capacity_now_mah", self.capacity_now_mah.is_none());
        add("health_percent", self.health_percent.is_none());
        add("time_to_empty_min", self.time_to_empty_min.is_none());
        add("time_to_full_min", self.time_to_full_min.is_none());
        add("cycle_count", self.cycle_count.is_none());
    }
}

#[cfg(target_os = "linux")]
fn read_trim(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(target_os = "linux")]
fn read_f(path: &Path) -> Option<f32> {
    read_trim(path).and_then(|v| v.parse::<f32>().ok())
}

#[cfg(target_os = "linux")]
fn read_i(path: &Path) -> Option<u32> {
    read_trim(path).and_then(|v| v.parse::<u32>().ok())
}

#[cfg(target_os = "linux")]
pub fn read_battery_full() -> BatteryReading {
    let mut out = BatteryReading::default();
    let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
        out.unavailable_fields();
        return out;
    };

    let mut ac_online: Option<bool> = None;
    for entry in entries.flatten() {
        let base = entry.path();
        let kind = read_trim(&base.join("type")).unwrap_or_default();
        if kind.eq_ignore_ascii_case("mains") || kind.eq_ignore_ascii_case("usb") {
            if let Some(v) = read_i(&base.join("online")) {
                let on = v > 0;
                ac_online = Some(ac_online.unwrap_or(false) || on);
            }
            continue;
        }
        if !kind.eq_ignore_ascii_case("battery") {
            continue;
        }
        out.present = true;
        out.percent = read_f(&base.join("capacity"));
        out.status = read_trim(&base.join("status"));
        let status_l = out.status.as_deref().unwrap_or("").to_ascii_lowercase();
        out.charging = status_l.contains("charging") || status_l.contains("full");

        let voltage_uv = read_f(&base.join("voltage_now"));
        let current_ua = read_f(&base.join("current_now"));
        let power_uw = read_f(&base.join("power_now"));
        out.voltage_v = voltage_uv.map(|v| v / 1_000_000.0);
        out.current_a = current_ua.map(|i| i / 1_000_000.0);
        out.power_w =
            power_uw
                .map(|p| p / 1_000_000.0)
                .or_else(|| match (voltage_uv, current_ua) {
                    (Some(v), Some(i)) => Some((v * i.abs()) / 1e12),
                    _ => None,
                });

        out.temperature_c = read_f(&base.join("temp")).and_then(|t| {
            let t = if t > 200.0 { t / 10.0 } else { t };
            (t > 0.0 && t < 100.0).then_some(t)
        });

        let charge_design = read_f(&base.join("charge_full_design"));
        let charge_full = read_f(&base.join("charge_full"));
        let charge_now = read_f(&base.join("charge_now"));
        let energy_design = read_f(&base.join("energy_full_design"));
        let energy_full = read_f(&base.join("energy_full"));
        let energy_now = read_f(&base.join("energy_now"));
        out.capacity_design_mah = charge_design.map(|v| v / 1000.0);
        out.capacity_full_mah = charge_full.map(|v| v / 1000.0);
        out.capacity_now_mah = charge_now.map(|v| v / 1000.0);
        out.energy_design_wh = energy_design.map(|v| v / 1_000_000.0);
        out.energy_full_wh = energy_full.map(|v| v / 1_000_000.0);
        out.energy_now_wh = energy_now.map(|v| v / 1_000_000.0);

        let (full, design) = match (charge_full, charge_design) {
            (Some(f), Some(d)) if d > 0.0 => (Some(f), Some(d)),
            _ => match (energy_full, energy_design) {
                (Some(f), Some(d)) if d > 0.0 => (Some(f), Some(d)),
                _ => (None, None),
            },
        };
        out.health_percent = match (full, design) {
            (Some(f), Some(d)) if d > 0.0 => Some((f / d * 100.0).clamp(0.0, 100.0)),
            _ => None,
        };

        let now_energy = energy_now.or(charge_now);
        let full_energy = energy_full.or(charge_full);
        let rate = power_uw.or_else(|| match (voltage_uv, current_ua) {
            (Some(v), Some(i)) => Some(v * i.abs()),
            _ => None,
        });
        if let (Some(now), Some(rate)) = (now_energy, rate) {
            if rate > 0.0 {
                let hours = now / rate;
                let mins = (hours * 60.0) as u32;
                if out.charging {
                    if let Some(full) = full_energy {
                        out.time_to_full_min = Some((((full - now).max(0.0) / rate) * 60.0) as u32);
                    }
                } else {
                    out.time_to_empty_min = Some(mins);
                }
            }
        }
        if out.time_to_full_min.is_none() {
            out.time_to_full_min = read_i(&base.join("time_to_full_now"));
        }
        out.cycle_count = read_i(&base.join("cycle_count"));
        if let Some(p) = out.percent {
            out.percent = Some(p.clamp(0.0, 100.0));
        }
        break;
    }
    out.ac_online = ac_online.or_else(|| {
        if out.present {
            Some(
                out.charging
                    && !out
                        .status
                        .as_deref()
                        .unwrap_or("")
                        .eq_ignore_ascii_case("discharging"),
            )
        } else {
            None
        }
    });
    out.unavailable_fields();
    out
}

#[cfg(not(target_os = "linux"))]
pub fn read_battery_full() -> BatteryReading {
    let mut out = BatteryReading::default();
    let info = crate::power::read_battery();
    out.present = info.present;
    out.percent = info.present.then_some(info.percent);
    out.charging = info.present && info.charging;
    out.power_w = info.power_draw_w;
    out.temperature_c = info.temperature_c;
    out.health_percent = info.health_percent;
    out.time_to_empty_min = info.time_to_empty_min;
    out.status = info.present.then(|| {
        if info.charging {
            "Charging"
        } else {
            "Discharging"
        }
        .to_string()
    });
    out.ac_online = info.present.then_some(info.charging);
    out.unavailable_fields();
    out
}

/// Runs a system command with a short timeout; every failure is reported, never
/// hidden. Used by the battery manager for optional sensors.
pub fn probe_command(program: &str, args: &[&str]) -> (bool, String) {
    let out = run_command(program, args, Duration::from_secs(5));
    (out.success, out.stdout)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatteryLevel {
    Normal,
    Save,
    Conserve,
    Low,
    Critical,
    GpuStop,
    Emergency,
    Shutdown,
}

impl BatteryLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            BatteryLevel::Normal => "normal",
            BatteryLevel::Save => "save",
            BatteryLevel::Conserve => "conserve",
            BatteryLevel::Low => "low",
            BatteryLevel::Critical => "critical",
            BatteryLevel::GpuStop => "gpu_stop",
            BatteryLevel::Emergency => "emergency",
            BatteryLevel::Shutdown => "shutdown",
        }
    }

    pub fn profile_label(self) -> &'static str {
        match self {
            BatteryLevel::Normal => "Normalny",
            BatteryLevel::Save => "Oszczędzanie energii",
            BatteryLevel::Conserve => "Tryb oszczędny",
            BatteryLevel::Low => "Tryb niski",
            BatteryLevel::Critical => "Tryb krytyczny",
            BatteryLevel::GpuStop => "Zatrzymanie GPU Chat",
            BatteryLevel::Emergency => "Tryb awaryjny",
            BatteryLevel::Shutdown => "Natychmiastowe wyłączenie",
        }
    }

    pub fn allowed_gpu(self) -> bool {
        self <= BatteryLevel::Critical
    }

    pub fn allowed_images(self) -> bool {
        self <= BatteryLevel::Conserve
    }

    pub fn allowed_cpu(self) -> bool {
        self != BatteryLevel::Shutdown
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BatteryPolicy {
    pub normal_min: u8,
    pub save_min: u8,
    pub conserve_min: u8,
    pub low_min: u8,
    pub critical_min: u8,
    pub gpu_stop_min: u8,
    pub emergency_min: u8,
    pub shutdown_min: u8,
    pub restore_percent: u8,
    pub hysteresis: f32,
    pub warning_delay_secs: u64,
    pub emergency_shutdown_secs: u64,
    pub immediate_shutdown_secs: u64,
    pub shutdown_enabled: bool,
    pub cancel_shutdown_on_ac: bool,
    pub gpu_service: String,
    pub cpu_service: String,
    pub background_services: Vec<String>,
}

impl Default for BatteryPolicy {
    fn default() -> Self {
        Self {
            normal_min: 61,
            save_min: 41,
            conserve_min: 31,
            low_min: 21,
            critical_min: 16,
            gpu_stop_min: 11,
            emergency_min: 6,
            shutdown_min: 0,
            restore_percent: 40,
            hysteresis: 2.0,
            warning_delay_secs: 120,
            emergency_shutdown_secs: 120,
            immediate_shutdown_secs: 30,
            shutdown_enabled: true,
            cancel_shutdown_on_ac: true,
            gpu_service: "komaros-ai-gpu.service".into(),
            cpu_service: "komaros-ai-cpu.service".into(),
            background_services: vec![
                "komaros-agent-gpu.service".into(),
                "komaros-code-runner.service".into(),
            ],
        }
    }
}

impl BatteryPolicy {
    pub fn validate(&self) -> Result<(), String> {
        let ordered = [
            ("normal_min", self.normal_min),
            ("save_min", self.save_min),
            ("conserve_min", self.conserve_min),
            ("low_min", self.low_min),
            ("critical_min", self.critical_min),
            ("gpu_stop_min", self.gpu_stop_min),
            ("emergency_min", self.emergency_min),
        ];
        for w in ordered.windows(2) {
            if w[0].1 <= w[1].1 {
                return Err(format!(
                    "{} ({}) must be greater than {} ({})",
                    w[0].0, w[0].1, w[1].0, w[1].1
                ));
            }
        }
        if self.hysteresis < 0.0 || self.hysteresis > 20.0 {
            return Err("hysteresis must be between 0 and 20".into());
        }
        Ok(())
    }

    pub fn classify(&self, percent: f32) -> BatteryLevel {
        let p = percent.round() as i32;
        if p >= self.normal_min as i32 {
            BatteryLevel::Normal
        } else if p >= self.save_min as i32 {
            BatteryLevel::Save
        } else if p >= self.conserve_min as i32 {
            BatteryLevel::Conserve
        } else if p >= self.low_min as i32 {
            BatteryLevel::Low
        } else if p >= self.critical_min as i32 {
            BatteryLevel::Critical
        } else if p >= self.gpu_stop_min as i32 {
            BatteryLevel::GpuStop
        } else if p >= self.emergency_min as i32 {
            BatteryLevel::Emergency
        } else {
            BatteryLevel::Shutdown
        }
    }

    /// Minimum percentage required to recover *up* to the given level with
    /// hysteresis applied after falling below its lower bound.
    fn recovery_floor(&self, level: BatteryLevel) -> f32 {
        let base = match level {
            BatteryLevel::Normal => self.normal_min as f32,
            BatteryLevel::Save => self.save_min as f32,
            BatteryLevel::Conserve => self.conserve_min as f32,
            BatteryLevel::Low => self.low_min as f32,
            BatteryLevel::Critical => self.critical_min as f32,
            BatteryLevel::GpuStop => self.gpu_stop_min as f32,
            BatteryLevel::Emergency => self.emergency_min as f32,
            BatteryLevel::Shutdown => 0.0,
        };
        base + self.hysteresis
    }

    /// Next lower threshold shown on the display.
    pub fn next_threshold(&self, level: BatteryLevel) -> u8 {
        match level {
            BatteryLevel::Normal => self.normal_min,
            BatteryLevel::Save => self.save_min,
            BatteryLevel::Conserve => self.conserve_min,
            BatteryLevel::Low => self.low_min,
            BatteryLevel::Critical => self.critical_min,
            BatteryLevel::GpuStop => self.gpu_stop_min,
            BatteryLevel::Emergency => self.emergency_min,
            BatteryLevel::Shutdown => 0,
        }
    }
}

pub fn load_policy(path: &Path) -> BatteryPolicy {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| toml::from_str::<BatteryPolicy>(&s).ok())
        .filter(|p| p.validate().is_ok())
        .unwrap_or_default()
}

pub fn save_policy(path: &Path, policy: &BatteryPolicy) -> Result<(), String> {
    policy.validate()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = toml::to_string_pretty(policy).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryEvent {
    pub timestamp: String,
    pub kind: String,
    pub percent: Option<f32>,
    pub ac_online: Option<bool>,
    pub reason: String,
    pub services: Vec<String>,
    pub planned_action: String,
    pub action_in_secs: Option<u64>,
    pub status: String,
}

impl BatteryEvent {
    pub fn new(
        kind: impl Into<String>,
        reading: &BatteryReading,
        reason: impl Into<String>,
        services: Vec<String>,
        planned_action: impl Into<String>,
        action_in_secs: Option<u64>,
    ) -> Self {
        Self {
            timestamp: chrono::Utc::now().to_rfc3339(),
            kind: kind.into(),
            percent: reading.percent,
            ac_online: reading.ac_online,
            reason: reason.into(),
            services,
            planned_action: planned_action.into(),
            action_in_secs,
            status: "pending".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryDecision {
    pub level: BatteryLevel,
    pub previous: BatteryLevel,
    pub changed: bool,
    pub reading: BatteryReading,
    pub ac_changed: Option<bool>,
    pub events: Vec<BatteryEvent>,
    pub actions: Vec<String>,
}

pub struct BatteryController {
    policy: BatteryPolicy,
    level: BatteryLevel,
    last_ac: Option<bool>,
    last_percent: Option<f32>,
    shutdown_scheduled: bool,
    shutdown_deadline: Option<chrono::DateTime<chrono::Utc>>,
}

impl BatteryController {
    pub fn new(policy: BatteryPolicy) -> Self {
        Self {
            policy,
            level: BatteryLevel::Normal,
            last_ac: None,
            last_percent: None,
            shutdown_scheduled: false,
            shutdown_deadline: None,
        }
    }

    pub fn level(&self) -> BatteryLevel {
        self.level
    }

    pub fn policy(&self) -> &BatteryPolicy {
        &self.policy
    }

    pub fn set_policy(&mut self, policy: BatteryPolicy) {
        if policy.validate().is_ok() {
            self.policy = policy;
        }
    }

    pub fn shutdown_scheduled(&self) -> bool {
        self.shutdown_scheduled
    }

    pub fn shutdown_deadline(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        self.shutdown_deadline
    }

    pub fn mark_shutdown(&mut self, deadline: Option<chrono::DateTime<chrono::Utc>>) {
        self.shutdown_scheduled = deadline.is_some();
        self.shutdown_deadline = deadline;
    }

    pub fn update(&mut self, reading: &BatteryReading) -> BatteryDecision {
        let mut events = Vec::new();
        let percent = reading.percent.unwrap_or(100.0);
        let ac = reading.ac_online.unwrap_or(false);
        let previous = self.level;
        let mut actions = Vec::new();

        // AC transitions are reported immediately.
        let ac_changed = match self.last_ac {
            Some(prev) if prev != ac => {
                events.push(BatteryEvent::new(
                    if ac {
                        "battery.ac.connected"
                    } else {
                        "battery.ac.disconnected"
                    },
                    reading,
                    if ac {
                        "zasilacz podłączony"
                    } else {
                        "zasilacz odłączony"
                    },
                    vec![],
                    "none",
                    None,
                ));
                Some(ac)
            }
            None => Some(ac),
            _ => None,
        };

        // On AC power there are no battery restrictions: everything is
        // unlocked immediately, regardless of the current charge percentage.
        // The eight battery bands only apply while running on battery.
        let candidate = if !reading.present || ac {
            BatteryLevel::Normal
        } else {
            self.policy.classify(percent)
        };

        if candidate > self.level {
            self.level = candidate;
        } else if candidate < self.level {
            // Recovery needs hysteresis on battery; AC restores everything
            // immediately, including below the legacy restore_percent value.
            let can_recover =
                reading.present && (ac || percent >= self.policy.recovery_floor(candidate));
            if can_recover {
                self.level = candidate;
            }
        }

        if self.level != previous {
            if self.level > previous {
                // More restrictive: notify immediately.
                let (kind, services, action, secs) = match self.level {
                    BatteryLevel::Save => {
                        ("battery.level.save", vec![], "reduce parallelism", None)
                    }
                    BatteryLevel::Conserve => (
                        "battery.level.conserve",
                        vec!["komaros-ai-gpu.service".into()],
                        "limit GPU and image generation",
                        None,
                    ),
                    BatteryLevel::Low => (
                        "battery.level.low",
                        vec!["komaros-ai-gpu.service".into()],
                        "no new heavy GPU tasks",
                        None,
                    ),
                    BatteryLevel::Critical => (
                        "battery.level.critical",
                        vec!["komaros-ai-gpu.service".into()],
                        "stop non-priority tasks",
                        None,
                    ),
                    BatteryLevel::GpuStop => (
                        "battery.level.warning",
                        vec![self.policy.gpu_service.clone()],
                        "stop GPU Chat after current job",
                        Some(0),
                    ),
                    BatteryLevel::Emergency => (
                        "battery.level.emergency",
                        vec![
                            self.policy.gpu_service.clone(),
                            self.policy.cpu_service.clone(),
                        ],
                        "graceful shutdown scheduled",
                        Some(self.policy.emergency_shutdown_secs),
                    ),
                    BatteryLevel::Shutdown => (
                        "battery.shutdown.scheduled",
                        vec![
                            self.policy.gpu_service.clone(),
                            self.policy.cpu_service.clone(),
                        ],
                        "emergency shutdown",
                        Some(self.policy.immediate_shutdown_secs),
                    ),
                    BatteryLevel::Normal => ("battery.level.normal", vec![], "normal", None),
                };
                events.push(BatteryEvent::new(
                    kind,
                    reading,
                    format!(
                        "battery {:.0}% crossed threshold ({} -> {})",
                        percent,
                        previous.as_str(),
                        self.level.as_str()
                    ),
                    services.clone(),
                    action,
                    secs,
                ));
                actions.push(format!("level:{}", self.level.as_str()));
                if self.level >= BatteryLevel::GpuStop && !services.is_empty() {
                    actions.push("stop_gpu".into());
                }
                if self.level >= BatteryLevel::Emergency {
                    actions.push("restrict_cpu".into());
                }
                if self.level >= BatteryLevel::Emergency
                    && self.policy.shutdown_enabled
                    && !self.shutdown_scheduled
                {
                    let secs = if self.level == BatteryLevel::Shutdown {
                        self.policy.immediate_shutdown_secs
                    } else {
                        self.policy.emergency_shutdown_secs
                    };
                    self.shutdown_scheduled = true;
                    self.shutdown_deadline =
                        Some(chrono::Utc::now() + chrono::Duration::seconds(secs as i64));
                    events.push(BatteryEvent::new(
                        "battery.shutdown.scheduled",
                        reading,
                        "battery emergency threshold reached",
                        vec![
                            self.policy.gpu_service.clone(),
                            self.policy.cpu_service.clone(),
                        ],
                        "systemctl poweroff",
                        Some(secs),
                    ));
                    actions.push("schedule_shutdown".into());
                }
            } else {
                // Less restrictive recovery.
                let services = vec![
                    self.policy.gpu_service.clone(),
                    self.policy.cpu_service.clone(),
                ];
                events.push(BatteryEvent::new(
                    "battery.level.recovered",
                    reading,
                    format!("battery recovered to {:.0}%", percent),
                    services,
                    if self.level <= BatteryLevel::Low {
                        "resume GPU/CPU services"
                    } else {
                        "relax limits"
                    },
                    None,
                ));
                actions.push(format!("recover:{}", self.level.as_str()));
                if self.level <= BatteryLevel::Critical {
                    actions.push("start_gpu".into());
                }
                if self.level <= BatteryLevel::GpuStop {
                    actions.push("start_cpu".into());
                }
                if self.level == BatteryLevel::Normal {
                    actions.push("start_background".into());
                }
                if self.shutdown_scheduled {
                    self.shutdown_scheduled = false;
                    self.shutdown_deadline = None;
                    events.push(BatteryEvent::new(
                        "battery.shutdown.cancelled",
                        reading,
                        "battery recovered above restore threshold",
                        vec![],
                        "cancel scheduled shutdown",
                        None,
                    ));
                    actions.push("cancel_shutdown".into());
                }
            }
            // If AC returns while a shutdown is pending, cancel it.
            if ac && self.shutdown_scheduled && self.policy.cancel_shutdown_on_ac {
                self.shutdown_scheduled = false;
                self.shutdown_deadline = None;
                events.push(BatteryEvent::new(
                    "battery.shutdown.cancelled",
                    reading,
                    "AC adapter connected",
                    vec![],
                    "cancel scheduled shutdown",
                    None,
                ));
                actions.push("cancel_shutdown".into());
            }
        } else if ac && self.shutdown_scheduled && self.policy.cancel_shutdown_on_ac {
            self.shutdown_scheduled = false;
            self.shutdown_deadline = None;
            events.push(BatteryEvent::new(
                "battery.shutdown.cancelled",
                reading,
                "AC adapter connected",
                vec![],
                "cancel scheduled shutdown",
                None,
            ));
            actions.push("cancel_shutdown".into());
        }

        // Immediate warning at configured thresholds even if hysteresis keeps
        // the band; report only on first crossing of that band.
        if let (Some(prev), Some(p)) = (self.last_percent, reading.percent) {
            if prev > 20.0 && p <= 20.0 {
                events.push(BatteryEvent::new(
                    "battery.level.warning",
                    reading,
                    "battery at 20%",
                    vec![],
                    "reduce activity",
                    None,
                ));
            }
            if prev > 10.0 && p <= 10.0 {
                events.push(BatteryEvent::new(
                    "battery.level.emergency",
                    reading,
                    "battery at 10%",
                    vec![
                        self.policy.gpu_service.clone(),
                        self.policy.cpu_service.clone(),
                    ],
                    "prepare shutdown",
                    Some(self.policy.emergency_shutdown_secs),
                ));
                actions.push("prepare_shutdown".into());
                if self.policy.shutdown_enabled && !self.shutdown_scheduled {
                    self.shutdown_scheduled = true;
                    self.shutdown_deadline = Some(
                        chrono::Utc::now()
                            + chrono::Duration::seconds(self.policy.emergency_shutdown_secs as i64),
                    );
                    actions.push("schedule_shutdown".into());
                }
            }
        }

        self.last_ac = Some(ac);
        self.last_percent = reading.percent;
        BatteryDecision {
            level: self.level,
            previous,
            changed: self.level != previous,
            reading: reading.clone(),
            ac_changed,
            events,
            actions,
        }
    }
}

/// Default paths used by the standalone battery manager.
pub fn default_policy_path() -> PathBuf {
    std::env::var_os("KOMAROS_BATTERY_POLICY")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc/komaros/battery.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(percent: f32, ac: bool) -> BatteryReading {
        BatteryReading {
            present: true,
            percent: Some(percent),
            ac_online: Some(ac),
            charging: ac,
            ..Default::default()
        }
    }

    #[test]
    fn eight_bands_match_the_specification() {
        let p = BatteryPolicy::default();
        assert_eq!(p.classify(100.0), BatteryLevel::Normal);
        assert_eq!(p.classify(61.0), BatteryLevel::Normal);
        assert_eq!(p.classify(60.0), BatteryLevel::Save);
        assert_eq!(p.classify(41.0), BatteryLevel::Save);
        assert_eq!(p.classify(40.0), BatteryLevel::Conserve);
        assert_eq!(p.classify(31.0), BatteryLevel::Conserve);
        assert_eq!(p.classify(30.0), BatteryLevel::Low);
        assert_eq!(p.classify(21.0), BatteryLevel::Low);
        assert_eq!(p.classify(20.0), BatteryLevel::Critical);
        assert_eq!(p.classify(16.0), BatteryLevel::Critical);
        assert_eq!(p.classify(15.0), BatteryLevel::GpuStop);
        assert_eq!(p.classify(11.0), BatteryLevel::GpuStop);
        assert_eq!(p.classify(10.0), BatteryLevel::Emergency);
        assert_eq!(p.classify(6.0), BatteryLevel::Emergency);
        assert_eq!(p.classify(5.0), BatteryLevel::Shutdown);
        assert_eq!(p.classify(0.0), BatteryLevel::Shutdown);
        assert!(!BatteryLevel::GpuStop.allowed_gpu());
        assert!(!BatteryLevel::Critical.allowed_images());
    }

    #[test]
    fn escalates_immediately_and_has_hysteresis() {
        let mut c = BatteryController::new(BatteryPolicy::default());
        let d = c.update(&reading(60.0, false));
        assert_eq!(d.level, BatteryLevel::Save);
        assert!(d.events.iter().any(|e| e.kind == "battery.level.save"));
        // 62 would classify Normal, but 61 + 2 hysteresis = 63 is required.
        let d = c.update(&reading(62.0, false));
        assert_eq!(d.level, BatteryLevel::Save);
        let d = c.update(&reading(63.0, false));
        assert_eq!(d.level, BatteryLevel::Normal);
        assert!(d.events.iter().any(|e| e.kind == "battery.level.recovered"));
    }

    #[test]
    fn shutdown_is_scheduled_at_ten_and_cancelled_on_ac() {
        let mut c = BatteryController::new(BatteryPolicy::default());
        c.update(&reading(80.0, false));
        let d = c.update(&reading(10.0, false));
        assert_eq!(d.level, BatteryLevel::Emergency);
        assert!(c.shutdown_scheduled());
        assert!(d
            .events
            .iter()
            .any(|e| e.kind == "battery.shutdown.scheduled"));
        assert!(d.actions.contains(&"schedule_shutdown".to_string()));
        let d = c.update(&reading(10.0, true));
        assert!(!c.shutdown_scheduled());
        assert_eq!(d.level, BatteryLevel::Normal);
        assert!(d.events.iter().any(|e| e.kind == "battery.ac.connected"));
        assert!(d
            .events
            .iter()
            .any(|e| e.kind == "battery.shutdown.cancelled"));
        assert!(d.actions.contains(&"cancel_shutdown".to_string()));
        assert!(d.actions.contains(&"start_gpu".to_string()));
        assert!(d.actions.contains(&"start_cpu".to_string()));
        assert!(d.actions.contains(&"start_background".to_string()));
    }

    #[test]
    fn immediate_shutdown_at_five() {
        let mut c = BatteryController::new(BatteryPolicy::default());
        c.update(&reading(70.0, false));
        let d = c.update(&reading(4.0, false));
        assert_eq!(d.level, BatteryLevel::Shutdown);
        assert!(d
            .events
            .iter()
            .any(|e| e.kind == "battery.shutdown.scheduled"));
        assert!(c.shutdown_scheduled());
    }

    #[test]
    fn ac_immediately_unlocks_all_services() {
        let mut c = BatteryController::new(BatteryPolicy::default());
        c.update(&reading(25.0, false));
        assert_eq!(c.level(), BatteryLevel::Low);
        let d = c.update(&reading(10.0, false));
        assert_eq!(d.level, BatteryLevel::Emergency);
        assert!(c.shutdown_scheduled());

        // Plugging in the charger at 5% must lift every restriction at once,
        // start CPU/GPU/background services and cancel the pending shutdown.
        let d = c.update(&reading(5.0, true));
        assert_eq!(d.level, BatteryLevel::Normal);
        assert!(!c.shutdown_scheduled());
        for action in [
            "start_gpu",
            "start_cpu",
            "start_background",
            "cancel_shutdown",
        ] {
            assert!(
                d.actions.contains(&action.to_string()),
                "missing action {action}: {:?}",
                d.actions
            );
        }
        assert!(d
            .events
            .iter()
            .any(|e| e.kind == "battery.shutdown.cancelled"));

        // Unplugging at 5% immediately applies the battery bands again.
        let d = c.update(&reading(5.0, false));
        assert_eq!(d.level, BatteryLevel::Shutdown);
        assert!(c.shutdown_scheduled());
    }

    #[test]
    fn policy_validation_rejects_wrong_order() {
        let mut p = BatteryPolicy::default();
        assert!(p.validate().is_ok());
        p.save_min = 70;
        assert!(p.validate().is_err());
    }

    #[test]
    fn policy_roundtrip() {
        let dir = std::env::temp_dir().join(format!("komaros-batt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("battery.toml");
        let mut p = BatteryPolicy::default();
        p.hysteresis = 3.0;
        save_policy(&path, &p).unwrap();
        let loaded = load_policy(&path);
        assert_eq!(loaded.hysteresis, 3.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
