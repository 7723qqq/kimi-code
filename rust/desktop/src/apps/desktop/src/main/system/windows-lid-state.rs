//! Port of `apps/desktop/src/main/system/windows-lid-state.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const TS_SOURCE: &str = "apps/desktop/src/main/system/windows-lid-state.ts";
pub const TS_LINES: usize = 127;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LidActions { pub ac: i64, pub dc: i64 }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LidPlan { pub actions: LidActions, pub owners: Vec<String> }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsLidStateData { pub version: i64, pub plans: BTreeMap<String, LidPlan>, pub released: Vec<String> }

fn valid_uuid(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.len() != 36 { return false; }
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if *byte != b'-' { return false; }
        } else if !byte.is_ascii_hexdigit() { return false; }
    }
    true
}

fn parse_state(value: &Value) -> Result<WindowsLidStateData, String> {
    let error = || "Invalid shared power scheme backups".to_string();
    let obj = value.as_object().ok_or_else(error)?;
    if obj.get("version").and_then(Value::as_i64) != Some(1) { return Err(error()); }
    let released_values = obj.get("released").and_then(Value::as_array).ok_or_else(error)?;
    let mut released = Vec::new();
    for value in released_values {
        released.push(value.as_str().ok_or_else(error)?.to_string());
    }
    let plans_obj = obj.get("plans").and_then(Value::as_object).ok_or_else(error)?;
    let mut plans = BTreeMap::new();
    for (id, plan_value) in plans_obj {
        if !valid_uuid(id) { return Err(error()); }
        let plan = plan_value.as_object().ok_or_else(error)?;
        let ac = plan.get("ac").and_then(Value::as_i64).ok_or_else(error)?;
        let dc = plan.get("dc").and_then(Value::as_i64).ok_or_else(error)?;
        if !(0..=3).contains(&ac) || !(0..=3).contains(&dc) { return Err(error()); }
        let owners_values = plan.get("owners").and_then(Value::as_array).ok_or_else(error)?;
        if owners_values.is_empty() { return Err(error()); }
        let mut owners = Vec::new();
        for owner in owners_values {
            let text = owner.as_str().ok_or_else(error)?;
            if text.is_empty() { return Err(error()); }
            owners.push(text.to_string());
        }
        plans.insert(id.clone(), LidPlan { actions: LidActions { ac, dc }, owners });
    }
    Ok(WindowsLidStateData { version: 1, plans, released })
}

fn state_to_json(state: &WindowsLidStateData) -> Value {
    let mut plans = Map::new();
    for (id, plan) in &state.plans {
        plans.insert(id.clone(), json!({ "ac": plan.actions.ac, "dc": plan.actions.dc, "owners": plan.owners }));
    }
    json!({ "version": state.version, "plans": plans, "released": state.released })
}

#[derive(Clone, Debug)]
pub struct WindowsLidState {
    file: String,
    owner: String,
    state: WindowsLidStateData,
}

pub fn owner_id() -> String { super::prevent_lid_sleep::lid_owner_id() }

pub fn open_windows_lid_state(file: &str, owner: &str) -> Result<WindowsLidState, String> {
    WindowsLidState::new(file, owner)
}

pub fn with_windows_lid_lock<R>(
    file: &str,
    owner: &str,
    f: impl FnOnce(&mut WindowsLidState) -> Result<R, String>,
) -> Result<R, String> {
    super::prevent_lid_sleep::with_windows_lid_lock_for_path(Path::new(file), || {
        let mut state = WindowsLidState::new(file, owner)?;
        f(&mut state)
    })
}

