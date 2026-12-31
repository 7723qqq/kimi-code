//! Port of `packages/app-core/src/api/daemon/mappers.ts` (1611 lines).
//!
//! Wire-to-app and app-to-wire mappers. The TS module carries no runtime type
//! information, so the Rust port mirrors the shapes the TS literals actually
//! produce: every `?` field is either `Option<T>` or the empty string (the
//! convention `api/types.rs` already uses), and fields that are `unknown` in
//! the TS stay `serde_json::Value`. Mappers whose TS return value is built from
//! loose records (events, prompt content, goals, marketplace locale blocks)
//! return `Value` with the same keys and the same truthiness rules as the TS.
//!
//! `toAppEvent` consumes `WireEvent` (a Rust enum) for the typed cases and
//! `Value` for the envelope cases (`event.session.created`, `ui_preferences`,
//! ...): [`to_app_event`] re-dispatches through [`wire_event_json`] exactly like
//! the TS `switch (w.type)` does, and [`to_app_event_from_value`] handles the
//! envelope-only frames.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::collections::HashMap;

use serde_json::Map;

use crate::packages::app_core::src::api::types::{
    AppAgentState, AppCapabilityInstallProgress, AppCapabilityStatus, AppCatalogProvider, AppConfig,
    AppEvent, AppGoal, AppGoalJudge, AppHost, AppMcpAuthBeginResult, AppMcpAuthStatus, AppMessageContent,
    AppModel, AppPluginCapabilities, AppPluginInfo, AppPluginMarketplaceEntry, AppPluginSummary,
    AppProvider, AppQueuedInput, AppSession, AppSessionRatingOffer, AppSessionRatingReport, AppSessionUsage,
    AppSkillRef, AppUpcomingGoal, AppWorktree, AppWorktreeHeldPrompt, AppWorktreeListing, AppWorktreeManaged,
    AppWorktreeRemovalCheck, AppWorktreeRisk, AppWorktreeSessionRef, AppWorktreeSetupRequest, AppWorkspace,
    ApprovalResponse, DeleteSessionResult, ExternalSessionOwner, FsEntry, GitStatusBatchResult, GitStatusEntry,
    PendingCompaction, PromptSubmission, PullRequestBatchResult, PullRequestResult, QuestionItem, QuestionOption,
    QuestionResponse, SessionTask, WorktreeInspection, WorktreeList, WorktreeLookup, WorkspaceGitBranches,
};
use crate::packages::app_core::src::api::daemon::wire::{
    WireAgentState, WireApprovalResponse, WireCapabilityInstallProgress, WireCapabilityStatus,
    WireCatalogProvider, WireConfig, WireCreatedWorktree, WireDeleteSessionResponse, WireEvent, WireFsEntry,
    WireGitStatusBatchResult, WireGitStatusResult, WireHost, WireImageSource, WireInspectWorktreesResponse,
    WireInteraction, WireListWorktreesResponse, WireLookupWorktreeResponse, WireMcpAuthBeginResult,
    WireMcpAuthStatus, WireMcpServerLocator, WireMessageContent, WireModel, WirePluginCapabilities,
    WirePluginInfo, WirePluginMarketplaceEntry, WirePluginMcpServerInfo, WirePluginSkillInfo,
    WirePluginSummary, WirePromptSubmission, WireProvider, WirePullRequest, WirePullRequestBatchResult,
    WireQuestionItem, WireQuestionOption, WireQuestionResponse, WireQueuedInput, WireSession,
    WireSessionRatingReport, WireSessionRatingResult, WireTaskState, WireWorktree, WireWorktreeHeldPrompt,
    WireWorktreeListing, WireWorktreeManaged, WireWorktreeRemovalCheck, WireWorktreeRisk, WireWorktreeSessionRef,
    WireWorktreeSetupRequest, WireWorkspace, WireWorkspaceGitBranches,
};
use crate::packages::app_core::src::api::daemon::wire::WireSessionWorktree as WireSessionWorktreeFrame;

pub const TS_SOURCE: &str = "packages/app-core/src/api/daemon/mappers.ts";
pub const TS_LINES: usize = 1611;

pub const TS_FUNCTIONS: &[&str] = &["isPlaceholderSessionUsage", "toAppSession", "toAppWorktreeSetupRequest", "toWireWorktreeSetupRequest", "toAppSessionWorktree", "sessionWorktreeActionSegment", "toWireSessionWorktreeRetry", "toAppWorktree", "toWorktreeList", "toAppWorktreeRisk", "toWorktreeInspection", "toWorktreeLookup", "toWorkspaceGitBranches", "toDeleteSessionResult", "toGitStatusEntry", "toGitStatusBatchResult", "toPullRequestResult", "toPullRequestBatchResult", "toAppWorkspace", "toAppWorktreeManaged", "toAppWorktreeListing", "toAppCreatedWorktree", "toAppWorktreeRemovalCheck", "toAppPromptContent", "toAppWorktreeHeldPrompt", "toWireMessageContent", "toWirePromptSubmission", "toAppQueuedInput", "toWireApprovalResponse", "toAppInteractionEvent", "toWireQuestionResponse", "toSessionTask", "toAppFsEntry", "toAppSessionRatingOffer", "toWireSessionRatingReport", "toAppAgentState", "toAppGoal", "toAppGoalJudge", "toAppUpcomingGoals", "toAppCapabilityInstallProgress", "toAppCapabilityStatus", "toAppPluginSummary", "toAppPluginCapabilities", "toAppPluginInfo", "toAppPluginMarketplaceEntry", "toAppMcpAuthStatus", "toWireMcpServerLocator", "toAppMcpAuthBeginResult", "toAppEvent", "toAppHost", "toAppModel", "toAppProvider", "toAppCatalogProvider", "toAppConfig", "wireEventSessionId"];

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
    ("toAppQueuedInput", "function"),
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

// ---------------------------------------------------------------------------
// Session usage
// ---------------------------------------------------------------------------

pub fn is_placeholder_session_usage(usage: &AppSessionUsage) -> bool {
    usage.contextTokens == 0.0
        && usage.contextLimit == 0.0
        && usage.inputTokens == 0.0
        && usage.outputTokens == 0.0
        && usage.turnCount == 0.0
}

// ---------------------------------------------------------------------------
// Loose-record helpers (`Record<string, unknown>` reads)
// ---------------------------------------------------------------------------

fn record_string(source: &Map<String, Value>, key: &str) -> Option<String> {
    source.get(key).and_then(Value::as_str).map(str::to_string)
}

fn record_number(source: &Map<String, Value>, key: &str) -> Option<f64> {
    source.get(key).and_then(Value::as_f64)
}

fn record_nullable_number(source: &Map<String, Value>, key: &str) -> Option<f64> {
    source.get(key).and_then(Value::as_f64)
}

fn record_bool(source: &Map<String, Value>, key: &str) -> Option<bool> {
    source.get(key).and_then(Value::as_bool)
}

fn opt_f64_value(value: Option<f64>) -> Value {
    match value {
        Some(value) => json!(value),
        None => Value::Null,
    }
}

/// `variantJson`: `undefined` stays absent, any other value is kept as-is.
fn variant_json(value: Option<Value>) -> Value {
    value.unwrap_or(Value::Null)
}

