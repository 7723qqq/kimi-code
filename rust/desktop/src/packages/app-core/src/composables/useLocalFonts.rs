//! Port of `packages/app-core/src/composables/useLocalFonts.ts`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-core/src/composables/useLocalFonts.ts";
pub const TS_LINES: usize = 93;

#[derive(Clone, Debug, PartialEq)]
pub struct LocalFontFace {
    pub family: Value,
    pub style: Value,
    pub fullName: Value,
    pub postscriptName: String,
    pub blob: Value,
}

impl Default for LocalFontFace {
    fn default() -> Self {
        Self {
            family: Value::Null,
            style: Value::Null,
            fullName: Value::Null,
            postscriptName: String::new(),
            blob: Value::Null,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalFontsState {
    Idle,
    Querying,
    Ready,
    Unavailable,
}

impl Default for LocalFontsState {
    fn default() -> Self {
        Self::Idle
    }
}

impl LocalFontsState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Querying => "querying",
            Self::Ready => "ready",
            Self::Unavailable => "unavailable",
        }
    }
}

pub const LOCAL_FONTS_STATE_VALUES: &[&str] = &["idle", "querying", "ready", "unavailable"];

pub trait LocalFontsRuntime: Send {
    fn has_query_local_fonts(&self) -> bool;
    fn query_local_fonts(&mut self) -> Result<Vec<LocalFontFace>, ()>;
    fn has_permissions_query(&self) -> bool;
    fn query_permission_state(&mut self, name: &str) -> Result<String, ()>;
}

fn runtime_slot() -> &'static Mutex<Option<Box<dyn LocalFontsRuntime + Send>>> {
    static RUNTIME: OnceLock<Mutex<Option<Box<dyn LocalFontsRuntime + Send>>>> = OnceLock::new();
    RUNTIME.get_or_init(|| Mutex::new(None))
}

pub fn set_local_fonts_runtime(runtime: Option<Box<dyn LocalFontsRuntime + Send>>) {
    *runtime_slot().lock().unwrap_or_else(|p| p.into_inner()) = runtime;
}

struct LocalFontsGlobal {
    representatives: HashMap<String, LocalFontFace>,
    search_names: HashMap<String, HashSet<String>>,
    families: Vec<String>,
    state: LocalFontsState,
}

impl Default for LocalFontsGlobal {
    fn default() -> Self {
        Self {
            representatives: HashMap::new(),
            search_names: HashMap::new(),
            families: vec![],
            state: LocalFontsState::Idle,
        }
    }
}

fn global_slot() -> &'static Mutex<LocalFontsGlobal> {
    static GLOBAL: OnceLock<Mutex<LocalFontsGlobal>> = OnceLock::new();
    GLOBAL.get_or_init(|| Mutex::new(LocalFontsGlobal::default()))
}

fn global_lock() -> MutexGuard<'static, LocalFontsGlobal> {
    global_slot().lock().unwrap_or_else(|p| p.into_inner())
}

pub fn get_local_font_face(family: &str) -> Option<LocalFontFace> {
    global_lock().representatives.get(family).cloned()
}

pub fn getLocalFontFace(family: &str) -> Option<LocalFontFace> {
    get_local_font_face(family)
}

pub fn local_font_search_names(family: &str) -> HashSet<String> {
    global_lock()
        .search_names
        .get(family)
        .cloned()
        .unwrap_or_default()
}

pub fn localFontSearchNames(family: &str) -> HashSet<String> {
    local_font_search_names(family)
}

pub fn is_upright_style(face: &LocalFontFace) -> bool {
    let Some(style) = face.style.as_str() else { return false; };
    matches!(
        style.to_ascii_lowercase().as_str(),
        "regular" | "normal" | "roman" | "book"
    )
}

fn family_of(face: &LocalFontFace) -> Option<String> {
    let family = face.family.as_str()?;
    if family.is_empty() {
        None
    } else {
        Some(family.to_string())
    }
}

fn full_name_of(face: &LocalFontFace) -> Option<String> {
    let full = face.fullName.as_str()?;
    if full.is_empty() {
        None
    } else {
        Some(full.to_lowercase())
    }
}

fn apply_query_result(global: &mut LocalFontsGlobal, fonts: Vec<LocalFontFace>) {
    global.representatives.clear();
    global.search_names.clear();
    let mut unique: BTreeSet<String> = BTreeSet::new();
    for face in fonts {
        let Some(family) = family_of(&face) else { continue; };
        unique.insert(family.clone());
        if let Some(full_name) = full_name_of(&face) {
            global
                .search_names
                .entry(family.clone())
                .or_default()
                .insert(full_name);
        }
        let replace = match global.representatives.get(&family) {
            None => true,
            Some(_) => is_upright_style(&face),
        };
        if replace {
            global.representatives.insert(family, face);
        }
    }
    let mut families: Vec<String> = unique.into_iter().collect();
    families.sort_by(|a, b| {
        let lower = a.to_lowercase().cmp(&b.to_lowercase());
        if lower == std::cmp::Ordering::Equal {
            let a_upper = a.chars().next().is_some_and(char::is_uppercase);
            let b_upper = b.chars().next().is_some_and(char::is_uppercase);
            a_upper.cmp(&b_upper).then_with(|| a.cmp(b))
        } else {
            lower
        }
    });
    global.families = families;
    global.state = LocalFontsState::Ready;
}

