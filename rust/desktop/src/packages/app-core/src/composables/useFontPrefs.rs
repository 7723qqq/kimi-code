//! Font preference cache and helpers (packages/app-core/src/composables/useFontPrefs.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub struct FontPrefCache {
    pub code: String,
    pub ui: Vec<String>,
    pub transcript: String,
    pub term: String,
    pub term_size: f32,
}


pub fn effective_font_families_from(fonts: &Value, target: &str) -> Vec<String> {
    pub fn resolve(t: &str, v: &Value) -> Vec<String> {
        match v.get("mode").and_then(Value::as_str).unwrap_or("") {
            "kimi" => match t {
                "code" | "terminal" => vec!["JetBrains Mono Variable".to_string()],
                _ => vec![
                    "Schibsted Grotesk Variable".to_string(),
                    "Noto Sans SC Variable".to_string(),
                ],
            },
            "custom" => v
                .get("families")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }
    let own = fonts.get(target).cloned().unwrap_or(Value::Null);
    let follows = match target {
        "transcript" => Some("ui"),
        "terminal" => Some("code"),
        _ => None,
    };
    if let Some(src) = follows {
        if own.get("mode").and_then(Value::as_str) == Some("same") {
            let src_val = fonts.get(src).cloned().unwrap_or(Value::Null);
            return resolve(src, &src_val);
        }
    }
    resolve(target, &own)
}

pub fn refresh_font_cache_from(prefs: &Value) {
    let fonts = prefs.get("fonts").cloned().unwrap_or_else(|| json!({}));
    let code_fams = effective_font_families_from(&fonts, "code");
    let ui_fams = effective_font_families_from(&fonts, "ui");
    let tr_fams = effective_font_families_from(&fonts, "transcript");
    let term_fams = effective_font_families_from(&fonts, "terminal");
    let term_size = fonts
        .get("terminal")
        .and_then(|v| v.get("size"))
        .and_then(Value::as_f64)
        .map(|s| (s.round() as f32).clamp(9.0, 32.0))
        .unwrap_or(13.0);
    if let Ok(mut g) = font_pref_cache().lock() {
        g.code = code_fams
            .first()
            .cloned()
            .unwrap_or_else(|| "Consolas".to_string());
        g.ui = if ui_fams.is_empty() {
            vec!["Segoe UI Variable Text".to_string()]
        } else {
            ui_fams
        };
        g.transcript = tr_fams.first().cloned().unwrap_or_default();
        g.term = term_fams
            .first()
            .cloned()
            .or_else(|| code_fams.first().cloned())
            .unwrap_or_else(|| "Consolas".to_string());
        g.term_size = term_size;
    }
}


pub fn terminal_font_name() -> String {
    font_pref_cache()
        .lock()
        .map(|g| {
            if g.term.is_empty() {
                g.code.clone()
            } else {
                g.term.clone()
            }
        })
        .unwrap_or_else(|_| "Consolas".to_string())
}

pub fn terminal_font_size() -> f32 {
    font_pref_cache()
        .lock()
        .map(|g| g.term_size)
        .unwrap_or(13.0)
}

pub fn ui_font_name() -> String {
    font_pref_cache()
        .lock()
        .map(|g| {
            g.ui
                .first()
                .cloned()
                .unwrap_or_else(|| "Segoe UI Variable Text".to_string())
        })
        .unwrap_or_else(|_| "Segoe UI Variable Text".to_string())
}

pub fn transcript_font_name() -> Option<String> {
    let lock = font_pref_cache().lock().ok()?;
    if lock.transcript.is_empty() {
        None
    } else {
        Some(lock.transcript.clone())
    }
}

pub fn host_target_normalize(target: &str) -> String {
    // TS draftDefinition: /^[^\s:/]+:\d+$/ → ssh:// 前缀
    let valid = {
        let mut parts = target.splitn(2, ':');
        let first = parts.next().unwrap_or("");
        let port = parts.next();
        !first.is_empty()
            && !first.chars().any(|c| c.is_whitespace() || c == '/' || c == ':')
            && port
                .map(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
                .unwrap_or(false)
            && target.matches(':').count() == 1
    };
    if valid {
        format!("ssh://{target}")
    } else {
        target.to_string()
    }
}

pub fn font_pref_cache() -> &'static std::sync::Mutex<FontPrefCache> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<FontPrefCache>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        std::sync::Mutex::new(FontPrefCache {
            code: "Consolas".to_string(),
            ui: vec!["Segoe UI Variable Text".to_string()],
            transcript: String::new(),
            term: String::new(),
            term_size: 13.0,
        })
    })
}

pub fn code_font_name() -> String {
    font_pref_cache()
        .lock()
        .map(|g| g.code.clone())
        .unwrap_or_else(|_| "Consolas".to_string())
}
