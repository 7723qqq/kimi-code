//! Port of `packages/app-client/src/testing/workspaceRig.ts` (235 lines).
//!
//! The TS rig is a testing factory: it wires the workspace composables
//! together (selection, route, prompt pipeline, session actions, boot), installs
//! the workspaces / goal / mode hooks and returns one flat handle object.
//! Almost every entry of that object is a forward to a sub-handle; the logic
//! the rig owns is `sendTowerPrompt`, the inline `isCompactionRunning` guard it
//! hands to the session actions, the goal-start confirmation and the two hook
//! installations. Rust ports exactly those, plus the deps interface, and keeps
//! the composition entries in [`RIG_ENTRIES`] mapped to the module that owns
//! them. Callbacks the TS reads from Vue refs, Pinia stores or raw state are
//! injectable trait methods here; the stores that already have Rust ports are
//! reused through traits with a default implementation.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::cell::RefCell;
use std::rc::Rc;

use crate::packages::app_client::src::client::draft_promotion::{
    get_draft_promotion_global, DraftPromotion,
};
use crate::packages::app_client::src::client::sessionRoute::DraftEntry;
use crate::packages::app_client::src::client::sessionSelection::SelectOptions;
use crate::packages::app_client::src::client::useModelProviderState::PersistSessionProfilePatch;
use crate::packages::app_client::src::composables::use_confirm_dialog::{
    ConfirmDialogState, ConfirmOptions, ConfirmVariant, OpenConfirmOutcome,
};
use crate::packages::app_client::src::lib::chat_gate::ChatGateVerdict;
use crate::packages::app_client::src::lib::workspaceHooks::{
    configureWorkspaceHooks, HookFn, WorkspaceHookOptions, WorkspaceHookRegistry,
};
use crate::packages::app_client::src::stores::mode::{modeStore, ModeStore};
use crate::packages::app_core::src::api::types::AppSession;
use crate::packages::app_core::src::client::types::ActivityState;
use crate::packages::app_core::src::contracts::{translate, Translator};
use crate::packages::app_composer::src::model::snapshot::ComposerDocumentSnapshot;

pub const TS_SOURCE: &str = "packages/app-client/src/testing/workspaceRig.ts";
pub const TS_LINES: usize = 235;

pub const TS_FUNCTIONS: &[&str] = &["createWorkspaceRig"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WorkspaceRigDeps", "interface"),
    ("WorkspaceRig", "type"),
    ("createWorkspaceRig", "function"),
];

/// Every entry `createWorkspaceRig` returns (TS lines 154-232), with the
/// sub-handle it comes from. `rig` marks the one entry the rig computes.
pub const RIG_ENTRIES: &[(&str, &str)] = &[
    ("initialized", "boot"),
    ("bootStage", "boot"),
    ("bootRetries", "boot"),
    ("listAllSessionsGlobal", "sessionList"),
    ("load", "boot"),
    ("loadMoreSessions", "sessionList"),
    ("loadAllSessions", "sessionList"),
    ("ensureFlatSessions", "sessionList"),
    ("loadMoreFlatSessions", "sessionList"),
    ("ensureDoneSessions", "sessionList"),
    ("loadMoreDoneSessions", "sessionList"),
    ("createPromptEnvelope", "pipeline"),
    ("startSessionAndSendPrompt", "pipeline"),
    ("startSessionAndActivateSkill", "pipeline"),
    ("activateSkill", "pipeline"),
    ("startSessionAndOpenSideChat", "pipeline"),
    ("getDraftPromotion", "draftPromotion"),
    ("writeSessionUrl", "route"),
    ("openDraft", "route"),
    ("leaveToDraft", "route"),
    ("leaveSession", "route"),
    ("openSessionAdmin", "route"),
    ("closeSessionAdmin", "route"),
    ("fetchSessionIntoList", "selection"),
    ("bindSessionRoute", "route"),
    ("sessionRouter", "route"),
    ("selectSession", "selection"),
    ("submitPromptInternal", "pipeline"),
    ("maybeGenerateSessionTitle", "sessionList"),
    ("sendPrompt", "pipeline"),
    ("wouldEnqueuePrompt", "pipeline"),
    ("wouldSteerPrompt", "pipeline"),
    ("steerPrompt", "pipeline"),
    ("steerPromptDirect", "pipeline"),
    ("steerQueued", "pipeline"),
    ("resumeQueueIfIdle", "pipeline"),
    ("uploadImage", "pipeline"),
    ("enqueue", "pipeline"),
    ("unqueue", "pipeline"),
    ("reorderQueue", "pipeline"),
    ("abortCurrentPrompt", "pipeline"),
    ("flushQueueHead", "pipeline"),
    ("syncWorktreeHold", "pipeline"),
    ("runSessionWorktreeAction", "pipeline"),
    ("refreshSessionWarnings", "warnings"),
    ("markSessionWarningShown", "warnings"),
    ("setPlanMode", "mode"),
    ("togglePlanMode", "mode"),
    ("setSwarmMode", "mode"),
    ("toggleSwarmMode", "mode"),
    ("setTowerMode", "mode"),
    ("toggleTowerMode", "mode"),
    ("sendTowerPrompt", "rig"),
    ("setGoalMode", "mode"),
    ("toggleGoalMode", "mode"),
    ("createGoalObjective", "goalActions"),
    ("createGoal", "goalActions"),
    ("controlGoal", "goalActions"),
    ("editGoalObjective", "goalActions"),
    ("setPermission", "permissions"),
    ("dismissWarning", "warnings"),
    ("renameSession", "sessionList"),
    ("regenerateSessionTitle", "sessionList"),
    ("archiveSession", "sessionList"),
    ("applySessionsArchivedLocally", "sessionList"),
    ("applyRemoteSessionArchived", "sessionList"),
    ("applyRemoteSessionRestored", "sessionList"),
    ("notePoolInsert", "sessionList"),
    ("noteSessionDeleted", "sessionList"),
    ("exportSession", "sessionActions"),
    ("restoreSession", "sessionList"),
    ("loadArchivedSessions", "sessionList"),
    ("logout", "auth"),
    ("compact", "sessionActions"),
    ("forkSession", "sessionActions"),
    ("undo", "sessionActions"),
    ("refreshSessionSidecars", "selection"),
];

