//! Diagnostics main-process modules
//! (apps/desktop/src/main/diagnostics/*.ts).
//!
//! `track.ts
//! (`track_desktop_event`, the 200-event pending queue and the replay-on-impl
//! install); the runtime locale slot lives here.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]



pub mod incidents;
#[path = "log-retention.rs"]
pub mod log_retention;
#[path = "renderer-log.rs"]
pub mod renderer_log;
#[path = "startup-milestones.rs"]
pub mod startup_milestones;
#[path = "telemetry-events.rs"]
pub mod telemetry_events;
pub mod trace;
pub mod track;

pub use incidents::*;
pub use log_retention::*;
pub use renderer_log::*;
pub use startup_milestones::*;
pub use telemetry_events::*;
pub use trace::*;
pub use track::*;

use crate::prelude::*;
use std::sync::Mutex;

fn locale_slot() -> &'static Mutex<Option<String>> {
    static LOCALE: std::sync::OnceLock<Mutex<Option<String>>> = std::sync::OnceLock::new();
    LOCALE.get_or_init(|| Mutex::new(None))
}

/// track.ts: setRuntimeLocale
pub fn set_runtime_locale(next: Option<String>) {
    *locale_slot().lock().unwrap() = next;
}

/// track.ts: getRuntimeLocale
pub fn get_runtime_locale() -> Option<String> {
    locale_slot().lock().unwrap().clone()
}

pub fn diagnostics_locale_self_checks() -> Result<(), String> {
    set_runtime_locale(Some("zh".into()));
    if get_runtime_locale().as_deref() != Some("zh") {
        return Err("locale set".into());
    }
    set_runtime_locale(None);
    if get_runtime_locale().is_some() {
        return Err("locale clear".into());
    }
    Ok(())
}

#[path = "diagnostics-export.rs"]
pub mod diagnostics_export;
pub use diagnostics_export::*;

#[path = "system-metrics.rs"]
pub mod system_metrics;
pub use system_metrics::*;
pub mod collector;
#[path = "crash-reporter.rs"]
pub mod crash_reporter;
pub mod log;
pub mod telemetry;
#[path = "native-diagnostics.rs"]
pub mod native_diagnostics;