fn insert_optional<T: Into<Value>>(object: &mut Map<String, Value>, key: &str, value: Option<T>) {
    if let Some(value) = value {
        object.insert(key.to_string(), value.into());
    }
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// External session ownership
// ---------------------------------------------------------------------------

fn external_owner_from_record(record: &Map<String, Value>) -> Option<ExternalSessionOwner> {
    let client_identity = record.get("client_identity").and_then(Value::as_str)?;
    let pid = record.get("pid").and_then(Value::as_f64)?;
    let client_display_name = record
        .get("client_display_name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .unwrap_or("")
        .to_string();
    Some(ExternalSessionOwner {
        clientIdentity: client_identity.to_string(),
        clientDisplayName: client_display_name,
        pid,
    })
}

/// `toExternalSessionOwner`: `metadata?.['external_lock']` must be a record.
fn to_external_session_owner(metadata: Option<&Value>) -> Option<ExternalSessionOwner> {
    let raw = metadata?.as_object()?.get("external_lock")?;
    external_owner_from_record(raw.as_object()?)
}

/// `toWorkChangedExternalOwner`: `null` stays `Some(None)` (owner cleared),
/// anything that is not a valid record is `None` (owner untouched).
fn to_work_changed_external_owner(value: Option<&Value>) -> Option<Option<ExternalSessionOwner>> {
    let value = value?;
    if value.is_null() {
        return Some(None);
    }
    let record = value.as_object()?;
    Some(external_owner_from_record(record))
}

fn external_owner_json(owner: &ExternalSessionOwner) -> Value {
    json!({
        "clientIdentity": owner.clientIdentity,
        "clientDisplayName": owner.clientDisplayName,
        "pid": owner.pid,
    })
}

// ---------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------

/// `{ number, state, url } | null` for the session's pull request.
fn pull_request_json(wire: &WireSession) -> Value {
    match &wire.git {
        None => Value::Null,
        Some(git) => match &git.pull_request {
            Some(pull_request) => json!({
                "number": pull_request.number,
                "state": pull_request.state,
                "url": pull_request.url,
            }),
            None => Value::Null,
        },
    }
}

pub fn to_app_session(wire: &WireSession) -> AppSession {
    let external_owner = to_external_session_owner(wire.metadata.as_ref());
    let parent_session_id = wire
        .metadata
        .as_ref()
        .and_then(Value::as_object)
        .and_then(|metadata| metadata.get("parent_session_id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    AppSession {
        id: wire.id.clone(),
        title: wire.title.clone(),
        createdAt: wire.created_at.clone(),
        updatedAt: wire.updated_at.clone(),
        busy: wire.activity != "idle",
        mainTurnActive: wire.activity == "turn",
        pendingInteraction: wire.pending_interaction.clone().unwrap_or_default(),
        lastTurnReason: match wire.last_turn_outcome.as_deref() {
            Some("interrupted") => "cancelled".to_string(),
            Some(outcome) => outcome.to_string(),
            None => String::new(),
        },
        archived: wire.archived,
        archivedAt: wire.archived_at.clone().unwrap_or_default(),
        lastPrompt: wire.last_prompt.clone().unwrap_or_default(),
        cwd: wire.cwd.clone(),
        model: String::new(),
        usage: AppSessionUsage::default(),
        messageCount: 0.0,
        workspaceId: wire
            .workspace_id
            .clone()
            .filter(|id| !id.is_empty())
            .unwrap_or_default(),
        parentSessionId: parent_session_id,
        pullRequest: pull_request_json(wire),
        hostId: wire.host_id.clone().unwrap_or_default(),
        clientKind: wire.client_kind.clone().unwrap_or_default(),
        visibility: wire.visibility.clone().unwrap_or_default(),
        externalOwner: external_owner.unwrap_or_default(),
        worktree: wire
            .worktree
            .as_ref()
            .map(to_app_session_worktree)
            .unwrap_or_default(),
    }
}

fn session_json(session: &AppSession) -> Value {
    let pull_request = session.pullRequest.clone();
    let external_owner = session.externalOwner.clone();
    let mut object = Map::new();
    object.insert("id".to_string(), Value::String(session.id.clone()));
    object.insert("title".to_string(), Value::String(session.title.clone()));
    object.insert("createdAt".to_string(), Value::String(session.createdAt.clone()));
    object.insert("updatedAt".to_string(), Value::String(session.updatedAt.clone()));
    object.insert("busy".to_string(), Value::Bool(session.busy));
    object.insert("mainTurnActive".to_string(), Value::Bool(session.mainTurnActive));
    object.insert(
        "pendingInteraction".to_string(),
        Value::String(session.pendingInteraction.clone()),
    );
    object.insert("lastTurnReason".to_string(), Value::String(session.lastTurnReason.clone()));
    object.insert("archived".to_string(), Value::Bool(session.archived));
    object.insert("archivedAt".to_string(), Value::String(session.archivedAt.clone()));
    object.insert("lastPrompt".to_string(), Value::String(session.lastPrompt.clone()));
    object.insert("cwd".to_string(), Value::String(session.cwd.clone()));
    object.insert("model".to_string(), Value::String(session.model.clone()));
    object.insert(
        "usage".to_string(),
        json!({
            "inputTokens": session.usage.inputTokens,
            "outputTokens": session.usage.outputTokens,
            "cacheReadTokens": session.usage.cacheReadTokens,
            "cacheCreationTokens": session.usage.cacheCreationTokens,
            "totalCostUsd": session.usage.totalCostUsd,
            "contextTokens": session.usage.contextTokens,
            "contextLimit": session.usage.contextLimit,
            "turnCount": session.usage.turnCount,
        }),
    );
    object.insert("messageCount".to_string(), json!(session.messageCount));
    insert_optional(
        &mut object,
        "workspaceId",
        (!session.workspaceId.is_empty()).then(|| session.workspaceId.clone()),
    );
    insert_optional(
        &mut object,
        "parentSessionId",
        (!session.parentSessionId.is_empty()).then(|| session.parentSessionId.clone()),
    );
    object.insert("pullRequest".to_string(), pull_request);
    object.insert("hostId".to_string(), Value::String(session.hostId.clone()));
    object.insert("clientKind".to_string(), Value::String(session.clientKind.clone()));
    object.insert("visibility".to_string(), json!(session.visibility));
    if !external_owner.clientIdentity.is_empty() {
        object.insert("externalOwner".to_string(), external_owner_json(&external_owner));
    }
    if session.worktree != Default::default() {
        object.insert("worktree".to_string(), session_worktree_json(&session.worktree));
    }
    Value::Object(object)
}

fn worktree_base_json(base: &crate::packages::app_core::src::api::types::AppWorktreeBase) -> Value {
    json!({
        "ref": base.r#ref,
        "remote": base.remote,
        "commit": (!base.commit.is_empty()).then(|| base.commit.clone()),
    })
}

fn held_prompt_json(prompt: &AppWorktreeHeldPrompt) -> Value {
    let mut object = Map::new();
    object.insert("promptId".to_string(), Value::String(prompt.promptId.clone()));
    object.insert("kind".to_string(), Value::String(prompt.kind.clone()));
    object.insert("createdAt".to_string(), Value::String(prompt.createdAt.clone()));
    object.insert("content".to_string(), Value::Array(prompt.content.clone()));
    if !prompt.skill.name.is_empty() || !prompt.skill.path.is_empty() || !prompt.skill.args.is_empty() {
        object.insert(
            "skill".to_string(),
            json!({
                "name": prompt.skill.name,
                "path": (!prompt.skill.path.is_empty()).then(|| prompt.skill.path.clone()),
                "args": (!prompt.skill.args.is_empty()).then(|| prompt.skill.args.clone()),
            }),
        );    }
    if !prompt.skills.is_empty() {
        object.insert(
            "skills".to_string(),
            json!(prompt
                .skills
                .iter()
                .map(|skill| json!({
                    "name": skill.name,
                    "path": (!skill.path.is_empty()).then(|| skill.path.clone()),
                    "args": (!skill.args.is_empty()).then(|| skill.args.clone()),
                }))
                .collect::<Vec<Value>>()),
        );
    }
    if !prompt.metadata.is_null() {
        object.insert("metadata".to_string(), prompt.metadata.clone());
    }
    if !prompt.failure.is_null() {
        object.insert("failure".to_string(), prompt.failure.clone());
    }
    Value::Object(object)
}

fn session_worktree_json(worktree: &crate::packages::app_core::src::api::types::AppSessionWorktree) -> Value {
    let setup = &worktree.setup;
    let steps: Vec<Value> = setup
        .steps
        .iter()
        .map(|step| json!({
            "kind": step.kind,
            "state": step.state,
            "ref": step.r#ref,
            "command": step.command,
            "output": step.output,
            "timedOut": step.timedOut,
        }))
        .collect();
    let failure = json!({
        "kind": setup.failure.kind,
        "remoteRef": setup.failure.remoteRef,
        "conflictFiles": setup.failure.conflictFiles,
        "timeoutSeconds": setup.failure.timeoutSeconds,
    });
    let mut object = Map::new();
    insert_optional(&mut object, "path", (!worktree.path.is_empty()).then(|| worktree.path.clone()));
    insert_optional(&mut object, "branch", (!worktree.branch.is_empty()).then(|| worktree.branch.clone()));
    if worktree.base != Default::default() {
        object.insert("base".to_string(), worktree_base_json(&worktree.base));
    }
    insert_optional(
        &mut object,
        "includedLocalChanges",
        worktree.includedLocalChanges.then_some(true),
    );
    insert_optional(&mut object, "missing", worktree.missing.then_some(true));
    insert_optional(&mut object, "branchMissing", worktree.branchMissing.then_some(true));
    object.insert(
        "setup".to_string(),
        json!({
            "status": setup.status,
            "purpose": setup.purpose,
            "request": {
                "source_branch": setup.request.sourceBranch,
                "include_local_changes": setup.request.includeLocalChanges,
                "use_remote": setup.request.useRemote,
            },
            "steps": steps,
            "commandsRan": setup.commandsRan,
            "startedAt": setup.startedAt,
            "endedAt": (!setup.endedAt.is_empty()).then(|| setup.endedAt.clone()),
            "stoppedStep": (!setup.stoppedStep.is_empty()).then(|| setup.stoppedStep.clone()),
            "failure": failure,
        }),
    );
    if !worktree.heldPrompt.promptId.is_empty() {
        object.insert("heldPrompt".to_string(), held_prompt_json(&worktree.heldPrompt));
    }
    Value::Object(object)
}

pub fn to_app_worktree_setup_request(wire: &WireWorktreeSetupRequest) -> AppWorktreeSetupRequest {
    AppWorktreeSetupRequest {
        sourceBranch: wire.source_branch.clone(),
        includeLocalChanges: wire.include_local_changes.unwrap_or(false),
        useRemote: wire.use_remote.unwrap_or(false),
    }
}

pub fn to_wire_worktree_setup_request(app: &AppWorktreeSetupRequest) -> WireWorktreeSetupRequest {
    WireWorktreeSetupRequest {
        source_branch: app.sourceBranch.clone(),
        include_local_changes: Some(app.includeLocalChanges),
        use_remote: Some(app.useRemote),
    }
}

pub fn to_app_session_worktree(wire: &WireSessionWorktreeFrame) -> crate::packages::app_core::src::api::types::AppSessionWorktree {
    let setup = &wire.setup;
    let steps = setup
        .steps
        .iter()
        .map(|step| crate::packages::app_core::src::api::types::AppWorktreeSetupStep {
            kind: step.kind.as_str().to_string(),
            state: step.state.clone(),
            r#ref: step.r#ref.clone().unwrap_or_default(),
            command: step.command.clone().unwrap_or_default(),
            output: step.output.clone().unwrap_or_default(),
            timedOut: step.timed_out.unwrap_or(false),
        })
        .collect();
    let failure = match &setup.failure {
        Some(failure) => crate::packages::app_core::src::api::types::AppWorktreeSetupFailure {
            kind: Value::String(failure.kind.clone()),
            remoteRef: failure.remote_ref.clone().unwrap_or_default(),
            conflictFiles: failure.conflict_files.clone().unwrap_or_default(),
            timeoutSeconds: failure.timeout_seconds.unwrap_or(0.0),
        },
        None => Default::default(),
    };
    crate::packages::app_core::src::api::types::AppSessionWorktree {
        path: wire.path.clone().unwrap_or_default(),
        branch: wire.branch.clone().unwrap_or_default(),
        base: match &wire.base {
            None => Default::default(),
            Some(base) => crate::packages::app_core::src::api::types::AppWorktreeBase {
                r#ref: base.r#ref.clone(),
                remote: base.remote,
                commit: base.commit.clone().unwrap_or_default(),
            },
        },
        includedLocalChanges: wire.included_local_changes.unwrap_or(false),
        missing: wire.missing.unwrap_or(false),
        branchMissing: wire.branch_missing.unwrap_or(false),
        setup: crate::packages::app_core::src::api::types::AppWorktreeSetup {
            status: Value::String(setup.status.clone()),
            purpose: setup.purpose.clone(),
            request: to_app_worktree_setup_request(&setup.request),
            steps,
            commandsRan: setup.commands_ran,
            startedAt: setup.started_at.clone(),
            endedAt: setup.ended_at.clone().unwrap_or_default(),
            stoppedStep: match &setup.stopped_step {
                Some(kind) => kind.as_str().to_string(),
                None => String::new(),
            },
            failure,
        },
        heldPrompt: wire
            .held_prompt
            .as_ref()
            .map(to_app_worktree_held_prompt)
            .unwrap_or_default(),
    }
}

pub const SESSION_WORKTREE_ACTION_SEGMENTS: &[(&str, &str)] = &[
    ("retry", "retry"),
    ("cancel", "cancel"),
    ("useLocal", "use_local"),
    ("recreate", "recreate"),
];

/// `SESSION_WORKTREE_ACTION_SEGMENTS[action]`; `SessionWorktreeAction` is a
/// closed union in the TS, so every valid input has a segment.
pub fn session_worktree_action_segment(action: &str) -> &'static str {
    SESSION_WORKTREE_ACTION_SEGMENTS
        .iter()
        .find(|(key, _)| *key == action)
        .map(|(_, segment)| *segment)
        .unwrap_or("retry")
}

pub fn to_wire_session_worktree_retry(
    input: Option<&crate::packages::app_core::src::api::types::SessionWorktreeRetryInput>,
) -> Map<String, Value> {
    let mut body = Map::new();
    if let Some(input) = input {
        body.insert("include_local_changes".to_string(), Value::Bool(input.includeLocalChanges));
        body.insert("use_remote".to_string(), Value::Bool(input.useRemote));
    }
    body
}

// ---------------------------------------------------------------------------
// Worktrees
// ---------------------------------------------------------------------------

fn to_app_worktree_session_ref(wire: &WireWorktreeSessionRef) -> AppWorktreeSessionRef {
    AppWorktreeSessionRef {
        id: wire.id.clone(),
        title: wire.title.clone(),
        archived: wire.archived,
        busy: wire.busy,
    }
}

pub fn to_app_worktree(wire: &WireWorktree) -> AppWorktree {
    AppWorktree {
        path: wire.path.clone(),
        name: wire.name.clone(),
        repoRoot: wire.repo_root.clone(),
        workspaceId: wire.workspace_id.clone().unwrap_or_default(),
        workspaceName: wire.workspace_name.clone().unwrap_or_default(),
        branch: wire.branch.clone().unwrap_or_default(),
        origin: wire.origin.clone(),
        sizeBytes: wire.size_bytes.unwrap_or(0.0),
        sessions: wire.sessions.iter().map(to_app_worktree_session_ref).collect(),
    }
}

pub fn to_worktree_list(wire: &WireListWorktreesResponse) -> WorktreeList {
    WorktreeList {
        items: wire.items.iter().map(to_app_worktree).collect(),
        totalSizeBytes: wire.total_size_bytes.unwrap_or(0.0),
    }
}

pub fn to_app_worktree_risk(wire: &WireWorktreeRisk) -> AppWorktreeRisk {
    AppWorktreeRisk {
        path: wire.path.clone(),
        branch: wire.branch.clone().unwrap_or_default(),
        uncommittedFiles: wire.uncommitted_files,
        unpushedCommits: wire.unpushed_commits,
        sessions: wire.sessions.iter().map(to_app_worktree_session_ref).collect(),
    }
}

pub fn to_worktree_inspection(wire: &WireInspectWorktreesResponse) -> WorktreeInspection {
    let mut errors = Map::new();
    for (root, error) in &wire.errors {
        errors.insert(root.clone(), json!({ "code": error.code, "msg": error.msg }));
    }
    WorktreeInspection {
        items: wire.items.iter().map(to_app_worktree_risk).collect(),
        errors: Value::Object(errors),
    }
}

pub fn to_worktree_lookup(wire: &WireLookupWorktreeResponse) -> Option<WorktreeLookup> {
    let found = wire.worktree.as_ref()?;
    Some(WorktreeLookup {
        repoRoot: found.repo_root.clone(),
        branch: found.branch.clone().unwrap_or_default(),
        workspace: found.workspace.as_ref().map(to_app_workspace).unwrap_or_default(),
        sessionCount: found.session_count,
    })
}

pub fn to_workspace_git_branches(wire: &WireWorkspaceGitBranches) -> WorkspaceGitBranches {
    WorkspaceGitBranches {
        isRepo: wire.is_repo,
        headBranch: wire.head_branch.clone().unwrap_or_default(),
        dirty: wire.dirty,
        remotes: wire.remotes.clone(),
        branches: wire
            .branches
            .iter()
            .map(|branch| crate::packages::app_core::src::api::types::AppGitBranch {
                name: branch.name.clone(),
                committedAt: branch.committed_at.clone(),
                remoteRef: branch.remote_ref.clone().unwrap_or_default(),
                remote: branch.remote.clone().unwrap_or_default(),
                remoteSource: branch.remote_source.clone().unwrap_or_default(),
            })
            .collect(),
        worktreeUnavailableReason: match &wire.worktree_unavailable_reason {
            Some(reason) => Value::String(reason.as_str().to_string()),
            None => Value::Null,
        },
    }
}

pub fn to_delete_session_result(wire: &WireDeleteSessionResponse) -> DeleteSessionResult {
    let worktree = wire.worktree.as_ref().map(|worktree| {
        crate::packages::app_core::src::api::types::DeleteSessionWorktreeOutcome {
            outcome: worktree.outcome.clone(),
            branchDeleted: worktree.branch_deleted.unwrap_or(false),
            otherSessions: worktree.other_sessions.unwrap_or(0.0),
            reason: worktree.reason.clone().unwrap_or_default(),
            output: worktree.output.clone().unwrap_or_default(),
        }
    });
    DeleteSessionResult {
        deleted: json!(true),
        worktree: worktree.unwrap_or_default(),
    }
}

// ---------------------------------------------------------------------------
// Git status and pull requests
// ---------------------------------------------------------------------------

fn pull_request_summary_json(pull_request: &WirePullRequest) -> Value {
    json!({ "number": pull_request.number, "state": pull_request.state, "url": pull_request.url })
}

pub fn to_git_status_entry(wire: &WireGitStatusResult) -> GitStatusEntry {
    GitStatusEntry {
        branch: wire.branch.clone(),
        ahead: wire.ahead,
        behind: wire.behind,
        entries: Value::Object(
            wire.entries
                .iter()
                .map(|(path, status)| (path.clone(), Value::String(status.clone())))
                .collect(),
        ),
        additions: wire.additions,
        deletions: wire.deletions,
        pullRequest: match &wire.pullRequest {
            Some(pull_request) => pull_request
                .as_ref()
                .map(pull_request_summary_json)
                .unwrap_or(Value::Null),
            None => Value::Null,
        },
        upstream: wire.upstream.clone().unwrap_or_default(),
        head: wire.head.clone().unwrap_or_default(),
        detached: wire.detached.unwrap_or(false),
        statsError: wire.stats_error.clone().unwrap_or_default(),
        pullRequestStatus: wire
            .pull_request_status
            .as_ref()
            .map(|status| status.as_str().to_string())
            .unwrap_or_default(),
        pullRequestError: wire.pull_request_error.clone().unwrap_or_default(),
    }
}

fn git_status_entry_json(entry: &GitStatusEntry) -> Value {
    let mut object = Map::new();
    object.insert("branch".to_string(), Value::String(entry.branch.clone()));
    object.insert("ahead".to_string(), json!(entry.ahead));
    object.insert("behind".to_string(), json!(entry.behind));
    object.insert("entries".to_string(), entry.entries.clone());
    object.insert("additions".to_string(), json!(entry.additions));
    object.insert("deletions".to_string(), json!(entry.deletions));
    object.insert("pullRequest".to_string(), entry.pullRequest.clone());
    insert_optional(&mut object, "upstream", (!entry.upstream.is_empty()).then(|| entry.upstream.clone()));
    insert_optional(&mut object, "head", (!entry.head.is_empty()).then(|| entry.head.clone()));
    insert_optional(&mut object, "detached", entry.detached.then_some(true));
    insert_optional(&mut object, "statsError", (!entry.statsError.is_empty()).then(|| entry.statsError.clone()));
    insert_optional(
        &mut object,
        "pullRequestStatus",
        (!entry.pullRequestStatus.is_empty()).then(|| entry.pullRequestStatus.clone()),
    );
    insert_optional(
        &mut object,
        "pullRequestError",
        (!entry.pullRequestError.is_empty()).then(|| entry.pullRequestError.clone()),
    );
    Value::Object(object)
}

pub fn to_git_status_batch_result(wire: &WireGitStatusBatchResult) -> GitStatusBatchResult {
    let results: Map<String, Value> = wire
        .results
        .iter()
        .map(|(root, value)| (root.clone(), git_status_entry_json(&to_git_status_entry(value))))
        .collect();
    let errors: Map<String, Value> = wire
        .errors
        .iter()
        .map(|(root, error)| (root.clone(), json!({ "code": error.code, "msg": error.msg })))
        .collect();
    GitStatusBatchResult {
        results: Value::Object(results),
        errors: Value::Object(errors),
    }
}

pub fn to_pull_request_result(data: Option<&WirePullRequest>, details: &Value) -> PullRequestResult {
    let lookup = details.as_object();
    PullRequestResult {
        pullRequest: match data {
            Some(data) => pull_request_summary_json(data),
            None => Value::Null,
        },
        status: lookup
            .and_then(|lookup| lookup.get("pull_request_status"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        error: lookup
            .and_then(|lookup| lookup.get("pull_request_error"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    }
}

pub fn to_pull_request_batch_result(wire: &WirePullRequestBatchResult) -> PullRequestBatchResult {
    let mut results = Map::new();
    for (root, value) in &wire.results {
        results.insert(
            root.clone(),
            match value {
                Some(pull_request) => pull_request_summary_json(pull_request),
                None => Value::Null,
            },
        );
    }
    let mut statuses = Map::new();
    if let Some(wire_statuses) = &wire.statuses {
        for (root, lookup) in wire_statuses {
            statuses.insert(
                root.clone(),
                json!({
                    "status": lookup.pull_request_status.as_str(),
                    "error": lookup.pull_request_error,
                }),
            );
        }
    }
    let errors: Map<String, Value> = wire
        .errors
        .iter()
        .map(|(root, error)| (root.clone(), json!({ "code": error.code, "msg": error.msg })))
        .collect();
    PullRequestBatchResult {
        results: Value::Object(results),
        statuses: Value::Object(statuses),
        errors: Value::Object(errors),
    }
}

// ---------------------------------------------------------------------------
// Workspaces and managed worktrees
// ---------------------------------------------------------------------------

pub fn to_app_workspace(wire: &WireWorkspace) -> AppWorkspace {
    AppWorkspace {
        id: wire.id.clone(),
        root: wire.root.clone(),
        hostId: wire.host_id.clone().unwrap_or_default(),
        name: wire.name.clone(),
        kind: wire.kind.clone(),
        additionalDirs: wire.additional_dirs.clone(),
        lastOpenedAt: wire.last_opened_at.clone().unwrap_or_default(),
        sessionCount: wire.session_count,
        clientKind: wire.client_kind.clone().unwrap_or_default(),
        visibility: wire.visibility.clone().unwrap_or_default(),
    }
}

fn workspace_json(workspace: &AppWorkspace) -> Value {
    let mut object = Map::new();
    object.insert("id".to_string(), Value::String(workspace.id.clone()));
    object.insert("root".to_string(), Value::String(workspace.root.clone()));
    insert_optional(&mut object, "hostId", (!workspace.hostId.is_empty()).then(|| workspace.hostId.clone()));
    object.insert("name".to_string(), Value::String(workspace.name.clone()));
    object.insert("kind".to_string(), Value::String(workspace.kind.clone()));
    object.insert("additionalDirs".to_string(), json!(workspace.additionalDirs));
    insert_optional(
        &mut object,
        "lastOpenedAt",
        (!workspace.lastOpenedAt.is_empty()).then(|| workspace.lastOpenedAt.clone()),
    );
    object.insert("sessionCount".to_string(), json!(workspace.sessionCount));
    insert_optional(
        &mut object,
        "clientKind",
        (!workspace.clientKind.is_empty()).then(|| workspace.clientKind.clone()),
    );
    insert_optional(
        &mut object,
        "visibility",
        (!workspace.visibility.is_empty()).then(|| json!(workspace.visibility)),
    );
    Value::Object(object)
}

pub fn to_app_worktree_managed(wire: &WireWorktreeManaged) -> AppWorktreeManaged {
    AppWorktreeManaged {
        path: wire.path.clone(),
        name: wire.name.clone(),
        head: wire.head.clone().unwrap_or_default(),
        branch: wire.branch.clone().unwrap_or_default(),
        missing: wire.missing,
        managed: wire.managed,
    }
}

pub fn to_app_worktree_listing(wire: &WireWorktreeListing) -> AppWorktreeListing {
    AppWorktreeListing {
        repoRoot: wire.repo_root.clone(),
        currentCheckoutRoot: wire.current_checkout_root.clone(),
        bare: wire.bare,
        repoBranch: wire.repo_branch.clone().unwrap_or_default(),
        repoHead: wire.repo_head.clone().unwrap_or_default(),
        worktrees: wire.worktrees.iter().map(to_app_worktree_managed).collect(),
    }
}

pub fn to_app_created_worktree(
    wire: &WireCreatedWorktree,
) -> crate::packages::app_core::src::api::types::AppCreatedWorktree {
    crate::packages::app_core::src::api::types::AppCreatedWorktree {
        worktree: to_app_worktree_managed(&wire.worktree),
        repoRoot: wire.repo_root.clone(),
        sourceRoot: wire.source_root.clone(),
        cwd: wire.cwd.clone(),
        cwdFallback: wire.cwd_fallback,
        copiedFiles: wire.copied_files.clone(),
        sourceDirty: wire.source_dirty,
    }
}

pub fn to_app_worktree_removal_check(wire: &WireWorktreeRemovalCheck) -> AppWorktreeRemovalCheck {
    AppWorktreeRemovalCheck {
        path: wire.path.clone(),
        missing: wire.missing,
        branch: wire.branch.clone().unwrap_or_default(),
        uncommittedFiles: wire.uncommitted_files,
        uniqueCommits: wire.unique_commits,
        openSessionIds: wire.open_session_ids.clone(),
        closedSessionCount: wire.closed_session_count,
        hasSubmodules: wire.has_submodules.unwrap_or(false),
        locked: wire.locked.unwrap_or(false),
    }
}

// ---------------------------------------------------------------------------
// Message content
// ---------------------------------------------------------------------------

fn to_app_image_source(wire: &WireImageSource) -> Value {
    match wire {
        WireImageSource::Base64 { media_type, data } => {
            json!({ "kind": "base64", "mediaType": media_type, "data": data })
        }
        WireImageSource::File { file_id } => json!({ "kind": "file", "fileId": file_id }),
        WireImageSource::SessionMedia { file_id } => {
            json!({ "kind": "sessionMedia", "fileId": file_id })
        }
        WireImageSource::Url { url } => json!({ "kind": "url", "url": url }),
    }
}

fn wire_content_json(wire: &WireMessageContent) -> Value {
    match wire {
        WireMessageContent::Text { text } => json!({ "type": "text", "text": text }),
        WireMessageContent::ToolUse { tool_call_id, tool_name, input } => json!({
            "type": "tool_use",
            "tool_call_id": tool_call_id,
            "tool_name": tool_name,
            "input": input,
        }),
        WireMessageContent::ToolResult { tool_call_id, output, is_error } => json!({
            "type": "tool_result",
            "tool_call_id": tool_call_id,
            "output": output,
            "is_error": is_error,
        }),
        WireMessageContent::Image { source, name } => {
            json!({ "type": "image", "source": to_app_image_source(source), "name": name })
        }
        WireMessageContent::Video { source, name } => {
            json!({ "type": "video", "source": to_app_image_source(source), "name": name })
        }
        WireMessageContent::File { file_id, name, media_type, size } => json!({
            "type": "file",
            "file_id": file_id,
            "name": name,
            "media_type": media_type,
            "size": size,
        }),
        WireMessageContent::Thinking { thinking, signature } => {
            json!({ "type": "thinking", "thinking": thinking, "signature": signature })
        }
    }
}

pub fn to_app_prompt_content(wire: &WireMessageContent) -> AppMessageContent {
    match wire {
        WireMessageContent::Text { text } => json!({ "type": "text", "text": text }),
        WireMessageContent::Image { source, name } => {
            let mut object = Map::new();
            object.insert("type".to_string(), Value::String("image".to_string()));
            object.insert("source".to_string(), to_app_image_source(source));
            insert_optional(&mut object, "name", name.clone());
            Value::Object(object)
        }
        WireMessageContent::Video { source, name } => {
            let mut object = Map::new();
            object.insert("type".to_string(), Value::String("video".to_string()));
            object.insert("source".to_string(), to_app_image_source(source));
            insert_optional(&mut object, "name", name.clone());
            Value::Object(object)
        }
        WireMessageContent::File { file_id, name, media_type, size } => json!({
            "type": "file",
            "fileId": file_id,
            "name": name,
            "mediaType": media_type,
            "size": size,
        }),
        WireMessageContent::ToolUse { .. }
        | WireMessageContent::ToolResult { .. }
        | WireMessageContent::Thinking { .. } => {
            json!({ "type": "unknown", "raw": wire_content_json(wire) })
        }
    }
}

pub fn to_app_worktree_held_prompt(wire: &WireWorktreeHeldPrompt) -> AppWorktreeHeldPrompt {
    AppWorktreeHeldPrompt {
        promptId: wire.prompt_id.clone(),
        kind: wire.kind.clone(),
        createdAt: wire.created_at.clone(),
        content: wire.content.iter().map(to_app_prompt_content).collect(),
        skill: wire
            .skill
            .as_ref()
            .map(|skill| crate::packages::app_core::src::api::types::AppSkillRef {
                name: skill.name.clone(),
                path: skill.path.clone().unwrap_or_default(),
                args: skill.args.clone().unwrap_or_default(),
            })
            .unwrap_or_default(),
        skills: wire
            .skills
            .clone()
            .unwrap_or_default()
            .iter()
            .map(|skill| crate::packages::app_core::src::api::types::AppSkillRef {
                name: skill.name.clone(),
                path: skill.path.clone().unwrap_or_default(),
                args: skill.args.clone().unwrap_or_default(),
            })
            .collect(),
        metadata: wire.metadata.clone().unwrap_or(Value::Null),
        failure: match &wire.failure {
            Some(failure) => json!({ "code": failure.code, "msg": failure.msg }),
            None => Value::Null,
        },
    }
}

fn app_content_record(content: &AppMessageContent) -> Option<&Map<String, Value>> {
    content.as_object()
}

fn app_content_type<'a>(content: &'a AppMessageContent) -> &'a str {
    app_content_record(content)
        .and_then(|record| record.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn app_field<'a>(content: &'a AppMessageContent, key: &str) -> Option<&'a Value> {
    app_content_record(content).and_then(|record| record.get(key))
}

fn app_string_field(content: &AppMessageContent, key: &str) -> String {
    app_field(content, key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn image_source_to_wire(source: Option<&Value>) -> WireImageSource {
    let Some(source) = source.and_then(Value::as_object) else {
        return WireImageSource::Url { url: String::new() };
    };
    let string = |key: &str| {
        source
            .get(key)
            .or_else(|| match key { "mediaType" => source.get("media_type"), "fileId" => source.get("file_id"), _ => None })
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    match source.get("kind").and_then(Value::as_str) {
        Some("base64") => WireImageSource::Base64 { media_type: string("mediaType"), data: string("data") },
        Some("file") => WireImageSource::File { file_id: string("fileId") },
        Some("sessionMedia" | "session_media") => WireImageSource::SessionMedia { file_id: string("fileId") },
        _ => WireImageSource::Url { url: string("url") },
    }
}

fn wire_content_from_raw(raw: &Value) -> WireMessageContent {
    let record = raw.as_object();
    let string = |key: &str| {
        record
            .and_then(|record| record.get(key))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let opt_string = |key: &str| {
        record
            .and_then(|record| record.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let value = |key: &str| {
        record
            .and_then(|record| record.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    };
    match record.and_then(|record| record.get("type")).and_then(Value::as_str) {
        Some("text") => WireMessageContent::Text { text: string("text") },
        Some("tool_use") => WireMessageContent::ToolUse {
            tool_call_id: string("tool_call_id"),
            tool_name: string("tool_name"),
            input: value("input"),
        },
        Some("tool_result") => WireMessageContent::ToolResult {
            tool_call_id: string("tool_call_id"),
            output: value("output"),
            is_error: record
                .and_then(|record| record.get("is_error"))
                .and_then(Value::as_bool),
        },
        Some("image") => WireMessageContent::Image {
            source: image_source_to_wire(record.and_then(|record| record.get("source"))),
            name: opt_string("name"),
        },
        Some("video") => WireMessageContent::Video {
            source: image_source_to_wire(record.and_then(|record| record.get("source"))),
            name: opt_string("name"),
        },
        Some("file") => WireMessageContent::File {
            file_id: string("file_id"),
            name: string("name"),
            media_type: string("media_type"),
            size: record
                .and_then(|record| record.get("size"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
        },
        Some("thinking") => WireMessageContent::Thinking {
            thinking: string("thinking"),
            signature: opt_string("signature"),
        },
        _ => WireMessageContent::Text { text: String::new() },
    }
}

pub fn to_wire_message_content(app: &AppMessageContent) -> WireMessageContent {
    match app_content_type(app) {
        "text" => WireMessageContent::Text { text: app_string_field(app, "text") },
        "toolUse" => WireMessageContent::ToolUse {
            tool_call_id: app_string_field(app, "toolCallId"),
            tool_name: app_string_field(app, "toolName"),
            input: app_field(app, "input").cloned().unwrap_or(Value::Null),
        },
        "toolResult" => WireMessageContent::ToolResult {
            tool_call_id: app_string_field(app, "toolCallId"),
            output: app_field(app, "output").cloned().unwrap_or(Value::Null),
            is_error: app_field(app, "isError").and_then(Value::as_bool),
        },
        "image" | "video" => {
            let source = image_source_to_wire(app_field(app, "source"));
            let name = app_field(app, "name").and_then(Value::as_str).map(str::to_string);
            if app_content_type(app) == "image" {
                WireMessageContent::Image { source, name }
            } else {
                WireMessageContent::Video { source, name }
            }
        }
        "file" => WireMessageContent::File {
            file_id: app_string_field(app, "fileId"),
            name: app_string_field(app, "name"),
            media_type: app_string_field(app, "mediaType"),
            size: app_field(app, "size").and_then(Value::as_f64).unwrap_or(0.0),
        },
        "thinking" => {
            let signature = app_field(app, "signature")
                .and_then(Value::as_str)
                .map(str::to_string);
            WireMessageContent::Thinking {
                thinking: app_string_field(app, "thinking"),
                signature,
            }
        }
        _ => {
            // `unknown`: `raw as WireMessageContent`.
            let raw = app_field(app, "raw").cloned().unwrap_or(Value::Null);
            wire_content_from_raw(&raw)
        }
    }
}

pub fn to_wire_prompt_submission(input: &PromptSubmission) -> WirePromptSubmission {
    let content = input.content.iter().map(to_wire_message_content).collect();
    let skills: Vec<crate::packages::app_core::src::api::daemon::wire::WirePromptSkill> = input
        .skills
        .iter()
        .map(|skill| crate::packages::app_core::src::api::daemon::wire::WirePromptSkill {
            name: skill.name.clone(),
            args: (!skill.args.is_empty()).then(|| skill.args.clone()),
        })
        .collect();
    WirePromptSubmission {
        prompt_id: (!input.promptId.is_empty()).then(|| input.promptId.clone()),
        content,
        metadata: (!input.metadata.is_null()).then(|| input.metadata.clone()),
        agent_id: (!input.agentId.is_empty()).then(|| input.agentId.clone()),
        model: (!input.model.is_empty()).then(|| input.model.clone()),
        thinking: match &input.thinking {
            Value::String(text) if !text.is_empty() => Some(text.clone()),
            _ => None,
        },
        permission_mode: (!input.permissionMode.is_empty()).then(|| input.permissionMode.clone()),
        plan_mode: Some(input.planMode),
        swarm_mode: Some(input.swarmMode),
        tower_mode: None,
        goal_objective: (!input.goalObjective.is_empty()).then(|| input.goalObjective.clone()),
        goal_completion_criterion: (!input.goalCompletionCriterion.is_empty())
            .then(|| input.goalCompletionCriterion.clone()),
        goal_control: (!input.goalControl.is_empty()).then(|| input.goalControl.clone()),
        skills: Some(skills),
    }
}

pub fn to_app_queued_input(wire: &WireQueuedInput) -> AppQueuedInput {
    AppQueuedInput {
        promptId: wire.prompt_id.clone(),
        content: wire
            .content
            .as_ref()
            .map(|items| items.iter().map(to_app_prompt_content).collect())
            .unwrap_or_default(),
        skills: wire.skills.as_ref().map(|skills| {
            skills
                .iter()
                .map(|skill| AppSkillRef {
                    name: skill.name.clone(),
                    path: skill.path.clone().unwrap_or_default(),
                    args: skill.args.clone().unwrap_or_default(),
                })
                .collect()
        }),
        clientMetadata: wire.client_metadata.clone(),
        createdAt: wire.created_at.clone(),
    }
}

pub fn to_wire_approval_response(input: &ApprovalResponse) -> WireApprovalResponse {
    WireApprovalResponse {
        decision: input.decision.clone(),
        scope: input
            .scope
            .as_str()
            .filter(|scope| !scope.is_empty())
            .map(str::to_string),
        feedback: (!input.feedback.is_empty()).then(|| input.feedback.clone()),
        selected_label: (!input.selectedLabel.is_empty()).then(|| input.selectedLabel.clone()),
    }
}

// ---------------------------------------------------------------------------
// Interactions
// ---------------------------------------------------------------------------

fn to_app_question_option(wire: &WireQuestionOption) -> QuestionOption {
    QuestionOption {
        id: wire.id.clone(),
        label: wire.label.clone(),
        description: wire.description.clone().unwrap_or_default(),
    }
}

fn to_app_question_item(wire: &WireQuestionItem) -> QuestionItem {
    QuestionItem {
        id: wire.id.clone(),
        question: wire.question.clone(),
        header: wire.header.clone().unwrap_or_default(),
        body: wire.body.clone().unwrap_or_default(),
        options: wire.options.iter().map(to_app_question_option).collect(),
        multiSelect: wire.multi_select.unwrap_or(false),
        allowOther: wire.allow_other.unwrap_or(false),
        otherLabel: wire.other_label.clone().unwrap_or_default(),
        otherDescription: wire.other_description.clone().unwrap_or_default(),
    }
}

fn question_item_json(item: &QuestionItem) -> Value {
    let mut object = Map::new();
    object.insert("id".to_string(), Value::String(item.id.clone()));
    object.insert("question".to_string(), Value::String(item.question.clone()));
    insert_optional(&mut object, "header", (!item.header.is_empty()).then(|| item.header.clone()));
    insert_optional(&mut object, "body", (!item.body.is_empty()).then(|| item.body.clone()));
    object.insert(
        "options".to_string(),
        json!(item
            .options
            .iter()
            .map(|option| {
                let mut option_object = Map::new();
                option_object.insert("id".to_string(), Value::String(option.id.clone()));
                option_object.insert("label".to_string(), Value::String(option.label.clone()));
                insert_optional(
                    &mut option_object,
                    "description",
                    (!option.description.is_empty()).then(|| option.description.clone()),
                );
                Value::Object(option_object)
            })
            .collect::<Vec<Value>>()),
    );
    insert_optional(&mut object, "multiSelect", item.multiSelect.then_some(true));
    insert_optional(&mut object, "allowOther", item.allowOther.then_some(true));
    insert_optional(&mut object, "otherLabel", (!item.otherLabel.is_empty()).then(|| item.otherLabel.clone()));
    insert_optional(
        &mut object,
        "otherDescription",
        (!item.otherDescription.is_empty()).then(|| item.otherDescription.clone()),
    );
    Value::Object(object)
}

pub fn to_app_interaction_event(interaction: &WireInteraction) -> AppEvent {
    let (session_id, agent_id, interaction_id, status, outcome, tool_call_id) = match interaction {
        WireInteraction::Approval(base) => (
            &base.session_id,
            &base.agent_id,
            &base.interaction_id,
            &base.status,
            &base.outcome,
            &base.tool_call_id,
        ),
        WireInteraction::Question(base) => (
            &base.session_id,
            &base.agent_id,
            &base.interaction_id,
            &base.status,
            &base.outcome,
            &base.tool_call_id,
        ),
    };
    let kind = match interaction {
        WireInteraction::Approval(_) => "approval",
        WireInteraction::Question(_) => "question",
    };
    if status == "ended" {
        let response = match interaction {
            WireInteraction::Approval(base) => base.response.as_ref(),
            WireInteraction::Question(_) => None,
        };
        let mut object = Map::new();
        object.insert("type".to_string(), Value::String("interactionEnded".to_string()));
        object.insert("sessionId".to_string(), Value::String(session_id.clone()));
        object.insert("interactionId".to_string(), Value::String(interaction_id.clone()));
        object.insert("kind".to_string(), Value::String(kind.to_string()));
        object.insert(
            "outcome".to_string(),
            Value::String(outcome.clone().unwrap_or_else(|| "cancelled".to_string())),
        );
        insert_optional(&mut object, "feedback", response.and_then(|response| response.feedback.clone()));
        insert_optional(
            &mut object,
            "selectedLabel",
            response.and_then(|response| response.selected_label.clone()),
        );
        return Value::Object(object);
    }
    match interaction {
        WireInteraction::Approval(base) => {
            let mut approval = Map::new();
            approval.insert("approvalId".to_string(), Value::String(interaction_id.clone()));
            approval.insert("sessionId".to_string(), Value::String(session_id.clone()));
            approval.insert("agentId".to_string(), Value::String(agent_id.clone()));
            approval.insert(
                "toolCallId".to_string(),
                Value::String(tool_call_id.clone().unwrap_or_else(|| interaction_id.clone())),
            );
            approval.insert("toolName".to_string(), Value::String(base.request.tool_name.clone()));
            approval.insert("action".to_string(), Value::String(base.request.action.clone()));
            approval.insert(
                "display".to_string(),
                base.request.tool_input_display.clone().unwrap_or(Value::Null),
            );
            json!({
                "type": "approvalRequested",
                "sessionId": session_id,
                "approval": Value::Object(approval),
            })
        }
        WireInteraction::Question(base) => {
            let questions: Vec<Value> = base
                .request
                .questions
                .iter()
                .map(|item| question_item_json(&to_app_question_item(item)))
                .collect();
            let mut question = Map::new();
            question.insert("questionId".to_string(), Value::String(interaction_id.clone()));
            question.insert("sessionId".to_string(), Value::String(session_id.clone()));
            question.insert("agentId".to_string(), Value::String(agent_id.clone()));
            if let Some(tool_call_id) = tool_call_id {
                question.insert("toolCallId".to_string(), Value::String(tool_call_id.clone()));
            }
            question.insert("questions".to_string(), Value::Array(questions));
            json!({
                "type": "questionRequested",
                "sessionId": session_id,
                "question": Value::Object(question),
            })
        }
    }
}

/// `toWireQuestionAnswer`: the app union (camelCase) to the wire union.
fn to_wire_question_answer(
    app: &crate::packages::app_core::src::api::types::QuestionAnswer,
) -> crate::packages::app_core::src::api::daemon::wire::WireQuestionAnswer {
    use crate::packages::app_core::src::api::daemon::wire::WireQuestionAnswer;
    let record = app.as_object();
    let strings = |key: &str| {
        record
            .and_then(|record| record.get(key))
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default()
    };
    let string = |key: &str| {
        record
            .and_then(|record| record.get(key))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    match record.and_then(|record| record.get("kind")).and_then(Value::as_str) {
        Some("single") => WireQuestionAnswer::Single { option_id: string("optionId") },
        Some("multi") => WireQuestionAnswer::Multi { option_ids: strings("optionIds") },
        Some("other") => WireQuestionAnswer::Other { text: string("text") },
        Some("multiWithOther") => WireQuestionAnswer::MultiWithOther {
            option_ids: strings("optionIds"),
            other_text: string("otherText"),
        },
        _ => WireQuestionAnswer::Skipped,
    }
}

pub fn to_wire_question_response(input: &QuestionResponse) -> WireQuestionResponse {
    let mut answers = HashMap::new();
    if let Some(record) = input.answers.as_object() {
        for (question_id, answer) in record {
            answers.insert(question_id.clone(), to_wire_question_answer(answer));
        }
    }
    WireQuestionResponse {
        answers,
        method: (!input.method.is_empty()).then(|| input.method.clone()),
        note: (!input.note.is_empty()).then(|| input.note.clone()),
    }
}

// ---------------------------------------------------------------------------
// Tasks and filesystem entries
// ---------------------------------------------------------------------------

pub fn to_session_task(wire: &WireTaskState) -> SessionTask {
    SessionTask {
        taskId: wire.task_id.clone(),
        kind: wire.kind.clone(),
        state: if wire.status == "running" {
            "running".to_string()
        } else {
            wire.outcome.clone().unwrap_or_else(|| "lost".to_string())
        },
        phase: wire.phase.clone().unwrap_or_default(),
        detached: wire.detached,
        description: wire.description.clone().unwrap_or_default(),
        agentId: wire.child_agent_id.clone().unwrap_or_default(),
        parentToolCallId: wire.parent_tool_call_id.clone().unwrap_or_default(),
        swarmIndex: wire.swarm_index.unwrap_or(0.0),
        command: wire.command.clone().unwrap_or_default(),
        startedAt: wire.started_at.clone().unwrap_or_default(),
        endedAt: wire.ended_at.clone().unwrap_or_default(),
        resultSummary: wire.result_summary.clone().unwrap_or_default(),
        stateReason: wire.state_reason.clone().unwrap_or_default(),
        model: wire.model.clone().unwrap_or_default(),
        thinkingEffort: wire.thinking.clone().unwrap_or_default(),
    }
}

pub fn to_app_fs_entry(wire: &WireFsEntry) -> FsEntry {
    FsEntry {
        path: wire.path.clone(),
        name: wire.name.clone(),
        kind: wire.kind.as_str().to_string(),
        size: wire.size.unwrap_or(0.0),
        modifiedAt: wire.modified_at.clone(),
        etag: wire.etag.clone().unwrap_or_default(),
        mime: wire.mime.clone().unwrap_or_default(),
        languageId: wire.language_id.clone().unwrap_or_default(),
        isBinary: wire.is_binary.unwrap_or(false),
        isDirectory: wire.is_directory.unwrap_or(false),
        isSymlinkTo: wire.is_symlink_to.clone().unwrap_or_default(),
        gitStatus: wire.git_status.clone().unwrap_or_default(),
        childCount: wire.child_count.unwrap_or(0.0),
    }
}

// ---------------------------------------------------------------------------
// Session rating
// ---------------------------------------------------------------------------

pub fn to_app_session_rating_offer(result: &WireSessionRatingResult) -> Option<AppSessionRatingOffer> {
    result.appearance.as_ref().map(|appearance| AppSessionRatingOffer {
        appearanceId: appearance.id.clone(),
        survey: appearance.survey.clone(),
    })
}

pub fn to_wire_session_rating_report(report: &AppSessionRatingReport) -> WireSessionRatingReport {
    let record = report.as_object();
    let field = |key: &str| {
        record
            .and_then(|record| record.get(key))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let appearance_id = field("appearanceId");
    match field("op").as_str() {
        "respond" => WireSessionRatingReport::Respond { appearance_id, response: field("response") },
        "abandon" => WireSessionRatingReport::Abandon { appearance_id },
        _ => WireSessionRatingReport::Shown { appearance_id },
    }
}

// ---------------------------------------------------------------------------
// Agent state and goals
// ---------------------------------------------------------------------------

pub fn to_app_agent_state(state: &WireAgentState) -> AppAgentState {
    let spec_goal = state.spec_goal.as_ref();
    AppAgentState {
        status: state.status.clone(),
        compacting: state.compacting,
        compactingStartedAt: state
            .compacting_started_at
            .as_ref()
            .map(|started_at| parse_iso_millis(started_at))
            .unwrap_or(0.0),
        pendingCompaction: state.pending_compaction.as_ref().map(|pending| PendingCompaction {
            promptId: pending.prompt_id.clone(),
            instruction: pending.instruction.clone(),
        }),
        model: state.model.clone().unwrap_or_default(),
        thinking: state.thinking.clone().unwrap_or_default(),
        permissionMode: state.permission_mode.clone().unwrap_or_default(),
        planMode: state.plan_mode,
        planModeAvailable: state.plan_mode_available,
        specMode: state.spec_mode.unwrap_or(false),
        specGoal: match spec_goal {
            Some(spec_goal) => json!({ "phase": spec_goal.phase, "round": spec_goal.round }),
            None => Value::Null,
        },
        phase: spec_goal.map(|spec_goal| spec_goal.phase.clone()).unwrap_or_default(),
        round: spec_goal.map(|spec_goal| spec_goal.round).unwrap_or(0.0),
        swarmMode: state.swarm_mode,
        swarmModeAvailable: state.swarm_mode_available,
        helloWorldMode: state.hello_world_mode.unwrap_or(false),
        towerMode: state.tower_mode,
        towerModeAvailable: state.tower_mode_available,
        goalModeAvailable: state.goal_mode_available,
        profileRevision: state.profile_revision.unwrap_or(0.0),
    }
}

/// `Date.parse(iso)` in milliseconds. The TS keeps `NaN` for an unparseable
/// value; Rust has no `NaN` slot in the ported struct, so it uses `0.0`.
pub fn parse_iso_millis(value: &str) -> f64 {
    match parse_rfc3339_millis(value) {
        Some(millis) => millis,
        None => 0.0,
    }
}

fn parse_rfc3339_millis(value: &str) -> Option<f64> {
    let bytes = value.as_bytes();
    if bytes.len() < 19 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let number = |start: usize, end: usize| -> Option<i64> {
        let slice = value.get(start..end)?;
        if !slice.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        slice.parse::<i64>().ok()
    };
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut fraction_millis = 0.0;
    let mut index = 19;
    if bytes.get(index) == Some(&b'.') {
        let start = index + 1;
        let mut end = start;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        let mut digits = value.get(start..end)?.to_string();
        digits.truncate(3);
        while digits.len() < 3 {
            digits.push('0');
        }
        fraction_millis = digits.parse().ok()?;
        index = end;
    }
    let mut offset_seconds = 0i64;
    match bytes.get(index) {
        Some(b'Z') | Some(b'z') | None => {}
        Some(&sign @ (b'+' | b'-')) => {
            let offset_hour = number(index + 1, index + 3)?;
            let offset_minute = if bytes.get(index + 3) == Some(&b':') {
                number(index + 4, index + 6)?
            } else {
                number(index + 3, index + 5).unwrap_or(0)
            };
            let magnitude = offset_hour * 3600 + offset_minute * 60;
            offset_seconds = if sign == b'+' { magnitude } else { -magnitude };
        }
        _ => return None,
    }
    let days = days_from_civil(year, month, day);
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - offset_seconds;
    Some(seconds as f64 * 1000.0 + fraction_millis)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn to_app_goal(snapshot: &Value) -> Option<AppGoal> {
    let source = snapshot.as_object()?;
    let status = record_string(source, "status")?;
    if !matches!(status.as_str(), "active" | "paused" | "blocked" | "complete") {
        return None;
    }
    let empty_budget = Map::new();
    let budget = source
        .get("budget")
        .and_then(Value::as_object)
        .unwrap_or(&empty_budget);
    let budget_number = |camel: &str, snake: &str| {
        record_nullable_number(budget, camel).or_else(|| record_nullable_number(budget, snake))
    };
    Some(AppGoal {
        goalId: record_string(source, "goalId")
            .or_else(|| record_string(source, "goal_id"))
            .unwrap_or_else(|| "goal".to_string()),
        objective: record_string(source, "objective").unwrap_or_default(),
        completionCriterion: record_string(source, "completionCriterion")
            .or_else(|| record_string(source, "completion_criterion"))
            .unwrap_or_default(),
        status,
        turnsUsed: record_number(source, "turnsUsed")
            .or_else(|| record_number(source, "turns_used"))
            .unwrap_or(0.0),
        tokensUsed: record_number(source, "tokensUsed")
            .or_else(|| record_number(source, "tokens_used"))
            .unwrap_or(0.0),
        wallClockMs: record_number(source, "wallClockMs")
            .or_else(|| record_number(source, "wall_clock_ms"))
            .unwrap_or(0.0),
        terminalReason: record_string(source, "terminalReason")
            .or_else(|| record_string(source, "terminal_reason"))
            .unwrap_or_default(),
        budget: Value::Null,
        tokenBudget: opt_f64_value(budget_number("tokenBudget", "token_budget")),
        remainingTokens: opt_f64_value(budget_number("remainingTokens", "remaining_tokens")),
        turnBudget: opt_f64_value(budget_number("turnBudget", "turn_budget")),
        remainingTurns: opt_f64_value(budget_number("remainingTurns", "remaining_turns")),
        wallClockBudgetMs: opt_f64_value(budget_number("wallClockBudgetMs", "wall_clock_budget_ms")),
        remainingWallClockMs: opt_f64_value(budget_number("remainingWallClockMs", "remaining_wall_clock_ms")),
        overBudget: record_bool(budget, "overBudget") == Some(true)
            || record_bool(budget, "over_budget") == Some(true),
    })
}

pub fn to_app_goal_judge(judge: &Value) -> Option<AppGoalJudge> {
    let source = judge.as_object()?;
    let phase = record_string(source, "phase")?;
    let mode = record_string(source, "mode")?;
    if !matches!(phase.as_str(), "started" | "completed") || !matches!(mode.as_str(), "checkin" | "completion") {
        return None;
    }
    Some(AppGoalJudge {
        phase,
        mode,
        path: record_string(source, "path")
            .filter(|path| path == "subagent" || path == "transcript")
            .unwrap_or_default(),
        ok: record_bool(source, "ok").unwrap_or(false),
        impossible: record_bool(source, "impossible").unwrap_or(false),
        reason: record_string(source, "reason").unwrap_or_default(),
        agentId: record_string(source, "agent_id")
            .or_else(|| record_string(source, "agentId"))
            .unwrap_or_default(),
    })
}

pub fn to_app_upcoming_goals(queue: &Value) -> Vec<AppUpcomingGoal> {
    let Some(goals) = queue
        .as_object()
        .and_then(|queue| queue.get("goals"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut mapped = Vec::new();
    for entry in goals {
        let Some(source) = entry.as_object() else {
            continue;
        };
        let Some(id) = record_string(source, "id") else {
            continue;
        };
        let Some(objective) = record_string(source, "objective") else {
            continue;
        };
        mapped.push(AppUpcomingGoal {
            id,
            objective,
            completionCriterion: record_string(source, "completionCriterion")
                .or_else(|| record_string(source, "completion_criterion"))
                .unwrap_or_default(),
            createdAt: record_string(source, "createdAt")
                .or_else(|| record_string(source, "created_at"))
                .unwrap_or_default(),
            updatedAt: record_string(source, "updatedAt")
                .or_else(|| record_string(source, "updated_at"))
                .unwrap_or_default(),
        });
    }
    mapped
}

// ---------------------------------------------------------------------------
// Capabilities and plugins
// ---------------------------------------------------------------------------

pub fn to_app_capability_install_progress(
    wire: &WireCapabilityInstallProgress,
) -> AppCapabilityInstallProgress {
    AppCapabilityInstallProgress {
        running: wire.running,
        step: wire.step.clone().unwrap_or_default(),
        percent: wire.percent.unwrap_or(0.0),
        error: wire.error.clone().unwrap_or_default(),
        note: wire.note.clone().unwrap_or_default(),
        confirmationRequired: match &wire.confirmationRequired {
            Some(value) => Value::String(value.clone()),
            None => Value::Null,
        },
    }
}

pub fn to_app_capability_status(wire: &WireCapabilityStatus) -> AppCapabilityStatus {
    AppCapabilityStatus {
        id: wire.id.clone(),
        pluginId: wire.pluginId.clone().unwrap_or_default(),
        displayName: wire.displayName.clone(),
        description: wire.description.clone(),
        supported: wire.supported,
        state: wire.state.clone(),
        version: wire.version.clone().unwrap_or_default(),
        steps: wire
            .steps
            .iter()
            .map(|step| crate::packages::app_core::src::api::types::AppCapabilityStep {
                id: step.id.clone(),
                state: step.state.clone(),
                detail: step.detail.clone().unwrap_or_default(),
                optional: step.optional.unwrap_or(false),
            })
            .collect(),
        install: to_app_capability_install_progress(&wire.install),
    }
}

pub fn to_app_plugin_summary(wire: &WirePluginSummary) -> AppPluginSummary {
    AppPluginSummary {
        id: wire.id.clone(),
        displayName: wire.displayName.clone(),
        description: wire.description.clone().unwrap_or_default(),
        shortDescription: wire.shortDescription.clone().unwrap_or_default(),
        longDescription: wire.longDescription.clone().unwrap_or_default(),
        version: wire.version.clone().unwrap_or_default(),
        enabled: wire.enabled,
        state: wire.state.clone(),
        skillCount: wire.skillCount,
        mcpServerCount: wire.mcpServerCount,
        enabledMcpServerCount: wire.enabledMcpServerCount,
        hookCount: wire.hookCount,
        commandCount: wire.commandCount,
        hasErrors: wire.hasErrors,
        managed: wire.managed.unwrap_or(false),
        source: wire.source.clone(),
        originalSource: wire.originalSource.clone().unwrap_or_default(),
        origin: wire.origin.clone(),
        installedAt: wire.installedAt.clone(),
        catalogId: wire.catalogId.clone().unwrap_or_default(),
        github: match &wire.github {
            Some(github) => crate::packages::app_core::src::api::types::AppPluginGithubMetadata {
                owner: github.owner.clone(),
                repo: github.repo.clone(),
                r#ref: json!({ "kind": github.r#ref.kind, "value": github.r#ref.value }),
                installedSha: github.installedSha.clone().unwrap_or_default(),
            },
            None => Default::default(),
        },
    }
}

fn to_app_plugin_skill_info(
    wire: &WirePluginSkillInfo,
) -> crate::packages::app_core::src::api::types::AppPluginSkillInfo {
    crate::packages::app_core::src::api::types::AppPluginSkillInfo {
        name: wire.name.clone(),
        displayName: wire.displayName.clone().unwrap_or_default(),
        description: wire.description.clone().unwrap_or_default(),
    }
}

fn to_app_plugin_mcp_server_info(
    wire: &WirePluginMcpServerInfo,
) -> crate::packages::app_core::src::api::types::AppPluginMcpServerInfo {
    crate::packages::app_core::src::api::types::AppPluginMcpServerInfo {
        name: wire.name.clone(),
        displayName: wire.displayName.clone().unwrap_or_default(),
        description: wire.description.clone().unwrap_or_default(),
        iconUrl: wire.iconUrl.clone().unwrap_or_default(),
        runtimeName: wire.runtimeName.clone(),
        enabled: wire.enabled,
        transport: wire.transport.clone(),
        command: wire.command.clone().unwrap_or_default(),
        args: wire.args.clone().unwrap_or_default(),
        cwd: wire.cwd.clone().unwrap_or_default(),
        url: wire.url.clone().unwrap_or_default(),
        envKeys: wire.envKeys.clone().unwrap_or_default(),
        headerKeys: wire.headerKeys.clone().unwrap_or_default(),
    }
}

pub fn to_app_plugin_capabilities(wire: &WirePluginCapabilities) -> AppPluginCapabilities {
    AppPluginCapabilities {
        skills: wire.skills.iter().map(to_app_plugin_skill_info).collect(),
        mcpServers: wire.mcpServers.iter().map(to_app_plugin_mcp_server_info).collect(),
    }
}

pub fn to_app_plugin_info(wire: &WirePluginInfo) -> AppPluginInfo {
    let summary = to_app_plugin_summary(&wire.summary);
    let capabilities = to_app_plugin_capabilities(&wire.capabilities);
    AppPluginInfo {
        id: summary.id,
        displayName: summary.displayName,
        description: summary.description,
        shortDescription: summary.shortDescription,
        longDescription: summary.longDescription,
        version: summary.version,
        enabled: summary.enabled,
        state: summary.state,
        skillCount: summary.skillCount,
        mcpServerCount: summary.mcpServerCount,
        enabledMcpServerCount: summary.enabledMcpServerCount,
        hookCount: summary.hookCount,
        commandCount: summary.commandCount,
        hasErrors: summary.hasErrors,
        managed: summary.managed,
        source: summary.source,
        originalSource: summary.originalSource,
        origin: summary.origin,
        installedAt: summary.installedAt,
        catalogId: summary.catalogId,
        github: summary.github,
        skills: capabilities.skills,
        mcpServers: capabilities.mcpServers,
        root: wire.root.clone(),
        updatedAt: wire.updatedAt.clone().unwrap_or_default(),
        manifestKind: wire.manifestKind.clone().unwrap_or_default(),
        manifestPath: wire.manifestPath.clone().unwrap_or_default(),
        shadowedManifestPath: wire.shadowedManifestPath.clone().unwrap_or_default(),
        diagnostics: wire
            .diagnostics
            .iter()
            .map(|diagnostic| crate::packages::app_core::src::api::types::AppPluginDiagnostic {
                severity: diagnostic.severity.clone(),
                message: diagnostic.message.clone(),
            })
            .collect(),
        hooks: wire
            .hooks
            .clone()
            .unwrap_or_default()
            .iter()
            .map(|hook| crate::packages::app_core::src::api::types::AppPluginHookSummary {
                event: hook.event.clone(),
                matcher: hook.matcher.clone().unwrap_or_default(),
                command: hook.command.clone(),
            })
            .collect(),
        agents: wire.agents.clone().unwrap_or_default(),
        author: match &wire.author {
            Some(author) => crate::packages::app_core::src::api::types::AppPluginAuthor {
                name: author.name.clone().unwrap_or_default(),
                email: author.email.clone().unwrap_or_default(),
            },
            None => Default::default(),
        },
        license: wire.license.clone().unwrap_or_default(),
        homepage: wire.homepage.clone().unwrap_or_default(),
    }
}

fn to_app_plugin_marketplace_locale(locale: &HashMap<String, Value>) -> HashMap<String, Value> {
    let mut out = HashMap::new();
    for (key, value) in locale {
        if key == "default_locale" {
            out.insert("defaultLocale".to_string(), value.clone());
            continue;
        }
        if let Value::Object(block) = value {
            let pick = |camel: &str, snake: &str| {
                block
                    .get(camel)
                    .or_else(|| block.get(snake))
                    .cloned()
                    .unwrap_or(Value::Null)
            };
            out.insert(
                key.clone(),
                json!({
                    "displayName": pick("displayName", "display_name"),
                    "shortDescription": pick("shortDescription", "short_description"),
                    "longDescription": pick("longDescription", "long_description"),
                    "cliDescription": pick("cliDescription", "cli_description"),
                }),
            );
            continue;
        }
        out.insert(key.clone(), value.clone());
    }
    out
}

pub fn to_app_plugin_marketplace_entry(
    wire: &WirePluginMarketplaceEntry,
) -> AppPluginMarketplaceEntry {
    let locale = match &wire.locale {
        Some(locale) => Value::Object(to_app_plugin_marketplace_locale(locale).into_iter().collect()),
        None => Value::Null,
    };
    AppPluginMarketplaceEntry {
        id: wire.id.clone(),
        tier: wire.tier.clone(),
        displayName: wire.displayName.clone(),
        description: wire.description.clone().unwrap_or_default(),
        shortDescription: wire.shortDescription.clone().unwrap_or_default(),
        longDescription: wire.longDescription.clone().unwrap_or_default(),
        cliDescription: wire.cliDescription.clone().unwrap_or_default(),
        homepage: wire.homepage.clone().unwrap_or_default(),
        keywords: wire.keywords.clone().unwrap_or_default(),
        version: wire.version.clone().unwrap_or_default(),
        sha256sum: wire.sha256sum.clone().unwrap_or_default(),
        source: wire.source.clone(),
        capabilityId: wire.capabilityId.clone().unwrap_or_default(),
        installed: match &wire.installed {
            Some(installed) => json!({ "version": installed.version, "enabled": installed.enabled }),
            None => Value::Null,
        },
        updateAvailable: wire.updateAvailable.unwrap_or(false),
        iconUrl: wire.iconUrl.clone().unwrap_or_default(),
        defaultLocale: wire.defaultLocale.clone().unwrap_or_default(),
        locale,
        platforms: wire.platforms.clone().unwrap_or_default(),
        distribution: match &wire.distribution {
            Some(distribution) => json!({
                "category": distribution.category,
                "region": distribution.region,
                "defaultInstall": distribution.defaultInstall,
                "weight": distribution.weight,
                "userLevel": distribution.userLevel,
            }),
            None => Value::Null,
        },
        category: wire
            .distribution
            .as_ref()
            .and_then(|distribution| distribution.category.clone())
            .unwrap_or_default(),
        region: wire
            .distribution
            .as_ref()
            .and_then(|distribution| distribution.region.clone())
            .unwrap_or_default(),
        defaultInstall: wire
            .distribution
            .as_ref()
            .and_then(|distribution| distribution.defaultInstall)
            .unwrap_or(false),
        weight: wire
            .distribution
            .as_ref()
            .and_then(|distribution| distribution.weight)
            .unwrap_or(0.0),
        userLevel: wire
            .distribution
            .as_ref()
            .and_then(|distribution| distribution.userLevel.clone())
            .unwrap_or(Value::Null),
        billing: wire.billing.clone().unwrap_or_default(),
    }
}

// ---------------------------------------------------------------------------
// MCP auth
// ---------------------------------------------------------------------------

pub fn to_app_mcp_auth_status(wire: &WireMcpAuthStatus) -> AppMcpAuthStatus {
    AppMcpAuthStatus {
        name: wire.name.clone(),
        authStatus: Value::String(wire.authStatus.clone()),
    }
}

/// `AppMcpServerLocator` is a closed union in the TS, so the portable shape is
/// the enum, mirroring `WireMcpServerLocator`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppMcpServerLocator {
    Global { name: String },
    Plugin { pluginId: String, serverName: String },
}

impl Default for AppMcpServerLocator {
    fn default() -> Self {
        Self::Global { name: String::new() }
    }
}

pub fn to_wire_mcp_server_locator(locator: &AppMcpServerLocator) -> WireMcpServerLocator {
    match locator {
        AppMcpServerLocator::Global { name } => WireMcpServerLocator::Global(
            crate::packages::app_core::src::api::daemon::wire::WireGlobalMcpServerLocator { name: name.clone() },
        ),
        AppMcpServerLocator::Plugin { pluginId, serverName } => WireMcpServerLocator::Plugin(
            crate::packages::app_core::src::api::daemon::wire::WirePluginMcpServerLocator {
                pluginId: pluginId.clone(),
                serverName: serverName.clone(),
            },
        ),
    }
}

pub fn to_app_mcp_auth_begin_result(wire: &WireMcpAuthBeginResult) -> AppMcpAuthBeginResult {
    match wire {
        WireMcpAuthBeginResult::AlreadyAuthorized(_) => json!({ "status": "already-authorized" }),
        WireMcpAuthBeginResult::AuthorizationRequired(required) => json!({
            "status": "authorization-required",
            "flowId": required.flowId,
            "authorizationUrl": required.authorizationUrl,
        }),
    }
}

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

fn envelope_payload(w: &Map<String, Value>) -> Map<String, Value> {
    w.get("payload")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn envelope_session_id(w: &Map<String, Value>, payload: &Map<String, Value>) -> Option<String> {
    if let Some(session_id) = payload.get("sessionId").and_then(Value::as_str) {
        if !session_id.is_empty() {
            return Some(session_id.to_string());
        }
    }
    w.get("session_id")
        .and_then(Value::as_str)
        .filter(|session_id| !session_id.is_empty())
        .map(str::to_string)
}

fn unknown_event(wire: &Value) -> AppEvent {
    json!({ "type": "unknown", "raw": wire })
}

/// The JSON shape of one wire event (the TS sees these frames as plain objects).
pub fn wire_event_json(wire: &WireEvent) -> Value {
    match wire {
        WireEvent::Session(event) => {
            let session = &event.session;
            let mut session_object = Map::new();
            session_object.insert("id".to_string(), Value::String(session.id.clone()));
            session_object.insert("cwd".to_string(), Value::String(session.cwd.clone()));
            session_object.insert("title".to_string(), Value::String(session.title.clone()));
            session_object.insert("created_at".to_string(), Value::String(session.created_at.clone()));
            session_object.insert("updated_at".to_string(), Value::String(session.updated_at.clone()));
            session_object.insert("activity".to_string(), Value::String(session.activity.clone()));
            session_object.insert("pending_interaction".to_string(), json!(session.pending_interaction));
            session_object.insert("last_turn_outcome".to_string(), json!(session.last_turn_outcome));
            session_object.insert("archived".to_string(), Value::Bool(session.archived));
            session_object.insert("archived_at".to_string(), json!(session.archived_at));
            session_object.insert("last_prompt".to_string(), json!(session.last_prompt));
            session_object.insert("workspace_id".to_string(), json!(session.workspace_id));
            session_object.insert("host_id".to_string(), json!(session.host_id));            session_object.insert("metadata".to_string(), session.metadata.clone().unwrap_or(Value::Null));
            session_object.insert(
                "git".to_string(),
                match &session.git {
                    Some(git) => {
                        let mut git_object = Map::new();
                        if let Some(branch) = &git.branch {
                            git_object.insert("branch".to_string(), Value::String(branch.clone()));
                        }
                        if let Some(pull_request) = &git.pull_request {
                            git_object.insert(
                                "pull_request".to_string(),
                                json!({
                                    "number": pull_request.number,
                                    "state": pull_request.state,
                                    "url": pull_request.url,
                                }),
                            );
                        }
                        Value::Object(git_object)
                    }
                    None => Value::Null,
                },
            );
            session_object.insert("client_kind".to_string(), json!(session.client_kind));
            session_object.insert("visibility".to_string(), json!(session.visibility));
            let mut object = Map::new();
            object.insert("type".to_string(), Value::String("session".to_string()));
            object.insert("change".to_string(), Value::String(event.change.clone()));
            object.insert("session".to_string(), Value::Object(session_object));
            Value::Object(object)
        }
        WireEvent::Workspace(event) => json!({
            "type": "workspace",
            "change": event.change,
            "workspace": workspace_json(&to_app_workspace(&event.workspace)),
        }),
        WireEvent::Config(event) => {
            let mut object = Map::new();
            object.insert("type".to_string(), Value::String("config".to_string()));
            object.insert("config".to_string(), wire_config_json(&event.config));
            if let Some(warnings) = &event.warnings {
                object.insert(
                    "warnings".to_string(),
                    Value::Array(
                        warnings
                            .iter()
                            .map(|warning| json!({ "domain": warning.domain, "message": warning.message }))
                            .collect(),
                    ),
                );
            }
            Value::Object(object)
        }
        WireEvent::Invalidated(event) => json!({ "type": "invalidated", "kind": event.kind }),
        WireEvent::CapabilityChanged(event) => json!({
            "type": "event.capability.changed",
            "capability_id": event.capability_id,
            "install": wire_capability_install_json(&event.install),
        }),
        WireEvent::HostChanged(event) => json!({
            "type": "event.host.changed",
            "hosts": event.hosts.iter().map(wire_host_json).collect::<Vec<Value>>(),
        }),
        WireEvent::Unknown(unknown) => json!({
            "type": unknown.r#type,
            "event_created_at": unknown.event_created_at,
            "session_id": unknown.session_id,
            "payload": unknown.payload,
        }),
    }
}

fn wire_config_json(config: &WireConfig) -> Value {
    let mut providers = Map::new();
    for (id, provider) in &config.providers {
        providers.insert(
            id.clone(),
            json!({
                "type": provider.r#type,
                "base_url": provider.base_url,
                "default_model": provider.default_model,
                "has_api_key": provider.has_api_key,
            }),
        );
    }
    json!({
        "providers": Value::Object(providers),
        "default_provider": config.default_provider,
        "default_model": config.default_model,
        "secondary_model": config.secondary_model,
        "models": config.models,
        "thinking": config.thinking,
        "plan_mode": config.plan_mode,
        "yolo": config.yolo,
        "default_permission_mode": config.default_permission_mode,
        "default_plan_mode": config.default_plan_mode,
        "auto_session_title": config.auto_session_title,
        "permission": config.permission,
        "hooks": config.hooks,
        "services": config.services,
        "merge_all_available_skills": config.merge_all_available_skills,
        "extra_skill_dirs": config.extra_skill_dirs,
        "loop_control": config.loop_control,
        "background": config.background,
        "experimental": variant_json(config.experimental.as_ref().map(|experimental| json!({
            "cli": experimental.cli,
            "desktop": experimental.desktop,
        }))),
        "prompt_optimizer": config.prompt_optimizer.as_ref().map(|prompt_optimizer| json!({
            "timeout_ms": prompt_optimizer.timeout_ms,
            "effort": prompt_optimizer.effort,
        })),
        "advisor": config.advisor.as_ref().map(|advisor| json!({
            "enabled": advisor.enabled,
            "model": advisor.model,
            "effort": advisor.effort,
            "timeout_ms": advisor.timeout_ms,
        })),
        "telemetry": config.telemetry,
        "disable_feedback_survey": config.disable_feedback_survey,
        "update_channel": config.update_channel,
        "raw": config.raw,
        "warnings": config.warnings.as_ref().map(|warnings| warnings.iter().map(|warning| json!({
            "domain": warning.domain,
            "message": warning.message,
        })).collect::<Vec<Value>>()),
    })
}

fn wire_capability_install_json(install: &WireCapabilityInstallProgress) -> Value {
    json!({
        "running": install.running,
        "step": install.step,
        "percent": install.percent,
        "error": install.error,
        "note": install.note,
        "confirmationRequired": install.confirmationRequired,
    })
}

fn wire_host_json(host: &WireHost) -> Value {
    json!({
        "id": host.id,
        "host": host.definition.host,
        "identity_file": host.definition.identity_file,
        "remote_bin": host.definition.remote_bin,
        "name": host.definition.name,
        "enabled": host.definition.enabled,
        "status": host.status,
        "remote_version": host.remote_version,
        "connect_error": host.connect_error,
        "connect_failure": host.connect_failure,
    })
}

pub fn to_app_event(wire: &WireEvent) -> AppEvent {
    to_app_event_from_value(&wire_event_json(wire))
}

/// `toAppEvent` for an untyped wire frame (the `w as any` in the TS covers the
/// typed events as JSON plus the envelope events such as
/// `event.session.created` and `ui_preferences`).
pub fn to_app_event_from_value(wire: &Value) -> AppEvent {
    let Some(w) = wire.as_object() else {
        return unknown_event(wire);
    };
    let event_type = w.get("type").and_then(Value::as_str).unwrap_or("");
    match event_type {
        "session" => {
            let session = match w.get("session").and_then(Value::as_object) {
                Some(session) => wire_session_from_record(session),
                None => return unknown_event(wire),
            };
            let session = to_app_session(&session);
            match w.get("change").and_then(Value::as_str) {
                Some("created") => json!({ "type": "sessionCreated", "session": session_json(&session) }),
                Some("deleted") => json!({ "type": "sessionDeleted", "sessionId": session.id }),
                Some("archived") => json!({
                    "type": "sessionArchived",
                    "sessionId": session.id,
                    "workspaceId": session.workspaceId,
                }),
                Some("restored") => json!({ "type": "sessionRestored", "sessionId": session.id }),
                _ => json!({
                    "type": "sessionWorkChanged",
                    "sessionId": session.id,
                    "busy": session.busy,
                    "mainTurnActive": session.mainTurnActive,
                    "pendingInteraction": session.pendingInteraction,
                    "lastTurnReason": session.lastTurnReason,
                    "session": session_json(&session),
                }),
            }
        }
        "workspace" => {
            let Some(workspace) = w.get("workspace").and_then(Value::as_object) else {
                return unknown_event(wire);
            };
            let mapped = to_app_workspace(&wire_workspace_from_record(workspace));
            match w.get("change").and_then(Value::as_str) {
                Some("created") => json!({ "type": "workspaceCreated", "workspace": workspace_json(&mapped) }),
                Some("updated") => json!({ "type": "workspaceUpdated", "workspace": workspace_json(&mapped) }),
                _ => json!({
                    "type": "workspaceDeleted",
                    "workspaceId": mapped.id,
                    "root": mapped.root,
                }),
            }
        }
        "config" => {
            let Some(config) = w.get("config").and_then(Value::as_object) else {
                return unknown_event(wire);
            };
            let mut object = Map::new();
            object.insert("type".to_string(), Value::String("configChanged".to_string()));
            object.insert("changedFields".to_string(), Value::Array(Vec::new()));
            object.insert(
                "config".to_string(),
                app_config_json(&to_app_config(&wire_config_from_record(config))),
            );
            if let Some(warnings) = w.get("warnings").filter(|warnings| !warnings.is_null()) {
                object.insert("warnings".to_string(), warnings.clone());
            }
            Value::Object(object)
        }
        "invalidated" => {
            if w.get("kind").and_then(Value::as_str) == Some("plugins") {
                json!({ "type": "pluginsChanged" })
            } else {
                json!({ "type": "modelCatalogChanged", "changed": [], "unchanged": [], "failed": [] })
            }
        }
        "event.session.created" => {
            let payload = envelope_payload(w);
            let Some(session) = payload.get("session").and_then(Value::as_object) else {
                return unknown_event(wire);
            };
            let activity = match session.get("activity").and_then(Value::as_str) {
                Some(activity @ ("idle" | "turn" | "background")) => activity.to_string(),
                _ => {
                    if session.get("busy").and_then(Value::as_bool) == Some(true) {
                        "turn".to_string()
                    } else {
                        "idle".to_string()
                    }
                }
            };
            let mut record = session.clone();
            record.insert("activity".to_string(), Value::String(activity));
            let mapped = to_app_session(&wire_session_from_record(&record));
            json!({ "type": "sessionCreated", "session": session_json(&mapped) })
        }
        "event.session.archived" => {
            let payload = envelope_payload(w);
            let Some(session_id) = envelope_session_id(w, &payload) else {
                return unknown_event(wire);
            };
            let mut object = Map::new();
            object.insert("type".to_string(), Value::String("sessionArchived".to_string()));
            object.insert("sessionId".to_string(), Value::String(session_id));
            insert_optional(&mut object, "workspaceId", record_string(&payload, "workspace_id"));
            Value::Object(object)
        }
        "event.session.restored" => match envelope_session_id(w, &envelope_payload(w)) {
            Some(session_id) => json!({ "type": "sessionRestored", "sessionId": session_id }),
            None => unknown_event(wire),
        },
        "event.session.deleted" => match envelope_session_id(w, &envelope_payload(w)) {
            Some(session_id) => json!({ "type": "sessionDeleted", "sessionId": session_id }),
            None => unknown_event(wire),
        },
        "event.workspace.created" | "event.workspace.updated" => {
            let payload = envelope_payload(w);
            let Some(workspace) = payload.get("workspace").and_then(Value::as_object) else {
                return unknown_event(wire);
            };
            let mapped = to_app_workspace(&wire_workspace_from_record(workspace));
            if event_type == "event.workspace.created" {
                json!({ "type": "workspaceCreated", "workspace": workspace_json(&mapped) })
            } else {
                json!({ "type": "workspaceUpdated", "workspace": workspace_json(&mapped) })
            }
        }
        "event.workspace.deleted" => {
            let payload = envelope_payload(w);
            match (record_string(&payload, "workspace_id"), record_string(&payload, "root")) {
                (Some(workspace_id), Some(root)) => {
                    json!({ "type": "workspaceDeleted", "workspaceId": workspace_id, "root": root })
                }
                _ => unknown_event(wire),
            }
        }
        "session.meta.updated" => {
            let payload = envelope_payload(w);
            let Some(session_id) = envelope_session_id(w, &payload) else {
                return unknown_event(wire);
            };
            let patch = payload.get("patch").and_then(Value::as_object);
            let title = record_string(&payload, "title")
                .or_else(|| patch.and_then(|patch| record_string(patch, "title")));
            let last_prompt = patch.and_then(|patch| record_string(patch, "lastPrompt"));
            if title.is_none() && last_prompt.is_none() {
                return unknown_event(wire);
            }
            let mut object = Map::new();
            object.insert("type".to_string(), Value::String("sessionMetaUpdated".to_string()));
            object.insert("sessionId".to_string(), Value::String(session_id));
            insert_optional(&mut object, "title", title);
            insert_optional(&mut object, "lastPrompt", last_prompt);
            Value::Object(object)
        }
        "event.config.changed" => {
            let payload = envelope_payload(w);
            let Some(config) = payload.get("config").and_then(Value::as_object) else {
                return unknown_event(wire);
            };
            let changed_fields = match payload.get("changedFields") {
                Some(Value::Array(_)) => string_array(payload.get("changedFields")),
                _ => string_array(payload.get("changed_fields")),
            };
            let mut object = Map::new();
            object.insert("type".to_string(), Value::String("configChanged".to_string()));
            object.insert("changedFields".to_string(), json!(changed_fields));
            object.insert(
                "config".to_string(),
                app_config_json(&to_app_config(&wire_config_from_record(config))),
            );
            Value::Object(object)
        }
        "event.model_catalog.changed" => {
            let payload = envelope_payload(w);
            let changed: Vec<Value> = match payload.get("changed") {
                Some(Value::Array(entries)) => entries
                    .iter()
                    .filter_map(|entry| {
                        let record = entry.as_object()?;
                        let provider_id = record_string(record, "provider_id")?;
                        Some(json!({
                            "providerId": provider_id,
                            "providerName": record_string(record, "provider_name")
                                .unwrap_or_else(|| provider_id.clone()),
                            "added": record_number(record, "added").unwrap_or(0.0),
                            "removed": record_number(record, "removed").unwrap_or(0.0),
                        }))
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let failed: Vec<Value> = match payload.get("failed") {
                Some(Value::Array(entries)) => entries
                    .iter()
                    .filter_map(|entry| {
                        let record = entry.as_object()?;
                        let provider = record_string(record, "provider")?;
                        Some(json!({
                            "provider": provider,
                            "reason": record_string(record, "reason").unwrap_or_default(),
                        }))
                    })
                    .collect(),
                _ => Vec::new(),
            };
            json!({
                "type": "modelCatalogChanged",
                "changed": changed,
                "unchanged": string_array(payload.get("unchanged")),
                "failed": failed,
            })
        }
        "event.plugin.changed" => json!({ "type": "pluginsChanged" }),
        "event.capability.changed" => {
            let payload = envelope_payload(w);
            let Some(capability_id) = record_string(&payload, "capability_id") else {
                return unknown_event(wire);
            };
            let Some(install) = payload.get("install").and_then(Value::as_object) else {
                return unknown_event(wire);
            };
            let confirmation = install
                .get("confirmationRequired")
                .or_else(|| install.get("confirmation_required"))
                .cloned();
            let mut mapped = install.clone();
            if let Some(confirmation) = confirmation {
                mapped.insert("confirmationRequired".to_string(), confirmation);
            }
            json!({
                "type": "capabilityChanged",
                "capabilityId": capability_id,
                "install": install_progress_json_from_record(&mapped),
            })
        }
        "event.host.changed" => {
            let payload = envelope_payload(w);
            let Some(hosts) = payload.get("hosts").and_then(Value::as_array) else {
                return unknown_event(wire);
            };
            let hosts: Vec<Value> = hosts
                .iter()
                .map(|host| match host.as_object() {
                    Some(host) => app_host_json(&to_app_host(&wire_host_from_record(host))),
                    None => Value::Null,
                })
                .collect();
            json!({ "type": "hostsChanged", "hosts": hosts })
        }
        "event.session.work_changed" => {
            let payload = envelope_payload(w);
            let mut object = Map::new();
            object.insert("type".to_string(), Value::String("sessionWorkChanged".to_string()));
            object.insert(
                "sessionId".to_string(),
                Value::String(
                    w.get("session_id")
                        .and_then(Value::as_str)
                        .unwrap_or("__global__")
                        .to_string(),
                ),
            );
            object.insert(
                "busy".to_string(),
                Value::Bool(payload.get("busy").and_then(Value::as_bool) == Some(true)),
            );
            object.insert(
                "mainTurnActive".to_string(),
                Value::Bool(payload.get("main_turn_active").and_then(Value::as_bool) == Some(true)),
            );
            insert_optional(
                &mut object,
                "pendingInteraction",
                payload.get("pending_interaction").and_then(Value::as_str).map(str::to_string),
            );
            insert_optional(
                &mut object,
                "lastTurnReason",
                payload.get("last_turn_reason").and_then(Value::as_str).map(str::to_string),
            );
            if let Some(owner) = to_work_changed_external_owner(payload.get("external_owner")) {
                object.insert(
                    "externalOwner".to_string(),
                    match owner {
                        Some(owner) => external_owner_json(&owner),
                        None => Value::Null,
                    },
                );
            }
            Value::Object(object)
        }
        "ui_preferences" => {
            let payload = envelope_payload(w);
            let Some(revision) = payload.get("revision").and_then(Value::as_f64) else {
                return unknown_event(wire);
            };
            let Some(changed) = payload.get("changed").and_then(Value::as_object) else {
                return unknown_event(wire);
            };
            json!({
                "type": "uiPreferencesChanged",
                "revision": revision,
                "changed": Value::Object(changed.clone()),
            })
        }
        _ => unknown_event(wire),
    }
}

// ---------------------------------------------------------------------------
// Typed-record readers for event payloads (serde-free, missing = default)
// ---------------------------------------------------------------------------

fn wire_session_from_record(record: &Map<String, Value>) -> WireSession {
    let string = |key: &str| record.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let opt_string = |key: &str| record.get(key).and_then(Value::as_str).map(str::to_string);
    // event.session.created normalizes an unknown activity from `busy`.
    let activity = match record.get("activity").and_then(Value::as_str) {
        Some(activity @ ("idle" | "turn" | "background")) => activity.to_string(),
        _ if record.get("busy").and_then(Value::as_bool) == Some(true) => "turn".to_string(),
        _ => "idle".to_string(),
    };
    let git = record.get("git").and_then(Value::as_object).map(|git| {
        crate::packages::app_core::src::api::daemon::wire::WireSessionGit {
            branch: git.get("branch").and_then(Value::as_str).map(str::to_string),
            pull_request: git
                .get("pull_request")
                .and_then(Value::as_object)
                .map(|pull_request| crate::packages::app_core::src::api::daemon::wire::WireSessionPullRequest {
                    number: pull_request.get("number").and_then(Value::as_f64).unwrap_or(0.0),
                    state: pull_request.get("state").and_then(Value::as_str).unwrap_or("").to_string(),
                    url: pull_request.get("url").and_then(Value::as_str).unwrap_or("").to_string(),
                }),
        }
    });
    let visibility = record.get("visibility").and_then(Value::as_array).map(|items| {
        items.iter().filter_map(Value::as_str).map(str::to_string).collect()
    });
    WireSession {
        id: string("id"),
        cwd: string("cwd"),
        title: string("title"),
        created_at: string("created_at"),
        updated_at: string("updated_at"),
        activity,
        pending_interaction: opt_string("pending_interaction"),
        last_turn_outcome: opt_string("last_turn_outcome"),
        archived: record.get("archived").and_then(Value::as_bool).unwrap_or(false),
        archived_at: opt_string("archived_at"),
        last_prompt: opt_string("last_prompt"),
        workspace_id: opt_string("workspace_id"),
        host_id: opt_string("host_id"),
        metadata: record.get("metadata").cloned(),
        git,
        worktree: None,
        client_kind: opt_string("client_kind"),
        visibility,
    }
}

fn wire_workspace_from_record(record: &Map<String, Value>) -> WireWorkspace {
    let string = |key: &str| record.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    WireWorkspace {
        id: string("id"),
        root: string("root"),
        name: string("name"),
        kind: string("kind"),
        additional_dirs: record
            .get("additional_dirs")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default(),
        last_opened_at: record.get("last_opened_at").and_then(Value::as_str).map(str::to_string),
        session_count: record.get("session_count").and_then(Value::as_f64).unwrap_or(0.0),
        host_id: record.get("host_id").and_then(Value::as_str).map(str::to_string),
        client_kind: record.get("client_kind").and_then(Value::as_str).map(str::to_string),
        visibility: record.get("visibility").and_then(Value::as_array).map(|items| {
            items.iter().filter_map(Value::as_str).map(str::to_string).collect()
        }),
    }
}

fn wire_config_from_record(record: &Map<String, Value>) -> WireConfig {
    let string = |key: &str| record.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let opt_string = |key: &str| record.get(key).and_then(Value::as_str).map(str::to_string);
    let opt_bool = |key: &str| record.get(key).and_then(Value::as_bool);
    let mut providers = HashMap::new();
    if let Some(entries) = record.get("providers").and_then(Value::as_object) {
        for (id, provider) in entries {
            let provider = provider.as_object();
            providers.insert(
                id.clone(),
                crate::packages::app_core::src::api::daemon::wire::WireConfigProvider {
                    r#type: provider
                        .and_then(|provider| provider.get("type"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    base_url: provider
                        .and_then(|provider| provider.get("base_url"))
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    default_model: provider
                        .and_then(|provider| provider.get("default_model"))
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    has_api_key: provider
                        .and_then(|provider| provider.get("has_api_key"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                },
            );
        }
    }
    WireConfig {
        providers,
        default_provider: opt_string("default_provider"),
        default_model: opt_string("default_model"),
        secondary_model: record.get("secondary_model").cloned(),
        auto_review: record.get("auto_review").cloned(),
        tools: record.get("tools").cloned(),
        models: record.get("models").cloned(),
        thinking: record.get("thinking").cloned(),
        plan_mode: opt_bool("plan_mode"),
        yolo: opt_bool("yolo"),
        default_permission_mode: opt_string("default_permission_mode"),
        default_plan_mode: opt_bool("default_plan_mode"),
        auto_session_title: opt_bool("auto_session_title"),
        permission: record.get("permission").cloned(),
        hooks: record.get("hooks").and_then(Value::as_array).cloned(),
        services: record.get("services").cloned(),
        merge_all_available_skills: opt_bool("merge_all_available_skills"),
        extra_skill_dirs: record
            .get("extra_skill_dirs")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect()),
        loop_control: record.get("loop_control").cloned(),
        background: record.get("background").cloned(),
        experimental: record.get("experimental").and_then(Value::as_object).map(|experimental| {
            let bool_map = |key: &str| {
                experimental.get(key).and_then(Value::as_object).map(|entries| {
                    entries
                        .iter()
                        .filter_map(|(key, value)| value.as_bool().map(|value| (key.clone(), value)))
                        .collect()
                })
            };
            crate::packages::app_core::src::api::daemon::wire::WireConfigExperimental {
                cli: bool_map("cli"),
                desktop: bool_map("desktop"),
            }
        }),
        prompt_optimizer: record.get("prompt_optimizer").and_then(Value::as_object).map(|entry| {
            crate::packages::app_core::src::api::daemon::wire::WireConfigPromptOptimizer {
                timeout_ms: entry.get("timeout_ms").and_then(Value::as_f64),
                effort: entry.get("effort").and_then(Value::as_str).map(str::to_string),
            }
        }),
        advisor: record.get("advisor").and_then(Value::as_object).map(|entry| {
            crate::packages::app_core::src::api::daemon::wire::WireConfigAdvisor {
                enabled: entry.get("enabled").and_then(Value::as_bool),
                model: entry.get("model").and_then(Value::as_str).map(str::to_string),
                effort: entry.get("effort").and_then(Value::as_str).map(str::to_string),
                timeout_ms: entry.get("timeout_ms").and_then(Value::as_f64),
            }
        }),
        edge: record.get("edge").cloned(),
        draft_review: record.get("draft_review").cloned(),
        completion_guard: record.get("completion_guard").cloned(),
        telemetry: opt_bool("telemetry"),
        disable_feedback_survey: opt_bool("disable_feedback_survey"),
        update_channel: opt_string("update_channel"),
        raw: record.get("raw").cloned(),
        warnings: record.get("warnings").and_then(Value::as_array).map(|warnings| {
            warnings
                .iter()
                .map(|warning| {
                    let warning = warning.as_object();
                    crate::packages::app_core::src::api::daemon::wire::WireConfigWarning {
                        domain: warning
                            .and_then(|warning| warning.get("domain"))
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        message: warning
                            .and_then(|warning| warning.get("message"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                    }
                })
                .collect()
        }),
    }
}

fn wire_host_from_record(record: &Map<String, Value>) -> WireHost {
    let opt_string = |key: &str| record.get(key).and_then(Value::as_str).map(str::to_string);
    WireHost {
        definition: crate::packages::app_core::src::api::daemon::wire::WireHostDefinition {
            host: record.get("host").and_then(Value::as_str).unwrap_or("").to_string(),
            identity_file: opt_string("identity_file"),
            remote_bin: opt_string("remote_bin"),
            name: opt_string("name"),
            enabled: record.get("enabled").and_then(Value::as_bool),
        },
        id: record.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        status: record.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
        remote_version: opt_string("remote_version"),
        connect_error: opt_string("connect_error"),
        connect_failure: opt_string("connect_failure"),
    }
}

fn install_progress_json_from_record(record: &Map<String, Value>) -> Value {
    json!({
        "running": record.get("running").and_then(Value::as_bool).unwrap_or(false),
        "step": record.get("step").cloned().unwrap_or(Value::Null),
        "percent": record.get("percent").cloned().unwrap_or(Value::Null),
        "error": record.get("error").cloned().unwrap_or(Value::Null),
        "note": record.get("note").cloned().unwrap_or(Value::Null),
        "confirmationRequired": record.get("confirmationRequired").cloned().unwrap_or(Value::Null),
    })
}

// ---------------------------------------------------------------------------
// Hosts, models, providers, config
// ---------------------------------------------------------------------------

pub fn to_app_host(wire: &WireHost) -> AppHost {
    AppHost {
        host: wire.definition.host.clone(),
        identityFile: wire.definition.identity_file.clone().unwrap_or_default(),
        remoteBin: wire.definition.remote_bin.clone().unwrap_or_default(),
        name: wire.definition.name.clone().unwrap_or_default(),
        enabled: wire.definition.enabled,
        id: wire.id.clone(),
        status: wire.status.clone(),
        remoteVersion: wire.remote_version.clone().unwrap_or_default(),
        connectError: wire.connect_error.clone().unwrap_or_default(),
        connectFailure: match &wire.connect_failure {
            Some(failure) => Value::String(failure.clone()),
            None => Value::Null,
        },
    }
}

fn app_host_json(host: &AppHost) -> Value {
    let mut object = Map::new();
    object.insert("host".to_string(), Value::String(host.host.clone()));
    object.insert("identityFile".to_string(), Value::String(host.identityFile.clone()));
    object.insert("remoteBin".to_string(), Value::String(host.remoteBin.clone()));
    object.insert("name".to_string(), Value::String(host.name.clone()));
    if let Some(enabled) = host.enabled {
        object.insert("enabled".to_string(), Value::Bool(enabled));
    }
    object.insert("id".to_string(), Value::String(host.id.clone()));
    object.insert("status".to_string(), Value::String(host.status.clone()));
    insert_optional(
        &mut object,
        "remoteVersion",
        (!host.remoteVersion.is_empty()).then(|| host.remoteVersion.clone()),
    );
    insert_optional(
        &mut object,
        "connectError",
        (!host.connectError.is_empty()).then(|| host.connectError.clone()),
    );
    insert_optional(
        &mut object,
        "connectFailure",
        (!host.connectFailure.is_null()).then(|| host.connectFailure.clone()),
    );
    Value::Object(object)
}

pub fn to_app_model(wire: &WireModel) -> AppModel {
    AppModel {
        id: wire.model.clone(),
        provider: wire.provider.clone(),
        model: wire.model.clone(),
        displayName: wire.display_name.clone().unwrap_or_default(),
        maxContextSize: wire.max_context_size,
        capabilities: wire.capabilities.clone().unwrap_or_default(),
        supportEfforts: wire.support_efforts.clone().unwrap_or_default(),
        defaultEffort: wire.default_effort.clone().unwrap_or_default(),
        upgrade: match &wire.upgrade {
            Some(upgrade) => json!({
                "model": upgrade.model,
                "migrationMarkdown": upgrade.migration_markdown,
                "retirementAt": upgrade.retirement_at,
            }),
            None => Value::Null,
        },
        migrationMarkdown: wire
            .upgrade
            .as_ref()
            .map(|upgrade| upgrade.migration_markdown.clone())
            .unwrap_or_default(),
        retirementAt: wire
            .upgrade
            .as_ref()
            .and_then(|upgrade| upgrade.retirement_at.clone())
            .unwrap_or_default(),
    }
}

pub fn to_app_provider(wire: &WireProvider) -> AppProvider {
    AppProvider {
        id: wire.id.clone(),
        displayName: wire.display_name.clone().unwrap_or_default(),
        r#type: wire.r#type.clone(),
        baseUrl: wire.base_url.clone().unwrap_or_default(),
        defaultModel: wire.default_model.clone().unwrap_or_default(),
        apiKeyEnv: wire.api_key_env.clone().unwrap_or_default(),
        customHeaders: match &wire.custom_headers {
            Some(headers) => json!(headers),
            None => Value::Null,
        },
        env: match &wire.env {
            Some(env) => json!(env),
            None => Value::Null,
        },
        hasApiKey: wire.has_api_key,
        status: wire.status.clone(),
        models: wire.models.clone().unwrap_or_default(),
        registry: match &wire.registry {
            Some(registry) => crate::packages::app_core::src::api::types::AppProviderRegistryRef {
                id: registry.id.clone(),
                url: registry.url.clone(),
                excluded: registry.excluded.clone(),
            },
            None => Default::default(),
        },
    }
}

pub fn to_app_catalog_provider(wire: &WireCatalogProvider) -> AppCatalogProvider {
    AppCatalogProvider {
        id: wire.id.clone(),
        name: wire.name.clone(),
        wireType: match &wire.wire_type {
            Some(wire_type) => Value::String(wire_type.clone()),
            None => Value::Null,
        },
        baseUrl: match &wire.base_url {
            Some(base_url) => Value::String(base_url.clone()),
            None => Value::Null,
        },
        guessed: wire.guessed,
        needsBaseUrl: wire.needs_base_url,
        rejected: wire.rejected,
        rejectReason: match &wire.reject_reason {
            Some(reason) => Value::String(reason.clone()),
            None => Value::Null,
        },
        envKey: match &wire.env_key {
            Some(env_key) => Value::String(env_key.clone()),
            None => Value::Null,
        },
        models: wire
            .models
            .iter()
            .map(|model| crate::packages::app_core::src::api::types::AppCatalogModel {
                id: model.id.clone(),
                name: model.name.clone().unwrap_or_default(),
                maxContextSize: model.max_context_size,
                capabilities: model.capabilities.clone().unwrap_or_default(),
                reasoning: model.reasoning,
                maxOutputSize: model.max_output_size.unwrap_or(0.0),
                supportEfforts: model.support_efforts.clone().unwrap_or_default(),
                offEffort: model.off_effort.clone().unwrap_or_default(),
            })
            .collect(),
    }
}

pub fn to_app_config(wire: &WireConfig) -> AppConfig {
    let mut providers = Map::new();
    for (id, provider) in &wire.providers {
        let mut object = Map::new();
        object.insert("type".to_string(), Value::String(provider.r#type.clone()));
        if let Some(base_url) = &provider.base_url {
            object.insert("baseUrl".to_string(), Value::String(base_url.clone()));
        }
        if let Some(default_model) = &provider.default_model {
            object.insert("defaultModel".to_string(), Value::String(default_model.clone()));
        }
        object.insert("hasApiKey".to_string(), Value::Bool(provider.has_api_key));
        providers.insert(id.clone(), Value::Object(object));
    }
    AppConfig {
        providers: Value::Object(providers),
        defaultProvider: wire.default_provider.clone().unwrap_or_default(),
        defaultModel: wire.default_model.clone().unwrap_or_default(),
        secondaryModel: wire.secondary_model.clone().unwrap_or(Value::Null),
        autoReview: is_plain_auto_review(wire.auto_review.as_ref()),
        tools: wire.tools.clone().unwrap_or(Value::Null),
        models: wire.models.clone().unwrap_or(Value::Null),
        force: false,
        followMain: false,
        rule: String::new(),
        thinking: wire.thinking.clone().unwrap_or(Value::Null),
        planMode: wire.plan_mode.unwrap_or(false),
        yolo: wire.yolo.unwrap_or(false),
        defaultPermissionMode: wire.default_permission_mode.clone().unwrap_or_default(),
        defaultPlanMode: wire.default_plan_mode.unwrap_or(false),
        autoSessionTitle: wire.auto_session_title.unwrap_or(false),
        permission: wire.permission.clone().unwrap_or(Value::Null),
        hooks: wire.hooks.clone().unwrap_or_default(),
        services: wire.services.clone().unwrap_or(Value::Null),
        mergeAllAvailableSkills: wire.merge_all_available_skills.unwrap_or(false),
        extraSkillDirs: wire.extra_skill_dirs.clone().unwrap_or_default(),
        loopControl: wire.loop_control.clone().unwrap_or(Value::Null),
        background: wire.background.clone().unwrap_or(Value::Null),
        experimental: crate::packages::app_core::src::api::types::AppExperimentalConfig {
            cli: wire
                .experimental
                .as_ref()
                .and_then(|experimental| experimental.cli.as_ref())
                .map(|cli| json!(cli))
                .unwrap_or(Value::Null),
            desktop: wire
                .experimental
                .as_ref()
                .and_then(|experimental| experimental.desktop.as_ref())
                .map(|desktop| json!(desktop))
                .unwrap_or(Value::Null),
        },
        promptOptimizer: match &wire.prompt_optimizer {
            Some(prompt_optimizer) => json!({
                "timeoutMs": prompt_optimizer.timeout_ms,
                "effort": prompt_optimizer.effort,
            }),
            None => Value::Null,
        },
        advisor: match &wire.advisor {
            Some(advisor) => json!({
                "enabled": advisor.enabled,
                "model": advisor.model,
                "effort": advisor.effort,
                "timeoutMs": advisor.timeout_ms,
            }),
            None => Value::Null,
        },
        edge: wire
            .edge
            .as_ref()
            .and_then(Value::as_object)
            .map(|edge| {
                json!({
                    "enabled": edge.get("enabled").cloned().unwrap_or(Value::Null),
                    "mode": edge.get("mode").cloned().unwrap_or(Value::Null),
                    "quant": edge.get("quant").cloned().unwrap_or(Value::Null),
                    "idleUnloadMs": edge.get("idle_unload_ms").cloned().unwrap_or(Value::Null),
                    "guardMode": edge.get("guard_mode").cloned().unwrap_or(Value::Null),
                    "factCardDistill": edge.get("fact_card_distill").cloned().unwrap_or(Value::Null),
                    "interferenceThreshold": edge.get("interference_threshold").cloned().unwrap_or(Value::Null),
                    "guardian": edge.get("guardian").cloned().unwrap_or(Value::Null),
                    "goalJudge": edge.get("goal_judge").cloned().unwrap_or(Value::Null),
                    "visionDigest": edge.get("vision_digest").cloned().unwrap_or(Value::Null),
                    "toolSelect": edge.get("tool_select").cloned().unwrap_or(Value::Null),
                    "knowledgeLearner": edge.get("knowledge_learner").cloned().unwrap_or(Value::Null),
                    "contextProjector": edge.get("context_projector").cloned().unwrap_or(Value::Null),
                    "localRefiner": edge.get("local_refiner").cloned().unwrap_or(Value::Null),
                })
            })
            .unwrap_or(Value::Null),
        draftReview: wire
            .draft_review
            .as_ref()
            .and_then(Value::as_object)
            .map(|draft_review| {
                let timeout_ms = draft_review
                    .get("timeout_ms")
                    .and_then(Value::as_f64)
                    .or_else(|| draft_review.get("timeoutMs").and_then(Value::as_f64));
                json!({ "timeoutMs": timeout_ms })
            })
            .unwrap_or(Value::Null),
        completionGuard: wire
            .completion_guard
            .as_ref()
            .and_then(Value::as_object)
            .map(|cg| {
                json!({
                    "enabled": cg.get("enabled").cloned().unwrap_or(Value::Null),
                    "mode": cg.get("mode").cloned().unwrap_or(Value::Null),
                    "activationTier": cg.get("activation_tier").cloned().unwrap_or(Value::Null),
                    "maxStopsWithoutProgress": cg.get("max_stops_without_progress").cloned().unwrap_or(Value::Null),
                    "maxAttemptsPerItem": cg.get("max_attempts_per_item").cloned().unwrap_or(Value::Null),
                    "stripPrematureText": cg.get("strip_premature_text").cloned().unwrap_or(Value::Null),
                    "proactiveCheckpoints": cg.get("proactive_checkpoints").cloned().unwrap_or(Value::Null),
                    "proactiveEditThreshold": cg.get("proactive_edit_threshold").cloned().unwrap_or(Value::Null),
                    "proactiveLineThreshold": cg.get("proactive_line_threshold").cloned().unwrap_or(Value::Null),
                    "detectBlindWrite": cg.get("detect_blind_write").cloned().unwrap_or(Value::Null),
                    "repeatActionThreshold": cg.get("repeat_action_threshold").cloned().unwrap_or(Value::Null),
                    "rehydrateAfterCompaction": cg.get("rehydrate_after_compaction").cloned().unwrap_or(Value::Null),
                    "injectHostVerifyResult": cg.get("inject_host_verify_result").cloned().unwrap_or(Value::Null),
                    "refinerEnabled": cg.get("refiner_enabled").cloned().unwrap_or(Value::Null),
                    "refinerModel": cg.get("refiner_model").cloned().unwrap_or(Value::Null),
                    "auditLog": cg.get("audit_log").cloned().unwrap_or(Value::Null),
                    "stateFile": cg.get("state_file").cloned().unwrap_or(Value::Null),
                    "checks": cg.get("checks").cloned().unwrap_or(Value::Null),
                    "providers": cg.get("providers").cloned().unwrap_or(Value::Null),
                })
            })
            .unwrap_or(Value::Null),
        enabled: false,
        mode: String::new(),
        maxStopsWithoutProgress: 0.0,
        maxAttemptsPerItem: 0.0,
        stripPrematureText: false,
        proactiveCheckpoints: false,
        proactiveEditThreshold: 0.0,
        proactiveLineThreshold: 0.0,
        detectBlindWrite: false,
        repeatActionThreshold: 0.0,
        rehydrateAfterCompaction: false,
        injectHostVerifyResult: false,
        auditLog: String::new(),
        stateFile: String::new(),
        checks: Value::Null,
        github: Value::Null,
        telemetry: wire.telemetry.unwrap_or(false),
        disableFeedbackSurvey: wire.disable_feedback_survey.unwrap_or(false),
        updateChannel: wire.update_channel.clone().unwrap_or_default(),
        raw: wire.raw.clone().unwrap_or(Value::Null),
        warnings: wire
            .warnings
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(|warning| json!({ "domain": warning.domain, "message": warning.message }))
            .collect(),
    }
}

fn is_plain_auto_review(raw: Option<&Value>) -> Value {
    let Some(record) = raw.and_then(Value::as_object) else {
        return Value::Null;
    };
    let model = record.get("model").and_then(Value::as_str);
    let effort = record.get("effort").and_then(Value::as_str);
    let reviewer = record
        .get("reviewer")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "llm" | "edge_necessary"));
    let timeout_ms = record
        .get("timeoutMs")
        .or_else(|| record.get("timeout_ms"))
        .and_then(Value::as_f64);
    let mut out = Map::new();
    if let Some(model) = model {
        out.insert("model".to_string(), Value::String(model.to_string()));
    }
    if let Some(effort) = effort {
        out.insert("effort".to_string(), Value::String(effort.to_string()));
    }
    if let Some(reviewer) = reviewer {
        out.insert("reviewer".to_string(), Value::String(reviewer.to_string()));
    }
    if let Some(timeout_ms) = timeout_ms {
        out.insert("timeoutMs".to_string(), json!(timeout_ms));
    }
    Value::Object(out)
}

fn app_config_json(config: &AppConfig) -> Value {
    json!({
        "providers": config.providers,
        "defaultProvider": config.defaultProvider,
        "defaultModel": config.defaultModel,
        "secondaryModel": config.secondaryModel,
        "autoReview": config.autoReview,
        "tools": config.tools,
        "models": config.models,
        "thinking": config.thinking,
        "planMode": config.planMode,
        "yolo": config.yolo,
        "defaultPermissionMode": config.defaultPermissionMode,
        "defaultPlanMode": config.defaultPlanMode,
        "autoSessionTitle": config.autoSessionTitle,
        "permission": config.permission,
        "hooks": config.hooks,
        "services": config.services,
        "mergeAllAvailableSkills": config.mergeAllAvailableSkills,
        "extraSkillDirs": config.extraSkillDirs,
        "loopControl": config.loopControl,
        "background": config.background,
        "experimental": {
            "cli": config.experimental.cli,
            "desktop": config.experimental.desktop,
        },
        "promptOptimizer": config.promptOptimizer,
        "advisor": config.advisor,
        "edge": config.edge,
        "draftReview": config.draftReview,
        "completionGuard": config.completionGuard,
        "telemetry": config.telemetry,
        "disableFeedbackSurvey": config.disableFeedbackSurvey,
        "updateChannel": config.updateChannel,
        "raw": config.raw,
        "warnings": Value::Array(config.warnings.clone()),
    })
}

pub fn wire_event_session_id(wire: &WireEvent) -> String {
    let frame = wire_event_json(wire);
    let Some(w) = frame.as_object() else {
        return "__global__".to_string();
    };
    if let Some(session) = w.get("session") {
        if let Some(id) = session.get("id").and_then(Value::as_str) {
            return id.to_string();
        }
    }
    w.get("session_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| "__global__".to_string())
}

fn as_record(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

pub fn map_record_fields(input: &Value, fields: &[(&str, &str)]) -> Value {
    Value::Object(fields.iter().filter_map(|(source, target)| {
        input.get(*source).map(|value| ((*target).to_string(), value.clone()))
    }).collect())
}

fn copy_named_fields(input: &Value, fields: &[&str]) -> Value {
    Value::Object(fields.iter().filter_map(|field| input.get(*field).map(|value| ((*field).to_string(), value.clone()))).collect())
}

pub fn to_app_capability_status_value(input: &Value) -> Value {
    let mut result = copy_named_fields(input, &["id", "pluginId", "displayName", "description", "supported", "state", "version", "steps"]);
    result["install"] = copy_named_fields(&input["install"], &["running", "step", "percent", "error", "note", "confirmationRequired"]);
    result
}

pub fn to_app_plugin_summary_value(input: &Value) -> Value {
    copy_named_fields(input, &["id", "displayName", "description", "shortDescription", "longDescription", "version", "enabled", "state",
        "skillCount", "mcpServerCount", "enabledMcpServerCount", "hookCount", "commandCount", "hasErrors", "managed", "source",
        "originalSource", "origin", "installedAt", "catalogId", "github"])
}

pub fn to_app_plugin_capabilities_value(input: &Value) -> Value {
    let skills: Vec<_> = input.get("skills").and_then(Value::as_array).into_iter().flatten()
        .map(|skill| copy_named_fields(skill, &["name", "displayName", "description"])).collect();
    let servers: Vec<_> = input.get("mcpServers").and_then(Value::as_array).into_iter().flatten()
        .map(|server| copy_named_fields(server, &["name", "displayName", "description", "iconUrl", "runtimeName", "enabled", "transport",
            "command", "args", "cwd", "url", "envKeys", "headerKeys"])).collect();
    json!({ "skills": skills, "mcpServers": servers })
}

pub fn to_app_plugin_info_value(input: &Value) -> Value {
    let mut result = to_app_plugin_summary_value(input);
    let fields = copy_named_fields(input, &["root", "updatedAt", "manifestKind", "manifestPath", "shadowedManifestPath", "diagnostics",
        "hooks", "agents", "author", "license", "homepage"]);
    if let Some(fields) = fields.as_object() { result.as_object_mut().unwrap().extend(fields.clone()); }
    if let Some(capabilities) = to_app_plugin_capabilities_value(input).as_object() { result.as_object_mut().unwrap().extend(capabilities.clone()); }
    result
}

pub fn to_app_plugin_marketplace_entry_value(input: &Value) -> Value {
    let mut result = copy_named_fields(input, &["id", "tier", "displayName", "description", "shortDescription", "longDescription", "cliDescription",
        "homepage", "keywords", "version", "sha256sum", "source", "capabilityId", "installed", "updateAvailable", "iconUrl", "defaultLocale",
        "platforms", "billing"]);
    if let Some(locale) = input.get("locale").and_then(Value::as_object) {
        let mut output = Map::new();
        for (key, value) in locale {
            if key == "default_locale" { output.insert("defaultLocale".into(), value.clone()); }
            else if let Some(block) = value.as_object() {
                let mut fields = Map::new();
                for (camel, snake) in [("displayName", "display_name"), ("shortDescription", "short_description"),
                    ("longDescription", "long_description"), ("cliDescription", "cli_description")] {
                    if let Some(value) = block.get(camel).filter(|value| !value.is_null()).or_else(|| block.get(snake)) { fields.insert(camel.into(), value.clone()); }
                }
                output.insert(key.clone(), Value::Object(fields));
            } else { output.insert(key.clone(), value.clone()); }
        }
        result["locale"] = Value::Object(output);
    }
    if let Some(distribution) = input.get("distribution") {
        result["distribution"] = copy_named_fields(distribution, &["category", "region", "defaultInstall", "weight", "userLevel"]);
    }
    result
}

pub fn to_wire_mcp_server_locator_value(input: &Value) -> Result<Value, String> {
    let required = |key: &str| input.get(key).and_then(Value::as_str).ok_or_else(|| format!("MCP locator requires {key}"));
    match required("source")? {
        "global" => Ok(json!({ "source": "global", "name": required("name")? })),
        "plugin" => Ok(json!({ "source": "plugin", "pluginId": required("pluginId")?, "serverName": required("serverName")? })),
        source => Err(format!("Unknown MCP locator source: {source}")),
    }
}

pub fn to_app_fs_entry_value(input: &Value) -> Value {
    map_record_fields(input, &[("path", "path"), ("name", "name"), ("kind", "kind"), ("size", "size"), ("modified_at", "modifiedAt"),
        ("etag", "etag"), ("mime", "mime"), ("language_id", "languageId"), ("is_binary", "isBinary"), ("is_directory", "isDirectory"),
        ("is_symlink_to", "isSymlinkTo"), ("git_status", "gitStatus"), ("child_count", "childCount")])
}

pub fn to_git_status_entry_value(input: &Value) -> Value {
    let mut result = map_record_fields(input, &[("branch", "branch"), ("ahead", "ahead"), ("behind", "behind"), ("entries", "entries"),
        ("additions", "additions"), ("deletions", "deletions"), ("upstream", "upstream"), ("head", "head"), ("detached", "detached"),
        ("stats_error", "statsError"), ("pull_request_status", "pullRequestStatus"), ("pull_request_error", "pullRequestError")]);
    result["pullRequest"] = input.get("pullRequest").cloned().unwrap_or(Value::Null);
    result
}

pub fn app_git_status_from_value(input: &Value) -> GitStatusEntry {
    let string = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let number = |key: &str| input.get(key).and_then(Value::as_f64).unwrap_or(0.0);
    GitStatusEntry { branch: string("branch"), ahead: number("ahead"), behind: number("behind"),
        entries: input.get("entries").cloned().unwrap_or(json!([])), additions: number("additions"), deletions: number("deletions"),
        pullRequest: input.get("pullRequest").cloned().unwrap_or(Value::Null), upstream: string("upstream"), head: string("head"),
        detached: input.get("detached").and_then(Value::as_bool).unwrap_or(false), statsError: string("statsError"),
        pullRequestStatus: string("pullRequestStatus"), pullRequestError: string("pullRequestError") }
}

pub fn to_git_status_batch_value(input: &Value) -> Value {
    let results: Map<String, Value> = input.get("results").and_then(Value::as_object).into_iter().flatten()
        .map(|(root, value)| (root.clone(), to_git_status_entry_value(value))).collect();
    json!({ "results": results, "errors": input.get("errors").filter(|value| !value.is_null()).cloned().unwrap_or(json!({})) })
}

pub fn to_app_upcoming_goals_value(input: &Value) -> Value {
    Value::Array(input.get("goals").and_then(Value::as_array).into_iter().flatten().filter_map(|goal| {
        let source = goal.as_object()?;
        let mut result = json!({ "id": record_string(source, "id")?, "objective": record_string(source, "objective")?,
            "createdAt": record_string(source, "createdAt").or_else(|| record_string(source, "created_at")).unwrap_or_default(),
            "updatedAt": record_string(source, "updatedAt").or_else(|| record_string(source, "updated_at")).unwrap_or_default() });
        if let Some(criterion) = record_string(source, "completionCriterion").or_else(|| record_string(source, "completion_criterion")) { result["completionCriterion"] = json!(criterion); }
        Some(result)
    }).collect())
}

pub fn to_app_goal_value(input: &Value) -> Value {
    let Some(goal) = to_app_goal(input) else { return Value::Null; };
    let mut result = json!({ "goalId": goal.goalId, "objective": goal.objective, "status": goal.status,
        "turnsUsed": goal.turnsUsed, "tokensUsed": goal.tokensUsed, "wallClockMs": goal.wallClockMs,
        "budget": { "tokenBudget": goal.tokenBudget, "remainingTokens": goal.remainingTokens, "turnBudget": goal.turnBudget,
            "remainingTurns": goal.remainingTurns, "wallClockBudgetMs": goal.wallClockBudgetMs,
            "remainingWallClockMs": goal.remainingWallClockMs, "overBudget": goal.overBudget } });
    let source = input.as_object().unwrap();
    for (camel, snake) in [("completionCriterion", "completion_criterion"), ("terminalReason", "terminal_reason")] {
        if let Some(value) = record_string(source, camel).or_else(|| record_string(source, snake)) { result[camel] = json!(value); }
    }
    result
}

pub fn to_app_session_value(input: &Value) -> Result<Value, String> {
    let record = input.as_object().ok_or("expected session object")?;
    let mut result = session_json(&to_app_session(&wire_session_from_record(record)));
    if let Some(worktree) = input.get("worktree") { result["worktree"] = to_app_session_worktree_value(worktree); }
    Ok(result)
}

pub fn to_app_prompt_content_value(input: &Value) -> Value {
    match input.get("type").and_then(Value::as_str) {
        Some("text") => map_record_fields(input, &[("type", "type"), ("text", "text")]),
        Some("file") => map_record_fields(input, &[("type", "type"), ("file_id", "fileId"), ("name", "name"), ("media_type", "mediaType"), ("size", "size")]),
        Some("image" | "video") => {
            let mut result = map_record_fields(input, &[("type", "type"), ("name", "name")]);
            let source = &input["source"];
            result["source"] = map_record_fields(source, &[("kind", "kind"), ("file_id", "fileId"), ("media_type", "mediaType"), ("data", "data"), ("url", "url")]);
            if source.get("kind").and_then(Value::as_str) == Some("session_media") { result["source"]["kind"] = json!("sessionMedia"); }
            result
        }
        _ => json!({ "type": "unknown", "raw": input }),
    }
}

pub fn to_wire_message_content_value(input: &Value) -> Value {
    match input.get("type").and_then(Value::as_str) {
        Some("unknown") => input.get("raw").cloned().unwrap_or(Value::Null),
        Some("text" | "thinking") => map_record_fields(input, &[("type", "type"), ("text", "text"), ("thinking", "thinking"), ("signature", "signature")]),
        Some("file") => map_record_fields(input, &[("type", "type"), ("fileId", "file_id"), ("name", "name"), ("mediaType", "media_type"), ("size", "size")]),
        Some("image" | "video") => {
            let mut result = map_record_fields(input, &[("type", "type"), ("name", "name")]);
            let source = &input["source"];
            result["source"] = map_record_fields(source, &[("kind", "kind"), ("fileId", "file_id"), ("mediaType", "media_type"), ("data", "data"), ("url", "url")]);
            if source.get("kind").and_then(Value::as_str) == Some("sessionMedia") { result["source"]["kind"] = json!("session_media"); }
            result
        }
        Some("toolUse") => {
            let mut result = map_record_fields(input, &[("toolCallId", "tool_call_id"), ("toolName", "tool_name"), ("input", "input")]);
            result["type"] = json!("tool_use"); result
        }
        Some("toolResult") => {
            let mut result = map_record_fields(input, &[("toolCallId", "tool_call_id"), ("output", "output"), ("isError", "is_error")]);
            result["type"] = json!("tool_result"); result
        }
        _ => input.clone(),
    }
}

pub fn to_wire_prompt_submission_value(input: &Value) -> Result<Value, String> {
    let content = input.get("content").and_then(Value::as_array).ok_or("prompt submission content must be an array")?;
    let mut result = map_record_fields(input, &[("delivery", "delivery"), ("metadata", "metadata"), ("agentId", "agent_id"),
        ("model", "model"), ("thinking", "thinking"), ("permissionMode", "permission_mode"), ("planMode", "plan_mode"),
        ("swarmMode", "swarm_mode"), ("goalObjective", "goal_objective"), ("goalCompletionCriterion", "goal_completion_criterion"),
        ("goalControl", "goal_control"), ("skills", "skills")]);
    if input.get("goalControl").and_then(Value::as_str) == Some("edit") { result.as_object_mut().unwrap().remove("goal_control"); }
    result["content"] = Value::Array(content.iter().map(to_wire_message_content_value).collect());
    Ok(result)
}

pub fn to_app_session_worktree_value(input: &Value) -> Value {
    let mut result = map_record_fields(input, &[("path", "path"), ("branch", "branch"), ("base", "base"),
        ("included_local_changes", "includedLocalChanges"), ("missing", "missing"), ("branch_missing", "branchMissing")]);
    if let Some(setup) = input.get("setup") {
        let mut output = map_record_fields(setup, &[("status", "status"), ("purpose", "purpose"), ("commands_ran", "commandsRan"),
            ("started_at", "startedAt"), ("ended_at", "endedAt"), ("stopped_step", "stoppedStep")]);
        output["request"] = map_record_fields(&setup["request"], &[("source_branch", "sourceBranch"), ("include_local_changes", "includeLocalChanges"), ("use_remote", "useRemote")]);
        output["steps"] = Value::Array(setup.get("steps").and_then(Value::as_array).into_iter().flatten().map(|step| map_record_fields(step,
            &[("kind", "kind"), ("state", "state"), ("ref", "ref"), ("command", "command"), ("output", "output"), ("timed_out", "timedOut")])).collect());
        if let Some(failure) = setup.get("failure") { output["failure"] = map_record_fields(failure, &[("kind", "kind"), ("remote_ref", "remoteRef"), ("conflict_files", "conflictFiles"), ("timeout_seconds", "timeoutSeconds")]); }
        result["setup"] = output;
    }
    if let Some(held) = input.get("held_prompt") {
        let mut output = map_record_fields(held, &[("prompt_id", "promptId"), ("kind", "kind"), ("created_at", "createdAt"),
            ("skill", "skill"), ("skills", "skills"), ("metadata", "metadata"), ("failure", "failure")]);
        output["content"] = Value::Array(held.get("content").and_then(Value::as_array).into_iter().flatten().map(to_app_prompt_content_value).collect());
        result["heldPrompt"] = output;
    }
    result
}

pub fn to_app_workspace_value(input: &Value) -> Result<Value, String> {
    let record = input.as_object().ok_or("expected workspace object")?;
    Ok(workspace_json(&to_app_workspace(&wire_workspace_from_record(record))))
}

pub fn to_app_host_value(input: &Value) -> Value {
    map_record_fields(input, &[("id", "id"), ("host", "host"), ("identity_file", "identityFile"),
        ("remote_bin", "remoteBin"), ("name", "name"), ("enabled", "enabled"), ("status", "status"),
        ("remote_version", "remoteVersion"), ("connect_error", "connectError"), ("connect_failure", "connectFailure")])
}

pub fn to_app_model_value(input: &Value) -> Value {
    let mut result = map_record_fields(input, &[("model", "id"), ("model", "model"),
        ("provider", "provider"), ("display_name", "displayName"), ("max_context_size", "maxContextSize"),
        ("capabilities", "capabilities"), ("support_efforts", "supportEfforts"), ("default_effort", "defaultEffort")]);
    if let Some(upgrade) = input.get("upgrade") {
        result["upgrade"] = map_record_fields(upgrade, &[("model", "model"),
            ("migration_markdown", "migrationMarkdown"), ("retirement_at", "retirementAt")]);
    }
    result
}

pub fn to_app_provider_value(input: &Value) -> Value {
    map_record_fields(input, &[("id", "id"), ("display_name", "displayName"), ("type", "type"),
        ("base_url", "baseUrl"), ("default_model", "defaultModel"), ("api_key_env", "apiKeyEnv"),
        ("custom_headers", "customHeaders"), ("env", "env"), ("has_api_key", "hasApiKey"),
        ("status", "status"), ("models", "models"), ("registry", "registry")])
}

pub fn to_app_catalog_provider_value(input: &Value) -> Value {
    let mut result = map_record_fields(input, &[("id", "id"), ("name", "name"), ("wire_type", "wireType"),
        ("base_url", "baseUrl"), ("guessed", "guessed"), ("needs_base_url", "needsBaseUrl"),
        ("rejected", "rejected"), ("reject_reason", "rejectReason"), ("env_key", "envKey")]);
    result["models"] = Value::Array(input.get("models").and_then(Value::as_array).into_iter().flatten()
        .map(|model| map_record_fields(model, &[("id", "id"), ("name", "name"),
            ("max_context_size", "maxContextSize"), ("capabilities", "capabilities"), ("reasoning", "reasoning"),
            ("max_output_size", "maxOutputSize"), ("support_efforts", "supportEfforts"), ("off_effort", "offEffort")])).collect());
    result
}

pub fn to_app_config_value(input: &Value) -> Result<Value, String> {
    let record = input.as_object().ok_or("expected config object")?;
    Ok(app_config_json(&to_app_config(&wire_config_from_record(record))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire_session(id: &str) -> WireSession {
        WireSession {
            id: id.to_string(),
            cwd: "/repo".to_string(),
            title: "t".to_string(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-02T00:00:00Z".to_string(),
            activity: "turn".to_string(),
            pending_interaction: Some("approval".to_string()),
            last_turn_outcome: Some("interrupted".to_string()),
            archived: false,
            archived_at: None,
            last_prompt: Some("hi".to_string()),
            workspace_id: Some("w1".to_string()),
            host_id: None,
            metadata: None,
            git: None,
            worktree: None,
            client_kind: None,
            visibility: None,
        }
    }

    #[core::prelude::v1::test]
    fn manifest_points_at_the_ts_source() {
        assert_eq!(TS_SOURCE, "packages/app-core/src/api/daemon/mappers.ts");
        assert_eq!(TS_LINES, 1611);
        assert_eq!(TS_FUNCTIONS.len(), 55);
        assert!(TS_EXPORTS.iter().any(|(name, kind)| *name == "toAppEvent" && *kind == "function"));
        assert!(TS_EXPORTS.iter().any(|(name, kind)| *name == "wireEventSessionId" && *kind == "function"));
    }

    #[core::prelude::v1::test]
    fn maps_new_json_protocol_boundaries_without_optional_defaults() {
        let capability = to_app_capability_status_value(&json!({ "id": "native", "install": { "running": false } }));
        assert_eq!(capability, json!({ "id": "native", "install": { "running": false } }));
        let plugin = to_app_plugin_info_value(&json!({ "id": "p1", "skills": [{ "name": "review" }], "mcpServers": [{ "name": "tools", "enabled": true }] }));
        assert_eq!(plugin["skills"], json!([{ "name": "review" }]));
        assert!(plugin.get("author").is_none());
        assert!(to_wire_mcp_server_locator_value(&json!({ "source": "plugin", "pluginId": "p1" })).is_err());
        assert_eq!(to_wire_mcp_server_locator_value(&json!({ "source": "global", "name": "tools", "extra": true })).unwrap(), json!({ "source": "global", "name": "tools" }));
        let goals = to_app_upcoming_goals_value(&json!({ "goals": [null, { "id": "missing" }, { "id": "g1", "objective": "ship", "created_at": "now" }] }));
        assert_eq!(goals, json!([{ "id": "g1", "objective": "ship", "createdAt": "now", "updatedAt": "" }]));
        let goal = to_app_goal_value(&json!({ "status": "active", "budget": { "remaining_tokens": 0, "over_budget": true } }));
        assert_eq!(goal["budget"]["remainingTokens"], json!(0.0));
        assert_eq!(goal["budget"]["overBudget"], json!(true));
        assert!(goal.get("completionCriterion").is_none());
    }

    #[core::prelude::v1::test]
    fn placeholder_usage_requires_every_counter_to_be_zero() {
        assert!(is_placeholder_session_usage(&AppSessionUsage::default()));
        let usage = AppSessionUsage { contextTokens: 1.0, ..Default::default() };
        assert!(!is_placeholder_session_usage(&usage));
        let usage = AppSessionUsage { turnCount: 2.0, ..Default::default() };
        assert!(!is_placeholder_session_usage(&usage));
        let usage = AppSessionUsage { inputTokens: 3.0, outputTokens: 4.0, ..Default::default() };
        assert!(!is_placeholder_session_usage(&usage));
    }

    #[core::prelude::v1::test]
    fn maps_sessions_with_activity_and_outcome_normalization() {
        let mut wire = wire_session("s1");
        let session = to_app_session(&wire);
        assert!(session.busy);
        assert!(session.mainTurnActive);
        assert_eq!(session.lastTurnReason, "cancelled");
        assert_eq!(session.pendingInteraction, "approval");
        assert_eq!(session.workspaceId, "w1");
        assert_eq!(session.messageCount, 0.0);
        assert!(session.externalOwner.clientIdentity.is_empty());
        assert!(session.pullRequest.is_null());

        wire.activity = "idle".to_string();
        wire.last_turn_outcome = Some("completed".to_string());
        wire.workspace_id = Some(String::new());
        let session = to_app_session(&wire);
        assert!(!session.busy);
        assert!(!session.mainTurnActive);
        assert_eq!(session.lastTurnReason, "completed");
        assert_eq!(session.workspaceId, "");
    }

    #[core::prelude::v1::test]
    fn reads_external_owner_and_parent_session_from_metadata() {
        let mut wire = wire_session("s1");
        wire.metadata = Some(json!({
            "external_lock": { "client_identity": "cli", "client_display_name": "Kimi CLI", "pid": 42 },
            "parent_session_id": "p1",
        }));
        let session = to_app_session(&wire);
        assert_eq!(session.externalOwner.clientIdentity, "cli");
        assert_eq!(session.externalOwner.clientDisplayName, "Kimi CLI");
        assert_eq!(session.externalOwner.pid, 42.0);
        assert_eq!(session.parentSessionId, "p1");

        wire.metadata = Some(json!({ "external_lock": { "client_identity": "cli" } }));
        let session = to_app_session(&wire);
        assert!(session.externalOwner.clientIdentity.is_empty());
        assert_eq!(session.parentSessionId, "");
    }

    #[core::prelude::v1::test]
    fn work_changed_external_owner_distinguishes_null_from_invalid() {
        assert_eq!(to_work_changed_external_owner(Some(&Value::Null)), Some(None));
        assert_eq!(to_work_changed_external_owner(None), None);
        assert_eq!(to_work_changed_external_owner(Some(&json!("x"))), None);
        assert_eq!(
            to_work_changed_external_owner(Some(&json!({ "client_identity": "cli", "pid": 1 }))),
            Some(Some(ExternalSessionOwner {
                clientIdentity: "cli".to_string(),
                clientDisplayName: String::new(),
                pid: 1.0,
            }))
        );
    }

    #[core::prelude::v1::test]
    fn maps_worktree_actions_and_retry_bodies() {
        assert_eq!(session_worktree_action_segment("useLocal"), "use_local");
        assert_eq!(session_worktree_action_segment("cancel"), "cancel");
        let input = crate::packages::app_core::src::api::types::SessionWorktreeRetryInput {
            includeLocalChanges: true,
            useRemote: false,
        };
        let body = to_wire_session_worktree_retry(Some(&input));
        assert_eq!(body.get("include_local_changes"), Some(&json!(true)));
        assert_eq!(body.get("use_remote"), Some(&json!(false)));
        assert!(to_wire_session_worktree_retry(None).is_empty());
    }

    #[core::prelude::v1::test]
    fn converts_worktree_setup_requests_both_ways() {
        let wire = WireWorktreeSetupRequest {
            source_branch: "main".to_string(),
            include_local_changes: Some(true),
            use_remote: None,
        };
        let app = to_app_worktree_setup_request(&wire);
        assert_eq!(app.sourceBranch, "main");
        assert!(app.includeLocalChanges);
        assert!(!app.useRemote);
        let back = to_wire_worktree_setup_request(&app);
        assert_eq!(back.source_branch, "main");
        assert_eq!(back.include_local_changes, Some(true));
        assert_eq!(back.use_remote, Some(false));
    }

    #[core::prelude::v1::test]
    fn maps_session_worktrees_with_setup_steps_and_held_prompts() {
        use crate::packages::app_core::src::api::daemon::wire::{
            WireWorktreeSetup, WireWorktreeSetupStep, WireWorktreeSetupStepKind,
        };
        let wire = WireSessionWorktreeFrame {
            path: Some("/wt".to_string()),
            setup: WireWorktreeSetup {
                status: "ready".to_string(),
                purpose: "create".to_string(),
                steps: vec![WireWorktreeSetupStep {
                    kind: WireWorktreeSetupStepKind::Fetch,
                    state: "done".to_string(),
                    command: Some("git fetch".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            },
            held_prompt: Some(WireWorktreeHeldPrompt {
                prompt_id: "p1".to_string(),
                content: vec![WireMessageContent::Text { text: "hello".to_string() }],
                ..Default::default()
            }),
            ..Default::default()
        };
        let app = to_app_session_worktree(&wire);
        assert_eq!(app.path, "/wt");
        assert_eq!(app.setup.steps[0].kind, "fetch");
        assert_eq!(app.setup.steps[0].command, "git fetch");
        assert_eq!(app.heldPrompt.promptId, "p1");
        assert_eq!(app.heldPrompt.content[0]["type"], "text");
        assert!(app.setup.stoppedStep.is_empty(), "an absent stopped step maps to the empty kind");
    }

    #[core::prelude::v1::test]
    fn maps_git_status_entries_preserving_optional_fields() {
        let mut wire = WireGitStatusResult::default();
        wire.branch = "main".to_string();
        wire.entries.insert("a.ts".to_string(), "M".to_string());
        wire.pullRequest = Some(None);
        let entry = to_git_status_entry(&wire);
        assert_eq!(entry.branch, "main");
        assert_eq!(entry.entries["a.ts"], "M");
        assert!(entry.pullRequest.is_null());
        assert_eq!(entry.upstream, "");
        assert_eq!(entry.pullRequestStatus, "");

        wire.pullRequest = Some(Some(WirePullRequest { number: 7.0, state: "open".to_string(), url: "u".to_string() }));
        wire.pull_request_status = Some(crate::packages::app_core::src::api::daemon::wire::WirePullRequestStatus::Failed);
        let entry = to_git_status_entry(&wire);
        assert_eq!(entry.pullRequest["number"], 7.0);
        assert_eq!(entry.pullRequestStatus, "failed");
    }

    #[core::prelude::v1::test]
    fn maps_pull_request_results_with_details() {
        let data = WirePullRequest { number: 1.0, state: "open".to_string(), url: "u".to_string() };
        let result = to_pull_request_result(Some(&data), &json!({ "pull_request_status": "found", "pull_request_error": "x" }));
        assert_eq!(result.pullRequest["number"], 1.0);
        assert_eq!(result.status, "found");
        assert_eq!(result.error, "x");
        let result = to_pull_request_result(None, &json!(null));
        assert!(result.pullRequest.is_null());
        assert_eq!(result.status, "");
    }

    #[core::prelude::v1::test]
    fn maps_message_content_in_both_directions() {
        let content = WireMessageContent::Image {
            source: WireImageSource::Base64 { media_type: "image/png".to_string(), data: "abc".to_string() },
            name: None,
        };
        let app = to_app_prompt_content(&content);
        assert_eq!(app["type"], "image");
        assert_eq!(app["source"]["kind"], "base64");
        assert_eq!(app["source"]["mediaType"], "image/png");
        assert!(app.get("name").is_none());
        let back = to_wire_message_content(&app);
        assert_eq!(back, content);

        let thinking = WireMessageContent::Thinking { thinking: "t".to_string(), signature: None };
        let app = to_app_prompt_content(&thinking);
        assert_eq!(app["type"], "unknown");
        assert_eq!(app["raw"]["type"], "thinking");

        let file = json!({ "type": "file", "fileId": "f", "name": "n", "mediaType": "m", "size": 3 });
        assert_eq!(
            to_wire_message_content(&file),
            WireMessageContent::File {
                file_id: "f".to_string(),
                name: "n".to_string(),
                media_type: "m".to_string(),
                size: 3.0
            }
        );
    }

    #[core::prelude::v1::test]
    fn maps_prompt_submission_and_approval_response() {
        let submission = PromptSubmission {
            promptId: "p".to_string(),
            planMode: true,
            ..Default::default()
        };
        let wire = to_wire_prompt_submission(&submission);
        assert_eq!(wire.prompt_id, Some("p".to_string()));
        assert_eq!(wire.plan_mode, Some(true));
        assert_eq!(wire.agent_id, None);
        assert_eq!(wire.skills, Some(Vec::new()));

        let response = ApprovalResponse {
            decision: "approved".to_string(),
            ..Default::default()
        };
        let wire = to_wire_approval_response(&response);
        assert_eq!(wire.decision, "approved");
        assert_eq!(wire.scope, None);
        assert_eq!(wire.feedback, None);
    }

    #[core::prelude::v1::test]
    fn maps_question_responses_to_wire_answers() {
        let input = QuestionResponse {
            answers: json!({
                "q1": { "kind": "single", "optionId": "o1" },
                "q2": { "kind": "multi", "optionIds": ["a", "b"] },
                "q3": { "kind": "other", "text": "free" },
                "q4": { "kind": "multiWithOther", "optionIds": ["c"], "otherText": "x" },
                "q5": { "kind": "skipped" },
            }),
            method: "click".to_string(),
            note: String::new(),
        };
        let wire = to_wire_question_response(&input);
        use crate::packages::app_core::src::api::daemon::wire::WireQuestionAnswer;
        assert_eq!(wire.answers["q1"], WireQuestionAnswer::Single { option_id: "o1".to_string() });
        assert_eq!(wire.answers["q2"], WireQuestionAnswer::Multi { option_ids: vec!["a".to_string(), "b".to_string()] });
        assert_eq!(wire.answers["q3"], WireQuestionAnswer::Other { text: "free".to_string() });
        assert_eq!(
            wire.answers["q4"],
            WireQuestionAnswer::MultiWithOther { option_ids: vec!["c".to_string()], other_text: "x".to_string() }
        );
        assert_eq!(wire.answers["q5"], WireQuestionAnswer::Skipped);
        assert_eq!(wire.method, Some("click".to_string()));
        assert_eq!(wire.note, None);
    }

    #[core::prelude::v1::test]
    fn maps_interaction_events() {
        use crate::packages::app_core::src::api::daemon::wire::{
            WireApprovalInteraction, WireApprovalRequest, WireInteractionBase,
        };
        let base = WireInteractionBase {
            session_id: "s1".to_string(),
            agent_id: "a1".to_string(),
            interaction_id: "i1".to_string(),
            status: "pending".to_string(),
            tool_call_id: None,
            request: WireApprovalRequest {
                tool_name: "bash".to_string(),
                action: "run".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let event = to_app_interaction_event(&WireInteraction::Approval(base.clone()));
        assert_eq!(event["type"], "approvalRequested");
        assert_eq!(event["approval"]["toolCallId"], "i1");
        assert_eq!(event["approval"]["toolName"], "bash");

        let mut ended = base;
        ended.status = "ended".to_string();
        ended.outcome = Some("approved".to_string());
        ended.response = Some(WireApprovalResponse {
            decision: "approved".to_string(),
            feedback: Some("ok".to_string()),
            ..Default::default()
        });
        let event = to_app_interaction_event(&WireInteraction::Approval(ended));
        assert_eq!(event["type"], "interactionEnded");
        assert_eq!(event["outcome"], "approved");
        assert_eq!(event["feedback"], "ok");
        assert!(event.get("selectedLabel").is_none());
    }

    #[core::prelude::v1::test]
    fn maps_session_tasks_with_running_and_terminal_states() {
        let mut wire = WireTaskState::default();
        wire.status = "running".to_string();
        wire.outcome = Some("failed".to_string());
        assert_eq!(to_session_task(&wire).state, "running");
        wire.status = "ended".to_string();
        assert_eq!(to_session_task(&wire).state, "failed");
        wire.outcome = None;
        assert_eq!(to_session_task(&wire).state, "lost");
    }

    #[core::prelude::v1::test]
    fn maps_rating_offers_and_reports() {
        let result = WireSessionRatingResult::default();
        assert_eq!(to_app_session_rating_offer(&result), None);
        let result = WireSessionRatingResult {
            appearance: Some(crate::packages::app_core::src::api::daemon::wire::WireSessionRatingAppearance {
                id: "a".to_string(),
                survey: "session".to_string(),
            }),
        };
        let offer = to_app_session_rating_offer(&result).unwrap();
        assert_eq!(offer.appearanceId, "a");
        assert_eq!(
            to_wire_session_rating_report(&json!({ "op": "respond", "appearanceId": "a", "response": "good" })),
            WireSessionRatingReport::Respond { appearance_id: "a".to_string(), response: "good".to_string() }
        );
        assert_eq!(
            to_wire_session_rating_report(&json!({ "op": "abandon", "appearanceId": "a" })),
            WireSessionRatingReport::Abandon { appearance_id: "a".to_string() }
        );
        assert_eq!(
            to_wire_session_rating_report(&json!({ "op": "shown", "appearanceId": "a" })),
            WireSessionRatingReport::Shown { appearance_id: "a".to_string() }
        );
    }

    #[core::prelude::v1::test]
    fn maps_agent_state_and_parses_compacting_time() {
        let state = WireAgentState {
            status: "running".to_string(),
            compacting: true,
            compacting_started_at: Some("1970-01-01T00:00:01.500Z".to_string()),
            plan_mode: true,
            ..Default::default()
        };
        let app = to_app_agent_state(&state);
        assert_eq!(app.status, "running");
        assert_eq!(app.compactingStartedAt, 1500.0);
        assert_eq!(app.model, "");
        assert!(app.specGoal.is_null());
        assert_eq!(app.phase, "");
        assert_eq!(parse_iso_millis("2026-12-22T01:02:03Z"), 1_797_901_323_000.0);
        assert_eq!(parse_iso_millis("2026-12-22T01:02:03.5Z"), 1_797_901_323_500.0);
        assert_eq!(parse_iso_millis("2026-12-22T01:02:03+08:00"), 1_797_901_323_000.0 - 8.0 * 3_600_000.0);
        assert_eq!(parse_iso_millis("not a date"), 0.0);
    }

    #[core::prelude::v1::test]
    fn reads_goal_snapshots_with_camel_and_snake_keys() {
        assert!(to_app_goal(&json!(null)).is_none());
        assert!(to_app_goal(&json!({ "status": "weird" })).is_none());
        let goal = to_app_goal(&json!({
            "status": "active",
            "goal_id": "g1",
            "objective": "do it",
            "turns_used": 2,
            "budget": { "token_budget": 10, "remaining_tokens": 5, "over_budget": true },
        }))
        .unwrap();
        assert_eq!(goal.goalId, "g1");
        assert_eq!(goal.turnsUsed, 2.0);
        assert_eq!(goal.tokenBudget, json!(10.0));
        assert_eq!(goal.remainingTokens, json!(5.0));
        assert!(goal.overBudget);
        assert_eq!(goal.turnBudget, Value::Null);
        let goal = to_app_goal(&json!({ "status": "complete" })).unwrap();
        assert_eq!(goal.goalId, "goal");
        assert_eq!(goal.objective, "");
        assert_eq!(goal.turnsUsed, 0.0);
        assert_eq!(goal.budget, Value::Null);
    }

    #[core::prelude::v1::test]
    fn reads_goal_judges_and_upcoming_goals() {
        assert!(to_app_goal_judge(&json!(null)).is_none());
        assert!(to_app_goal_judge(&json!({ "phase": "started", "mode": "nope" })).is_none());
        let judge = to_app_goal_judge(&json!({
            "phase": "completed", "mode": "completion", "path": "transcript",
            "ok": true, "reason": "fine", "agentId": "a1",
        }))
        .unwrap();
        assert_eq!(judge.path, "transcript");
        assert!(judge.ok);
        assert!(!judge.impossible);
        assert_eq!(judge.agentId, "a1");
        let judge = to_app_goal_judge(&json!({ "phase": "started", "mode": "checkin", "path": "other" })).unwrap();
        assert_eq!(judge.path, "");

        assert!(to_app_upcoming_goals(&json!(null)).is_empty());
        assert!(to_app_upcoming_goals(&json!({ "goals": "x" })).is_empty());
        let goals = to_app_upcoming_goals(&json!({
            "goals": [
                { "id": "g1", "objective": "o1", "completion_criterion": "c", "created_at": "t1", "updated_at": "t2" },
                { "id": "g2" },
                { "objective": "missing id" },
                "junk",
            ],
        }));
        assert_eq!(goals.len(), 1);
        assert_eq!(goals[0].id, "g1");
        assert_eq!(goals[0].completionCriterion, "c");
        assert_eq!(goals[0].createdAt, "t1");
        assert_eq!(goals[0].updatedAt, "t2");
    }

    #[core::prelude::v1::test]
    fn maps_mcp_auth_locators_and_begin_results() {
        let locator = to_wire_mcp_server_locator(&AppMcpServerLocator::Global { name: "n".to_string() });
        assert!(matches!(locator, WireMcpServerLocator::Global(ref global) if global.name == "n"));
        let locator = to_wire_mcp_server_locator(&AppMcpServerLocator::Plugin {
            pluginId: "p".to_string(),
            serverName: "s".to_string(),
        });
        assert!(matches!(locator, WireMcpServerLocator::Plugin(ref plugin) if plugin.pluginId == "p" && plugin.serverName == "s"));

        let already = WireMcpAuthBeginResult::AlreadyAuthorized(Default::default());
        assert_eq!(to_app_mcp_auth_begin_result(&already), json!({ "status": "already-authorized" }));
        let required = WireMcpAuthBeginResult::AuthorizationRequired(
            crate::packages::app_core::src::api::daemon::wire::WireMcpAuthBeginAuthorizationRequired {
                flowId: "f".to_string(),
                authorizationUrl: "https://x".to_string(),
            },
        );
        assert_eq!(
            to_app_mcp_auth_begin_result(&required),
            json!({ "status": "authorization-required", "flowId": "f", "authorizationUrl": "https://x" })
        );
    }

    #[core::prelude::v1::test]
    fn maps_typed_and_envelope_events() {
        let event = WireEvent::Session(crate::packages::app_core::src::api::daemon::wire::WireSessionEvent {
            change: "deleted".to_string(),
            session: wire_session("s1"),
            ..Default::default()
        });
        assert_eq!(to_app_event(&event)["type"], "sessionDeleted");
        assert_eq!(to_app_event(&event)["sessionId"], "s1");

        let invalidated = WireEvent::Invalidated(crate::packages::app_core::src::api::daemon::wire::WireInvalidatedEvent {
            kind: "plugins".to_string(),
            ..Default::default()
        });
        assert_eq!(to_app_event(&invalidated), json!({ "type": "pluginsChanged" }));
        assert_eq!(to_app_event_from_value(&json!({ "type": "invalidated", "kind": "models" }))["type"], "modelCatalogChanged");

        let created = json!({
            "type": "event.session.created",
            "payload": { "session": { "id": "s9", "title": "t", "cwd": "/r", "busy": true } },
        });
        let mapped = to_app_event_from_value(&created);
        assert_eq!(mapped["type"], "sessionCreated");
        assert_eq!(mapped["session"]["id"], "s9");
        assert_eq!(mapped["session"]["busy"], true);
        assert_eq!(mapped["session"]["mainTurnActive"], true, "busy without a known activity maps to turn");

        let archived = json!({
            "type": "event.session.archived",
            "session_id": "s2",
            "payload": { "workspace_id": "w2" },
        });
        assert_eq!(to_app_event_from_value(&archived), json!({
            "type": "sessionArchived", "sessionId": "s2", "workspaceId": "w2",
        }));
        let missing = json!({ "type": "event.session.deleted", "payload": {} });
        assert_eq!(to_app_event_from_value(&missing)["type"], "unknown");

        let meta = json!({
            "type": "session.meta.updated",
            "session_id": "s3",
            "payload": { "patch": { "title": "new", "lastPrompt": "hi" } },
        });
        assert_eq!(to_app_event_from_value(&meta), json!({
            "type": "sessionMetaUpdated", "sessionId": "s3", "title": "new", "lastPrompt": "hi",
        }));

        let catalog = json!({
            "type": "event.model_catalog.changed",
            "payload": {
                "changed": [{ "provider_id": "p", "added": 2 }, { "no_id": true }],
                "unchanged": ["u", 1],
                "failed": [{ "provider": "p", "reason": "boom" }, "junk"],
            },
        });
        let mapped = to_app_event_from_value(&catalog);
        assert_eq!(mapped["changed"][0]["providerName"], "p");
        assert_eq!(mapped["changed"][0]["removed"], 0.0);
        assert_eq!(mapped["unchanged"], json!(["u"]));
        assert_eq!(mapped["failed"][0]["reason"], "boom");

        let work = json!({
            "type": "event.session.work_changed",
            "payload": { "busy": true, "external_owner": null },
        });
        let mapped = to_app_event_from_value(&work);
        assert_eq!(mapped["sessionId"], "__global__");
        assert_eq!(mapped["busy"], true);
        assert!(mapped["externalOwner"].is_null());
        let work = json!({
            "type": "event.session.work_changed",
            "session_id": "s4",
            "payload": { "external_owner": { "client_identity": "cli", "pid": 2 } },
        });
        let mapped = to_app_event_from_value(&work);
        assert_eq!(mapped["sessionId"], "s4");
        assert_eq!(mapped["externalOwner"]["pid"], 2.0);

        let prefs = json!({ "type": "ui_preferences", "payload": { "revision": 3, "changed": { "theme": "dark" } } });
        let mapped = to_app_event_from_value(&prefs);
        assert_eq!(mapped["type"], "uiPreferencesChanged");
        assert_eq!(mapped["revision"], 3.0);
        let bad_prefs = json!({ "type": "ui_preferences", "payload": { "revision": "3" } });
        assert_eq!(to_app_event_from_value(&bad_prefs)["type"], "unknown");

        assert_eq!(to_app_event_from_value(&json!({ "type": "mystery" }))["type"], "unknown");
    }

    #[core::prelude::v1::test]
    fn maps_workspace_events_from_json() {
        let created = json!({ "type": "workspace", "change": "created", "workspace": { "id": "w1", "root": "/r" } });
        let mapped = to_app_event_from_value(&created);
        assert_eq!(mapped["type"], "workspaceCreated");
        assert_eq!(mapped["workspace"]["id"], "w1");
        let deleted = json!({ "type": "workspace", "change": "deleted", "workspace": { "id": "w1", "root": "/r" } });
        assert_eq!(to_app_event_from_value(&deleted), json!({
            "type": "workspaceDeleted", "workspaceId": "w1", "root": "/r",
        }));
        let config = json!({ "type": "config", "config": { "default_provider": "kimi" } });
        let mapped = to_app_event_from_value(&config);
        assert_eq!(mapped["type"], "configChanged");
        assert_eq!(mapped["changedFields"], json!([]));
        assert_eq!(mapped["config"]["defaultProvider"], "kimi");
    }

    #[core::prelude::v1::test]
    fn reads_wire_event_session_ids() {
        let event = WireEvent::Session(crate::packages::app_core::src::api::daemon::wire::WireSessionEvent {
            session: wire_session("s1"),
            ..Default::default()
        });
        assert_eq!(wire_event_session_id(&event), "s1");
        let event = WireEvent::Unknown(crate::packages::app_core::src::api::daemon::wire::WireEventUnknown {
            session_id: Some("s2".to_string()),
            ..Default::default()
        });
        assert_eq!(wire_event_session_id(&event), "s2");
        let event = WireEvent::Unknown(Default::default());
        assert_eq!(wire_event_session_id(&event), "__global__");
    }

    #[core::prelude::v1::test]
    fn maps_hosts_models_providers_and_config() {
        let host = to_app_host(&WireHost::default());
        assert_eq!(host.status, "");
        assert!(host.connectFailure.is_null());

        let model = to_app_model(&WireModel {
            provider: "kimi".to_string(),
            model: "k2".to_string(),
            max_context_size: 100.0,
            ..Default::default()
        });
        assert_eq!(model.id, "k2");
        assert_eq!(model.provider, "kimi");
        assert!(model.upgrade.is_null());

        let provider = to_app_provider(&WireProvider::default());
        assert!(provider.registry.id.is_empty());

        let config = to_app_config(&WireConfig::default());
        assert!(config.providers.as_object().unwrap().is_empty());
        assert_eq!(config.defaultProvider, "");
        assert!(!config.telemetry);
    }

    #[core::prelude::v1::test]
    fn maps_plugin_locales_and_entries() {
        let raw = json!({
            "default_locale": "en",
            "en": { "display_name": "Name", "short_description": "Short" },
            "flag": true,
        });
        let locale = to_app_plugin_marketplace_locale(
            &raw.as_object().unwrap().clone().into_iter().collect(),
        );
        assert_eq!(locale["defaultLocale"], "en");
        assert_eq!(locale["en"]["displayName"], "Name");
        assert_eq!(locale["en"]["shortDescription"], "Short");
        assert_eq!(locale["en"]["longDescription"], Value::Null);
        assert_eq!(locale["flag"], true);
    }

    #[core::prelude::v1::test]
    fn maps_queued_input_agent_availability_and_new_config_sections() {
        let queued = to_app_queued_input(&WireQueuedInput {
            prompt_id: "p1".to_string(),
            user_message_id: Some("m1".to_string()),
            content: Some(vec![WireMessageContent::Text { text: "hello".to_string() }]),
            skills: Some(vec![crate::packages::app_core::src::api::daemon::wire::WireQueuedInputSkill {
                name: "review".to_string(),
                path: Some("/skills/review".to_string()),
                args: None,
            }]),
            client_metadata: Some(json!({ "source": "desktop" })),
            created_at: "2026-12-28T00:00:00Z".to_string(),
        });
        assert_eq!(queued.promptId, "p1");
        assert_eq!(queued.content.len(), 1);
        assert_eq!(queued.skills.as_ref().unwrap()[0].name, "review");
        assert_eq!(queued.skills.as_ref().unwrap()[0].path, "/skills/review");
        assert_eq!(queued.createdAt, "2026-12-28T00:00:00Z");

        let agent = to_app_agent_state(&WireAgentState {
            status: "running".to_string(),
            pending_compaction: Some(crate::packages::app_core::src::api::daemon::wire::WirePendingCompaction {
                prompt_id: "p2".to_string(),
                instruction: Some("keep tests".to_string()),
            }),
            plan_mode_available: true,
            swarm_mode_available: true,
            tower_mode_available: false,
            goal_mode_available: true,
            ..Default::default()
        });
        assert_eq!(agent.pendingCompaction.as_ref().unwrap().promptId, "p2");
        assert_eq!(agent.pendingCompaction.as_ref().unwrap().instruction.as_deref(), Some("keep tests"));
        assert!(agent.planModeAvailable);
        assert!(agent.swarmModeAvailable);
        assert!(!agent.towerModeAvailable);
        assert!(agent.goalModeAvailable);

        let config = to_app_config(&WireConfig {
            auto_review: Some(json!({ "model": "k2", "reviewer": "edge_necessary", "timeout_ms": 1500.0 })),
            tools: Some(json!({ "web": true })),
            edge: Some(json!({ "enabled": true, "idle_unload_ms": 30000.0, "local_refiner": true })),
            draft_review: Some(json!({ "timeout_ms": 5000.0 })),
            completion_guard: Some(json!({ "enabled": true, "activation_tier": "strict", "refiner_enabled": true })),
            ..Default::default()
        });
        assert_eq!(config.autoReview, json!({ "model": "k2", "reviewer": "edge_necessary", "timeoutMs": 1500.0 }));
        assert_eq!(config.tools, json!({ "web": true }));
        assert_eq!(config.edge["idleUnloadMs"], json!(30000.0));
        assert_eq!(config.edge["localRefiner"], json!(true));
        assert_eq!(config.draftReview, json!({ "timeoutMs": 5000.0 }));
        assert_eq!(config.completionGuard["activationTier"], json!("strict"));
        assert_eq!(config.completionGuard["refinerEnabled"], json!(true));
    }
}
