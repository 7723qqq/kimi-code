//! Port of `packages/app-components/src/composables/useFileTreePosition.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::sync::Mutex;

pub const TS_SOURCE: &str = "packages/app-components/src/composables/useFileTreePosition.ts";
pub const TS_LINES: usize = 22;

pub const TS_FUNCTIONS: &[&str] = &["useFileTreePosition"];
pub const TREE_POSITION_KEY: &str = "kimi-web.file-tree-position";

pub type FileTreePosition = String;

static POSITION: Mutex<Option<String>> = Mutex::new(None);

pub fn initial_position(stored: Option<&str>) -> &'static str {
    if stored == Some("left") { "left" } else { "right" }
}

pub fn current_file_tree_position() -> String {
    let guard = POSITION.lock().unwrap();
    guard.clone().unwrap_or_else(|| "right".to_string())
}

pub fn set_file_tree_position(next: &str, persist: &mut dyn FnMut(&str, &str)) -> Result<(), String> {
    if next != "left" && next != "right" {
        return Err(format!("invalid file tree position: {next}"));
    }
    *POSITION.lock().unwrap() = Some(next.to_string());
    persist(TREE_POSITION_KEY, next);
    Ok(())
}

pub fn init_file_tree_position(stored: Option<&str>) {
    *POSITION.lock().unwrap() = Some(initial_position(stored).to_string());
}

pub fn set_position(next: &str, persist: &mut dyn FnMut(&str, &str)) -> Result<(), String> {
    set_file_tree_position(next, persist)
}

pub fn use_file_tree_position() -> String {
    current_file_tree_position()
}

#[cfg(test)]
mod tests {
    use super::{
        current_file_tree_position, initial_position, init_file_tree_position,
        set_file_tree_position,
    };

    #[test]
    fn defaults_right_and_persists_changes() {
        assert_eq!(initial_position(Some("left")), "left");
        assert_eq!(initial_position(None), "right");
        init_file_tree_position(Some("left"));
        assert_eq!(current_file_tree_position(), "left");
        let mut saved = None;
        set_file_tree_position("right", &mut |k, v| saved = Some((k.to_string(), v.to_string()))).unwrap();
        assert_eq!(saved.unwrap().1, "right");
        assert!(set_file_tree_position("top", &mut |_, _| {}).is_err());
    }
}