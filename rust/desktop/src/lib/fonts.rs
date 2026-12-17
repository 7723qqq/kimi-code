// Font preference cache (apps/desktop/src/renderer/composables/useFontMetadata.ts).

struct FontPrefCache {
    code: String,
    ui: Vec<String>,
    transcript: String,
    term: String,
    term_size: f32,
}

fn font_pref_cache() -> &'static std::sync::Mutex<FontPrefCache> {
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

fn effective_font_families_from(fonts: &Value, target: &str) -> Vec<String> {
    fn resolve(t: &str, v: &Value) -> Vec<String> {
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

fn refresh_font_cache_from(prefs: &Value) {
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

fn code_font_name() -> String {
    font_pref_cache()
        .lock()
        .map(|g| g.code.clone())
        .unwrap_or_else(|_| "Consolas".to_string())
}

fn terminal_font_name() -> String {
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

fn terminal_font_size() -> f32 {
    font_pref_cache()
        .lock()
        .map(|g| g.term_size)
        .unwrap_or(13.0)
}

fn ui_font_name() -> String {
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

fn transcript_font_name() -> Option<String> {
    let lock = font_pref_cache().lock().ok()?;
    if lock.transcript.is_empty() {
        None
    } else {
        Some(lock.transcript.clone())
    }
}
struct FontPrefCache {
    code: String,
    ui: Vec<String>,
    transcript: String,
    term: String,
    term_size: f32,
}

fn font_pref_cache() -> &'static std::sync::Mutex<FontPrefCache> {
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

fn effective_font_families_from(fonts: &Value, target: &str) -> Vec<String> {
    fn resolve(t: &str, v: &Value) -> Vec<String> {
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

fn refresh_font_cache_from(prefs: &Value) {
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

fn code_font_name() -> String {
    font_pref_cache()
        .lock()
        .map(|g| g.code.clone())
        .unwrap_or_else(|_| "Consolas".to_string())
}

fn terminal_font_name() -> String {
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

fn terminal_font_size() -> f32 {
    font_pref_cache()
        .lock()
        .map(|g| g.term_size)
        .unwrap_or(13.0)
}

fn ui_font_name() -> String {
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

fn transcript_font_name() -> Option<String> {
    let lock = font_pref_cache().lock().ok()?;
    if lock.transcript.is_empty() {
        None
    } else {
        Some(lock.transcript.clone())
    }
}
