//! Port of `apps/desktop/src/renderer/lib/approvalTelemetry.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/approvalTelemetry.ts";
pub const TS_LINES: usize = 30;

pub type ApprovalVia = String;
pub type ApprovalDecisionName = String;

pub fn approval_decision_name(action: &str, selected_label: Option<&str>) -> ApprovalDecisionName {
    match action {
        "feedback" => if selected_label == Some("Revise") { "revisePlan" } else { "reject" }.to_string(),
        "approve" | "approveSession" | "reject" | "approvePlan" | "rejectAndExit" => action.to_string(),
        _ if action.starts_with("option:") => "approveOption".to_string(),
        _ => "approveOption".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_actions() {
        assert_eq!(approval_decision_name("feedback", Some("Revise")), "revisePlan");
        assert_eq!(approval_decision_name("feedback", None), "reject");
        assert_eq!(approval_decision_name("approvePlan", None), "approvePlan");
        assert_eq!(approval_decision_name("option:always", None), "approveOption");
    }
}