impl WindowsLidState {
    pub fn new(file: &str, owner: &str) -> Result<Self, String> {
        let state = match fs::read_to_string(file) {
            Ok(text) => {
                let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                parse_state(&value)?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => WindowsLidStateData { version: 1, plans: BTreeMap::new(), released: Vec::new() },
            Err(error) => return Err(error.to_string()),
        };
        Ok(Self { file: file.to_string(), owner: owner.to_string(), state })
    }

    fn save(&self) -> Result<(), String> {
        crate::app::atomic_json::write_atomic_json_sync(Path::new(&self.file), &state_to_json(&self.state)).map_err(|error| error.to_string())
    }

    fn add_owner(&mut self, id: &str, original: LidActions) {
        self.state.released.retain(|owner| owner != &self.owner);
        let plan = self.state.plans.entry(id.to_string()).or_insert_with(|| LidPlan { actions: original, owners: Vec::new() });
        if !plan.owners.iter().any(|owner| owner == &self.owner) {
            plan.owners.push(self.owner.clone());
        }
    }

    pub fn migrate(&mut self, backups: &BTreeMap<String, LidActions>) -> Result<(), String> {
        for (id, original) in backups {
            if !valid_uuid(id) || !(0..=3).contains(&original.ac) || !(0..=3).contains(&original.dc) { return Err("Invalid power scheme backups".into()); }
            if let Some(existing) = self.state.plans.get(id) {
                if existing.actions != *original {
                    return Err("Conflicting legacy power scheme backups; manual recovery is required".into());
                }
            }
        }
        for (id, original) in backups {
            self.add_owner(id, *original);
        }
        if !backups.is_empty() { self.save()?; }
        Ok(())
    }

    pub fn claim(&mut self, id: &str, original: LidActions) -> Result<(), String> {
        if !valid_uuid(id) || !(0..=3).contains(&original.ac) || !(0..=3).contains(&original.dc) || self.owner.is_empty() { return Err("Invalid power scheme backup claim".into()); }
        self.add_owner(id, original);
        self.save()
    }

    pub fn owned(&self) -> BTreeMap<String, LidActions> {
        self.state.plans.iter().filter(|(_, plan)| plan.owners.iter().any(|owner| owner == &self.owner))
            .map(|(id, plan)| (id.clone(), plan.actions)).collect()
    }

    pub fn restorable(&self) -> BTreeMap<String, LidActions> {
        self.state.plans.iter().filter(|(_, plan)| plan.owners.len() == 1 && plan.owners[0] == self.owner)
            .map(|(id, plan)| (id.clone(), plan.actions)).collect()
    }

    pub fn release(&mut self) -> Result<(), String> {
        let owner = self.owner.clone();
        self.state.plans.retain(|_, plan| {
            plan.owners.retain(|o| o != &owner);
            !plan.owners.is_empty()
        });
        if !self.state.released.iter().any(|o| o == &owner) {
            self.state.released.push(owner);
        }
        self.save()
    }

    pub fn was_released(&self) -> bool {
        self.state.released.iter().any(|owner| owner == &self.owner)
    }
}

pub fn state_path(local_app_data: Option<&str>) -> Result<String, String> {
    let base = local_app_data.filter(|s| !s.is_empty()).ok_or_else(|| "LOCALAPPDATA is unavailable".to_string())?;
    let separator = if base.contains('\\') { '\\' } else { '/' };
    Ok(format!("{}{sep}Kimi Code{sep}power-management{sep}lid.json", base.trim_end_matches(['/', '\\']), sep = separator))
}

pub fn with_windows_lid_mutex_key(key: &str) -> String {
    let lowered = key.to_lowercase();
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in lowered.bytes() { hash ^= byte as u64; hash = hash.wrapping_mul(0x100000001b3); }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_claims_releases_and_roundtrips() {
        let path = state_path(Some("/tmp/LocalAppData")).unwrap();
        assert!(path.ends_with("Kimi Code/power-management/lid.json"));
        assert!(state_path(None).is_err());
        let dir = std::env::temp_dir().join(format!("kimi-lid-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("lid.json");
        let id = "123e4567-e89b-12d3-a456-426614174000";
        let mut a = WindowsLidState::new(file.to_str().unwrap(), "owner-a").unwrap();
        a.claim(id, LidActions { ac: 1, dc: 2 }).unwrap();
        assert_eq!(a.owned().get(id), Some(&LidActions { ac: 1, dc: 2 }));
        assert_eq!(a.restorable().len(), 1);
        let mut b = WindowsLidState::new(file.to_str().unwrap(), "owner-b").unwrap();
        b.claim(id, LidActions { ac: 1, dc: 2 }).unwrap();
        assert!(b.restorable().is_empty());
        b.release().unwrap();
        assert!(b.was_released());
        let a2 = WindowsLidState::new(file.to_str().unwrap(), "owner-a").unwrap();
        assert_eq!(a2.restorable().get(id), Some(&LidActions { ac: 1, dc: 2 }));
        let mut conflict = WindowsLidState::new(file.to_str().unwrap(), "owner-c").unwrap();
        assert!(conflict.migrate(&BTreeMap::from([(id.to_string(), LidActions { ac: 0, dc: 0 })])).is_err());
        fs::write(&file, r#"{"version":1,"plans":{"bad":{}},"released":[]}"#).unwrap();
        assert!(WindowsLidState::new(file.to_str().unwrap(), "x").is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}