pub fn query_local_fonts() {
    let (available, fonts_result) = {
        let mut slot = runtime_slot().lock().unwrap_or_else(|p| p.into_inner());
        match slot.as_deref_mut() {
            Some(runtime) if runtime.has_query_local_fonts() => {
                (true, Some(runtime.query_local_fonts()))
            }
            _ => (false, None),
        }
    };
    if !available {
        global_lock().state = LocalFontsState::Unavailable;
        return;
    }
    global_lock().state = LocalFontsState::Querying;
    let mut global = global_lock();
    match fonts_result.unwrap_or_else(|| Err(())) {
        Ok(fonts) => apply_query_result(&mut global, fonts),
        Err(()) => {
            global.representatives.clear();
            global.search_names.clear();
            global.state = LocalFontsState::Unavailable;
        }
    }
}

pub fn ensure_local_fonts_if_permitted() {
    if global_lock().state != LocalFontsState::Idle {
        return;
    }
    let permission = {
        let mut slot = runtime_slot().lock().unwrap_or_else(|p| p.into_inner());
        match slot.as_deref_mut() {
            Some(runtime) if runtime.has_permissions_query() => {
                Some(runtime.query_permission_state("local-fonts"))
            }
            _ => None,
        }
    };
    let Some(Ok(state)) = permission else { return; };
    if state == "granted" && global_lock().state == LocalFontsState::Idle {
        query_local_fonts();
    }
}

