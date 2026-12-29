//! Per-app ownership and persistence. Android adapters must acknowledge writes
//! before the UI can describe a profile as active.
//!
//! NEESCHAL's rule: borrow global controls, never steal their saved preferences.
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

const SCHEMA: u64 = 1;
const MAX_CONFIG_BYTES: u64 = 512 * 1024;
const MAX_PROFILES: usize = 512;
const O_NOFOLLOW: i32 = 0x20000;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct App {
    pub user: u32,
    pub package: String,
}

impl App {
    pub fn new(user: u32, package: &str) -> Result<Self, String> {
        if user > 100_000 || package.is_empty() || package.len() > 255 {
            return Err("invalid Android app identity".into());
        }
        if !package.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        }) {
            return Err("invalid Android package name".into());
        }
        Ok(Self {
            user,
            package: package.to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Control {
    Touch,
    Refresh,
    Gpu,
    /// GPU operating-point bounds in megahertz, replacing the level profile.
    GpuRange,
    CpuRange(u8),
    CpuGovernor(u8),
    CpuCores,
    /// Scheduler utilisation clamps, a floor and a ceiling in 0..=1024.
    UClamp,
    /// MediaTek FPSGO frame-deadline scheduling.
    FpsGo,
    /// The panel backlight level, 1..=255 through the system setting.
    Brightness,
    /// Kernel swap aggressiveness, 0..=200. Does not touch the swap device,
    /// so applying it never discards swapped pages.
    Swappiness,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Touch(u8),
    /// Zero means OEM adaptive, not a manufactured fixed refresh rate.
    Refresh(u16),
    Gpu(u8),
    /// The slowest and fastest GPU operating points, in megahertz.
    GpuRange {
        min: u32,
        max: u32,
    },
    CpuRange {
        min: u32,
        max: u32,
    },
    CpuGovernor(String),
    CpuCores(u8),
    /// Scheduler utilisation clamps. The min is a boost floor, the max a
    /// utilisation ceiling. 0 and 1024 are the kernel's own "no clamp".
    UClamp {
        min: u32,
        max: u32,
    },
    FpsGo(bool),
    /// The panel backlight level, 1..=255.
    Brightness(u16),
    /// Kernel swap aggressiveness, 0..=200.
    Swappiness(u8),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Profile {
    pub enabled: bool,
    pub controls: BTreeMap<Control, Target>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Config {
    pub enabled: bool,
    pub notify: bool,
    pub profiles: BTreeMap<App, Profile>,
}

/// Only detected hardware is accepted. Frequency tables are never guessed.
#[derive(Clone, Debug, Default)]
pub(super) struct Capabilities {
    pub touch: BTreeSet<u8>,
    pub refresh: BTreeSet<u16>,
    pub gpu: BTreeSet<u8>,
    /// GPU operating points in megahertz, from the GED working OPP table.
    pub gpu_frequencies: BTreeSet<u32>,
    pub cpu_frequencies: BTreeMap<u8, BTreeSet<u32>>,
    pub cpu_governors: BTreeMap<u8, BTreeSet<String>>,
    pub manual_cores: bool,
    /// /sys/devices/system/cpu/cpuN/uclamp_min is published by the kernel.
    pub uclamp: bool,
    /// /sys/kernel/fpsgo/common/fpsgo_enable is published by the FPSGO module.
    pub fpsgo: bool,
    /// The system brightness setting exists, so the backlight can be owned.
    pub brightness: bool,
    /// /proc/sys/vm/swappiness is writable, so swap aggressiveness can be owned.
    pub swappiness: bool,
}

impl Capabilities {
    pub fn validate(&self, profile: &Profile) -> Result<(), String> {
        for (control, target) in &profile.controls {
            let supported = match (control, target) {
                (Control::Touch, Target::Touch(value)) => self.touch.contains(value),
                (Control::Refresh, Target::Refresh(value)) => self.refresh.contains(value),
                (Control::Gpu, Target::Gpu(value)) => self.gpu.contains(value),
                (Control::GpuRange, Target::GpuRange { min, max }) => {
                    min <= max
                        && self.gpu_frequencies.contains(min)
                        && self.gpu_frequencies.contains(max)
                }
                (Control::CpuRange(policy), Target::CpuRange { min, max }) => {
                    min <= max
                        && self
                            .cpu_frequencies
                            .get(policy)
                            .is_some_and(|table| table.contains(min) && table.contains(max))
                }
                (Control::CpuGovernor(policy), Target::CpuGovernor(value)) => self
                    .cpu_governors
                    .get(policy)
                    .is_some_and(|table| table.contains(value)),
                (Control::CpuCores, Target::CpuCores(mask)) => self.manual_cores && mask & 1 != 0,
                (Control::UClamp, Target::UClamp { min, max }) => {
                    self.uclamp && *min <= 1024 && *max <= 1024 && min <= max
                }
                (Control::FpsGo, Target::FpsGo(_)) => self.fpsgo,
                (Control::Brightness, Target::Brightness(value)) => {
                    self.brightness && (1..=255).contains(value)
                }
                (Control::Swappiness, Target::Swappiness(value)) => {
                    self.swappiness && *value <= 200
                }
                _ => false,
            };
            if !supported {
                return Err(format!("unsupported per-app control: {control:?}"));
            }
        }
        Ok(())
    }
}

fn fields(value: &Value, allowed: &[&str]) -> Result<(), String> {
    let object = value.as_object().ok_or("expected JSON object")?;
    if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!("unknown per-app field: {key}"));
    }
    Ok(())
}

fn boolean(value: &Value, key: &str) -> Result<bool, String> {
    value.get(key).map_or(Ok(false), |v| {
        v.as_bool().ok_or_else(|| format!("invalid {key}"))
    })
}

fn integer(value: &Value, key: &str, max: u64) -> Result<u64, String> {
    value[key]
        .as_u64()
        .filter(|v| *v <= max)
        .ok_or_else(|| format!("invalid {key}"))
}

impl Profile {
    pub fn parse(value: &Value) -> Result<Self, String> {
        fields(
            value,
            &[
                "enabled",
                "touch",
                "refresh",
                "gpu",
                "gpuRange",
                "cpu",
                "cores",
                "uclamp",
                "fpsgo",
                "brightness",
                "swappiness",
            ],
        )?;
        let mut profile = Self {
            enabled: boolean(value, "enabled")?,
            ..Self::default()
        };
        for (key, max) in [
            ("touch", 3),
            ("gpu", 3),
            ("cores", 255),
            ("refresh", 120),
            ("brightness", 255),
            ("swappiness", 200),
        ] {
            if value.get(key).is_none_or(Value::is_null) {
                continue;
            }
            let number = integer(value, key, max)?;
            let (control, target) = match key {
                "touch" => (Control::Touch, Target::Touch(number as u8)),
                "gpu" => (Control::Gpu, Target::Gpu(number as u8)),
                "cores" if number & 1 != 0 => (Control::CpuCores, Target::CpuCores(number as u8)),
                "refresh" if matches!(number, 0 | 60 | 90 | 120) => {
                    (Control::Refresh, Target::Refresh(number as u16))
                }
                // Zero is not a usable backlight: the panel would be dark and
                // the device would look powered off.
                "brightness" if (1..=255).contains(&number) => {
                    (Control::Brightness, Target::Brightness(number as u16))
                }
                // 0 is a real setting here: it makes the kernel avoid swap
                // almost entirely, which is what a memory-heavy game may want.
                "swappiness" => (Control::Swappiness, Target::Swappiness(number as u8)),
                _ => return Err(format!("invalid {key}")),
            };
            profile.controls.insert(control, target);
        }
        if let Some(cpu) = value.get("cpu").filter(|v| !v.is_null()) {
            fields(cpu, &["0", "4", "7"])?;
            for policy in [0u8, 4, 7] {
                let key = policy.to_string();
                let Some(cluster) = cpu.get(&key) else {
                    continue;
                };
                fields(cluster, &["range", "governor"])?;
                if let Some(range) = cluster.get("range").filter(|v| !v.is_null()) {
                    let values = range
                        .as_array()
                        .ok_or("CPU range must contain minimum and maximum")?;
                    if values.len() != 2 {
                        return Err("CPU range must contain two values".into());
                    }
                    let min = values[0]
                        .as_u64()
                        .filter(|v| *v > 0 && *v <= 10_000)
                        .ok_or("invalid CPU minimum")?;
                    let max = values[1]
                        .as_u64()
                        .filter(|v| *v >= min && *v <= 10_000)
                        .ok_or("invalid CPU maximum")?;
                    profile.controls.insert(
                        Control::CpuRange(policy),
                        Target::CpuRange {
                            min: min as u32,
                            max: max as u32,
                        },
                    );
                }
                if let Some(governor) = cluster.get("governor").filter(|v| !v.is_null()) {
                    let governor = governor
                        .as_str()
                        .filter(|v| {
                            !v.is_empty()
                                && v.len() <= 64
                                && v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                        })
                        .ok_or("invalid CPU governor")?;
                    profile.controls.insert(
                        Control::CpuGovernor(policy),
                        Target::CpuGovernor(governor.to_owned()),
                    );
                }
            }
        }
        if let Some(uclamp) = value.get("uclamp").filter(|v| !v.is_null()) {
            fields(uclamp, &["min", "max"])?;
            let min = integer(uclamp, "min", 1024)? as u32;
            let max = integer(uclamp, "max", 1024)? as u32;
            if max < min {
                return Err("uclamp maximum below minimum".into());
            }
            profile
                .controls
                .insert(Control::UClamp, Target::UClamp { min, max });
        }
        if let Some(fpsgo) = value.get("fpsgo").filter(|v| !v.is_null()) {
            let enabled = fpsgo.as_bool().ok_or("invalid fpsgo")?;
            profile
                .controls
                .insert(Control::FpsGo, Target::FpsGo(enabled));
        }
        if let Some(gpu) = value.get("gpuRange").filter(|v| !v.is_null()) {
            fields(gpu, &["min", "max"])?;
            let min = integer(gpu, "min", 10_000)? as u32;
            let max = integer(gpu, "max", 10_000)? as u32;
            if max < min {
                return Err("GPU range maximum below minimum".into());
            }
            profile
                .controls
                .insert(Control::GpuRange, Target::GpuRange { min, max });
        }
        Ok(profile)
    }

    pub fn json(&self) -> Value {
        let mut value = json!({"enabled": self.enabled});
        for (control, target) in &self.controls {
            match (control, target) {
                (Control::Touch, Target::Touch(v)) => value["touch"] = json!(v),
                (Control::Refresh, Target::Refresh(v)) => value["refresh"] = json!(v),
                (Control::Gpu, Target::Gpu(v)) => value["gpu"] = json!(v),
                (Control::GpuRange, Target::GpuRange { min, max }) => {
                    value["gpuRange"] = json!({"min": min, "max": max});
                }
                (Control::CpuCores, Target::CpuCores(v)) => value["cores"] = json!(v),
                (Control::CpuRange(policy), Target::CpuRange { min, max }) => {
                    let key = policy.to_string();
                    if value.get("cpu").is_none() {
                        value["cpu"] = json!({});
                    }
                    if value["cpu"].get(&key).is_none() {
                        value["cpu"][&key] = json!({});
                    }
                    value["cpu"][&key]["range"] = json!([min, max]);
                }
                (Control::CpuGovernor(policy), Target::CpuGovernor(v)) => {
                    let key = policy.to_string();
                    if value.get("cpu").is_none() {
                        value["cpu"] = json!({});
                    }
                    if value["cpu"].get(&key).is_none() {
                        value["cpu"][&key] = json!({});
                    }
                    value["cpu"][&key]["governor"] = json!(v);
                }
                (Control::UClamp, Target::UClamp { min, max }) => {
                    value["uclamp"] = json!({"min": min, "max": max});
                }
                (Control::FpsGo, Target::FpsGo(enabled)) => {
                    value["fpsgo"] = json!(enabled);
                }
                (Control::Brightness, Target::Brightness(level)) => {
                    value["brightness"] = json!(level);
                }
                (Control::Swappiness, Target::Swappiness(level)) => {
                    value["swappiness"] = json!(level);
                }
                _ => unreachable!("validated control-target pair"),
            }
        }
        value
    }

    /// Merges another profile into this one, preserving controls not specified in `other`.
    /// Used when updating a per-app profile to preserve controls not explicitly overridden.
    pub fn merge(&mut self, other: Self) {
        self.enabled = other.enabled;
        // Only replace controls that are explicitly set in `other`
        for (control, target) in other.controls {
            self.controls.insert(control, target);
        }
    }
}

impl Config {
    pub fn parse(raw: &str) -> Result<Self, String> {
        if raw.len() as u64 > MAX_CONFIG_BYTES {
            return Err("per-app configuration too large".into());
        }
        let value: Value = serde_json::from_str(raw).map_err(|e| format!("per-app JSON: {e}"))?;
        fields(&value, &["schema", "enabled", "notify", "profiles"])?;
        if value["schema"].as_u64() != Some(SCHEMA) {
            return Err("unsupported per-app schema".into());
        }
        let profiles = value["profiles"]
            .as_array()
            .ok_or("missing profiles array")?;
        if profiles.len() > MAX_PROFILES {
            return Err("too many app profiles".into());
        }
        let mut config = Self {
            enabled: boolean(&value, "enabled")?,
            notify: boolean(&value, "notify")?,
            ..Self::default()
        };
        for item in profiles {
            fields(item, &["user", "package", "profile"])?;
            let user = integer(item, "user", 100_000)? as u32;
            let app = App::new(user, item["package"].as_str().ok_or("missing package")?)?;
            let profile = Profile::parse(&item["profile"])?;
            if config.profiles.insert(app, profile).is_some() {
                return Err("duplicate app profile".into());
            }
        }
        Ok(config)
    }

    pub fn json(&self) -> Value {
        let profiles: Vec<_> = self.profiles.iter().map(|(app, profile)|
            json!({"user": app.user, "package": app.package, "profile": profile.json()})).collect();
        json!({"schema": SCHEMA, "enabled": self.enabled, "notify": self.notify, "profiles": profiles})
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("read app profiles: {e}")),
        };
        let mut raw = String::new();
        file.take(MAX_CONFIG_BYTES + 1)
            .read_to_string(&mut raw)
            .map_err(|e| e.to_string())?;
        Self::parse(&raw)
    }

    /// Caller serializes writes with the daemon's transition gate. Malformed
    /// configuration must never replace the last complete durable copy.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let raw = self.json().to_string();
        Self::parse(&raw)?;
        let dir = path.parent().ok_or("missing profile directory")?;
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .custom_flags(O_NOFOLLOW) // Never follow a substituted temporary symlink.
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
        file.write_all(raw.as_bytes()).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        fs::rename(&tmp, path).map_err(|e| e.to_string())?;
        fs::File::open(dir)
            .and_then(|d| d.sync_all())
            .map_err(|e| e.to_string())
    }
}

