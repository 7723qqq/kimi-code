//! Ported from apps/desktop/src/main/system/power-save-blocker.ts (21 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepPreventionMode {
    AllowSleep,
    PreventDisplaySleep,
    PreventAppSuspension,
}

impl SleepPreventionMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "allow-sleep" => Some(Self::AllowSleep),
            "prevent-display-sleep" => Some(Self::PreventDisplaySleep),
            "prevent-app-suspension" => Some(Self::PreventAppSuspension),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::AllowSleep => "allow-sleep",
            Self::PreventDisplaySleep => "prevent-display-sleep",
            Self::PreventAppSuspension => "prevent-app-suspension",
        }
    }

    pub fn is_active(self) -> bool {
        self != Self::AllowSleep
    }
}

/// power-save-blocker.ts: the mode + blocker id pair. The Rust host owns the
/// actual `SetThreadExecutionState` call (`system::apply_prevent_sleep`); this
/// state machine decides when a blocker is started and stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerSaveBlocker {
    pub mode: SleepPreventionMode,
    pub blocker_id: Option<u64>,
    next_id: u64,
}

pub fn get_power_save_blocker_mode(blocker: &PowerSaveBlocker) -> SleepPreventionMode {
    blocker.get_mode()
}

pub fn is_power_save_blocker_enabled(blocker: &PowerSaveBlocker) -> bool {
    blocker.is_enabled()
}

pub fn set_power_save_blocker_mode(
    blocker: &mut PowerSaveBlocker,
    next: SleepPreventionMode,
) -> Option<u64> {
    blocker.set_mode(next)
}

impl PowerSaveBlocker {
    pub fn new() -> Self {
        Self { mode: SleepPreventionMode::AllowSleep, blocker_id: None, next_id: 1 }
    }

    /// power-save-blocker.ts: setPowerSaveBlockerMode — a repeated mode is a
    /// no-op; switching to `allow-sleep` stops the blocker.
    pub fn set_mode(&mut self, next: SleepPreventionMode) -> Option<u64> {
        if self.mode == next {
            return self.blocker_id;
        }
        let next_id = if next.is_active() {
            let id = self.next_id;
            self.next_id += 1;
            Some(id)
        } else {
            None
        };
        let stopped = self.blocker_id;
        self.blocker_id = next_id;
        self.mode = next;
        stopped.or(next_id)
    }

    pub fn get_mode(&self) -> SleepPreventionMode {
        self.mode
    }

    pub fn is_enabled(&self) -> bool {
        self.blocker_id.is_some()
    }
}

impl Default for PowerSaveBlocker {
    fn default() -> Self {
        Self::new()
    }
}

pub fn power_save_blocker_self_checks() -> Result<(), String> {
    let mut blocker = PowerSaveBlocker::new();
    if blocker.get_mode() != SleepPreventionMode::AllowSleep || blocker.is_enabled() {
        return Err("initial".into());
    }
    if blocker.set_mode(SleepPreventionMode::AllowSleep).is_some() {
        return Err("no-op must not start".into());
    }
    let first = blocker.set_mode(SleepPreventionMode::PreventDisplaySleep);
    if first.is_none() || !blocker.is_enabled() || blocker.get_mode() != SleepPreventionMode::PreventDisplaySleep {
        return Err("start".into());
    }
    let stopped = blocker.set_mode(SleepPreventionMode::PreventAppSuspension);
    if stopped != first || blocker.blocker_id == first {
        return Err("switch".into());
    }
    let second = blocker.blocker_id;
    let stopped = blocker.set_mode(SleepPreventionMode::AllowSleep);
    if stopped != second {
        return Err("stop".into());
    }
    if blocker.is_enabled() || blocker.get_mode() != SleepPreventionMode::AllowSleep {
        return Err("stopped".into());
    }
    for (text, want) in [
        ("allow-sleep", SleepPreventionMode::AllowSleep),
        ("prevent-display-sleep", SleepPreventionMode::PreventDisplaySleep),
        ("prevent-app-suspension", SleepPreventionMode::PreventAppSuspension),
    ] {
        if SleepPreventionMode::parse(text) != Some(want) || want.as_str() != text {
            return Err(format!("parse {text}"));
        }
    }
    if SleepPreventionMode::parse("nope").is_some() {
        return Err("unknown mode".into());
    }
    Ok(())
}

#[path = "power-save-native.rs"]
mod native;

pub fn try_apply_prevent_sleep(mode: &str) -> Result<(), String> {
    let mode = SleepPreventionMode::parse(mode).ok_or_else(|| format!("Unknown sleep prevention mode: {mode}"))?;
    native::set_mode(mode)
}

pub fn apply_prevent_sleep(mode: &str) {
    if let Err(error) = try_apply_prevent_sleep(mode) { crate::diagnostics::log::warn(&format!("[power] {error}")); }
}

pub fn active_power_save_mode() -> SleepPreventionMode { native::active_mode() }

pub fn shutdown_power_save_blocker() -> Result<(), String> { native::shutdown() }