pub fn ensureLocalFontsIfPermitted() {
    ensure_local_fonts_if_permitted();
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalFontsHandle {
    pub families: Vec<String>,
    pub state: LocalFontsState,
}

pub fn local_font_families() -> Vec<String> {
    global_lock().families.clone()
}

pub fn local_fonts_state() -> LocalFontsState {
    global_lock().state
}

pub fn ensure_local_fonts() {
    if global_lock().state == LocalFontsState::Idle {
        query_local_fonts();
    }
}

pub fn use_local_fonts() -> LocalFontsHandle {
    let global = global_lock();
    LocalFontsHandle {
        families: global.families.clone(),
        state: global.state,
    }
}

pub fn useLocalFonts() -> LocalFontsHandle {
    use_local_fonts()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex as StdMutex, OnceLock};

    fn test_lock() -> MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }

    fn reset() {
        *global_lock() = LocalFontsGlobal::default();
        set_local_fonts_runtime(None);
    }

    struct FakeRuntime {
        has_query: bool,
        fonts: Result<Vec<LocalFontFace>, ()>,
        has_permissions: bool,
        permission: Result<String, ()>,
        permission_names: Arc<StdMutex<Vec<String>>>,
        query_calls: Arc<StdMutex<usize>>,
    }

    impl LocalFontsRuntime for FakeRuntime {
        fn has_query_local_fonts(&self) -> bool {
            self.has_query
        }
        fn query_local_fonts(&mut self) -> Result<Vec<LocalFontFace>, ()> {
            *self.query_calls.lock().unwrap() += 1;
            self.fonts.clone()
        }
        fn has_permissions_query(&self) -> bool {
            self.has_permissions
        }
        fn query_permission_state(&mut self, name: &str) -> Result<String, ()> {
            self.permission_names.lock().unwrap().push(name.to_string());
            self.permission.clone()
        }
    }

    fn face(family: &str, style: &str, full: &str) -> LocalFontFace {
        LocalFontFace {
            family: json!(family),
            style: json!(style),
            fullName: json!(full),
            postscriptName: format!("{family}-{style}"),
            blob: Value::Null,
        }
    }

    #[core::prelude::v1::test]
    fn unavailable_without_runtime_and_permission_gating() {
        let _guard = test_lock();
        reset();
        ensure_local_fonts_if_permitted();
        assert_eq!(local_fonts_state(), LocalFontsState::Idle);
        ensure_local_fonts();
        assert_eq!(local_fonts_state(), LocalFontsState::Unavailable);
        assert!(local_font_families().is_empty());

        reset();
        let names = Arc::new(StdMutex::new(vec![]));
        let calls = Arc::new(StdMutex::new(0));
        set_local_fonts_runtime(Some(Box::new(FakeRuntime {
            has_query: true,
            fonts: Ok(vec![face("B", "Regular", "B Regular")]),
            has_permissions: true,
            permission: Ok("prompt".into()),
            permission_names: names.clone(),
            query_calls: calls.clone(),
        })));
        ensure_local_fonts_if_permitted();
        assert_eq!(local_fonts_state(), LocalFontsState::Idle);
        assert_eq!(*names.lock().unwrap(), vec!["local-fonts"]);
        assert_eq!(*calls.lock().unwrap(), 0);

        // Permission already decided; state is no longer idle so retry is ignored.
        let names = Arc::new(StdMutex::new(vec![]));
        let calls = Arc::new(StdMutex::new(0));
        set_local_fonts_runtime(Some(Box::new(FakeRuntime {
            has_query: true,
            fonts: Ok(vec![face("B", "Regular", "B Regular")]),
            has_permissions: true,
            permission: Ok("granted".into()),
            permission_names: names.clone(),
            query_calls: calls.clone(),
        })));
        ensure_local_fonts_if_permitted();
        assert_eq!(local_fonts_state(), LocalFontsState::Ready);
        assert_eq!(*calls.lock().unwrap(), 1);
        ensure_local_fonts_if_permitted();
        assert_eq!(*calls.lock().unwrap(), 1);
    }

    #[core::prelude::v1::test]
    fn query_filters_sorts_tracks_search_names_and_representatives() {
        let _guard = test_lock();
        reset();
        let calls = Arc::new(StdMutex::new(0));
        let fonts = vec![
            LocalFontFace { family: json!(""), ..Default::default() },
            LocalFontFace { family: json!(3), ..Default::default() },
            face("beta", "Bold", "Beta Bold"),
            face("Beta", "Italic", "Beta Italic"),
            face("alpha", "Italic", "Alpha Italic"),
            face("alpha", "Regular", "Alpha Regular"),
            face("alpha", "Book", " Alpha BOOK "),
            face("gamma", "", ""),
            face("gamma", "NORMAL", "Gamma Normal"),
        ];
        set_local_fonts_runtime(Some(Box::new(FakeRuntime {
            has_query: true,
            fonts: Ok(fonts),
            has_permissions: false,
            permission: Err(()),
            permission_names: Arc::new(StdMutex::new(vec![])),
            query_calls: calls.clone(),
        })));
        ensure_local_fonts();
        assert_eq!(local_fonts_state(), LocalFontsState::Ready);
        assert_eq!(local_font_families(), vec!["alpha", "beta", "Beta", "gamma"]);
        // alpha: upright Book is last upright so it wins over Regular.
        assert_eq!(get_local_font_face("alpha").unwrap().style, json!("Book"));
        // beta/Beta are distinct case-sensitive family keys.
        assert_eq!(get_local_font_face("beta").unwrap().style, json!("Bold"));
        assert_eq!(get_local_font_face("Beta").unwrap().style, json!("Italic"));
        // gamma: empty representative first, upright replaces it.
        assert_eq!(get_local_font_face("gamma").unwrap().style, json!("NORMAL"));
        // search names are lowercased and deduped per family.
        let alpha_names = local_font_search_names("alpha");
        assert!(alpha_names.contains("alpha regular"));
        assert!(alpha_names.contains("alpha italic"));
        assert!(alpha_names.contains(" alpha book "));
        assert_eq!(alpha_names.len(), 3);
        assert!(local_font_search_names("missing").is_empty());
        assert!(get_local_font_face("missing").is_none());
    }

    #[core::prelude::v1::test]
    fn failed_query_clears_previous_fonts_and_becomes_unavailable() {
        let _guard = test_lock();
        reset();
        let calls = Arc::new(StdMutex::new(0));
        set_local_fonts_runtime(Some(Box::new(FakeRuntime {
            has_query: true,
            fonts: Ok(vec![face("A", "Regular", "A Regular")]),
            has_permissions: false,
            permission: Err(()),
            permission_names: Arc::new(StdMutex::new(vec![])),
            query_calls: calls.clone(),
        })));
        ensure_local_fonts();
        assert_eq!(local_font_families(), vec!["A"]);
        reset();
        set_local_fonts_runtime(Some(Box::new(FakeRuntime {
            has_query: true,
            fonts: Err(()),
            has_permissions: false,
            permission: Err(()),
            permission_names: Arc::new(StdMutex::new(vec![])),
            query_calls: calls.clone(),
        })));
        ensure_local_fonts();
        assert_eq!(local_fonts_state(), LocalFontsState::Unavailable);
        assert!(local_font_families().is_empty());
        assert!(get_local_font_face("A").is_none());
        assert!(local_font_search_names("A").is_empty());
        // Once unavailable, ensure_local_fonts is a no-op.
        ensure_local_fonts();
        assert_eq!(*calls.lock().unwrap(), 2);
        reset();
    }
}
