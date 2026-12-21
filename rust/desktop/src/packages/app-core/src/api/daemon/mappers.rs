//! Port of `packages/app-core/src/api/daemon/mappers.ts` (1430 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-core/src/api/daemon/mappers.ts";
pub const TS_LINES: usize = 1430;

pub const TS_FUNCTIONS: &[&str] = &["isPlaceholderSessionUsage", "toAppSession", "toAppWorktreeSetupRequest", "toWireWorktreeSetupRequest", "toAppSessionWorktree", "sessionWorktreeActionSegment", "toWireSessionWorktreeRetry", "toAppWorktree", "toWorktreeList", "toAppWorktreeRisk", "toWorktreeInspection", "toWorktreeLookup", "toWorkspaceGitBranches", "toDeleteSessionResult", "toGitStatusEntry", "toGitStatusBatchResult", "toPullRequestResult", "toPullRequestBatchResult", "toAppWorkspace", "toAppWorktreeManaged", "toAppWorktreeListing", "toAppCreatedWorktree", "toAppWorktreeRemovalCheck", "toAppPromptContent", "toAppWorktreeHeldPrompt", "toWireMessageContent", "toWirePromptSubmission", "toWireApprovalResponse", "toAppInteractionEvent", "toWireQuestionResponse", "toSessionTask", "toAppFsEntry", "toAppSessionRatingOffer", "toWireSessionRatingReport", "toAppAgentState", "toAppGoal", "toAppGoalJudge", "toAppUpcomingGoals", "toAppCapabilityInstallProgress", "toAppCapabilityStatus", "toAppPluginSummary", "toAppPluginCapabilities", "toAppPluginInfo", "toAppPluginMarketplaceEntry", "toAppMcpAuthStatus", "toWireMcpServerLocator", "toAppMcpAuthBeginResult", "toAppEvent", "toAppHost", "toAppModel", "toAppProvider", "toAppCatalogProvider", "toAppConfig", "wireEventSessionId"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("isPlaceholderSessionUsage", "function"),
    ("toAppSession", "function"),
    ("toAppWorktreeSetupRequest", "function"),
    ("toWireWorktreeSetupRequest", "function"),
    ("toAppSessionWorktree", "function"),
    ("sessionWorktreeActionSegment", "function"),
    ("toWireSessionWorktreeRetry", "function"),
    ("toAppWorktree", "function"),
    ("toWorktreeList", "function"),
    ("toAppWorktreeRisk", "function"),
    ("toWorktreeInspection", "function"),
    ("toWorktreeLookup", "function"),
    ("toWorkspaceGitBranches", "function"),
    ("toDeleteSessionResult", "function"),
    ("toGitStatusEntry", "function"),
    ("toGitStatusBatchResult", "function"),
    ("toPullRequestResult", "function"),
    ("toPullRequestBatchResult", "function"),
    ("toAppWorkspace", "function"),
    ("toAppWorktreeManaged", "function"),
    ("toAppWorktreeListing", "function"),
    ("toAppCreatedWorktree", "function"),
    ("toAppWorktreeRemovalCheck", "function"),
    ("toAppPromptContent", "function"),
    ("toAppWorktreeHeldPrompt", "function"),
    ("toWireMessageContent", "function"),
    ("toWirePromptSubmission", "function"),
    ("toWireApprovalResponse", "function"),
    ("toAppInteractionEvent", "function"),
    ("toWireQuestionResponse", "function"),
    ("toSessionTask", "function"),
    ("toAppFsEntry", "function"),
    ("toAppSessionRatingOffer", "function"),
    ("toWireSessionRatingReport", "function"),
    ("toAppAgentState", "function"),
    ("toAppGoal", "function"),
    ("toAppGoalJudge", "function"),
    ("toAppUpcomingGoals", "function"),
    ("toAppCapabilityInstallProgress", "function"),
    ("toAppCapabilityStatus", "function"),
    ("toAppPluginSummary", "function"),
    ("toAppPluginCapabilities", "function"),
    ("toAppPluginInfo", "function"),
    ("toAppPluginMarketplaceEntry", "function"),
    ("toAppMcpAuthStatus", "function"),
    ("toWireMcpServerLocator", "function"),
    ("toAppMcpAuthBeginResult", "function"),
    ("toAppEvent", "function"),
    ("toAppHost", "function"),
    ("toAppModel", "function"),
    ("toAppProvider", "function"),
    ("toAppCatalogProvider", "function"),
    ("toAppConfig", "function"),
    ("wireEventSessionId", "function"),
];

