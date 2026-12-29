//! Android adapters for Per-App Controls. No UI process or root prompt owns
//! profile lifetimes; the authenticated daemon does.
use super::app_controls::{
    App, Capabilities, Config, Control, Hardware, Ownership, Profile, Status, Target,
};
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader};
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc,
};

thread_local! { static TRANSIENT: Cell<bool> = const { Cell::new(false) }; }
pub(super) fn transient_write() -> bool {
    TRANSIENT.with(Cell::get)
}
struct Temporary(bool);
impl Temporary {
    fn begin() -> Self {
        Self(TRANSIENT.with(|v| v.replace(true)))
    }
}
impl Drop for Temporary {
    fn drop(&mut self) {
        TRANSIENT.with(|v| v.set(self.0));
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    state: PersistedState,
    #[serde(default)]
    live: Value,
}
static ORIGINALS: OnceLock<Mutex<BTreeMap<String, Saved>>> = OnceLock::new();
static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();
/// What the reader learned about a foreground change.
#[derive(Clone, Debug)]
pub(super) enum Wake {
    /// A resume event named the app that took the foreground. The event
    /// carries the user and the component, so the foreground is known without
    /// asking the framework for it.
    Resumed(App),
    /// The foreground may have changed and the authoritative source has to be
    /// read.
    Changed,
}

static WAKE: OnceLock<mpsc::SyncSender<Wake>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);
static RECOVERY_READY: AtomicBool = AtomicBool::new(false);

