//! Conditional profiles, the stack above the global profile.
//!
//! A per-app profile is the strongest statement a user can make: this app,
//! these controls. Below it sits the global profile, which is everything
//! else. Between the two, a conditional profile answers a state of the
//! device rather than an app: what the GPU should do while charging, what
//! the CPU should do while the screen is off.
//!
//! The stack has one rule, and it is fixed so the user never has to wonder
//! which condition wins. From strongest to weakest: a charging condition, a
//! screen-off condition, a screen-on condition, and then the global profile.
//! Charging a device changes its thermal budget outright, so it outranks
//! everything below the per-app layer; the screen state follows because it
//! is the next coarsest fact about the device. A conditional never overrides
//! a foreground app's own profile, which keeps the layer the user chose for
//! an app authoritative while that app is in front.

use super::app_controls::{Capabilities, Profile};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

const SCHEMA: u64 = 1;
const MAX_CONDITIONALS: usize = 32;
const MAX_NAME: usize = 32;

/// One conditional profile: a name, the state it answers, and the controls.
#[derive(Clone, Debug)]
pub(super) struct Conditional {
    name: String,
    enabled: bool,
    /// `Some(true)` means the device must be charging, `Some(false)` that it
    /// must not be. `None` does not care.
    charging: Option<bool>,
    /// `Some(true)` means the screen must be on, `Some(false)` that it must
    /// be off. `None` does not care.
    screen_on: Option<bool>,
    /// Battery percentage must be at most this value. `None` does not care.
    battery_max: Option<u8>,
    /// Battery percentage must be at least this value. `None` does not care.
    battery_min: Option<u8>,
    /// Hour of day (0..=23, local time) the condition starts. Paired with
    /// `time_end`; equal values mean the whole day.
    time_start: Option<u8>,
    /// Hour of day (0..=23, local time) the condition ends.
    time_end: Option<u8>,
    profile: Profile,
}

/// Parses an optional hour 0..=23. Anything else is refused so a typo cannot
/// silently turn a time condition into "always".
fn parse_hour(value: &Value, key: &str) -> Result<Option<u8>, String> {
    match value.get(key) {
        Some(Value::Null) | None => Ok(None),
        Some(Value::Number(number)) => number
            .as_u64()
            .filter(|hour| *hour <= 23)
            .map(|hour| Some(hour as u8))
            .ok_or_else(|| format!("conditional {key} must be an hour 0..23")),
        _ => Err(format!("conditional {key} must be an hour 0..23")),
    }
}

/// Parses an optional battery percentage cap.
fn parse_percent(value: &Value, key: &str) -> Result<Option<u8>, String> {
    match value.get(key) {
        Some(Value::Null) | None => Ok(None),
        Some(Value::Number(number)) => number
            .as_u64()
            .filter(|percent| *percent <= 100)
            .map(|percent| Some(percent as u8))
            .ok_or_else(|| format!("conditional {key} must be a percentage 0..100")),
        _ => Err(format!("conditional {key} must be a percentage 0..100")),
    }
}

/// The whole stack, persisted as one file next to the per-app profiles.
#[derive(Clone, Debug, Default)]
pub(super) struct Stack {
    conditionals: Vec<Conditional>,
}

