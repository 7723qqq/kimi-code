//! Mirror of `packages/app-i18n/src/locales/en/mobile.ts` (locale data, 20 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/mobile.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r###"{
  "openSwitcher": "Switch session / project",
  "openSettings": "Session settings",
  "settingsTitle": "Settings",
  "groupSession": "Current session",
  "groupApp": "App preferences",
  "groupAccount": "Account",
  "sheetLabel": "Sheet",
  "closeSheet": "Close",
  "back": "Back",
  "clearSearch": "Clear search",
  "permManualSub": "Auto-read only; everything else needs your approval first",
  "permAutoSub": "Everything runs and is decided automatically; only plans in Plan mode wait for your review",
  "permYoloSub": "Routine edits and commands run automatically; risky actions, questions, and plans still ask",
  "permUnrestrictedSub": "Suspends the moral/safety contract; a hazardous shell command can still require confirmation",
  "planModeSub": "Plan mode",
  "goalModeSub": "Goal mode",
  "swarmModeSub": "Swarm mode",
  "towerModeSub": "Tower mode",
  "viewFlat": "Flat",
  "viewGrouped": "By project"
}"###).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("openSwitcher", "Switch session / project"),
        ("openSettings", "Session settings"),
        ("settingsTitle", "Settings"),
        ("groupSession", "Current session"),
        ("groupApp", "App preferences"),
        ("groupAccount", "Account"),
        ("sheetLabel", "Sheet"),
        ("closeSheet", "Close"),
        ("back", "Back"),
        ("clearSearch", "Clear search"),
        ("permManualSub", "Auto-read only; everything else needs your approval first"),
        ("permAutoSub", "Everything runs and is decided automatically; only plans in Plan mode wait for your review"),
        ("permYoloSub", "Routine edits and commands run automatically; risky actions, questions, and plans still ask"),
        ("permUnrestrictedSub", "Suspends the moral/safety contract; a hazardous shell command can still require confirmation"),
        ("planModeSub", "Plan mode"),
        ("goalModeSub", "Goal mode"),
        ("swarmModeSub", "Swarm mode"),
        ("towerModeSub", "Tower mode"),
        ("viewFlat", "Flat"),
        ("viewGrouped", "By project"),
    ]
}
