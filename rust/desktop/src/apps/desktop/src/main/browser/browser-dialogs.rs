//! Ported from apps/desktop/src/main/browser/browser-dialogs.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;




pub fn browser_approval_presentation(detail: &Value, locale: Locale) -> (String, String) {
    let empty_args = Value::Null;
    let args: &Value = if detail.get("protocol").and_then(Value::as_str) == Some("kimi.browser/1.0.0") {
        detail
    } else {
        &empty_args
    };
    let operation = args.get("operation").and_then(Value::as_str).unwrap_or("");
    let mut action = match operation {
        "page.wait_for" => "waitCondition",
        "page.visual.crop" => "crop",
        "page.text.snapshot" => "readText",
        "browser.get_history" => "listHistory",
        "browser.get_downloads" => "listDownloads",
        "browser.get_device_profiles" => "listDevices",
        "tab.set_device_mode" => "setDevice",
        "browser.get_state" => "inspectBrowser",
        "browser.activate_panel" => "showBrowser",
        "browser.create_tab" => "createTab",
        "browser.activate_tab" => "activateTab",
        "browser.switch_tab" => "switchTab",
        "browser.release_tab" => "releaseTab",
        "browser.close_tab" => "closeTab",
        "tab.get_state" => "inspectPage",
        "tab.navigate" => "navigate",
        "tab.search" => "search",
        "tab.go_back" => "back",
        "tab.go_forward" => "forward",
        "tab.reload" => "reload",
        "tab.stop_loading" => "stop",
        "tab.wait_for_load" => "wait",
        "page.visual.snapshot" => "screenshot",
        "page.visual.click" => "click",
        "page.visual.click_if_interactive" => "guardedClick",
        "page.visual.hover" => "hover",
        "page.visual.scroll" => "scroll",
        "page.visual.drag" => "drag",
        "page.visual.type_text" => "type",
        "page.visual.press_key" => "press",
        "page.elements.snapshot" => "elements",
        "page.element.click" => "click",
        "page.element.hover" => "hover",
        "page.element.fill" => "fill",
        "page.element.type_text" => "type",
        "page.element.press_key" => "press",
        "page.element.select_option" => "select",
        "page.element.set_checked" => "check",
        "page.element.scroll_into_view" => "reveal",
        _ => "other",
    };
    if operation == "browser.create_tab" && args.get("query").and_then(Value::as_str).is_some() {
        action = "search";
    }
    if operation == "page.element.set_checked" && args.get("checked") == Some(&Value::Bool(false)) {
        action = "uncheck";
    }
    if operation == "page.visual.click" && args.get("clickCount").and_then(Value::as_i64) == Some(2) {
        action = "doubleClick";
    } else if operation == "page.visual.click" && args.get("button").and_then(Value::as_str) == Some("right") {
        action = "rightClick";
    }
    let target = translate_text(locale, "页面元素");
    let mut detail_text = if operation.starts_with("page.element.") {
        target.clone()
    } else {
        String::new()
    };
    if action == "search" {
        detail_text = args
            .get("query")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
    } else if action == "navigate" || action == "createTab" {
        detail_text = args.get("url").and_then(Value::as_str).unwrap_or("").to_string();
    } else if action == "type" || action == "fill" {
        let entered = browser_text_value(args.get("text"));
        detail_text = if operation.starts_with("page.element.") {
            tr_fmt_named(locale, "“{text}” · {target}", &[("text", entered), ("target", target.clone())])
        } else {
            tr_fmt_named(locale, "“{text}”", &[("text", entered)])
        };
    } else if action == "press" {
        detail_text = args
            .get("keys")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|k| k.as_str().map(|_| browser_text_value(Some(k))))
                    .filter(|s| !s.is_empty() || true)
                    .collect::<Vec<_>>()
                    .join(" + ")
            })
            .unwrap_or_default();
    } else if action == "select" {
        let mut option = browser_text_value(args.get("label"));
        if option.is_empty() {
            option = browser_text_value(args.get("value"));
        }
        if option.is_empty() {
            if let Some(ix) = args.get("index").and_then(Value::as_f64).filter(|n| n.is_finite()) {
                option = tr_fmt_named(locale, "第 {index} 项", &[("index", format!("{}", ix as i64 + 1))]);
            }
        }
        detail_text = if option.is_empty() {
            target.clone()
        } else {
            tr_fmt_named(locale, "{option} · {target}", &[("option", option), ("target", target.clone())])
        };
    } else if operation == "page.visual.click_if_interactive" {
        detail_text = browser_point_of(args, "x", "y");
    } else if operation == "page.visual.click" || operation == "page.visual.hover" {
        detail_text = browser_point_of(args, "x", "y");
    } else if action == "drag" {
        let from = args.get("from").cloned().unwrap_or(Value::Null);
        let to = args.get("to").cloned().unwrap_or(Value::Null);
        let p1 = browser_point_of(&from, "x", "y");
        let p2 = browser_point_of(&to, "x", "y");
        detail_text = [p1, p2].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" → ");
    } else if action == "scroll" {
        let dx = args.get("deltaX").and_then(Value::as_f64).unwrap_or(0.0);
        let dy = args.get("deltaY").and_then(Value::as_f64).unwrap_or(0.0);
        detail_text = if dy.abs() >= dx.abs() {
            translate_text(locale, if dy < 0.0 { "向上" } else { "向下" })
        } else {
            translate_text(locale, if dx < 0.0 { "向左" } else { "向右" })
        };
    }
    (browser_approval_label(action, locale), detail_text)
}

pub fn approval_summary(request: Option<&Value>) -> String {
    let Some(req) = request else { return String::new() };
    let pick = |obj: &Value| -> Option<String> {
        for field in ["command", "path", "title", "message"] {
            if let Some(s) = obj.get(field).and_then(Value::as_str) {
                if !s.trim().is_empty() {
                    return Some(truncate(s, 200));
                }
            }
        }
        None
    };
    if let Some(s) = pick(req) {
        return s;
    }
    if let Some(inner) = req.get("input").or_else(|| req.get("args")) {
        if let Some(s) = pick(inner) {
            return s;
        }
    }
    for field in ["summary", "description", "detail"] {
        if let Some(s) = req.get(field).and_then(Value::as_str) {
            if !s.trim().is_empty() {
                return truncate(s, 200);
            }
        }
    }
    String::new()
}
