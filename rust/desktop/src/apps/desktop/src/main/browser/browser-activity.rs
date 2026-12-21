//! Ported from apps/desktop/src/main/browser/browser-activity.ts (55 lines).
//! Activity kinds from apps/desktop/src/shared/browser-control.ts:13-17.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrowserControlActivityKind {
    Reading,
    Inspecting,
    Capturing,
    Clicking,
    Hovering,
    Typing,
    Pressing,
    Selecting,
    Checking,
    Scrolling,
    Dragging,
    Navigating,
    Waiting,
    Answering,
}

impl BrowserControlActivityKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reading => "reading",
            Self::Inspecting => "inspecting",
            Self::Capturing => "capturing",
            Self::Clicking => "clicking",
            Self::Hovering => "hovering",
            Self::Typing => "typing",
            Self::Pressing => "pressing",
            Self::Selecting => "selecting",
            Self::Checking => "checking",
            Self::Scrolling => "scrolling",
            Self::Dragging => "dragging",
            Self::Navigating => "navigating",
            Self::Waiting => "waiting",
            Self::Answering => "answering",
        }
    }

    /// shared/browser-control.ts: BROWSER_CONTROL_ACTIVITIES order.
    pub fn all() -> [Self; 14] {
        [
            Self::Reading,
            Self::Inspecting,
            Self::Capturing,
            Self::Clicking,
            Self::Hovering,
            Self::Typing,
            Self::Pressing,
            Self::Selecting,
            Self::Checking,
            Self::Scrolling,
            Self::Dragging,
            Self::Navigating,
            Self::Waiting,
            Self::Answering,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserActivity {
    pub activity: BrowserControlActivityKind,
    pub scan: bool,
}

use BrowserControlActivityKind as K;

/// browser-activity.ts: activities table (29 operations).
fn activity_of(operation: &str) -> Option<BrowserControlActivityKind> {
    Some(match operation {
        "browser.create_tab" | "tab.navigate" | "tab.search" | "tab.go_back" | "tab.go_forward"
        | "tab.reload" => K::Navigating,
        "tab.wait_for_load" | "page.wait_for" => K::Waiting,
        "page.text.snapshot" => K::Reading,
        "page.elements.snapshot" => K::Inspecting,
        "page.visual.snapshot" | "page.visual.crop" => K::Capturing,
        "page.visual.click" | "page.visual.click_if_interactive" | "page.element.click" => K::Clicking,
        "page.visual.hover" | "page.element.hover" => K::Hovering,
        "page.visual.scroll" | "page.element.scroll_into_view" => K::Scrolling,
        "page.visual.drag" | "page.visual.drag_path" => K::Dragging,
        "page.visual.type_text" | "page.element.fill" | "page.element.type_text" => K::Typing,
        "page.visual.press_key" | "page.element.press_key" => K::Pressing,
        "page.element.select_option" => K::Selecting,
        "page.element.set_checked" => K::Checking,
        "page.dialog.get" | "page.dialog.respond" => K::Answering,
        _ => return None,
    })
}

/// browser-activity.ts: browserActivityFor
pub fn browser_activity_for(operation: &str) -> Option<BrowserActivity> {
    let activity = activity_of(operation)?;
    Some(BrowserActivity {
        activity,
        scan: activity == K::Reading || activity == K::Inspecting,
    })
}

/// browser-activity.ts: passiveActivities
fn is_passive(activity: BrowserControlActivityKind) -> bool {
    matches!(activity, K::Waiting | K::Reading | K::Inspecting | K::Capturing)
}

/// browser-activity.ts: browserOperationActs
pub fn browser_operation_acts(operation: &str) -> bool {
    if matches!(operation, "tab.set_device_mode" | "tab.stop_loading" | "browser.close_tab") {
        return true;
    }
    match activity_of(operation) {
        Some(activity) => !is_passive(activity) && operation != "page.dialog.get",
        None => false,
    }
}

pub fn activity_self_checks() -> Result<(), String> {
    if BrowserControlActivityKind::all().len() != 14 {
        return Err("activity kind count".into());
    }
    let cases: &[(&str, BrowserControlActivityKind, bool)] = &[
        ("browser.create_tab", K::Navigating, false),
        ("tab.navigate", K::Navigating, false),
        ("tab.search", K::Navigating, false),
        ("tab.go_back", K::Navigating, false),
        ("tab.go_forward", K::Navigating, false),
        ("tab.reload", K::Navigating, false),
        ("tab.wait_for_load", K::Waiting, false),
        ("page.wait_for", K::Waiting, false),
        ("page.text.snapshot", K::Reading, true),
        ("page.elements.snapshot", K::Inspecting, true),
        ("page.visual.snapshot", K::Capturing, false),
        ("page.visual.crop", K::Capturing, false),
        ("page.visual.click", K::Clicking, false),
        ("page.visual.click_if_interactive", K::Clicking, false),
        ("page.visual.hover", K::Hovering, false),
        ("page.visual.scroll", K::Scrolling, false),
        ("page.visual.drag", K::Dragging, false),
        ("page.visual.drag_path", K::Dragging, false),
        ("page.visual.type_text", K::Typing, false),
        ("page.visual.press_key", K::Pressing, false),
        ("page.element.click", K::Clicking, false),
        ("page.element.hover", K::Hovering, false),
        ("page.element.fill", K::Typing, false),
        ("page.element.type_text", K::Typing, false),
        ("page.element.press_key", K::Pressing, false),
        ("page.element.select_option", K::Selecting, false),
        ("page.element.set_checked", K::Checking, false),
        ("page.element.scroll_into_view", K::Scrolling, false),
        ("page.dialog.get", K::Answering, false),
        ("page.dialog.respond", K::Answering, false),
    ];
    for (operation, kind, scan) in cases {
        let got = browser_activity_for(operation)
            .ok_or_else(|| format!("missing activity: {operation}"))?;
        if got.activity != *kind || got.scan != *scan {
            return Err(format!("activity {operation}: {got:?}"));
        }
    }
    if browser_activity_for("tab.set_device_mode").is_some() {
        return Err("unknown operation must be undefined".into());
    }
    if !browser_operation_acts("tab.set_device_mode")
        || !browser_operation_acts("tab.stop_loading")
        || !browser_operation_acts("browser.close_tab")
    {
        return Err("silent actions must act".into());
    }
    if browser_operation_acts("page.dialog.get") {
        return Err("page.dialog.get must not act".into());
    }
    if !browser_operation_acts("page.visual.click") || browser_operation_acts("page.text.snapshot") {
        return Err("acts classification".into());
    }
    if browser_operation_acts("tab.set_device_mode") != true {
        return Err("silent".into());
    }
    Ok(())
}
