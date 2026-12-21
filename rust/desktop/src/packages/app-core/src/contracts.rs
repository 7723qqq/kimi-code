//! Shared TypeScript-compatible contracts for packages/app-core.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::{Map, Value};

pub type Translator<'a> = dyn Fn(&str, Option<&Map<String, Value>>) -> String + 'a;

pub fn translate<'a>(t: &Translator<'a>, key: &str, params: &[(&str, Value)]) -> String {
    if params.is_empty() {
        return t(key, None);
    }
    let mut map = Map::new();
    for (k, v) in params {
        map.insert((*k).to_string(), v.clone());
    }
    t(key, Some(&map))
}

pub fn noop_translator(key: &str, _params: Option<&Map<String, Value>>) -> String {
    key.to_string()
}