struct Runtime {
    config: Config,
    config_error: Option<String>,
    owner: Ownership<Saved>,
    foreground: Option<App>,
    error: Option<String>,
    watching: bool,
    /// Where the last foreground answer came from. A resume event names the
    /// app outright; anything else had to be read from the framework.
    source: &'static str,
    /// When the framework first reported a foreground that owns no profile.
    ///
    /// A release hands the controls back to the global profile, and a moment
    /// later the app's profile applies them again. The framework reports
    /// transient foreground losses the same way as real ones, so the release
    /// is only honoured once the new foreground has outlived the grace
    /// window. A resume event still applies immediately.
    release_seen: Option<Instant>,
    /// Profiles that apply while a condition holds and no foreground app
    /// owns the controls. The strongest match wins, so a charging profile
    /// outranks one for the screen being off.
    stack: conditional::Stack,
}
fn runtime() -> &'static Mutex<Runtime> {
    RUNTIME.get_or_init(|| {
        let loaded = Config::load(&state_dir().join("app-profiles.json"));
        let config_error = loaded.as_ref().err().cloned();
        Mutex::new(Runtime {
            config: loaded.unwrap_or_default(),
            config_error,
            owner: Ownership::default(),
            foreground: None,
            error: None,
            watching: false,
            source: "none",
            release_seen: None,
            stack: conditional::Stack::load(),
        })
    })
}
fn originals() -> &'static Mutex<BTreeMap<String, Saved>> {
    ORIGINALS.get_or_init(|| Mutex::new(BTreeMap::new()))
}
fn key(control: &Control) -> String {
    match control {
        Control::Touch => "touch".into(),
        Control::Gpu => "gpu".into(),
        Control::GpuRange => "gpuRange".into(),
        Control::Refresh => "refresh".into(),
        Control::CpuCores => "cores".into(),
        Control::CpuRange(p) => format!("range{p}"),
        Control::CpuGovernor(p) => format!("governor{p}"),
        Control::UClamp => "uclamp".into(),
        Control::FpsGo => "fpsgo".into(),
        Control::Brightness => "brightness".into(),
        Control::Swappiness => "swappiness".into(),
    }
}
fn control(key: &str) -> Option<Control> {
    match key {
        "touch" => Some(Control::Touch),
        "gpu" => Some(Control::Gpu),
        "gpuRange" => Some(Control::GpuRange),
        "refresh" => Some(Control::Refresh),
        "cores" => Some(Control::CpuCores),
        "uclamp" => Some(Control::UClamp),
        "fpsgo" => Some(Control::FpsGo),
        "brightness" => Some(Control::Brightness),
        "swappiness" => Some(Control::Swappiness),
        _ => [0, 4, 7].into_iter().find_map(|p| {
            if key == format!("range{p}") {
                Some(Control::CpuRange(p))
            } else if key == format!("governor{p}") {
                Some(Control::CpuGovernor(p))
            } else {
                None
            }
        }),
    }
}
fn copy_preference(c: &Control, from: &PersistedState, to: &mut PersistedState) {
    match c {
        Control::Touch => to.touch = from.touch,
        Control::CpuCores => {
            to.cpu_manual = from.cpu_manual;
            to.cpu_online_mask = from.cpu_online_mask;
        }
        Control::CpuRange(0) => {
            to.cpu_min_freq0 = from.cpu_min_freq0;
            to.cpu_max_freq0 = from.cpu_max_freq0;
        }
        Control::CpuRange(4) => {
            to.cpu_min_freq4 = from.cpu_min_freq4;
            to.cpu_max_freq4 = from.cpu_max_freq4;
        }
        Control::CpuRange(7) => {
            to.cpu_min_freq7 = from.cpu_min_freq7;
            to.cpu_max_freq7 = from.cpu_max_freq7;
        }
        Control::CpuGovernor(0) => to.cpu0 = from.cpu0.clone(),
        Control::CpuGovernor(4) => to.cpu4 = from.cpu4.clone(),
        Control::CpuGovernor(7) => to.cpu7 = from.cpu7.clone(),
        // The swappiness setter persists the value it wrote, so the global
        // preference has to be put back when the profile leaves.
        Control::Swappiness => to.zram_swappiness = from.zram_swappiness,
        Control::Gpu => {
            to.perf = from.perf;
            to.gpu = from.gpu.clone();
            to.gpu_profile_cpu_isolated = from.gpu_profile_cpu_isolated;
            to.gpu_min_freq_mhz = from.gpu_min_freq_mhz;
            to.gpu_max_freq_mhz = from.gpu_max_freq_mhz;
            to.gpu_governor = from.gpu_governor.clone();
            to.gpu_ged_boost = from.gpu_ged_boost;
            to.gpu_uncap = from.gpu_uncap;
            to.gpu_power_policy = from.gpu_power_policy.clone();
        }
        Control::GpuRange => {
            to.gpu_min_freq_mhz = from.gpu_min_freq_mhz;
            to.gpu_max_freq_mhz = from.gpu_max_freq_mhz;
            to.gpu_governor = from.gpu_governor.clone();
            to.gpu_ged_boost = from.gpu_ged_boost;
            to.gpu_uncap = from.gpu_uncap;
            to.gpu_power_policy = from.gpu_power_policy.clone();
        }
        _ => {}
    }
}
pub(super) fn global_preferences(effective: &PersistedState) -> Result<PersistedState, String> {
    let entries = originals()
        .lock()
        .map_err(|_| "per-app originals lock poisoned")?;
    let mut global = effective.clone();
    for (name, saved) in entries.iter() {
        if let Some(c) = control(name) {
            copy_preference(&c, &saved.state, &mut global);
        }
        if name.starts_with("range") {
            global.cpu_thermal_mode_prev = saved.state.cpu_thermal_mode_prev;
        }
    }
    Ok(global)
}
fn atomic_json(path: &Path, value: &Value) -> Result<(), String> {
    let dir = path.parent().ok_or("missing state directory")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .custom_flags(0x20000)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    file.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    file.write_all(value.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    fs::rename(tmp, path).map_err(|e| e.to_string())?;
    fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}
fn journal(entries: &BTreeMap<String, Saved>) -> Result<(), String> {
    atomic_json(
        &state_dir().join("app-recovery.json"),
        &serde_json::to_value(entries).map_err(|e| e.to_string())?,
    )
}
fn cli(program: &str, args: &[&str]) -> Result<String, String> {
    let result = run_process_with_timeout(program, args, Duration::from_secs(3))?;
    let stderr = String::from_utf8_lossy(&result.stderr);
    if !result.status.success()
        || stderr.contains("Exception")
        || stderr.contains("Permission Denial")
    {
        return Err(format!(
            "Android command rejected: {} {}",
            result.status,
            stderr.trim()
        ));
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}
fn current_user() -> Result<u32, String> {
    cli("/system/bin/cmd", &["activity", "get-current-user"])?
        .parse()
        .map_err(|_| "current Android user unavailable".into())
}
fn settings(user: u32, op: &str, key: &str, value: Option<&str>) -> Result<String, String> {
    let user = user.to_string();
    let mut args = vec!["settings", "--user", &user, op, "system", key];
    if let Some(value) = value {
        args.push(value);
    }
    cli("/system/bin/cmd", &args)
}

struct Adapter {
    captured: BTreeMap<String, Saved>,
}
impl Adapter {
    fn new() -> Self {
        Self {
            captured: BTreeMap::new(),
        }
    }
}
impl Hardware for Adapter {
    type Saved = Saved;
    fn capture(&mut self, c: &Control) -> Result<Saved, String> {
        let effective = persisted_state()
            .lock()
            .map_err(|_| "state lock poisoned")?
            .clone();
        let state = global_preferences(&effective)?;
        let live = match c {
            Control::CpuRange(p) => json!([
                read_cpu_cluster_limit(*p as i32, "scaling_min_freq")?,
                read_cpu_cluster_limit(*p as i32, "scaling_max_freq")?,
                read_mi_thermal_config_mode().unwrap_or(-1)
            ]),
            Control::CpuGovernor(p) => json!(read_trimmed(format!(
                "/sys/devices/system/cpu/cpufreq/policy{p}/scaling_governor"
            ))?),
            Control::Refresh => {
                let user = current_user()?;
                json!({"user":user,"min":settings(user,"get","min_refresh_rate",None)?,"max":settings(user,"get","peak_refresh_rate",None)?,
                    "preferred":cli("/system/bin/cmd",&["display","get-user-preferred-display-mode","0"])?,
                    "vendor":capture_vendor_refresh(user)?})
            }
            Control::UClamp => read_cpu_uclamp(),
            Control::FpsGo => read_fpsgo(),
            Control::Brightness => json!({
                "level": dash_settings_get("system", "screen_brightness")
                    .and_then(|value| value.parse::<u16>().ok())
            }),
            Control::Swappiness => json!(crate::zram_get_swappiness()),
            Control::GpuRange => json!({
                "min": gpu_get_min_freq_mhz(),
                "max": gpu_get_max_freq_mhz()
            }),
            _ => Value::Null,
        };
        let saved = Saved { state, live };
        self.captured.insert(key(c), saved.clone());
        Ok(saved)
    }
    fn apply(&mut self, c: &Control, target: &Target) -> Result<(), String> {
        let name = key(c);
        {
            let mut entries = originals().lock().map_err(|_| "originals lock poisoned")?;
            if !entries.contains_key(&name) {
                let saved = self
                    .captured
                    .get(&name)
                    .ok_or("missing per-app recovery original")?;
                let mut candidate = entries.clone();
                candidate.insert(name.clone(), saved.clone());
                journal(&candidate)?;
                *entries = candidate;
            }
        }
        let _temporary = Temporary::begin();
        match (c, target) {
            (Control::Touch, Target::Touch(v)) => set_touch_profile(*v as i32),
            (Control::Gpu, Target::Gpu(v)) => apply_performance_profile_borrowed(*v as i32),
            (Control::GpuRange, Target::GpuRange { min, max }) => {
                apply_gpu_range_borrowed(*min as i32, *max as i32)
            }
            (Control::CpuRange(p), Target::CpuRange { min, max }) => {
                set_cpu_cluster_freq_range(*p as i32, *min as i32, *max as i32)
            }
            (Control::CpuGovernor(p), Target::CpuGovernor(v)) => {
                set_cpu_governor(*p as i32, v)?;
                mutate_persisted_state(|s| match p {
                    0 => s.cpu0 = v.clone(),
                    4 => s.cpu4 = v.clone(),
                    7 => s.cpu7 = v.clone(),
                    _ => {}
                })
            }
            (Control::UClamp, Target::UClamp { min, max }) => set_cpu_uclamp(*min, *max),
            (Control::FpsGo, Target::FpsGo(enabled)) => set_fpsgo_enabled(*enabled),
            (Control::Brightness, Target::Brightness(level)) => set_screen_brightness(*level),
            (Control::Swappiness, Target::Swappiness(level)) => {
                crate::set_zram_swappiness(*level as i32)
            }
            (Control::CpuCores, Target::CpuCores(mask)) => {
                set_cpu_manual(true)?;
                apply_saved_cpu_mask(*mask as i32)?;
                mutate_persisted_state(|s| s.cpu_online_mask = *mask as i32)
            }
            (Control::Refresh, Target::Refresh(hz)) => apply_refresh(*hz),
            _ => Err("invalid per-app target".into()),
        }
    }
    /// Whether the hardware still holds the target.
    ///
    /// The platform's own services take these nodes back: the power HAL
    /// publishes its own GPU state, and the stock ROM re-asserts the touch
    /// rate on every screen on. A profile that was applied once and then
    /// taken back is not a profile that is in effect, so the control is
    /// written again when it has drifted.
    fn is_live(&mut self, c: &Control, target: &Target) -> Option<bool> {
        match (c, target) {
            (Control::Gpu, Target::Gpu(v)) => Some(gpu_profile_configured(*v as i32)),
            (Control::GpuRange, Target::GpuRange { min, max }) => {
                Some(gpu_range_configured(*min as i32, *max as i32))
            }
            (Control::Touch, Target::Touch(v)) => Some(touch_profile_is_live(*v as i32)),
            (Control::Brightness, Target::Brightness(v)) => Some(
                dash_settings_get("system", "screen_brightness").as_deref()
                    == Some(v.to_string().as_str()),
            ),
            (Control::Swappiness, Target::Swappiness(v)) => {
                Some(crate::zram_get_swappiness() == *v as i32)
            }
            _ => None,
        }
    }
    fn restore(&mut self, c: &Control, saved: &Saved) -> Result<(), String> {
        {
            let _temporary = Temporary::begin();
            match c {
                Control::Touch => set_touch_profile(saved.state.touch.max(0))?,
                Control::Gpu => {
                    apply_performance_profile(saved.state.perf)?;
                    let min = saved.state.gpu_min_freq_mhz;
                    let max = saved.state.gpu_max_freq_mhz;
                    if min > 0 && max >= min {
                        set_gpu_min_freq(338)?;
                        set_gpu_max_freq(max)?;
                        set_gpu_min_freq(min)?;
                    }
                    let governor = if !saved.state.gpu_governor.is_empty() {
                        &saved.state.gpu_governor
                    } else {
                        &saved.state.gpu
                    };
                    if !governor.is_empty() {
                        set_gpu_governor(governor)?;
                    }
                    if !saved.state.gpu_power_policy.is_empty() {
                        set_gpu_power_policy(&saved.state.gpu_power_policy)?;
                    }
                    if saved.state.gpu_uncap == 1 {
                        set_gpu_uncap(true)?;
                    }
                }
                Control::GpuRange => {
                    let mut min = saved.state.gpu_min_freq_mhz;
                    let mut max = saved.state.gpu_max_freq_mhz;
                    if min <= 0 || max < min {
                        min = saved
                            .live
                            .get("min")
                            .and_then(Value::as_i64)
                            .unwrap_or(DASH_GPU_FLOOR_MHZ as i64)
                            as i32;
                        max = saved
                            .live
                            .get("max")
                            .and_then(Value::as_i64)
                            .unwrap_or(DASH_GPU_TOP_MHZ as i64)
                            as i32;
                    }
                    if min > 0 && max >= min {
                        set_gpu_min_freq(338)?;
                        set_gpu_max_freq(max)?;
                        set_gpu_min_freq(min)?;
                    }
                    let governor = if !saved.state.gpu_governor.is_empty() {
                        &saved.state.gpu_governor
                    } else {
                        &saved.state.gpu
                    };
                    if !governor.is_empty() {
                        set_gpu_governor(governor)?;
                    }
                    if !saved.state.gpu_power_policy.is_empty() {
                        set_gpu_power_policy(&saved.state.gpu_power_policy)?;
                    }
                    if saved.state.gpu_uncap == 1 {
                        set_gpu_uncap(true)?;
                    }
                }
                Control::CpuRange(p) => {
                    let desired = persisted_cpu_range(&saved.state, *p as i32).unwrap_or((
                        saved.live[0]
                            .as_i64()
                            .ok_or("missing original CPU minimum")? as i32,
                        saved.live[1]
                            .as_i64()
                            .ok_or("missing original CPU maximum")? as i32,
                    ));
                    apply_cluster_freq_controls(*p as i32, desired.0, desired.1)?;
                }
                Control::CpuGovernor(p) => set_cpu_governor(
                    *p as i32,
                    saved.live.as_str().ok_or("missing original governor")?,
                )?,
                Control::CpuCores => {
                    if saved.state.cpu_manual == 1 {
                        set_cpu_manual(true)?;
                        apply_saved_cpu_mask(saved.state.cpu_online_mask)?;
                    } else {
                        set_cpu_manual(false)?;
                    }
                }
                Control::Refresh => restore_refresh(&saved.live)?,
                Control::UClamp => restore_cpu_uclamp(&saved.live)?,
                Control::FpsGo => {
                    if let Some(enabled) = saved.live.get("enabled").and_then(Value::as_i64) {
                        set_fpsgo_enabled(enabled != 0)?;
                    }
                }
                Control::Brightness => {
                    if let Some(level) = saved.live.get("level").and_then(Value::as_u64)
                        && (1..=255).contains(&level)
                    {
                        set_screen_brightness(level as u16)?;
                    }
                }
                Control::Swappiness => {
                    if let Some(level) = saved.live.as_i64()
                        && (0..=200).contains(&level)
                    {
                        crate::set_zram_swappiness(level as i32)?;
                    }
                }
            }
        }
        // The preferences of the device are restored and saved here, outside
        // the borrowed scope: a profile that only borrows a control must not
        // leave the preferences of the device changed.
        mutate_persisted_state(|state| copy_preference(c, &saved.state, state))?;
        if matches!(c, Control::CpuRange(_)) {
            let _lock = cpu_freq_apply_lock()
                .lock()
                .map_err(|_| "CPU apply lock poisoned")?;
            let ranges_active = persisted_cpu_ranges_active(
                &persisted_state()
                    .lock()
                    .map_err(|_| "state lock poisoned")?
                    .clone(),
            );
            if !ranges_active {
                // A restarted daemon may have captured the temporary thermal
                // mode as its startup baseline. The journal owns the original.
                let original = saved
                    .live
                    .get(2)
                    .and_then(Value::as_i64)
                    .map(|v| v as i32)
                    .unwrap_or(saved.state.cpu_thermal_mode_prev);
                if original >= 0 {
                    mutate_persisted_state(|state| state.cpu_thermal_mode_prev = original)?;
                }
                restore_cpu_thermal_mode_unlocked()?;
            }
        }
        let mut entries = originals().lock().map_err(|_| "originals lock poisoned")?;
        let mut candidate = entries.clone();
        candidate.remove(&key(c));
        journal(&candidate)?;
        *entries = candidate;
        Ok(())
    }
}

fn refresh_modes(raw: &str) -> BTreeSet<u16> {
    raw.split("fps=")
        .skip(1)
        .filter_map(|part| {
            part.split(|c: char| !c.is_ascii_digit() && c != '.')
                .next()?
                .parse::<f64>()
                .ok()
        })
        .filter_map(|hz| {
            [60, 90, 120]
                .into_iter()
                .find(|v| (hz - *v as f64).abs() < 0.1)
        })
        .collect()
}
fn preferred_mode(raw: &str) -> Result<(i32, i32, f64), String> {
    if raw.trim() == "User preferred display mode: null" {
        return Ok((-1, -1, 0.0));
    }
    let values: Vec<_> = raw
        .strip_prefix("User preferred display mode:")
        .ok_or("display preference API unsupported")?
        .split_whitespace()
        .collect();
    if values.len() != 3 {
        return Err("invalid display preference reply".into());
    }
    let width = values[0].parse().map_err(|_| "invalid preferred width")?;
    let height = values[1].parse().map_err(|_| "invalid preferred height")?;
    let hz = values[2]
        .parse::<f64>()
        .map_err(|_| "invalid preferred refresh")?;
    if !hz.is_finite() {
        return Err("invalid preferred refresh".into());
    }
    Ok((width, height, hz))
}
fn physical_mode(raw: &str, hz: u16) -> Result<(i32, i32), String> {
    for block in raw.split('{') {
        let number = |key: &str| -> Option<f64> {
            block
                .split_once(key)?
                .1
                .split(|c: char| !c.is_ascii_digit() && c != '.')
                .next()?
                .parse()
                .ok()
        };
        if number("fps=").is_some_and(|rate| (rate - hz as f64).abs() < 0.1) {
            let w = number("width=").ok_or("display width missing")? as i32;
            let h = number("height=").ok_or("display height missing")? as i32;
            if w > 0 && h > 0 {
                return Ok((w, h));
            }
        }
    }
    Err("supported physical display mode unavailable".into())
}
fn apply_refresh(hz: u16) -> Result<(), String> {
    let user = current_user()?;
    let saved = originals()
        .lock()
        .map_err(|_| "originals lock poisoned")?
        .get("refresh")
        .cloned()
        .ok_or("refresh original missing")?;
    if hz == 0 {
        return restore_refresh(&saved.live);
    }
    let display = cli(
        "/system/bin/cmd",
        &["display", "get-displays", "-t", "internal"],
    )?;
    if !refresh_modes(&display).contains(&hz) {
        return Err(format!("{hz} Hz is not a supported internal display mode"));
    }
    let rate = hz.to_string();
    let (width, height) = physical_mode(&display, hz)?;
    cli(
        "/system/bin/cmd",
        &[
            "display",
            "set-user-preferred-display-mode",
            &width.to_string(),
            &height.to_string(),
            &rate,
            "0",
        ],
    )?;
    let preferred = preferred_mode(&cli(
        "/system/bin/cmd",
        &["display", "get-user-preferred-display-mode", "0"],
    )?)?;
    if preferred.0 != width || preferred.1 != height || (preferred.2 - hz as f64).abs() > 0.1 {
        return Err("preferred display mode readback rejected".into());
    }
    // Bounds are set once per actual profile transition, not by a refresh-rate
    // tug-of-war loop. The ROM still owns thermal/display safety decisions.
    settings(user, "put", "peak_refresh_rate", Some(&rate))?;
    settings(user, "put", "min_refresh_rate", Some(&rate))?;
    // Some ROMs vote from their own refresh settings instead of AOSP bounds.
    // Only touch existing, numeric refresh controls captured in the journal;
    // never manufacture vendor settings on an unrelated ROM.
    if let Some(entries) = saved.live["vendor"].as_array() {
        for entry in entries {
            let table = entry["table"].as_str().ok_or("missing refresh table")?;
            let key = entry["key"].as_str().ok_or("missing refresh key")?;
            let target = if key == "is_smart_fps" { "0" } else { &rate };
            refresh_setting(user, table, "put", key, Some(target))?;
            if refresh_setting(user, table, "get", key, None)? != target {
                return Err(format!("ROM refresh setting rejected: {key}"));
            }
        }
    }
    for key in ["min_refresh_rate", "peak_refresh_rate"] {
        let readback = settings(user, "get", key, None)?
            .parse::<f64>()
            .map_err(|_| "refresh readback unavailable")?;
        if (readback - hz as f64).abs() > 0.1 {
            return Err("refresh preference readback rejected".into());
        }
    }
    Ok(())
}
fn restore_refresh(saved: &Value) -> Result<(), String> {
    let user = saved["user"].as_u64().ok_or("missing refresh user")? as u32;
    if let Some(entries) = saved["vendor"].as_array() {
        for entry in entries {
            let table = entry["table"].as_str().ok_or("missing refresh table")?;
            let key = entry["key"].as_str().ok_or("missing refresh key")?;
            let value = entry["value"]
                .as_str()
                .ok_or("missing original refresh value")?;
            refresh_setting(user, table, "put", key, Some(value))?;
            if refresh_setting(user, table, "get", key, None)? != value {
                return Err(format!("ROM refresh restore rejected: {key}"));
            }
        }
    }
    let preferred = preferred_mode(
        saved["preferred"]
            .as_str()
            .ok_or("missing original preferred mode")?,
    )?;
    if preferred.0 <= 0 || preferred.1 <= 0 || preferred.2 <= 0.0 {
        cli(
            "/system/bin/cmd",
            &["display", "clear-user-preferred-display-mode", "0"],
        )?;
    } else {
        cli(
            "/system/bin/cmd",
            &[
                "display",
                "set-user-preferred-display-mode",
                &preferred.0.to_string(),
                &preferred.1.to_string(),
                &preferred.2.to_string(),
                "0",
            ],
        )?;
    }
    let actual = preferred_mode(&cli(
        "/system/bin/cmd",
        &["display", "get-user-preferred-display-mode", "0"],
    )?)?;
    if preferred.0 != actual.0 || preferred.1 != actual.1 || (preferred.2 - actual.2).abs() > 0.1 {
        return Err("preferred mode restore readback rejected".into());
    }
    for (key, field) in [("min_refresh_rate", "min"), ("peak_refresh_rate", "max")] {
        let original = saved[field]
            .as_str()
            .ok_or("missing original refresh setting")?;
        if original == "null" {
            settings(user, "delete", key, None)?;
        } else {
            settings(user, "put", key, Some(original))?;
        }
        if settings(user, "get", key, None)? != original {
            return Err("refresh restore readback rejected".into());
        }
    }
    Ok(())
}
fn refresh_setting(
    user: u32,
    table: &str,
    action: &str,
    key: &str,
    value: Option<&str>,
) -> Result<String, String> {
    if !matches!(table, "system" | "secure")
        || !matches!(
            key,
            "user_refresh_rate" | "miui_refresh_rate" | "is_smart_fps"
        )
    {
        return Err("invalid ROM refresh setting".into());
    }
    let user = user.to_string();
    let mut args = vec!["--user", &user, action, table, key];
    if let Some(value) = value {
        args.push(value);
    }
    cli("/system/bin/settings", &args)
}
fn vendor_refresh_value(raw: &str) -> bool {
    raw.parse::<f64>()
        .is_ok_and(|v| v.is_finite() && (30.0..=240.0).contains(&v))
}
fn capture_vendor_refresh(user: u32) -> Result<Value, String> {
    let mut entries = Vec::new();
    for table in ["system", "secure"] {
        for key in ["user_refresh_rate", "miui_refresh_rate"] {
            let value = refresh_setting(user, table, "get", key, None)?;
            if vendor_refresh_value(&value) {
                entries.push(json!({"table":table,"key":key,"value":value}));
            }
        }
    }
    if entries
        .iter()
        .any(|entry| entry["key"] == "miui_refresh_rate")
    {
        let value = refresh_setting(user, "system", "get", "is_smart_fps", None)?;
        if matches!(value.as_str(), "0" | "1") {
            entries.push(json!({"table":"system","key":"is_smart_fps","value":value}));
        }
    }
    Ok(json!(entries))
}
fn capabilities() -> Result<Capabilities, String> {
    let mut caps = Capabilities::default();
    if touch_panel_code() != 0 || vendor_binder::touch_available() {
        caps.touch = BTreeSet::from([0, 1, 2, 3]);
    }
    if gpu_get_min_freq_mhz() > 0 && gpu_get_max_freq_mhz() > 0 {
        caps.gpu = BTreeSet::from([0, 1, 2, 3]);
    }
    let gpu_frequencies = gpu_available_frequencies_mhz();
    if !gpu_frequencies.is_empty() {
        caps.gpu_frequencies = gpu_frequencies.into_iter().collect();
    }
    if let Ok(display) = cli(
        "/system/bin/cmd",
        &["display", "get-displays", "-t", "internal"],
    ) {
        caps.refresh = refresh_modes(&display);
        if !caps.refresh.is_empty() {
            caps.refresh.insert(0);
        }
    }
    for p in [0, 4, 7] {
        let table = cpu_available_frequencies(p as i32)
            .into_iter()
            .map(|v| v as u32)
            .collect();
        caps.cpu_frequencies.insert(p, table);
        let governors = read_trimmed(format!(
            "/sys/devices/system/cpu/cpufreq/policy{p}/scaling_available_governors"
        ))
        .unwrap_or_default();
        caps.cpu_governors.insert(
            p,
            governors
                .split_whitespace()
                .filter(|g| {
                    [
                        "sugov_ext",
                        "conservative",
                        "powersave",
                        "performance",
                        "schedutil",
                    ]
                    .contains(g)
                })
                .map(str::to_owned)
                .collect(),
        );
    }
    caps.manual_cores = Path::new("/sys/devices/system/cpu/cpu1/online").exists();
    caps.uclamp = uclamp_supported();
    caps.fpsgo = fpsgo_supported();
    // The setting is what the backlight adapter writes, so its presence is
    // the capability, exactly like the FPSGO node above.
    caps.brightness = dash_settings_get("system", "screen_brightness").is_some();
    // The kernel's own swappiness knob: its presence is the capability.
    caps.swappiness = std::path::Path::new("/proc/sys/vm/swappiness").exists();
    Ok(caps)
}
fn capabilities_json() -> Result<Value, String> {
    let caps = capabilities()?;
    let mut cpu = json!({});
    for p in [0, 4, 7] {
        cpu[p.to_string()] = json!({"frequencies":caps.cpu_frequencies.get(&p),"governors":caps.cpu_governors.get(&p)});
    }
    Ok(
        json!({"touch":caps.touch,"gpu":caps.gpu,"gpuFrequencies":caps.gpu_frequencies,"refresh":caps.refresh,"cpu":cpu,"cores":caps.manual_cores,
            "uclamp":caps.uclamp,"fpsgo":caps.fpsgo,"brightness":caps.brightness,
            "swappiness":caps.swappiness}),
    )
}
/// The package currently in the foreground, resolved the same way the per-app
/// runtime resolves it. FPS recording uses this so a session is labelled with
/// the game even when the accessibility tracker is stale or not installed.
pub(super) fn foreground_package() -> Option<String> {
    foreground().ok().flatten().map(|app| app.package)
}

/// The out-of-memory adjustment below which the framework keeps a process
/// that is in the foreground. The framework publishes this per process under
/// /proc/pid/oom_score_adj and it is the mechanism Prism's daemon uses to
/// track the top app: it survives a null top resumed activity, because that
/// does not change which processes the framework keeps scheduled.
const PROC_FOREGROUND_ADJ: i32 = 200;

/// One app process seen while scanning /proc.
struct ProcCandidate {
    process: String,
    user: u32,
    adj: i32,
}

/// Whether /proc still shows the app that owns the profile as a foreground
/// process. A null top resumed activity does not demote the game's own
/// processes, so the process scan is the tie-breaker that tells a transient
/// foreground loss (the process is still foreground) from a real one.
fn proc_keeps_foreground(candidates: &[ProcCandidate], app: &App) -> bool {
    candidates.iter().any(|c| {
        c.adj <= PROC_FOREGROUND_ADJ
            && c.user == app.user
            && (c.process == app.package || c.process.starts_with(&format!("{}:", app.package)))
    })
}

/// Scan /proc once for app processes the framework keeps in the foreground.
fn proc_candidates() -> Vec<ProcCandidate> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return out;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        if pid < 100 {
            continue;
        }
        let Ok(cmd) = fs::read_to_string(format!("/proc/{pid}/cmdline")) else {
            continue;
        };
        let Some(process) = cmd.split('\0').next().map(str::to_owned) else {
            continue;
        };
        if process.is_empty() {
            continue;
        }
        let adj = fs::read_to_string(format!("/proc/{pid}/oom_score_adj"))
            .ok()
            .and_then(|raw| raw.trim().parse::<i32>().ok())
            .unwrap_or(1000);
        if adj > PROC_FOREGROUND_ADJ {
            continue;
        }
        let user = fs::read_to_string(format!("/proc/{pid}/status"))
            .ok()
            .and_then(|raw| {
                raw.lines()
                    .find(|line| line.starts_with("Uid:"))
                    .and_then(|line| line.split_whitespace().nth(1))
                    .and_then(|uid| uid.parse::<u32>().ok())
            })
            .map(|uid| uid / 100_000)
            .unwrap_or(0);
        out.push(ProcCandidate { process, user, adj });
    }
    out
}