impl Conditional {
    fn parse(value: &Value) -> Result<Self, String> {
        let name = value["name"].as_str().unwrap_or_default().trim();
        if name.is_empty() || name.len() > MAX_NAME {
            return Err("conditional name must be 1..=32 characters".into());
        }
        if !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            return Err("conditional name may only contain letters, digits, _ and -".into());
        }
        let charging = match value.get("charging") {
            Some(Value::Bool(v)) => Some(*v),
            Some(Value::Null) | None => None,
            _ => return Err("conditional charging must be true, false or null".into()),
        };
        let screen_on = match value.get("screen_on") {
            Some(Value::Bool(v)) => Some(*v),
            Some(Value::Null) | None => None,
            _ => return Err("conditional screen_on must be true, false or null".into()),
        };
        let battery_max = parse_percent(value, "battery_max")?;
        let battery_min = parse_percent(value, "battery_min")?;
        if let (Some(min), Some(max)) = (battery_min, battery_max)
            && min > max
        {
            return Err("conditional battery_min must not exceed battery_max".into());
        }
        let time_start = parse_hour(value, "time_start")?;
        let time_end = parse_hour(value, "time_end")?;
        if time_start.is_some() != time_end.is_some() {
            return Err("conditional time_start and time_end must be set together".into());
        }
        let profile = Profile::parse(&value["profile"])?;
        Ok(Self {
            name: name.to_owned(),
            enabled: value["enabled"].as_bool().unwrap_or(true),
            charging,
            screen_on,
            battery_max,
            battery_min,
            time_start,
            time_end,
            profile,
        })
    }

    /// The controls this conditional applies. Used by the runtime when it
    /// resolves the stack, so the profile can be handed to the adapter.
    pub(super) fn profile(&self) -> &Profile {
        &self.profile
    }

    pub(super) fn json(&self) -> Value {
        json!({
            "name": self.name,
            "enabled": self.enabled,
            "charging": self.charging,
            "screen_on": self.screen_on,
            "battery_max": self.battery_max,
            "battery_min": self.battery_min,
            "time_start": self.time_start,
            "time_end": self.time_end,
            "profile": self.profile.json(),
        })
    }

    /// Whether a clock hour falls in the time window. A window that starts
    /// after it ends wraps over midnight (`22` to `6` means night). Equal
    /// bounds mean the whole day. No window means always.
    fn matches_time(&self, hour: u8) -> bool {
        match (self.time_start, self.time_end) {
            (Some(start), Some(end)) if start == end => true,
            (Some(start), Some(end)) if start < end => hour >= start && hour < end,
            (Some(start), Some(end)) => hour >= start || hour < end,
            _ => true,
        }
    }

    fn matches(
        &self,
        charging: bool,
        screen_on: bool,
        battery: Option<u8>,
        hour: Option<u8>,
    ) -> bool {
        if !self.charging.is_none_or(|wanted| wanted == charging)
            || !self.screen_on.is_none_or(|wanted| wanted == screen_on)
        {
            return false;
        }
        if self.battery_min.is_some() || self.battery_max.is_some() {
            let Some(level) = battery else {
                return false;
            };
            if self.battery_min.is_some_and(|min| level < min)
                || self.battery_max.is_some_and(|max| level > max)
            {
                return false;
            }
        }
        if self.time_start.is_some() || self.time_end.is_some() {
            let Some(hour) = hour else {
                return false;
            };
            if !self.matches_time(hour) {
                return false;
            }
        }
        true
    }

    /// The precedence of the condition this profile answers. Lower is
    /// stronger. Charging comes first because it changes the thermal budget
    /// of the whole device, then the screen state, then battery-level and
    /// time windows, and a conditional that names no condition is the weakest
    /// of all because it is always true.
    fn rank(&self) -> u8 {
        if self.charging.is_some() {
            return 0;
        }
        match self.screen_on {
            Some(false) => return 1,
            Some(true) => return 2,
            None => {}
        }
        if self.battery_min.is_some() || self.battery_max.is_some() {
            return 3;
        }
        if self.time_start.is_some() || self.time_end.is_some() {
            return 4;
        }
        5
    }
}

impl Stack {
    fn path() -> PathBuf {
        crate::state_dir().join("conditionals.json")
    }

    pub(super) fn load() -> Self {
        let Ok(raw) = fs::read_to_string(Self::path()) else {
            return Stack::default();
        };
        // A damaged file costs the user their stack, so a bad entry is
        // skipped instead of dropping everything; the good entries survive.
        let Ok(value) = serde_json::from_str::<Value>(&raw) else {
            return Stack::default();
        };
        let Some(items) = value["conditionals"].as_array() else {
            return Stack::default();
        };
        let conditionals = items
            .iter()
            .filter_map(|item| Conditional::parse(item).ok())
            .take(MAX_CONDITIONALS)
            .collect();
        Stack { conditionals }
    }