/// Android event-log formats vary; accept only a complete resumed component
/// associated with an Android user, never infer packages from activity classes.
///
/// The parser is pure, so it is compiled everywhere. The reader that feeds it
/// is Android specific, and keeping the parser out of the platform gate means
/// a mistake in either is caught by the ordinary build.
#[allow(dead_code)]
pub(super) fn resumed_app(line: &str) -> Option<App> {
    if !line.contains("wm_set_resumed_activity") && !line.contains("wm_resume_activity") {
        return None;
    }
    let start = line.find('[')?;
    let end = line[start..].find(']')? + start;
    let parts: Vec<_> = line[start + 1..end].split(',').map(str::trim).collect();
    let user: u32 = parts.first()?.parse().ok()?;
    let component = parts.iter().skip(1).find(|part| part.contains('/'))?;
    App::new(user, component.split_once('/')?.0).ok()
}

/// The hardware adapter provides a restorable token, not just a UI label.
/// A successful apply must include supported-node readback/acknowledgment.
pub(super) trait Hardware {
    type Saved: Clone;
    fn capture(&mut self, control: &Control) -> Result<Self::Saved, String>;
    fn apply(&mut self, control: &Control, target: &Target) -> Result<(), String>;
    fn restore(&mut self, control: &Control, saved: &Self::Saved) -> Result<(), String>;
    /// Whether the hardware still holds the target. None when the control
    /// cannot be read back, in which case nothing is assumed either way.
    /// The system's own services take some of these nodes back, so a
    /// control that was applied can drift away from its target.
    fn is_live(&mut self, _control: &Control, _target: &Target) -> Option<bool> {
        None
    }
}