/// The Android user a package was last resolved to.
///
/// The framework answers most of the time, but when it does not the fallback
/// only has the package name from the accessibility tracker. Without this
/// cache the fallback always assumes user 0, so a dual app or a work profile
/// app (user 10, 999, ...) never matches its own per-app profile even though
/// the daemon saw it in the foreground minutes earlier.
static PACKAGE_USER_CACHE: OnceLock<Mutex<BTreeMap<String, u32>>> = OnceLock::new();

fn remember_package_user(app: &App) {
    if let Ok(mut cache) = PACKAGE_USER_CACHE
        .get_or_init(|| Mutex::new(BTreeMap::new()))
        .lock()
    {
        cache.entry(app.package.clone()).or_insert(app.user);
    }
}

fn remembered_user(package: &str) -> Option<u32> {
    PACKAGE_USER_CACHE
        .get()
        .and_then(|cache| cache.lock().ok())
        .and_then(|cache| cache.get(package).copied())
}

/// The accessibility tracker and the activity manager can disagree while a
/// transition is in flight. The framework wins the decision, but the
/// disagreement is recorded because it is the fingerprint of the per-app
/// profile landing on the wrong app.
fn record_foreground_mismatch(tracker: &str, framework: &str) {
    diagnostics::record(
        diagnostics::AREA_PER_APP,
        "warn",
        "foreground.mismatch",
        &format!("accessibility tracker reports {tracker}, framework reports {framework}"),
    );
}

fn foreground() -> Result<Option<App>, String> {
    // First try the AccessibilityService-based tracker (more efficient)
    if let Some(info) = crate::foreground_app::ForegroundAppTracker::global().current_app()
        && info.is_valid()
    {
        // Try to get user ID from dumpsys (lightweight check)
        if let Ok(raw) = cli("/system/bin/dumpsys", &["activity", "activities"])
            && let Ok(Some(app)) = parse_foreground(&raw)
        {
            remember_package_user(&app);
            if app.package != info.package_name {
                record_foreground_mismatch(&info.package_name, &app.package);
            }
            return Ok(Some(app));
        }
        // Fallback: the framework did not answer, so the user the package was
        // last resolved to is the best answer there is.
        let user = remembered_user(&info.package_name).unwrap_or(0);
        return App::new(user, &info.package_name).map(Some);
    }

    // Fallback to dumpsys parsing
    let raw = cli("/system/bin/dumpsys", &["activity", "activities"])?;
    let app = parse_foreground(&raw)?;
    if let Some(app) = app.as_ref() {
        remember_package_user(app);
    }
    Ok(app)
}
fn parse_foreground(raw: &str) -> Result<Option<App>, String> {
    if raw.lines().any(|line| {
        line.split_whitespace()
            .any(|token| matches!(token, "mSleeping=true" | "mShuttingDown=true"))
    }) {
        return Ok(None);
    }
    let top: Vec<_> = raw
        .lines()
        .filter(|line| line.contains("topResumedActivity="))
        .collect();
    // Floating/split-screen tasks can each be resumed. Prefer the supervisor's
    // focused summary, never the first background/freeform task in Z order.
    let focused = raw
        .lines()
        .find(|line| line.trim_start().starts_with("mTopResumedActivity="))
        .or_else(|| {
            raw.lines()
                .find(|line| line.trim_start().starts_with("ResumedActivity:"))
        })
        .or_else(|| {
            raw.lines()
                .find(|line| line.trim_start().starts_with("mResumedActivity:"))
        })
        .or_else(|| if top.len() == 1 { Some(top[0]) } else { None });
    let Some(line) = focused else {
        if raw.contains("topResumedActivity=null") {
            return Ok(None);
        }
        return Err("top resumed activity unavailable on this ROM".into());
    };
    if line.contains("=null") || line.trim_end().ends_with(": null") {
        return Ok(None);
    }
    let parts: Vec<_> = line.split_whitespace().collect();
    let user = parts
        .iter()
        .find_map(|part| part.strip_prefix('u')?.parse::<u32>().ok())
        .ok_or("foreground user missing")?;
    let component = parts
        .iter()
        .find(|p| p.contains('/'))
        .ok_or("foreground package missing")?;
    App::new(
        user,
        component
            .split_once('/')
            .ok_or("foreground component malformed")?
            .0,
    )
    .map(Some)
}
/// The controls the per-app profile is holding right now.
///
/// The global guard restores the global profile, so it has to know when a
/// per-app profile is holding a control, or the two writers would fight
/// over it and the per-app profile would never be seen to work. The mask
/// is published in an atomic rather than read under the runtime lock,
/// because the guard already holds the GPU lock and taking the runtime lock
/// there would deadlock against the per-app apply.
static PER_APP_OWNED: AtomicU32 = AtomicU32::new(0);