// ---------------------------------------------------------------------------
// Prompt envelope types (`client/types.ts`).

/// `PromptSkillActivation` from `client/types.ts`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptSkillActivation {
    pub name: String,
    pub path: Option<String>,
    pub args: Option<String>,
}

/// `PromptEnvelope` from `client/types.ts`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptEnvelope {
    pub text: String,
    pub snapshot: Option<ComposerDocumentSnapshot>,
    pub attachments: Vec<PromptAttachment>,
    pub skills: Vec<PromptSkillActivation>,
}

/// `PromptEnvelopeContent`: attachments and skills are optional.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptEnvelopeContent {
    pub text: String,
    pub snapshot: Option<ComposerDocumentSnapshot>,
    pub attachments: Option<Vec<PromptAttachment>>,
    pub skills: Option<Vec<PromptSkillActivation>>,
}

/// `createPromptEnvelope`: copy the lists, defaulting missing ones to empty.
/// The TS `structuredClone(snapshot)` only detaches the snapshot from the
/// reactive proxy; an owned Rust value already owns its data.
pub fn create_prompt_envelope(input: PromptEnvelopeContent) -> PromptEnvelope {
    PromptEnvelope {
        text: input.text,
        snapshot: input.snapshot,
        attachments: input.attachments.unwrap_or_default(),
        skills: input.skills.unwrap_or_default(),
    }
}

/// `mainUndoTarget` result: the turn id and the text it refills.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MainUndoTarget {
    pub turnId: String,
    pub text: String,
}

// ---------------------------------------------------------------------------
// `promptBacklog` and its consumers in `usePromptPipeline.ts`.

/// `'busy' | 'lined-up' | 'clear'`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PromptBacklog {
    Busy,
    LinedUp,
    #[default]
    Clear,
}

impl PromptBacklog {
    pub fn as_str(self) -> &'static str {
        match self {
            PromptBacklog::Busy => "busy",
            PromptBacklog::LinedUp => "lined-up",
            PromptBacklog::Clear => "clear",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "busy" => PromptBacklog::Busy,
            "lined-up" => PromptBacklog::LinedUp,
            _ => PromptBacklog::Clear,
        }
    }
}

/// The inputs `promptBacklog(sid)` reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BacklogInputs {
    /// `activity.value === 'idle'`.
    pub activity_idle: bool,
    /// `promptStore().inFlightBySession[sid]`.
    pub in_flight: bool,
    /// `worktreeGated(sid)`.
    pub worktree_gated: bool,
    /// `promptStore().isCompactFlushHeld(sid)`.
    pub compact_flush_held: bool,
    /// `isCompacting?.(sid) === true`.
    pub compacting: bool,
    /// `promptStore().queuedBySession[sid]?.length ?? 0`.
    pub queued: usize,
    /// `promptStore().isSteerInFlight(sid)`.
    pub steer_in_flight: bool,
}

/// `promptBacklog`: a running or gated session is busy; a held compact,
/// queued prompts or an in-flight steer are lined up; otherwise clear.
pub fn prompt_backlog(inputs: BacklogInputs) -> PromptBacklog {
    if !inputs.activity_idle || inputs.in_flight || inputs.worktree_gated {
        return PromptBacklog::Busy;
    }
    if inputs.compact_flush_held
        || inputs.compacting
        || inputs.queued > 0
        || inputs.steer_in_flight
    {
        return PromptBacklog::LinedUp;
    }
    PromptBacklog::Clear
}

/// `wouldEnqueuePrompt(sid?)`: the resolved target has a non-clear backlog.
pub fn would_enqueue_prompt(target: Option<&str>, backlog: PromptBacklog) -> bool {
    target.is_some() && backlog != PromptBacklog::Clear
}

/// `wouldSteerPrompt(sid?)`: not gated, backlog lined up, and tower mode on
/// (`steersIntoRunningTurn` = `modeStore().towerModeBySession[sid] ?? false`).
pub fn would_steer_prompt(
    target: Option<&str>,
    worktree_gated: bool,
    backlog: PromptBacklog,
    tower_mode: bool,
) -> bool {
    if target.is_none() || worktree_gated {
        return false;
    }
    backlog != PromptBacklog::Clear && tower_mode
}

// ---------------------------------------------------------------------------
// `sendTowerPrompt`.

/// Where `sendTowerPrompt` goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TowerPromptRoute {
    /// No session and no active workspace: the TS function returns early.
    NoWorkspace,
    /// No session: `startSessionAndSendPrompt(wsId, envelope)`.
    StartSession,
    /// Busy session in tower mode: `steerPrompt(envelope)`.
    Steer,
    /// Otherwise `sendPrompt(envelope, editText)`.
    Send,
}

/// The branch of `sendTowerPrompt` once the session and workspace are read:
/// `busy = activity.value !== 'idle' || inFlightBySession[sid]`, and a busy
/// session only steers when `towerModeBySession[sid]` is on.
pub fn tower_prompt_route(
    has_session: bool,
    has_workspace: bool,
    activity_idle: bool,
    in_flight: bool,
    tower_mode: bool,
) -> TowerPromptRoute {
    if !has_session {
        return if has_workspace {
            TowerPromptRoute::StartSession
        } else {
            TowerPromptRoute::NoWorkspace
        };
    }
    if (!activity_idle || in_flight) && tower_mode {
        TowerPromptRoute::Steer
    } else {
        TowerPromptRoute::Send
    }
}

