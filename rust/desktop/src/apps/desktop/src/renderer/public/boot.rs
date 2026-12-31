//! Port of `apps/desktop/src/renderer/public/boot.js` (89 lines).
#![allow(dead_code, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

use serde_json::Value;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/public/boot.js";
pub const TS_LINES: usize = 89;

const GENERIC_FAMILIES: &[&str] = &[
    "serif",
    "sans-serif",
    "monospace",
    "cursive",
    "fantasy",
    "ui-serif",
    "ui-rounded",
    "emoji",
    "math",
    "fangsong",
];

const KEYWORD_FAMILIES: &[&str] = &[
    "-apple-system",
    "blinkmacsystemfont",
    "system-ui",
    "ui-sans-serif",
    "ui-monospace",
];

const TARGET_VARS: &[(&str, &str, &str)] = &[
    ("ui", "--user-font-ui", "--base-font"),
    ("transcript", "--user-font-transcript", "--user-transcript-size"),
    ("code", "--user-font-mono", "--user-code-size"),
    ("terminal", "--user-font-terminal", "--user-terminal-size"),
];

fn kimi_default_families(target: &str) -> &'static [&'static str] {
    match target {
        "ui" | "transcript" => &["Schibsted Grotesk Variable", "Noto Sans SC Variable"],
        "code" | "terminal" => &["JetBrains Mono Variable"],
        _ => &[],
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootPreferences {
    pub color_scheme: Option<String>,
    pub font_scale: String,
    pub css_vars: BTreeMap<String, String>,
}

pub fn resolve_color_scheme(raw: Option<&str>) -> Option<String> {
    match raw {
        Some("light") | Some("dark") | Some("system") => raw.map(str::to_string),
        _ => None,
    }
}

pub fn resolve_font_scale(raw_scale: Option<&str>, legacy_ui_font_size: Option<&str>) -> String {
    let normalized = match raw_scale {
        Some("xxlarge") => Some("xlarge"),
        other => other,
    };
    if let Some(fs) = normalized {
        if matches!(fs, "small" | "medium" | "large" | "xlarge") {
            return fs.to_string();
        }
    }
    if let Some(legacy) = legacy_ui_font_size {
        if let Ok(px) = legacy.trim().parse::<f64>() {
            if px.is_finite() {
                return if px <= 13.0 {
                    "small"
                } else if px <= 15.0 {
                    "medium"
                } else if px <= 17.0 {
                    "large"
                } else {
                    "xlarge"
                }
                .to_string();
            }
        }
    }
    "medium".to_string()
}

fn family_list(row: Option<&Value>) -> Vec<String> {
    let Some(obj) = row.and_then(Value::as_object) else {
        return Vec::new();
    };
    let raw_items: Vec<&Value> = if let Some(arr) = obj.get("families").and_then(Value::as_array) {
        arr.iter().collect()
    } else if let Some(single) = obj.get("family").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        return normalize_families(&[single]);
    } else {
        return Vec::new();
    };
    let strings: Vec<&str> = raw_items.iter().filter_map(|v| v.as_str()).collect();
    normalize_families(&strings)
}

fn normalize_families(items: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in items {
        let mut fam = raw.replace(['"', '\\'], "").trim().to_string();
        if fam.to_ascii_lowercase() == "-apple-system" {
            fam = "system-ui".to_string();
        }
        let lower = fam.to_ascii_lowercase();
        if GENERIC_FAMILIES.contains(&lower.as_str()) {
            break;
        }
        if !fam.is_empty() {
            out.push(fam);
        }
    }
    out
}

fn target_mode(target: &str, row: Option<&Value>) -> &'static str {
    let followable = matches!(target, "transcript" | "terminal");
    let obj = row.and_then(Value::as_object);
    match obj.and_then(|m| m.get("mode")).and_then(Value::as_str) {
        Some("system") => "system",
        Some("kimi") => "kimi",
        Some("custom") => "custom",
        Some("same") => {
            if followable {
                "same"
            } else {
                "system"
            }
        }
        _ => {
            if followable && obj.and_then(|m| m.get("follow")).and_then(Value::as_bool) != Some(false) {
                "same"
            } else if !family_list(row).is_empty() {
                "custom"
            } else {
                "system"
            }
        }
    }
}

