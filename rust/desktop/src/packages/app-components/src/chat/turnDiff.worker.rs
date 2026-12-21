//! Port of `packages/app-components/src/chat/turnDiff.worker.ts`.
#![allow(dead_code, unused_imports)]
use crate::prelude::*;
pub const TS_SOURCE: &str = "packages/app-components/src/chat/turnDiff.worker.ts";
pub const TS_LINES: usize = 13;
pub const TS_FUNCTIONS: &[&str] = &["handleTurnDiffMessage"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnDiffResult {
    pub lines: Option<Vec<String>>,
    pub unavailable: Option<String>,
}
pub fn handle_turn_diff_message(
    before: &str,
    after: &str,
    build: &dyn Fn(&str, &str, usize) -> Result<Vec<String>, String>,
    limit: usize,
) -> TurnDiffResult {
    match build(before, after, limit) {
        Ok(lines) => TurnDiffResult { lines: Some(lines), unavailable: None },
        Err(detail) => TurnDiffResult { lines: None, unavailable: Some(detail) },
    }
}
#[cfg(test)]
mod tests {
    use super::handle_turn_diff_message;
    #[test]
    fn passes_through_success_and_unavailable() {
        let ok = handle_turn_diff_message("a", "b", &|b, a, _| Ok(vec![format!("{b}->{a}")]), 20_000);
        assert_eq!(ok.lines.unwrap(), vec!["a->b"]);
        let bad = handle_turn_diff_message("a", "b", &|_, _, _| Err("too-large".into()), 20_000);
        assert_eq!(bad.unavailable.as_deref(), Some("too-large"));
    }
}