/// The store reads the rig's logic needs: `sessionsStore().activeSessionId`,
/// `workspacesStore().activeWorkspaceId`, the prompt store's per-session flags
/// and `modeStore().towerModeBySession`.
pub trait WorkspaceStoresDeps {
    /// Defaults to the ported sessions store.
    fn active_session_id(&self) -> Option<String> {
        crate::packages::app_client::src::stores::sessions::active_session_id()
    }
    fn active_workspace_id(&self) -> Option<String>;
    fn prompt_in_flight(&self, session_id: &str) -> bool;
    fn is_compact_flush_held(&self, session_id: &str) -> bool;
    fn tower_mode(&self, session_id: &str) -> bool;
    fn queued(&self, session_id: &str) -> usize;
    fn steer_in_flight(&self, session_id: &str) -> bool;
    fn worktree_gated(&self, session_id: &str) -> bool;
    /// `sessionListStore().listAllSessionsGlobal`.
    fn list_all_sessions_global(&self) -> bool {
        false
    }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopWorkspaceStoresDeps {
    pub active_workspace: Option<String>,
}

impl WorkspaceStoresDeps for DesktopWorkspaceStoresDeps {
    fn active_workspace_id(&self) -> Option<String> { self.active_workspace.clone() }
    fn prompt_in_flight(&self, _session_id: &str) -> bool { false }
    fn is_compact_flush_held(&self, _session_id: &str) -> bool { false }
    fn tower_mode(&self, _session_id: &str) -> bool { false }
    fn queued(&self, _session_id: &str) -> usize { 0 }
    fn steer_in_flight(&self, _session_id: &str) -> bool { false }
    fn worktree_gated(&self, _session_id: &str) -> bool { false }
}

/// The pipeline calls the rig forwards.
pub trait PromptPipelineHandle {
    fn start_session_and_send_prompt(
        &mut self,
        workspace_id: &str,
        prompt: &PromptEnvelope,
    ) -> StartSessionOutcome;
    fn steer_prompt(&mut self, prompt: &PromptEnvelope, edit_text: Option<&str>) -> SteerOutcome;
    fn send_prompt(&mut self, prompt: &PromptEnvelope, edit_text: Option<&str>) -> PromptSendOutcome;
}

/// `startSessionAndSendPrompt` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartSessionOutcome {
    pub sessionId: Option<String>,
    pub promptRejected: bool,
    pub concurrent: bool,
}

pub type PromptSendOutcome = String;
pub type SteerOutcome = String;

/// `sendTowerPrompt`: with no active workspace nothing happens; with no
/// session one is started in the workspace; a busy session in tower mode is
/// steered; otherwise the prompt is sent.
pub fn send_tower_prompt(
    stores: &dyn WorkspaceStoresDeps,
    pipeline: &mut dyn PromptPipelineHandle,
    activity: &str,
    text: &str,
    edit_text: Option<&str>,
) -> TowerPromptRoute {
    let Some(sid) = stores.active_session_id() else {
        let Some(ws_id) = stores.active_workspace_id() else {
            return TowerPromptRoute::NoWorkspace;
        };
        let prompt = create_prompt_envelope(PromptEnvelopeContent {
            text: text.to_string(),
            ..PromptEnvelopeContent::default()
        });
        pipeline.start_session_and_send_prompt(&ws_id, &prompt);
        return TowerPromptRoute::StartSession;
    };
    let route = tower_prompt_route(
        true,
        true,
        activity == "idle",
        stores.prompt_in_flight(&sid),
        stores.tower_mode(&sid),
    );
    let prompt = create_prompt_envelope(PromptEnvelopeContent {
        text: text.to_string(),
        ..PromptEnvelopeContent::default()
    });
    match route {
        TowerPromptRoute::Steer => {
            pipeline.steer_prompt(&prompt, None);
        }
        _ => {
            pipeline.send_prompt(&prompt, edit_text);
        }
    }
    route
}

/// The backlog for one session from the stores plus the optional
/// `isCompacting` dep.
pub fn backlog_for(
    stores: &dyn WorkspaceStoresDeps,
    activity: &str,
    is_compacting: Option<&dyn Fn(&str) -> bool>,
    sid: &str,
) -> PromptBacklog {
    prompt_backlog(BacklogInputs {
        activity_idle: activity == "idle",
        in_flight: stores.prompt_in_flight(sid),
        worktree_gated: stores.worktree_gated(sid),
        compact_flush_held: stores.is_compact_flush_held(sid),
        compacting: is_compacting.map(|check| check(sid)).unwrap_or(false),
        queued: stores.queued(sid),
        steer_in_flight: stores.steer_in_flight(sid),
    })
}

// ---------------------------------------------------------------------------
// `isCompactionRunning` handed to `createSessionActions`.

/// `isCompactionRunning(sessionId)`:
/// `promptStore().isCompactFlushHeld(sessionId) || deps.isCompacting?.(sessionId) === true`.
pub fn is_compaction_running(compact_flush_held: bool, is_compacting: Option<bool>) -> bool {
    compact_flush_held || is_compacting == Some(true)
}

// ---------------------------------------------------------------------------
// `configureWorkspaceHooks` inputs.

/// `confirmGoalStart` options:
/// `{ title: t('workspace.goalStartTitle'), message: t('workspace.goalStartConfirm', { objective }), variant: 'primary' }`.
pub fn goal_start_confirmation(t: &Translator<'_>, objective: &str) -> ConfirmOptions {
    ConfirmOptions {
        title: translate(t, "workspace.goalStartTitle", &[]),
        message: Some(translate(
            t,
            "workspace.goalStartConfirm",
            &[("objective", Value::String(objective.to_string()))],
        )),
        variant: Some(ConfirmVariant::Primary),
        ..ConfirmOptions::default()
    }
}

/// `confirm(options)` against the dialog: open, then settle confirmed.
/// A busy dialog rejects the request and returns false.
pub fn confirm_goal_start(
    dialog: &mut ConfirmDialogState,
    t: &Translator<'_>,
    objective: &str,
) -> bool {
    let options = goal_start_confirmation(t, objective);
    if dialog.open(options, None) == OpenConfirmOutcome::RejectedBusy {
        return false;
    }
    dialog
        .settle(true)
        .map(|result| result.confirmed)
        .unwrap_or(false)
}

/// The `Pick<GoalHooks, 'createDraftSession' | 'sendPrompt' | 'steerPromptDirect' | 'submitPromptInternal' | 'flushQueueHead'>` the rig takes from the pipeline. Every TS entry is required.
#[derive(Clone)]
pub struct RigPipelineHooks {
    pub create_draft_session: HookFn,
    pub send_prompt: HookFn,
    pub steer_prompt_direct: HookFn,
    pub submit_prompt_internal: HookFn,
    pub flush_queue_head: HookFn,
}

