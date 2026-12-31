//! Ported from apps/desktop/src/main/window/white-screen-watchdog.ts (224 lines).
//! The timer wiring stays in the window host; the incident naming, stack
//! grouping and sample retention are ported here.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const STARTUP_STALL_MS: u64 = 10_000;
pub const MOUNT_STALL_MS: u64 = 10_000;
pub const BOOT_STALL_MS: u64 = 60_000;
pub const RENDERER_GONE_GRACE_MS: u64 = 5_000;
pub const STACK_SAMPLE_INTERVAL_MS: u64 = 1_000;
pub const MAX_STACK_SAMPLES: usize = 8;
pub const STACK_TIMEOUT_MS: u64 = 2_000;
pub const MAX_STACK_CHARS: usize = 4_000;
pub const MAX_INCIDENTS_PER_KIND: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SuspectKind {
    StartupStalled,
    NotMounted,
    BootStalled,
    Unresponsive,
    RendererGone,
}

impl SuspectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StartupStalled => "startup_stalled",
            Self::NotMounted => "not_mounted",
            Self::BootStalled => "boot_stalled",
            Self::Unresponsive => "unresponsive",
            Self::RendererGone => "renderer_gone",
        }
    }

    /// white-screen-watchdog.ts: INCIDENT_NAMES
    pub fn incident_name(self) -> &'static str {
        match self {
            Self::StartupStalled => "startup-stalled",
            Self::NotMounted => "not-mounted",
            Self::BootStalled => "boot-stalled",
            Self::Unresponsive => "unresponsive",
            Self::RendererGone => "renderer-gone",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackGroup {
    pub stack: String,
    pub count: usize,
}

/// white-screen-watchdog.ts: groupStacks — count identical samples, then sort
/// by descending count.
fn delay(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn later(ms: u64, f: impl FnOnce()) {
    let _ = delay(ms);
    f();
}

pub fn attach_white_screen_watchdog(
    incident_counts: &mut std::collections::HashMap<SuspectKind, usize>,
    kind: SuspectKind,
) -> bool {
    incident_allowed(incident_counts, kind)
}

pub fn group_stacks(samples: &[String]) -> Vec<StackGroup> {
    let mut counts: Vec<StackGroup> = Vec::new();
    for sample in samples {
        match counts.iter_mut().find(|group| &group.stack == sample) {
            Some(group) => group.count += 1,
            None => counts.push(StackGroup { stack: sample.clone(), count: 1 }),
        }
    }
    counts.sort_by(|a, b| b.count.cmp(&a.count));
    counts
}

/// white-screen-watchdog.ts: the sample ring — at most MAX_STACK_SAMPLES, each
/// truncated to MAX_STACK_CHARS.
pub fn push_stack_sample(samples: &mut Vec<String>, sample: &str) {
    let mut u16_len = 0usize;
    let mut end = sample.len();
    for (idx, ch) in sample.char_indices() {
        let units = ch.len_utf16();
        if u16_len + units > MAX_STACK_CHARS {
            end = idx;
            break;
        }
        u16_len += units;
    }
    samples.push(sample[..end].to_string());
    while samples.len() > MAX_STACK_SAMPLES {
        samples.remove(0);
    }
}

/// white-screen-watchdog.ts: MAX_INCIDENTS_PER_KIND — a per-kind incident cap.
pub fn incident_allowed(incident_counts: &mut std::collections::HashMap<SuspectKind, usize>, kind: SuspectKind) -> bool {
    let count = incident_counts.entry(kind).or_insert(0);
    if *count >= MAX_INCIDENTS_PER_KIND {
        return false;
    }
    *count += 1;
    true
}

pub fn white_screen_watchdog_self_checks() -> Result<(), String> {
    if SuspectKind::StartupStalled.incident_name() != "startup-stalled"
        || SuspectKind::NotMounted.incident_name() != "not-mounted"
        || SuspectKind::BootStalled.incident_name() != "boot-stalled"
        || SuspectKind::Unresponsive.incident_name() != "unresponsive"
        || SuspectKind::RendererGone.incident_name() != "renderer-gone"
    {
        return Err("incident names".into());
    }
    let groups = group_stacks(&["a".into(), "b".into(), "a".into(), "c".into(), "a".into()]);
    if groups.len() != 3 || groups[0].stack != "a" || groups[0].count != 3 {
        return Err(format!("groups: {groups:?}"));
    }
    if group_stacks(&[]).len() != 0 {
        return Err("empty".into());
    }
    let mut samples = Vec::new();
    for i in 0..12 {
        push_stack_sample(&mut samples, &format!("s{i}"));
    }
    if samples.len() != MAX_STACK_SAMPLES || samples[0] != "s4" {
        return Err(format!("ring: {samples:?}"));
    }
    push_stack_sample(&mut samples, &"x".repeat(MAX_STACK_CHARS + 10));
    if samples.last().map(|s| s.chars().count()) != Some(MAX_STACK_CHARS) {
        return Err("truncation".into());
    }
    let mut counts = std::collections::HashMap::new();
    if !incident_allowed(&mut counts, SuspectKind::NotMounted) || !incident_allowed(&mut counts, SuspectKind::NotMounted) {
        return Err("first two allowed".into());
    }
    if incident_allowed(&mut counts, SuspectKind::NotMounted) {
        return Err("third blocked".into());
    }
    if !incident_allowed(&mut counts, SuspectKind::Unresponsive) {
        return Err("per kind".into());
    }
    if STARTUP_STALL_MS != 10_000 || MOUNT_STALL_MS != 10_000 || BOOT_STALL_MS != 60_000 || RENDERER_GONE_GRACE_MS != 5_000 {
        return Err("timeouts".into());
    }
    Ok(())
}
