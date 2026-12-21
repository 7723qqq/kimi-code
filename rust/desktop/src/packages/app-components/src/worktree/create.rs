//! Port of `packages/app-components/src/worktree/create.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/create.ts";
pub const TS_LINES: usize = 21;

pub use crate::packages::app_components::src::worktree::createCardActions::*;
pub use crate::packages::app_components::src::worktree::create_presentation::*;

pub const CREATE_ENVIRONMENT_PICKER: &str = "CreateEnvironmentPicker";
pub const CREATE_SOURCE_BRANCH_PICKER: &str = "CreateSourceBranchPicker";
pub const CREATE_PROGRESS_BLOCK: &str = "CreateProgressBlock";
pub const CREATE_DECISION_CARD: &str = "CreateDecisionCard";

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn exposes_component_names() {
        assert_eq!(CREATE_ENVIRONMENT_PICKER, "CreateEnvironmentPicker");
        assert_eq!(CREATE_DECISION_CARD, "CreateDecisionCard");
    }
}