    pub(super) fn save(&self) -> Result<(), String> {
        let raw = json!({
            "schema": SCHEMA,
            "conditionals": self.conditionals.iter().map(Conditional::json).collect::<Vec<_>>(),
        });
        let dir = crate::state_dir();
        if !dir.exists() {
            return Err("state directory missing".into());
        }
        let text = serde_json::to_string(&raw).map_err(|e| e.to_string())?;
        // Write to a sibling temp file, then rename, so a fault never leaves
        // a truncated stack in place of a good one.
        let tmp = dir.join("conditionals.json.tmp");
        let mut file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        fs::rename(&tmp, Self::path()).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// The strongest enabled conditional that the device currently matches,
    /// or none, in which case the global profile applies as before.
    pub(super) fn active(
        &self,
        charging: bool,
        screen_on: bool,
        battery: Option<u8>,
        hour: Option<u8>,
    ) -> Option<&Conditional> {
        let mut best: Option<&Conditional> = None;
        for conditional in &self.conditionals {
            if !conditional.enabled || !conditional.matches(charging, screen_on, battery, hour) {
                continue;
            }
            if best.is_none_or(|other| conditional.rank() < other.rank()) {
                best = Some(conditional);
            }
        }
        best
    }

    pub(super) fn list(&self) -> Value {
        json!({
            "schema": SCHEMA,
            "conditionals": self.conditionals.iter().map(Conditional::json).collect::<Vec<_>>(),
            "charging": crate::usb("online") == "1",
            "screenOn": crate::screen_is_on() == Some(true),
            "battery": crate::battery("capacity").trim().parse::<u8>().ok(),
            "hour": crate::local_hour(),
        })
    }

    /// Add or replace one conditional by name. The profile is validated
    /// against the live capabilities, exactly the way a per-app profile is,
    /// so the stack cannot store a control the device cannot take.
    pub(super) fn upsert(&mut self, value: &Value, caps: &Capabilities) -> Result<(), String> {
        let conditional = Conditional::parse(value)?;
        caps.validate(&conditional.profile)?;
        if !conditional.enabled {
            // A stored but disabled conditional is still validated, because it
            // is one tap away from being enabled.
        }
        if self.conditionals.iter().any(|c| c.name == conditional.name) {
            self.conditionals.retain(|c| c.name != conditional.name);
        } else if self.conditionals.len() >= MAX_CONDITIONALS {
            return Err("too many conditionals".into());
        }
        self.conditionals.push(conditional);
        self.conditionals.sort_by_key(|c| c.rank());
        Ok(())
    }

    pub(super) fn remove(&mut self, name: &str) -> Result<(), String> {
        let before = self.conditionals.len();
        self.conditionals.retain(|c| c.name != name);
        if self.conditionals.len() == before {
            return Err("unknown conditional name".into());
        }
        Ok(())
    }

    /// Replace the whole stack from imported JSON, validating every entry
    /// against the live capabilities the way `upsert` validates one. Entries
    /// this device cannot honour are dropped and named in the answer, because
    /// an import must never store a control this kernel cannot take; an entry
    /// that does not even parse refuses the replace outright, so a malformed
    /// bundle cannot erase a good stack. Replaces, never merges: an import
    /// replaces everything.
    pub(super) fn replace(
        &mut self,
        items: &Value,
        caps: &Capabilities,
    ) -> Result<Vec<String>, String> {
        let entries = items.as_array().ok_or("missing conditionals array")?;
        if entries.len() > MAX_CONDITIONALS {
            return Err("too many conditionals".into());
        }
        // Parse and validate everything before touching the stack, so a
        // refusal leaves it exactly as it was.
        let mut replaced = Vec::new();
        let mut rejected = Vec::new();
        for item in entries {
            let conditional = Conditional::parse(item)?;
            match caps.validate(&conditional.profile) {
                Ok(()) => replaced.push(conditional),
                Err(_) => rejected.push(conditional.name),
            }
        }
        replaced.sort_by_key(|conditional| conditional.rank());
        self.conditionals = replaced;
        Ok(rejected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conditional(name: &str, charging: Option<bool>, screen_on: Option<bool>) -> Conditional {
        Conditional {
            name: name.into(),
            enabled: true,
            charging,
            screen_on,
            battery_max: None,
            battery_min: None,
            time_start: None,
            time_end: None,
            profile: Profile::default(),
        }
    }

    fn battery_conditional(name: &str, min: Option<u8>, max: Option<u8>) -> Conditional {
        Conditional {
            battery_min: min,
            battery_max: max,
            ..conditional(name, None, None)
        }
    }

    fn timed_conditional(name: &str, start: u8, end: u8) -> Conditional {
        Conditional {
            time_start: Some(start),
            time_end: Some(end),
            ..conditional(name, None, None)
        }
    }

    #[test]
    fn the_stack_prefers_charging_over_the_screen_state() {
        let stack = Stack {
            conditionals: vec![
                conditional("screen-on-job", None, Some(true)),
                conditional("charge-job", Some(true), None),
                conditional("screen-off-saver", None, Some(false)),
            ],
        };
        // Charging with the screen on: the charging condition wins.
        let active = stack
            .active(true, true, None, None)
            .map(|c| c.name.as_str());
        assert_eq!(active, Some("charge-job"));
        // Off the charger with the screen off: the screen-off condition is
        // the strongest one that still matches.
        let active = stack
            .active(false, false, None, None)
            .map(|c| c.name.as_str());
        assert_eq!(active, Some("screen-off-saver"));
        // On battery with the screen on: only the screen-on job matches.
        let active = stack
            .active(false, true, None, None)
            .map(|c| c.name.as_str());
        assert_eq!(active, Some("screen-on-job"));
    }

    #[test]
    fn a_disabled_conditional_is_skipped_and_no_match_falls_back() {
        let mut stack = Stack {
            conditionals: vec![conditional("only", Some(false), None)],
        };
        assert_eq!(
            stack
                .active(false, true, None, None)
                .map(|c| c.name.as_str()),
            Some("only")
        );
        stack.conditionals[0].enabled = false;
        assert_eq!(
            stack
                .active(false, true, None, None)
                .map(|c| c.name.as_str()),
            None
        );
        // A charging-only conditional never matches while charging.
        let plug = Stack {
            conditionals: vec![conditional("plug", Some(true), None)],
        };
        assert_eq!(
            plug.active(false, false, None, None)
                .map(|c| c.name.as_str()),
            None
        );
    }

    #[test]
    fn battery_and_time_conditions_match_only_inside_their_window() {
        // A low-battery profile answers at or below its cap, not above it.
        let stack = Stack {
            conditionals: vec![battery_conditional("low", None, Some(20))],
        };
        assert_eq!(
            stack
                .active(false, true, Some(20), None)
                .map(|c| c.name.as_str()),
            Some("low")
        );
        assert!(stack.active(false, true, Some(21), None).is_none());
        // An unknown battery level cannot satisfy a battery condition.
        assert!(stack.active(false, true, None, None).is_none());
        // A keep-charged profile answers only at or above its floor.
        let stack = Stack {
            conditionals: vec![battery_conditional("high", Some(80), None)],
        };
        assert_eq!(
            stack
                .active(true, true, Some(81), None)
                .map(|c| c.name.as_str()),
            Some("high")
        );
        assert!(stack.active(true, true, Some(79), None).is_none());
    }

    #[test]
    fn a_time_window_wraps_over_midnight_and_an_equal_window_is_always() {
        // 22 to 6 is the night: 23 and 5 are inside, 12 is outside.
        let stack = Stack {
            conditionals: vec![timed_conditional("night", 22, 6)],
        };
        assert_eq!(
            stack
                .active(false, true, None, Some(23))
                .map(|c| c.name.as_str()),
            Some("night")
        );
        assert_eq!(
            stack
                .active(false, true, None, Some(5))
                .map(|c| c.name.as_str()),
            Some("night")
        );
        assert!(stack.active(false, true, None, Some(12)).is_none());
        // Equal bounds are the whole day, and an unknown hour never matches.
        let stack = Stack {
            conditionals: vec![timed_conditional("always", 9, 9)],
        };
        assert_eq!(
            stack
                .active(false, true, None, Some(3))
                .map(|c| c.name.as_str()),
            Some("always")
        );
        assert!(stack.active(false, true, None, None).is_none());
    }

    #[test]
    fn charging_still_outranks_battery_and_time() {
        let stack = Stack {
            conditionals: vec![
                timed_conditional("night", 22, 6),
                battery_conditional("low", None, Some(10)),
                conditional("plug", Some(true), None),
            ],
        };
        // Charging at night with a low battery: the charging condition wins.
        assert_eq!(
            stack
                .active(true, true, Some(5), Some(23))
                .map(|c| c.name.as_str()),
            Some("plug")
        );
        // Off the charger: the battery condition outranks the time window.
        assert_eq!(
            stack
                .active(false, true, Some(5), Some(23))
                .map(|c| c.name.as_str()),
            Some("low")
        );
    }

    #[test]
    fn invalid_battery_and_time_fields_are_refused() {
        let bad = |value: Value| Conditional::parse(&value).is_err();
        assert!(bad(json!({"name": "x", "battery_max": 101, "profile": {}})));
        assert!(bad(
            json!({"name": "x", "battery_min": 80, "battery_max": 20, "profile": {}})
        ));
        assert!(bad(
            json!({"name": "x", "time_start": 24, "time_end": 6, "profile": {}})
        ));
        // A time window needs both ends.
        assert!(bad(json!({"name": "x", "time_start": 22, "profile": {}})));
        assert!(!bad(
            json!({"name": "x", "battery_max": 20, "time_start": 22, "time_end": 6, "profile": {}})
        ));
    }

    #[test]
    fn upsert_replaces_by_name_and_sorts_the_stack() {
        let mut stack = Stack::default();
        let caps = Capabilities::default();
        let value = serde_json::json!({
            "name": "charge-job",
            "enabled": true,
            "charging": true,
            "profile": {},
        });
        stack.upsert(&value, &caps).unwrap();
        assert_eq!(stack.conditionals.len(), 1);
        // The same name replaces the entry instead of adding one.
        stack.upsert(&value, &caps).unwrap();
        assert_eq!(stack.conditionals.len(), 1);
        // A bad name is refused.
        let bad = serde_json::json!({ "name": "not legal", "profile": {} });
        assert!(Stack::default().upsert(&bad, &caps).is_err());
        // Removing a name that is not there is refused too.
        assert!(stack.remove("nope").is_err());
        stack.remove("charge-job").unwrap();
        assert!(stack.conditionals.is_empty());
    }

    #[test]
    fn replace_validates_every_entry_and_names_the_refusals() {
        // Default capabilities carry no supported control at all, so a
        // concrete control is always unsupported against them.
        let caps = Capabilities::default();
        let mut stack = Stack::default();
        let items = serde_json::json!([
            {"name": "kept", "enabled": true, "profile": {}},
            {"name": "unsupported", "profile": {"touch": 1}},
        ]);
        let rejected = stack.replace(&items, &caps).unwrap();
        assert_eq!(rejected, vec!["unsupported".to_string()]);
        assert_eq!(
            stack
                .conditionals
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            vec!["kept"]
        );
        // A malformed entry refuses the replace and leaves the stack intact.
        let bad = serde_json::json!([{"name": "not legal", "profile": {}}]);
        assert!(stack.replace(&bad, &caps).is_err());
        assert_eq!(
            stack
                .conditionals
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            vec!["kept"]
        );
        // More conditionals than the stack may hold refuses the replace.
        let many: Vec<serde_json::Value> = (0..40)
            .map(|index| serde_json::json!({"name": format!("c{index}"), "profile": {}}))
            .collect();
        assert!(stack.replace(&serde_json::json!(many), &caps).is_err());
    }
}
