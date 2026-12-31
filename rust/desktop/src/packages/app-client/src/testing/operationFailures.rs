//! Port of `packages/app-client/src/testing/operationFailures.ts`.
//!
//! Standalone model of the vitest helper: record `pushOperationFailure`
//! reports and assert which operations were allowed to fail.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/testing/operationFailures.ts";
pub const TS_LINES: usize = 20;

pub const TS_FUNCTIONS: &[&str] = &["checkOperationFailures"];

#[derive(Default)]
pub struct OperationFailureRecorder {
    entries: Vec<(String, Value)>,
}

impl OperationFailureRecorder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn report(&mut self, operation: &str, error: Value) {
        self.entries.push((operation.to_string(), error));
    }

    pub fn entries(&self) -> &[(String, Value)] {
        &self.entries
    }

    /// Mirrors `expectFailure(operation)`: fails when the operation never
    /// reported and removes all reports for it so a later check cannot match.
    pub fn expect_failure(&mut self, operation: &str) -> Result<Vec<Value>, String> {
        let matched: Vec<Value> = self
            .entries
            .iter()
            .filter(|(name, _)| name == operation)
            .map(|(_, error)| error.clone())
            .collect();
        if matched.is_empty() {
            return Err(format!("expected operation failure for {operation}"));
        }
        self.entries.retain(|(name, _)| name != operation);
        Ok(matched)
    }
}

pub fn check_operation_failures(recorder: &OperationFailureRecorder) -> Result<(), String> {
    if recorder.entries().is_empty() {
        Ok(())
    } else {
        Err(format!("unexpected operation failures: {}", recorder.entries().len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn records_and_consumes_expected_failures() {
        let mut recorder = OperationFailureRecorder::new();
        recorder.report("compact", json!({"message": "boom"}));
        recorder.report("other", json!("x"));
        let matched = recorder.expect_failure("compact").unwrap();
        assert_eq!(matched, vec![json!({"message": "boom"})]);
        assert_eq!(recorder.entries().len(), 1);
        assert!(recorder.expect_failure("compact").is_err());
    }
}