/// `configureWorkspaceHooks(options)` as the rig calls it: the mode hooks take
/// the profile writer and the swarm notice, the goal hooks the pipeline
/// entries, the permissions hooks the profile writer again.
pub fn configure_rig_hooks(
    registry: &mut impl WorkspaceHookRegistry,
    persist_session_profile: HookFn,
    confirm_goal_start: HookFn,
    notify_swarm_enabled: HookFn,
    push_operation_failure: HookFn,
    pipeline: RigPipelineHooks,
) {
    configureWorkspaceHooks(
        registry,
        WorkspaceHookOptions {
            persist_session_profile,
            confirm_goal_start,
            create_draft_session: pipeline.create_draft_session,
            send_prompt: pipeline.send_prompt,
            steer_prompt_direct: pipeline.steer_prompt_direct,
            submit_prompt_internal: pipeline.submit_prompt_internal,
            flush_queue_head: pipeline.flush_queue_head,
        },
        notify_swarm_enabled,
        push_operation_failure,
    );
}

// ---------------------------------------------------------------------------
// `setWorkspacesHooks`.

/// The hooks the workspaces store receives.
pub struct WorkspacesHooks<'a> {
    pub selectSession: Box<dyn FnMut(&str, Option<&SelectOptions>) + 'a>,
    pub openDraft: Box<dyn FnMut(Option<DraftEntry>) + 'a>,
    pub leaveToDraft: Box<dyn FnMut() + 'a>,
}

/// The store slot `setWorkspacesHooks` writes into.
pub trait WorkspacesHookRegistry {
    fn set_workspaces_hooks(&mut self, hooks: Option<WorkspacesHooks<'_>>);
}

/// `setWorkspacesHooks({ selectSession, openDraft, leaveToDraft })`.
pub fn set_workspaces_hooks<'a>(
    registry: &mut impl WorkspacesHookRegistry,
    select_session: Box<dyn FnMut(&str, Option<&SelectOptions>) + 'a>,
    open_draft: Box<dyn FnMut(Option<DraftEntry>) + 'a>,
    leave_to_draft: Box<dyn FnMut() + 'a>,
) {
    registry.set_workspaces_hooks(Some(WorkspacesHooks {
        selectSession: select_session,
        openDraft: open_draft,
        leaveToDraft: leave_to_draft,
    }));
}

// ---------------------------------------------------------------------------
// Deps and handle.

/// `rawState` the rig mutates (`mainView`, `sessionLoading`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtendedState {
    pub mainView: String,
    pub sessionLoading: bool,
}

/// `WorkspaceRigDeps` (TS lines 32-59), field for field. Promise-returning
/// callbacks settle synchronously in Rust and return their value.
pub struct WorkspaceRigDeps {
    /// `sideChat: UseSideChat` - forwarded to the pipeline.
    pub sideChat: Value,
    /// `modelProvider: UseModelProviderState` - forwarded to the selection
    /// and the pipeline.
    pub modelProvider: Value,
    /// `activity: ComputedRef<ActivityState>` - read through `.value`.
    pub activity: ActivityState,
    /// `updateSession: (id, update) => void`.
    pub updateSession: Box<dyn FnMut(&str, &mut dyn FnMut(&AppSession) -> AppSession)>,
    /// `upsertSessionSorted: (session) => void`.
    pub upsertSessionSorted: Box<dyn FnMut(AppSession)>,
    /// `appendSession: (session) => void`.
    pub appendSession: Box<dyn FnMut(AppSession)>,
    /// `unpinSessions: (ids) => void`.
    pub unpinSessions: Box<dyn FnMut(&[String])>,
    /// `setActiveSessionId: (id | undefined) => void`.
    pub setActiveSessionId: Box<dyn FnMut(Option<&str>)>,
    /// `nextOptimisticMsgId: () => string`.
    pub nextOptimisticMsgId: Box<dyn FnMut() -> String>,
    /// `mainUndoTarget: (sessionId, turnId?) => { turnId, text } | null`.
    pub mainUndoTarget: Box<dyn FnMut(&str, Option<&str>) -> Option<MainUndoTarget>>,
    /// `isMainTurnRunning?: (sessionId) => boolean`.
    pub isMainTurnRunning: Option<Box<dyn Fn(&str) -> bool>>,
    /// `hasUnechoedPrompt?: (sessionId) => boolean`.
    pub hasUnechoedPrompt: Option<Box<dyn Fn(&str) -> bool>>,
    /// `isCompacting?: (sessionId) => boolean`.
    pub isCompacting: Option<Box<dyn Fn(&str) -> bool>>,
    /// `isMainWaitForWaiting?: (sessionId) => boolean`.
    pub isMainWaitForWaiting: Option<Box<dyn Fn(&str) -> bool>>,
    /// `promptIdToAbort?: (sessionId) => string | undefined`.
    pub promptIdToAbort: Option<Box<dyn Fn(&str) -> Option<String>>>,
    /// `connectEventsIfNeeded?: () => void`.
    pub connectEventsIfNeeded: Option<Box<dyn FnMut()>>,
    /// `hasLoadedMessages: (sessionId) => boolean`.
    pub hasLoadedMessages: Box<dyn Fn(&str) -> bool>,
    /// `whenMainConversationLoaded?: (sessionId) => Promise<void>`.
    pub whenMainConversationLoaded: Option<Box<dyn FnMut(&str)>>,
    /// `markSessionStatusSettled: (sessionId) => void`.
    pub markSessionStatusSettled: Box<dyn FnMut(&str)>,
    /// `persistSessionProfile: (patch, sessionId?, preserveDraftThinking?) => Promise<boolean>`.
    pub persistSessionProfile:
        Box<dyn FnMut(&PersistSessionProfilePatch, Option<&str>, Option<bool>) -> bool>,
    /// `whenSessionProfileSettled: (sid) => Promise<boolean>`.
    pub whenSessionProfileSettled: Box<dyn Fn(&str) -> bool>,
    /// `mapSendAuthFailure?: (err, sid?) => Promise<ChatGateVerdict | null>`.
    pub mapSendAuthFailure:
        Option<Box<dyn FnMut(&Value, Option<&str>) -> Option<ChatGateVerdict>>>,
    /// `workspaceBoot.initialized` (the boot port keeps no handle).
    pub initialized: bool,
    /// `workspaceBoot.bootStage`.
    pub bootStage: Option<String>,
    /// `workspaceBoot.bootRetries`.
    pub bootRetries: u64,
    /// `sessionListStore().listAllSessionsGlobal`.
    pub listAllSessionsGlobal: bool,
}