/// Whether a per-app profile is holding the GPU control.
pub(super) fn owns_gpu() -> bool {
    PER_APP_OWNED.load(Ordering::Acquire) & ((1 << 0) | (1 << 8)) != 0
}

/// Whether a per-app profile is holding the touch control.
pub(super) fn owns_touch() -> bool {
    PER_APP_OWNED.load(Ordering::Acquire) & (1 << 1) != 0
}

/// Whether a per-app profile is holding a CPU cluster's governor.
pub(super) fn owns_cpu_governor() -> bool {
    PER_APP_OWNED.load(Ordering::Acquire) & (1 << 5) != 0
}

/// Whether a per-app profile is holding a CPU cluster's frequency range.
pub(super) fn owns_cpu_range() -> bool {
    PER_APP_OWNED.load(Ordering::Acquire) & (1 << 4) != 0
}

/// Whether a per-app profile is holding the CPU core mask.
pub(super) fn owns_cpu_cores() -> bool {
    PER_APP_OWNED.load(Ordering::Acquire) & (1 << 3) != 0
}

/// Whether a per-app profile is holding the kernel swappiness.
pub(super) fn owns_swappiness() -> bool {
    PER_APP_OWNED.load(Ordering::Acquire) & (1 << 10) != 0
}

/// Whether a per-app profile is holding the panel backlight.
pub(super) fn owns_brightness() -> bool {
    PER_APP_OWNED.load(Ordering::Acquire) & (1 << 9) != 0
}

/// Publish what the per-app profile is holding.
fn publish_owned(mask: u32) {
    PER_APP_OWNED.store(mask, Ordering::Release);
}

/// The GPU window the active per-app profile is defending.
///
/// The vendor watchdog re-publishes bounds, it never invents them, so it
/// reads its target from the profile that is actually in front. A
/// level-based profile is translated into the window that level applies.
pub(super) fn owned_gpu_target() -> Option<(i32, i32)> {
    let runtime = runtime().lock().ok()?;
    let Status::Active(app) = &runtime.owner.status else {
        return None;
    };
    let profile = runtime.config.profiles.get(app)?;
    if let Some(Target::GpuRange { min, max }) = profile.controls.get(&Control::GpuRange) {
        return Some((*min as i32, *max as i32));
    }
    let level = match profile.controls.get(&Control::Gpu) {
        Some(Target::Gpu(value)) => *value as i32,
        _ => return None,
    };
    let max = if level == 2 {
        DASH_GPU_SAVER_CEILING_MHZ
    } else {
        DASH_GPU_TOP_MHZ
    };
    let min = if level == 3 {
        DASH_GPU_TOP_MHZ
    } else {
        DASH_GPU_FLOOR_MHZ
    };
    Some((min, max))
}

fn reconcile(r: &mut Runtime, hint: Wake) -> Result<(), String> {
    // The foreground is only read while the service and the profiles are
    // both on. There is nothing to read for a profile that is not watched.
    let watching = service_control::enabled() && r.config.enabled;
    reconcile_with(r, hint, watching, foreground)
}

/// The reconciliation, with the reader of the foreground as an argument.
///
/// The reader is an argument so that the answer of the framework can be
/// replaced in a test: a framework that does not answer must not take the
/// profile of the app away.
fn reconcile_with<F>(r: &mut Runtime, hint: Wake, watching: bool, read: F) -> Result<(), String>
where
    F: FnOnce() -> Result<Option<App>, String>,
{
    if r.config_error.is_some() {
        return Err("per-app configuration is damaged; reset profiles to recover".into());
    }
    if watching {
        // A resume event already names the app that took the foreground, so
        // the framework is only asked when the event could not say. Reading
        // the framework costs hundreds of milliseconds, and a per-app profile
        // that lands half a second late is a per-app profile that appears
        // broken.
        let resolved = match hint {
            Wake::Resumed(ref app) => Ok(Some(app.clone())),
            Wake::Changed => read(),
        };
        match resolved {
            Ok(app) => {
                let has_profile = app
                    .as_ref()
                    .and_then(|a| r.config.profiles.get(a))
                    .is_some();
                // A framework summary that names no profiled app releases the
                // profile. The framework reports a transient foreground loss
                // (a null top resumed activity between scenes, the shade, the
                // diagnostics app being opened for a moment) exactly like a
                // real switch, and each release re-imposes the global profile
                // for the second the app's own profile is away. The release
                // is therefore delayed until the unprofiled foreground has
                // outlived the grace window.
                let transient_release = matches!(hint, Wake::Changed)
                    && !has_profile
                    && matches!(r.owner.status, Status::Active(_));
                if transient_release {
                    // The process scan adapts the mechanism Prism's daemon
                    // uses to track the top app. A null top resumed activity
                    // does not demote the game's own processes, so while /proc
                    // still shows them in the foreground the framework summary
                    // is a transient one and the profile is kept without
                    // arming a release at all.
                    if let Some(owner) = r.foreground.as_ref()
                        && proc_keeps_foreground(&proc_candidates(), owner)
                    {
                        diagnostics::record(
                            diagnostics::AREA_PER_APP,
                            "info",
                            "foreground.proc_confirmed",
                            &format!(
                                "processes of {} are still foreground, keeping the profile",
                                owner.package
                            ),
                        );
                        publish_owned(r.owner.applied_mask());
                        return Ok(());
                    }
                    let now = Instant::now();
                    let first_seen = r.release_seen.unwrap_or(now);
                    r.release_seen = Some(first_seen);
                    if now.duration_since(first_seen) < RELEASE_GRACE {
                        schedule_recheck(RELEASE_GRACE - now.duration_since(first_seen));
                        // Keep the app that owned the profile as the answer
                        // while the loss is still transient.
                        publish_owned(r.owner.applied_mask());
                        return Ok(());
                    }
                }
                r.release_seen = None;
                r.foreground = app;
                r.source = match &hint {
                    Wake::Resumed(_) => "resume-event",
                    Wake::Changed => "framework-summary",
                };
            }
            Err(error) => {
                // The framework did not answer. The app that is in the
                // foreground is not known, but the profile that is in
                // effect still belongs to the last app that was known to
                // be in the foreground. Giving it back here is what
                // makes a per-app profile look like it was never
                // applied: the profile is released and taken again
                // within a second, and the user sees the device's own
                // profile instead of the app's.
                return Err(error);
            }
        }
    } else {
        r.foreground = None;
        r.release_seen = None;
    }
    let mut profile = r
        .foreground
        .as_ref()
        .and_then(|app| r.config.profiles.get(app))
        .cloned();
    let mut owner_app = r.foreground.clone();
    // No foreground app owns the controls; the strongest condition that
    // currently holds takes over instead of the global profile. The stack is
    // named as the owner, because the stack is what holds the controls for
    // as long as its condition is true.
    if profile.is_none()
        && let Some(conditional) = r.stack.active(
            crate::usb("online") == "1",
            crate::screen_is_on() == Some(true),
            crate::battery("capacity").trim().parse().ok(),
            crate::local_hour(),
        )
    {
        profile = Some(conditional.profile().clone());
        owner_app = App::new(0, "conditional_stack").ok();
    }
    let result = r.owner.transition(
        &mut Adapter::new(),
        owner_app.as_ref(),
        profile.as_ref(),
        watching,
        watching,
    );
    publish_owned(r.owner.applied_mask());
    result
}
fn status(r: &Runtime) -> Value {
    let (state, owner) = match &r.owner.status {
        Status::Global => ("global", None),
        Status::Active(app) => (
            "active",
            Some(json!({"user":app.user,"package":app.package})),
        ),
        Status::RecoveryRequired(_) => ("recovery", None),
    };
    let controls: Vec<_> = originals()
        .lock()
        .map(|s| s.keys().cloned().collect())
        .unwrap_or_default();
    let foreground = r
        .foreground
        .as_ref()
        .map(|app| json!({"user":app.user,"package":app.package}));
    // The controls that were asked for and that the hardware refused. They
    // are reported one by one, because a control the hardware cannot take
    // must not hide the controls that did land.
    let refused: Vec<_> = r
        .owner
        .refused()
        .into_iter()
        .map(|(control, error)| json!({"control":control,"error":error}))
        .collect();
    let conditional = r
        .stack
        .active(
            crate::usb("online") == "1",
            crate::screen_is_on() == Some(true),
            crate::battery("capacity").trim().parse().ok(),
            crate::local_hour(),
        )
        .map(|c| c.json());
    json!({"config":r.config.json(),"status":state,"owner":owner,"foreground":foreground,"controls":controls,"refused":refused,"error":r.config_error.as_ref().or(r.error.as_ref()),"watching":r.watching,"serviceEnabled":service_control::enabled(),"conditional":conditional})
}
/// A per-app health summary for the diagnostics view.
///
/// The ownership map is the part that matters: it is what tells the global
/// controls whether a foreground app currently owns them, and it is what a
/// user needs to see when a global control refuses to apply.
/// Whether the hardware still holds a target.
///
/// The answer is about the hardware, so it is asked of the adapter rather
/// than of the profile, and it is what tells a profile that was applied
/// apart from a profile that is in effect.
fn target_live(
    control: &super::app_controls::Control,
    target: &super::app_controls::Target,
) -> Option<bool> {
    let mut adapter = Adapter::new();
    adapter.is_live(control, target)
}