/// The bit a control occupies in the ownership mask.
pub(super) fn control_bit(control: &Control) -> u32 {
    match control {
        Control::Gpu => 1 << 0,
        Control::Touch => 1 << 1,
        Control::Refresh => 1 << 2,
        Control::CpuCores => 1 << 3,
        Control::CpuRange(_) => 1 << 4,
        Control::CpuGovernor(_) => 1 << 5,
        Control::UClamp => 1 << 6,
        Control::FpsGo => 1 << 7,
        Control::GpuRange => 1 << 8,
        Control::Brightness => 1 << 9,
        Control::Swappiness => 1 << 10,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Global,
    Active(App),
    /// Retain recovery tokens after failed writes. Never pretend rollback won.
    RecoveryRequired(String),
}

pub(super) struct Ownership<S> {
    baseline: BTreeMap<Control, S>,
    applied: BTreeMap<Control, Target>,
    /// Controls that were asked for and could not be applied, with the reason.
    /// A control that cannot be applied must not take the rest of the profile
    /// down with it: the profile is applied control by control, and the ones
    /// that failed are reported.
    refused: BTreeMap<Control, (Target, String)>,
    pub status: Status,
}

impl<S> Default for Ownership<S> {
    fn default() -> Self {
        Self {
            baseline: BTreeMap::new(),
            applied: BTreeMap::new(),
            refused: BTreeMap::new(),
            status: Status::Global,
        }
    }
}

impl<S: Clone> Ownership<S> {
    #[cfg(test)]
    pub fn owns(&self, control: &Control) -> bool {
        self.baseline.contains_key(control)
    }

    /// Serialized by the daemon. Off/profile reset/unprofiled foreground all
    /// select None. Disabled service always wins over any configured profile.
    pub fn transition<H: Hardware<Saved = S>>(
        &mut self,
        hardware: &mut H,
        app: Option<&App>,
        profile: Option<&Profile>,
        service_enabled: bool,
        profiles_enabled: bool,
    ) -> Result<(), String> {
        let desired = if service_enabled && profiles_enabled {
            app.zip(profile)
                .filter(|(_, p)| p.enabled && !p.controls.is_empty())
        } else {
            None
        };
        let targets = desired.map(|(_, p)| p.controls.clone()).unwrap_or_default();
        // A control that was applied but that the system took back is
        // written again, because the stock ROM re-asserts the touch rate on
        // every screen on and a profile that is only written once would
        // quietly stop being in effect.
        let drifted: Vec<Control> = if matches!(self.status, Status::RecoveryRequired(_)) {
            Vec::new()
        } else {
            self.applied
                .iter()
                .filter(|(control, _)| targets.contains_key(*control))
                .filter(|(control, target)| hardware.is_live(control, target) == Some(false))
                .map(|(control, _)| control.clone())
                .collect()
        };
        if !matches!(self.status, Status::RecoveryRequired(_))
            && drifted.is_empty()
            && self.settled(&targets)
        {
            self.status = desired
                .map(|(app, _)| Status::Active(app.clone()))
                .unwrap_or(Status::Global);
            return Ok(());
        }
        // Read all originals before making any new write. A control whose
        // original cannot be read is reported and left alone; the rest of the
        // profile is still applied.
        let mut captures = BTreeMap::new();
        let mut uncapturable = BTreeMap::new();
        for (control, target) in &targets {
            if self.baseline.contains_key(control) {
                continue;
            }
            match hardware.capture(control) {
                Ok(saved) => {
                    captures.insert(control.clone(), saved);
                }
                // A new app must not inherit the old app's override when one
                // of its own originals cannot be read.
                Err(error) => {
                    uncapturable.insert(control.clone(), (target.clone(), error));
                }
            }
        }
        self.baseline.extend(captures);
        let releasing: Vec<_> = self
            .baseline
            .keys()
            .filter(|c| !targets.contains_key(*c))
            .cloned()
            .collect();
        for control in releasing {
            let saved = self.baseline[&control].clone();
            if let Err(error) = hardware.restore(&control, &saved) {
                return self.rollback(hardware, error);
            }
            self.baseline.remove(&control);
            self.applied.remove(&control);
        }
        // A refusal that no longer belongs to the target set is stale.
        let stale: Vec<_> = self
            .refused
            .keys()
            .filter(|control| !targets.contains_key(*control))
            .cloned()
            .collect();
        for control in stale {
            self.refused.remove(&control);
        }
        for (control, target) in &targets {
            if let Some((_, error)) = uncapturable.get(control) {
                super::diagnostics::record(
                    super::diagnostics::AREA_PER_APP,
                    "error",
                    "control.capture",
                    &format!("control={control:?} target={target:?} error={error}"),
                );
                self.refused
                    .insert(control.clone(), (target.clone(), error.clone()));
                self.applied.remove(control);
                continue;
            }
            if self.applied.get(control) == Some(target)
                && !drifted.contains(control)
                && !matches!(self.status, Status::RecoveryRequired(_))
            {
                continue;
            }
            if let Err(error) = hardware.apply(control, target) {
                // The control is given back and the reason is recorded.
                // The other controls of the profile are still applied,
                // because a control the hardware cannot take must not
                // silence the whole profile.
                super::diagnostics::record(
                    super::diagnostics::AREA_PER_APP,
                    "error",
                    "control.apply",
                    &format!("control={control:?} target={target:?} error={error}"),
                );
                // The control is given back even when this profile already
                // held it. A re-apply that fails — the vendor service clamps
                // the setting again — must not keep the global settings
                // hostage behind the ownership journal: the app is not
                // getting the control, so the app may not hold it either.
                if let Some(saved) = self.baseline.get(control).cloned() {
                    if let Err(restore_error) = hardware.restore(control, &saved) {
                        // The control could not be given back, so the
                        // state of the hardware is unknown. That is not a
                        // profile that can be reported as applied.
                        return self.rollback(
                            hardware,
                            format!("{error}; restore failed: {restore_error}"),
                        );
                    }
                    self.baseline.remove(control);
                }
                self.refused
                    .insert(control.clone(), (target.clone(), error));
                self.applied.remove(control);
                continue;
            }
            self.refused.remove(control);
            self.applied.insert(control.clone(), target.clone());
        }
        self.status = desired
            .map(|(app, _)| Status::Active(app.clone()))
            .unwrap_or(Status::Global);
        if let Some((app, _)) = &desired {
            // The controls that are in effect are the ones that were applied,
            // not the ones that were asked for. A control the hardware
            // refused is reported on its own, so a profile that is only
            // partly in effect is not reported as a profile that is in
            // effect.
            let applied: Vec<_> = self.applied.keys().cloned().collect();
            let refused: Vec<_> = self.refused.keys().cloned().collect();
            super::diagnostics::record(
                super::diagnostics::AREA_PER_APP,
                "info",
                "profile.applied",
                &format!(
                    "app={} controls={:?} refused={:?}",
                    app.package, applied, refused
                ),
            );
        }
        Ok(())
    }

    /// Whether every requested control is already in its final state and
    /// nothing is left owned that the targets do not ask for.
    fn settled(&self, targets: &BTreeMap<Control, Target>) -> bool {
        if self
            .baseline
            .keys()
            .chain(self.applied.keys())
            .any(|control| !targets.contains_key(control))
        {
            return false;
        }
        targets.iter().all(|(control, target)| {
            self.applied.get(control) == Some(target)
                || self
                    .refused
                    .get(control)
                    .is_some_and(|(refused, _)| refused == target)
        })
    }

    /// The controls this owner holds, with the target that is in effect.
    pub fn held(&self) -> Vec<(Control, Target)> {
        self.applied
            .iter()
            .map(|(control, target)| (control.clone(), target.clone()))
            .collect()
    }

    /// A bitmask of the controls this owner currently holds.
    ///
    /// The rest of the daemon needs to know what a per-app profile is
    /// holding, so that the global guard does not write over it. It asks
    /// through this mask instead of the runtime lock, because the guard
    /// already holds the GPU lock and the two would deadlock.
    pub fn applied_mask(&self) -> u32 {
        self.applied
            .keys()
            .fold(0u32, |mask, control| mask | control_bit(control))
    }

    /// The controls that were asked for and could not be applied.
    pub fn refused(&self) -> Vec<(String, String)> {
        self.refused
            .iter()
            .map(|(control, (_, error))| (format!("{control:?}"), error.clone()))
            .collect()
    }

    fn rollback<H: Hardware<Saved = S>>(
        &mut self,
        hardware: &mut H,
        cause: String,
    ) -> Result<(), String> {
        let controls: Vec<_> = self.baseline.keys().cloned().collect();
        let mut errors = Vec::new();
        for control in controls {
            match hardware.restore(&control, &self.baseline[&control]) {
                Ok(()) => {
                    self.baseline.remove(&control);
                    self.applied.remove(&control);
                }
                Err(error) => errors.push(format!("{control:?}: {error}")),
            }
        }
        if errors.is_empty() {
            self.status = Status::Global;
            super::diagnostics::record(
                super::diagnostics::AREA_PER_APP,
                "warn",
                "profile.rolled_back",
                &format!("cause={cause} restored=true"),
            );
        } else {
            self.status = Status::RecoveryRequired(errors.join("; "));
            super::diagnostics::record(
                super::diagnostics::AREA_PER_APP,
                "error",
                "profile.rolled_back",
                &format!("cause={cause} restore_pending={}", errors.join("; ")),
            );
        }
        Err(match &self.status {
            Status::RecoveryRequired(error) => format!("{cause}; restore pending: {error}"),
            _ => cause,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeHardware {
        values: BTreeMap<Control, Target>,
        writes: usize,
        fail_apply: Option<Control>,
        fail_restore: Option<Control>,
        fail_capture: Option<Control>,
    }
    impl Hardware for FakeHardware {
        type Saved = Target;
        fn capture(&mut self, c: &Control) -> Result<Target, String> {
            if self.fail_capture.as_ref() == Some(c) {
                return Err("capture rejected".into());
            }
            self.values.get(c).cloned().ok_or("no original".into())
        }
        fn apply(&mut self, c: &Control, t: &Target) -> Result<(), String> {
            self.writes += 1;
            // A write can partially take effect before its readback fails.
            self.values.insert(c.clone(), t.clone());
            if self.fail_apply.as_ref() == Some(c) {
                return Err("readback rejected".into());
            }
            Ok(())
        }
        fn restore(&mut self, c: &Control, s: &Target) -> Result<(), String> {
            self.writes += 1;
            if self.fail_restore.as_ref() == Some(c) {
                return Err("restore rejected".into());
            }
            self.values.insert(c.clone(), s.clone());
            Ok(())
        }
        fn is_live(&mut self, c: &Control, t: &Target) -> Option<bool> {
            Some(self.values.get(c) == Some(t))
        }
    }
    fn app() -> App {
        App::new(0, "com.example.game").unwrap()
    }
    fn profile() -> Profile {
        Profile::parse(&json!({"enabled":true,"touch":2,"gpu":1})).unwrap()
    }
    fn hardware() -> FakeHardware {
        FakeHardware {
            values: BTreeMap::from([
                (Control::Touch, Target::Touch(0)),
                (Control::Gpu, Target::Gpu(3)),
            ]),
            ..Default::default()
        }
    }

    #[test]
    fn absent_fields_follow_global_and_governors_are_independent() {
        let p = Profile::parse(&json!({"enabled":true,"cpu":{"0":{"range":[1000,2100]}}})).unwrap();
        assert_eq!(p.controls.len(), 1);
        assert!(!p.controls.contains_key(&Control::CpuGovernor(0)));
        assert_eq!(Profile::parse(&p.json()).unwrap(), p);
    }
    #[test]
    fn explicit_oem_is_different_from_follow_global() {
        let p = Profile::parse(&json!({"enabled":true,"touch":0,"refresh":0,"gpu":null})).unwrap();
        assert_eq!(p.controls.get(&Control::Touch), Some(&Target::Touch(0)));
        assert!(!p.controls.contains_key(&Control::Gpu));
    }
    #[test]
    fn rejects_untrusted_or_unsupported_configuration() {
        for v in [
            json!({"touch":4}),
            json!({"refresh":100}),
            json!({"cores":0}),
            json!({"enabled":"yes"}),
            json!({"zram":8192}),
            json!({"cpu":{"2":{"range":[1,2]}}}),
            json!({"cpu":{"0":{"range":[2100,1000]}}}),
            json!({"cpu":{"0":{"governor":"schedutil;reboot"}}}),
        ] {
            assert!(Profile::parse(&v).is_err(), "accepted {v}");
        }
        for name in [
            "",
            "com..app",
            "com.app;reboot",
            "../app",
            "1foo.bar",
            "com.app\n",
        ] {
            assert!(App::new(0, name).is_err());
        }
    }
    #[test]
    fn runtime_capabilities_not_marketing_caps() {
        let mut caps = Capabilities::default();
        caps.cpu_frequencies.insert(0, BTreeSet::from([1000, 2100]));
        let p = Profile::parse(&json!({"cpu":{"0":{"range":[1000,2100]}}})).unwrap();
        assert!(caps.validate(&p).is_ok());
        let unavailable = Profile::parse(&json!({"cpu":{"0":{"range":[1000,2000]}}})).unwrap();
        assert!(caps.validate(&unavailable).is_err());
        assert!(
            caps.validate(&Profile::parse(&json!({"refresh":120})).unwrap())
                .is_err()
        );
    }
    #[test]
    fn repeated_foreground_events_do_not_rewrite_hardware() {
        let mut h = hardware();
        let mut owner = Ownership::default();
        for _ in 0..1000 {
            owner
                .transition(&mut h, Some(&app()), Some(&profile()), true, true)
                .unwrap();
        }
        assert_eq!(h.writes, 2);
        assert_eq!(owner.status, Status::Active(app()));
    }
    #[test]
    fn a_control_the_hardware_refuses_again_is_released_not_kept_hostage() {
        let mut h = hardware();
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&app()), Some(&profile()), true, true)
            .unwrap();
        assert_eq!(h.values[&Control::Gpu], Target::Gpu(1));
        // The platform takes the control back, and the hardware then refuses
        // the re-apply: the vendor service clamps the setting again.
        h.values.insert(Control::Gpu, Target::Gpu(2));
        h.fail_apply = Some(Control::Gpu);
        owner
            .transition(&mut h, Some(&app()), Some(&profile()), true, true)
            .unwrap();
        // The control is given back to the global state instead of staying
        // owned by a profile that does not have it.
        assert_eq!(h.values[&Control::Gpu], Target::Gpu(3));
        assert!(!owner.owns(&Control::Gpu));
        assert_eq!(owner.applied_mask() & control_bit(&Control::Gpu), 0);
        let refused: Vec<_> = owner.refused();
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0].0, "Gpu");
        // The other control still follows its profile.
        assert_eq!(h.values[&Control::Touch], Target::Touch(2));
        assert_eq!(owner.status, Status::Active(app()));
        // Leaving the app restores only what is still held: the released
        // control is not restored a second time.
        let writes = h.writes;
        owner.transition(&mut h, None, None, true, true).unwrap();
        assert_eq!(h.values[&Control::Gpu], Target::Gpu(3));
        assert_eq!(h.writes, writes + 1);
    }

    #[test]
    fn a_control_the_platform_took_back_is_written_again() {
        let mut h = hardware();
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&app()), Some(&profile()), true, true)
            .unwrap();
        let writes = h.writes;
        // The platform's own service publishes its state over the control
        // while the app is still in the foreground.
        h.values.insert(Control::Gpu, Target::Gpu(2));
        owner
            .transition(&mut h, Some(&app()), Some(&profile()), true, true)
            .unwrap();
        assert!(
            h.writes > writes,
            "the taken-back control was not written again"
        );
        assert_eq!(h.values.get(&Control::Gpu), Some(&Target::Gpu(1)));
        assert_eq!(owner.status, Status::Active(app()));
    }
    #[test]
    fn leaving_app_restores_custom_global_beast_not_stock() {
        let mut h = hardware();
        let originals = h.values.clone();
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&app()), Some(&profile()), true, true)
            .unwrap();
        owner.transition(&mut h, None, None, true, true).unwrap();
        assert_eq!(h.values, originals);
        assert_eq!(owner.status, Status::Global);
    }
    #[test]
    fn different_app_inherits_original_global_not_previous_app() {
        let mut h = hardware();
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&app()), Some(&profile()), true, true)
            .unwrap();
        let other = App::new(0, "com.example.social").unwrap();
        let p = Profile::parse(&json!({"enabled":true,"touch":1})).unwrap();
        owner
            .transition(&mut h, Some(&other), Some(&p), true, true)
            .unwrap();
        assert_eq!(h.values[&Control::Gpu], Target::Gpu(3));
        assert_eq!(h.values[&Control::Touch], Target::Touch(1));
        owner.transition(&mut h, None, None, true, true).unwrap();
        assert_eq!(h.values[&Control::Touch], Target::Touch(0));
    }
    #[test]
    fn service_disable_and_profile_disable_release_controls() {
        for (service, profiles) in [(false, true), (true, false), (false, false)] {
            let mut h = hardware();
            let initial = h.values.clone();
            let mut owner = Ownership::default();
            owner
                .transition(&mut h, Some(&app()), Some(&profile()), true, true)
                .unwrap();
            owner
                .transition(&mut h, Some(&app()), Some(&profile()), service, profiles)
                .unwrap();
            assert_eq!(h.values, initial);
            assert_eq!(owner.status, Status::Global);
        }
    }
    #[test]
    fn the_owner_reports_the_controls_it_holds() {
        let mut h = hardware();
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&app()), Some(&profile()), true, true)
            .unwrap();
        let mask = owner.applied_mask();
        assert_ne!(mask & control_bit(&Control::Gpu), 0);
        assert_ne!(mask & control_bit(&Control::Touch), 0);
        // A control that was refused is not reported as held.
        h.fail_apply = Some(Control::Gpu);
        let other = Profile::parse(&json!({"enabled":true,"gpu":1,"touch":2})).unwrap();
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&app()), Some(&other), true, true)
            .unwrap();
        assert_eq!(owner.applied_mask() & control_bit(&Control::Gpu), 0);
        assert_ne!(owner.applied_mask() & control_bit(&Control::Touch), 0);
        // Releasing gives every control back.
        owner.transition(&mut h, None, None, true, true).unwrap();
        assert_eq!(owner.applied_mask(), 0);
    }

    #[test]
    fn the_applied_log_names_the_controls_that_are_in_effect() {
        let mut h = hardware();
        // The GPU control is refused, so the profile is only partly in
        // effect.
        h.fail_apply = Some(Control::Gpu);
        let partial = App::new(0, "com.example.partial").unwrap();
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&partial), Some(&profile()), true, true)
            .unwrap();
        let event = super::super::diagnostics::history()
            .into_iter()
            .rev()
            .find(|event| {
                event.what == "profile.applied" && event.detail.contains("com.example.partial")
            })
            .expect("no applied event");
        // The control that is in effect is named, and the control that was
        // refused is named as refused instead of being reported as applied.
        let section = |name: &str| {
            event
                .detail
                .split(&format!("{name}=["))
                .nth(1)
                .and_then(|rest| rest.split(']').next())
                .unwrap_or("")
                .to_string()
        };
        let controls = section("controls");
        let refused = section("refused");
        assert!(controls.contains("Touch"), "{}", event.detail);
        assert!(!controls.contains("Gpu"), "{}", event.detail);
        assert!(refused.contains("Gpu"), "{}", event.detail);
    }

    #[test]
    fn capture_failure_leaves_that_control_alone_and_applies_the_rest() {
        let mut h = hardware();
        h.fail_capture = Some(Control::Gpu);
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&app()), Some(&profile()), true, true)
            .unwrap();
        // The control whose original could not be read is not written at all.
        assert_eq!(h.values[&Control::Gpu], Target::Gpu(3));
        assert!(!owner.owns(&Control::Gpu));
        // The rest of the profile is applied.
        assert_eq!(h.values[&Control::Touch], Target::Touch(2));
        assert_eq!(owner.status, Status::Active(app()));
        // And the refusal is reported, not swallowed.
        let refused = owner.refused();
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0].0, "Gpu");
        assert!(!refused[0].1.is_empty());
    }

    #[test]
    fn new_app_capture_failure_does_not_leak_the_previous_app() {
        let mut h = hardware();
        let mut owner = Ownership::default();
        let first = Profile::parse(&json!({"enabled":true,"touch":2})).unwrap();
        owner
            .transition(&mut h, Some(&app()), Some(&first), true, true)
            .unwrap();
        h.fail_capture = Some(Control::Gpu);
        let other = App::new(0, "com.example.social").unwrap();
        owner
            .transition(&mut h, Some(&other), Some(&profile()), true, true)
            .unwrap();
        // The GPU was never captured for the new app, so it is not written
        // and it does not inherit the previous app's override.
        assert_eq!(h.values[&Control::Gpu], Target::Gpu(3));
        // The new app's own control is in place.
        assert_eq!(h.values[&Control::Touch], Target::Touch(2));
        assert_eq!(owner.status, Status::Active(other.clone()));
        // Leaving releases what was borrowed.
        owner.transition(&mut h, None, None, true, true).unwrap();
        assert_eq!(h.values[&Control::Touch], Target::Touch(0));
        assert_eq!(h.values[&Control::Gpu], Target::Gpu(3));
        assert_eq!(owner.status, Status::Global);
    }
    #[test]
    fn failed_apply_gives_that_control_back_and_keeps_the_rest() {
        let mut h = hardware();
        h.fail_apply = Some(Control::Gpu);
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&app()), Some(&profile()), true, true)
            .unwrap();
        // The control that could not be written is back at its own original.
        assert_eq!(h.values[&Control::Gpu], Target::Gpu(3));
        assert!(!owner.owns(&Control::Gpu));
        // The rest of the profile is in place.
        assert_eq!(h.values[&Control::Touch], Target::Touch(2));
        assert_eq!(owner.status, Status::Active(app()));
        let refused = owner.refused();
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0].0, "Gpu");
    }
    #[test]
    fn failed_restore_retains_owner_and_recovers_without_false_active() {
        let mut h = hardware();
        h.fail_apply = Some(Control::Gpu);
        h.fail_restore = Some(Control::Gpu);
        let mut owner = Ownership::default();
        // The control that could not be written could not be given back
        // either, so the state is unknown and the profile is not reported
        // as applied.
        assert!(
            owner
                .transition(&mut h, Some(&app()), Some(&profile()), true, true)
                .is_err()
        );
        assert!(matches!(owner.status, Status::RecoveryRequired(_)));
        assert!(owner.owns(&Control::Gpu));
        h.fail_restore = None;
        h.fail_apply = None;
        owner.transition(&mut h, None, None, true, true).unwrap();
        assert_eq!(h.values[&Control::Gpu], Target::Gpu(3));
        assert_eq!(owner.status, Status::Global);
    }
    #[test]
    fn config_round_trip_duplicates_and_version_guard() {
        let config = Config {
            profiles: BTreeMap::from([(app(), profile())]),
            ..Config::default()
        };
        assert_eq!(Config::parse(&config.json().to_string()).unwrap(), config);
        let mut v = config.json();
        v["schema"] = json!(99);
        assert!(Config::parse(&v.to_string()).is_err());
        let mut v = config.json();
        let duplicate = v["profiles"][0].clone();
        v["profiles"].as_array_mut().unwrap().push(duplicate);
        assert!(Config::parse(&v.to_string()).is_err());
    }
    #[test]
    fn profile_merge_preserves_existing_controls() {
        let mut original = Profile::parse(
            &json!({"enabled":true,"cpu":{"0":{"range":[1000,2000]},"4":{"governor":"schedutil"}}}),
        )
        .unwrap();
        let update = Profile::parse(&json!({"cpu":{"0":{"governor":"performance"}}})).unwrap();
        original.merge(update);
        assert_eq!(
            original.controls.get(&Control::CpuRange(0)),
            Some(&Target::CpuRange {
                min: 1000,
                max: 2000
            })
        );
        assert_eq!(
            original.controls.get(&Control::CpuGovernor(0)),
            Some(&Target::CpuGovernor("performance".to_string()))
        );
        assert_eq!(
            original.controls.get(&Control::CpuGovernor(4)),
            Some(&Target::CpuGovernor("schedutil".to_string()))
        );
    }
    #[test]
    fn profile_merge_replaces_only_specified_controls() {
        let mut original = Profile::parse(&json!({"enabled":true,"touch":2,"gpu":1,"cpu":{"0":{"range":[1000,2000]},"4":{"governor":"schedutil"}}})).unwrap();
        let update = Profile::parse(&json!({"enabled":true,"gpu":2})).unwrap();
        original.merge(update);
        assert_eq!(original.controls.get(&Control::Gpu), Some(&Target::Gpu(2)));
        assert_eq!(
            original.controls.get(&Control::Touch),
            Some(&Target::Touch(2))
        );
        assert_eq!(
            original.controls.get(&Control::CpuRange(0)),
            Some(&Target::CpuRange {
                min: 1000,
                max: 2000
            })
        );
        assert!(original.enabled);
    }
    #[test]
    fn multi_user_profiles_never_share_an_owner() {
        let config = Config {
            profiles: BTreeMap::from([(app(), profile())]),
            ..Config::default()
        };
        assert!(
            !config
                .profiles
                .contains_key(&App::new(10, "com.example.game").unwrap())
        );
    }
    #[test]
    fn empty_or_disabled_profile_is_global_not_false_active() {
        let mut h = hardware();
        let mut owner = Ownership::default();
        for p in [
            Profile::parse(&json!({"enabled":true})).unwrap(),
            Profile::parse(&json!({"enabled":false,"gpu":1})).unwrap(),
        ] {
            owner
                .transition(&mut h, Some(&app()), Some(&p), true, true)
                .unwrap();
            assert_eq!(owner.status, Status::Global);
        }
        assert_eq!(h.writes, 0);
    }
    #[test]
    fn resetting_current_profile_releases_all_borrowed_controls() {
        let mut config = Config {
            enabled: true,
            ..Config::default()
        };
        config.profiles.insert(app(), profile());
        let mut h = hardware();
        let original = h.values.clone();
        let mut owner = Ownership::default();
        owner
            .transition(
                &mut h,
                Some(&app()),
                config.profiles.get(&app()),
                true,
                config.enabled,
            )
            .unwrap();
        config.profiles.remove(&app());
        owner
            .transition(
                &mut h,
                Some(&app()),
                config.profiles.get(&app()),
                true,
                config.enabled,
            )
            .unwrap();
        assert_eq!(h.values, original);
        assert_eq!(owner.status, Status::Global);
    }
    #[test]
    fn identical_profiles_change_owner_without_redundant_writes() {
        let mut h = hardware();
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&app()), Some(&profile()), true, true)
            .unwrap();
        let other = App::new(10, "com.example.game").unwrap();
        owner
            .transition(&mut h, Some(&other), Some(&profile()), true, true)
            .unwrap();
        assert_eq!(owner.status, Status::Active(other));
        assert_eq!(h.writes, 2);
    }
    #[test]
    fn corruption_is_reported_not_silently_enabled() {
        assert!(Config::parse("broken").is_err());
        assert!(Config::parse(r#"{"schema":1,"enabled":true,"profiles":{}}"#).is_err());
        assert!(Config::parse(&" ".repeat(MAX_CONFIG_BYTES as usize + 1)).is_err());
    }
    #[test]
    fn resumed_events_support_vendor_formats_but_not_class_only_records() {
        assert_eq!(
            resumed_app(
                "I/wm_set_resumed_activity: [0,com.miui.home/.launcher.Launcher,resumeTopActivity]"
            ),
            Some(App::new(0, "com.miui.home").unwrap())
        );
        assert_eq!(
            resumed_app(
                "I/wm_resume_activity: [10,203208245,1072,tw.nekomimi.nekogram/org.telegram.messenger.MusheenIcon]"
            ),
            Some(App::new(10, "tw.nekomimi.nekogram").unwrap())
        );
        assert_eq!(
            resumed_app(
                "I/wm_on_resume_called: [0,203208245,org.telegram.messenger.MusheenIcon,RESUME_ACTIVITY,2]"
            ),
            None
        );
        assert_eq!(
            resumed_app("wm_resume_activity: [0,com.app;reboot/.Main]"),
            None
        );
    }
    #[test]
    fn durable_storage_is_private_and_missing_is_disabled() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("dash-profiles-test-{}-{nonce}", std::process::id()));
        let path = dir.join("profiles.json");
        assert_eq!(Config::load(&path).unwrap(), Config::default());
        let config = Config {
            profiles: BTreeMap::from([(app(), profile())]),
            ..Config::default()
        };
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn a_uclamp_profile_round_trips_and_rejects_out_of_range_requests() {
        let p = Profile::parse(&json!({"enabled":true,"uclamp":{"min":200,"max":1024}})).unwrap();
        assert_eq!(Profile::parse(&p.json()).unwrap(), p);
        assert!(Profile::parse(&json!({"uclamp":{"min":0,"max":1025}})).is_err());
        assert!(Profile::parse(&json!({"uclamp":{"min":600,"max":400}})).is_err());
        let caps = Capabilities {
            uclamp: true,
            ..Default::default()
        };
        caps.validate(&p).unwrap();
        assert!(
            caps.validate(&Profile::parse(&json!({"uclamp":{"min":0,"max":1024}})).unwrap())
                .is_ok()
        );
        let unsupported = Capabilities::default();
        assert!(unsupported.validate(&p).is_err());
    }
    #[test]
    fn an_fpsgo_profile_round_trips_and_is_refused_without_the_node() {
        let p = Profile::parse(&json!({"enabled":true,"fpsgo":false})).unwrap();
        assert_eq!(Profile::parse(&p.json()).unwrap(), p);
        let caps = Capabilities {
            fpsgo: true,
            ..Default::default()
        };
        caps.validate(&p).unwrap();
        assert!(Capabilities::default().validate(&p).is_err());
    }
    #[test]
    fn a_brightness_profile_round_trips_and_refuses_a_dark_panel() {
        let p = Profile::parse(&json!({"enabled":true,"brightness":120})).unwrap();
        assert_eq!(
            p.controls.get(&Control::Brightness),
            Some(&Target::Brightness(120))
        );
        assert_eq!(Profile::parse(&p.json()).unwrap(), p);
        // The full range is accepted, and zero is not: a dark panel is not a
        // setting a profile may leave behind.
        assert!(Profile::parse(&json!({"brightness":1})).is_ok());
        assert!(Profile::parse(&json!({"brightness":255})).is_ok());
        assert!(Profile::parse(&json!({"brightness":0})).is_err());
        assert!(Profile::parse(&json!({"brightness":256})).is_err());
        let caps = Capabilities {
            brightness: true,
            ..Default::default()
        };
        caps.validate(&p).unwrap();
        assert!(Capabilities::default().validate(&p).is_err());
    }
    #[test]
    fn switching_apps_restores_the_first_app_before_applying_the_second() {
        // A user switching from a game to a chat app: the game's overrides
        // must be gone and the chat app's must be in place with its own
        // originals, never the game's.
        #[derive(Default)]
        struct Map(BTreeMap<Control, Target>);
        impl Hardware for Map {
            type Saved = Target;
            fn capture(&mut self, c: &Control) -> Result<Target, String> {
                Ok(self.0.get(c).cloned().ok_or("missing original")?)
            }
            fn apply(&mut self, c: &Control, t: &Target) -> Result<(), String> {
                self.0.insert(c.clone(), t.clone());
                Ok(())
            }
            fn restore(&mut self, c: &Control, s: &Target) -> Result<(), String> {
                self.0.insert(c.clone(), s.clone());
                Ok(())
            }
        }
        let mut h = Map(BTreeMap::from([
            (Control::Touch, Target::Touch(0)),
            (Control::Brightness, Target::Brightness(200)),
            (Control::Swappiness, Target::Swappiness(100)),
        ]));
        let game = App::new(0, "com.example.game").unwrap();
        let chat = App::new(0, "com.example.chat").unwrap();
        let game_profile = Profile::parse(&json!({
            "enabled": true,
            "touch": 2,
            "brightness": 40,
            "swappiness": 20
        }))
        .unwrap();
        let chat_profile = Profile::parse(&json!({"enabled": true, "touch": 1})).unwrap();
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&game), Some(&game_profile), true, true)
            .unwrap();
        assert_eq!(h.0[&Control::Touch], Target::Touch(2));
        assert_eq!(h.0[&Control::Brightness], Target::Brightness(40));
        assert_eq!(h.0[&Control::Swappiness], Target::Swappiness(20));
        owner
            .transition(&mut h, Some(&chat), Some(&chat_profile), true, true)
            .unwrap();
        // The game's extra controls were restored, and only the chat app's
        // touch override is held.
        assert_eq!(h.0[&Control::Touch], Target::Touch(1));
        assert_eq!(h.0[&Control::Brightness], Target::Brightness(200));
        assert_eq!(h.0[&Control::Swappiness], Target::Swappiness(100));
        assert_eq!(owner.applied_mask(), control_bit(&Control::Touch));
        assert_eq!(owner.status, Status::Active(chat.clone()));
        // Leaving the chat app restores the touch rate too.
        owner.transition(&mut h, None, None, true, true).unwrap();
        assert_eq!(h.0[&Control::Touch], Target::Touch(0));
        assert_eq!(owner.status, Status::Global);
    }
    #[test]
    fn brightness_and_swappiness_are_applied_owned_and_restored_like_any_control() {
        // A hardware map holding every control the profile asks for, with a
        // distinct original per control so a leaked override is visible.
        #[derive(Default)]
        struct Map(BTreeMap<Control, Target>);
        impl Hardware for Map {
            type Saved = Target;
            fn capture(&mut self, c: &Control) -> Result<Target, String> {
                Ok(self.0.get(c).cloned().ok_or("missing original")?)
            }
            fn apply(&mut self, c: &Control, t: &Target) -> Result<(), String> {
                self.0.insert(c.clone(), t.clone());
                Ok(())
            }
            fn restore(&mut self, c: &Control, s: &Target) -> Result<(), String> {
                self.0.insert(c.clone(), s.clone());
                Ok(())
            }
        }
        let mut h = Map(BTreeMap::from([
            (Control::Brightness, Target::Brightness(200)),
            (Control::Swappiness, Target::Swappiness(100)),
        ]));
        let profile = Profile::parse(&json!({
            "enabled": true,
            "brightness": 40,
            "swappiness": 20
        }))
        .unwrap();
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&app()), Some(&profile), true, true)
            .unwrap();
        // Both controls are applied and reported in the ownership mask.
        assert_eq!(h.0[&Control::Brightness], Target::Brightness(40));
        assert_eq!(h.0[&Control::Swappiness], Target::Swappiness(20));
        assert_ne!(owner.applied_mask() & control_bit(&Control::Brightness), 0);
        assert_ne!(owner.applied_mask() & control_bit(&Control::Swappiness), 0);
        // Leaving restores the originals and clears the mask.
        owner.transition(&mut h, None, None, true, true).unwrap();
        assert_eq!(h.0[&Control::Brightness], Target::Brightness(200));
        assert_eq!(h.0[&Control::Swappiness], Target::Swappiness(100));
        assert_eq!(owner.applied_mask(), 0);
    }
    #[test]
    fn a_drifted_brightness_or_swappiness_is_written_again() {
        #[derive(Default)]
        struct Drifting {
            values: BTreeMap<Control, Target>,
            originals: BTreeMap<Control, Target>,
        }
        impl Hardware for Drifting {
            type Saved = Target;
            fn capture(&mut self, c: &Control) -> Result<Target, String> {
                self.originals
                    .get(c)
                    .or_else(|| self.values.get(c))
                    .cloned()
                    .ok_or_else(|| "missing original".to_string())
            }
            fn apply(&mut self, c: &Control, t: &Target) -> Result<(), String> {
                self.values.insert(c.clone(), t.clone());
                Ok(())
            }
            fn restore(&mut self, c: &Control, s: &Target) -> Result<(), String> {
                self.values.insert(c.clone(), s.clone());
                Ok(())
            }
            fn is_live(&mut self, c: &Control, t: &Target) -> Option<bool> {
                Some(self.values.get(c) == Some(t))
            }
        }
        let mut h = Drifting {
            values: BTreeMap::from([
                (Control::Brightness, Target::Brightness(200)),
                (Control::Swappiness, Target::Swappiness(100)),
            ]),
            originals: BTreeMap::from([
                (Control::Brightness, Target::Brightness(200)),
                (Control::Swappiness, Target::Swappiness(100)),
            ]),
        };
        let profile = Profile::parse(&json!({
            "enabled": true,
            "brightness": 40,
            "swappiness": 20
        }))
        .unwrap();
        let mut owner = Ownership::default();
        owner
            .transition(&mut h, Some(&app()), Some(&profile), true, true)
            .unwrap();
        // The platform takes both settings back.
        h.values
            .insert(Control::Brightness, Target::Brightness(200));
        h.values
            .insert(Control::Swappiness, Target::Swappiness(100));
        owner
            .transition(&mut h, Some(&app()), Some(&profile), true, true)
            .unwrap();
        assert_eq!(h.values[&Control::Brightness], Target::Brightness(40));
        assert_eq!(h.values[&Control::Swappiness], Target::Swappiness(20));
        // Leaving still restores the originals, not the drifted values.
        owner.transition(&mut h, None, None, true, true).unwrap();
        assert_eq!(h.values[&Control::Brightness], Target::Brightness(200));
        assert_eq!(h.values[&Control::Swappiness], Target::Swappiness(100));
    }
    #[test]
    fn a_swappiness_profile_round_trips_across_the_full_range() {
        let p = Profile::parse(&json!({"enabled":true,"swappiness":60})).unwrap();
        assert_eq!(
            p.controls.get(&Control::Swappiness),
            Some(&Target::Swappiness(60))
        );
        assert_eq!(Profile::parse(&p.json()).unwrap(), p);
        // Zero is a real setting here, unlike brightness: the kernel then
        // avoids swap almost entirely.
        assert!(Profile::parse(&json!({"swappiness":0})).is_ok());
        assert!(Profile::parse(&json!({"swappiness":200})).is_ok());
        assert!(Profile::parse(&json!({"swappiness":201})).is_err());
        let caps = Capabilities {
            swappiness: true,
            ..Default::default()
        };
        caps.validate(&p).unwrap();
        assert!(Capabilities::default().validate(&p).is_err());
        // The ownership mask gives swappiness its own bit.
        assert_eq!(control_bit(&Control::Swappiness), 1 << 10);
    }
    #[test]
    fn a_gpu_range_round_trips_and_only_accepts_published_clocks() {
        let p = Profile::parse(&json!({"enabled":true,"gpuRange":{"min":338,"max":1612}})).unwrap();
        assert_eq!(
            p.controls.get(&Control::GpuRange),
            Some(&Target::GpuRange {
                min: 338,
                max: 1612
            })
        );
        assert_eq!(Profile::parse(&p.json()).unwrap(), p);
        // An exact lock is a range whose floor is its ceiling.
        let lock = Profile::parse(&json!({"gpuRange":{"min":900,"max":900}})).unwrap();
        assert_eq!(Profile::parse(&lock.json()).unwrap(), lock);
        assert!(Profile::parse(&json!({"gpuRange":{"min":1612,"max":338}})).is_err());
        assert!(Profile::parse(&json!({"gpuRange":{"min":338,"max":99999}})).is_err());

        let caps = Capabilities {
            gpu_frequencies: BTreeSet::from([338, 598, 900, 1612]),
            ..Default::default()
        };
        caps.validate(&p).unwrap();
        caps.validate(&lock).unwrap();
        // A clock the driver does not publish is rejected, never guessed.
        assert!(
            caps.validate(&Profile::parse(&json!({"gpuRange":{"min":338,"max":1000}})).unwrap())
                .is_err()
        );
        assert!(Capabilities::default().validate(&p).is_err());
    }
}