impl WorkspaceRigDeps {
    pub fn new() -> Self {
        Self {
            sideChat: Value::Null,
            modelProvider: Value::Null,
            activity: "idle".to_string(),
            updateSession: Box::new(|_, _| {}),
            upsertSessionSorted: Box::new(|_| {}),
            appendSession: Box::new(|_| {}),
            unpinSessions: Box::new(|_| {}),
            setActiveSessionId: Box::new(|_| {}),
            nextOptimisticMsgId: Box::new(String::new),
            mainUndoTarget: Box::new(|_, _| None),
            isMainTurnRunning: None,
            hasUnechoedPrompt: None,
            isCompacting: None,
            isMainWaitForWaiting: None,
            promptIdToAbort: None,
            connectEventsIfNeeded: None,
            hasLoadedMessages: Box::new(|_| false),
            whenMainConversationLoaded: None,
            markSessionStatusSettled: Box::new(|_| {}),
            persistSessionProfile: Box::new(|_, _, _| true),
            whenSessionProfileSettled: Box::new(|_| true),
            mapSendAuthFailure: None,
            initialized: false,
            bootStage: None,
            bootRetries: 0,
            listAllSessionsGlobal: false,
        }
    }
}

impl Default for WorkspaceRigDeps {
    fn default() -> Self {
        Self::new()
    }
}

/// `WorkspaceRig = ReturnType<typeof createWorkspaceRig>`. The sub-handle
/// entries are documented in [`RIG_ENTRIES`]; this struct owns the state the
/// rig itself keeps and the entries it computes.
pub struct WorkspaceRig<'a> {
    pub rawState: Rc<RefCell<ExtendedState>>,
    pub deps: WorkspaceRigDeps,
    pub mode: ModeStore,
    pipeline: &'a mut dyn PromptPipelineHandle,
    stores: &'a mut dyn WorkspaceStoresDeps,
    /// `workspaceBoot.initialized`.
    pub initialized: bool,
    /// `workspaceBoot.bootStage`.
    pub bootStage: Option<String>,
    /// `workspaceBoot.bootRetries`.
    pub bootRetries: u64,
    /// `sessionListStore().listAllSessionsGlobal`.
    pub listAllSessionsGlobal: bool,
}

/// `createWorkspaceRig(rawState, deps)`: build the handle over the injected
/// stores and prompt pipeline.
pub fn create_workspace_rig<'a>(
    raw_state: ExtendedState,
    deps: WorkspaceRigDeps,
    pipeline: &'a mut dyn PromptPipelineHandle,
    stores: &'a mut dyn WorkspaceStoresDeps,
) -> WorkspaceRig<'a> {
    let initialized = deps.initialized;
    let boot_stage = deps.bootStage.clone();
    let boot_retries = deps.bootRetries;
    let list_all_sessions_global = deps.listAllSessionsGlobal || stores.list_all_sessions_global();
    WorkspaceRig {
        rawState: Rc::new(RefCell::new(raw_state)),
        initialized,
        bootStage: boot_stage,
        bootRetries: boot_retries,
        listAllSessionsGlobal: list_all_sessions_global,
        deps,
        mode: modeStore(),
        pipeline,
        stores,
    }
}

impl<'a> WorkspaceRig<'a> {
    /// `sendTowerPrompt(text, editText?)`.
    pub fn sendTowerPrompt(&mut self, text: &str, edit_text: Option<&str>) -> TowerPromptRoute {
        let activity = self.deps.activity.clone();
        send_tower_prompt(
            &*self.stores,
            &mut *self.pipeline,
            &activity,
            text,
            edit_text,
        )
    }

    /// `isCompactionRunning` passed to `createSessionActions`.
    pub fn isCompactionRunning(&self, session_id: &str) -> bool {
        is_compaction_running(
            self.stores.is_compact_flush_held(session_id),
            self.deps
                .isCompacting
                .as_ref()
                .map(|check| (check.as_ref())(session_id)),
        )
    }

    /// `promptPipeline.wouldEnqueuePrompt(sid?)`.
    pub fn wouldEnqueuePrompt(&mut self, session_id: Option<&str>) -> bool {
        let target = session_id
            .map(str::to_string)
            .or_else(|| self.stores.active_session_id());
        let Some(target) = target else {
            return false;
        };
        let check = self.deps.isCompacting.as_deref();
        let activity = self.deps.activity.clone();
        let backlog = backlog_for(&*self.stores, &activity, check, &target);
        would_enqueue_prompt(Some(&target), backlog)
    }

    /// `promptPipeline.wouldSteerPrompt(sid?)`.
    pub fn wouldSteerPrompt(&mut self, session_id: Option<&str>) -> bool {
        let target = session_id
            .map(str::to_string)
            .or_else(|| self.stores.active_session_id());
        let Some(target) = target else {
            return false;
        };
        let check = self.deps.isCompacting.as_deref();
        let activity = self.deps.activity.clone();
        let backlog = backlog_for(&*self.stores, &activity, check, &target);
        would_steer_prompt(
            Some(&target),
            self.stores.worktree_gated(&target),
            backlog,
            self.stores.tower_mode(&target),
        )
    }

    /// `getDraftPromotion` from `client/draftPromotion`.
    pub fn getDraftPromotion(&self) -> Option<DraftPromotion> {
        get_draft_promotion_global()
    }

    pub fn setPlanMode(&self, on: bool) {
        self.mode.set_plan_mode(on);
    }

    pub fn togglePlanMode(&self) {
        self.mode.toggle_plan_mode();
    }

    pub fn setSwarmMode(&self, on: bool) {
        self.mode.set_swarm_mode(on);
    }

    pub fn toggleSwarmMode(&self) {
        self.mode.toggle_swarm_mode();
    }

    pub fn setTowerMode(&self, on: bool, base: Option<String>) -> bool {
        self.mode.set_tower_mode(on, base)
    }