fn resolved_families(target: &str, row: Option<&Value>) -> Vec<String> {
    match target_mode(target, row) {
        "kimi" => kimi_default_families(target).iter().map(|s| (*s).to_string()).collect(),
        "custom" => family_list(row),
        _ => Vec::new(),
    }
}

pub fn resolve_boot_fonts(fonts_json: Option<&str>) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    let Some(raw) = fonts_json.filter(|s| !s.is_empty()) else {
        return vars;
    };
    let Ok(prefs) = serde_json::from_str::<Value>(raw) else {
        return vars;
    };
    let Some(map) = prefs.as_object() else {
        return vars;
    };
    for &(target, family_var, size_var) in TARGET_VARS {
        let p = map.get(target);
        let src = match target {
            "transcript" => Some("ui"),
            "terminal" => Some("code"),
            _ => None,
        };
        let same = src.is_some() && target_mode(target, p) == "same";
        let q = if same {
            src.and_then(|s| map.get(s))
        } else {
            p
        };
        let fams = resolved_families(if same { src.unwrap() } else { target }, q);
        if !fams.is_empty() {
            let formatted: Vec<String> = fams
                .into_iter()
                .map(|name| {
                    let lower = name.to_ascii_lowercase();
                    if lower == "ui-monospace" {
                        "ui-monospace, \"SF Mono\", SFMono-Regular, Menlo, \"Cascadia Mono\", Consolas".to_string()
                    } else if KEYWORD_FAMILIES.contains(&lower.as_str()) {
                        name
                    } else {
                        format!("\"{name}\"")
                    }
                })
                .collect();
            vars.insert(family_var.to_string(), formatted.join(", "));
        }
        if target == "terminal" {
            if let Some(size) = p
                .and_then(Value::as_object)
                .and_then(|m| m.get("size"))
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
            {
                let formatted = if size.fract() == 0.0 {
                    format!("{}px", size as i64)
                } else {
                    format!("{size}px")
                };
                vars.insert(size_var.to_string(), formatted);
            }
        }
    }
    vars
}

pub fn compute_boot_preferences(
    color_scheme: Option<&str>,
    font_scale: Option<&str>,
    legacy_ui_font_size: Option<&str>,
    fonts_json: Option<&str>,
) -> BootPreferences {
    BootPreferences {
        color_scheme: resolve_color_scheme(color_scheme),
        font_scale: resolve_font_scale(font_scale, legacy_ui_font_size),
        css_vars: resolve_boot_fonts(fonts_json),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn mirrors_boot_js_color_scheme_scale_and_font_vars() {
        assert_eq!(resolve_color_scheme(Some("dark")).as_deref(), Some("dark"));
        assert_eq!(resolve_color_scheme(Some("bogus")), None);

        assert_eq!(resolve_font_scale(Some("xxlarge"), None), "xlarge");
        assert_eq!(resolve_font_scale(None, Some("13")), "small");
        assert_eq!(resolve_font_scale(None, Some("15")), "medium");
        assert_eq!(resolve_font_scale(None, Some("17")), "large");
        assert_eq!(resolve_font_scale(None, Some("20")), "xlarge");
        assert_eq!(resolve_font_scale(None, Some("bad")), "medium");

        let fonts = r#"{
            "ui": { "mode": "custom", "families": ["-apple-system", "Inter", "sans-serif", "Ignored"] },
            "transcript": { "mode": "same" },
            "code": { "mode": "kimi" },
            "terminal": { "follow": true, "size": 14 }
        }"#;
        let prefs = compute_boot_preferences(Some("light"), Some("large"), None, Some(fonts));
        assert_eq!(prefs.color_scheme.as_deref(), Some("light"));
        assert_eq!(prefs.font_scale, "large");
        assert_eq!(
            prefs.css_vars.get("--user-font-ui").map(String::as_str),
            Some("system-ui, \"Inter\"")
        );
        assert_eq!(
            prefs.css_vars.get("--user-font-transcript").map(String::as_str),
            Some("system-ui, \"Inter\"")
        );
        assert_eq!(
            prefs.css_vars.get("--user-font-mono").map(String::as_str),
            Some("\"JetBrains Mono Variable\"")
        );
        assert_eq!(
            prefs.css_vars.get("--user-font-terminal").map(String::as_str),
            Some("\"JetBrains Mono Variable\"")
        );
        assert_eq!(
            prefs.css_vars.get("--user-terminal-size").map(String::as_str),
            Some("14px")
        );
    }
}
