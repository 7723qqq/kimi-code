//! Ported from apps/desktop/src/main/diagnostics/startup-milestones.ts (37 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::sync::Mutex;

const BOOT_STAGES: [&str; 5] = ["auth", "server", "config", "sessions", "session"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RendererMilestone {
    UiMounted,
    UiReady,
    BootStage { stage: String },
}

/// startup-milestones.ts: asRendererMilestone
pub fn as_renderer_milestone(value: &Value) -> Option<RendererMilestone> {
    let obj = value.as_object()?;
    let milestone = obj.get("milestone")?.as_str()?;
    match milestone {
        "ui-mounted" => Some(RendererMilestone::UiMounted),
        "ui-ready" => Some(RendererMilestone::UiReady),
        "boot-stage" => {
            let stage = obj.get("stage")?.as_str()?;
            if BOOT_STAGES.contains(&stage) {
                Some(RendererMilestone::BootStage { stage: stage.to_string() })
            } else {
                None
            }
        }
        _ => None,
    }
}

fn reported_phases() -> &'static Mutex<Vec<&'static str>> {
    static PHASES: std::sync::OnceLock<Mutex<Vec<&'static str>>> = std::sync::OnceLock::new();
    PHASES.get_or_init(|| Mutex::new(Vec::new()))
}

/// startup-milestones.ts: recordRendererMilestone — `on_log` receives the
/// startup timeline label, `on_track` the one-shot startup_timing event.
pub fn record_renderer_milestone(
    value: &Value,
    mut on_log: impl FnMut(&str),
    mut on_track: impl FnMut(&str, i64),
    uptime_ms: i64,
) -> Option<RendererMilestone> {
    let parsed = as_renderer_milestone(value)?;
    match &parsed {
        RendererMilestone::BootStage { stage } => {
            on_log(&format!("boot-{stage}"));
        }
        RendererMilestone::UiMounted | RendererMilestone::UiReady => {
            let phase = if parsed == RendererMilestone::UiMounted { "ui_mounted" } else { "ui_ready" };
            on_log(if phase == "ui_mounted" { "ui-mounted" } else { "ui-ready" });
            let mut phases = reported_phases().lock().unwrap();
            if !phases.contains(&phase) {
                phases.push(phase);
                drop(phases);
                on_track(phase, uptime_ms);
            }
        }
    }
    Some(parsed)
}

pub fn startup_milestones_self_checks() -> Result<(), String> {
    if as_renderer_milestone(&json!({"milestone":"ui-mounted"})) != Some(RendererMilestone::UiMounted) {
        return Err("ui-mounted".into());
    }
    if as_renderer_milestone(&json!({"milestone":"ui-ready"})) != Some(RendererMilestone::UiReady) {
        return Err("ui-ready".into());
    }
    if as_renderer_milestone(&json!({"milestone":"boot-stage","stage":"auth"}))
        != Some(RendererMilestone::BootStage { stage: "auth".into() })
    {
        return Err("boot-stage auth".into());
    }
    for bad in [
        json!(null),
        json!([]),
        json!({}),
        json!({"milestone":"nope"}),
        json!({"milestone":"boot-stage"}),
        json!({"milestone":"boot-stage","stage":"other"}),
    ] {
        if as_renderer_milestone(&bad).is_some() {
            return Err(format!("should reject {bad}"));
        }
    }
    let mut logs = Vec::new();
    let mut tracks = Vec::new();
    for _ in 0..2 {
        record_renderer_milestone(
            &json!({"milestone":"ui-mounted"}),
            |line| logs.push(line.to_string()),
            |phase, _ms| tracks.push(phase.to_string()),
            1234,
        );
    }
    if logs.len() != 2 || tracks != vec!["ui_mounted".to_string()] {
        return Err(format!("dedupe: logs={logs:?} tracks={tracks:?}"));
    }
    let mut logs = Vec::new();
    record_renderer_milestone(
        &json!({"milestone":"boot-stage","stage":"server"}),
        |line| logs.push(line.to_string()),
        |_, _| {},
        0,
    );
    if logs != vec!["boot-server".to_string()] {
        return Err("boot log label".into());
    }
    Ok(())
}