    pub fn toggleTowerMode(&self) {
        self.mode.toggle_tower_mode();
    }

    pub fn setGoalMode(&self, on: bool) {
        self.mode.set_goal_mode(on);
    }

    pub fn toggleGoalMode(&self) {
        self.mode.toggle_goal_mode();
    }

    /// `createGoalObjective` / `editGoalObjective`: the ported validation.
    pub fn createGoalObjective(&self, objective: &str) -> Option<String> {
        crate::packages::app_client::src::composables::useGoalActions::valid_goal_objective(
            objective,
        )
    }

    pub fn editGoalObjective(&self, objective: &str) -> Option<String> {
        self.createGoalObjective(objective)
    }

    /// `createGoal`: the objective patch it sends.
    pub fn createGoal(&self, objective: &str, completion_criterion: Option<&str>) -> Value {
        crate::packages::app_client::src::composables::useGoalActions::goal_objective_patch(
            objective,
            completion_criterion,
        )
    }

    /// `controlGoal`: the patch for the action.
    pub fn controlGoal(&self, action: &str) -> Value {
        crate::packages::app_client::src::composables::useGoalActions::goal_control_patch(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::composables::use_confirm_dialog::{
        BeginActionOutcome, ConfirmOptions,
    };
    use crate::packages::app_client::src::lib::workspaceHooks::{
        GoalHooksConfig, ModeHooksConfig, PermissionsHooksConfig,
    };
    use serde_json::json;

    #[core::prelude::v1::test]
    fn builds_prompt_envelopes_with_defaulted_lists() {
        let envelope = create_prompt_envelope(PromptEnvelopeContent {
            text: "hello".into(),
            ..PromptEnvelopeContent::default()
        });
        assert_eq!(envelope.text, "hello");
        assert!(envelope.attachments.is_empty());
        assert!(envelope.skills.is_empty());
        assert!(envelope.snapshot.is_none());
        let envelope = create_prompt_envelope(PromptEnvelopeContent {
            text: "x".into(),
            skills: Some(vec![PromptSkillActivation {
                name: "s".into(),
                ..PromptSkillActivation::default()
            }]),
            ..PromptEnvelopeContent::default()
        });
        assert_eq!(envelope.skills[0].name, "s");
    }

    #[core::prelude::v1::test]
    fn classifies_the_prompt_backlog() {
        let clear = BacklogInputs {
            activity_idle: true,
            ..BacklogInputs::default()
        };
        assert_eq!(prompt_backlog(clear), PromptBacklog::Clear);
        assert_eq!(
            prompt_backlog(BacklogInputs { activity_idle: false, ..clear }),
            PromptBacklog::Busy
        );
        assert_eq!(
            prompt_backlog(BacklogInputs { in_flight: true, ..clear }),
            PromptBacklog::Busy
        );
        assert_eq!(
            prompt_backlog(BacklogInputs { worktree_gated: true, ..clear }),
            PromptBacklog::Busy
        );
        assert_eq!(
            prompt_backlog(BacklogInputs { compact_flush_held: true, ..clear }),
            PromptBacklog::LinedUp
        );
        assert_eq!(
            prompt_backlog(BacklogInputs { compacting: true, ..clear }),
            PromptBacklog::LinedUp
        );
        assert_eq!(
            prompt_backlog(BacklogInputs { queued: 1, ..clear }),
            PromptBacklog::LinedUp
        );
        assert_eq!(
            prompt_backlog(BacklogInputs { steer_in_flight: true, ..clear }),
            PromptBacklog::LinedUp
        );
        assert_eq!(PromptBacklog::parse("busy"), PromptBacklog::Busy);
        assert_eq!(PromptBacklog::parse("lined-up"), PromptBacklog::LinedUp);
        assert_eq!(PromptBacklog::parse("other"), PromptBacklog::Clear);
        assert_eq!(PromptBacklog::Busy.as_str(), "busy");
        assert_eq!(PromptBacklog::LinedUp.as_str(), "lined-up");
        assert_eq!(PromptBacklog::Clear.as_str(), "clear");
    }

    #[core::prelude::v1::test]
    fn predicts_enqueue_and_steer() {
        assert!(!would_enqueue_prompt(None, PromptBacklog::Busy));
        assert!(would_enqueue_prompt(Some("s1"), PromptBacklog::Busy));
        assert!(would_enqueue_prompt(Some("s1"), PromptBacklog::LinedUp));
        assert!(!would_enqueue_prompt(Some("s1"), PromptBacklog::Clear));
        assert!(would_steer_prompt(Some("s1"), false, PromptBacklog::LinedUp, true));
        assert!(!would_steer_prompt(Some("s1"), false, PromptBacklog::LinedUp, false));
        assert!(!would_steer_prompt(Some("s1"), true, PromptBacklog::LinedUp, true));
        assert!(!would_steer_prompt(None, false, PromptBacklog::LinedUp, true));
        assert!(!would_steer_prompt(Some("s1"), false, PromptBacklog::Clear, true));
    }

    #[core::prelude::v1::test]
    fn tower_route_follows_the_ts_branches() {
        assert_eq!(
            tower_prompt_route(false, false, true, false, false),
            TowerPromptRoute::NoWorkspace
        );
        assert_eq!(
            tower_prompt_route(false, true, true, false, false),
            TowerPromptRoute::StartSession
        );
        // Busy (activity) + tower: steer.
        assert_eq!(
            tower_prompt_route(true, true, false, false, true),
            TowerPromptRoute::Steer
        );
        // Busy (in flight) + tower: steer.
        assert_eq!(
            tower_prompt_route(true, true, true, true, true),
            TowerPromptRoute::Steer
        );
        // Busy without tower: send.
        assert_eq!(
            tower_prompt_route(true, true, false, false, false),
            TowerPromptRoute::Send
        );
        // Idle: send even with tower mode on.
        assert_eq!(
            tower_prompt_route(true, true, true, false, true),
            TowerPromptRoute::Send
        );
    }

    #[derive(Default)]
    struct Stores {
        sid: Option<String>,
        ws: Option<String>,
        in_flight: bool,
        tower: bool,
        gated: bool,
        held: bool,
        queued: usize,
        steer: bool,
    }

    impl WorkspaceStoresDeps for Stores {
        fn active_session_id(&self) -> Option<String> {
            self.sid.clone()
        }
        fn active_workspace_id(&self) -> Option<String> {
            self.ws.clone()
        }
        fn prompt_in_flight(&self, _: &str) -> bool {
            self.in_flight
        }
        fn is_compact_flush_held(&self, _: &str) -> bool {
            self.held
        }
        fn tower_mode(&self, _: &str) -> bool {
            self.tower
        }
        fn queued(&self, _: &str) -> usize {
            self.queued
        }
        fn steer_in_flight(&self, _: &str) -> bool {
            self.steer
        }
        fn worktree_gated(&self, _: &str) -> bool {
            self.gated
        }
    }

    #[derive(Default)]
    struct Pipeline {
        calls: Vec<String>,
    }

    impl PromptPipelineHandle for Pipeline {
        fn start_session_and_send_prompt(
            &mut self,
            workspace_id: &str,
            prompt: &PromptEnvelope,
        ) -> StartSessionOutcome {
            self.calls.push(format!("start:{workspace_id}:{}", prompt.text));
            StartSessionOutcome {
                sessionId: Some("new".into()),
                ..StartSessionOutcome::default()
            }
        }
        fn steer_prompt(&mut self, prompt: &PromptEnvelope, edit_text: Option<&str>) -> SteerOutcome {
            self.calls
                .push(format!("steer:{}:{edit_text:?}", prompt.text));
            "ok".into()
        }
        fn send_prompt(&mut self, prompt: &PromptEnvelope, edit_text: Option<&str>) -> PromptSendOutcome {
            self.calls
                .push(format!("send:{}:{edit_text:?}", prompt.text));
            "ok".into()
        }
    }

    #[core::prelude::v1::test]
    fn sends_tower_prompts_through_the_right_pipeline_call() {
        let mut pipeline = Pipeline::default();

        // No session and no workspace: nothing happens.
        let mut stores = Stores::default();
        assert_eq!(
            send_tower_prompt(&stores, &mut pipeline, "idle", "hi", None),
            TowerPromptRoute::NoWorkspace
        );
        assert!(pipeline.calls.is_empty());

        // No session, workspace: start a session in the workspace.
        stores.ws = Some("w1".into());
        assert_eq!(
            send_tower_prompt(&stores, &mut pipeline, "idle", "hi", None),
            TowerPromptRoute::StartSession
        );
        assert_eq!(pipeline.calls, vec!["start:w1:hi"]);

        // Busy + tower: steer, dropping the edit text.
        pipeline.calls.clear();
        stores.sid = Some("s1".into());
        stores.tower = true;
        assert_eq!(
            send_tower_prompt(&stores, &mut pipeline, "running", "go", Some("edit")),
            TowerPromptRoute::Steer
        );
        assert_eq!(pipeline.calls, vec!["steer:go:None"]);

        // Busy without tower: send with the edit text.
        pipeline.calls.clear();
        stores.tower = false;
        assert_eq!(
            send_tower_prompt(&stores, &mut pipeline, "running", "go", Some("edit")),
            TowerPromptRoute::Send
        );
        assert_eq!(pipeline.calls, vec!["send:go:Some(\"edit\")"]);

        // An in-flight prompt alone counts as busy.
        pipeline.calls.clear();
        stores.in_flight = true;
        stores.tower = true;
        assert_eq!(
            send_tower_prompt(&stores, &mut pipeline, "idle", "go", None),
            TowerPromptRoute::Steer
        );
        assert_eq!(pipeline.calls, vec!["steer:go:None"]);
    }

    #[core::prelude::v1::test]
    fn compact_guard_combines_hold_and_dep() {
        assert!(is_compaction_running(true, None));
        assert!(is_compaction_running(false, Some(true)));
        assert!(!is_compaction_running(false, Some(false)));
        assert!(!is_compaction_running(false, None));
    }

    fn t(key: &str, params: Option<&serde_json::Map<String, Value>>) -> String {
        match params
            .and_then(|params| params.get("objective"))
            .and_then(Value::as_str)
        {
            Some(objective) => format!("{key}:{objective}"),
            None => key.to_string(),
        }
    }

    #[core::prelude::v1::test]
    fn builds_and_confirms_the_goal_start_dialog() {
        let options = goal_start_confirmation(&t, "ship it");
        assert_eq!(options.title, "workspace.goalStartTitle");
        assert_eq!(
            options.message.as_deref(),
            Some("workspace.goalStartConfirm:ship it")
        );
        assert_eq!(options.variant, Some(ConfirmVariant::Primary));

        let mut dialog = ConfirmDialogState::new();
        assert!(confirm_goal_start(&mut dialog, &t, "obj"));
        assert!(dialog.current().is_none());

        // A busy action rejects the confirmation.
        let mut dialog = ConfirmDialogState::new();
        dialog.open(
            ConfirmOptions {
                has_action: true,
                ..ConfirmOptions::default()
            },
            None,
        );
        assert_eq!(dialog.begin_action(), BeginActionOutcome::RunAction { seq: 1 });
        assert!(!confirm_goal_start(&mut dialog, &t, "obj"));
    }

    #[core::prelude::v1::test]
    fn configures_hooks_in_store_order() {
        #[derive(Default)]
        struct Registry {
            calls: Vec<String>,
        }
        impl WorkspaceHookRegistry for Registry {
            fn set_mode_hooks(&mut self, hooks: ModeHooksConfig) {
                assert_eq!((hooks.persist_session_profile)(&[]), Value::from("persist"));
                assert_eq!((hooks.notify_swarm_enabled)(&[]), Value::from("notify"));
                self.calls.push("mode".into());
            }
            fn set_goal_hooks(&mut self, hooks: GoalHooksConfig) {
                assert_eq!((hooks.push_operation_failure)(&[]), Value::from("warn"));
                assert_eq!((hooks.confirm_goal_start)(&[]), Value::from("confirm"));
                assert_eq!((hooks.create_draft_session)(&[]), Value::from("draft"));
                assert_eq!((hooks.send_prompt)(&[]), Value::from("send"));
                assert_eq!((hooks.steer_prompt_direct)(&[]), Value::from("steer"));
                assert_eq!((hooks.submit_prompt_internal)(&[]), Value::from("submit"));
                assert_eq!((hooks.flush_queue_head)(&[]), Value::from("flush"));
                self.calls.push("goal".into());
            }
            fn set_permissions_hooks(&mut self, hooks: PermissionsHooksConfig) {
                assert_eq!((hooks.persist_session_profile)(&[]), Value::from("persist"));
                self.calls.push("permissions".into());
            }
        }
        fn tag(name: &'static str) -> HookFn {
            Arc::new(move |_| Value::from(name))
        }
        let mut registry = Registry::default();
        configure_rig_hooks(
            &mut registry,
            tag("persist"),
            tag("confirm"),
            tag("notify"),
            tag("warn"),
            RigPipelineHooks {
                create_draft_session: tag("draft"),
                send_prompt: tag("send"),
                steer_prompt_direct: tag("steer"),
                submit_prompt_internal: tag("submit"),
                flush_queue_head: tag("flush"),
            },
        );
        assert_eq!(registry.calls, vec!["mode", "goal", "permissions"]);
    }

    #[core::prelude::v1::test]
    fn installs_workspaces_hooks() {
        #[derive(Default)]
        struct Registry {
            calls: Vec<String>,
        }
        impl WorkspacesHookRegistry for Registry {
            fn set_workspaces_hooks(&mut self, hooks: Option<WorkspacesHooks<'_>>) {
                let mut hooks = hooks.expect("hooks installed");
                (hooks.selectSession)("s1", None);
                (hooks.openDraft)(Some(DraftEntry::NewChat));
                (hooks.leaveToDraft)();
            }
        }
        let mut registry = Registry::default();
        let calls = std::cell::RefCell::new(Vec::new());
        set_workspaces_hooks(
            &mut registry,
            Box::new(|sid, _| calls.borrow_mut().push(format!("select:{sid}"))),
            Box::new(|entry| calls.borrow_mut().push(format!("draft:{entry:?}"))),
            Box::new(|| calls.borrow_mut().push("leave".into())),
        );
        assert_eq!(*calls.borrow(), vec!["select:s1", "draft:Some(NewChat)", "leave"]);
    }

    #[core::prelude::v1::test]
    fn rig_exposes_the_computed_entries() {
        let mut deps = WorkspaceRigDeps::new();
        deps.activity = "running".into();
        deps.isCompacting = Some(Box::new(|sid| sid == "s1"));
        deps.initialized = true;
        deps.bootStage = Some("sessions".into());
        deps.bootRetries = 2;
        deps.listAllSessionsGlobal = true;
        let mut stores = Stores {
            sid: Some("s1".into()),
            ws: Some("w1".into()),
            tower: true,
            held: true,
            queued: 2,
            ..Stores::default()
        };
        let mut pipeline = Pipeline::default();
        {
            let mut rig = create_workspace_rig(
                ExtendedState {
                    mainView: "chat".into(),
                    sessionLoading: false,
                },
                deps,
                &mut pipeline,
                &mut stores,
            );
            // The boot and session-list entries come from their handles.
            assert!(rig.initialized);
            assert_eq!(rig.bootStage.as_deref(), Some("sessions"));
            assert_eq!(rig.bootRetries, 2);
            assert!(rig.listAllSessionsGlobal);
            assert_eq!(rig.rawState.borrow().mainView, "chat");
            rig.rawState.borrow_mut().mainView = "sessionAdmin".into();
            assert_eq!(rig.rawState.borrow().mainView, "sessionAdmin");

            // isCompactionRunning: the held compact alone is enough.
            assert!(rig.isCompactionRunning("s2"));

            // Busy + tower session steers.
            assert_eq!(rig.sendTowerPrompt("go", None), TowerPromptRoute::Steer);
            // A lined-up backlog with tower mode would steer, not enqueue.
            assert!(rig.wouldEnqueuePrompt(None));
            assert!(rig.wouldSteerPrompt(None));

            // Goal wrappers forward to the ported helpers.
            assert_eq!(rig.createGoalObjective("  x "), Some("x".to_string()));
            assert_eq!(rig.editGoalObjective("   "), None);
            assert_eq!(rig.controlGoal("pause"), json!({ "goalControl": "pause" }));
            assert_eq!(
                rig.createGoal("obj", None),
                json!({ "goalObjective": "obj", "planMode": false, "towerMode": false })
            );
        }
        assert_eq!(pipeline.calls, vec!["steer:go:None"]);

        // Without a held compact, only the isCompacting dep applies.
        let mut deps = WorkspaceRigDeps::new();
        deps.isCompacting = Some(Box::new(|sid| sid == "s1"));
        let mut stores = Stores {
            sid: Some("s1".into()),
            ..Stores::default()
        };
        let mut pipeline = Pipeline::default();
        let rig = create_workspace_rig(
            ExtendedState::default(),
            deps,
            &mut pipeline,
            &mut stores,
        );
        assert!(!rig.initialized);
        assert_eq!(rig.bootStage, None);
        assert!(!rig.listAllSessionsGlobal);
        assert!(rig.isCompactionRunning("s1"));
        assert!(!rig.isCompactionRunning("s2"));
    }

    #[core::prelude::v1::test]
    fn rig_entries_cover_the_ts_return_object() {
        assert_eq!(RIG_ENTRIES.len(), 77);
        assert_eq!(RIG_ENTRIES[0], ("initialized", "boot"));
        assert_eq!(RIG_ENTRIES[RIG_ENTRIES.len() - 1], ("refreshSessionSidecars", "selection"));
        let origins: std::collections::HashSet<&str> =
            RIG_ENTRIES.iter().map(|(_, origin)| *origin).collect();
        for origin in [
            "boot",
            "sessionList",
            "pipeline",
            "draftPromotion",
            "route",
            "selection",
            "warnings",
            "mode",
            "rig",
            "goalActions",
            "permissions",
            "auth",
            "sessionActions",
        ] {
            assert!(origins.contains(origin), "missing origin {origin}");
        }
        assert_eq!(
            RIG_ENTRIES.iter().filter(|(_, origin)| *origin == "rig").collect::<Vec<_>>(),
            vec![&("sendTowerPrompt", "rig")]
        );
    }
}