pub(super) fn health_json() -> Value {
    let runtime = runtime().lock().ok();
    let foreground = runtime.as_ref().and_then(|r| {
        r.foreground
            .as_ref()
            .map(|app| json!({"user":app.user,"package":app.package}))
    });
    let owned = originals()
        .lock()
        .map(|entries| entries.keys().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    let configured = runtime
        .as_ref()
        .map(|r| r.config.profiles.len())
        .unwrap_or(0);
    let error = runtime
        .as_ref()
        .and_then(|r| r.config_error.clone().or_else(|| r.error.clone()));
    let watching = runtime.as_ref().is_some_and(|r| r.watching);
    let enabled = runtime.as_ref().is_some_and(|r| r.config.enabled);
    // The controls the foreground app is holding, and whether the hardware
    // still has them. A profile that is listed but that the platform has
    // taken back is a profile that is not in effect, and the difference
    // between the two is what a user cannot see.
    let held: Vec<Value> = runtime
        .as_ref()
        .map(|r| {
            r.owner
                .held()
                .iter()
                .map(|(control, target)| {
                    json!({
                        "control": format!("{control:?}"),
                        "target": format!("{target:?}"),
                        "live": crate::app_runtime::target_live(control, target),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let owner = runtime.as_ref().and_then(|r| match &r.owner.status {
        super::app_controls::Status::Active(app) => {
            Some(json!({"user": app.user, "package": app.package}))
        }
        _ => None,
    });

    json!({
        "owner": owner,
        "held": held,
        "foreground": foreground,
        "source": runtime.as_ref().map(|r| r.source).unwrap_or("none"),
        "configuredProfiles": configured,
        "ownedControls": owned,
        "watching": watching,
        "enabled": enabled,
        "serviceEnabled": service_control::enabled(),
        "error": error,
    })
}

pub(super) fn is_command(cmd: &str) -> bool {
    cmd == "GET app.controls"
        || cmd == "GET app.capabilities"
        || cmd == "GET app.list"
        || cmd == "GET app.fps"
        || cmd == "GET app.fps.light"
        || cmd.starts_with("SET system.wifi ")
        || cmd.starts_with("SET system.bt ")
        || cmd.starts_with("SET display.brightness ")
        || cmd.starts_with("SET audio.volume ")
        || cmd.starts_with("ACTION input.inject ")
        || cmd == "ACTION game.session.release"
        || cmd == "ACTION game.screenshot"
        || cmd.starts_with("ACTION game.record.screen ")
        || cmd == "ACTION game.session.keepalive"
        || cmd == "GET app.fps.record"
        || cmd == "GET app.fps.sessions"
        || cmd.starts_with("SET app.fps.record ")
        || cmd.starts_with("SET app.fps.auto ")
        || cmd.starts_with("SET app.fps.note ")
        || cmd.starts_with("ACTION app.fps.delete ")
        || cmd == "ACTION app.fps.clear"
        || cmd.starts_with("SET app.profile ")
        || cmd.starts_with("SET app.enabled ")
        || cmd.starts_with("ACTION app.reset ")
        || cmd == "ACTION app.reset_all"
        || cmd == "GET conditional.list"
        || cmd.starts_with("SET conditional.save ")
        || cmd.starts_with("ACTION conditional.delete ")
}
static GAME_RECORDER: OnceLock<Mutex<Option<std::process::Child>>> = OnceLock::new();

fn game_recorder() -> &'static Mutex<Option<std::process::Child>> {
    GAME_RECORDER.get_or_init(|| Mutex::new(None))
}

fn game_capture_dir() -> Result<std::path::PathBuf, String> {
    let dir = std::path::PathBuf::from("/sdcard/Pictures/GameSpace");
    std::fs::create_dir_all(&dir).map_err(|error| format!("capture dir: {error}"))?;
    Ok(dir)
}

fn game_stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn release_game_space_session() -> Vec<String> {
    let restore = {
        let mut session = crate::game_space_session()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let commands = session.release_commands();
        *session = crate::GameSpaceSession::default();
        commands
    };
    let mut failed = Vec::new();
    for restore_command in restore {
        if let Err(error) = game_space_restore(&restore_command) {
            failed.push(error);
        }
    }
    failed
}

fn game_space_gate(command: &str) -> Result<(), String> {
    check_global_command(command)?;
    if !service_control::enabled() {
        return Err("Dash Essential is disabled; enable it in Settings".into());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0);
    crate::game_space_session()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .last_keepalive_ms = now;
    Ok(())
}

fn game_space_shell(program: &str, args: &[&str]) -> Result<(), String> {
    let output = crate::run_process_with_timeout(program, args, std::time::Duration::from_secs(5))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

fn game_space_restore(command: &str) -> Result<(), String> {
    if let Some(raw) = command.strip_prefix("SET system.wifi ") {
        let mode = if raw == "1" { "enable" } else { "disable" };
        return game_space_shell("/system/bin/svc", &["wifi", mode]);
    }
    if let Some(raw) = command.strip_prefix("SET system.bt ") {
        let mode = if raw == "1" { "enable" } else { "disable" };
        return game_space_shell("/system/bin/svc", &["bluetooth", mode]);
    }
    if let Some(raw) = command.strip_prefix("SET display.brightness ") {
        // The session's own original is the only value it may give back: a
        // per-app profile taken since then owns the panel now, and writing
        // the old level would take the backlight from the app in front.
        if owns_brightness() {
            return Ok(());
        }
        return crate::dash_settings_put("screen_brightness", raw);
    }
    if let Some(raw) = command.strip_prefix("SET audio.volume ") {
        let parts: Vec<&str> = raw.split_whitespace().collect();
        if parts.len() != 2 {
            return Err("invalid restore volume".into());
        }
        return game_space_shell(
            "/system/bin/cmd",
            &[
                "media_session",
                "volume",
                "--stream",
                parts[0],
                "--set",
                parts[1],
            ],
        );
    }
    Ok(())
}

pub(super) fn command(cmd: &str) -> Result<Value, String> {
    if cmd == "GET app.fps" {
        // Read outside the runtime guard: an FPS poll from the overlay must
        // never wait behind a profile transition. The snapshot carries the
        // frame reading plus the sensors the overlay prints beside it.
        return Ok(super::foreground_fps::overlay_json());
    }
    if cmd == "GET app.fps.light" {
        // Same lock-free path as the full snapshot; only the sensor read is
        // smaller. A hidden overlay still polls this twice a second.
        return Ok(super::foreground_fps::overlay_json_light());
    }
    if cmd == "ACTION game.session.release" {
        let failed = release_game_space_session();
        return Ok(serde_json::json!({"released": failed.is_empty(), "errors": failed}));
    }
    if cmd == "ACTION game.session.keepalive" {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_millis() as u64)
            .unwrap_or(0);
        crate::game_space_session()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .last_keepalive_ms = now;
        return Ok(serde_json::json!({"ok": true}));
    }
    if cmd == "ACTION game.screenshot" {
        game_space_gate(cmd)?;
        let dir = game_capture_dir()?;
        let path = dir.join(format!("screenshot-{}.png", game_stamp()));
        let file = path
            .to_str()
            .ok_or_else(|| "capture path is not UTF-8".to_string())?;
        let output = crate::run_process_with_timeout(
            "/system/bin/screencap",
            &["-p", file],
            std::time::Duration::from_secs(10),
        )?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        return Ok(serde_json::json!({"ok": true, "path": path}));
    }
    if let Some(raw) = cmd.strip_prefix("ACTION game.record.screen ") {
        game_space_gate(cmd)?;
        let start = match raw {
            "1" => true,
            "0" => false,
            "" => {
                let running = game_recorder()
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .is_some();
                !running
            }
            _ => return Err("invalid recording switch".into()),
        };
        let mut recorder = game_recorder()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if start {
            if recorder.is_some() {
                return Err("screen recording already running".into());
            }
            let dir = game_capture_dir()?;
            let path = dir.join(format!("record-{}.mp4", game_stamp()));
            let child = std::process::Command::new("/system/bin/screenrecord")
                .arg("-i")
                .arg("0")
                .arg(&path)
                .spawn()
                .map_err(|error| format!("screenrecord: {error}"))?;
            *recorder = Some(child);
            return Ok(serde_json::json!({"ok": true, "recording": true, "path": path}));
        }
        if let Some(child) = recorder.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
            *recorder = None;
        }
        return Ok(serde_json::json!({"ok": true, "recording": false}));
    }
    if let Some(raw) = cmd.strip_prefix("SET system.wifi ") {
        game_space_gate(cmd)?;
        let enabled = match raw {
            "1" => true,
            "0" => false,
            _ => return Err("invalid Wi-Fi switch".into()),
        };
        {
            let mut session = crate::game_space_session()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if session.original_wifi.is_none() {
                session.original_wifi = crate::dash_settings_get("global", "wifi_on")
                    .and_then(|value| value.parse::<i32>().ok())
                    .map(|value| value == 1);
            }
        }
        game_space_shell(
            "/system/bin/svc",
            &["wifi", if enabled { "enable" } else { "disable" }],
        )?;
        crate::game_space_session()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .wifi = Some(enabled);
        return Ok(serde_json::json!({"wifi": enabled}));
    }
    if let Some(raw) = cmd.strip_prefix("SET system.bt ") {
        game_space_gate(cmd)?;
        let enabled = match raw {
            "1" => true,
            "0" => false,
            _ => return Err("invalid Bluetooth switch".into()),
        };
        {
            let mut session = crate::game_space_session()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if session.original_bt.is_none() {
                session.original_bt = crate::dash_settings_get("global", "bluetooth_on")
                    .and_then(|value| value.parse::<i32>().ok())
                    .map(|value| value == 1);
            }
        }
        game_space_shell(
            "/system/bin/svc",
            &["bluetooth", if enabled { "enable" } else { "disable" }],
        )?;
        crate::game_space_session()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .bt = Some(enabled);
        return Ok(serde_json::json!({"bluetooth": enabled}));
    }
    if let Some(raw) = cmd.strip_prefix("SET display.brightness ") {
        game_space_gate(cmd)?;
        let level = crate::parse_game_space_brightness(raw)?;
        {
            let mut session = crate::game_space_session()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if session.original_brightness.is_none() {
                session.original_brightness =
                    crate::dash_settings_get("system", "screen_brightness")
                        .and_then(|value| value.parse::<u32>().ok());
            }
        }
        crate::dash_settings_put("screen_brightness", &level.to_string())?;
        crate::game_space_session()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .brightness = Some(level);
        return Ok(serde_json::json!({"brightness": level}));
    }
    if let Some(raw) = cmd.strip_prefix("SET audio.volume ") {
        game_space_gate(cmd)?;
        let (stream, level) = crate::parse_game_space_volume(raw)?;
        {
            let mut session = crate::game_space_session()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if session.original_volume.is_none() {
                let original = crate::dash_settings_get("system", "volume_music")
                    .and_then(|value| value.parse::<i32>().ok())
                    .unwrap_or(50);
                session.original_volume = Some((stream, original));
            }
        }
        game_space_shell(
            "/system/bin/cmd",
            &[
                "media_session",
                "volume",
                "--stream",
                &stream.to_string(),
                "--set",
                &level.to_string(),
            ],
        )?;
        crate::game_space_session()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .volume = Some((stream, level));
        return Ok(serde_json::json!({"stream": stream, "level": level}));
    }
    if let Some(raw) = cmd.strip_prefix("ACTION input.inject ") {
        game_space_gate(cmd)?;
        let touch = crate::parse_game_space_touch(raw)?;
        let front = foreground_package().ok_or_else(|| "no foreground package".to_string())?;
        if front != touch.package {
            return Err("touch session belongs to another app".into());
        }
        let x = touch.x.to_string();
        let y = touch.y.to_string();
        let x2 = touch.x2.to_string();
        let y2 = touch.y2.to_string();
        let args: &[&str] = if touch.action == "tap" {
            &["tap", &x, &y]
        } else {
            &["swipe", &x, &y, &x2, &y2, "80"]
        };
        game_space_shell("/system/bin/input", args)?;
        crate::game_space_session()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .touch = Some(touch.package);
        return Ok(serde_json::json!({"injected": true}));
    }
    // Recording never touches the per-app runtime, so it is served before the
    // runtime lock: a settings poll or a toggle must not wait for a profile
    // transition.
    if cmd == "GET app.fps.record" {
        return Ok(super::fps_record::live_json());
    }
    if cmd == "GET app.fps.sessions" {
        return Ok(super::fps_record::sessions_json());
    }
    if let Some(raw) = cmd.strip_prefix("SET app.fps.record ") {
        let active = match raw {
            "1" => true,
            "0" => false,
            _ => return Err("invalid FPS recording switch".into()),
        };
        super::fps_record::set_active(active);
        return Ok(super::fps_record::live_json());
    }
    if let Some(raw) = cmd.strip_prefix("SET app.fps.auto ") {
        let active = match raw {
            "1" => true,
            "0" => false,
            _ => return Err("invalid FPS auto-recording switch".into()),
        };
        return super::fps_record::set_auto(active);
    }
    if let Some(raw) = cmd.strip_prefix("SET app.fps.note ") {
        let (id, note) = raw
            .split_once(' ')
            .ok_or_else(|| "FPS note needs a session and a JSON string".to_string())?;
        let id = id
            .parse::<u64>()
            .map_err(|_| "invalid FPS session id".to_string())?;
        let note: String =
            serde_json::from_str(note).map_err(|_| "invalid FPS note text".to_string())?;
        let updated = super::fps_record::set_note(id, &note)?;
        return Ok(json!({"updated": updated}));
    }
    if let Some(raw) = cmd.strip_prefix("ACTION app.fps.delete ") {
        let id = raw
            .parse::<u64>()
            .map_err(|_| "invalid FPS session id".to_string())?;
        let deleted = super::fps_record::delete(id)?;
        return Ok(json!({"deleted": deleted}));
    }
    if cmd == "ACTION app.fps.clear" {
        let cleared = super::fps_record::clear()?;
        return Ok(json!({"cleared": cleared}));
    }
    if cmd == "GET app.capabilities" {
        return capabilities_json();
    }
    if cmd == "GET app.list" {
        let user = current_user()?;
        let user_text = user.to_string();
        let packages = cli(
            "/system/bin/cmd",
            &["package", "list", "packages", "--user", &user_text],
        )?;
        let system = cli(
            "/system/bin/cmd",
            &["package", "list", "packages", "-s", "--user", &user_text],
        )?;
        let launchers = cli(
            "/system/bin/cmd",
            &[
                "package",
                "query-activities",
                "--brief",
                "--user",
                &user_text,
                "-a",
                "android.intent.action.MAIN",
                "-c",
                "android.intent.category.LAUNCHER",
            ],
        )
        .ok();
        let launcher_packages: BTreeSet<_> = launchers
            .as_deref()
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.trim().split_once('/').map(|v| v.0))
            .filter(|name| App::new(user, name).is_ok())
            .collect();
        let apps:Vec<_>=packages.lines().filter_map(|line|line.strip_prefix("package:")).filter(|name|App::new(user,name).is_ok())
            .map(|package|json!({"user":user,"package":package,"system":system.lines().any(|s|s.strip_prefix("package:")==Some(package)),
                "launchable":launchers.as_ref().map(|_|launcher_packages.contains(package))})).collect();
        return Ok(json!(apps));
    }
    let mut r = runtime()
        .lock()
        .map_err(|_| "per-app runtime lock poisoned")?;
    if cmd == "GET app.controls" {
        return Ok(status(&r));
    }
    if cmd == "GET conditional.list" {
        return Ok(r.stack.list());
    }
    if let Some(raw) = cmd.strip_prefix("SET conditional.save ") {
        if raw.len() > 3000 {
            return Err("conditional too large".into());
        }
        let v: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let caps = capabilities()?;
        let mut stack = r.stack.clone();
        stack.upsert(&v, &caps)?;
        stack.save()?;
        r.stack = stack;
        r.error = reconcile(&mut r, Wake::Changed).err();
        wake(Wake::Changed);
        return Ok(r.stack.list());
    }
    if let Some(name) = cmd.strip_prefix("ACTION conditional.delete ") {
        let mut stack = r.stack.clone();
        stack.remove(name)?;
        stack.save()?;
        r.stack = stack;
        r.error = reconcile(&mut r, Wake::Changed).err();
        wake(Wake::Changed);
        return Ok(r.stack.list());
    }
    if !RECOVERY_READY.load(Ordering::Acquire) {
        return Err("Per-App Controls is waiting for recovery; no new override was applied".into());
    }
    let mut config = r.config.clone();
    if let Some(raw) = cmd.strip_prefix("SET app.profile ") {
        if raw.len() > 3000 {
            return Err("app profile too large".into());
        }
        let v: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let app = App::new(
            v["user"]
                .as_u64()
                .filter(|v| *v <= 100_000)
                .ok_or("invalid user")? as u32,
            v["package"].as_str().ok_or("missing package")?,
        )?;
        let mut profile = Profile::parse(&v["profile"])?;
        // Merge with existing profile to preserve controls not explicitly overridden
        if let Some(existing) = config.profiles.get(&app) {
            let mut merged = existing.clone();
            merged.merge(profile);
            profile = merged;
        }
        capabilities()?.validate(&profile)?;
        config.profiles.insert(app, profile);
    } else if let Some(arg) = cmd.strip_prefix("SET app.enabled ") {
        config.enabled = match arg {
            "1" => true,
            "0" => false,
            _ => return Err("invalid profile switch".into()),
        };
    } else if let Some(arg) = cmd.strip_prefix("ACTION app.reset ") {
        let (user, package) = arg.split_once(' ').ok_or("missing app identity")?;
        config.profiles.remove(&App::new(
            user.parse().map_err(|_| "invalid user")?,
            package,
        )?);
    } else if cmd == "ACTION app.reset_all" {
        config = Config::default();
    } else {
        return Err("unknown app command".into());
    }
    config.save(&state_dir().join("app-profiles.json"))?;
    r.config = config;
    r.config_error = None;
    if r.config.enabled && !r.config.profiles.is_empty() && service_control::enabled() {
        service_control::set_intent(true, true)?;
    }
    r.error = reconcile(&mut r, Wake::Changed).err();
    wake(Wake::Changed);
    Ok(status(&r))
}
pub(super) fn check_global_command(cmd: &str) -> Result<(), String> {
    let entries = originals()
        .lock()
        .map_err(|_| "per-app ownership lock poisoned")?;
    let owned = if cmd.starts_with("SET touch ") {
        entries.contains_key("touch")
    } else if cmd.starts_with("SET zram.swappiness ") {
        entries.contains_key("swappiness")
    } else if cmd.starts_with("SET display.brightness ") {
        // The per-app profile owns the backlight through the same setting.
        entries.contains_key("brightness")
    } else if cmd.starts_with("SET perf ")
        || cmd.starts_with("SET gpu.")
        || cmd.starts_with("ACTION gpu.")
    {
        entries.contains_key("gpu") || entries.contains_key("gpuRange")
    } else if cmd.starts_with("SET cpu.manual ") || cmd.starts_with("SET cpu.core ") {
        entries.contains_key("cores")
    } else if cmd.starts_with("SET cpu.") || cmd.starts_with("ACTION cpu.") {
        let parts: Vec<_> = cmd.split_whitespace().collect();
        let prefix = if cmd.starts_with("SET cpu.gov ") {
            "governor"
        } else {
            "range"
        };
        parts
            .get(2)
            .is_some_and(|p| entries.contains_key(&format!("{prefix}{p}")))
    } else {
        false
    };
    if owned {
        Err("This control is owned by the foreground app's Per-App Controls profile; edit that profile or leave the app".into())
    } else {
        Ok(())
    }
}
pub(super) fn release() -> Result<(), String> {
    if !RECOVERY_READY.load(Ordering::Acquire) {
        // A stale journal entry must not keep the controls locked. The
        // controls are given back either way; what could not be restored is
        // reported, not refused.
        let recovered = recover();
        RECOVERY_READY.store(true, Ordering::Release);
        if let Err(error) = recovered
            && let Ok(mut r) = runtime().lock()
        {
            r.error = Some(error);
        }
    }
    let mut r = runtime()
        .lock()
        .map_err(|_| "per-app runtime lock poisoned")?;
    r.owner
        .transition(&mut Adapter::new(), None, None, false, false)?;
    publish_owned(r.owner.applied_mask());
    r.foreground = None;
    r.error = None;
    Ok(())
}
pub(super) fn reset_all() -> Result<(), String> {
    release()?;
    let mut r = runtime()
        .lock()
        .map_err(|_| "per-app runtime lock poisoned")?;
    let config = Config::default();
    config.save(&state_dir().join("app-profiles.json"))?;
    r.config = config;
    r.config_error = None;
    Ok(())
}

/// Replace the per-app config with an imported one, where `reset_all` clears
/// to the default. The imported config is made both durable and live: `r.config`
/// is what the foreground watcher applies, so a config that was only written
/// to disk would not take effect until a daemon restart.
pub(super) fn apply_config(config: Config) -> Result<(), String> {
    let mut r = runtime()
        .lock()
        .map_err(|_| "per-app runtime lock poisoned")?;
    config.save(&state_dir().join("app-profiles.json"))?;
    r.config = config;
    r.config_error = None;
    if r.config.enabled && !r.config.profiles.is_empty() && service_control::enabled() {
        service_control::set_intent(true, true)?;
    }
    r.error = reconcile(&mut r, Wake::Changed).err();
    wake(Wake::Changed);
    Ok(())
}

/// Replace the conditional stack with the imported one. Every entry is parsed
/// and validated against the live capabilities the way a single edit is, so
/// the stack cannot hold a control this device cannot take; entries it cannot
/// honour are named in the reply. The reply is the per-domain report:
/// `{"ok":true,"rejected":[names]}`. `null` means the exporter never had a
/// stack, which replaces with an empty one.
pub(super) fn replace_conditionals(items: &Value) -> Result<serde_json::Value, String> {
    let empty = serde_json::json!([]);
    let entries = match items {
        Value::Null => &empty,
        value => value,
    };
    let mut stack = conditional::Stack::default();
    let rejected = if entries.as_array().is_some_and(|list| list.is_empty()) {
        // Nothing to validate: an empty replace clears the stack without
        // asking the hardware what it could do.
        Vec::new()
    } else {
        let caps = capabilities()?;
        stack.replace(entries, &caps)?
    };
    stack.save()?;
    let mut r = runtime()
        .lock()
        .map_err(|_| "per-app runtime lock poisoned")?;
    r.stack = stack;
    r.error = reconcile(&mut r, Wake::Changed).err();
    wake(Wake::Changed);
    Ok(serde_json::json!({"ok": true, "rejected": rejected}))
}

/// The hint that carries the most information.
///
/// A resume event names the app that took the foreground, so it is preferred
/// over a bare change that only says something moved.
fn stronger_hint(current: Wake, next: Wake) -> Wake {
    match (current, next) {
        (Wake::Resumed(_), Wake::Resumed(other)) => Wake::Resumed(other),
        (Wake::Resumed(app), Wake::Changed) => Wake::Resumed(app),
        (Wake::Changed, Wake::Resumed(app)) => Wake::Resumed(app),
        (Wake::Changed, Wake::Changed) => Wake::Changed,
    }
}

/// How long a framework-reported foreground that owns no profile has to
/// outlast before the per-app profile is released back to the global one.
const RELEASE_GRACE: Duration = Duration::from_millis(1500);

/// Ask the wake loop to look again once the grace window has elapsed.
fn schedule_recheck(after: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(after);
        wake(Wake::Changed);
    });
}

pub(super) fn wake(hint: Wake) {
    if let Some(sender) = WAKE.get() {
        // The channel holds one pending hint. A full channel means a change
        // is already waiting to be handled, and the pending one is replaced
        // by the stronger hint.
        let _ = sender.try_send(hint);
    }
}
/// Restore one journal entry, reporting whether it was restored.
///
/// The restore itself is the platform's job; this only names the outcome so
/// that one stale entry cannot stop the others.
fn restore_journal_entry(name: &str, token: &Saved) -> Result<(), String> {
    let Some(control) = control(name) else {
        return Err("unknown recovery control".into());
    };
    Adapter::new().restore(&control, token)
}

/// Restore per-app originals from the recovery journal at startup.
///
/// Each entry is independent. A control that cannot be restored is skipped,
/// pruned from the journal, and named in the returned error rather than
/// aborting recovery: a half-written journal or a control the platform has
/// already moved (the Beast OPP lock, a re-asserted touch rate) must not hold
/// the whole per-app path in "waiting for recovery".
fn recover() -> Result<(), String> {
    let path = state_dir().join("app-recovery.json");
    let raw = match fs::read(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    if raw.len() > 512 * 1024 {
        return Err("per-app recovery journal too large".into());
    }
    let entries_on_disk: BTreeMap<String, Saved> =
        serde_json::from_slice(&raw).map_err(|e| format!("per-app recovery journal: {e}"))?;
    // A successful restore removes its own entry from the originals map and
    // rewrites the journal, so only failures remain to be pruned here.
    let mut failures: Vec<String> = Vec::new();
    for (name, token) in entries_on_disk {
        if restore_journal_entry(&name, &token).is_err() {
            failures.push(name);
        }
    }
    if !failures.is_empty() {
        let mut entries = originals().lock().map_err(|_| "originals lock poisoned")?;
        for name in &failures {
            entries.remove(name);
        }
        let _ = journal(&entries);
        return Err(format!(
            "per-app recovery skipped stale controls: {}",
            failures.join(", ")
        ));
    }
    Ok(())
}
pub(super) fn start() {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let (sender, receiver) = mpsc::sync_channel(1);
    let _ = WAKE.set(sender);
    std::thread::spawn(move || {
        // The global profile is restored first, and the per-app profile is
        // applied after it. The two write the same controls, so a per-app
        // profile that is applied first and then overwritten by the global
        // one is a per-app profile that never takes effect.
        let deadline = Instant::now() + Duration::from_secs(20);
        while !super::global_restore_done() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        // Recover prior temporary overrides before allowing foreground writes.
        let recovered = {
            let _gate = service_control::GATE.write().expect("service gate");
            recover()
        };
        // Recovery reports the controls it could not restore, but it is not a
        // reason to leave the per-app path locked: the flag is set either way
        // so the user can reset the profiles and take the controls back.
        if let Err(error) = recovered
            && let Ok(mut r) = runtime().lock()
        {
            r.error = Some(error);
        }
        RECOVERY_READY.store(true, Ordering::Release);
        #[cfg(target_os = "android")]
        std::thread::spawn(event_reader);
        // The conditional stack answers the charger and the screen, and
        // neither broadcasts a change. Poll both, and wake the owner when a
        // condition the stack could care about flips, so the stack is
        // applied as the state changes instead of on the next unrelated
        // foreground event. Two sysfs reads every ten seconds is cheap not
        // only next to the profile transitions it triggers, but also next
        // to doing nothing at all when the stack is empty.
        std::thread::spawn(move || {
            let mut charging = crate::usb("online") == "1";
            let mut screen = crate::screen_is_on();
            loop {
                std::thread::sleep(Duration::from_secs(10));
                let now_charging = crate::usb("online") == "1";
                let now_screen = crate::screen_is_on();
                if now_charging != charging || now_screen != screen {
                    charging = now_charging;
                    screen = now_screen;
                    wake(Wake::Changed);
                }
            }
        });
        wake(Wake::Changed);
        while let Ok(first) = receiver.recv() {
            // Keep the strongest hint while events arrive. A resume event
            // names the app outright, so it is preferred over a bare change.
            let mut hint = first;
            let settle = Instant::now();
            while settle.elapsed() < Duration::from_millis(120) {
                match receiver.recv_timeout(Duration::from_millis(40)) {
                    Ok(next) => hint = stronger_hint(hint, next),
                    Err(_) => break,
                }
            }

            // A named app is applied straight away. Only a change the event
            // could not describe needs the framework's own summary, and that
            // is read with a bounded settling window rather than a poll.
            if let Wake::Resumed(app) = hint {
                let _gate = service_control::GATE.write().expect("service gate");
                if let Ok(mut r) = runtime().lock() {
                    r.error = reconcile(&mut r, Wake::Resumed(app)).err();
                    if !r.config.enabled || !service_control::enabled() {
                        break;
                    }
                }
                continue;
            }

            for delay in [0, 150, 350] {
                if delay > 0 && receiver.recv_timeout(Duration::from_millis(delay)).is_ok() {
                    // A newer event supersedes the pending settling check.
                    while receiver.try_recv().is_ok() {}
                }
                let _gate = service_control::GATE.write().expect("service gate");
                if let Ok(mut r) = runtime().lock() {
                    r.error = reconcile(&mut r, Wake::Changed).err();
                    if !r.config.enabled || !service_control::enabled() {
                        break;
                    }
                }
            }
        }
    });
}
// The reader is compiled on every target so that a mistake in it is caught
// by the ordinary build rather than only by the Android cross build. Only the
// reader itself is Android specific: it watches the framework's activity
// events, and the host has no such log.
//
// The function is only called on Android, so the ordinary build reports it as
// unused. That is expected.
#[allow(dead_code)]
fn event_reader() {
    loop {
        let child = ProcessCommand::new("/system/bin/logcat")
            .args([
                "-b",
                "events",
                "-v",
                "tag",
                "-T",
                "1",
                "wm_set_resumed_activity:I",
                "wm_resume_activity:I",
                "wm_on_top_resumed_gained_called:I",
                "wm_focused_root_task:I",
                "wm_pause_activity:I",
                "wm_stop_activity:I",
                "wm_on_top_resumed_lost_called:I",
                "*:S",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(mut child) => {
                if let Ok(mut r) = runtime().lock() {
                    r.watching = true;
                }
                wake(Wake::Changed);
                if let Some(output) = child.stdout.take() {
                    for line in BufReader::new(output).lines().map_while(Result::ok) {
                        // A resume event names the app that took the
                        // foreground. Carrying it through avoids a round
                        // trip to the framework for the common case.
                        if let Some(app) = super::app_controls::resumed_app(&line) {
                            wake(Wake::Resumed(app));
                            continue;
                        }
                        if line.contains("wm_on_top_resumed_gained_called")
                            || line.contains("wm_focused_root_task")
                            || line.contains("wm_pause_activity")
                            || line.contains("wm_stop_activity")
                            || line.contains("wm_on_top_resumed_lost_called")
                        {
                            wake(Wake::Changed);
                        }
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
            }
            Err(e) => {
                if let Ok(mut r) = runtime().lock() {
                    r.error = Some(format!("foreground events unavailable: {e}"));
                }
            }
        }
        if let Ok(mut r) = runtime().lock() {
            r.watching = false;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn vendor_refresh_only_accepts_existing_numeric_rates() {
        for value in ["60", "90", "120.0", "240"] {
            assert!(vendor_refresh_value(value));
        }
        for value in ["null", "NaN", "inf", "0", "1", "-1", "999", "auto"] {
            assert!(!vendor_refresh_value(value));
        }
    }
    use super::app_controls::control_bit;
    use super::*;
    #[test]
    fn a_global_write_is_refused_only_for_controls_a_profile_owns() {
        // The ownership journal is what the gate reads. A control that is
        // journalled blocks the matching global command, and nothing else.
        let previous = {
            let mut entries = originals()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let previous = entries.clone();
            entries.insert(
                "swappiness".into(),
                Saved {
                    state: PersistedState::default(),
                    live: Value::Null,
                },
            );
            previous
        };
        let blocked = check_global_command("SET zram.swappiness 60");
        let allowed = check_global_command("SET touch 2");
        *originals()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = previous;
        assert!(blocked.is_err(), "an owned swappiness must be refused");
        assert!(allowed.is_ok(), "a control no profile owns stays global");
    }
    #[test]
    fn an_owned_backlight_refuses_the_global_brightness_write() {
        // A per-app profile writes the same screen_brightness setting, so a
        // global brightness command while it is in effect would take the
        // backlight back from the app that is in front.
        let previous = {
            let mut entries = originals()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let previous = entries.clone();
            entries.insert(
                "brightness".into(),
                Saved {
                    state: PersistedState::default(),
                    live: Value::Null,
                },
            );
            previous
        };
        let blocked = check_global_command("SET display.brightness 120");
        let allowed = check_global_command("SET perf 2");
        *originals()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = previous;
        assert!(blocked.is_err(), "an owned backlight must be refused");
        assert!(allowed.is_ok(), "a control no profile owns stays global");
    }
    #[test]
    fn an_owned_gpu_range_refuses_the_global_gpu_write() {
        // A range profile owns the GPU bounds just like a level profile, so
        // global GPU commands must be refused while it is in effect.
        let previous = {
            let mut entries = originals()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let previous = entries.clone();
            entries.insert(
                "gpuRange".into(),
                Saved {
                    state: PersistedState::default(),
                    live: Value::Null,
                },
            );
            previous
        };
        let blocked = check_global_command("SET perf 2");
        let allowed = check_global_command("SET touch 2");
        *originals()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = previous;
        assert!(blocked.is_err(), "an owned GPU range must be refused");
        assert!(allowed.is_ok(), "a control no profile owns stays global");
    }
    #[test]
    fn internal_modes_are_detected_not_assumed() {
        assert_eq!(
            refresh_modes("{fps=60.0}{fps=120.00001}{fps=30.0}{fps=90.0}"),
            BTreeSet::from([60, 90, 120])
        );
        assert!(refresh_modes("display unavailable").is_empty());
    }
    #[test]
    fn a_named_resume_event_is_preferred_over_a_bare_change() {
        let app = App::new(0, "com.example.game").expect("app");
        assert!(matches!(
            stronger_hint(Wake::Changed, Wake::Resumed(app.clone())),
            Wake::Resumed(_)
        ));
        assert!(matches!(
            stronger_hint(Wake::Resumed(app.clone()), Wake::Changed),
            Wake::Resumed(_)
        ));
        assert!(matches!(
            stronger_hint(Wake::Changed, Wake::Changed),
            Wake::Changed
        ));
        // The most recent named event wins over an earlier one.
        let other = App::new(0, "com.example.other").expect("app");
        assert!(matches!(
            stronger_hint(Wake::Resumed(app), Wake::Resumed(other.clone())),
            Wake::Resumed(ref current) if current.package == "com.example.other"
        ));
    }

    #[test]
    fn a_remembered_user_survives_a_framework_that_does_not_answer() {
        // A dual app or a work profile app runs as another user, so the
        // fallback must not hand it back to the profile lookup as user 0.
        let app = super::App::new(10, "com.example.dualapp").unwrap();
        super::remember_package_user(&app);
        assert_eq!(super::remembered_user("com.example.dualapp"), Some(10));
        assert_eq!(super::remembered_user("com.example.other"), None);
    }

    #[test]
    fn foreground_requires_user_and_full_package() {
        assert_eq!(
            parse_foreground(
                "topResumedActivity=ActivityRecord{abcd u10 com.example.game/.Main t2}"
            )
            .unwrap(),
            Some(App::new(10, "com.example.game").unwrap())
        );
        assert!(parse_foreground("mResumedActivity=classOnly").is_err());
        assert_eq!(parse_foreground("topResumedActivity=null").unwrap(), None);
    }
    #[test]
    fn legacy_resumed_summary_and_sleep_are_handled() {
        let raw = "mResumedActivity: ActivityRecord{abcd u0 com.example.game/.Main t2}";
        assert_eq!(
            parse_foreground(raw).unwrap(),
            Some(App::new(0, "com.example.game").unwrap())
        );
        assert_eq!(
            parse_foreground(&format!("mSleeping=true\n{raw}")).unwrap(),
            None
        );
    }
    #[test]
    fn focused_activity_wins_over_a_resumed_floating_window() {
        let raw = "topResumedActivity=ActivityRecord{x u0 io.github.neeschal.dashessential/android.app.NativeActivity t1}\n\
                 topResumedActivity=ActivityRecord{y u0 com.android.settings/.MiuiSettings t2}\n\
                 ResumedActivity: ActivityRecord{y u0 com.android.settings/.MiuiSettings t2}";
        assert_eq!(
            parse_foreground(raw).unwrap(),
            Some(App::new(0, "com.android.settings").unwrap())
        );
        assert!(parse_foreground(raw.split("ResumedActivity:").next().unwrap()).is_err());
    }
    #[test]
    fn gpu_baseline_copy_does_not_touch_cpu_or_touch() {
        let global = PersistedState {
            cpu_min_freq0: 1000,
            touch: 2,
            ..PersistedState::default()
        };
        let mut effective = global.clone();
        effective.perf = 3;
        effective.cpu_min_freq0 = 2100;
        effective.touch = 3;
        copy_preference(&Control::Gpu, &global, &mut effective);
        assert_eq!(effective.perf, global.perf);
        assert_eq!(effective.cpu_min_freq0, 2100);
        assert_eq!(effective.touch, 3);
    }
    #[test]
    fn cpu_range_baseline_does_not_change_governor() {
        let global = PersistedState {
            cpu0: "schedutil".into(),
            ..PersistedState::default()
        };
        let mut effective = global.clone();
        effective.cpu0 = "performance".into();
        copy_preference(&Control::CpuRange(0), &global, &mut effective);
        assert_eq!(effective.cpu0, "performance");
    }
    #[test]
    fn transient_scope_unwinds_and_is_thread_local() {
        assert!(!transient_write());
        {
            let _scope = Temporary::begin();
            assert!(transient_write());
            assert!(!std::thread::spawn(transient_write).join().unwrap());
        }
        assert!(!transient_write());
    }
    #[test]
    fn preferred_mode_parses_only_the_framework_reply() {
        assert_eq!(
            preferred_mode("User preferred display mode: null").unwrap(),
            (-1, -1, 0.0)
        );
        assert_eq!(
            preferred_mode("User preferred display mode: -1 -1 0.0").unwrap(),
            (-1, -1, 0.0)
        );
        assert!(preferred_mode("Command not supported").is_err());
        assert!(preferred_mode("User preferred display mode: 1280 2772 NaN").is_err());
    }
    #[test]
    fn physical_mode_matches_a_supported_rate_and_not_canvas_size() {
        assert_eq!(physical_mode("supportedModes [{id=1, width=1280, height=2772, fps=60.0}, {id=3, width=1280, height=2772, fps=120.00001}]",120).unwrap(),(1280,2772));
        assert!(physical_mode("{width=1280, height=2772, fps=60.0}", 90).is_err());
    }

    /// A hardware that accepts every control, so that the ownership map can
    /// be driven without the platform.
    #[derive(Default)]
    struct MockHardware {
        values: BTreeMap<Control, Target>,
    }
    impl Hardware for MockHardware {
        type Saved = Saved;
        fn capture(&mut self, _control: &Control) -> Result<Saved, String> {
            Ok(Saved {
                state: PersistedState::default(),
                live: Value::Null,
            })
        }
        fn apply(&mut self, control: &Control, target: &Target) -> Result<(), String> {
            self.values.insert(control.clone(), target.clone());
            Ok(())
        }
        fn restore(&mut self, control: &Control, _saved: &Saved) -> Result<(), String> {
            self.values.remove(control);
            Ok(())
        }
    }

    #[test]
    fn a_borrowed_write_does_not_change_the_state_of_the_device() {
        let before = persisted_state().lock().expect("state lock").clone();
        {
            // A per-app profile borrows the control: the preferences of the
            // device stay what they are.
            let _scope = Temporary::begin();
            mutate_persisted_state(|state| {
                state.perf = 2;
                state.gpu = "powersave".to_string();
                state.gpu_governor = "powersave".to_string();
            })
            .expect("mutate");
        }
        let after = persisted_state().lock().expect("state lock").clone();
        assert_eq!(before.perf, after.perf);
        assert_eq!(before.gpu, after.gpu);
        assert_eq!(before.gpu_governor, after.gpu_governor);
    }

    #[test]
    fn a_process_scan_tells_a_transient_loss_from_a_real_one() {
        let app = App::new(0, "com.example.game").expect("app");
        // The main process still in the foreground keeps the profile.
        let live = vec![ProcCandidate {
            process: "com.example.game".to_owned(),
            user: 0,
            adj: 0,
        }];
        assert!(proc_keeps_foreground(&live, &app));
        // A background process of the same package does not.
        let bg = vec![ProcCandidate {
            process: "com.example.game".to_owned(),
            user: 0,
            adj: 900,
        }];
        assert!(!proc_keeps_foreground(&bg, &app));
        // A foreground process of another package does not.
        let other = vec![ProcCandidate {
            process: "com.other".to_owned(),
            user: 0,
            adj: 0,
        }];
        assert!(!proc_keeps_foreground(&other, &app));
        // Another Android user running the same package name does not.
        let dual = vec![ProcCandidate {
            process: "com.example.game".to_owned(),
            user: 10,
            adj: 0,
        }];
        assert!(!proc_keeps_foreground(&dual, &app));
        // A service process of the package in the foreground does.
        let svc = vec![ProcCandidate {
            process: "com.example.game:gl".to_owned(),
            user: 0,
            adj: 100,
        }];
        assert!(proc_keeps_foreground(&svc, &app));
    }

    #[test]
    fn a_transient_foreground_loss_does_not_release_the_profile_immediately() {
        // The framework reports a null top resumed activity between scenes the
        // same way it reports a real switch. The release must outlive the
        // grace window before it takes the per-app profile away, or the global
        // profile is re-imposed for the second the app's profile is away and
        // the per-app settings look like they never applied.
        let app = App::new(0, "com.example.game").expect("app");
        let profile = Profile::parse(&json!({"enabled": true, "touch": 2})).expect("profile");
        let mut hardware = MockHardware::default();
        let mut owner = Ownership::<Saved>::default();
        owner
            .transition(&mut hardware, Some(&app), Some(&profile), true, true)
            .expect("apply");
        let mut config = Config {
            enabled: true,
            ..Config::default()
        };
        config.profiles.insert(app.clone(), profile);
        let mut runtime = Runtime {
            config,
            config_error: None,
            owner,
            foreground: Some(app.clone()),
            error: None,
            watching: true,
            source: "test",
            release_seen: None,
            stack: conditional::Stack::default(),
        };
        // Two consecutive summaries that report no foreground at all must keep
        // the profile armed while the loss is still transient.
        reconcile_with(&mut runtime, Wake::Changed, true, || Ok::<_, String>(None)).unwrap();
        reconcile_with(&mut runtime, Wake::Changed, true, || Ok::<_, String>(None)).unwrap();
        assert!(runtime.release_seen.is_some());
        assert!(!runtime.owner.held().is_empty());
        assert_eq!(
            runtime.foreground.as_ref().map(|app| app.package.as_str()),
            Some("com.example.game")
        );
    }

    #[test]
    fn a_foreground_that_does_not_answer_keeps_the_profile_of_the_app() {
        let app = App::new(0, "com.example.kept").expect("app");
        let profile = Profile::parse(&json!({"enabled":true,"touch":2})).expect("profile");
        let mut hardware = MockHardware::default();
        let mut owner = Ownership::<Saved>::default();
        owner
            .transition(&mut hardware, Some(&app), Some(&profile), true, true)
            .expect("apply");
        assert!(!owner.held().is_empty());
        let mut config = Config {
            enabled: true,
            ..Config::default()
        };
        config.profiles.insert(app.clone(), profile);
        let mut runtime = Runtime {
            config,
            config_error: None,
            owner,
            foreground: Some(app.clone()),
            error: None,
            watching: true,
            source: "test",
            release_seen: None,
            stack: conditional::Stack::default(),
        };
        // The framework does not answer.
        let result = reconcile_with(&mut runtime, Wake::Changed, true, || {
            Err("framework silent".to_string())
        });
        assert!(result.is_err());
        // The profile of the app is still in effect: it was not given back
        // because the platform was slow.
        assert!(!runtime.owner.held().is_empty());
        assert!(matches!(runtime.owner.status, Status::Active(_)));
    }

    // The takeover writes the controls to the metal, so it needs the device's
    // writable sysfs nodes; on a plain host the transition lands in
    // RecoveryRequired instead of Active. The host has no touch or charging
    // nodes to give, which is why this one runs against the device only.
    #[cfg(target_os = "android")]
    #[test]
    fn a_conditional_profile_takes_over_when_no_app_is_in_front() {
        // The conditional stack sits between the per-app layer and the global
        // profile: with no app in front that owns the controls, the strongest
        // condition that holds decides what the device runs.
        let mut stack = conditional::Stack::default();
        stack
            .upsert(
                &json!({
                    "name": "unconditional",
                    "enabled": true,
                    "charging": null,
                    "screen_on": null,
                    "profile": {"enabled": true, "touch": 1}
                }),
                &Capabilities {
                    touch: std::collections::BTreeSet::from([1u8, 2, 3]),
                    ..Capabilities::default()
                },
            )
            .expect("upsert");
        let mut runtime = Runtime {
            config: Config {
                enabled: true,
                ..Config::default()
            },
            config_error: None,
            owner: Ownership::<Saved>::default(),
            foreground: None,
            error: None,
            watching: true,
            source: "test",
            release_seen: None,
            stack,
        };
        reconcile_with(&mut runtime, Wake::Changed, true, || Ok::<_, String>(None)).unwrap();
        // The stack is the owner now, which is what distinguishes it from the
        // global profile the runtime would otherwise fall back to. Whether
        // the control actually lands on the metal depends on the device
        // answering, which the adapter does on a phone and refuses in a test
        // environment; the choice the runtime made is the portable assertion.
        match &runtime.owner.status {
            Status::Active(app) => assert_eq!(app.package, "conditional_stack"),
            _ => panic!("the conditional stack did not take over"),
        }
    }

    #[test]
    fn a_per_app_profile_keeps_the_gpu_from_the_global_writers() {
        assert!(global_may_write_gpu());
        publish_owned(control_bit(&Control::Gpu));
        assert!(!global_may_write_gpu());
        assert!(owns_gpu());
        publish_owned(0);
        assert!(global_may_write_gpu());
        assert!(!owns_gpu());
    }

    #[test]
    fn foreground_fps_light_is_a_supported_command() {
        assert!(is_command("GET app.fps.light"));
        let value = command("GET app.fps.light").expect("reading");
        assert!(value.get("valid").and_then(Value::as_bool).is_some());
        assert!(value.get("package").is_some());
    }

    #[test]
    fn foreground_fps_answers_with_a_typed_reading() {
        assert!(is_command("GET app.fps"));
        let value = command("GET app.fps").expect("reading");
        assert!(value.get("fps").and_then(Value::as_f64).is_some());
        assert!(value.get("node").and_then(Value::as_str).is_some());
        // `valid` is present even when this host exposes no vendor node, so
        // the overlay can tell "no reading" from "zero FPS".
        assert!(value.get("valid").and_then(Value::as_bool).is_some());
        // The snapshot also carries the foreground package and the sensors a
        // player watches beside the reading. `package` is always present
        // (possibly null); a sensor the ROM hides is omitted rather than
        // reported as a fake zero.
        assert!(value.get("package").is_some());
        for key in [
            "gpuUtil",
            "gpuMHz",
            "cpuMHz",
            "tempDeciC",
            "cpuLoad",
            "ramUsedMb",
            "ramTotalMb",
            "batteryLevel",
        ] {
            if let Some(field) = value.get(key) {
                assert!(field.as_i64().is_some(), "{key} must stay numeric");
            }
        }
    }

    #[test]
    fn fps_recording_commands_are_routed() {
        assert!(is_command("GET app.fps.record"));
        assert!(is_command("GET app.fps.sessions"));
        assert!(is_command("SET app.fps.record 1"));
        assert!(is_command("SET app.fps.record 0"));
        assert!(is_command("SET app.fps.auto 1"));
        assert!(is_command("SET app.fps.note 1 \"boss\""));
        assert!(is_command("ACTION app.fps.delete 1"));
        assert!(is_command("ACTION app.fps.clear"));
        let live = command("GET app.fps.record").expect("recording status");
        assert!(live.get("active").and_then(Value::as_bool).is_some());
        assert!(live.get("samples").and_then(Value::as_u64).is_some());
        let sessions = command("GET app.fps.sessions").expect("session list");
        assert!(sessions.as_array().is_some());
    }

    /// An unknown journal entry must not stop the others from being restored.
    ///
    /// The recovery used to abort on the first failure, which left the daemon
    /// permanently "waiting for recovery" and refused every per-app command.
    #[test]
    fn an_unknown_journal_entry_fails_only_itself() {
        let token = Saved {
            state: PersistedState::default(),
            live: Value::Null,
        };
        let error = restore_journal_entry("no-such-control", &token)
            .expect_err("an unknown control cannot be restored");
        assert_eq!(error, "unknown recovery control");
    }

    /// `state_dir()` resolves once per process, so a test that needs a state
    /// directory runs its assertions in a child process that sees only its
    /// own `DASH_STATE_DIR`.
    #[test]
    fn apply_config_is_durable_and_live() {
        if let Some(directory) = std::env::var_os("DASH_APPLY_CONFIG_CHILD") {
            let _directory = std::path::PathBuf::from(directory);
            let raw = "{\"schema\":1,\"enabled\":true,\"notify\":false,\"profiles\":[{\"user\":0,\"package\":\"com.example.game\",\"profile\":{}}]}";
            let config = Config::parse(raw).unwrap();
            super::apply_config(config).unwrap();
            let reloaded = Config::load(&super::state_dir().join("app-profiles.json")).unwrap();
            assert!(reloaded.enabled);
            assert_eq!(reloaded.profiles.len(), 1);
            let runtime = super::runtime().lock().unwrap();
            assert_eq!(runtime.config.profiles.len(), 1);
            assert!(runtime.config_error.is_none());
            return;
        }
        let directory =
            std::env::temp_dir().join(format!("dash-apply-config-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "app_runtime::tests::apply_config_is_durable_and_live",
            ])
            .env(crate::STATE_DIR_ENV, &directory)
            .env("DASH_APPLY_CONFIG_CHILD", &directory)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "apply_config child failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::fs::remove_dir_all(&directory).ok();
    }
}
