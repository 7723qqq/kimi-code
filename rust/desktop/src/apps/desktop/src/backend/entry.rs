//! Port of `apps/desktop/src/backend/entry.ts`.
//!
//! The TS entry boots the Bun backend sidecar, wires stdin control lines and
//! OS signals, and prints the ready handshake. The Rust desktop is a single
//! process whose startup order lives in `main.rs`, so only the pure helpers
//! are ported here: plugin-root containment and control-line framing.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "apps/desktop/src/backend/entry.ts";
pub const TS_LINES: usize = 138;

pub const TS_FUNCTIONS: &[&str] = &["isWithinPluginRoot", "runPluginNodeEntry", "handleControlLine"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

/// Windows-style relative containment used by `path.relative` + `isAbsolute`.
fn is_absolute_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    if path.starts_with('/') || path.starts_with("\\\\") {
        return true;
    }
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'/' | b'\\')
}

/// Port of `isWithinPluginRoot(candidate, root)`; both paths are normalized
/// (`.`/`..`/separators) first, like `path.relative` resolves them.
pub fn is_within_plugin_root(candidate: &str, root: &str) -> bool {
    let normalized_root = normalize_path_for_containment(root);
    let normalized_candidate = normalize_path_for_containment(candidate);
    if normalized_candidate == normalized_root {
        return true;
    }
    let prefix = if normalized_root.ends_with('/') {
        normalized_root.clone()
    } else {
        format!("{normalized_root}/")
    };
    match normalized_candidate.strip_prefix(&prefix) {
        Some(rest) => !rest.is_empty() && !rest.starts_with("..") && !is_absolute_path(rest),
        None => false,
    }
}

fn normalize_path_for_containment(path: &str) -> String {
    crate::packages::app_composer::src::features::attachment::entry::normalize_attachment_path(path)
}

#[derive(Clone, Debug, PartialEq)]
pub enum ControlLine {
    EngineStop,
    HostsRecover,
}

/// Port of `handleControlLine`: JSON object lines with a known `type`.
/// Invalid JSON and non-object payloads are ignored (None).
pub fn handle_control_line(line: &str) -> Option<ControlLine> {
    let message: Value = serde_json::from_str(line).ok()?;
    if !message.is_object() {
        return None;
    }
    match message.get("type").and_then(Value::as_str) {
        Some("engine.stop") => Some(ControlLine::EngineStop),
        Some("hosts.recover") => Some(ControlLine::HostsRecover),
        _ => None,
    }
}

/// Newline framing over a stdin buffer: returns the complete trimmed lines and
/// the remaining partial buffer.
pub fn drain_control_lines(buffer: &str) -> (Vec<String>, String) {
    let mut lines = Vec::new();
    let mut rest = buffer.to_string();
    while let Some(newline) = rest.find('\n') {
        let line = rest[..newline].trim().to_string();
        rest = rest[newline + 1..].to_string();
        if !line.is_empty() {
            lines.push(line);
        }
    }
    (lines, rest)
}

/// `runPluginNodeEntry(entry, root)`: validates that the requested plugin entry
/// stays within the plugin root before handing control to the runner callback.
pub fn run_plugin_node_entry(
    entry: &str,
    plugin_root: &str,
    run: &mut dyn FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    if !is_within_plugin_root(entry, plugin_root) {
        return Err(format!("plugin entry escapes root: {entry}"));
    }
    run(entry)
}

fn shutdown(closing: &mut bool, dispose_engine: bool, stop_engine: &mut dyn FnMut(), close_backend: &mut dyn FnMut()) {
    if *closing {
        if dispose_engine {
            stop_engine();
        }
        return;
    }
    *closing = true;
    if dispose_engine {
        stop_engine();
    }
    close_backend();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn checks_plugin_root_containment() {
        assert!(is_within_plugin_root("/plugins/a/entry.js", "/plugins/a"));
        assert!(is_within_plugin_root("/plugins/a", "/plugins/a"));
        assert!(!is_within_plugin_root("/plugins/a/../b/entry.js", "/plugins/a"));
        assert!(!is_within_plugin_root("/plugins/b/entry.js", "/plugins/a"));
        assert!(is_within_plugin_root("C:\\\\plugins\\\\a\\\\entry.js", "C:\\\\plugins\\\\a"));
        assert!(!is_within_plugin_root("C:\\\\plugins\\\\b", "C:\\\\plugins\\\\a"));
    }

    #[core::prelude::v1::test]
    fn parses_control_lines_and_frames_stdin() {
        assert_eq!(handle_control_line("{\"type\":\"engine.stop\"}"), Some(ControlLine::EngineStop));
        assert_eq!(handle_control_line("{\"type\":\"hosts.recover\"}"), Some(ControlLine::HostsRecover));
        assert_eq!(handle_control_line("{\"type\":\"other\"}"), None);
        assert_eq!(handle_control_line("not json"), None);
        assert_eq!(handle_control_line("[1]"), None);
        let (lines, rest) = drain_control_lines("a\n  \n{\"type\":\"engine.stop\"}\npartial");
        assert_eq!(lines, vec!["a".to_string(), "{\"type\":\"engine.stop\"}".to_string()]);
        assert_eq!(rest, "partial");
        let (lines, rest) = drain_control_lines("\n\n");
        assert!(lines.is_empty());
        assert_eq!(rest, "");
    }
}
