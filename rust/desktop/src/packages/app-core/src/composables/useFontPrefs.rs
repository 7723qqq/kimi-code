//! Port of `packages/app-core/src/composables/useFontPrefs.ts` plus desktop
//! font preference cache helpers.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Map;

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-core/src/composables/useFontPrefs.ts";
pub const TS_LINES: usize = 218;

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("FontTarget", "type"),
    ("FontMode", "type"),
    ("FontPrefs", "interface"),
    ("FontPrefsMap", "type"),
    ("FONT_TARGETS", "const"),
    ("FONT_FOLLOWS", "const"),
    ("FONT_SIZE_MIN", "const"),
    ("FONT_SIZE_MAX", "const"),
    ("FONT_FAMILIES_MAX", "const"),
    ("DEFAULT_FONT_MODE", "const"),
    ("fontModes", "function"),
    ("kimiCodeFontFamilies", "function"),
    ("systemFontKeyword", "function"),
    ("isGenericFontFamily", "function"),
    ("sanitizeFontPrefs", "function"),
    ("effectiveFontPrefs", "function"),
    ("quoteFontFamily", "function"),
    ("fontCssVars", "function"),
    ("useFontPrefs", "function"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontTarget {
    Ui,
    Transcript,
    Code,
    Terminal,
}

impl FontTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            FontTarget::Ui => "ui",
            FontTarget::Transcript => "transcript",
            FontTarget::Code => "code",
            FontTarget::Terminal => "terminal",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "ui" => Some(FontTarget::Ui),
            "transcript" => Some(FontTarget::Transcript),
            "code" => Some(FontTarget::Code),
            "terminal" => Some(FontTarget::Terminal),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontMode {
    Same,
    System,
    Kimi,
    Custom,
}

impl Default for FontMode {
    fn default() -> Self {
        FontMode::Kimi
    }
}

impl FontMode {
    pub fn as_str(self) -> &'static str {
        match self {
            FontMode::Same => "same",
            FontMode::System => "system",
            FontMode::Kimi => "kimi",
            FontMode::Custom => "custom",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "same" => Some(FontMode::Same),
            "system" => Some(FontMode::System),
            "kimi" => Some(FontMode::Kimi),
            "custom" => Some(FontMode::Custom),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontPrefs {
    pub mode: FontMode,
    pub families: Vec<String>,
    pub size: Option<i32>,
}

impl FontPrefs {
    pub fn to_value(&self) -> Value {
        json!({
            "mode": self.mode.as_str(),
            "families": self.families,
            "size": self.size,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontPrefsMap {
    pub ui: FontPrefs,
    pub transcript: FontPrefs,
    pub code: FontPrefs,
    pub terminal: FontPrefs,
}

impl FontPrefsMap {
    pub fn get(&self, target: FontTarget) -> &FontPrefs {
        match target {
            FontTarget::Ui => &self.ui,
            FontTarget::Transcript => &self.transcript,
            FontTarget::Code => &self.code,
            FontTarget::Terminal => &self.terminal,
        }
    }

    pub fn set(&mut self, target: FontTarget, prefs: FontPrefs) {
        match target {
            FontTarget::Ui => self.ui = prefs,
            FontTarget::Transcript => self.transcript = prefs,
            FontTarget::Code => self.code = prefs,
            FontTarget::Terminal => self.terminal = prefs,
        }
    }

    pub fn to_value(&self) -> Value {
        json!({
            "ui": self.ui.to_value(),
            "transcript": self.transcript.to_value(),
            "code": self.code.to_value(),
            "terminal": self.terminal.to_value(),
        })
    }
}

impl Default for FontPrefsMap {
    fn default() -> Self {
        Self {
            ui: sanitize_font_prefs(&Value::Null, Some(FontTarget::Ui)),
            transcript: sanitize_font_prefs(&Value::Null, Some(FontTarget::Transcript)),
            code: sanitize_font_prefs(&Value::Null, Some(FontTarget::Code)),
            terminal: sanitize_font_prefs(&Value::Null, Some(FontTarget::Terminal)),
        }
    }
}

pub const FONT_TARGETS: [FontTarget; 4] = [
    FontTarget::Ui,
    FontTarget::Transcript,
    FontTarget::Code,
    FontTarget::Terminal,
];

pub const FONT_SIZE_MIN: i32 = 9;
pub const FONT_SIZE_MAX: i32 = 32;
pub const FONT_FAMILIES_MAX: usize = 16;
pub const DEFAULT_FONT_MODE: FontMode = FontMode::Kimi;
pub const KEY_FONT_PREFS: &str = "kimi-web.fonts";

const SYSTEM_MONO_FAMILIES: &str =
    r#"ui-monospace, "SF Mono", SFMono-Regular, Menlo, "Cascadia Mono", Consolas"#;

const SYSTEM_FONT_KEYWORDS: &[&str] = &[
    "-apple-system",
    "blinkmacsystemfont",
    "system-ui",
    "ui-sans-serif",
    "ui-monospace",
];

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

pub fn font_follows(target: FontTarget) -> Option<FontTarget> {
    match target {
        FontTarget::Transcript => Some(FontTarget::Ui),
        FontTarget::Terminal => Some(FontTarget::Code),
        FontTarget::Ui | FontTarget::Code => None,
    }
}

pub fn font_modes(target: FontTarget) -> Vec<FontMode> {
    if font_follows(target).is_none() {
        vec![FontMode::Kimi, FontMode::System, FontMode::Custom]
    } else {
        vec![
            FontMode::Same,
            FontMode::Kimi,
            FontMode::System,
            FontMode::Custom,
        ]
    }
}

pub fn kimi_code_font_families(target: FontTarget) -> Vec<String> {
    match target {
        FontTarget::Ui | FontTarget::Transcript => vec![
            "Schibsted Grotesk Variable".to_string(),
            "Noto Sans SC Variable".to_string(),
        ],
        FontTarget::Code | FontTarget::Terminal => vec!["JetBrains Mono Variable".to_string()],
    }
}

pub fn system_font_keyword(target: FontTarget) -> &'static str {
    match target {
        FontTarget::Code | FontTarget::Terminal => "ui-monospace",
        FontTarget::Ui | FontTarget::Transcript => "system-ui",
    }
}

pub fn is_generic_font_family(family: &str) -> bool {
    let lower = family.trim().to_lowercase();
    GENERIC_FAMILIES.contains(&lower.as_str())
}

fn sanitize_family(input: &Value) -> String {
    let Some(s) = input.as_str() else {
        return String::new();
    };
    let cleaned: String = s.chars().filter(|&c| c != '"' && c != '\\').collect();
    let trimmed = cleaned.trim();
    let capped: String = trimmed.chars().take(100).collect();
    if capped.to_lowercase() == "-apple-system" {
        "system-ui".to_string()
    } else {
        capped
    }
}

fn sanitize_families(input: Option<&Value>, legacy: Option<&Value>) -> Vec<String> {
    let list: Vec<&Value> = match input.and_then(Value::as_array) {
        Some(arr) => arr.iter().collect(),
        None => match legacy.and_then(Value::as_str) {
            Some(s) if !s.is_empty() => vec![legacy.unwrap()],
            _ => Vec::new(),
        },
    };
    let mut out = Vec::new();
    for item in list {
        let f = sanitize_family(item);
        if is_generic_font_family(&f) {
            break;
        }
        if !f.is_empty() && !out.contains(&f) {
            out.push(f);
        }
        if out.len() >= FONT_FAMILIES_MAX {
            break;
        }
    }
    out
}

fn sanitize_size(input: Option<&Value>) -> Option<i32> {
    let num = input.and_then(Value::as_f64)?;
    if !num.is_finite() {
        return None;
    }
    Some((num.round() as i32).clamp(FONT_SIZE_MIN, FONT_SIZE_MAX))
}

fn sanitize_mode(
    raw: Option<&Map<String, Value>>,
    families: &[String],
    target: Option<FontTarget>,
) -> FontMode {
    let followable = target.map(|t| font_follows(t).is_some()).unwrap_or(true);
    let mode = raw
        .and_then(|m| m.get("mode"))
        .and_then(Value::as_str);
    match mode {
        Some("system") => return FontMode::System,
        Some("kimi") => return FontMode::Kimi,
        Some("custom") => return FontMode::Custom,
        Some("same") => {
            return if followable {
                FontMode::Same
            } else {
                DEFAULT_FONT_MODE
            };
        }
        _ => {}
    }
    if followable && target.is_some() {
        let follow = raw
            .and_then(|m| m.get("follow"))
            .and_then(Value::as_bool);
        if follow != Some(false) {
            return FontMode::Same;
        }
    }
    if families.is_empty() {
        DEFAULT_FONT_MODE
    } else {
        FontMode::Custom
    }
}

pub fn sanitize_font_prefs(input: &Value, target: Option<FontTarget>) -> FontPrefs {
    let raw = input.as_object();
    let families = sanitize_families(
        raw.and_then(|m| m.get("families")),
        raw.and_then(|m| m.get("family")),
    );
    let size = if target.is_none() || target == Some(FontTarget::Terminal) {
        sanitize_size(raw.and_then(|m| m.get("size")))
    } else {
        None
    };
    FontPrefs {
        mode: sanitize_mode(raw, &families, target),
        families,
        size,
    }
}

fn mode_families(target: FontTarget, prefs: &FontPrefs) -> Vec<String> {
    match prefs.mode {
        FontMode::Kimi => kimi_code_font_families(target),
        FontMode::Custom => prefs.families.clone(),
        FontMode::Same | FontMode::System => Vec::new(),
    }
}

pub fn effective_font_prefs(map: &FontPrefsMap, target: FontTarget) -> FontPrefs {
    let own = map.get(target);
    if let Some(source) = font_follows(target) {
        if own.mode == FontMode::Same {
            let from = map.get(source);
            return FontPrefs {
                mode: own.mode,
                families: mode_families(source, from),
                size: own.size,
            };
        }
    }
    FontPrefs {
        mode: own.mode,
        families: mode_families(target, own),
        size: own.size,
    }
}

pub fn quote_font_family(family: &str) -> String {
    let name = family.to_lowercase();
    if name == "ui-monospace" {
        return SYSTEM_MONO_FAMILIES.to_string();
    }
    if SYSTEM_FONT_KEYWORDS.contains(&name.as_str()) || GENERIC_FAMILIES.contains(&name.as_str()) {
        family.to_string()
    } else {
        format!("\"{family}\"")
    }
}

fn target_vars(target: FontTarget) -> (&'static str, &'static str) {
    match target {
        FontTarget::Ui => ("--user-font-ui", "--base-font"),
        FontTarget::Transcript => ("--user-font-transcript", "--user-transcript-size"),
        FontTarget::Code => ("--user-font-mono", "--user-code-size"),
        FontTarget::Terminal => ("--user-font-terminal", "--user-terminal-size"),
    }
}

pub fn font_css_vars(target: FontTarget, prefs: &FontPrefs) -> Vec<(String, String)> {
    let (family_var, size_var) = target_vars(target);
    let family_val = if prefs.families.is_empty() {
        String::new()
    } else {
        prefs
            .families
            .iter()
            .map(|f| quote_font_family(f))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let size_val = if target == FontTarget::Terminal {
        prefs
            .size
            .map(|s| format!("{s}px"))
            .unwrap_or_default()
    } else {
        String::new()
    };
    vec![
        (family_var.to_string(), family_val),
        (size_var.to_string(), size_val),
    ]
}

pub trait FontPrefsStorage: Send + Sync {
    fn get_item(&self, key: &str) -> Option<String>;
    fn set_item(&self, key: &str, value: &str);
}

#[derive(Clone, Default)]
pub struct MemoryFontPrefsStorage {
    inner: Arc<Mutex<Option<String>>>,
}

impl FontPrefsStorage for MemoryFontPrefsStorage {
    fn get_item(&self, key: &str) -> Option<String> {
        if key != KEY_FONT_PREFS {
            return None;
        }
        self.inner.lock().ok().and_then(|g| g.clone())
    }

    fn set_item(&self, key: &str, value: &str) {
        if key != KEY_FONT_PREFS {
            return;
        }
        if let Ok(mut g) = self.inner.lock() {
            *g = Some(value.to_string());
        }
    }
}

pub fn load_font_prefs(storage: &dyn FontPrefsStorage) -> FontPrefsMap {
    let stored: Value = storage
        .get_item(KEY_FONT_PREFS)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or(Value::Null);
    let obj = stored.as_object();
    FontPrefsMap {
        ui: sanitize_font_prefs(
            obj.and_then(|m| m.get("ui")).unwrap_or(&Value::Null),
            Some(FontTarget::Ui),
        ),
        transcript: sanitize_font_prefs(
            obj.and_then(|m| m.get("transcript")).unwrap_or(&Value::Null),
            Some(FontTarget::Transcript),
        ),
        code: sanitize_font_prefs(
            obj.and_then(|m| m.get("code")).unwrap_or(&Value::Null),
            Some(FontTarget::Code),
        ),
        terminal: sanitize_font_prefs(
            obj.and_then(|m| m.get("terminal")).unwrap_or(&Value::Null),
            Some(FontTarget::Terminal),
        ),
    }
}

pub struct FontPrefsController {
    storage: Arc<dyn FontPrefsStorage>,
    prefs: FontPrefsMap,
}

impl FontPrefsController {
    pub fn new(storage: Arc<dyn FontPrefsStorage>) -> Self {
        let prefs = load_font_prefs(storage.as_ref());
        Self { storage, prefs }
    }

    pub fn font_prefs(&self) -> &FontPrefsMap {
        &self.prefs
    }

    pub fn reload_from_storage(&mut self) {
        self.prefs = load_font_prefs(self.storage.as_ref());
    }

    pub fn set_font_pref(&mut self, target: FontTarget, patch: &Value) {
        let mut merged = match self.prefs.get(target).to_value() {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        if let Some(patch_obj) = patch.as_object() {
            for (k, v) in patch_obj {
                merged.insert(k.clone(), v.clone());
            }
        }
        let next = sanitize_font_prefs(&Value::Object(merged), Some(target));
        self.prefs.set(target, next);
        if let Ok(encoded) = serde_json::to_string(&self.prefs.to_value()) {
            self.storage.set_item(KEY_FONT_PREFS, &encoded);
        }
    }
}

pub fn storage_get(storage: &dyn FontPrefsStorage, key: &str) -> Option<String> {
    storage.get_item(key)
}

pub fn storage_set(storage: &dyn FontPrefsStorage, key: &str, value: &str) {
    storage.set_item(key, value);
}

pub fn apply_font_prefs(map: &FontPrefsMap) -> Vec<(String, String)> {
    let mut vars = Vec::new();
    for target in FONT_TARGETS {
        let prefs = effective_font_prefs(map, target);
        vars.extend(font_css_vars(target, &prefs));
    }
    vars
}

pub fn start_dom_sync(started: &mut bool, map: &FontPrefsMap) -> Vec<(String, String)> {
    if *started {
        return Vec::new();
    }
    *started = true;
    apply_font_prefs(map)
}

pub fn use_font_prefs(storage: Arc<dyn FontPrefsStorage>) -> FontPrefsController {
    FontPrefsController::new(storage)
}

// ---------------------------------------------------------------------------
// Desktop font preference cache helpers (preserved for existing GPUI callers)
// ---------------------------------------------------------------------------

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
            g.ui.first()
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
    let valid = {
        let mut parts = target.splitn(2, ':');
        let first = parts.next().unwrap_or("");
        let port = parts.next();
        !first.is_empty()
            && !first
                .chars()
                .any(|c| c.is_whitespace() || c == '/' || c == ':')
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

pub fn font_pref_cache() -> &'static Mutex<FontPrefCache> {
    static CACHE: OnceLock<Mutex<FontPrefCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(FontPrefCache {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn sanitize_and_effective_font_prefs_match_ts() {
        assert_eq!(
            font_modes(FontTarget::Ui),
            vec![FontMode::Kimi, FontMode::System, FontMode::Custom]
        );
        assert_eq!(
            font_modes(FontTarget::Transcript),
            vec![
                FontMode::Same,
                FontMode::Kimi,
                FontMode::System,
                FontMode::Custom
            ]
        );

        let sanitized = sanitize_font_prefs(
            &json!({
                "mode": "same",
                "families": ["-apple-system", "Inter", "serif", "Ignored"],
                "size": 99
            }),
            Some(FontTarget::Ui),
        );
        assert_eq!(sanitized.mode, FontMode::Kimi);
        assert_eq!(
            sanitized.families,
            vec!["system-ui".to_string(), "Inter".to_string()]
        );
        assert_eq!(sanitized.size, None);

        let term = sanitize_font_prefs(
            &json!({ "mode": "custom", "family": "Fira Code", "size": 40.2 }),
            Some(FontTarget::Terminal),
        );
        assert_eq!(term.mode, FontMode::Custom);
        assert_eq!(term.families, vec!["Fira Code".to_string()]);
        assert_eq!(term.size, Some(FONT_SIZE_MAX));

        let map = FontPrefsMap {
            ui: FontPrefs {
                mode: FontMode::Custom,
                families: vec!["Inter".to_string()],
                size: None,
            },
            transcript: FontPrefs {
                mode: FontMode::Same,
                families: vec![],
                size: None,
            },
            code: FontPrefs {
                mode: FontMode::Kimi,
                families: vec![],
                size: None,
            },
            terminal: term,
        };
        assert_eq!(
            effective_font_prefs(&map, FontTarget::Transcript).families,
            vec!["Inter".to_string()]
        );
        assert_eq!(
            effective_font_prefs(&map, FontTarget::Code).families,
            vec!["JetBrains Mono Variable".to_string()]
        );
    }

    #[core::prelude::v1::test]
    fn quote_css_vars_and_controller_round_trip() {
        assert_eq!(quote_font_family("ui-monospace"), SYSTEM_MONO_FAMILIES);
        assert_eq!(quote_font_family("system-ui"), "system-ui");
        assert_eq!(quote_font_family("JetBrains Mono"), "\"JetBrains Mono\"");

        let vars = font_css_vars(
            FontTarget::Terminal,
            &FontPrefs {
                mode: FontMode::Custom,
                families: vec!["ui-monospace".to_string(), "Consolas".to_string()],
                size: Some(14),
            },
        );
        assert_eq!(vars[0].0, "--user-font-terminal");
        assert!(vars[0].1.starts_with(SYSTEM_MONO_FAMILIES));
        assert_eq!(vars[1], ("--user-terminal-size".to_string(), "14px".to_string()));

        let storage = Arc::new(MemoryFontPrefsStorage::default());
        let mut ctrl = FontPrefsController::new(storage.clone());
        ctrl.set_font_pref(
            FontTarget::Terminal,
            &json!({ "mode": "custom", "families": ["Cascadia Code"], "size": 15 }),
        );
        let reloaded = load_font_prefs(storage.as_ref());
        assert_eq!(reloaded.terminal.mode, FontMode::Custom);
        assert_eq!(reloaded.terminal.families, vec!["Cascadia Code".to_string()]);
        assert_eq!(reloaded.terminal.size, Some(15));
    }
}
