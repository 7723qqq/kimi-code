//! Port of packages/app-client/src/lib/workflowCommand.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::contracts::{translate, Translator};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkflowCommandPlan {
    Usage { title: String, message: String },
    Error { message: String },
    Submit { prompt: String },
}

pub fn resolve_workflow_command(args: &str, t: &Translator<'_>) -> WorkflowCommandPlan {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        let message = [
            translate(t, "commands.workflow.usage", &[]),
            translate(t, "commands.workflow.usageList", &[]),
            translate(t, "commands.workflow.usageRun", &[]),
            translate(t, "commands.workflow.usageStatus", &[]),
            translate(t, "commands.workflow.usageCancel", &[]),
            String::new(),
            translate(t, "commands.workflow.usageExample", &[]),
            translate(t, "commands.workflow.usageExampleCommand", &[]),
        ]
        .join("\n");
        return WorkflowCommandPlan::Usage {
            title: translate(t, "commands.workflow.usageTitle", &[]),
            message,
        };
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower == "list" {
        return WorkflowCommandPlan::Submit { prompt: translate(t, "commands.workflow.listHint", &[]) };
    }
    if lower.starts_with("status ") {
        let run_id = trimmed[7..].trim();
        if run_id.is_empty() {
            return WorkflowCommandPlan::Error { message: translate(t, "commands.workflow.statusUsage", &[]) };
        }
        return WorkflowCommandPlan::Submit {
            prompt: translate(t, "commands.workflow.statusHint", &[("runId", serde_json::Value::String(run_id.to_string()))]),
        };
    }
    if lower.starts_with("cancel ") {
        let run_id = trimmed[7..].trim();
        if run_id.is_empty() {
            return WorkflowCommandPlan::Error { message: translate(t, "commands.workflow.cancelUsage", &[]) };
        }
        return WorkflowCommandPlan::Submit {
            prompt: translate(t, "commands.workflow.cancelHint", &[("runId", serde_json::Value::String(run_id.to_string()))]),
        };
    }

    let (name, workflow_args) = match trimmed.find(' ') {
        Some(idx) => (&trimmed[..idx], trimmed[idx + 1..].trim()),
        None => (trimmed, ""),
    };
    let prompt = translate(t, "commands.workflow.runHint", &[("name", serde_json::Value::String(name.to_string()))]);
    let prompt = if workflow_args.is_empty() {
        prompt
    } else {
        format!("{} {}", prompt, workflow_args)
    };
    WorkflowCommandPlan::Submit { prompt }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::contracts::Translator;

    fn fake_translator(key: &str, params: Option<&serde_json::Map<String, serde_json::Value>>) -> String {
        match params {
            None => key.to_string(),
            Some(map) => {
                let mut parts = Vec::new();
                for (k, v) in map {
                    parts.push(format!("{}={}", k, v.as_str().unwrap_or("?")));
                }
                format!("{}:{}", key, parts.join(","))
            }
        }
    }

    #[core::prelude::v1::test]
    fn builds_usage_error_and_submit_plans() {
        let t: Box<Translator<'_>> = Box::new(fake_translator);
        let usage = resolve_workflow_command("   ", t.as_ref());
        match usage {
            WorkflowCommandPlan::Usage { title, message } => {
                assert_eq!(title, "commands.workflow.usageTitle");
                assert!(message.contains("commands.workflow.usageExample"));
            }
            _ => panic!("expected usage"),
        }
        assert_eq!(
            resolve_workflow_command("list", t.as_ref()),
            WorkflowCommandPlan::Submit { prompt: "commands.workflow.listHint".to_string() }
        );
        assert_eq!(
            resolve_workflow_command("status run-7", t.as_ref()),
            WorkflowCommandPlan::Submit { prompt: "commands.workflow.statusHint:runId=run-7".to_string() }
        );
        assert_eq!(
            resolve_workflow_command("review src/app.ts", t.as_ref()),
            WorkflowCommandPlan::Submit { prompt: "commands.workflow.runHint:name=review src/app.ts".to_string() }
        );
    }
}