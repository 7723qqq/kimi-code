//! Port of `packages/app-client/src/client/useKimiWebClient.ts` (4361 lines).
//!
//! Client composition root, owner-scoped worker, store/event lifecycle and native
//! prompt dispatch, with shared state-machine helpers and UI projections.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::prelude::*;
use crate::packages::app_core::src::api::types::{
    AppGoal, AppGoalStatus, AppMessage, AppQuestionRequest, AppSession, AppSessionWorktree, AppTask as ApiAppTask,
    AppTurnError, AppTurnRetry, ExternalSessionOwner, QuestionItem, QuestionOption, SessionPlan, SessionPlanReview,
    SessionTask,
};
use crate::packages::app_core::src::client::types::{Session, UIQuestion, UIQuestionItem, UIQuestionOption};
use crate::packages::app_core::src::conversation::reducer::undoable_opener as conversation_undoable_opener;
use crate::packages::app_core::src::conversation::types::{
    CompactionItem, ConversationError, ConversationItem, ConversationTurn, ToolCallItem,
};
use crate::packages::app_client::src::lib::chat_gate::MANAGED_KIMI_CODE_PROVIDER_ID;

pub const TS_SOURCE: &str = "packages/app-client/src/client/useKimiWebClient.ts";
pub const TS_LINES: usize = 4361;

pub const TS_FUNCTIONS: &[&str] = &[
    "setSessions",
    "updateSession",
    "upsertSessionSorted",
    "appendSession",
    "removeSession",
    "clearActiveUnread",
    "recoverConnection",
    "setActiveSessionId",
    "forgetSession",
    "whenSessionStatusSettled",
    "applyMainAgentState",
    "resyncMainAgentState",
    "applyMainAgentUsage",
    "persistSessionProfile",
    "writeSessionProfile",
    "whenSessionProfileSettled",
    "readInjectedOnboarded",
    "setOnboarded",
    "hasPendingLocalWork",
    "hasEmptyPromptPredictionInput",
    "canUsePromptPrediction",
    "conversationConnection",
    "reportConversationLoadFailure",
    "failConversations",
    "mainConversationOf",
    "mainTurnsOf",
    "mainTurnRunning",
    "mainAgentRunning",
    "latestMainAgentTurnRunning",
    "mainCompacting",
    "observeMainCompaction",
    "settleMainCompaction",
    "settleCompaction",
    "latestCompactionOf",
    "activeMainConversation",
    "awaitedInteractionIds",
    "sessionExecutionState",
    "mainWaitForCallId",
    "mainWaitForWaiting",
    "openerPromptId",
    "mainPromptIdToAbort",
    "nextOptimisticMsgId",
    "applyEvent",
    "markInteractionNotified",
    "processEvent",
    "markSessionStatusSettled",
    "applySessionWorkBaseline",
    "reconcileSessionWorkAfterReconnect",
    "retrySessionWorkBaseline",
    "skillRootsKey",
    "hasFailedSkillsRefresh",
    "sessionBelongsToRoots",
    "refreshSkillsForRoots",
    "loadHostSessions",
    "loadActiveHostModels",
    "refreshActiveHostWorkspace",
    "applyHostAccountEvent",
    "createOnEventHandler",
    "createOnErrorHandler",
    "createOnConnectionChangeHandler",
    "createOnConversationHandler",
    "connectEventsIfNeeded",
    "hasLoadedMessages",
    "whenMainConversationLoaded",
    "mergeSessionRowDurable",
    "scheduleSessionRowRefresh",
    "toUiQuestion",
    "findBashCommandForTask",
    "findSubagentPromptForTask",
    "toUiTask",
    "subscribeMainConversation",
    "pauseExternalSync",
    "resumeExternalSync",
    "enforceExternalSyncPause",
    "takeoverExternalSession",
    "promptIdOf",
    "unechoedOptimisticMessages",
    "pruneEchoedPrompts",
    "observeMainRating",
    "turnPhasesOf",
    "onMainPage",
    "onMainTurnsRemoved",
    "onMainTurnStarted",
    "onMainTurnEnded",
    "settleMainTurnEnd",
    "isLocalManagedSession",
    "hasActiveLocalManagedWork",
    "extractNoticeProviderErrorCode",
    "onMainNotice",
    "clearDangerousBypassAuth",
    "resolveGateChatModel",
    "chatHostId",
    "gateVerdictInput",
    "activeSessionModelUnknown",
    "beginModelSelect",
    "saveModelSelection",
    "applySelectModel",
    "matchedModelSwitchRuleForActiveSession",
    "runModelSwitchAction",
    "selectModel",
    "effortModelIdForSession",
    "setThinking",
    "ensureChatReady",
    "runEnsureChatReady",
    "ensureSideChatReady",
    "dismissSendFailureVerdict",
    "mapSendAuthFailure",
    "mentionCandidatesFrom",
    "sessionLinkTitle",
    "loadSessionLinkTitle",
    "searchSessionMentions",
    "workspaceIdForSession",
    "setWorkspaceSortMode",
    "reorderWorkspaces",
    "deleteWorkspace",
    "ensureWorkspaceTrust",
    "observeWorkspace",
    "recentSessionsForWorkspace",
    "flatRowHasStatus",
    "loadMoreFlatSessions",
    "ensureSidebarFlatSessions",
    "loadMoreSidebarFlatSessions",
    "loadMoreDoneSessions",
    "mainUndoTarget",
    "reloadSessionDirectoryViews",
    "sendTowerPrompt",
    "undoArchive",
    "undoAdminBatch",
    "archiveToastBody",
    "actionToastOptions",
    "showActionToastWithKey",
    "showActionToast",
    "archiveSessionWithToast",
    "deleteWorktreeSessionWithToast",
    "deleteSessionWithToast",
    "restoreSessionWithToast",
    "exportSessionWithToast",
    "isUserWatching",
    "isWindowHidden",
    "onMainTurnEnd",
    "onQuestionRequested",
    "onApprovalRequested",
    "useKimiWebClient",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("EnsureChatReadyResult", "type"),
    ("AppActionToastInput", "type"),
    ("connectEventsIfNeeded", "function"),
    ("useKimiWebClient", "function"),
];

const MAIN_AGENT_ID: &str = "main";
pub const SESSION_NOT_FOUND_CODE: i64 = 40401;
pub const MAIN_AGENT_STATE_WAIT_MS: u64 = 3000;
pub const MODEL_SWITCH_COMPACT_TIMEOUT_MS: u64 = 10 * 60 * 1000;
pub const SESSION_MENTION_SEARCH_PAGE_SIZE: usize = 50;
pub const APP_GOAL_STATUS_COMPLETE: &str = "complete";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileWriteTokens {
    pub model: Option<u64>,
    pub thinking: Option<u64>,
    pub swarm: Option<u64>,
    pub tower: Option<u64>,
    pub plan: Option<u64>,
    pub permission: Option<u64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkillRootsRefreshState {
    pub rootsKey: String,
    pub failed: bool,
}

/// `ChatGateVerdict | 'server-auth-required'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnsureChatReadyResult {
    Verdict(ChatGateVerdict),
    ServerAuthRequired,
}

impl EnsureChatReadyResult {
    pub fn is_ok(self) -> bool {
        self == Self::Verdict(ChatGateVerdict::Ok)
    }

    pub fn verdict(self) -> Option<ChatGateVerdict> {
        match self {
            Self::Verdict(verdict) => Some(verdict),
            Self::ServerAuthRequired => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AppActionToastInput {
    Archive { id: String, reopen: bool },
    Delete,
    Export { state: String },
    AdminBatch { plan: AdminBatchToastPlan },
    AttachmentOpen { name: String },
}

/// The `mainView` union (`'chat' | 'sessionAdmin' | ...`).
pub type MainView = String;
pub const MAIN_VIEW_CHAT: &str = "chat";
pub const MAIN_VIEW_SESSION_ADMIN: &str = "sessionAdmin";

/// The per-session mode maps the daemon folds into (`rawState` + `modeStore`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionModeState {
    pub planModeBySession: HashMap<String, bool>,
    pub planArmedBySession: HashMap<String, bool>,
    pub pendingPlanBySession: HashMap<String, u64>,
    pub swarmModeBySession: HashMap<String, bool>,
    pub pendingSwarmBySession: HashMap<String, u64>,
    pub towerModeBySession: HashMap<String, bool>,
    pub pendingTowerBySession: HashMap<String, u64>,
    pub goalModeBySession: HashMap<String, bool>,
    pub thinkingBySession: HashMap<String, String>,
    pub pendingThinkingBySession: HashMap<String, u64>,
    pub specModeBySession: HashMap<String, bool>,
    pub specGoalBySession: HashMap<String, Value>,
    pub helloWorldModeBySession: HashMap<String, bool>,
    pub sessionStatusSettledBySession: HashMap<String, bool>,
}

/// Module-level `*WriteSeq` counters: a fresh token per `mark*Pending`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeWriteSeq {
    pub thinking: u64,
    pub plan: u64,
    pub swarm: u64,
    pub tower: u64,
}

impl ModeWriteSeq {
    /// `markThinkingPending`: stores a fresh token for the session.
    pub fn mark_thinking_pending(&mut self, state: &mut SessionModeState, session_id: &str) -> u64 {
        self.thinking += 1;
        state
            .pendingThinkingBySession
            .insert(session_id.to_string(), self.thinking);
        self.thinking
    }

    pub fn mark_plan_pending(&mut self, state: &mut SessionModeState, session_id: &str) -> u64 {
        self.plan += 1;
        state.pendingPlanBySession.insert(session_id.to_string(), self.plan);
        self.plan
    }

    pub fn mark_swarm_pending(&mut self, state: &mut SessionModeState, session_id: &str) -> u64 {
        self.swarm += 1;
        state.pendingSwarmBySession.insert(session_id.to_string(), self.swarm);
        self.swarm
    }

    pub fn mark_tower_pending(&mut self, state: &mut SessionModeState, session_id: &str) -> u64 {
        self.tower += 1;
        state.pendingTowerBySession.insert(session_id.to_string(), self.tower);
        self.tower
    }
}

/// `ackThinkingPending`: clears only when the token is still current.
pub fn ack_pending(map: &mut HashMap<String, u64>, session_id: &str, token: Option<u64>) -> bool {
    let Some(token) = token else {
        return false;
    };
    if map.get(session_id) != Some(&token) {
        return false;
    }
    map.remove(session_id);
    true
}

pub fn ack_thinking_pending(state: &mut SessionModeState, session_id: &str, token: Option<u64>) -> bool {
    let pending = &mut state.pendingThinkingBySession;
    ack_pending(pending, session_id, token)
}

pub fn ack_plan_pending(state: &mut SessionModeState, session_id: &str, token: Option<u64>) -> bool {
    let pending = &mut state.pendingPlanBySession;
    ack_pending(pending, session_id, token)
}

pub fn ack_swarm_pending(state: &mut SessionModeState, session_id: &str, token: Option<u64>) -> bool {
    let pending = &mut state.pendingSwarmBySession;
    ack_pending(pending, session_id, token)
}

pub fn ack_tower_pending(state: &mut SessionModeState, session_id: &str, token: Option<u64>) -> bool {
    let pending = &mut state.pendingTowerBySession;
    ack_pending(pending, session_id, token)
}

/// `foldDaemonThinkingLevel`: a pending write keeps the optimistic value.
pub fn fold_daemon_thinking_level(state: &mut SessionModeState, session_id: &str, daemon_level: &str) {
    if state.pendingThinkingBySession.contains_key(session_id) {
        return;
    }
    state
        .thinkingBySession
        .insert(session_id.to_string(), daemon_level.to_string());
}

pub fn fold_daemon_plan_mode(state: &mut SessionModeState, session_id: &str, daemon_mode: bool) {
    if state.pendingPlanBySession.contains_key(session_id) {
        return;
    }
    state.planModeBySession.insert(session_id.to_string(), daemon_mode);
}

pub fn fold_daemon_swarm_mode(state: &mut SessionModeState, session_id: &str, daemon_mode: bool) {
    if state.pendingSwarmBySession.contains_key(session_id) {
        return;
    }
    state.swarmModeBySession.insert(session_id.to_string(), daemon_mode);
}

pub fn fold_daemon_tower_mode(state: &mut SessionModeState, session_id: &str, daemon_mode: bool) {
    if state.pendingTowerBySession.contains_key(session_id) {
        return;
    }
    state.towerModeBySession.insert(session_id.to_string(), daemon_mode);
}

/// `markSessionStatusSettled`: a session is settled once and stays settled.
pub fn mark_session_status_settled(state: &mut SessionModeState, sid: &str) -> bool {
    if state.sessionStatusSettledBySession.get(sid) == Some(&true) {
        return false;
    }
    state
        .sessionStatusSettledBySession
        .insert(sid.to_string(), true);
    true
}

// ── Model switch ────────────────────────────────────────────────────────────

/// `ModelSwitchLocalizedString` (`{ en?, zh? }`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelSwitchLocalizedString {
    pub en: Option<String>,
    pub zh: Option<String>,
}

/// `parseModelSwitchLocalizedString`: `None` input is absent, a non-object or
/// a non-string field is invalid.
pub fn parse_model_switch_localized_string(raw: Option<&Value>) -> Result<Option<ModelSwitchLocalizedString>, ()> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let Some(record) = raw.as_object() else {
        return Err(());
    };
    if let Some(en) = record.get("en") {
        if !en.is_string() {
            return Err(());
        }
    }
    if let Some(zh) = record.get("zh") {
        if !zh.is_string() {
            return Err(());
        }
    }
    Ok(Some(ModelSwitchLocalizedString {
        en: record.get("en").and_then(Value::as_str).map(str::to_string),
        zh: record.get("zh").and_then(Value::as_str).map(str::to_string),
    }))
}

pub type ModelSwitchIdList = Vec<String>;

/// `from`/`to`: a string id or a non-empty array of string ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelSwitchIdSelector {
    One(String),
    Many(ModelSwitchIdList),
}

impl ModelSwitchIdSelector {
    pub fn includes(&self, model_id: &str) -> bool {
        match self {
            Self::One(id) => id == model_id,
            Self::Many(ids) => ids.iter().any(|id| id == model_id),
        }
    }
}

pub type ModelSwitchSessionType = String;
pub const MODEL_SWITCH_SESSION_OLD: &str = "old";
pub const MODEL_SWITCH_SESSION_NEW: &str = "new";
pub const MODEL_SWITCH_SESSION_ALL: &str = "all";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSwitchRule {
    pub from: ModelSwitchIdSelector,
    pub to: ModelSwitchIdSelector,
    pub session_type: ModelSwitchSessionType,
    pub hint: Option<ModelSwitchLocalizedString>,
    pub warning: Option<ModelSwitchLocalizedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelSwitchConfirmConfig {
    pub enable: bool,
    pub rules: Vec<ModelSwitchRule>,
}

fn parse_id_list(raw: Option<&Value>) -> Option<ModelSwitchIdSelector> {
    let raw = raw?;
    if let Some(text) = raw.as_str() {
        return Some(ModelSwitchIdSelector::One(text.to_string()));
    }
    let list = raw.as_array()?;
    if list.is_empty() {
        return None;
    }
    let mut ids = Vec::with_capacity(list.len());
    for entry in list {
        ids.push(entry.as_str()?.to_string());
    }
    Some(ModelSwitchIdSelector::Many(ids))
}

fn parse_rule(raw: &Value) -> Option<ModelSwitchRule> {
    let record = raw.as_object()?;
    let from = parse_id_list(record.get("from"))?;
    let to = parse_id_list(record.get("to"))?;
    let session_type = record.get("session_type")?.as_str()?;
    if session_type != MODEL_SWITCH_SESSION_OLD
        && session_type != MODEL_SWITCH_SESSION_NEW
        && session_type != MODEL_SWITCH_SESSION_ALL
    {
        return None;
    }
    let hint = parse_model_switch_localized_string(record.get("hint")).ok()?;
    let warning = parse_model_switch_localized_string(record.get("warning")).ok()?;
    Some(ModelSwitchRule {
        from,
        to,
        session_type: session_type.to_string(),
        hint,
        warning,
    })
}

/// `parseModelSwitchConfirmConfig`.
pub fn parse_model_switch_confirm_config(raw: Option<&Value>) -> ModelSwitchConfirmConfig {
    let Some(raw) = raw else {
        return ModelSwitchConfirmConfig::default();
    };
    let Some(record) = raw.as_object() else {
        return ModelSwitchConfirmConfig::default();
    };
    let enable = record.get("enable").and_then(Value::as_bool).unwrap_or(false);
    let rules = record
        .get("rules")
        .and_then(Value::as_array)
        .map(|entries| entries.iter().filter_map(parse_rule).collect())
        .unwrap_or_default();
    ModelSwitchConfirmConfig { enable, rules }
}

/// `matchModelSwitchRule`: the first enabled rule whose session type covers
/// the switch and whose from/to selectors include both ids.
pub fn match_model_switch_rule(
    config: Option<&ModelSwitchConfirmConfig>,
    from_model_id: &str,
    to_model_id: &str,
    session_type: &str,
) -> Option<ModelSwitchRule> {
    let config = config?;
    if !config.enable {
        return None;
    }
    config
        .rules
        .iter()
        .find(|rule| {
            (rule.session_type == MODEL_SWITCH_SESSION_ALL || rule.session_type == session_type)
                && rule.from.includes(from_model_id)
                && rule.to.includes(to_model_id)
        })
        .cloned()
}

/// `upstreamModelIdFromConfigModels`: the `model` of the config entry for an
/// alias id.
pub fn upstream_model_id_from_config_models(models: Option<&Value>, alias_id: &str) -> Option<String> {
    let entry = models?.as_object()?.get(alias_id)?;
    let model = entry.as_object()?.get("model")?;
    model.as_str().map(str::to_string)
}

/// `resolveModelSwitchHint` / `resolveModelSwitchWarning`: the locale string,
/// falling back to English.
pub fn resolve_localized(localized: Option<&ModelSwitchLocalizedString>, locale: &str) -> Option<String> {
    let localized = localized?;
    if locale == "zh" {
        if let Some(zh) = localized.zh.as_ref() {
            return Some(zh.clone());
        }
    }
    localized.en.clone()
}

pub fn resolve_model_switch_hint(rule: Option<&ModelSwitchRule>, locale: &str) -> Option<String> {
    resolve_localized(rule?.hint.as_ref(), locale)
}

pub fn resolve_model_switch_warning(rule: Option<&ModelSwitchRule>, locale: &str) -> Option<String> {
    resolve_localized(rule?.warning.as_ref(), locale)
}

/// `detectLocaleWeb` of `@moonshot-ai/i18n-shared/detect`: stored preference
/// first, then the browser language's primary subtag, else English.
pub fn detect_locale(stored: Option<&str>, navigator_language: Option<&str>) -> String {
    if let Some(stored) = stored {
        if stored == "en" || stored == "zh" {
            return stored.to_string();
        }
    }
    if let Some(language) = navigator_language {
        let primary = language.split(['-', '_']).next().unwrap_or("");
        if primary == "zh" {
            return "zh".to_string();
        }
    }
    "en".to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSwitchAction {
    Compact,
    Continue,
    Cancel,
}

/// `runModelSwitchAction`'s `isSuperseded`: a newer select or a session change
/// invalidates the pending action.
pub fn model_switch_superseded(
    generation_by_session: &HashMap<Option<String>, u64>,
    trigger_sid: Option<&str>,
    generation: u64,
    active_session_id: Option<&str>,
) -> bool {
    let key = trigger_sid.map(str::to_string);
    generation_by_session.get(&key).copied() != Some(generation) || active_session_id != trigger_sid
}

/// `beginModelSelect`: a global sequence hands out the next generation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelSelectSequence {
    pub sequence: u64,
    pub generation_by_session: HashMap<Option<String>, u64>,
}

impl ModelSelectSequence {
    pub fn begin(&mut self, session_id: Option<&str>) -> u64 {
        self.sequence += 1;
        self.generation_by_session
            .insert(session_id.map(str::to_string), self.sequence);
        self.sequence
    }
}

// ── Conversation helpers ────────────────────────────────────────────────────

fn value_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn value_f64(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(Value::as_f64)
}

pub fn turn_items(turn: &Value) -> &[Value] {
    turn.get("items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// `openerPromptId`: the first item's prompt id when it is a user opener.
pub fn opener_prompt_id(turn: &Value) -> Option<String> {
    let opener = turn_items(turn).first()?;
    if opener.get("type").and_then(Value::as_str) != Some("user_message")
        || opener.get("placement").and_then(Value::as_str) != Some("opener")
    {
        return None;
    }
    opener
        .get("prompt_ids")
        .and_then(Value::as_array)
        .and_then(|ids| ids.first())
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The compaction item fields `latestCompactionOf` reads (the Rust
/// `CompactionItem` has no serde derives, so the JSON frame is read field by
/// field).
pub fn compaction_item_of(item: &Value) -> Option<CompactionItem> {
    let mut parsed = CompactionItem::default();
    parsed.item_id = value_str(item, "item_id")?.to_string();
    parsed.r#type = value_str(item, "type").unwrap_or("").to_string();
    parsed.kind = value_str(item, "kind").unwrap_or("").to_string();
    parsed.trigger = value_str(item, "trigger").unwrap_or("").to_string();
    parsed.created_at = value_str(item, "created_at").unwrap_or("").to_string();
    parsed.instruction = value_str(item, "instruction").map(str::to_string);
    parsed.summary = value_str(item, "summary").map(str::to_string);
    parsed.tokens_before = value_f64(item, "tokens_before");
    parsed.tokens_after = value_f64(item, "tokens_after");
    parsed.compacted_count = value_f64(item, "compacted_count");
    if let Some(error) = item.get("error").and_then(Value::as_object) {
        parsed.error = Some(ConversationError {
            code: error.get("code").and_then(Value::as_str).unwrap_or("").to_string(),
            message: error.get("message").and_then(Value::as_str).unwrap_or("").to_string(),
            name: error.get("name").and_then(Value::as_str).map(str::to_string),
            status_code: error.get("status_code").and_then(Value::as_f64),
            request_id: error.get("request_id").and_then(Value::as_str).map(str::to_string),
            retryable: error.get("retryable").and_then(Value::as_bool),
            provider_error_code: error.get("provider_error_code").and_then(Value::as_str).map(str::to_string),
        });
    }
    Some(parsed)
}

/// `latestCompactionOf`: the last compaction item in turn order, keyed by
/// `${turn.turn_id}\0${item.item_id}`.
pub fn latest_compaction_of(turns: &[Value]) -> Option<(String, CompactionItem)> {
    for turn in turns.iter().rev() {
        let item = turn_items(turn).iter().rev().find(|candidate| {
            candidate.get("type").and_then(Value::as_str) == Some("system")
                && candidate.get("kind").and_then(Value::as_str) == Some("compaction")
        });
        if let Some(item) = item {
            let parsed = compaction_item_of(item)?;
            let key = format!(
                "{}\u{0}{}",
                value_str(turn, "turn_id").unwrap_or(""),
                parsed.item_id
            );
            return Some((key, parsed));
        }
    }
    None
}

/// What `settleMainCompaction` decides for a new latest compaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompactionSettle {
    Completed,
    Cancelled,
    None,
}

impl CompactionSettle {
    pub fn outcome(self) -> Option<&'static str> {
        match self {
            Self::Completed => Some("completed"),
            Self::Cancelled => Some("cancelled"),
            Self::None => None,
        }
    }
}

/// `settleMainCompaction`'s decision: an unseen latest compaction settles as
/// completed, or cancelled (and is remembered as failed) when it carries an
/// error. The initial page and an unchanged key do nothing.
pub fn decide_main_compaction(
    latest: Option<&(String, CompactionItem)>,
    seen_key: Option<&str>,
    initial: bool,
) -> CompactionSettle {
    let Some((key, item)) = latest else {
        return CompactionSettle::None;
    };
    if initial || Some(key.as_str()) == seen_key {
        return CompactionSettle::None;
    }
    if item.error.is_none() {
        CompactionSettle::Completed
    } else {
        CompactionSettle::Cancelled
    }
}

/// `settleCompaction`: a manual compaction does not count as auto-compacted;
/// the model-switch gate owns the resume when it is waiting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompactionSettleEffects {
    pub note_settled: bool,
    pub gate_owns_resume: bool,
    pub note_gate_settled: bool,
    pub note_auto_compacted: bool,
    pub resume_after_compaction: bool,
}

pub fn settle_compaction_effects(
    outcome: &str,
    trigger: Option<&str>,
    gate_has_compaction_wait: bool,
) -> CompactionSettleEffects {
    let gate_owns_resume = gate_has_compaction_wait;
    CompactionSettleEffects {
        note_settled: true,
        gate_owns_resume,
        note_gate_settled: gate_owns_resume,
        note_auto_compacted: outcome == "completed" && trigger != Some("manual"),
        resume_after_compaction: !gate_owns_resume,
    }
}

/// `awaitedInteractionIds`: tool calls awaiting approval, in item order.
pub fn awaited_interaction_ids(turn: Option<&Value>) -> Vec<String> {
    let Some(turn) = turn else {
        return Vec::new();
    };
    turn_items(turn)
        .iter()
        .filter(|item| {
            item.get("type").and_then(Value::as_str) == Some("tool_call")
                && item.get("stage").and_then(Value::as_str) == Some("awaiting_approval")
        })
        .filter_map(|item| item.get("interaction_id").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// `mainWaitForCallId`: the running `WaitFor` tool call of a running tail turn.
pub fn main_wait_for_call_id(turns: &[Value]) -> Option<String> {
    let tail = turns.last()?;
    if value_str(tail, "status") != Some("running") {
        return None;
    }
    turn_items(tail)
        .iter()
        .rev()
        .find(|item| {
            item.get("type").and_then(Value::as_str) == Some("tool_call")
                && item.get("name").and_then(Value::as_str) == Some("WaitFor")
                && item.get("status").and_then(Value::as_str) == Some("running")
                && item.get("input").is_some()
        })
        .and_then(|item| item.get("item_id"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub fn main_wait_for_waiting(turns: &[Value]) -> bool {
    main_wait_for_call_id(turns).is_some()
}

/// `latestMainAgentTurnRunning`: the last agent turn is running.
pub fn latest_main_agent_turn_running(turns: &[Value], loaded: bool, load_error: bool) -> bool {
    if !loaded || load_error {
        return false;
    }
    turns
        .iter()
        .rev()
        .find(|turn| value_str(turn, "kind") == Some("agent"))
        .map(|turn| value_str(turn, "status") == Some("running"))
        .unwrap_or(false)
}

/// `mainTurnRunning` = agent state running, else the list row's flag, else the
/// latest projected turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnRunningInput {
    pub agent_state_status: Option<String>,
    pub session_main_turn_active: bool,
    pub latest_turn_running: bool,
}

pub fn main_turn_running(input: &TurnRunningInput) -> bool {
    main_agent_running(input) || input.latest_turn_running
}

pub fn main_agent_running(input: &TurnRunningInput) -> bool {
    match input.agent_state_status.as_deref() {
        Some(status) => status == "running",
        None => input.session_main_turn_active,
    }
}

// ── Session work baseline ───────────────────────────────────────────────────

/// `SessionWorkBaselineRun`: the sets the event handler fills while the
/// baseline listing is in flight.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionWorkBaselineRun {
    pub workEventSessions: BTreeSet<String>,
    pub titleEventSessions: BTreeSet<String>,
    pub pendingEventSourceBySession: BTreeMap<String, String>,
}

/// One session row's work fields (the subset the baseline reconciles).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionWorkRow {
    pub busy: bool,
    pub main_turn_active: Option<bool>,
    pub pending_interaction: Option<String>,
    pub last_turn_reason: Option<String>,
    pub title: String,
    pub cwd: String,
    pub worktree: Value,
    pub external_owner_pid: Option<f64>,
    pub external_owner_client_identity: Option<String>,
    pub external_owner_client_display_name: Option<String>,
}

impl SessionWorkRow {
    pub fn from_session(session: &AppSession) -> Self {
        // The fork keeps absent TS fields as empty strings and a non-optional
        // external owner, so they are mapped back to `undefined` here.
        let owner_pid = (session.externalOwner.pid != 0.0).then_some(session.externalOwner.pid);
        Self {
            busy: session.busy,
            main_turn_active: Some(session.mainTurnActive),
            pending_interaction: (!session.pendingInteraction.is_empty()).then(|| session.pendingInteraction.clone()),
            last_turn_reason: (!session.lastTurnReason.is_empty()).then(|| session.lastTurnReason.clone()),
            title: session.title.clone(),
            cwd: session.cwd.clone(),
            worktree: worktree_fingerprint(&session.worktree),
            external_owner_pid: owner_pid,
            external_owner_client_identity: (!session.externalOwner.clientIdentity.is_empty())
                .then(|| session.externalOwner.clientIdentity.clone()),
            external_owner_client_display_name: (!session.externalOwner.clientDisplayName.is_empty())
                .then(|| session.externalOwner.clientDisplayName.clone()),
        }
    }
}

/// The worktree's comparable identity: `JSON.stringify(session.worktree)`
/// fields the baseline compares (the struct has no `Serialize` impl).
pub fn worktree_fingerprint(worktree: &AppSessionWorktree) -> Value {
    serde_json::json!({
        "path": worktree.path,
        "branch": worktree.branch,
        "includedLocalChanges": worktree.includedLocalChanges,
        "missing": worktree.missing,
        "branchMissing": worktree.branchMissing,
        "setupStatus": worktree.setup.status,
        "heldPromptId": worktree.heldPrompt.promptId,
    })
}

/// The merge decision for one row of `applySessionWorkBaseline`.
#[derive(Clone, Debug, PartialEq)]
pub struct BaselineRowDecision {
    pub changed: bool,
    pub next: SessionWorkRow,
    pub authoritative_pending: Option<String>,
}

impl Default for BaselineRowDecision {
    fn default() -> Self {
        Self {
            changed: false,
            next: SessionWorkRow::default(),
            authoritative_pending: None,
        }
    }
}

/// `applySessionWorkBaseline` for one session row: live events win over the
/// baseline listing, an interaction event re-derives the pending state from
/// the approval/question lists, and everything else is only overwritten when
/// the event stream did not report it.
pub fn apply_session_work_row(
    session: &SessionWorkRow,
    baseline: &SessionWorkRow,
    run: &SessionWorkBaselineRun,
    session_id: &str,
    approvals_len: usize,
    questions_len: usize,
) -> BaselineRowDecision {
    let work_changed = run.workEventSessions.contains(session_id);
    let pending_source = run.pendingEventSourceBySession.get(session_id).map(String::as_str);
    let busy = if work_changed { session.busy || session.main_turn_active == Some(true) } else { baseline.busy };
    let main_turn_active = if work_changed {
        session.main_turn_active
    } else {
        baseline
            .main_turn_active
            .or(if busy { session.main_turn_active } else { Some(false) })
    };
    let pending_interaction = match pending_source {
        Some("work") => session.pending_interaction.clone(),
        Some("interaction") => {
            if approvals_len > 0 {
                Some("approval".to_string())
            } else if questions_len > 0 {
                Some("question".to_string())
            } else {
                Some("none".to_string())
            }
        }
        _ => baseline
            .pending_interaction
            .clone()
            .or(if busy { session.pending_interaction.clone() } else { Some("none".to_string()) }),
    };
    let authoritative = (pending_source == Some("work")
        || (pending_source.is_none() && (baseline.pending_interaction.is_some() || !baseline.busy)))
        && pending_interaction.is_some();
    let last_turn_reason = if work_changed { session.last_turn_reason.clone() } else { baseline.last_turn_reason.clone() };
    let title = if run.titleEventSessions.contains(session_id) { session.title.clone() } else { baseline.title.clone() };
    let cwd = if work_changed { session.cwd.clone() } else { baseline.cwd.clone() };
    let worktree = if work_changed || session.worktree == baseline.worktree {
        session.worktree.clone()
    } else {
        baseline.worktree.clone()
    };
    let (external_owner_pid, external_owner_client_identity, external_owner_client_display_name) = if work_changed {
        (
            session.external_owner_pid,
            session.external_owner_client_identity.clone(),
            session.external_owner_client_display_name.clone(),
        )
    } else {
        (
            baseline.external_owner_pid,
            baseline.external_owner_client_identity.clone(),
            baseline.external_owner_client_display_name.clone(),
        )
    };
    let unchanged = session.busy == busy
        && session.main_turn_active == main_turn_active
        && session.pending_interaction == pending_interaction
        && session.last_turn_reason == last_turn_reason
        && session.title == title
        && session.cwd == cwd
        && session.worktree == worktree
        && session.external_owner_pid == external_owner_pid
        && session.external_owner_client_identity == external_owner_client_identity
        && session.external_owner_client_display_name == external_owner_client_display_name;
    if unchanged {
        return BaselineRowDecision::default();
    }
    BaselineRowDecision {
        changed: true,
        next: SessionWorkRow {
            busy,
            main_turn_active,
            pending_interaction: pending_interaction.clone(),
            last_turn_reason,
            title,
            cwd,
            worktree,
            external_owner_pid,
            external_owner_client_identity,
            external_owner_client_display_name,
        },
        authoritative_pending: authoritative.then_some(pending_interaction.unwrap_or_default()),
    }
}

/// The approvals cleanup `applySessionWorkBaseline` runs afterwards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingCleanup {
    pub clear_approvals: bool,
    pub clear_questions: bool,
}

pub fn pending_cleanup(pending: &str) -> PendingCleanup {
    match pending {
        "none" => PendingCleanup { clear_approvals: true, clear_questions: true },
        "question" => PendingCleanup { clear_approvals: true, clear_questions: false },
        _ => PendingCleanup::default(),
    }
}

// ── Turn phases ─────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnPhase {
    Running,
    Settled,
}

/// `onMainPage`'s per-turn decision: a turn that was running stays fresh until
/// it ends; a turn past the previous page frontier (or carrying one of our
/// pending prompts) settles immediately, older turns are marked settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnPageAction {
    KeepRunning,
    Settle,
    MarkSettled,
}

pub fn turn_page_action(
    phase: Option<TurnPhase>,
    turn_status: &str,
    turn_ordinal: f64,
    frontier: f64,
    ours: bool,
) -> TurnPageAction {
    let fresh = phase == Some(TurnPhase::Running)
        || (phase.is_none() && (turn_ordinal > frontier || ours));
    if turn_status == "running" {
        TurnPageAction::KeepRunning
    } else if fresh {
        TurnPageAction::Settle
    } else {
        TurnPageAction::MarkSettled
    }
}

/// `frontier = initial ? Infinity : Math.max(-1, ...previous.map(turn => turn.ordinal))`.
pub fn page_frontier(previous: &[Value], initial: bool) -> f64 {
    if initial {
        return f64::INFINITY;
    }
    previous
        .iter()
        .map(|turn| value_f64(turn, "ordinal").unwrap_or(0.0))
        .fold(-1.0_f64, f64::max)
}

// ── Session mentions ────────────────────────────────────────────────────────

/// A session row as the mention list reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MentionSessionRow {
    pub id: String,
    pub title: String,
    pub lastPrompt: Option<String>,
    pub workspaceId: Option<String>,
    pub hostId: Option<String>,
    pub archived: bool,
    pub updatedAt: String,
}

/// `sessionMentionTitle`: title, else the whitespace-collapsed last prompt,
/// else the id.
pub fn session_mention_title(session: &MentionSessionRow) -> String {
    let title = session.title.trim();
    if !title.is_empty() {
        return title.to_string();
    }
    if let Some(last_prompt) = session.lastPrompt.as_ref() {
        let collapsed = last_prompt.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            return collapsed;
        }
    }
    session.id.clone()
}

/// `sessionMentionCandidates`: local, unarchived, non-active sessions, newest
/// first, the active workspace's sessions ahead of the rest.
pub fn session_mention_candidates(
    sessions: &[MentionSessionRow],
    active_session_id: Option<&str>,
    active_workspace_id: Option<&str>,
    workspace_name: &dyn Fn(&str) -> Option<String>,
    format_time: &dyn Fn(&str) -> String,
) -> Vec<SessionMentionCandidate> {
    let mut eligible: Vec<&MentionSessionRow> = sessions
        .iter()
        .filter(|session| {
            session.workspaceId.is_some()
                && session.hostId.is_none()
                && !session.archived
                && Some(session.id.as_str()) != active_session_id
        })
        .collect();
    eligible.sort_by(|a, b| b.updatedAt.cmp(&a.updatedAt));
    let mut ordered: Vec<&MentionSessionRow> = Vec::with_capacity(eligible.len());
    for session in &eligible {
        if session.workspaceId.as_deref() == active_workspace_id {
            ordered.push(session);
        }
    }
    for session in &eligible {
        if session.workspaceId.as_deref() != active_workspace_id {
            ordered.push(session);
        }
    }
    ordered
        .into_iter()
        .map(|session| {
            let workspace_id = session.workspaceId.clone().unwrap_or_default();
            SessionMentionCandidate {
                id: session.id.clone(),
                workspaceId: workspace_id.clone(),
                title: session_mention_title(session),
                lastPrompt: session.lastPrompt.clone(),
                workspaceName: workspace_name(&workspace_id),
                time: format_time(&session.updatedAt),
            }
        })
        .collect()
}

/// `formatTime`: relative age buckets, falling back to the raw ISO string.
pub fn format_time(now_ms: i64, iso: &str, just_now: &str) -> String {
    let Some(parsed_ms) = parse_iso_ms(iso) else {
        return iso.to_string();
    };
    let diff_ms = now_ms - parsed_ms;
    let diff_h = diff_ms as f64 / 3_600_000.0;
    if diff_ms < 60_000 {
        return just_now.to_string();
    }
    if diff_h < 1.0 {
        return format!("{}m", (diff_ms as f64 / 60_000.0).round() as i64);
    }
    if diff_h < 24.0 {
        return format!("{}h", diff_h.round() as i64);
    }
    let diff_d = diff_ms as f64 / 86_400_000.0;
    if diff_d < 7.0 {
        return format!("{}d", diff_d.round() as i64);
    }
    if diff_d < 30.0 {
        return format!("{}w", (diff_d / 7.0).round() as i64);
    }
    if diff_d < 365.0 {
        return format!("{}mo", (diff_d / 30.0).round() as i64);
    }
    format!("{}y", (diff_d / 365.0).round() as i64)
}

/// `Date.parse(iso)` as epoch milliseconds; `None` for the TS `Invalid Date`.
pub fn parse_iso_ms(iso: &str) -> Option<i64> {
    let trimmed = iso.trim();
    let (date, rest) = trimmed.split_once('T').or_else(|| trimmed.split_once(' '))?;
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let day: i64 = date_parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut time_part = rest.trim_end_matches('Z');
    let mut offset_seconds: i64 = 0;
    if let Some(index) = time_part.rfind(['+', '-']) {
        let (time, offset) = time_part.split_at(index);
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let digits: String = offset.chars().skip(1).collect();
        let (hours, minutes) = if let Some((h, m)) = digits.split_once(':') {
            (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?)
        } else if digits.len() == 4 {
            (digits[..2].parse().ok()?, digits[2..].parse().ok()?)
        } else {
            (digits.parse().ok()?, 0)
        };
        offset_seconds = sign * (hours * 3600 + minutes * 60);
        time_part = time;
    }
    let mut time_parts = time_part.trim_end_matches('Z').trim_end_matches('z').split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next()?.parse().ok()?;
    let seconds_text = time_parts.next().unwrap_or("0");
    let seconds: f64 = if seconds_text.is_empty() { 0.0 } else { seconds_text.parse().ok()? };
    let days_from_civil = |y: i64, m: i64, d: i64| -> i64 {
        let y = if m <= 2 { y - 1 } else { y };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    };
    let days = days_from_civil(year, month, day);
    let ms = days * 86_400_000
        + hour * 3_600_000
        + minute * 60_000
        + (seconds * 1000.0) as i64
        - offset_seconds * 1000;
    Some(ms)
}

// ── Status / task projections ───────────────────────────────────────────────

/// `status` model label: the matched display name, else the model's tail after
/// the last `/`, else the raw id.
pub fn display_model_name(raw_model: &str, matched_display_name: Option<&str>, matched_model: Option<&str>) -> String {
    let matched_title = matched_display_name
        .filter(|title| !title.is_empty())
        .or(matched_model);
    match matched_title {
        Some(title) => title.to_string(),
        None => {
            if raw_model.contains('/') {
                raw_model.rsplit('/').next().unwrap_or(raw_model).to_string()
            } else {
                raw_model.to_string()
            }
        }
    }
}

/// `activeSessionModelUnknown`: a listed session whose model is still empty and
/// whose agent status has not settled.
pub fn active_session_model_unknown(row_model: Option<&str>, settled: bool) -> bool {
    row_model == Some("") && !settled
}

/// `status`/`gateVerdictInput` model: an unavailable model reads as `'—'`,
/// else the resolved send model, else `'—'`.
pub fn status_raw_model(unavailable: bool, resolved: Option<&str>) -> String {
    if unavailable {
        return "—".to_string();
    }
    resolved.unwrap_or("—").to_string()
}

/// `resolveGateChatModel`'s managed flag: the provider of the resolved entry.
pub fn is_managed_provider(provider: Option<&str>) -> bool {
    provider == Some(MANAGED_KIMI_CODE_PROVIDER_ID)
}

/// `hasActiveLocalManagedWork`'s first branch: a starting first prompt on a
/// managed default model.
pub fn first_prompt_is_managed(signed_in: bool, starting_first_prompt: bool, default_model_provider: Option<&str>) -> bool {
    signed_in && starting_first_prompt && is_managed_provider(default_model_provider)
}

/// `isLocalManagedSession`: signed in, no remote host, and the session's model
/// (or the default) resolves to the managed provider.
pub fn is_local_managed_session_parts(
    signed_in: bool,
    chat_host_id: Option<&str>,
    model_id: Option<&str>,
    model_provider: Option<&str>,
) -> bool {
    if !signed_in || chat_host_id.is_some() {
        return false;
    }
    if model_id.is_none() {
        return false;
    }
    is_managed_provider(model_provider)
}

/// `extractNoticeProviderErrorCode`: `JSON.parse(detail).details.providerErrorCode`.
pub fn extract_notice_provider_error_code(detail: Option<&str>) -> Option<String> {
    let detail = detail.filter(|detail| !detail.is_empty())?;
    let parsed: Value = serde_json::from_str(detail).ok()?;
    let details = parsed.as_object()?.get("details")?;
    let code = details.as_object()?.get("providerErrorCode")?;
    let code = code.as_str()?;
    if code.is_empty() {
        None
    } else {
        Some(code.to_string())
    }
}

/// `toUiTask`'s state mapping.
pub fn task_state(status: &str) -> &'static str {
    match status {
        "running" => "run",
        "completed" => "done",
        "cancelled" => "cancelled",
        _ => "fail",
    }
}

/// `toUiTask`'s timing for a running task: `m:ss`.
pub fn running_timing(elapsed_ms: f64) -> (String, f64) {
    let duration_ms = elapsed_ms;
    let elapsed = (duration_ms / 1000.0).round() as i64;
    let m = elapsed / 60;
    let s = elapsed % 60;
    (format!("{m}:{s:02}"), duration_ms)
}

/// `toUiTask`'s timing branch: below a minute `m:ss`, otherwise the shared
/// task duration formatter; without timestamps the status text is used.
#[derive(Clone, Debug, PartialEq)]
pub enum TaskTiming {
    Running { durationMs: f64 },
    Done { durationMs: f64 },
    Status,
}

pub fn task_timing(
    status: &str,
    started_at: Option<&str>,
    completed_at: Option<&str>,
    now_ms: i64,
) -> TaskTiming {
    let started_ms = started_at.and_then(parse_iso_ms);
    if status == "running" {
        if let Some(started_ms) = started_ms {
            return TaskTiming::Running { durationMs: (now_ms - started_ms) as f64 };
        }
    } else if let (Some(completed_ms), Some(started_ms)) = (completed_at.and_then(parse_iso_ms), started_ms) {
        return TaskTiming::Done { durationMs: (completed_ms - started_ms) as f64 };
    }
    TaskTiming::Status
}

/// `toUiTask`'s text for a running or finished duration, through the shared
/// task duration formatter.
pub fn timing_labels(timing: &TaskTiming, t: &dyn Fn(&str) -> String, format_duration: &dyn Fn(f64, &str, &str, &str) -> String) -> String {
    match timing {
        TaskTiming::Running { durationMs } => {
            let (time, _) = running_timing(*durationMs);
            let template = t("tasks.timingRunning");
            template.replace("{time}", &time)
        }
        TaskTiming::Done { durationMs } => {
            let opts = crate::FormatDurationOptions::default();
            let time = crate::format_duration(*durationMs, "en", &opts);
            let template = t("tasks.timingDone");
            template.replace("{time}", &time)
        }
        TaskTiming::Status => String::new(),
    }
}

/// `conversationTurnError`: only an ended failed turn with an error.
pub fn conversation_turn_error(turn: Option<&ConversationTurn>) -> Option<AppTurnError> {
    let turn = turn?;
    if turn.status != "ended" || turn.outcome.as_deref() != Some("failed") {
        return None;
    }
    let error = turn.error.as_ref()?;
    Some(AppTurnError {
        code: error.code.clone(),
        message: error.message.clone(),
        name: error.name.clone().unwrap_or_default(),
        retryable: error.retryable.unwrap_or(false),
        statusCode: error.status_code.unwrap_or(0.0),
        requestId: error.request_id.clone().unwrap_or_default(),
        providerErrorCode: error.provider_error_code.clone().unwrap_or_default(),
        endReason: turn.end_reason.clone().unwrap_or_default(),
    })
}

/// `conversationTurnRetry`: only while the turn is running.
pub fn conversation_turn_retry(turn: Option<&ConversationTurn>) -> Option<AppTurnRetry> {
    let turn = turn?;
    if turn.status != "running" {
        return None;
    }
    let retry = turn.retry.as_ref()?;
    Some(AppTurnRetry {
        failedAttempt: retry.attempt,
        nextAttempt: retry.next_attempt,
        maxAttempts: retry.max_attempts,
        delayMs: retry.delay_ms,
        errorName: retry.error.name.clone(),
        errorMessage: retry.error.message.clone(),
        statusCode: retry.error.status_code.unwrap_or(0.0),
    })
}

/// `sessionPlansOf`: every plan-review tool call keyed by item id.
pub fn session_plans_of(turns: &[ConversationTurn]) -> BTreeMap<String, SessionPlan> {
    let mut plans = BTreeMap::new();
    for turn in turns {
        for item in &turn.items {
            let ConversationItem::ToolCall(tool_call) = item else {
                continue;
            };
            if let Some(plan) = plan_of(tool_call) {
                plans.insert(tool_call.item_id.clone(), plan);
            }
        }
    }
    plans
}

fn plan_of(item: &ToolCallItem) -> Option<SessionPlan> {
    let display = item.display.as_ref()?.as_object()?;
    if display.get("kind").and_then(Value::as_str) != Some("plan_review") {
        return None;
    }
    let review = display.get("review")?.as_object()?;
    Some(SessionPlan {
        toolCallId: item.item_id.clone(),
        plan: display.get("plan").and_then(Value::as_str).unwrap_or("").to_string(),
        path: display.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
        review: SessionPlanReview {
            state: review.get("state").and_then(Value::as_str).unwrap_or("pending").to_string(),
            selectedOption: review.get("selected_option").and_then(Value::as_str).unwrap_or("").to_string(),
            feedback: review.get("feedback").and_then(Value::as_str).unwrap_or("").to_string(),
        },
    })
}

/// `resolveImageUrl`: remote/data/blob sources pass through; a local path is
/// resolved (the resolver is injected) and falls back to the source on error.
pub fn is_direct_image_source(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    lower.starts_with("http:") || lower.starts_with("https:") || lower.starts_with("data:") || lower.starts_with("blob:")
}

pub fn resolve_image_url(src: &str, resolve_local: &dyn Fn(&str) -> Option<String>) -> String {
    if is_direct_image_source(src) {
        return src.to_string();
    }
    resolve_local(src).unwrap_or_else(|| src.to_string())
}

/// `activateSkill`'s worktree guards: blocked sends stop, a gated worktree
/// waits for the settle check before it proceeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillActivationGate {
    Blocked,
    WaitForSettle,
    Proceed,
}

pub fn skill_activation_gate(blocks_send: bool, gated: bool, settled: bool) -> SkillActivationGate {
    if blocks_send {
        return SkillActivationGate::Blocked;
    }
    if gated && !settled {
        return SkillActivationGate::WaitForSettle;
    }
    SkillActivationGate::Proceed
}

/// `sessionExecutionState` for the store facade.
pub fn execution_state_for_store(parts: &ExecutionStateParts) -> SessionExecutionState {
    SessionExecutionState {
        turn_id: parts.turn_id.clone(),
        status: match parts.status.as_str() {
            "running" => SessionExecutionStatus::Running,
            "paused" => SessionExecutionStatus::Paused,
            "idle" => SessionExecutionStatus::Idle,
            _ => SessionExecutionStatus::Unknown,
        },
        resolving: parts.resolving,
    }
}

/// `applyEvent`'s diff application: a section only writes when it changed.
pub fn changed<T: PartialEq>(next: &T, snapshot: &T) -> bool {
    next != snapshot
}

/// The diff `applyEvent` writes back after `reduceAppEvent`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApplyEventEffects {
    pub sessions_changed: bool,
    pub active_session_changed: bool,
    pub next_active_session_id: Option<String>,
    pub config_changed: bool,
    pub next_config: Option<Value>,
    pub warnings_changed: bool,
    pub next_warnings: Vec<String>,
}

/// `applyEvent`: `sessionDeleted` short-circuits into the local delete; the
/// reducer's output is diffed against the snapshot and only changed sections
/// write back (approvals, questions and goals always apply their diff).
pub fn apply_event(
    snapshot: &KimiClientState,
    event: &Value,
    ctx: &ReduceContext,
    session_deleted: &mut dyn FnMut(&str),
) -> ApplyEventEffects {
    if event.get("type").and_then(Value::as_str) == Some("sessionDeleted") {
        let session_id = event.get("sessionId").and_then(Value::as_str).unwrap_or("");
        session_deleted(session_id);
        return ApplyEventEffects::default();
    }
    let next = reduce_app_event(snapshot, event, ctx);
    ApplyEventEffects {
        sessions_changed: next.sessions != snapshot.sessions,
        active_session_changed: next.active_session_id != snapshot.active_session_id,
        next_active_session_id: next.active_session_id.clone(),
        config_changed: next.config != snapshot.config,
        next_config: next.config.clone(),
        warnings_changed: next.warnings != snapshot.warnings,
        next_warnings: next.warnings.clone(),
    }
}

/// `applyEvent` config: `next.config ?? null`.
pub fn event_config(next: Option<Value>) -> Value {
    next.unwrap_or(Value::Null)
}

/// `configChanged` warnings: the event's own warnings win over the config's.
pub fn config_event_warnings(event: &Value) -> Option<Vec<Value>> {
    event
        .get("warnings")
        .and_then(Value::as_array)
        .or_else(|| event.get("config").and_then(|config| config.get("warnings")).and_then(Value::as_array))
        .cloned()
}

/// `processEvent`'s requested agent id for the side-chat filter.
pub fn requested_agent_id(event: &Value) -> Option<&str> {
    match event.get("type").and_then(Value::as_str) {
        Some("approvalRequested") => event.get("approval").and_then(|approval| approval.get("agentId")).and_then(Value::as_str),
        Some("questionRequested") => event.get("question").and_then(|question| question.get("agentId")).and_then(Value::as_str),
        _ => None,
    }
}

/// `processEvent`'s interaction-notified branches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionEvent {
    Approval,
    Question,
    Ended,
    None,
}

pub fn interaction_event_of(event: &Value) -> InteractionEvent {
    match event.get("type").and_then(Value::as_str) {
        Some("approvalRequested") => InteractionEvent::Approval,
        Some("questionRequested") => InteractionEvent::Question,
        Some("interactionEnded") => InteractionEvent::Ended,
        _ => InteractionEvent::None,
    }
}

/// `applyHostAccountEvent`'s baseline note for the `sessionWorkChanged`
/// external owner epoch.
pub fn notes_external_owner(event: &Value) -> bool {
    event.get("type").and_then(Value::as_str) == Some("sessionWorkChanged")
        && event.get("externalOwner").map(|owner| !owner.is_null()).unwrap_or(false)
}

/// `findSubagentPromptForTask`: a list prompt picks the swarm member's entry.
pub fn subagent_prompt_for(entry: Option<&Value>, swarm_index: Option<usize>) -> Option<String> {
    let entry = entry?;
    match entry {
        Value::Array(items) => {
            let index = swarm_index?;
            items.get(index).and_then(Value::as_str).map(str::to_string)
        }
        Value::String(text) => Some(text.clone()),
        _ => None,
    }
}

pub const SUBAGENT_NAME_MAX_LENGTH: usize = 40;

/// `subagentDisplayName`: the running (else last) subagent task description,
/// trimmed and cut to 39 chars plus an ellipsis, falling back to the agent id.
pub fn subagent_display_name(tasks: &[SessionTask], agent_id: &str) -> String {
    let own: Vec<&SessionTask> = tasks
        .iter()
        .filter(|task| task.kind == "subagent" && task.agentId == agent_id)
        .collect();
    let description = own
        .iter()
        .find(|task| task.state == "running")
        .or_else(|| own.last())
        .map(|task| task.description.trim().to_string());
    let Some(description) = description else {
        return agent_id.to_string();
    };
    if description.is_empty() {
        return agent_id.to_string();
    }
    let chars: Vec<char> = description.chars().collect();
    if chars.len() <= SUBAGENT_NAME_MAX_LENGTH {
        return description;
    }
    let head: String = chars[..SUBAGENT_NAME_MAX_LENGTH - 1].iter().collect();
    format!("{}…", head.trim_end())
}

/// `promptIdOf` reads `message.metadata['kimiWeb.promptId']`.
pub fn prompt_id_of(message: &AppMessage) -> Option<String> {
    message
        .metadata
        .get("kimiWeb.promptId")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// `toAppTaskStatus`: killed sessions count as cancelled, unknown states fail.
pub fn to_app_task_status(state: &str) -> &'static str {
    match state {
        "running" => "running",
        "completed" => "completed",
        "killed" => "cancelled",
        _ => "failed",
    }
}

/// `toAppTaskKind`: subagents stay subagents, shell tasks are bash.
pub fn to_app_task_kind(kind: &str) -> &'static str {
    match kind {
        "subagent" => "subagent",
        "shell" => "bash",
        _ => "tool",
    }
}

/// `toSubagentPhase`: a running subagent is suspended or working by phase,
/// otherwise the task status names the phase.
pub fn to_subagent_phase(phase: &str, status: &str) -> AppSubagentPhase {
    if status == "running" {
        return if phase == "suspended" {
            AppSubagentPhase::Suspended
        } else {
            AppSubagentPhase::Working
        };
    }
    match status {
        "completed" => AppSubagentPhase::Completed,
        "cancelled" => AppSubagentPhase::Cancelled,
        _ => AppSubagentPhase::Failed,
    }
}

/// The wire string of a subagent phase (`AppSubagentPhase` has no `as_str`
/// in its own module, so the variant names are written out here).
pub fn subagent_phase_str(phase: AppSubagentPhase) -> &'static str {
    match phase {
        AppSubagentPhase::Queued => "queued",
        AppSubagentPhase::Working => "working",
        AppSubagentPhase::Suspended => "suspended",
        AppSubagentPhase::Completed => "completed",
        AppSubagentPhase::Failed => "failed",
        AppSubagentPhase::Cancelled => "cancelled",
    }
}

/// `sessionTasksToAppTasks`: daemon session tasks become the API app tasks.
/// Optional TS fields become empty strings in the fork type.
pub fn session_tasks_to_app_tasks(tasks: &[SessionTask], session_id: &str) -> Vec<ApiAppTask> {
    tasks
        .iter()
        .map(|task| {
            let status = to_app_task_status(&task.state);
            ApiAppTask {
                id: task.taskId.clone(),
                agentId: task.agentId.clone(),
                sessionId: session_id.to_string(),
                kind: to_app_task_kind(&task.kind).to_string(),
                description: task.description.clone(),
                status: status.to_string(),
                command: task.command.clone(),
                createdAt: task.startedAt.clone(),
                startedAt: task.startedAt.clone(),
                completedAt: task.endedAt.clone(),
                outputLines: Vec::new(),
                text: task.resultSummary.clone(),
                subagentPhase: if task.kind == "subagent" {
                    subagent_phase_str(to_subagent_phase(&task.phase, status)).to_string()
                } else {
                    String::new()
                },
                subagentType: String::new(),
                model: task.model.clone(),
                thinkingEffort: task.thinkingEffort.clone(),
                parentToolCallId: task.parentToolCallId.clone(),
                suspendedReason: if status == "running" { task.stateReason.clone() } else { String::new() },
                swarmIndex: task.swarmIndex,
                runInBackground: task.detached,
            }
        })
        .collect()
}

/// `activeAppTasks`' BTW filter: a task row is hidden when its agent is an
/// open side chat target or a closed side-chat agent.
pub fn hides_side_chat_row(
    agent_id: Option<&str>,
    target_agent_ids: &HashSet<String>,
    is_closed_side_chat_agent: &dyn Fn(&str) -> bool,
) -> bool {
    let Some(agent_id) = agent_id else {
        return false;
    };
    target_agent_ids.contains(agent_id) || is_closed_side_chat_agent(agent_id)
}

/// `toUiQuestion`.
pub fn to_ui_question(q: &AppQuestionRequest) -> UIQuestion {
    UIQuestion {
        questionId: q.questionId.clone(),
        sessionId: q.sessionId.clone(),
        toolCallId: q.toolCallId.clone(),
        questions: q
            .questions
            .iter()
            .map(|qi| UIQuestionItem {
                id: qi.id.clone(),
                question: qi.question.clone(),
                header: qi.header.clone(),
                body: qi.body.clone(),
                options: qi
                    .options
                    .iter()
                    .map(|o| UIQuestionOption {
                        id: o.id.clone(),
                        label: o.label.clone(),
                        description: o.description.clone(),
                    })
                    .collect(),
                multiSelect: qi.multiSelect,
                allowOther: qi.allowOther,
                otherLabel: qi.otherLabel.clone(),
                otherDescription: qi.otherDescription.clone(),
            })
            .collect(),
    }
}

/// `onQuestionRequested`'s preview: `header: question`, else whichever exists.
pub fn question_preview(header: Option<&str>, question: Option<&str>) -> String {
    let header = header.map(str::trim).unwrap_or("");
    let question_text = question.map(str::trim).unwrap_or("");
    if !header.is_empty() && !question_text.is_empty() {
        format!("{header}: {question_text}")
    } else if !question_text.is_empty() {
        question_text.to_string()
    } else {
        header.to_string()
    }
}

/// `isLocalManagedSession` uses this code on turn errors and notices.
pub fn is_business_membership_revoked_code(code: Option<&str>) -> bool {
    code == Some("business_membership_revoked")
}

/// `notifySessionDeleted` style code check for a failed conversation.
pub fn is_session_not_found(code: i64) -> bool {
    code == SESSION_NOT_FOUND_CODE
}

// ── Path / roots helpers ────────────────────────────────────────────────────

/// `skillRootsKey`: `[hostId ?? null, root, ...additionalDirs]`.
pub fn skill_roots_key(host_id: Option<&str>, root: &str, additional_dirs: &[String]) -> String {
    let mut parts: Vec<Value> = Vec::with_capacity(2 + additional_dirs.len());
    parts.push(host_id.map(|id| Value::String(id.to_string())).unwrap_or(Value::Null));
    parts.push(Value::String(root.to_string()));
    for dir in additional_dirs {
        parts.push(Value::String(dir.clone()));
    }
    Value::Array(parts).to_string()
}

pub fn has_failed_skills_refresh(
    refreshed: &HashMap<String, SkillRootsRefreshState>,
    workspace_id: &str,
    roots_key: &str,
) -> bool {
    refreshed
        .get(workspace_id)
        .map(|state| state.failed && state.rootsKey == roots_key)
        .unwrap_or(false)
}

/// `refreshSkillsForRoots`'s early return: same roots and not failed.
pub fn should_refresh_skill_roots(previous: Option<&SkillRootsRefreshState>, roots_key: &str) -> bool {
    match previous {
        Some(previous) => !(previous.rootsKey == roots_key && !previous.failed),
        None => true,
    }
}

/// `sessionBelongsToRoots`: an explicit workspace id wins; otherwise the cwd
/// must match one of the roots.
pub fn session_belongs_to_roots(
    session_workspace_id: Option<&str>,
    session_cwd: &str,
    workspace_id: &str,
    root: &str,
    additional_dirs: &[String],
) -> bool {
    if let Some(id) = session_workspace_id {
        return id == workspace_id;
    }
    let session_root = workspaceRootKey(session_cwd);
    std::iter::once(root)
        .chain(additional_dirs.iter().map(String::as_str))
        .any(|dir| workspaceRootKey(dir) == session_root)
}

/// `workspaceUpdated` rootsChanged: the root or the ordered additional dirs.
pub fn workspace_roots_changed(previous_root: Option<&str>, previous_dirs: &[String], next_root: &str, next_dirs: &[String]) -> bool {
    previous_root != Some(next_root) || previous_dirs != next_dirs
}

/// `workspace`'s branch: the last `/` segment of the active session cwd.
pub fn workspace_branch(cwd: Option<&str>) -> String {
    match cwd {
        Some(cwd) => cwd.rsplit('/').next().unwrap_or(cwd).to_string(),
        None => "main".to_string(),
    }
}

/// The done-list cwd label: the basename, or `-` without one.
pub fn cwd_label(cwd: &str) -> String {
    if cwd.is_empty() {
        return "-".to_string();
    }
    path_basename(cwd)
}

// ── Memoized selectors ──────────────────────────────────────────────────────

/// One dependency key (`sameOptions` / version checks compare these).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectorKey {
    pub value: Value,
}

/// A projection memo keyed by a dependency list, with a bounded entry count
/// like the WeakMap-per-entry caches in the TS.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoizedSelector<K, T> {
    pub entries: Vec<(K, T)>,
    pub max_entries: usize,
}

impl<K: PartialEq + Clone, T: Clone> MemoizedSelector<K, T> {
    pub fn new(max_entries: usize) -> Self {
        Self { entries: Vec::new(), max_entries }
    }

    pub fn get_or_compute(&mut self, key: K, compute: impl FnOnce() -> T) -> T {
        if let Some((_, cached)) = self.entries.iter().find(|(cached_key, _)| *cached_key == key) {
            return cached.clone();
        }
        let value = compute();
        if self.max_entries > 0 && self.entries.len() >= self.max_entries {
            self.entries.remove(0);
        }
        self.entries.push((key, value.clone()));
        value
    }

    pub fn forget(&mut self, key: &K) {
        self.entries.retain(|(cached_key, _)| cached_key != key);
    }
}

/// `flatRenderCount`: grow the window so any row with a status below the
/// window's end stays visible.
pub fn flat_render_count(all: &[Session], visible_count: usize, has_status: impl Fn(&Session) -> bool) -> usize {
    let mut window = visible_count;
    let mut index = all.len();
    while index > window {
        index -= 1;
        if has_status(&all[index]) {
            window = index + 1;
            break;
        }
    }
    window
}

/// `flatRowHasStatus`: any non-idle display status.
pub fn flat_row_has_status(s: &Session, unread: bool, questions: usize, approvals: usize) -> bool {
    session_display_status(SessionDisplayStatusInput {
        busy: s.busy,
        unread,
        question_count: questions,
        approval_count: approvals,
        pending_interaction: pending_interaction_of(s.pending_interaction()),
        last_turn_reason: last_turn_reason_of(s.last_turn_reason()),
    }) != SessionDisplayStatus::Idle
}

/// `pendingInteraction`: the union member, `'none'` included.
pub fn pending_interaction_of(raw: Option<&str>) -> Option<PendingInteraction> {
    match raw {
        Some("none") => Some(PendingInteraction::None),
        Some("approval") => Some(PendingInteraction::Approval),
        Some("question") => Some(PendingInteraction::Question),
        _ => None,
    }
}

pub fn last_turn_reason_of(raw: Option<&str>) -> Option<LastTurnReason> {
    match raw {
        Some("completed") => Some(LastTurnReason::Completed),
        Some("cancelled") => Some(LastTurnReason::Cancelled),
        Some("failed") => Some(LastTurnReason::Failed),
        _ => None,
    }
}

/// `loadMoreFlatSessions`: advance the window and page when it passes the end.
pub fn next_flat_visible_count(render_count: usize, all_len: usize, has_more: bool, page_size: usize) -> (usize, bool) {
    let next = render_count + page_size;
    (next, next > all_len && has_more)
}

/// `activationBadges`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActivationBadges {
    pub plan: bool,
    pub goal: Option<GoalBadge>,
    pub swarm: Option<SwarmMemberTotals>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoalBadge {
    pub status: AppGoalStatus,
    pub turnsUsed: f64,
    pub elapsedMs: f64,
}

pub fn goal_badge(goal: Option<&AppGoal>) -> Option<GoalBadge> {
    let goal = goal?;
    if goal.status == APP_GOAL_STATUS_COMPLETE {
        return None;
    }
    Some(GoalBadge {
        status: goal.status.clone(),
        turnsUsed: goal.turnsUsed,
        elapsedMs: goal.wallClockMs,
    })
}

pub fn activation_badges(plan: bool, goal: Option<&AppGoal>, swarm: SwarmMemberTotals) -> ActivationBadges {
    ActivationBadges {
        plan,
        goal: goal_badge(goal),
        swarm: (swarm.total > 0).then_some(swarm),
    }
}

/// `sessionExecutionState`: unknown until connected and loaded; paused while
/// an awaited approval is unanswered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecutionStateParts {
    pub turn_id: Option<String>,
    pub status: String,
    pub resolving: bool,
}

pub fn session_execution_state(
    connected: bool,
    loaded: bool,
    tail_turn_id: Option<&str>,
    main_turn_running: bool,
    awaited: &[String],
    is_approval_answered: &dyn Fn(&str) -> bool,
) -> ExecutionStateParts {
    let turn_id = tail_turn_id.map(str::to_string);
    if !connected || !loaded {
        return ExecutionStateParts {
            turn_id: None,
            status: "unknown".to_string(),
            resolving: false,
        };
    }
    if !main_turn_running {
        return ExecutionStateParts { turn_id, status: "idle".to_string(), resolving: false };
    }
    if !awaited.is_empty() {
        let resolving = awaited.iter().all(|id| is_approval_answered(id));
        return ExecutionStateParts { turn_id, status: "paused".to_string(), resolving };
    }
    ExecutionStateParts { turn_id, status: "running".to_string(), resolving: false }
}

/// `working`: in flight, a running turn or a pending prompt, else the latest
/// projected agent turn is running.
pub fn working(in_flight: bool, turn_active: bool, prompt_pending: bool, latest_turn_running: bool) -> bool {
    if in_flight || turn_active || prompt_pending {
        return true;
    }
    latest_turn_running
}

/// `canUsePromptPrediction`: every guard must hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PromptPredictionGuards {
    pub flag_enabled: bool,
    pub is_active_session: bool,
    pub main_view_chat: bool,
    pub session_loading: bool,
    pub document_visible: bool,
    pub plan_mode: bool,
    pub plan_armed: bool,
    pub goal_mode: bool,
    pub has_pending_local_work: bool,
    pub approvals_len: usize,
    pub questions_len: usize,
}

pub fn can_use_prompt_prediction(guards: &PromptPredictionGuards) -> bool {
    guards.flag_enabled
        && guards.is_active_session
        && guards.main_view_chat
        && !guards.session_loading
        && guards.document_visible
        && !guards.plan_mode
        && !guards.plan_armed
        && !guards.goal_mode
        && !guards.has_pending_local_work
        && guards.approvals_len == 0
        && guards.questions_len == 0
}

/// `hasPendingLocalWork`.
pub fn has_pending_local_work(
    in_flight: bool,
    queued_len: usize,
    optimistic_len: usize,
    has_held_first_prompt: bool,
) -> bool {
    in_flight || queued_len > 0 || optimistic_len > 0 || has_held_first_prompt
}

/// `hasEmptyPromptPredictionInput` for the storage fallback (no live editor).
pub fn storage_input_is_empty(draft_text: Option<&str>, snapshot: Option<&Value>) -> bool {
    if draft_text.map(|text| !text.trim().is_empty()).unwrap_or(false) {
        return false;
    }
    let attachment_order = snapshot.and_then(|snapshot| snapshot.get("attachmentOrder"));
    match attachment_order {
        Some(Value::Array(order)) => order.is_empty(),
        _ => true,
    }
}

/// `unechoedOptimisticMessages`: optimistic messages whose prompt id is not
/// (yet) in the conversation.
pub fn unechoed_optimistic_messages(
    optimistic: &[Value],
    turn_prompt_ids: &[String],
) -> Vec<Value> {
    optimistic
        .iter()
        .filter(|message| {
            let prompt_id = message
                .get("metadata")
                .and_then(|metadata| metadata.get("kimiWeb.promptId"))
                .and_then(Value::as_str);
            match prompt_id {
                None => true,
                Some(prompt_id) => !turn_prompt_ids.iter().any(|id| id == prompt_id),
            }
        })
        .cloned()
        .collect()
}

/// Every prompt id of the opener items in turns, for the echo check above.
pub fn opener_prompt_ids(turns: &[Value]) -> Vec<String> {
    turns
        .iter()
        .flat_map(turn_items)
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("user_message"))
        .filter_map(|item| item.get("prompt_ids").and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// `nextOptimisticMsgId`: `msg_opt_<base36 time>_<seq>`.
pub fn next_optimistic_msg_id(seq: &mut u64, now_ms: u64) -> String {
    *seq += 1;
    format!("msg_opt_{}_{}", base36(now_ms), seq)
}

pub fn base36(mut value: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value == 0 {
        return "0".to_string();
    }
    let mut out = Vec::new();
    while value > 0 {
        out.push(DIGITS[(value % 36) as usize]);
        value /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// `mergeSessionRowDurable`: adopt the durable row's work fields only while
/// the owner epoch is current and we follow an external owner without an
/// in-flight prompt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DurableSessionRow {
    pub title: Option<String>,
    pub archived: Option<bool>,
    pub archivedAt: Option<String>,
    pub updatedAt: Option<String>,
    pub lastPrompt: Option<String>,
    pub messageCount: Option<f64>,
    pub externalOwner: Option<ExternalSessionOwner>,
    pub busy: Option<bool>,
    pub mainTurnActive: Option<bool>,
    pub pendingInteraction: Option<String>,
    pub lastTurnReason: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DurableMergeEffects {
    pub title: String,
    pub archived: bool,
    pub archived_at: String,
    pub updated_at: String,
    pub last_prompt: String,
    pub message_count: f64,
    pub external_owner: Option<ExternalSessionOwner>,
    pub adopt_work: bool,
    pub busy: bool,
    pub main_turn_active: bool,
    pub pending_interaction: String,
    pub last_turn_reason: Option<String>,
}

#[allow(clippy::too_many_arguments)]
pub fn merge_session_row_durable(
    current_title: &str,
    current_archived: bool,
    current_archived_at: &str,
    current_updated_at: &str,
    current_last_prompt: &str,
    current_message_count: f64,
    current_external_owner: Option<&ExternalSessionOwner>,
    current_busy: bool,
    current_main_turn_active: bool,
    current_pending_interaction: &str,
    row: &DurableSessionRow,
    owner_current: bool,
    in_flight: bool,
) -> DurableMergeEffects {
    let external_owner = if owner_current {
        row.externalOwner.clone()
    } else {
        current_external_owner.cloned()
    };
    let follows_external = external_owner.is_some() || current_external_owner.is_some();
    let adopt_work = owner_current && follows_external && !in_flight;
    let updated_at = match row.updatedAt.as_deref() {
        Some(updated) if parse_iso_ms(updated).unwrap_or(i64::MIN) > parse_iso_ms(current_updated_at).unwrap_or(i64::MIN) => updated.to_string(),
        _ => current_updated_at.to_string(),
    };
    DurableMergeEffects {
        title: row.title.clone().unwrap_or_else(|| current_title.to_string()),
        archived: row.archived.unwrap_or(current_archived),
        archived_at: row.archivedAt.clone().unwrap_or_else(|| current_archived_at.to_string()),
        updated_at,
        last_prompt: row.lastPrompt.clone().unwrap_or_else(|| current_last_prompt.to_string()),
        message_count: row.messageCount.unwrap_or(current_message_count),
        external_owner,
        adopt_work,
        busy: if adopt_work { row.busy.unwrap_or(current_busy) } else { current_busy },
        main_turn_active: if adopt_work { row.mainTurnActive.unwrap_or(current_main_turn_active) } else { current_main_turn_active },
        pending_interaction: if adopt_work {
            row.pendingInteraction.clone().unwrap_or_else(|| current_pending_interaction.to_string())
        } else {
            current_pending_interaction.to_string()
        },
        last_turn_reason: if adopt_work { row.lastTurnReason.clone() } else { None },
    }
}

/// `externalOwnerEpochBySession`: bumped on every ownership change.
pub fn bump_owner_epoch(epochs: &mut HashMap<String, u64>, session_id: &str) -> u64 {
    let next = epochs.get(session_id).copied().unwrap_or(0) + 1;
    epochs.insert(session_id.to_string(), next);
    next
}

/// `markInteractionNotified`: true only the first time an interaction is seen.
pub fn mark_interaction_notified(
    notified: &mut HashMap<String, HashSet<String>>,
    session_id: &str,
    interaction_id: &str,
) -> bool {
    let set = notified.entry(session_id.to_string()).or_default();
    set.insert(interaction_id.to_string())
}

/// `processEvent`'s row-refresh decision after a work change.
pub fn should_refresh_row_after_work_change(
    main_turn_active: Option<bool>,
    busy: bool,
    was_main_turn_active: bool,
    had_external_owner: bool,
) -> bool {
    (main_turn_active == Some(false) || !busy) && (was_main_turn_active || had_external_owner)
}

/// `applyHostAccountEvent`: whether the event is consumed by the host lane.
pub fn apply_host_account_event_kind(event_type: &str) -> bool {
    matches!(
        event_type,
        "modelCatalogChanged" | "configChanged" | "pluginsChanged" | "capabilityChanged"
    )
}

/// `createOnEventHandler`'s baseline bookkeeping for one event.
pub fn note_baseline_event(
    run: &mut SessionWorkBaselineRun,
    session_id: &str,
    event_type: &str,
    session_title: Option<&str>,
    pending_interaction: Option<&str>,
    busy: bool,
    title: Option<&str>,
) {
    let is_work_event = event_type == "sessionWorkChanged";
    let is_interaction_event = matches!(
        event_type,
        "approvalRequested" | "questionRequested" | "interactionEnded" | "interactionsReset"
    );
    if is_work_event {
        run.workEventSessions.insert(session_id.to_string());
        if session_title.is_some() {
            run.titleEventSessions.insert(session_id.to_string());
        }
        if pending_interaction.is_some() || !busy {
            run.pendingEventSourceBySession
                .insert(session_id.to_string(), "work".to_string());
        }
    } else if is_interaction_event {
        run.pendingEventSourceBySession
            .insert(session_id.to_string(), "interaction".to_string());
    } else if event_type == "sessionMetaUpdated" && title.is_some() {
        run.titleEventSessions.insert(session_id.to_string());
    }
}

/// `exportSessionWithToast`'s revision guard: show the running toast only when
/// nothing replaced it since the timer was armed.
pub fn export_running_toast_due(running_revision: u64, current_revision: u64) -> bool {
    running_revision == current_revision
}

/// `exportSessionWithToast`'s success branch: the done toast replaces the
/// running one only while it is still current.
pub fn export_done_toast_due(
    is_desktop: bool,
    ok: bool,
    running_revision: u64,
    current_revision: u64,
    running_shown: bool,
    latest_key_is_ours: bool,
) -> bool {
    ok && !is_desktop && running_revision == current_revision && (!running_shown || latest_key_is_ours)
}

/// `undoArchive`'s branch: `reopen` re-archives and re-shows the toast, the
/// plain branch restores and dismisses it on success.
pub fn undo_archive_outcome(reopen: bool, still_listed: bool, restored: bool) -> &'static str {
    if reopen {
        if still_listed {
            "handled"
        } else {
            "show-toast"
        }
    } else if restored {
        "dismiss-toast"
    } else {
        "handled"
    }
}

/// `takeoverExternalSession`'s post-success effects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TakeoverEffects {
    pub owner_epoch: u64,
    pub clear_external_owner: bool,
    pub resume_external_sync: bool,
    pub force_row_refresh: bool,
}

pub fn takeover_effects(epochs: &mut HashMap<String, u64>, session_id: &str, had_owner: bool) -> TakeoverEffects {
    TakeoverEffects {
        owner_epoch: bump_owner_epoch(epochs, session_id),
        clear_external_owner: had_owner,
        resume_external_sync: true,
        force_row_refresh: true,
    }
}

/// `whenSessionProfileSettled`: drain the per-session write chain until it is
/// stable, ANDing every outcome.
pub fn drain_profile_chain(chain: &mut HashMap<String, Vec<bool>>, session_id: &str) -> bool {
    let Some(tails) = chain.remove(session_id) else {
        return true;
    };
    tails.into_iter().all(|ok| ok)
}

/// `hasEmptyPromptPredictionInput` with the editor inventory.
pub fn editor_input_is_empty(text: &str, active_attachment_ids: usize) -> bool {
    text.trim().is_empty() && active_attachment_ids == 0
}

/// `permission_mode_from_config` keeps its own module; this wraps the null
/// default for a missing config (`config === null` short circuits).
pub fn default_permission_mode_of_config(config: Option<&Value>) -> Option<String> {
    let config = config?;
    let raw = config.get("defaultPermissionMode").unwrap_or(&Value::Null);
    permission_mode_from_config(raw).map(|mode| mode.as_str().to_string())
}

/// The `turns` selector's pending-prompt numbering: base non-compaction turns
/// + 1.
pub fn pending_turn_start_no(roles: &[String]) -> usize {
    roles.iter().filter(|role| role.as_str() != "compaction").count() + 1
}

/// `sessionRowRefreshBySession` scheduling: an in-flight refresh coalesces and
/// records a forced re-run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionRowRefreshQueue {
    pub by_session: HashMap<String, u64>,
    pub forced: HashSet<String>,
    pub runs: u64,
}

impl SessionRowRefreshQueue {
    /// Returns true when a new task must be started.
    pub fn schedule(&mut self, session_id: &str, force: bool) -> bool {
        if self.by_session.contains_key(session_id) {
            if force {
                self.forced.insert(session_id.to_string());
            }
            return false;
        }
        self.runs += 1;
        self.by_session.insert(session_id.to_string(), self.runs);
        true
    }

    /// Finish one task; a forced re-run is scheduled again.
    pub fn finish(&mut self, session_id: &str) -> bool {
        self.by_session.remove(session_id);
        self.forced.remove(session_id)
    }
}

// ── Localized message types ─────────────────────────────────────────────────

/// `tasks.timingRunning` / `tasks.timingDone` and the export toast titles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientMessage {
    TasksTimingRunning { time: String },
    TasksTimingDone { time: String },
    ExportStarted,
    ExportDone,
    DeleteToast,
    AttachmentOpenUnsupported { name: String },
    ArchiveToastUndo,
    ReopenToastLead,
    CompleteToastLead,
    ArchiveToastMid,
    ArchiveToastSettings,
    ArchiveToastTail,
    AdminBatchDoneToast { n: usize },
    AdminBatchReopenedToast { n: usize },
    AdminBatchFailedSuffix { n: usize },
    AdminUndo,
    ModelSwitchCompactAborted,
    AccountSwitchBusy,
    GoalStartTitle,
    GoalStartConfirm { objective: String },
    ModelUnavailableTitle,
    ModelUnavailableMessage { model: String },
    ModelUnavailableChange,
    AgentErrorCompactionFailed,
    NoteLabel,
}

impl ClientMessage {
    /// The i18n key the TS passes to `t()`.
    pub fn key(&self) -> &'static str {
        match self {
            Self::TasksTimingRunning { .. } => "tasks.timingRunning",
            Self::TasksTimingDone { .. } => "tasks.timingDone",
            Self::ExportStarted => "commands.export.started",
            Self::ExportDone => "commands.export.done",
            Self::DeleteToast => "sidebar.deleteToast",
            Self::AttachmentOpenUnsupported { .. } => "composer.attachmentOpenUnsupported",
            Self::ArchiveToastUndo => "sidebar.archiveToastUndo",
            Self::ReopenToastLead => "sidebar.reopenToastLead",
            Self::CompleteToastLead => "sidebar.completeToastLead",
            Self::ArchiveToastMid => "sidebar.archiveToastMid",
            Self::ArchiveToastSettings => "sidebar.archiveToastSettings",
            Self::ArchiveToastTail => "sidebar.archiveToastTail",
            Self::AdminBatchDoneToast { .. } => "admin.batchDoneToast",
            Self::AdminBatchReopenedToast { .. } => "admin.batchReopenedToast",
            Self::AdminBatchFailedSuffix { .. } => "admin.batchFailedSuffix",
            Self::AdminUndo => "admin.undo",
            Self::ModelSwitchCompactAborted => "model.switchCompactAborted",
            Self::AccountSwitchBusy => "account.switchBusyMessage",
            Self::GoalStartTitle => "workspace.goalStartTitle",
            Self::GoalStartConfirm { .. } => "workspace.goalStartConfirm",
            Self::ModelUnavailableTitle => "warnings.modelUnavailable.title",
            Self::ModelUnavailableMessage { .. } => "warnings.modelUnavailable.message",
            Self::ModelUnavailableChange => "warnings.modelUnavailable.change",
            Self::AgentErrorCompactionFailed => "warnings.agentError.compactionFailed",
            Self::NoteLabel => "warnings.noteLabel",
        }
    }
}

/// `actionToastOptions`'s title text.
pub fn action_toast_title(input: &AppActionToastInput) -> Option<ClientMessage> {
    match input {
        AppActionToastInput::Archive { .. } => None,
        AppActionToastInput::AdminBatch { plan } => Some(if plan.direction == SessionAdminBatchDirection::Archive {
            ClientMessage::AdminBatchDoneToast { n: plan.succeeded }
        } else {
            ClientMessage::AdminBatchReopenedToast { n: plan.succeeded }
        }),
        AppActionToastInput::Delete => Some(ClientMessage::DeleteToast),
        AppActionToastInput::AttachmentOpen { name } => {
            Some(ClientMessage::AttachmentOpenUnsupported { name: name.clone() })
        }
        AppActionToastInput::Export { state } => Some(if state == "running" {
            ClientMessage::ExportStarted
        } else {
            ClientMessage::ExportDone
        }),
    }
}

/// `actionToastOptions`'s duration: 60s while exporting, 4s when done, 4s for
/// the attachment hint, otherwise the toast default.
pub fn action_toast_duration(input: &AppActionToastInput) -> Option<u64> {
    match input {
        AppActionToastInput::Export { state } if state == "running" => Some(60_000),
        AppActionToastInput::Export { .. } => Some(4_000),
        AppActionToastInput::AttachmentOpen { .. } => Some(4_000),
        _ => None,
    }
}

/// `archiveToastBody`'s layout choice: sidebar tabs, mobile, else the full bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveToastLayout {
    SidebarTabs { reopen: bool },
    Mobile,
    Bar,
}

pub fn archive_toast_layout(sidebar_tabs: bool, narrow_viewport: bool, reopen: bool) -> ArchiveToastLayout {
    if sidebar_tabs {
        return ArchiveToastLayout::SidebarTabs { reopen };
    }
    if narrow_viewport {
        return ArchiveToastLayout::Mobile;
    }
    ArchiveToastLayout::Bar
}

/// `onMainNotice`'s routing after the warning is recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MainNoticeRoute {
    ModelUnavailable,
    MembershipRevoked,
    CompactionCancelled,
    Ignore,
    PushModelTurnError,
    PushWarning { compaction_failure: bool },
    PushNote,
}

pub fn route_main_notice(
    code: Option<&str>,
    level: &str,
    is_local_managed: bool,
    provider_error_code: Option<&str>,
    failed_compaction_settled: bool,
    failed_compaction_error_due: bool,
    is_active_session: bool,
    is_model_turn_error: bool,
) -> MainNoticeRoute {
    if code == Some("model.not_configured") {
        return MainNoticeRoute::ModelUnavailable;
    }
    if level == "error" && is_local_managed && is_business_membership_revoked_code(provider_error_code) {
        return MainNoticeRoute::MembershipRevoked;
    }
    if code == Some("compaction.cancelled") {
        if failed_compaction_settled {
            return MainNoticeRoute::CompactionCancelled;
        }
        return MainNoticeRoute::Ignore;
    }
    if level == "error" {
        if !failed_compaction_error_due && is_model_turn_error {
            return MainNoticeRoute::PushModelTurnError;
        }
        if is_active_session {
            return MainNoticeRoute::Ignore;
        }
        return MainNoticeRoute::PushWarning { compaction_failure: failed_compaction_error_due };
    }
    MainNoticeRoute::PushNote
}

/// `shouldNotifyCompletion` delegates to the notification composable; this is
/// the input it reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompletionNotifyInput {
    pub status: String,
    pub has_pending_approval: bool,
    pub has_pending_question: bool,
    pub continuation: Option<String>,
}

/// `onMainTurnEnd`'s unread decision.
pub fn should_mark_unread(is_active: bool, status: &str, goal_active: bool, window_hidden: bool) -> bool {
    if status != "idle" || goal_active {
        return false;
    }
    if is_active {
        window_hidden
    } else {
        true
    }
}

/// `setOnboarded`'s injected onboarding query.
pub fn read_injected_onboarded(search: Option<&str>) -> bool {
    let Some(search) = search else {
        return false;
    };
    search
        .trim_start_matches('?')
        .split('&')
        .any(|pair| pair == "kimi_onboarded=1")
}

/// `recoverConnection`: only an unhealthy connection reconnects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionHealth {
    pub open: bool,
    pub stale: bool,
}

pub fn connection_needs_recovery(health: ConnectionHealth) -> bool {
    !health.open || health.stale
}

pub fn connection_recovery_status(health: ConnectionHealth) -> &'static str {
    if health.stale {
        "stale"
    } else {
        "closed"
    }
}

/// `mapSendAuthFailure`'s generation guard: only the newest mapping is kept.
pub fn send_failure_generation_kept(generation: u64, current: u64) -> bool {
    generation == current
}

/// `applyMainAgentState`: the unavailable-model entry clears when a real model
/// arrives.
pub fn clears_unavailable_model(model: Option<&str>, had_unavailable: bool) -> bool {
    matches!(model, Some(model) if !model.is_empty()) && had_unavailable
}

/// `applyMainAgentState`'s model write guard: skip while a model write pends.
pub fn should_write_session_model(pending_model: Option<u64>) -> bool {
    pending_model.is_none()
}

/// `applyMainAgentState`'s thinking branch: a daemon level folds only when no
/// pending write exists; otherwise an absent daemon level clears the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinkingFold {
    Fold,
    Clear,
    Keep,
}

pub fn thinking_fold(daemon_level: Option<&str>, has_pending: bool) -> ThinkingFold {
    if daemon_level.is_some() {
        if has_pending {
            ThinkingFold::Keep
        } else {
            ThinkingFold::Fold
        }
    } else if has_pending {
        ThinkingFold::Keep
    } else {
        ThinkingFold::Clear
    }
}

/// `applyMainAgentUsage`: null context limit becomes 0.
pub fn applied_usage(context_tokens: f64, context_limit: Option<f64>) -> (f64, f64) {
    (context_tokens, context_limit.unwrap_or(0.0))
}

/// `persistSessionProfile`'s token capture: a token is kept only when the
/// patch touches that field and a pending write exists.
pub fn captured_token(patch_touches_field: bool, pending: Option<u64>) -> Option<u64> {
    if patch_touches_field {
        pending
    } else {
        None
    }
}

/// `persistSessionProfile`'s permission token: only when the explicit mode
/// already equals the patched one.
pub fn captured_permission_token(
    patch_touches_field: bool,
    explicit_mode: Option<&str>,
    patch_mode: Option<&str>,
    explicit_seq: Option<u64>,
) -> Option<u64> {
    if patch_touches_field && explicit_mode == patch_mode {
        explicit_seq
    } else {
        None
    }
}

/// `persistSessionProfile`'s chain guard: a teardown reset rejects the write
/// even if the previous write succeeded.
pub fn profile_write_allowed(teardown_gen: u64, current_gen: u64) -> bool {
    teardown_gen == current_gen
}

/// `writeSessionProfile`'s resync decision.
pub fn should_resync_after_profile_write(ok: bool, preserve_draft_thinking: bool) -> bool {
    !ok || !preserve_draft_thinking
}

/// `saveModelSelection`: skip when the current config already matches.
pub fn should_update_model_selection(
    current_default_model: Option<&str>,
    model_id: &str,
    current_thinking: Option<&Value>,
    next_thinking: Option<&Value>,
) -> bool {
    if current_default_model != Some(model_id) {
        return true;
    }
    let Some(next_thinking) = next_thinking else {
        return false;
    };
    let enabled = next_thinking.get("enabled").and_then(Value::as_bool);
    let effort = next_thinking.get("effort").and_then(Value::as_str);
    let current_enabled = current_thinking.and_then(|value| value.get("enabled")).and_then(Value::as_bool);
    let current_effort = current_thinking.and_then(|value| value.get("effort")).and_then(Value::as_str);
    !(current_enabled == enabled && current_effort == effort)
}

/// `effortModelIdForSession`: the matched catalog entry id, else the raw id.
pub fn effort_model_id(raw_model: Option<&str>, catalog: &[(String, String)]) -> Option<String> {
    let raw_model = raw_model.filter(|model| !model.is_empty())?;
    if let Some((id, _)) = catalog.iter().find(|(id, _)| id == raw_model) {
        return Some(id.clone());
    }
    if let Some((id, _)) = catalog.iter().find(|(_, model)| model == raw_model) {
        return Some(id.clone());
    }
    Some(raw_model.to_string())
}

/// `setThinking`'s stale guard: a newer select, another session, another model
/// or a changed draft level invalidates the pending confirm.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffortSelectGuard {
    pub generation: u64,
    pub trigger_sid: Option<String>,
    pub trigger_model_id: Option<String>,
    pub from_thinking: Option<String>,
}

pub fn effort_select_is_stale(
    guard: &EffortSelectGuard,
    current_generation: u64,
    active_session_id: Option<&str>,
    current_model_id: Option<&str>,
    current_thinking: Option<&str>,
) -> bool {
    guard.generation != current_generation
        || guard.trigger_sid.as_deref() != active_session_id
        || guard.trigger_model_id.as_deref() != current_model_id
        || guard.from_thinking.as_deref() != current_thinking
}

/// `ensureChatReady`'s in-flight dedupe per session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnsureChatReadyFlight {
    pub sid: Option<String>,
    pub generation: u64,
}

impl EnsureChatReadyFlight {
    /// Returns the generation to run, or None to reuse the in-flight one.
    pub fn begin(&mut self, sid: Option<&str>) -> Option<u64> {
        if self.sid.as_deref() == sid && self.generation > 0 {
            return None;
        }
        self.generation += 1;
        self.sid = sid.map(str::to_string);
        Some(self.generation)
    }

    pub fn finish(&mut self, generation: u64) {
        if self.generation == generation {
            self.sid = None;
        }
    }
}

/// `runEnsureChatReady`'s verdict sequence: the early exit covers ok/upgrade,
/// a retry or failed dependency load yields ok, and only configure-model
/// retries after the membership probe and OAuth refresh.
pub fn early_gate_verdict(waited_for_workspace_switch: bool, chat_model_present: bool, verdict: ChatGateVerdict) -> Option<ChatGateVerdict> {
    if !waited_for_workspace_switch && chat_model_present && (verdict == ChatGateVerdict::Ok || verdict == ChatGateVerdict::Upgrade) {
        Some(verdict)
    } else {
        None
    }
}

pub fn gate_after_loads(auth_result: &str, catalog_ok: bool, config_failed: bool) -> Option<EnsureChatReadyResult> {
    if auth_result == "retry" || !catalog_ok || config_failed {
        return Some(EnsureChatReadyResult::Verdict(ChatGateVerdict::Ok));
    }
    if auth_result == "server-auth-required" {
        return Some(EnsureChatReadyResult::ServerAuthRequired);
    }
    None
}

pub fn gate_needs_membership_probe(verdict: ChatGateVerdict) -> bool {
    verdict == ChatGateVerdict::Upgrade || verdict == ChatGateVerdict::ConfigureModel
}

/// `ensureSideChatReady` records a failing verdict for the send-failure banner.
pub fn records_send_failure(verdict: EnsureChatReadyResult) -> Option<ChatGateVerdict> {
    match verdict {
        EnsureChatReadyResult::Verdict(ChatGateVerdict::Ok) | EnsureChatReadyResult::ServerAuthRequired => None,
        EnsureChatReadyResult::Verdict(other) => Some(other),
    }
}

/// `activeSessionTitleForTab`: live session title, then the done list, else ''.
pub fn active_session_title_for_tab(active_title: Option<&str>, done_title: Option<&str>) -> String {
    active_title.or(done_title).unwrap_or("").to_string()
}

/// `doneSessionsAll`: the archived row prefers the live session's newer fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DoneSessionRow {
    pub live_updated_at: Option<String>,
    pub updated_at: String,
    pub live_busy: Option<bool>,
    pub busy: bool,
    pub live_pending_interaction: Option<String>,
    pub pending_interaction: String,
    pub live_last_turn_reason: Option<String>,
    pub last_turn_reason: String,
}

pub fn done_session_row(row: &DoneSessionRow) -> (String, bool, String, String) {
    let updated_at = match row.live_updated_at.as_deref() {
        Some(live) if parse_iso_ms(live).unwrap_or(i64::MIN) > parse_iso_ms(&row.updated_at).unwrap_or(i64::MIN) => live.to_string(),
        _ => row.updated_at.clone(),
    };
    (
        updated_at,
        row.live_busy.unwrap_or(row.busy),
        row.live_pending_interaction.clone().unwrap_or_else(|| row.pending_interaction.clone()),
        row.live_last_turn_reason.clone().unwrap_or_else(|| row.last_turn_reason.clone()),
    )
}

/// `recentSessionsForWorkspace`'s call: the limit defaults to 6.
pub fn recent_sessions_limit(limit: Option<usize>) -> usize {
    limit.unwrap_or(6)
}

/// `mainUndoTarget`: the last undoable opener, or the named turn's opener.
pub fn main_undo_target(turns: &[Value], turn_id: Option<&str>) -> Option<(String, String)> {
    let turn = match turn_id {
        None => turns.iter().rev().find(|turn| conversation_undoable_opener(turn).is_some()),
        Some(id) => turns.iter().find(|turn| value_str(turn, "turn_id") == Some(id)),
    }?;
    let opener = conversation_undoable_opener(turn)?;    let text = opener.get("text").and_then(Value::as_str).unwrap_or("").to_string();
    Some((value_str(turn, "turn_id").unwrap_or("").to_string(), text))
}

/// `turnPhasesOf`: a per-entry map, created on first use.
pub fn turn_phases_of<'a>(cache: &'a mut HashMap<String, HashMap<String, TurnPhase>>, entry: &str) -> &'a mut HashMap<String, TurnPhase> {
    cache.entry(entry.to_string()).or_default()
}

/// `observeMainCompaction`: only while the main agent compacts.
pub fn observe_main_compaction(compacting: bool) -> bool {
    compacting
}

/// `sessionViewsStore().isMainTurnActive` facade input.
pub fn is_main_turn_active(store_active: bool, session_flag: bool) -> bool {
    store_active || session_flag
}

/// `settings` / `onboarded` persistence: injected-onboarding wins over stored.
pub fn onboarded_value(injected: bool, stored: bool) -> bool {
    injected || stored
}

/// `followUiPreferences` refresh: re-read on every preference change.
pub fn refreshed_onboarded(injected: bool, stored_onboarding_completed: bool) -> bool {
    injected || stored_onboarding_completed
}

/// `applySessionDeletedLocally` for a conversation failure: a 40401 session is
/// dropped from the list instead of failing both pools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailConversationAction {
    ApplyDeletedLocally,
    FailBothPools,
}

pub fn fail_conversation_action(code: i64) -> FailConversationAction {
    if is_session_not_found(code) {
        FailConversationAction::ApplyDeletedLocally
    } else {
        FailConversationAction::FailBothPools
    }
}

/// `onMainTurnEnded`: settle only a turn still tracked as running.
pub fn should_settle_on_turn_ended(phase: Option<TurnPhase>) -> bool {
    phase == Some(TurnPhase::Running)
}

/// `onMainPage`'s tail: after the loop, prune while a turn is running or a
/// prompt is in flight; otherwise drop the optimistic messages and resume.
pub fn on_main_page_tail_action(initial: bool, main_turn_running: bool, in_flight: bool, steer_in_flight: bool) -> &'static str {
    if initial || main_turn_running || in_flight || steer_in_flight {
        "prune"
    } else {
        "clear-and-resume"
    }
}

/// `settleMainTurnEnd`'s onMainTurnEnd status.
pub fn turn_end_status(turn_result: &str) -> &'static str {
    if turn_result == "completed" {
        "idle"
    } else {
        "aborted"
    }
}

/// `selectModel`'s readiness guard: a superseded select returns false.
pub fn select_model_superseded(current_generation: u64, generation: u64, current_sid: Option<&str>, trigger_sid: Option<&str>) -> bool {
    current_generation != generation || current_sid != trigger_sid
}

/// `activeWorkspaceTrust`: `undefined` when the workspace has no recorded trust.
pub fn active_workspace_trust(trust_by_workspace: &HashMap<String, bool>, active_id: Option<&str>) -> Option<bool> {
    let id = active_id?;
    trust_by_workspace.get(id).copied()
}

/// `activeWorkspaceTrustLoading`.
pub fn active_workspace_trust_loading(loading_by_workspace: &HashMap<String, bool>, active_id: Option<&str>) -> bool {
    let Some(id) = active_id else {
        return false;
    };
    loading_by_workspace.get(id).copied() == Some(true)
}

/// `permission` / `status.permission` facade.
pub fn permission_of_active(explicit: Option<String>, daemon_default: Option<String>) -> Option<String> {
    explicit.or(daemon_default)
}

/// `FLAT_SESSIONS_PAGE_SIZE` used by sidebar flat and done lists.
pub const FLAT_SESSIONS_PAGE_SIZE: usize = 50;

/// Hooks invoked by `forgetSession` to mirror every Pinia/pool teardown.
#[derive(Default)]
pub struct ForgetSessionHooks<'a> {
    pub clear_external_owner_epoch: Option<&'a mut dyn FnMut(&str)>,
    pub forget_read_scope: Option<&'a mut dyn FnMut(&str)>,
    pub clear_composer_attachments: Option<&'a mut dyn FnMut(&str)>,
    pub forget_connection: Option<&'a mut dyn FnMut(&str)>,
    pub forget_aux_conversations: Option<&'a mut dyn FnMut(&str)>,
    pub forget_main_conversations: Option<&'a mut dyn FnMut(&str)>,
    pub forget_main_projector: Option<&'a mut dyn FnMut(&str)>,
    pub clear_side_chat: Option<&'a mut dyn FnMut(&str)>,
    pub remove_session: Option<&'a mut dyn FnMut(&str)>,
    pub dispose_runtime: Option<&'a mut dyn FnMut(&str)>,
    pub reset_approvals: Option<&'a mut dyn FnMut(&str)>,
    pub reset_tasks: Option<&'a mut dyn FnMut(&str)>,
    pub forget_agent_states: Option<&'a mut dyn FnMut(&str)>,
    pub reset_goal_store: Option<&'a mut dyn FnMut(&str)>,
    pub forget_goal_queue: Option<&'a mut dyn FnMut(&str)>,
    pub clear_git_status: Option<&'a mut dyn FnMut(&str)>,
    pub clear_file_tree: Option<&'a mut dyn FnMut(&str)>,
    pub discard_session_info: Option<&'a mut dyn FnMut(&str)>,
    pub clear_optimistic_messages: Option<&'a mut dyn FnMut(&str)>,
    pub forget_interaction_notifications: Option<&'a mut dyn FnMut(&str)>,
    pub forget_main_turn_state: Option<&'a mut dyn FnMut(&str)>,
    pub forget_local_turn_state: Option<&'a mut dyn FnMut(&str)>,
    pub forget_warnings: Option<&'a mut dyn FnMut(&str)>,
    pub clear_queued: Option<&'a mut dyn FnMut(&str)>,
    pub clear_in_flight: Option<&'a mut dyn FnMut(&str)>,
    pub clear_permissions: Option<&'a mut dyn FnMut(&str)>,
    pub save_plan_mode: Option<&'a mut dyn FnMut()>,
    pub save_swarm_mode: Option<&'a mut dyn FnMut()>,
    pub save_tower_mode: Option<&'a mut dyn FnMut()>,
    pub save_goal_mode: Option<&'a mut dyn FnMut()>,
    pub unpin_session: Option<&'a mut dyn FnMut(&str)>,
    pub clear_unread: Option<&'a mut dyn FnMut(&str)>,
}

/// `forgetSession(sessionId)`: removes per-session maps, pauses, and delegates
/// store/pool teardown in the exact TS order.
pub fn forget_session(
    session_id: &str,
    paused_external_sync: &mut HashSet<String>,
    goal_by_session: &mut HashMap<String, Value>,
    goal_version_by_session: &mut HashMap<String, u64>,
    status_settled_by_session: &mut HashMap<String, bool>,
    plan_mode_by_session: &mut HashMap<String, bool>,
    plan_armed_by_session: &mut HashMap<String, bool>,
    pending_plan_by_session: &mut HashMap<String, Value>,
    swarm_mode_by_session: &mut HashMap<String, bool>,
    pending_swarm_by_session: &mut HashMap<String, Value>,
    tower_mode_by_session: &mut HashMap<String, bool>,
    pending_tower_by_session: &mut HashMap<String, Value>,
    goal_mode_by_session: &mut HashMap<String, bool>,
    thinking_by_session: &mut HashMap<String, String>,
    pending_thinking_by_session: &mut HashMap<String, Value>,
    hooks: &mut ForgetSessionHooks<'_>,
) {
    paused_external_sync.remove(session_id);
    if let Some(f) = hooks.clear_external_owner_epoch.as_mut() { f(session_id); }
    if let Some(f) = hooks.forget_read_scope.as_mut() { f(session_id); }
    if let Some(f) = hooks.clear_composer_attachments.as_mut() { f(session_id); }
    if let Some(f) = hooks.forget_connection.as_mut() { f(session_id); }
    if let Some(f) = hooks.forget_aux_conversations.as_mut() { f(session_id); }
    if let Some(f) = hooks.forget_main_conversations.as_mut() { f(session_id); }
    if let Some(f) = hooks.forget_main_projector.as_mut() { f(session_id); }
    if let Some(f) = hooks.clear_side_chat.as_mut() { f(session_id); }
    if let Some(f) = hooks.remove_session.as_mut() { f(session_id); }
    if let Some(f) = hooks.dispose_runtime.as_mut() { f(session_id); }
    if let Some(f) = hooks.reset_approvals.as_mut() { f(session_id); }
    if let Some(f) = hooks.reset_tasks.as_mut() { f(session_id); }
    if let Some(f) = hooks.forget_agent_states.as_mut() { f(session_id); }
    goal_by_session.remove(session_id);
    goal_version_by_session.remove(session_id);
    if let Some(f) = hooks.reset_goal_store.as_mut() { f(session_id); }
    if let Some(f) = hooks.forget_goal_queue.as_mut() { f(session_id); }
    if let Some(f) = hooks.clear_git_status.as_mut() { f(session_id); }
    if let Some(f) = hooks.clear_file_tree.as_mut() { f(session_id); }
    if let Some(f) = hooks.discard_session_info.as_mut() { f(session_id); }
    if let Some(f) = hooks.clear_optimistic_messages.as_mut() { f(session_id); }
    status_settled_by_session.remove(session_id);
    if let Some(f) = hooks.forget_interaction_notifications.as_mut() { f(session_id); }
    if let Some(f) = hooks.forget_main_turn_state.as_mut() { f(session_id); }
    if let Some(f) = hooks.forget_local_turn_state.as_mut() { f(session_id); }
    if let Some(f) = hooks.forget_warnings.as_mut() { f(session_id); }
    if let Some(f) = hooks.clear_queued.as_mut() { f(session_id); }
    if let Some(f) = hooks.clear_in_flight.as_mut() { f(session_id); }
    plan_mode_by_session.remove(session_id);
    plan_armed_by_session.remove(session_id);
    pending_plan_by_session.remove(session_id);
    swarm_mode_by_session.remove(session_id);
    pending_swarm_by_session.remove(session_id);
    tower_mode_by_session.remove(session_id);
    pending_tower_by_session.remove(session_id);
    goal_mode_by_session.remove(session_id);
    thinking_by_session.remove(session_id);
    pending_thinking_by_session.remove(session_id);
    if let Some(f) = hooks.clear_permissions.as_mut() { f(session_id); }
    if let Some(f) = hooks.save_plan_mode.as_mut() { f(); }
    if let Some(f) = hooks.save_swarm_mode.as_mut() { f(); }
    if let Some(f) = hooks.save_tower_mode.as_mut() { f(); }
    if let Some(f) = hooks.save_goal_mode.as_mut() { f(); }
    if let Some(f) = hooks.unpin_session.as_mut() { f(session_id); }
    if let Some(f) = hooks.clear_unread.as_mut() { f(session_id); }
}

/// External-sync pause tracker mirroring `pausedExternalSyncSessions`.
#[derive(Clone, Debug, Default)]
pub struct ExternalSyncTracker {
    pub paused_sessions: HashSet<String>,
}

impl ExternalSyncTracker {
    /// `subscribeMainConversation(sessionId)`.
    pub fn subscribe_main_conversation(
        &self,
        session_id: &str,
        has_main_conversation: bool,
        subscribe: &mut dyn FnMut(&str, &str),
    ) {
        if self.paused_sessions.contains(session_id) || !has_main_conversation {
            return;
        }
        subscribe(session_id, "main");
    }

    /// `pauseExternalSync(sessionId)`.
    pub fn pause_external_sync(
        &mut self,
        session_id: &str,
        has_main_conversation: bool,
        unsubscribe: &mut dyn FnMut(&str, &[&str]),
    ) {
        self.paused_sessions.insert(session_id.to_string());
        if !has_main_conversation {
            return;
        }
        unsubscribe(session_id, &["main"]);
    }

    /// `resumeExternalSync(sessionId)`.
    pub fn resume_external_sync(
        &mut self,
        session_id: &str,
        has_main_conversation: bool,
        subscribe: &mut dyn FnMut(&str, &str),
    ) {
        if !self.paused_sessions.remove(session_id) {
            return;
        }
        self.subscribe_main_conversation(session_id, has_main_conversation, subscribe);
    }

    /// `enforceExternalSyncPause(sessionId)`.
    pub fn enforce_external_sync_pause(
        &mut self,
        session_id: &str,
        has_main_conversation: bool,
        unsubscribe: &mut dyn FnMut(&str, &[&str]),
    ) {
        if self.paused_sessions.contains(session_id) {
            self.pause_external_sync(session_id, has_main_conversation, unsubscribe);
        }
    }
}

/// `pruneEchoedPrompts(sid)`: sync held worktree first-prompt then prune echoed optimistic prompts.
pub fn prune_echoed_prompts(
    session_id: &str,
    has_held_first_prompt: bool,
    sync_worktree_hold: &mut dyn FnMut(&str),
    prune_echoed_optimistic: &mut dyn FnMut(&str),
) {
    if has_held_first_prompt {
        sync_worktree_hold(session_id);
    }
    prune_echoed_optimistic(session_id);
}

/// `clearDangerousBypassAuth()`.
pub fn clear_dangerous_bypass_auth(dangerous_bypass_auth: &mut bool) {
    *dangerous_bypass_auth = false;
}

/// `mentionCandidatesFrom(sessions)`.
pub fn mention_candidates_from(
    sessions: &[MentionSessionRow],
    active_session_id: Option<&str>,
    active_workspace_id: Option<&str>,
    workspace_name: &dyn Fn(&str) -> Option<String>,
    format_time_fn: &dyn Fn(&str) -> String,
) -> Vec<SessionMentionCandidate> {
    session_mention_candidates(
        sessions,
        active_session_id,
        active_workspace_id,
        workspace_name,
        format_time_fn,
    )
}

/// `sessionLinkTitle(sessionId)`.
pub fn session_link_title(sessions: &[MentionSessionRow], session_id: &str) -> Option<String> {
    sessions
        .iter()
        .find(|candidate| candidate.id == session_id)
        .map(session_mention_title)
}

/// `loadSessionLinkTitle(sessionId)`.
pub fn load_session_link_title(
    session_id: &str,
    fetch_session: &dyn Fn(&str) -> Result<MentionSessionRow, String>,
) -> Option<String> {
    fetch_session(session_id).ok().map(|row| session_mention_title(&row))
}

/// `searchSessionMentions(query, options)`.
pub fn search_session_mentions(
    available: bool,
    query: &str,
    aborted: bool,
    fetch_page: &dyn Fn(&str, usize) -> Result<Vec<MentionSessionRow>, String>,
    active_session_id: Option<&str>,
    active_workspace_id: Option<&str>,
    workspace_name: &dyn Fn(&str) -> Option<String>,
    format_time_fn: &dyn Fn(&str) -> String,
) -> Result<Vec<SessionMentionCandidate>, String> {
    if !available || aborted {
        return Ok(Vec::new());
    }
    let items = fetch_page(query, SESSION_MENTION_SEARCH_PAGE_SIZE)?;
    Ok(mention_candidates_from(
        &items,
        active_session_id,
        active_workspace_id,
        workspace_name,
        format_time_fn,
    ))
}

/// `workspaceIdForSession(s)`.
pub fn workspace_id_for_session(
    workspace_id: Option<&str>,
    cwd: &str,
    resolve: &dyn Fn(Option<&str>, &str) -> String,
) -> String {
    resolve(workspace_id, cwd)
}

/// `setWorkspaceSortMode(mode)`.
pub fn set_workspace_sort_mode(mode: &str, apply: &mut dyn FnMut(&str)) {
    apply(mode);
}

/// `reorderWorkspaces(ids)`.
pub fn reorder_workspaces(ids: &[String], apply: &mut dyn FnMut(&[String])) {
    apply(ids);
}

/// `deleteWorkspace(id)`: unpins before and after the remote deletion (matching `finally`).
pub fn delete_workspace(
    id: &str,
    unpin: &mut dyn FnMut(&str),
    remove: &mut dyn FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    unpin(id);
    let result = remove(id);
    unpin(id);
    result
}

/// `ensureSidebarFlatSessions()`.
pub fn ensure_sidebar_flat_sessions(
    visible_count: usize,
    ensure: &mut dyn FnMut(usize),
) {
    ensure(visible_count);
}

/// `loadMoreSidebarFlatSessions()`.
pub fn load_more_sidebar_flat_sessions(
    render_count: usize,
    visible_count: &mut usize,
    loaded_len: usize,
    has_more: bool,
    load_more: &mut dyn FnMut(usize),
) {
    *visible_count = render_count + FLAT_SESSIONS_PAGE_SIZE;
    if *visible_count > loaded_len && has_more {
        load_more(*visible_count);
    }
}

/// `loadMoreDoneSessions()`.
pub fn load_more_done_sessions(
    visible_count: &mut usize,
    loaded_len: usize,
    has_more: bool,
    load_more: &mut dyn FnMut(),
) {
    *visible_count += FLAT_SESSIONS_PAGE_SIZE;
    if *visible_count > loaded_len && has_more {
        load_more();
    }
}

/// `activeSessionArchived`.
pub fn active_session_archived(active_id: Option<&str>, sessions: &[MentionSessionRow]) -> bool {
    let Some(id) = active_id.filter(|id| !id.is_empty()) else {
        return false;
    };
    sessions.iter().any(|s| s.id == id && s.archived)
}

/// `sendTowerPrompt(text, editText?)`.
pub fn send_tower_prompt(
    text: &str,
    edit_text: Option<&str>,
    dispatch: &mut dyn FnMut(&str, Option<&str>) -> Result<(), String>,
) -> Result<(), String> {
    dispatch(text, edit_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(id: &str, ordinal: f64, kind: &str, status: &str, items: Vec<Value>) -> Value {
        serde_json::json!({
            "turn_id": id,
            "ordinal": ordinal,
            "kind": kind,
            "status": status,
            "items": items,
        })
    }

    fn session(id: &str, title: &str) -> Session {
        Session {
            id: id.to_string(),
            title: title.to_string(),
            busy: false,
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn pending_mode_tokens_ack_and_fold() {
        let mut state = SessionModeState::default();
        let mut seq = ModeWriteSeq::default();
        let token = seq.mark_thinking_pending(&mut state, "s1");
        assert_eq!(token, 1);
        fold_daemon_thinking_level(&mut state, "s1", "high");
        assert!(state.thinkingBySession.is_empty());
        assert!(ack_thinking_pending(&mut state, "s1", Some(token)));
        assert!(!ack_thinking_pending(&mut state, "s1", Some(token)));
        assert!(!ack_thinking_pending(&mut state, "s1", None));
        fold_daemon_thinking_level(&mut state, "s1", "high");
        assert_eq!(state.thinkingBySession["s1"], "high");

        let plan = seq.mark_plan_pending(&mut state, "s1");
        fold_daemon_plan_mode(&mut state, "s1", true);
        assert!(state.planModeBySession.is_empty());
        assert!(ack_plan_pending(&mut state, "s1", Some(plan)));
        fold_daemon_plan_mode(&mut state, "s1", true);
        assert_eq!(state.planModeBySession["s1"], true);

        let swarm = seq.mark_swarm_pending(&mut state, "s1");
        let tower = seq.mark_tower_pending(&mut state, "s1");
        assert!(ack_swarm_pending(&mut state, "s1", Some(swarm)));
        assert!(ack_tower_pending(&mut state, "s1", Some(tower)));
    }

    #[core::prelude::v1::test]
    fn status_settles_once() {
        let mut state = SessionModeState::default();
        assert!(mark_session_status_settled(&mut state, "s1"));
        assert!(!mark_session_status_settled(&mut state, "s1"));
        assert_eq!(state.sessionStatusSettledBySession["s1"], true);
    }

    #[core::prelude::v1::test]
    fn parses_model_switch_rules_and_matches() {
        let raw = serde_json::json!({
            "enable": true,
            "rules": [
                { "from": "kimi-old", "to": ["kimi-new", "kimi-next"], "session_type": "all",
                  "hint": { "en": "hint-en", "zh": "hint-zh" } },
                { "from": ["a"], "to": "b", "session_type": "new", "warning": { "en": "warn" } },
                { "from": "x", "to": "y", "session_type": "sometimes" },
                { "from": [], "to": "b", "session_type": "old" },
            ],
        });
        let config = parse_model_switch_confirm_config(Some(&raw));
        assert!(config.enable);
        assert_eq!(config.rules.len(), 2);
        let rule = match_model_switch_rule(Some(&config), "kimi-old", "kimi-next", "old").unwrap();
        assert_eq!(resolve_model_switch_hint(Some(&rule), "zh").as_deref(), Some("hint-zh"));
        assert_eq!(resolve_model_switch_hint(Some(&rule), "en").as_deref(), Some("hint-en"));
        assert_eq!(resolve_model_switch_hint(Some(&rule), "fr").as_deref(), Some("hint-en"));
        assert!(match_model_switch_rule(Some(&config), "a", "b", "old").is_none());
        let new_rule = match_model_switch_rule(Some(&config), "a", "b", "new").unwrap();
        assert_eq!(resolve_model_switch_warning(Some(&new_rule), "zh").as_deref(), Some("warn"));
        assert!(match_model_switch_rule(None, "a", "b", "new").is_none());
        let disabled = ModelSwitchConfirmConfig { enable: false, rules: config.rules.clone() };
        assert!(match_model_switch_rule(Some(&disabled), "a", "b", "new").is_none());

        assert!(parse_model_switch_localized_string(None).unwrap().is_none());
        assert!(parse_model_switch_localized_string(Some(&serde_json::json!("x"))).is_err());
        assert!(parse_model_switch_localized_string(Some(&serde_json::json!({ "en": 1 }))).is_err());
    }

    #[core::prelude::v1::test]
    fn resolves_upstream_models_and_locale() {
        let models = serde_json::json!({ "alias": { "model": "upstream-1" }, "bad": { "model": 2 }, "empty": {} });
        assert_eq!(upstream_model_id_from_config_models(Some(&models), "alias").as_deref(), Some("upstream-1"));
        assert_eq!(upstream_model_id_from_config_models(Some(&models), "bad"), None);
        assert_eq!(upstream_model_id_from_config_models(Some(&models), "empty"), None);
        assert_eq!(upstream_model_id_from_config_models(Some(&models), "missing"), None);
        assert_eq!(upstream_model_id_from_config_models(None, "alias"), None);

        assert_eq!(detect_locale(Some("zh"), Some("en-US")), "zh");
        assert_eq!(detect_locale(Some("fr"), Some("zh-CN")), "zh");
        assert_eq!(detect_locale(None, Some("zh_TW")), "zh");
        assert_eq!(detect_locale(None, Some("zho")), "en");
        assert_eq!(detect_locale(None, Some("en-GB")), "en");
        assert_eq!(detect_locale(None, None), "en");
    }

    #[core::prelude::v1::test]
    fn model_select_generations_supersede() {
        let mut sequence = ModelSelectSequence::default();
        let first = sequence.begin(Some("s1"));
        assert!(!model_switch_superseded(&sequence.generation_by_session, Some("s1"), first, Some("s1")));
        let second = sequence.begin(Some("s1"));
        assert!(model_switch_superseded(&sequence.generation_by_session, Some("s1"), first, Some("s1")));
        assert!(!model_switch_superseded(&sequence.generation_by_session, Some("s1"), second, Some("s1")));
        assert!(model_switch_superseded(&sequence.generation_by_session, Some("s1"), second, Some("s2")));
        let draft = sequence.begin(None);
        assert!(!model_switch_superseded(&sequence.generation_by_session, None, draft, None));
        assert!(model_switch_superseded(&sequence.generation_by_session, None, draft, Some("s1")));
    }

    #[core::prelude::v1::test]
    fn finds_latest_compaction_and_settles() {
        let compaction = serde_json::json!({
            "type": "system", "kind": "compaction", "item_id": "c1", "trigger": "auto",
        });
        let failed = serde_json::json!({
            "type": "system", "kind": "compaction", "item_id": "c2", "trigger": "manual",
            "error": { "code": "x", "message": "boom" },
        });
        let turns = vec![
            turn("t1", 0.0, "agent", "ended", vec![compaction]),
            turn("t2", 1.0, "agent", "running", vec![failed]),
        ];
        let (key, item) = latest_compaction_of(&turns).unwrap();
        assert_eq!(key, "t2\u{0}c2");
        assert_eq!(item.trigger, "manual");
        assert_eq!(decide_main_compaction(Some(&(key.clone(), item.clone())), Some(&key), false), CompactionSettle::None);
        assert_eq!(decide_main_compaction(Some(&(key.clone(), item)), None, true), CompactionSettle::None);
        let (old_key, old_item) = latest_compaction_of(&turns[..1]).unwrap();
        assert_eq!(decide_main_compaction(Some(&(old_key, old_item)), None, false), CompactionSettle::Completed);
        let (failed_key, failed_item) = latest_compaction_of(&turns[1..]).unwrap();
        assert_eq!(decide_main_compaction(Some(&(failed_key, failed_item)), None, false), CompactionSettle::Cancelled);
        assert_eq!(decide_main_compaction(None, None, false), CompactionSettle::None);

        let effects = settle_compaction_effects("completed", Some("auto"), false);
        assert!(effects.note_settled);
        assert!(!effects.gate_owns_resume);
        assert!(effects.note_auto_compacted);
        assert!(effects.resume_after_compaction);
        let gated = settle_compaction_effects("completed", Some("manual"), true);
        assert!(gated.gate_owns_resume && gated.note_gate_settled);
        assert!(!gated.note_auto_compacted && !gated.resume_after_compaction);
    }

    #[core::prelude::v1::test]
    fn opens_turn_items_and_awaits_interactions() {
        let turn = serde_json::json!({
            "turn_id": "t1", "ordinal": 0.0, "kind": "agent", "status": "running",
            "items": [
                { "type": "user_message", "placement": "opener", "prompt_ids": ["p1"] },
                { "type": "tool_call", "stage": "awaiting_approval", "interaction_id": "i1" },
                { "type": "tool_call", "stage": "awaiting_approval" },
                { "type": "tool_call", "stage": "done", "interaction_id": "i2" },
            ],
        });
        assert_eq!(opener_prompt_id(&turn).as_deref(), Some("p1"));
        assert_eq!(awaited_interaction_ids(Some(&turn)), vec!["i1".to_string()]);
        assert!(awaited_interaction_ids(None).is_empty());
        let non_opener = serde_json::json!({ "items": [{ "type": "user_message", "placement": "follow_up", "prompt_ids": ["p1"] }] });
        assert_eq!(opener_prompt_id(&non_opener), None);
    }

    #[core::prelude::v1::test]
    fn finds_running_wait_for() {
        let running = vec![turn("t1", 0.0, "agent", "running", vec![
            serde_json::json!({ "type": "tool_call", "name": "WaitFor", "status": "running", "input": {}, "item_id": "old" }),
            serde_json::json!({ "type": "tool_call", "name": "WaitFor", "status": "running", "input": {}, "item_id": "new" }),
        ])];
        assert_eq!(main_wait_for_call_id(&running).as_deref(), Some("new"));
        assert!(main_wait_for_waiting(&running));
        let no_input = vec![turn("t1", 0.0, "agent", "running", vec![
            serde_json::json!({ "type": "tool_call", "name": "WaitFor", "status": "running", "item_id": "x" }),
        ])];
        assert_eq!(main_wait_for_call_id(&no_input), None);
        let ended = vec![turn("t1", 0.0, "agent", "ended", vec![
            serde_json::json!({ "type": "tool_call", "name": "WaitFor", "status": "running", "input": {}, "item_id": "x" }),
        ])];
        assert_eq!(main_wait_for_call_id(&ended), None);
        assert_eq!(main_wait_for_call_id(&[]), None);
    }

    #[core::prelude::v1::test]
    fn detects_latest_running_agent_turn() {
        let turns = vec![
            turn("t1", 0.0, "agent", "ended", vec![]),
            turn("t2", 1.0, "agent", "running", vec![]),
            turn("t3", 2.0, "user", "ended", vec![]),
        ];
        assert!(latest_main_agent_turn_running(&turns, true, false));
        assert!(!latest_main_agent_turn_running(&turns, false, false));
        assert!(!latest_main_agent_turn_running(&turns, true, true));
        let input = TurnRunningInput {
            agent_state_status: Some("running".to_string()),
            session_main_turn_active: false,
            latest_turn_running: false,
        };
        assert!(main_agent_running(&input));
        assert!(main_turn_running(&input));
        let fallback = TurnRunningInput {
            agent_state_status: None,
            session_main_turn_active: true,
            latest_turn_running: false,
        };
        assert!(main_agent_running(&fallback));
        let latest = TurnRunningInput {
            agent_state_status: Some("idle".to_string()),
            session_main_turn_active: false,
            latest_turn_running: true,
        };
        assert!(!main_agent_running(&latest));
        assert!(main_turn_running(&latest));
    }

    #[core::prelude::v1::test]
    fn reconciles_session_work_rows() {
        let mut run = SessionWorkBaselineRun::default();
        let session = SessionWorkRow {
            busy: true,
            main_turn_active: Some(true),
            pending_interaction: Some("approval".to_string()),
            last_turn_reason: Some("completed".to_string()),
            title: "live".to_string(),
            cwd: "/live".to_string(),
            ..Default::default()
        };
        let baseline = SessionWorkRow {
            busy: false,
            main_turn_active: Some(false),
            pending_interaction: Some("none".to_string()),
            last_turn_reason: Some("failed".to_string()),
            title: "base".to_string(),
            cwd: "/base".to_string(),
            ..Default::default()
        };
        let decision = apply_session_work_row(&session, &baseline, &run, "s1", 0, 0);
        // With no work event the baseline wins for every merged field, and the
        // row differs from the live session, so the decision is "changed".
        assert!(decision.changed);
        assert_eq!(decision.next.busy, baseline.busy);
        assert_eq!(decision.next.main_turn_active, baseline.main_turn_active);
        assert_eq!(decision.next.pending_interaction, baseline.pending_interaction);
        assert_eq!(decision.next.title, baseline.title);
        // The baseline pending interaction is set, so the merged value is authoritative.
        assert_eq!(decision.authoritative_pending.as_deref(), Some("none"));
        assert!(!decision.next.busy);
        assert_eq!(decision.next.title, "base");

        run.workEventSessions.insert("s1".to_string());
        let decision = apply_session_work_row(&session, &baseline, &run, "s1", 0, 0);
        assert!(decision.changed);
        assert!(decision.next.busy);
        // A work event updates work fields only: the title still needs a title
        // event, and the pending interaction stays the baseline's.
        assert_eq!(decision.next.title, "base");
        assert_eq!(decision.authoritative_pending.as_deref(), Some("none"));
        run.titleEventSessions.insert("s1".to_string());
        let decision = apply_session_work_row(&session, &baseline, &run, "s1", 0, 0);
        assert_eq!(decision.next.title, "live");

        run.pendingEventSourceBySession.insert("s1".to_string(), "interaction".to_string());
        let decision = apply_session_work_row(&session, &baseline, &run, "s1", 0, 2);
        assert_eq!(decision.next.pending_interaction.as_deref(), Some("question"));
        let decision = apply_session_work_row(&session, &baseline, &run, "s1", 0, 0);
        assert_eq!(decision.next.pending_interaction.as_deref(), Some("none"));

        let cleanup = pending_cleanup("none");
        assert!(cleanup.clear_approvals && cleanup.clear_questions);
        let cleanup = pending_cleanup("question");
        assert!(cleanup.clear_approvals && !cleanup.clear_questions);
        let cleanup = pending_cleanup("approval");
        assert!(!cleanup.clear_approvals && !cleanup.clear_questions);
    }

    #[core::prelude::v1::test]
    fn tracks_turn_phases_across_pages() {
        assert_eq!(page_frontier(&[], false), -1.0);
        assert_eq!(page_frontier(&[turn("a", 2.0, "agent", "ended", vec![]), turn("b", 5.0, "agent", "ended", vec![])], false), 5.0);
        assert_eq!(page_frontier(&[], true), f64::INFINITY);
        assert_eq!(turn_page_action(None, "running", 9.0, 5.0, false), TurnPageAction::KeepRunning);
        assert_eq!(turn_page_action(None, "ended", 9.0, 5.0, false), TurnPageAction::Settle);
        assert_eq!(turn_page_action(None, "ended", 1.0, 5.0, false), TurnPageAction::MarkSettled);
        assert_eq!(turn_page_action(None, "ended", 1.0, 5.0, true), TurnPageAction::Settle);
        assert_eq!(turn_page_action(Some(TurnPhase::Running), "ended", 1.0, 5.0, false), TurnPageAction::Settle);
        assert_eq!(turn_page_action(Some(TurnPhase::Settled), "ended", 9.0, 5.0, false), TurnPageAction::MarkSettled);
    }

    #[core::prelude::v1::test]
    fn builds_session_mention_candidates() {
        let sessions = vec![
            MentionSessionRow { id: "a".to_string(), title: "Alpha".to_string(), workspaceId: Some("w1".to_string()), updatedAt: "2026-01-01".to_string(), ..Default::default() },
            MentionSessionRow { id: "b".to_string(), title: "  ".to_string(), lastPrompt: Some("  fix   the\nbug ".to_string()), workspaceId: Some("w2".to_string()), updatedAt: "2026-01-03".to_string(), ..Default::default() },
            MentionSessionRow { id: "c".to_string(), title: "".to_string(), workspaceId: Some("w1".to_string()), updatedAt: "2026-01-02".to_string(), ..Default::default() },
            MentionSessionRow { id: "active".to_string(), title: "Active".to_string(), workspaceId: Some("w1".to_string()), updatedAt: "2026-01-04".to_string(), ..Default::default() },
            MentionSessionRow { id: "remote".to_string(), title: "Remote".to_string(), workspaceId: Some("w1".to_string()), hostId: Some("h1".to_string()), updatedAt: "2026-01-05".to_string(), ..Default::default() },
            MentionSessionRow { id: "archived".to_string(), title: "Archived".to_string(), workspaceId: Some("w1".to_string()), archived: true, updatedAt: "2026-01-06".to_string(), ..Default::default() },
            MentionSessionRow { id: "unassigned".to_string(), title: "Unassigned".to_string(), updatedAt: "2026-01-07".to_string(), ..Default::default() },
        ];
        let candidates = session_mention_candidates(
            &sessions,
            Some("active"),
            Some("w1"),
            &|id| (id == "w1").then(|| "Main".to_string()),
            &|iso| format!("at {iso}"),
        );
        let ids: Vec<&str> = candidates.iter().map(|candidate| candidate.id.as_str()).collect();
        // Active-workspace sessions first (newest first), then the rest.
        assert_eq!(ids, vec!["c", "a", "b"]);
        assert_eq!(candidates[2].title, "fix the bug");
        assert_eq!(candidates[2].workspaceName, None);
        assert_eq!(candidates[0].workspaceName.as_deref(), Some("Main"));
        assert_eq!(candidates[1].time, "at 2026-01-01");
        assert_eq!(session_mention_title(&MentionSessionRow { id: "z".to_string(), ..Default::default() }), "z");
    }

    #[core::prelude::v1::test]
    fn formats_relative_times() {
        let now = parse_iso_ms("2026-01-10T12:00:00Z").unwrap();
        assert_eq!(format_time(now, "2026-01-10T11:59:30Z", "just now"), "just now");
        assert_eq!(format_time(now, "2026-01-10T11:30:00Z", "just now"), "30m");
        assert_eq!(format_time(now, "2026-01-10T09:00:00Z", "just now"), "3h");
        assert_eq!(format_time(now, "2026-01-08T12:00:00Z", "just now"), "2d");
        assert_eq!(format_time(now, "2025-12-30T12:00:00Z", "just now"), "2w");
        assert_eq!(format_time(now, "2025-11-20T12:00:00Z", "just now"), "2mo");
        assert_eq!(format_time(now, "2024-06-01T00:00:00Z", "just now"), "2y");
        assert_eq!(format_time(now, "not-a-date", "just now"), "not-a-date");
        assert_eq!(parse_iso_ms("2026-01-10T12:00:00+08:00"), parse_iso_ms("2026-01-10T04:00:00Z"));
        assert_eq!(parse_iso_ms("2026-01-10 12:00:00"), parse_iso_ms("2026-01-10T12:00:00Z"));
        assert_eq!(parse_iso_ms("2026-01-10T12:00:00.500Z"), parse_iso_ms("2026-01-10T12:00:00Z").map(|ms| ms + 500));
        assert_eq!(parse_iso_ms("garbage"), None);
        assert_eq!(parse_iso_ms("2026-13-01T00:00:00Z"), None);
    }

    #[core::prelude::v1::test]
    fn projects_model_display_and_status() {
        assert_eq!(display_model_name("kimi/k2", Some("Kimi K2"), Some("k2")), "Kimi K2");
        assert_eq!(display_model_name("kimi/k2", None, Some("k2")), "k2");
        assert_eq!(display_model_name("kimi/k2", None, None), "k2");
        assert_eq!(display_model_name("plain", Some(""), None), "plain");
        assert!(active_session_model_unknown(Some(""), false));
        assert!(!active_session_model_unknown(Some(""), true));
        assert!(!active_session_model_unknown(Some("m"), false));
        assert!(!active_session_model_unknown(None, false));
        assert_eq!(status_raw_model(true, Some("m")), "—");
        assert_eq!(status_raw_model(false, Some("m")), "m");
        assert_eq!(status_raw_model(false, None), "—");
        assert!(is_managed_provider(Some(MANAGED_KIMI_CODE_PROVIDER_ID)));
        assert!(!is_managed_provider(Some("openai")));
        assert!(is_local_managed_session_parts(true, None, Some("m"), Some(MANAGED_KIMI_CODE_PROVIDER_ID)));
        assert!(!is_local_managed_session_parts(false, None, Some("m"), Some(MANAGED_KIMI_CODE_PROVIDER_ID)));
        assert!(!is_local_managed_session_parts(true, Some("h"), Some("m"), Some(MANAGED_KIMI_CODE_PROVIDER_ID)));
        assert!(!is_local_managed_session_parts(true, None, None, Some(MANAGED_KIMI_CODE_PROVIDER_ID)));
        assert!(first_prompt_is_managed(true, true, Some(MANAGED_KIMI_CODE_PROVIDER_ID)));
        assert!(!first_prompt_is_managed(true, false, Some(MANAGED_KIMI_CODE_PROVIDER_ID)));
    }

    #[core::prelude::v1::test]
    fn extracts_notice_provider_error_code() {
        assert_eq!(
            extract_notice_provider_error_code(Some(r#"{"details":{"providerErrorCode":"business_membership_revoked"}}"#)).as_deref(),
            Some("business_membership_revoked")
        );
        assert_eq!(extract_notice_provider_error_code(Some(r#"{"details":{"providerErrorCode":""}}"#)), None);
        assert_eq!(extract_notice_provider_error_code(Some(r#"{"details":{}}"#)), None);
        assert_eq!(extract_notice_provider_error_code(Some("not json")), None);
        assert_eq!(extract_notice_provider_error_code(Some("")), None);
        assert_eq!(extract_notice_provider_error_code(None), None);
        assert!(is_business_membership_revoked_code(Some("business_membership_revoked")));
        assert!(!is_business_membership_revoked_code(None));
    }

    #[core::prelude::v1::test]
    fn maps_task_states_and_timing() {
        assert_eq!(task_state("running"), "run");
        assert_eq!(task_state("completed"), "done");
        assert_eq!(task_state("cancelled"), "cancelled");
        assert_eq!(task_state("failed"), "fail");
        let (timing, duration) = running_timing(65_400.0);
        assert_eq!(timing, "1:05");
        assert_eq!(duration, 65_400.0);
        assert_eq!(running_timing(4_000.0).0, "0:04");
        let list = serde_json::json!(["first", "second"]);
        assert_eq!(subagent_prompt_for(Some(&list), Some(1)).as_deref(), Some("second"));
        assert_eq!(subagent_prompt_for(Some(&list), Some(5)), None);
        assert_eq!(subagent_prompt_for(Some(&list), None), None);
        assert_eq!(subagent_prompt_for(Some(&serde_json::json!("single")), None).as_deref(), Some("single"));
        assert_eq!(subagent_prompt_for(None, Some(0)), None);
        let tasks = vec![
            SessionTask { taskId: "t1".to_string(), kind: "subagent".to_string(), agentId: "a1".to_string(), description: "old work".to_string(), state: "completed".to_string(), ..Default::default() },
            SessionTask { taskId: "t2".to_string(), kind: "subagent".to_string(), agentId: "a1".to_string(), description: " current ".to_string(), state: "running".to_string(), ..Default::default() },
            SessionTask { taskId: "t3".to_string(), kind: "shell".to_string(), agentId: "a1".to_string(), description: "shell".to_string(), state: "running".to_string(), ..Default::default() },
        ];
        assert_eq!(subagent_display_name(&tasks, "a1"), "current");
        assert_eq!(subagent_display_name(&tasks, "missing"), "missing");
        let long = vec![SessionTask { kind: "subagent".to_string(), agentId: "a2".to_string(), description: "x".repeat(50), ..Default::default() }];
        let short = subagent_display_name(&long, "a2");
        assert_eq!(short.chars().count(), 40);
        assert!(short.ends_with('…'));
        let blank = vec![SessionTask { kind: "subagent".to_string(), agentId: "a3".to_string(), description: "   ".to_string(), ..Default::default() }];
        assert_eq!(subagent_display_name(&blank, "a3"), "a3");
        let message = AppMessage { metadata: serde_json::json!({ "kimiWeb.promptId": "p1" }), ..Default::default() };
        assert_eq!(prompt_id_of(&message).as_deref(), Some("p1"));
        assert_eq!(prompt_id_of(&AppMessage::default()), None);

        let session_tasks = vec![
            SessionTask {
                taskId: "t1".to_string(),
                kind: "subagent".to_string(),
                state: "running".to_string(),
                phase: "suspended".to_string(),
                detached: true,
                description: "Explore".to_string(),
                agentId: "a1".to_string(),
                startedAt: "2026-01-01T00:00:00Z".to_string(),
                stateReason: "waiting".to_string(),
                ..Default::default()
            },
            SessionTask {
                taskId: "t2".to_string(),
                kind: "shell".to_string(),
                state: "killed".to_string(),
                command: "ls".to_string(),
                endedAt: "2026-01-01T00:01:00Z".to_string(),
                ..Default::default()
            },
            SessionTask {
                taskId: "t3".to_string(),
                kind: "other".to_string(),
                state: "lost".to_string(),
                ..Default::default()
            },
        ];
        let app_tasks = session_tasks_to_app_tasks(&session_tasks, "s1");
        assert_eq!(app_tasks.len(), 3);
        assert_eq!(app_tasks[0].kind, "subagent");
        assert_eq!(app_tasks[0].subagentPhase, "suspended");
        assert_eq!(app_tasks[0].suspendedReason, "waiting");
        assert!(app_tasks[0].runInBackground);
        assert_eq!(app_tasks[0].sessionId, "s1");
        assert_eq!(app_tasks[1].kind, "bash");
        assert_eq!(app_tasks[1].status, "cancelled");
        assert_eq!(app_tasks[1].subagentPhase, "");
        assert_eq!(app_tasks[2].kind, "tool");
        assert_eq!(app_tasks[2].status, "failed");
        assert_eq!(to_subagent_phase("working", "running"), AppSubagentPhase::Working);
        assert_eq!(to_subagent_phase("x", "completed"), AppSubagentPhase::Completed);
        assert_eq!(subagent_phase_str(AppSubagentPhase::Queued), "queued");
    }

    #[core::prelude::v1::test]
    fn converts_questions_to_ui() {
        let request = AppQuestionRequest {
            questionId: "q1".to_string(),
            sessionId: "s1".to_string(),
            toolCallId: "tc1".to_string(),
            questions: vec![QuestionItem {
                id: "i1".to_string(),
                question: "Which?".to_string(),
                header: "Choice".to_string(),
                body: "Pick one".to_string(),
                options: vec![QuestionOption { id: "o1".to_string(), label: "A".to_string(), description: "first".to_string() }],
                multiSelect: true,
                allowOther: false,
                otherLabel: "Other".to_string(),
                otherDescription: "custom".to_string(),
            }],            ..Default::default()
        };
        let ui = to_ui_question(&request);
        assert_eq!(ui.questionId, "q1");
        assert_eq!(ui.questions.len(), 1);
        assert_eq!(ui.questions[0].options[0].label, "A");
        assert!(ui.questions[0].multiSelect);
        assert_eq!(question_preview(Some(" Choice "), Some(" Which? ")), "Choice: Which?");
        assert_eq!(question_preview(Some(""), Some(" Which? ")), "Which?");
        assert_eq!(question_preview(Some(" Choice "), Some("")), "Choice");
        assert_eq!(question_preview(None, None), "");
    }

    #[core::prelude::v1::test]
    fn keys_skill_roots_and_matches_sessions() {
        let key = skill_roots_key(Some("h1"), "/root", &["/a".to_string()]);
        assert_eq!(key, r#"["h1","/root","/a"]"#);
        let key_no_host = skill_roots_key(None, "/root", &[]);
        assert_eq!(key_no_host, r#"[null,"/root"]"#);
        let mut refreshed = HashMap::new();
        assert!(!has_failed_skills_refresh(&refreshed, "w1", &key));
        refreshed.insert("w1".to_string(), SkillRootsRefreshState { rootsKey: key.clone(), failed: true });
        assert!(has_failed_skills_refresh(&refreshed, "w1", &key));
        assert!(!has_failed_skills_refresh(&refreshed, "w1", "other"));
        refreshed.insert("w1".to_string(), SkillRootsRefreshState { rootsKey: key.clone(), failed: false });
        assert!(!has_failed_skills_refresh(&refreshed, "w1", &key));
        assert!(!should_refresh_skill_roots(Some(&SkillRootsRefreshState { rootsKey: key.clone(), failed: false }), &key));
        assert!(should_refresh_skill_roots(Some(&SkillRootsRefreshState { rootsKey: key.clone(), failed: true }), &key));
        assert!(should_refresh_skill_roots(None, &key));

        assert!(session_belongs_to_roots(Some("w1"), "/x", "w1", "/root", &[]));
        assert!(!session_belongs_to_roots(Some("w2"), "/root/sub", "w1", "/root", &[]));
        // A cwd below the root is not the root itself: only listed roots match.
        assert!(!session_belongs_to_roots(None, "/root/sub", "w1", "/root", &[]));
        assert!(session_belongs_to_roots(None, "/extra", "w1", "/root", &["/extra".to_string()]));
        assert!(!session_belongs_to_roots(None, "/extra/x", "w1", "/root", &["/extra".to_string()]));
        assert!(!session_belongs_to_roots(None, "/rootish/x", "w1", "/root", &[]));
        assert!(!session_belongs_to_roots(None, "/elsewhere", "w1", "/root", &[]));
        assert!(workspace_roots_changed(None, &[], "/root", &[]));
        assert!(!workspace_roots_changed(Some("/root"), &[], "/root", &[]));
        assert!(workspace_roots_changed(Some("/root"), &[], "/root", &["/a".to_string()]));
        assert!(workspace_roots_changed(Some("/root"), &["/a".to_string()], "/root", &["/b".to_string()]));
    }

    #[core::prelude::v1::test]
    fn derives_workspace_branch_and_cwd_label() {
        assert_eq!(workspace_branch(None), "main");
        assert_eq!(workspace_branch(Some("/repo/feature")), "feature");
        assert_eq!(workspace_branch(Some("plain")), "plain");
        assert_eq!(cwd_label(""), "-");
        assert_eq!(cwd_label("/home/user/project"), "project");
        assert_eq!(cwd_label("/home/user/project/"), "project");
    }

    #[core::prelude::v1::test]
    fn memoizes_by_dependency_key() {
        let mut selector: MemoizedSelector<Vec<Value>, String> = MemoizedSelector::new(2);
        let mut computes = 0;
        let key = vec![Value::String("a".to_string())];
        let first = selector.get_or_compute(key.clone(), || {
            computes += 1;
            "first".to_string()
        });
        let second = selector.get_or_compute(key.clone(), || {
            computes += 1;
            "second".to_string()
        });
        assert_eq!(first, "first");
        assert_eq!(second, "first");
        assert_eq!(computes, 1);
        selector.forget(&key);
        let third = selector.get_or_compute(key, || "third".to_string());
        assert_eq!(third, "third");
    }

    #[core::prelude::v1::test]
    fn grows_flat_render_windows() {
        let all = vec![session("a", "A"), session("b", "B"), session("c", "C")];
        assert_eq!(flat_render_count(&all, 3, |_| false), 3);
        assert_eq!(flat_render_count(&all, 1, |s| s.id == "c"), 3);
        assert_eq!(flat_render_count(&all, 1, |s| s.id == "b"), 2);
        assert_eq!(flat_render_count(&all, 3, |s| s.id == "a"), 3);
        // Load more when the new window exceeds the loaded list and the server has more.
        assert_eq!(next_flat_visible_count(3, 3, true, 50), (53, true));
        assert_eq!(next_flat_visible_count(3, 100, true, 50), (53, false));
        assert_eq!(next_flat_visible_count(3, 3, false, 50), (53, false));
    }

    #[core::prelude::v1::test]
    fn derives_activation_badges() {
        let goal = AppGoal { status: "active".to_string(), turnsUsed: 2.0, wallClockMs: 1000.0, ..Default::default() };
        let badges = activation_badges(true, Some(&goal), SwarmMemberTotals { done: 1, total: 3 });
        assert!(badges.plan);
        assert_eq!(badges.goal.as_ref().unwrap().turnsUsed, 2.0);
        assert_eq!(badges.swarm.as_ref().unwrap().total, 3);
        let complete = AppGoal { status: APP_GOAL_STATUS_COMPLETE.to_string(), ..Default::default() };
        let badges = activation_badges(false, Some(&complete), SwarmMemberTotals { done: 0, total: 0 });
        assert!(badges.goal.is_none());
        assert!(badges.swarm.is_none());
        assert!(badges.plan == false);
    }

    #[core::prelude::v1::test]
    fn derives_session_execution_state() {
        let none = |_: &str| false;
        let unknown = session_execution_state(false, true, Some("t1"), true, &[], &none);
        assert_eq!(unknown.status, "unknown");
        assert_eq!(unknown.turn_id, None);
        let idle = session_execution_state(true, true, Some("t1"), false, &[], &none);
        assert_eq!(idle.status, "idle");
        assert_eq!(idle.turn_id.as_deref(), Some("t1"));
        let paused = session_execution_state(true, true, Some("t1"), true, &["i1".to_string()], &none);
        assert_eq!(paused.status, "paused");
        assert!(!paused.resolving);
        let resolving = session_execution_state(true, true, Some("t1"), true, &["i1".to_string()], &|_: &str| true);
        assert!(resolving.resolving);
        let running = session_execution_state(true, true, None, true, &[], &none);
        assert_eq!(running.status, "running");
        assert_eq!(running.turn_id, None);
    }

    #[core::prelude::v1::test]
    fn applies_prediction_and_work_guards() {
        let ok = PromptPredictionGuards {
            flag_enabled: true,
            is_active_session: true,
            main_view_chat: true,
            document_visible: true,
            ..Default::default()
        };
        assert!(can_use_prompt_prediction(&ok));
        for broken in [
            PromptPredictionGuards { flag_enabled: false, ..ok.clone() },
            PromptPredictionGuards { is_active_session: false, ..ok.clone() },
            PromptPredictionGuards { main_view_chat: false, ..ok.clone() },
            PromptPredictionGuards { session_loading: true, ..ok.clone() },
            PromptPredictionGuards { document_visible: false, ..ok.clone() },
            PromptPredictionGuards { plan_mode: true, ..ok.clone() },
            PromptPredictionGuards { plan_armed: true, ..ok.clone() },
            PromptPredictionGuards { goal_mode: true, ..ok.clone() },
            PromptPredictionGuards { has_pending_local_work: true, ..ok.clone() },
            PromptPredictionGuards { approvals_len: 1, ..ok.clone() },
            PromptPredictionGuards { questions_len: 1, ..ok.clone() },
        ] {
            assert!(!can_use_prompt_prediction(&broken));
        }
        assert!(has_pending_local_work(false, 0, 0, true));
        assert!(has_pending_local_work(true, 0, 0, false));
        assert!(!has_pending_local_work(false, 0, 0, false));
        assert!(storage_input_is_empty(None, None));
        assert!(!storage_input_is_empty(Some(" hi "), None));
        assert!(storage_input_is_empty(Some("  "), Some(&serde_json::json!({ "attachmentOrder": [] }))));
        assert!(!storage_input_is_empty(None, Some(&serde_json::json!({ "attachmentOrder": ["a"] }))));
        assert!(editor_input_is_empty("  ", 0));
        assert!(!editor_input_is_empty("x", 0));
        assert!(!editor_input_is_empty("", 1));
    }

    #[core::prelude::v1::test]
    fn filters_unechoed_optimistic_messages() {
        let optimistic = vec![
            serde_json::json!({ "metadata": { "kimiWeb.promptId": "p1" } }),
            serde_json::json!({ "metadata": { "kimiWeb.promptId": "p2" } }),
            serde_json::json!({}),
        ];
        let echoed = vec!["p1".to_string()];
        let unechoed = unechoed_optimistic_messages(&optimistic, &echoed);
        assert_eq!(unechoed.len(), 2);
        assert_eq!(unechoed[0]["metadata"]["kimiWeb.promptId"], "p2");
        assert!(unechoed_optimistic_messages(&[], &echoed).is_empty());
        let turns = vec![turn("t1", 0.0, "user", "ended", vec![serde_json::json!({ "type": "user_message", "prompt_ids": ["p1", "p9"] })])];
        assert_eq!(opener_prompt_ids(&turns), vec!["p1".to_string(), "p9".to_string()]);
        let mut seq = 0;
        assert_eq!(next_optimistic_msg_id(&mut seq, 1000), "msg_opt_rs_1");
        assert_eq!(next_optimistic_msg_id(&mut seq, 1000), "msg_opt_rs_2");
        assert_eq!(base36(0), "0");
        assert_eq!(base36(35), "z");
        assert_eq!(base36(36), "10");
    }

    #[core::prelude::v1::test]
    fn merges_durable_rows_with_owner_epoch() {
        let row = DurableSessionRow {
            title: Some("row".to_string()),
            updatedAt: Some("2026-01-02T00:00:00Z".to_string()),
            externalOwner: Some(ExternalSessionOwner { pid: 5.0, ..Default::default() }),
            busy: Some(true),
            lastTurnReason: Some("completed".to_string()),
            ..Default::default()
        };
        let merged = merge_session_row_durable(
            "current", false, "", "2026-01-01T00:00:00Z", "", 0.0, None, false, false, "", &row, true, false,
        );
        assert_eq!(merged.title, "row");
        assert_eq!(merged.updated_at, "2026-01-02T00:00:00Z");
        assert!(merged.adopt_work);
        assert!(merged.busy);
        assert_eq!(merged.last_turn_reason.as_deref(), Some("completed"));
        let stale = merge_session_row_durable(
            "current", false, "", "2026-01-01T00:00:00Z", "", 0.0, None, false, false, "", &row, false, false,
        );
        assert!(!stale.adopt_work);
        assert!(!stale.busy);
        assert!(stale.external_owner.is_none());
        let in_flight = merge_session_row_durable(
            "current", false, "", "2026-01-03T00:00:00Z", "", 0.0, None, false, false, "", &row, true, true,
        );
        assert!(!in_flight.adopt_work);
        assert_eq!(in_flight.updated_at, "2026-01-03T00:00:00Z");
        let mut epochs = HashMap::new();
        assert_eq!(bump_owner_epoch(&mut epochs, "s1"), 1);
        assert_eq!(bump_owner_epoch(&mut epochs, "s1"), 2);
    }

    #[core::prelude::v1::test]
    fn marks_interactions_notified_once() {
        let mut notified = HashMap::new();
        assert!(mark_interaction_notified(&mut notified, "s1", "a1"));
        assert!(!mark_interaction_notified(&mut notified, "s1", "a1"));
        assert!(mark_interaction_notified(&mut notified, "s2", "a1"));
        assert!(notified.get_mut("s1").unwrap().remove("a1"));
        assert!(mark_interaction_notified(&mut notified, "s1", "a1"));
        // No prior turn or external owner: nothing to refresh.
        assert!(!should_refresh_row_after_work_change(Some(false), true, false, false));
        assert!(should_refresh_row_after_work_change(Some(false), true, true, false));
        assert!(should_refresh_row_after_work_change(Some(true), false, false, true));
        assert!(!should_refresh_row_after_work_change(Some(true), false, false, false));
        assert!(!should_refresh_row_after_work_change(Some(true), true, false, true));
        assert!(!should_refresh_row_after_work_change(Some(true), true, false, false));
        assert!(!should_refresh_row_after_work_change(Some(true), true, true, false));
        assert!(apply_host_account_event_kind("configChanged"));
        assert!(apply_host_account_event_kind("pluginsChanged"));
        assert!(!apply_host_account_event_kind("sessionCreated"));
    }

    #[core::prelude::v1::test]
    fn notes_baseline_events() {
        let mut run = SessionWorkBaselineRun::default();
        note_baseline_event(&mut run, "s1", "sessionWorkChanged", Some("T"), Some("approval"), true, None);
        assert!(run.workEventSessions.contains("s1"));
        assert!(run.titleEventSessions.contains("s1"));
        assert_eq!(run.pendingEventSourceBySession["s1"], "work");
        note_baseline_event(&mut run, "s2", "approvalRequested", None, None, true, None);
        assert_eq!(run.pendingEventSourceBySession["s2"], "interaction");
        note_baseline_event(&mut run, "s3", "sessionWorkChanged", None, None, true, None);
        assert!(!run.titleEventSessions.contains("s3"));
        assert!(!run.pendingEventSourceBySession.contains_key("s3"));
        note_baseline_event(&mut run, "s4", "sessionMetaUpdated", None, None, true, Some("Title"));
        assert!(run.titleEventSessions.contains("s4"));
        note_baseline_event(&mut run, "s5", "sessionCreated", None, None, true, None);
        // A created session is not a work event.
        assert!(!run.workEventSessions.contains("s5"));
        assert_eq!(run.workEventSessions.len(), 2);
    }

    #[core::prelude::v1::test]
    fn guards_export_and_undo_toasts() {
        assert!(export_running_toast_due(3, 3));
        assert!(!export_running_toast_due(3, 4));
        assert!(export_done_toast_due(false, true, 3, 3, false, false));
        assert!(!export_done_toast_due(true, true, 3, 3, false, false));
        assert!(!export_done_toast_due(false, false, 3, 3, false, false));
        assert!(export_done_toast_due(false, true, 3, 3, true, true));
        assert!(!export_done_toast_due(false, true, 3, 3, true, false));
        assert_eq!(undo_archive_outcome(true, true, false), "handled");
        assert_eq!(undo_archive_outcome(true, false, false), "show-toast");
        assert_eq!(undo_archive_outcome(false, false, true), "dismiss-toast");
        assert_eq!(undo_archive_outcome(false, false, false), "handled");
        let mut epochs = HashMap::new();
        let effects = takeover_effects(&mut epochs, "s1", true);
        assert_eq!(effects.owner_epoch, 1);
        assert!(effects.clear_external_owner);
        assert!(effects.resume_external_sync);
        assert!(effects.force_row_refresh);
        let effects = takeover_effects(&mut epochs, "s1", false);
        assert!(!effects.clear_external_owner);
        assert_eq!(effects.owner_epoch, 2);
    }

    #[core::prelude::v1::test]
    fn queues_row_refreshes_and_drains_profile_chain() {
        let mut queue = SessionRowRefreshQueue::default();
        assert!(queue.schedule("s1", false));
        assert!(!queue.schedule("s1", false));
        assert!(!queue.schedule("s1", true));
        assert!(queue.forced.contains("s1"));
        assert!(queue.finish("s1"));
        assert!(!queue.finish("s1"));
        let mut chain = HashMap::from([("s1".to_string(), vec![true, false])]);
        assert!(!drain_profile_chain(&mut chain, "s1"));
        assert!(chain.is_empty());
        assert!(drain_profile_chain(&mut chain, "s1"));
    }

    #[core::prelude::v1::test]
    fn maps_toast_titles_and_durations() {
        let archive = AppActionToastInput::Archive { id: "s1".to_string(), reopen: false };
        assert_eq!(action_toast_title(&archive), None);
        assert_eq!(action_toast_duration(&archive), None);
        let export = AppActionToastInput::Export { state: "running".to_string() };
        assert_eq!(action_toast_title(&export), Some(ClientMessage::ExportStarted));
        assert_eq!(action_toast_duration(&export), Some(60_000));
        let done = AppActionToastInput::Export { state: "done".to_string() };
        assert_eq!(action_toast_title(&done), Some(ClientMessage::ExportDone));
        assert_eq!(action_toast_duration(&done), Some(4_000));
        let attachment = AppActionToastInput::AttachmentOpen { name: "a.png".to_string() };
        assert_eq!(
            action_toast_title(&attachment),
            Some(ClientMessage::AttachmentOpenUnsupported { name: "a.png".to_string() })
        );
        assert_eq!(ClientMessage::AttachmentOpenUnsupported { name: "a.png".to_string() }.key(), "composer.attachmentOpenUnsupported");
        assert_eq!(action_toast_title(&AppActionToastInput::Delete), Some(ClientMessage::DeleteToast));
        let plan = AdminBatchToastPlan {
            direction: SessionAdminBatchDirection::Archive,
            ids: vec!["a".to_string()],
            succeeded: 2,
            failed: 1,
        };
        assert_eq!(
            action_toast_title(&AppActionToastInput::AdminBatch { plan }),
            Some(ClientMessage::AdminBatchDoneToast { n: 2 })
        );
        let restore = AdminBatchToastPlan {
            direction: SessionAdminBatchDirection::Restore,
            ids: vec![],
            succeeded: 1,
            failed: 0,
        };
        assert_eq!(
            action_toast_title(&AppActionToastInput::AdminBatch { plan: restore }),
            Some(ClientMessage::AdminBatchReopenedToast { n: 1 })
        );
        assert_eq!(undo_batch_direction_of(SessionAdminBatchDirection::Archive), SessionAdminBatchDirection::Restore);
        assert_eq!(archive_toast_layout(true, false, true), ArchiveToastLayout::SidebarTabs { reopen: true });
        assert_eq!(archive_toast_layout(false, true, false), ArchiveToastLayout::Mobile);
        assert_eq!(archive_toast_layout(false, false, false), ArchiveToastLayout::Bar);
    }

    #[core::prelude::v1::test]
    fn routes_main_notices() {
        assert_eq!(route_main_notice(Some("model.not_configured"), "error", false, None, false, false, true, true), MainNoticeRoute::ModelUnavailable);
        assert_eq!(route_main_notice(None, "error", true, Some("business_membership_revoked"), false, false, true, true), MainNoticeRoute::MembershipRevoked);
        assert_eq!(route_main_notice(Some("compaction.cancelled"), "info", false, None, true, false, false, false), MainNoticeRoute::CompactionCancelled);
        assert_eq!(route_main_notice(Some("compaction.cancelled"), "info", false, None, false, false, false, false), MainNoticeRoute::Ignore);
        assert_eq!(route_main_notice(None, "error", false, None, false, false, false, true), MainNoticeRoute::PushModelTurnError);
        assert_eq!(route_main_notice(None, "error", false, None, false, false, true, true), MainNoticeRoute::PushModelTurnError);
        assert_eq!(route_main_notice(None, "error", false, None, false, true, false, true), MainNoticeRoute::PushWarning { compaction_failure: true });
        assert_eq!(route_main_notice(None, "warning", false, None, false, false, true, false), MainNoticeRoute::PushNote);
    }

    #[core::prelude::v1::test]
    fn decides_unread_and_onboarded() {
        assert!(should_mark_unread(false, "idle", false, false));
        assert!(should_mark_unread(true, "idle", false, true));
        assert!(!should_mark_unread(true, "idle", false, false));
        assert!(!should_mark_unread(false, "aborted", false, false));
        assert!(!should_mark_unread(false, "idle", true, false));
        assert!(read_injected_onboarded(Some("?kimi_onboarded=1&x=2")));
        assert!(!read_injected_onboarded(Some("?kimi_onboarded=0")));
        assert!(!read_injected_onboarded(None));
        assert!(onboarded_value(true, false));
        assert!(onboarded_value(false, true));
        assert!(!onboarded_value(false, false));
        assert!(refreshed_onboarded(true, false));
        assert!(!refreshed_onboarded(false, false));
    }

    #[core::prelude::v1::test]
    fn recovers_connections() {
        assert!(!connection_needs_recovery(ConnectionHealth { open: true, stale: false }));
        assert!(connection_needs_recovery(ConnectionHealth { open: true, stale: true }));
        assert!(connection_needs_recovery(ConnectionHealth { open: false, stale: false }));
        assert_eq!(connection_recovery_status(ConnectionHealth { open: true, stale: true }), "stale");
        assert_eq!(connection_recovery_status(ConnectionHealth { open: false, stale: false }), "closed");
        assert!(send_failure_generation_kept(2, 2));
        assert!(!send_failure_generation_kept(1, 2));
    }

    #[core::prelude::v1::test]
    fn folds_main_agent_state_pieces() {
        assert!(clears_unavailable_model(Some("m"), true));
        assert!(!clears_unavailable_model(Some(""), true));
        assert!(!clears_unavailable_model(None, true));
        assert!(!clears_unavailable_model(Some("m"), false));
        assert!(should_write_session_model(None));
        assert!(!should_write_session_model(Some(1)));
        assert_eq!(thinking_fold(Some("high"), false), ThinkingFold::Fold);
        assert_eq!(thinking_fold(Some("high"), true), ThinkingFold::Keep);
        assert_eq!(thinking_fold(None, true), ThinkingFold::Keep);
        assert_eq!(thinking_fold(None, false), ThinkingFold::Clear);
        assert_eq!(applied_usage(10.0, None), (10.0, 0.0));
        assert_eq!(applied_usage(10.0, Some(200.0)), (10.0, 200.0));
        assert_eq!(captured_token(true, Some(3)), Some(3));
        assert_eq!(captured_token(false, Some(3)), None);
        assert_eq!(captured_permission_token(true, Some("ask"), Some("ask"), Some(7)), Some(7));
        assert_eq!(captured_permission_token(true, Some("auto"), Some("ask"), Some(7)), None);
        assert_eq!(captured_permission_token(false, Some("ask"), Some("ask"), Some(7)), None);
        assert!(profile_write_allowed(1, 1));
        assert!(!profile_write_allowed(1, 2));
        assert!(should_resync_after_profile_write(false, true));
        assert!(should_resync_after_profile_write(true, false));
        assert!(!should_resync_after_profile_write(true, true));
    }

    #[core::prelude::v1::test]
    fn guards_model_selection_saves() {
        let current_thinking = serde_json::json!({ "enabled": true, "effort": "high" });
        let same_thinking = serde_json::json!({ "enabled": true, "effort": "high" });
        assert!(!should_update_model_selection(Some("m1"), "m1", Some(&current_thinking), Some(&same_thinking)));
        assert!(!should_update_model_selection(Some("m1"), "m1", Some(&current_thinking), None));
        assert!(should_update_model_selection(Some("m1"), "m1", Some(&current_thinking), Some(&serde_json::json!({ "enabled": true, "effort": "low" }))));
        assert!(should_update_model_selection(Some("m0"), "m1", None, None));
        assert!(should_update_model_selection(None, "m1", None, None));
    }

    #[core::prelude::v1::test]
    fn resolves_effort_model_ids_and_staleness() {
        let catalog = vec![
            ("id-a".to_string(), "model-a".to_string()),
            ("id-b".to_string(), "model-b".to_string()),
        ];
        assert_eq!(effort_model_id(Some("id-a"), &catalog).as_deref(), Some("id-a"));
        assert_eq!(effort_model_id(Some("model-b"), &catalog).as_deref(), Some("id-b"));
        assert_eq!(effort_model_id(Some("raw"), &catalog).as_deref(), Some("raw"));
        assert_eq!(effort_model_id(Some(""), &catalog), None);
        assert_eq!(effort_model_id(None, &catalog), None);
        let guard = EffortSelectGuard {
            generation: 1,
            trigger_sid: Some("s1".to_string()),
            trigger_model_id: Some("id-a".to_string()),
            from_thinking: Some("high".to_string()),
        };
        assert!(!effort_select_is_stale(&guard, 1, Some("s1"), Some("id-a"), Some("high")));
        assert!(effort_select_is_stale(&guard, 2, Some("s1"), Some("id-a"), Some("high")));
        assert!(effort_select_is_stale(&guard, 1, Some("s2"), Some("id-a"), Some("high")));
        assert!(effort_select_is_stale(&guard, 1, Some("s1"), Some("id-b"), Some("high")));
        assert!(effort_select_is_stale(&guard, 1, Some("s1"), Some("id-a"), Some("low")));
    }

    #[core::prelude::v1::test]
    fn dedupes_chat_readiness_flights() {
        let mut flight = EnsureChatReadyFlight::default();
        let first = flight.begin(Some("s1")).unwrap();
        assert_eq!(flight.begin(Some("s1")), None);
        let other = flight.begin(Some("s2")).unwrap();
        assert!(other > first);
        flight.finish(first);
        assert_eq!(flight.sid.as_deref(), Some("s2"));
        flight.finish(other);
        assert_eq!(flight.sid, None);
        assert!(flight.begin(Some("s2")).is_some());
        assert!(early_gate_verdict(false, true, ChatGateVerdict::Ok).is_some());
        assert!(early_gate_verdict(false, true, ChatGateVerdict::Upgrade).is_some());
        assert!(early_gate_verdict(false, true, ChatGateVerdict::Login).is_none());
        assert!(early_gate_verdict(true, true, ChatGateVerdict::Ok).is_none());
        assert!(early_gate_verdict(false, false, ChatGateVerdict::Ok).is_none());
        assert_eq!(gate_after_loads("retry", true, false), Some(EnsureChatReadyResult::Verdict(ChatGateVerdict::Ok)));
        assert_eq!(gate_after_loads("proceed", false, false), Some(EnsureChatReadyResult::Verdict(ChatGateVerdict::Ok)));
        assert_eq!(gate_after_loads("proceed", true, true), Some(EnsureChatReadyResult::Verdict(ChatGateVerdict::Ok)));
        assert_eq!(gate_after_loads("server-auth-required", true, false), Some(EnsureChatReadyResult::ServerAuthRequired));
        assert_eq!(gate_after_loads("proceed", true, false), None);
        assert!(gate_needs_membership_probe(ChatGateVerdict::Upgrade));
        assert!(gate_needs_membership_probe(ChatGateVerdict::ConfigureModel));
        assert!(!gate_needs_membership_probe(ChatGateVerdict::Login));
        assert_eq!(records_send_failure(EnsureChatReadyResult::Verdict(ChatGateVerdict::Ok)), None);
        assert_eq!(records_send_failure(EnsureChatReadyResult::ServerAuthRequired), None);
        assert_eq!(records_send_failure(EnsureChatReadyResult::Verdict(ChatGateVerdict::Login)), Some(ChatGateVerdict::Login));
        assert!(EnsureChatReadyResult::Verdict(ChatGateVerdict::Ok).is_ok());
        assert_eq!(EnsureChatReadyResult::ServerAuthRequired.verdict(), None);
    }

    #[core::prelude::v1::test]
    fn resolves_titles_and_done_rows() {
        assert_eq!(active_session_title_for_tab(Some("live"), Some("done")), "live");
        assert_eq!(active_session_title_for_tab(None, Some("done")), "done");
        assert_eq!(active_session_title_for_tab(None, None), "");
        let row = DoneSessionRow {
            live_updated_at: Some("2026-02-01T00:00:00Z".to_string()),
            updated_at: "2026-01-01T00:00:00Z".to_string(),
            live_busy: Some(true),
            busy: false,
            live_pending_interaction: None,
            pending_interaction: "approval".to_string(),
            live_last_turn_reason: Some("failed".to_string()),
            last_turn_reason: "completed".to_string(),
        };
        let (updated, busy, pending, reason) = done_session_row(&row);
        assert_eq!(updated, "2026-02-01T00:00:00Z");
        assert!(busy);
        assert_eq!(pending, "approval");
        assert_eq!(reason, "failed");
        let stale = DoneSessionRow {
            live_updated_at: Some("2025-01-01T00:00:00Z".to_string()),
            updated_at: "2026-01-01T00:00:00Z".to_string(),
            ..row
        };
        assert_eq!(done_session_row(&stale).0, "2026-01-01T00:00:00Z");
        assert_eq!(recent_sessions_limit(None), 6);
        assert_eq!(recent_sessions_limit(Some(3)), 3);
    }

    #[core::prelude::v1::test]
    fn resolves_undo_targets_and_phases() {
        let turns = vec![
            turn("t1", 0.0, "agent", "ended", vec![serde_json::json!({ "type": "user_message", "placement": "opener", "text": "first", "prompt_ids": ["p1"], "origin": { "kind": "user" } })]),
            turn("t2", 1.0, "agent", "ended", vec![]),
        ];
        let (turn_id, text) = main_undo_target(&turns, None).unwrap();
        assert_eq!(turn_id, "t1");
        assert_eq!(text, "first");
        assert!(main_undo_target(&turns, Some("t2")).is_none());
        assert!(main_undo_target(&turns, Some("missing")).is_none());
        let mut cache = HashMap::new();
        turn_phases_of(&mut cache, "e1").insert("t1".to_string(), TurnPhase::Running);
        assert_eq!(cache["e1"]["t1"], TurnPhase::Running);
        assert!(turn_phases_of(&mut cache, "e1").contains_key("t1"));
        assert!(observe_main_compaction(true));
        assert!(!observe_main_compaction(false));
        assert!(is_main_turn_active(true, false));
        assert!(is_main_turn_active(false, true));
        assert!(!is_main_turn_active(false, false));
        assert!(should_settle_on_turn_ended(Some(TurnPhase::Running)));
        assert!(!should_settle_on_turn_ended(Some(TurnPhase::Settled)));
        assert!(!should_settle_on_turn_ended(None));
        assert_eq!(on_main_page_tail_action(true, false, false, false), "prune");
        assert_eq!(on_main_page_tail_action(false, true, false, false), "prune");
        assert_eq!(on_main_page_tail_action(false, false, true, false), "prune");
        assert_eq!(on_main_page_tail_action(false, false, false, true), "prune");
        assert_eq!(on_main_page_tail_action(false, false, false, false), "clear-and-resume");
        assert_eq!(turn_end_status("completed"), "idle");
        assert_eq!(turn_end_status("cancelled"), "aborted");
        assert_eq!(fail_conversation_action(40401), FailConversationAction::ApplyDeletedLocally);
        assert_eq!(fail_conversation_action(500), FailConversationAction::FailBothPools);
        assert_eq!(pending_turn_start_no(&["user".to_string(), "compaction".to_string(), "agent".to_string()]), 3);
        assert_eq!(pending_turn_start_no(&[]), 1);
    }

    #[core::prelude::v1::test]
    fn guards_select_model_and_trust() {
        assert!(!select_model_superseded(3, 3, Some("s1"), Some("s1")));
        assert!(select_model_superseded(4, 3, Some("s1"), Some("s1")));
        assert!(select_model_superseded(3, 3, Some("s2"), Some("s1")));
        let trust = HashMap::from([("w1".to_string(), true)]);
        assert_eq!(active_workspace_trust(&trust, Some("w1")), Some(true));
        assert_eq!(active_workspace_trust(&trust, Some("w2")), None);
        assert_eq!(active_workspace_trust(&trust, None), None);
        let loading = HashMap::from([("w1".to_string(), true)]);
        assert!(active_workspace_trust_loading(&loading, Some("w1")));
        assert!(!active_workspace_trust_loading(&loading, Some("w2")));
        assert!(!active_workspace_trust_loading(&loading, None));
        assert_eq!(permission_of_active(Some("ask".to_string()), Some("auto".to_string())), Some("ask".to_string()));
        assert_eq!(permission_of_active(None, Some("auto".to_string())), Some("auto".to_string()));
        assert_eq!(permission_of_active(None, None), None);
        assert_eq!(default_permission_mode_of_config(None), None);
        let config = serde_json::json!({ "defaultPermissionMode": "auto" });
        assert_eq!(default_permission_mode_of_config(Some(&config)).as_deref(), Some("auto"));
        assert_eq!(default_permission_mode_of_config(Some(&serde_json::json!({ "defaultPermissionMode": "nope" }))), None);
        assert_eq!(default_permission_mode_of_config(Some(&serde_json::json!({}))), None);
    }

    #[core::prelude::v1::test]
    fn applies_events_through_the_reducer() {
        let ctx = ReduceContext::default();
        let mut snapshot = create_initial_state();
        let mut deleted = Vec::new();
        let effects = apply_event(&snapshot, &serde_json::json!({ "type": "sessionDeleted", "sessionId": "s1" }), &ctx, &mut |id| {
            deleted.push(id.to_string())
        });
        assert_eq!(deleted, vec!["s1".to_string()]);
        assert_eq!(effects, ApplyEventEffects::default());

        let created = serde_json::json!({ "type": "sessionCreated", "session": { "id": "s1", "title": "T" } });
        let effects = apply_event(&snapshot, &created, &ctx, &mut |_| {});
        assert!(effects.sessions_changed);
        assert!(!effects.active_session_changed);
        assert!(!effects.config_changed);
        snapshot = reduce_app_event(&snapshot, &created, &ctx);
        let effects = apply_event(&snapshot, &created, &ctx, &mut |_| {});
        assert!(!effects.sessions_changed);
        assert!(!effects.warnings_changed);

        let config = serde_json::json!({ "type": "configChanged", "config": { "x": 1 } });
        let effects = apply_event(&snapshot, &config, &ctx, &mut |_| {});
        assert!(effects.config_changed);
        assert_eq!(effects.next_config, Some(serde_json::json!({ "x": 1 })));
        assert_eq!(event_config(effects.next_config.clone()), serde_json::json!({ "x": 1 }));
        assert_eq!(event_config(None), Value::Null);
        assert!(changed(&1, &2));
        assert!(!changed(&2, &2));
        assert_eq!(config_event_warnings(&serde_json::json!({ "warnings": [1], "config": { "warnings": [2] } })), Some(vec![serde_json::json!(1)]));
        assert_eq!(config_event_warnings(&serde_json::json!({ "config": { "warnings": [2] } })), Some(vec![serde_json::json!(2)]));
        assert_eq!(config_event_warnings(&serde_json::json!({})), None);
    }
}

pub struct NativePromptSubmission {
    pub command: UiCmd,
    pub snapshot: Option<Value>,
    pub root: String,
    pub origin: AttachmentOrigin,
    pub model: Option<String>,
    pub recovery: Option<OccupiedDraftBackup>,
    pub navigation: Option<SessionNavigationRequest>,
    pub owner: SessionMessageOwner,
    pub input_generation: u64,
    pub root_epoch: u64,
    pub request_id: u64,
}

pub struct NativePromptReceipt {
    pub root_epoch: u64,
    pub input_generation: u64,
    pub snapshot: Option<Value>,
    pub owner: SessionMessageOwner,
    pub request_id: u64,
    pub origin: AttachmentOrigin,
    pub recovery: Option<OccupiedDraftBackup>,
    pub queue_entry_id: Option<String>,
    pub outcome: super::usePromptPipeline::PipelineSendOutcome,
    pub prompt_id: Option<String>,
    pub error: Option<String>,
    pub failed_prompt: bool,
}

enum ClientJob {
    Queue(super::queue_actions::QueueActionRequest),
    Prompt(NativePromptSubmission),
    Call(String, Value),
}

struct ClientRuntime {
    alive: Arc<std::sync::atomic::AtomicBool>,
    api: Arc<crate::packages::app_core::src::api::daemon::client::DaemonKimiWebApi>,
    sender: Option<std::sync::mpsc::SyncSender<ClientJob>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

#[derive(Default)]
pub struct ClientHookRegistry {
    pub installed: bool,
    pub started: bool,
    pub released: bool,
    pub epoch: u64,
    pub request_id: u64,
    pub state: Arc<std::sync::Mutex<super::usePromptPipeline::DesktopPipelineState>>,
    pub events: crate::packages::app_client::src::composables::useKimiEvents::DesktopKimiEventsHost,
    pub mcp_auto_open: crate::packages::app_client::src::composables::chatMcpAuthorization::ChatMcpAutoOpen,
    native_activity: HashMap<String, (bool, bool, bool)>,
    hooks: crate::packages::app_client::src::composables::useStoreHooks::DesktopStoreHooksHost,
    uninstall_hooks: Option<Box<dyn FnOnce(&mut dyn crate::packages::app_client::src::composables::useStoreHooks::StoreHooksHost)>>,
    runtime: Option<ClientRuntime>,
    native_sessions: HashMap<String, Value>,
    native_selection: Option<String>,
    pending_connection: Option<bool>,
    native_pages: HashMap<String, Value>,
    requested_selection: Option<Option<String>>,
}

fn native_session_signature(row: &SessionRow) -> Value {
    json!({ "id": row.id, "title": row.title, "busy": row.busy, "lastPrompt": row.last_prompt, "cwd": row.cwd,
        "workspaceId": row.workspace_id, "hostId": row.host_id, "updatedAt": row.updated_at, "model": row.model, "archived": row.archived, "worktree": row.worktree,
        "pullRequest": if row.pr_number > 0 { json!({ "number": row.pr_number, "state": row.pr_state, "url": row.pr_url, "title": row.pr_title }) } else { Value::Null },
        "permissionMode": row.perm_mode, "planMode": row.plan_mode, "swarmMode": row.swarm_mode, "towerMode": row.tower_mode, "specMode": row.spec_mode,
        "helloWorldMode": row.hello_world_mode, "thinking": row.thinking_effort })
}

fn native_worktree(worktree: &crate::packages::app_core::src::api::types::AppSessionWorktree) -> Option<Value> {
    if worktree.path.is_empty() && worktree.setup.status.as_str().unwrap_or("").is_empty() { return None; }
    let held = &worktree.heldPrompt;
    Some(json!({ "path": worktree.path, "branch": worktree.branch, "base": { "ref": worktree.base.r#ref, "remote": worktree.base.remote, "commit": worktree.base.commit },
        "included_local_changes": worktree.includedLocalChanges, "missing": worktree.missing, "branch_missing": worktree.branchMissing,
        "setup": { "status": worktree.setup.status, "purpose": worktree.setup.purpose,
            "request": { "source_branch": worktree.setup.request.sourceBranch, "include_local_changes": worktree.setup.request.includeLocalChanges, "use_remote": worktree.setup.request.useRemote },
            "steps": worktree.setup.steps.iter().map(|step| json!({ "kind": step.kind, "state": step.state, "ref": step.r#ref, "command": step.command, "output": step.output, "timed_out": step.timedOut })).collect::<Vec<_>>(),
            "commands_ran": worktree.setup.commandsRan, "started_at": worktree.setup.startedAt, "ended_at": worktree.setup.endedAt, "stopped_step": worktree.setup.stoppedStep,
            "failure": { "kind": worktree.setup.failure.kind, "remote_ref": worktree.setup.failure.remoteRef, "conflict_files": worktree.setup.failure.conflictFiles, "timeout_seconds": worktree.setup.failure.timeoutSeconds } },
        "held_prompt": if held.promptId.is_empty() { Value::Null } else { json!({ "prompt_id": held.promptId, "kind": held.kind, "created_at": held.createdAt,
            "content": held.content.iter().map(crate::packages::app_core::src::api::daemon::mappers::to_wire_message_content_value).collect::<Vec<_>>(),
            "skill": held.skill, "skills": held.skills, "metadata": held.metadata, "failure": held.failure }) } }))
}

impl ClientHookRegistry {
    pub fn attach(&mut self, api: Arc<crate::packages::app_core::src::api::daemon::client::DaemonKimiWebApi>, commands: DesktopCommandSender, messages: Sender<BackendMsg>) -> Result<(), String> {
        let pending_connection = self.pending_connection.take();
        release(self);
        static NEXT_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.epoch = NEXT_EPOCH.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        self.released = false;
        self.state = Arc::new(std::sync::Mutex::new(super::usePromptPipeline::DesktopPipelineState::default()));
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (sender, receiver) = std::sync::mpsc::sync_channel::<ClientJob>(32);
        let worker_api = api.clone();
        let worker_alive = alive.clone();
        let state = self.state.clone();
        let hook_commands = commands.clone();
        let messages_for_events = messages.clone();
        let worker_epoch = self.epoch;
        let worker = std::thread::Builder::new().name("desktop-client".into()).spawn(move || {
            use super::usePromptPipeline::*;
            let mut pipeline = create_prompt_pipeline();
            let mut host = DesktopPromptPipelineHost::new(worker_api.clone(), worker_api, worker_alive.clone(), state, commands);
            while worker_alive.load(std::sync::atomic::Ordering::Acquire) {
                let job = match receiver.recv_timeout(std::time::Duration::from_millis(50)) {
                    Ok(job) => job,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                };
                if !worker_alive.load(std::sync::atomic::Ordering::Acquire) { break; }
                match job {
                    ClientJob::Queue(request) => {
                        let reply = super::queue_actions::execute_queue_action_with_api(host.api.as_ref(), &request);
                        if worker_alive.load(std::sync::atomic::Ordering::Acquire) && messages.send(BackendMsg::ClientQueueReceipt(worker_epoch, reply)).is_err() { break; }
                    }
                    ClientJob::Prompt(submission) => {
                        let receipt = execute_native_prompt(&mut pipeline, &mut host, submission);
                        if worker_alive.load(std::sync::atomic::Ordering::Acquire) {
                            if messages.send(BackendMsg::PromptPipelineReceipt(receipt)).is_err() { break; }
                        }
                    }
                    ClientJob::Call(method, params) => {
                        let guard = ClientReadGuard::capture();
                        let read = read_client_value(&host, &method, &params);
                        match read {
                            Ok(value) if worker_alive.load(std::sync::atomic::Ordering::Acquire) => apply_client_read_guarded(&method, &params, value, &guard),
                            Err(error) if worker_alive.load(std::sync::atomic::Ordering::Acquire) => crate::packages::app_client::src::stores::warnings::push_shared_operation_failure(&method, &error, params.get(0).and_then(Value::as_str)),
                            _ => {}
                        }
                    }
                }
            }
        }).map_err(|error| format!("start desktop client: {error}"))?;
        self.runtime = Some(ClientRuntime { alive: alive.clone(), api, sender: Some(sender), worker: Some(worker) });
        self.native_sessions.clear();
        let read_sender = self.runtime.as_ref().and_then(|runtime| runtime.sender.clone()).ok_or("desktop client sender missing")?;
        let read_alive = alive.clone();
        let schedule: crate::packages::app_client::src::composables::useStoreHooks::ClientReadScheduler = Arc::new(move |method, params| {
            if !read_alive.load(std::sync::atomic::Ordering::Acquire) { return; }
            if let Err(error) = read_sender.try_send(ClientJob::Call(method.into(), params)) {
                crate::packages::app_client::src::stores::warnings::push_shared_operation_failure(method, &error.to_string(), None);
            }
        });
        self.hooks.owner = self.epoch; self.hooks.alive = Some(alive); self.hooks.schedule = Some(schedule.clone());
        self.hooks.commands = Some(hook_commands.clone());
        self.events = Default::default(); self.events.epoch = self.epoch; self.events.state = self.state.clone();
        self.events.commands = Some(hook_commands); self.events.schedule = Some(schedule); self.events.messages = Some(messages_for_events);
        install_client_hooks(self);
        self.started = true;
        if let Some(connected) = pending_connection { self.connection_changed(connected); }
        self.schedule_call("listWorkspaces", json!([]));
        self.schedule_call("listModels", json!([]));
        self.schedule_call("listProviders", json!([]));
        Ok(())
    }

    pub fn connection_changed(&mut self, connected: bool) {
        if self.started && self.pending_connection != Some(connected) {
            crate::packages::app_client::src::composables::useKimiEvents::on_connection_change(&mut self.events, connected, None);
        }
        self.pending_connection = Some(connected);
    }

    pub fn submit(&mut self, mut submission: NativePromptSubmission) -> Result<(), String> {
        let runtime = self.runtime.as_ref().filter(|runtime| runtime.alive.load(std::sync::atomic::Ordering::Acquire)).ok_or("desktop client runtime is not connected")?;
        self.request_id = self.request_id.wrapping_add(1);
        submission.request_id = self.request_id;
        submission.root_epoch = self.epoch;
        runtime.sender.as_ref().ok_or("desktop client runtime is released")?.try_send(ClientJob::Prompt(submission))
            .map_err(|error| match error { std::sync::mpsc::TrySendError::Full(_) => "desktop prompt queue is full".into(), std::sync::mpsc::TrySendError::Disconnected(_) => "desktop client worker stopped".into() })
    }

    pub fn submit_queue_action(&self, request: super::queue_actions::QueueActionRequest) -> Result<(), String> {
        let runtime = self.runtime.as_ref().filter(|runtime| runtime.alive.load(std::sync::atomic::Ordering::Acquire)).ok_or("desktop client is released")?;
        runtime.sender.as_ref().ok_or("desktop client is released")?.try_send(ClientJob::Queue(request)).map_err(|error| error.to_string())
    }

    pub fn schedule_call(&self, method: &str, params: Value) {
        let result = self.runtime.as_ref().and_then(|runtime| runtime.sender.as_ref()).ok_or("desktop client is released".to_string())
            .and_then(|sender| sender.try_send(ClientJob::Call(method.into(), params)).map_err(|error| error.to_string()));
        if let Err(error) = result { crate::packages::app_client::src::stores::warnings::push_shared_operation_failure(method, &error, None); }
    }

    pub fn synchronize(&mut self, rows: &mut Vec<SessionRow>, selected: Option<&str>, page: &Value, running: bool, compacting: bool, waiting: bool) {
        if !self.started { return; }
        use crate::packages::app_client::src::stores::{sessions, workspaces, mode, agent_states};
        let shared = sessions::sessions_store_snapshot();
        {
            let list = crate::packages::app_client::src::stores::sessionList::shared_session_list_store();
            let list = list.lock().unwrap_or_else(|error| error.into_inner());
            rows.retain(|row| !list.tombstones.has_deleted_tombstone(&row.id) && !list.tombstones.has_archive_tombstone(&row.id));
        }
        let incoming_ids: HashSet<_> = rows.iter().map(|row| row.id.clone()).collect();
        let removed: HashSet<_> = self.native_sessions.keys().filter(|id| !incoming_ids.contains(*id)).cloned().collect();
        for id in &removed { sessions::remove_session(id); }
        rows.retain(|row| !self.native_sessions.contains_key(&row.id) || shared.sessions.iter().any(|session| session.id == row.id));
        let mut workspaces_next = workspaces::workspacesStore().workspaces();
        for row in rows.iter_mut() {
            let native = native_session_signature(row);
            let previous_native = self.native_sessions.get(&row.id);
            let changed = |field: &str| previous_native.and_then(|previous| previous.get(field)) != native.get(field);
            let mut session = shared.sessions.iter().find(|session| session.id == row.id).cloned().unwrap_or_default();
            session.id = row.id.clone();
            macro_rules! sync_string {
                ($native:ident, $app:ident, $key:literal) => { if changed($key) { session.$app = row.$native.clone(); } else { row.$native = session.$app.clone(); } };
            }
            sync_string!(title, title, "title"); sync_string!(cwd, cwd, "cwd"); sync_string!(model, model, "model");
            sync_string!(last_prompt, lastPrompt, "lastPrompt"); sync_string!(updated_at, updatedAt, "updatedAt");
            sync_string!(workspace_id, workspaceId, "workspaceId"); sync_string!(host_id, hostId, "hostId");
            if changed("busy") { session.busy = row.busy; session.mainTurnActive = row.activity == "turn" || row.busy; } else { row.busy = session.busy; }
            if changed("archived") { session.archived = row.archived; } else { row.archived = session.archived; }
            if changed("pullRequest") { session.pullRequest = native["pullRequest"].clone(); }
            else {
                row.pr_number = session.pullRequest.get("number").and_then(Value::as_i64).unwrap_or(0);
                row.pr_title = session.pullRequest.get("title").and_then(Value::as_str).unwrap_or("").into();
                row.pr_state = session.pullRequest.get("state").and_then(Value::as_str).unwrap_or("").into();
                row.pr_url = session.pullRequest.get("url").and_then(Value::as_str).unwrap_or("").into();
            }
            if changed("worktree") {
                if let Some(worktree) = &row.worktree {
                    let mapped = crate::packages::app_core::src::api::daemon::mappers::to_app_session_worktree_value(worktree);
                    match super::usePromptPipeline::app_session_from_value(json!({ "id": row.id, "worktree": mapped })) {
                        Ok(parsed) => session.worktree = parsed.worktree,
                        Err(error) => crate::packages::app_client::src::stores::warnings::push_shared_operation_failure("syncSession", &error, Some(&row.id)),
                    }
                } else { session.worktree = Default::default(); }
            } else { row.worktree = native_worktree(&session.worktree); }
            if ["permissionMode", "planMode", "swarmMode", "towerMode", "specMode", "helloWorldMode", "thinking"].iter().any(|key| changed(key)) {
                let agent_store = agent_states::agent_states_store(); let mut agents = agent_store.lock().unwrap_or_else(|error| error.into_inner());
                let mut agent = agents.state_of(&row.id, "main").cloned().unwrap_or_default();
                if changed("permissionMode") { agent.permission_mode = Some(row.perm_mode.clone()); }
                if changed("planMode") { agent.plan_mode = row.plan_mode; }
                if changed("swarmMode") { agent.swarm_mode = row.swarm_mode; }
                if changed("towerMode") { agent.tower_mode = row.tower_mode; }
                if changed("specMode") { agent.spec_mode = Some(row.spec_mode); }
                if changed("helloWorldMode") { agent.hello_world_mode = Some(row.hello_world_mode); }
                if changed("thinking") { agent.thinking = Some(row.thinking_effort.clone()); }
                mode::modeStore().fold_agent_settings(&row.id, &agent); agents.apply_settings(&row.id, "main", agent);
            }
            let modes = mode::modeStore().snapshot(); row.plan_mode = modes.planMode(Some(&row.id)); row.swarm_mode = modes.swarmMode(Some(&row.id)); row.tower_mode = modes.towerMode(Some(&row.id));
            row.spec_mode = modes.specMode(Some(&row.id)); row.hello_world_mode = modes.helloWorldMode(Some(&row.id));
            if let Some(agent) = agent_states::agent_states_store().lock().unwrap_or_else(|error| error.into_inner()).state_of(&row.id, "main").cloned() {
                if let Some(permission) = agent.permission_mode { row.perm_mode = permission; }
                if let Some(thinking) = agent.thinking { row.thinking_enabled = thinking != "off"; row.thinking_effort = thinking; }
            }
            if let Some(workspace) = workspaces_next.iter().find(|workspace| workspace.id == row.workspace_id) { row.workspace_root = workspace.root.clone(); }
            else if !row.workspace_id.is_empty() { workspaces_next.push(crate::packages::app_core::src::api::types::AppWorkspace { id: row.workspace_id.clone(), root: row.workspace_root.clone(), hostId: row.host_id.clone(), ..Default::default() }); }
            sessions::upsert_session_sorted(session);
            self.native_sessions.insert(row.id.clone(), native_session_signature(row));
        }
        for session in shared.sessions.iter().filter(|session| !removed.contains(&session.id) && !incoming_ids.contains(&session.id)) {
            let mut row = SessionRow { id: session.id.clone(), title: session.title.clone(), busy: session.busy, cwd: session.cwd.clone(), model: session.model.clone(),
                workspace_id: session.workspaceId.clone(), host_id: session.hostId.clone(), updated_at: session.updatedAt.clone(), archived: session.archived, last_prompt: session.lastPrompt.clone(), worktree: native_worktree(&session.worktree), ..Default::default() };
            if let Some(workspace) = workspaces_next.iter().find(|workspace| workspace.id == row.workspace_id) { row.workspace_root = workspace.root.clone(); }
            self.native_sessions.insert(row.id.clone(), native_session_signature(&row)); rows.push(row);
        }
        workspaces::workspacesStore().set_workspaces(workspaces_next);
        let selected = selected.map(str::to_string);
        if self.native_selection != selected {
            sessions::set_active_session_id(selected.clone()); self.native_selection = selected.clone(); self.requested_selection = None;
        } else if shared.active_session_id != selected && self.requested_selection.as_ref() != Some(&shared.active_session_id) {
            if let Some(commands) = &self.hooks.commands {
                let command = match &shared.active_session_id { Some(sid) => UiCmd::OpenSession(sid.clone()), None => UiCmd::ClearSession };
                match commands.send(command) {
                    Ok(()) => self.requested_selection = Some(shared.active_session_id),
                    Err(error) => crate::packages::app_client::src::stores::warnings::push_shared_operation_failure("selectSession", &error.to_string(), None),
                }
            }
        } else if shared.active_session_id == selected { self.requested_selection = None; }
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(sid) = selected.as_deref() {
            if self.native_pages.get(sid) != Some(page) && page.get("turns").is_some() {
                state.conversations.insert(sid.into(), page.clone());
                self.native_pages.insert(sid.into(), page.clone());
            }
            let activity = (running, compacting, waiting);
            if self.native_activity.get(sid) != Some(&activity) {
                state.running.insert(sid.into(), running);
                if compacting { state.compacting.insert(sid.into()); } else { state.compacting.remove(sid); }
                if waiting { state.wait_for.insert(sid.into()); } else { state.wait_for.remove(sid); }
                self.native_activity.insert(sid.into(), activity);
            }
        }
        let live: HashSet<_> = rows.iter().map(|row| row.id.clone()).collect();
        state.conversations.retain(|id, _| live.contains(id.split('\n').next().unwrap_or(id))); state.running.retain(|id, _| live.contains(id));
        state.compacting.retain(|id| live.contains(id)); state.wait_for.retain(|id| live.contains(id));
        self.native_activity.retain(|id, _| live.contains(id)); self.native_sessions.retain(|id, _| live.contains(id));
        self.native_pages.retain(|id, _| live.contains(id));
    }
}

pub fn install_client_hooks(registry: &mut ClientHookRegistry) -> bool {
    if registry.installed { return false; }
    registry.uninstall_hooks = Some(crate::packages::app_client::src::composables::useStoreHooks::install_store_hooks(&mut registry.hooks));
    registry.installed = true;
    true
}

pub fn start_kimi_client(registry: &mut ClientHookRegistry) -> bool {
    if registry.started || registry.runtime.is_none() { return false; }
    install_client_hooks(registry);
    registry.started = true; registry.released = false;
    true
}

pub fn release(registry: &mut ClientHookRegistry) {
    registry.released = true; registry.started = false;
    if let Some(mut runtime) = registry.runtime.take() {
        runtime.alive.store(false, std::sync::atomic::Ordering::Release);
        runtime.api.dispose(); runtime.sender.take();
        if let Some(uninstall) = registry.uninstall_hooks.take() { uninstall(&mut registry.hooks); }
        registry.events.schedule = None; registry.hooks.schedule = None;
        if let Some(worker) = runtime.worker.take() {
            if worker.join().is_err() { crate::apps::desktop::src::main::diagnostics::log::log_info("desktop client worker panicked during disposal"); }
        }
    }
    if let Some(uninstall) = registry.uninstall_hooks.take() { uninstall(&mut registry.hooks); }
    registry.installed = false;
    registry.native_sessions.clear(); registry.native_activity.clear(); registry.native_selection = None;
    registry.native_pages.clear(); registry.pending_connection = None; registry.requested_selection = None;
    registry.events = Default::default(); registry.hooks = Default::default();
    registry.mcp_auto_open = Default::default();
}

impl Drop for ClientHookRegistry { fn drop(&mut self) { release(self); } }

pub fn use_kimi_web_client(registry: &mut ClientHookRegistry) -> &mut ClientHookRegistry {
    install_client_hooks(registry);
    registry
}

impl Desktop {
    pub fn observe_native_client_message(&mut self, owner: &SessionMessageOwner, message: &BackendMsg) {
        if let BackendMsg::WsFrame(frame) = message {
            if frame.get("type").and_then(Value::as_str) == Some("client.connection") {
                if let Some(connected) = frame.get("connected").and_then(Value::as_bool) { self.client_root.connection_changed(connected); }
                return;
            }
        }
        if !self.client_root.started { return; }
        self.client_root.events.user_watching = self.window_focused && self.view_agent == "main";
        let host = self.sessions.iter().find(|session| session.id == owner.session_id).map(|session| session.host_id.clone()).filter(|host| !host.is_empty());
        match message {
            BackendMsg::WsFrame(frame) => {
                let sid = frame.get("session_id").and_then(Value::as_str).unwrap_or(&owner.session_id);
                let aid = frame.get("agent_id").and_then(Value::as_str).unwrap_or(&owner.agent_id);
                let host = frame.get("host_id").and_then(Value::as_str).or(host.as_deref());
                self.client_root.events.observe(sid, if aid.is_empty() { "main" } else { aid }, host, frame);
            }
            BackendMsg::AgentPage(aid, page) => { let mut page = page.clone(); page["type"] = json!("turns"); self.client_root.events.observe(&owner.session_id, aid, host.as_deref(), &page); }
            BackendMsg::ReconcilePage(page) => { let mut page = page.clone(); page["type"] = json!("turns"); self.client_root.events.observe(&owner.session_id, "main", host.as_deref(), &page); }
            BackendMsg::SideWsFrame(sid, aid, frame) => self.client_root.events.observe(sid, aid, host.as_deref(), frame),
            BackendMsg::SideClosed(aid) => { self.client_root.state.lock().unwrap_or_else(|error| error.into_inner()).closed_side_chats.insert((owner.session_id.clone(), aid.clone())); }
            _ => {}
        }
    }

    pub fn consume_native_client_event(&mut self, epoch: u64, kind: &str, sid: &str, payload: Value, cx: &mut Context<Self>) {
        if !self.client_root.started || epoch != self.client_root.epoch { return; }
        match kind {
            "uiPreferences" | "refreshPreferences" => self.ui_pref_refresh(cx),
            "configWarnings" => {
                let warnings = payload.as_array().into_iter().flatten().filter_map(|warning| Some((warning.get("domain").and_then(Value::as_str).map(str::to_string), warning.get("message").and_then(Value::as_str)?.to_string()))).collect::<Vec<_>>();
                self.push_config_warnings(&warnings);
            }
            "interaction" => {
                let info = ApprovalInfo { iid: payload.get("interactionId").and_then(Value::as_str).unwrap_or("").into(),
                    kind: if payload.get("type").and_then(Value::as_str) == Some("questionRequested") { "question".into() } else { "approval".into() },
                    summary: payload.get("summary").and_then(Value::as_str).unwrap_or("").into(), agent_id: payload.get("agentId").and_then(Value::as_str).unwrap_or("main").into(),
                    request: payload.get("request").cloned().unwrap_or(Value::Null) };
                self.notify_pending_arrival(&info);
            }
            "sessionDeleted" | "sessionArchived" => {
                self.sessions.retain(|session| session.id != sid); self.local_queue_by_session.remove(sid); self.session_events.sessions.remove(sid);
                self.clear_side_for_session(sid); self.forget_session_tasks(sid);
                self.unread.remove(sid); self.last_seen.remove(sid); self.pinned.retain(|id| id != sid);
                self.perm_explicit.remove(sid); self.perm_explicit_seq.remove(sid); self.perm_modes.remove(sid);
                if self.queue_action_pending.as_ref().is_some_and(|request| request.session_id == sid) { self.queue_action_pending = None; }
                if self.queue_editor.as_ref().is_some_and(|editor| editor.snapshot.session_id == sid) { self.queue_editor = None; }
                if self.removed_queue_backup.as_ref().is_some_and(|recovery| recovery.session_id == sid) { self.removed_queue_backup = None; }
                if kind == "sessionDeleted" {
                    self.input_drafts.retain(|scope, _| serde_json::from_str::<Value>(scope).ok().and_then(|value| value.get(1).and_then(Value::as_str).map(str::to_string)).as_deref() != Some(sid));
                    crate::packages::app_composer::src::runtime::createEditor::DesktopComposerEditor::discard_stashed_state(sid);
                    crate::packages::app_client::src::lib::composerAttachmentStore::composer_attachment_store().clear(sid);
                }
                self.save_ui_state(); self.ui_pref_note_pin(sid);
                if self.selected.as_deref() == Some(sid) {
                    self.selected = None; self.lines.clear(); self.view = json!({ "turns": [], "hasMore": false });
                    self.loaded = false; self.pending = None; self.is_running = false;
                    self.agents = vec!["main".into()]; self.agent_views.clear(); self.agent_loaded.clear(); self.view_agent = "main".into();
                    self.last_prompt_id = None; self.last_prompt_session = None; self.prediction = None; self.rating = None;
                    self.reset_session_transient(true);
                    if let Err(error) = self.cmd_tx.send(UiCmd::ClearSession) { self.push_operation_failure("leaveSession", &error.to_string(), Some(sid.into()), None, None); }
                }
            }
            "workspaceDeleted" => {
                for sid in payload.get("sessionIds").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                    self.consume_native_client_event(epoch, "sessionDeleted", sid, Value::Null, cx);
                }
            }
            "mcp" => {
                let frame = payload.get("frame").cloned().unwrap_or(Value::Null);
                let page = self.client_root.state.lock().unwrap_or_else(|error| error.into_inner()).conversations.get(sid).cloned();
                let turn = page.as_ref().and_then(|page| page.get("turns")).and_then(Value::as_array).and_then(|turns| turns.iter().find(|turn| turn.get("turn_id") == frame.get("turn_id")));
                let foreground = self.window_focused && self.selected.as_deref() == Some(sid) && self.view_agent == "main" && payload.get("allowOpen").and_then(Value::as_bool) == Some(true);
                let commands = self.cmd_tx.clone();
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_millis() as i64).unwrap_or(0);
                self.client_root.mcp_auto_open.on_frame(&frame, turn, foreground, true, now, &mut |url| commands.send(UiCmd::OpenBrowserUrl(url.into())).is_ok());
            }
            _ => self.push_operation_failure("clientEvent", &format!("Unknown client event: {kind}"), None, None, None),
        }
    }

    pub fn synchronize_native_client_state(&mut self) -> bool {
        if !self.client_root.started { return false; }
        let before = self.sessions.clone();
        let waiting = self.main_waitfor_waiting();
        self.client_root.synchronize(&mut self.sessions, self.selected.as_deref(), &self.view, self.is_running, self.compacting, waiting);
        let store = crate::packages::app_client::src::stores::prompt::shared_prompt_store();
        let mut store = store.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(sid) = &self.selected {
            let queue = self.queued_prompts.iter().map(|entry| {
                let mut raw = entry.raw.clone(); raw["promptId"] = json!(entry.id); raw
            }).collect();
            store.set_queue(sid, queue, &[]);
        }
        store.queued_by_session.retain(|sid, _| self.local_queue_by_session.contains_key(sid));
        for (sid, entries) in &self.local_queue_by_session {
            store.set_queued_entries(sid, entries.iter().map(|entry| json!({ "id": entry.id, "text": entry.text, "snapshot": entry.snapshot,
                "attachments": entry.attachments.iter().map(|file| json!({ "fileId": file.id, "name": file.name, "mediaType": file.media_type, "size": file.size })).collect::<Vec<_>>() })).collect());
        }
        before != self.sessions
    }

    pub fn submit_native_prompt(&mut self, command: UiCmd, snapshot: Option<Value>) -> Result<(), String> {
        self.synchronize_native_client_state();
        let origin = self.attachment_origin();
        let navigation = matches!(command, UiCmd::NewSessionWithText(..)).then(|| self.cmd_tx.begin_pipeline_navigation());
        let model = self.selected.as_deref().and_then(|id| self.sessions.iter().find(|session| session.id == id)).map(|session| session.model.clone())
            .filter(|model| !model.is_empty()).or_else(|| (!self.cc_default_model.is_empty()).then(|| self.cc_default_model.clone()));
        let recovery = if matches!(command, UiCmd::FlushLocalQueued(..)) { None } else { self.occupied_backup.clone() };
        let owner = self.cmd_tx.pipeline_owner(origin.session_id.as_deref());
        self.client_root.submit(NativePromptSubmission { command, snapshot, root: self.session_workspace_root(), origin, model,
            recovery, navigation, owner, input_generation: self.pipeline_input_generation, root_epoch: 0, request_id: 0 })
    }

    pub fn settle_native_prompt(&mut self, receipt: NativePromptReceipt, cx: &mut Context<Self>) {
        use super::usePromptPipeline::PipelineSendOutcome;
        if !self.client_root.started || receipt.root_epoch != self.client_root.epoch { return; }
        let sid = receipt.owner.session_id.clone();
        let ok = matches!(receipt.outcome, PipelineSendOutcome::Ok | PipelineSendOutcome::Queued);
        if let Some(entry_id) = receipt.queue_entry_id {
            self.settle_local_queue_flush(&entry_id, &sid, ok, receipt.error.as_deref().unwrap_or(""), receipt.failed_prompt);
            return;
        }
        if let Some(prompt_id) = receipt.prompt_id {
            if self.selected.as_deref() == Some(sid.as_str()) {
                self.last_prompt_id = Some(prompt_id); self.last_prompt_session = Some(sid.clone());
            }
        }
        if ok {
            if receipt.request_id == self.client_root.request_id { self.occupied_backup = None; }
            return;
        }
        let error = receipt.error.unwrap_or_else(|| "prompt stopped before acceptance".into());
        self.push_operation_failure("sendPrompt", &error, (!sid.is_empty()).then(|| sid.clone()), None, None);
        let Some(recovery) = receipt.recovery else { return; };
        let active = self.selected.as_deref() == Some(sid.as_str()) || self.selected.is_none() && receipt.origin.session_id.is_none();
        if active && receipt.owner.is_live() && receipt.request_id == self.client_root.request_id
            && self.pipeline_input_generation.wrapping_sub(receipt.input_generation) <= 1
            && self.input.read(cx).value().is_empty() && self.pending_attachments.is_empty() && self.pending_skills.is_empty() {
            self.starting = false; self.is_running = false;
            remove_queued_optimistic_line(&mut self.lines, recovery.opt_line.as_ref());
            self.input_refill_pending = Some(recovery.text); self.pending_attachments = recovery.attachments;
            self.pending_skills = recovery.skills; self.pending_inline_pills = recovery.pills;
            self.status = error;
        } else if !sid.is_empty() {
            self.enqueue_local_prompt(&sid, recovery.text, recovery.attachments, recovery.skills, recovery.pills, self.swarm_on, self.tower_on, recovery.opt_line);
            if let Some(entry) = self.local_queue_by_session.get_mut(&sid).and_then(|queue| queue.last_mut()) {
                entry.snapshot = receipt.snapshot; entry.flush_failures = MAX_LOCAL_QUEUE_FLUSH_FAILURES;
            }
        }
    }
}

fn execute_native_prompt(pipeline: &mut super::usePromptPipeline::PromptPipelineController, host: &mut super::usePromptPipeline::DesktopPromptPipelineHost, submission: NativePromptSubmission) -> NativePromptReceipt {
    use super::usePromptPipeline::*;
    let NativePromptSubmission { command, snapshot, root, origin, model, recovery, navigation, owner, input_generation, root_epoch, request_id } = submission;
    let mut owner = navigation.as_ref().map(|request| request.owner.clone()).unwrap_or(owner);
    let mut queue_entry_id = None;
    let mut receipt = NativePromptReceipt { root_epoch, input_generation, snapshot: snapshot.clone(), owner: owner.clone(), request_id, origin: origin.clone(), recovery, queue_entry_id: None,
        outcome: PipelineSendOutcome::Rejected, prompt_id: None, error: None, failed_prompt: false };
    let result = (|| -> Result<(String, PipelineSendOutcome), String> {
        let (sid, text, attachments, skills, swarm, tower, worktree, steer, goal) = match command {
            UiCmd::SendPrompt(sid, text, attachments, skills, swarm, tower) => (Some(sid), text, attachments, skills, swarm, tower, None, false, None),
            UiCmd::SteerNow(sid, text, attachments, skills, swarm, tower) => (Some(sid), text, attachments, skills, swarm, tower, None, true, None),
            UiCmd::FlushLocalQueued(entry, sid, text, attachments, skills, swarm, tower) => { queue_entry_id = Some(entry); (Some(sid), text, attachments, skills, swarm, tower, None, false, None) }
            UiCmd::GoalAndPrompt(sid, text, attachments, skills, swarm, tower, criterion) => { let objective = text.clone(); (Some(sid), text, attachments, skills, swarm, tower, None, false, Some((objective, criterion))) }
            UiCmd::NewSessionWithText(text, attachments, skills, swarm, tower, worktree) => (None, text, attachments, skills, swarm, tower, worktree, false, None),
            _ => return Err("unsupported prompt pipeline command".into()),
        };
        host.target_session = sid.clone(); host.model = model; host.next_prompt = queue_entry_id.clone();
        host.submit_options = json!({ "swarmMode": swarm, "attachmentHosts": attachments.iter().map(|attachment| attachment.origin.host_id.clone().unwrap_or_default()).collect::<Vec<_>>() });
        host.create_options = json!({});
        if let Some((branch, include, remote)) = worktree { host.create_options["worktree"] = json!({ "sourceBranch": branch, "includeLocalChanges": include, "useRemote": remote }); }
        let prompt_attachments = attachments.iter().map(|attachment| {
            let file_id = attachment.id.strip_prefix("s:").unwrap_or(&attachment.id);
            let session = attachment.id.starts_with("s:").then(|| attachment.origin.session_id.as_deref()).flatten();
            let entry = snapshot.as_ref().and_then(|snapshot| snapshot.get("attachments")).and_then(Value::as_array).into_iter().flatten()
                .find(|entry| entry.get("fileId").and_then(Value::as_str) == Some(file_id) && entry.get("sessionId").and_then(Value::as_str) == session);
            json!({ "fileId": file_id, "clientId": entry.and_then(|entry| entry.get("attId")).and_then(Value::as_str).unwrap_or(&attachment.id),
                "name": attachment.name, "mediaType": attachment.media_type, "size": attachment.size,
                "kind": if attachment.media_type.starts_with("image/") { "image" } else if attachment.media_type.starts_with("video/") { "video" } else { "file" }, "sessionId": session })
        }).collect();
        let prompt = PipelinePromptEnvelope { text, snapshot, attachments: prompt_attachments,
            skills: skills.into_iter().map(|(name, path, args)| PipelineSkillActivation { name, path: (!path.is_empty()).then_some(path), args: (!args.is_empty()).then_some(args) }).collect() };
        prepare_pipeline_prompt(&prompt)?;
        let created = sid.is_none();
        let sid = match sid {
            Some(sid) => sid,
            None => {
                let workspaces = host.api.call("listWorkspaces", &json!([]))?;
                apply_client_read("listWorkspaces", &json!([]), workspaces);
                let store = crate::packages::app_client::src::stores::workspaces::workspacesStore();
                let workspace = store.workspaces().into_iter().find(|workspace| workspace.root == root && workspace.hostId == origin.host_id.as_deref().unwrap_or(""));
                let workspace = match workspace {
                    Some(workspace) => workspace,
                    None => { let api = host.routing.device_api(origin.host_id.as_deref()).ok_or("draft workspace host unavailable")?;
                        let value = api.call("addWorkspace", &json!([{ "root": root }]))?;
                        let workspace = app_workspace_from_value(&value)?;
                        let mut list = store.workspaces(); list.push(workspace.clone()); store.set_workspaces(list); workspace }
                };
                host.target_workspace = Some(workspace.id.clone());
                let created = pipeline.create_draft_session(host, &workspace.id, false).map_err(|error| error.message)?.ok_or("workspace session creation returned no session")?;
                if let Some(request) = navigation {
                    owner = request.owner.clone(); owner.session_id = created.clone();
                    if owner.is_live() { host.commands.open_pipeline_session(request, &created).map_err(|error| error.to_string())?; }
                }
                created
            }
        };
        owner.session_id = sid.clone();
        if !created && !attachments.iter().all(|attachment| attachment.origin.host_id.as_deref().unwrap_or("") == crate::packages::app_client::src::stores::sessions::sessions_store_snapshot().sessions.iter().find(|session| session.id == sid).map(|session| session.hostId.as_str()).unwrap_or("")) {
            return Err("attachment owner does not match the prompt session".into());
        }
        {
            let mut state = host.state.lock().unwrap_or_else(|error| error.into_inner());
            state.failures.remove(&sid); state.last_submit.remove(&sid);
        }
        if host.tower_mode_enabled(&sid) != tower && !host.persist_session_profile(&sid, &json!({ "towerMode": tower }), true) {
            return Err("tower mode profile write failed".into());
        }
        if let Some((objective, criterion)) = goal {
            let mut profile = json!({ "goalObjective": objective, "planMode": false, "towerMode": false });
            if let Some(criterion) = criterion { profile["goalCompletionCriterion"] = json!(criterion); }
            if !host.persist_session_profile(&sid, &profile, false) { return Err("goal mode profile write failed".into()); }
            host.set_plan_mode(&sid, false); host.set_tower_mode(&sid, false); host.set_goal_mode(&sid, false);
        }
        let outcome = if steer {
            let queue = host.server_queue_ids(&sid);
            if !queue.is_empty() { host.steer_prompts_api(&sid, &queue).map_err(|error| error.message)?; }
            pipeline.run_steer_into_turn(host, &sid, &prompt, true)
        } else {
            let through_worktree_hold = created || pipeline.worktree_holds_prompts(host, &sid);
            pipeline.submit_prompt_internal(host, &sid, &prompt, &PipelineSubmitOpts { through_worktree_hold, delivery: Some("queue".into()), ..Default::default() })
        };
        if created && outcome != PipelineSendOutcome::Rejected {
            if let Err(error) = host.api.call("generateSessionTitle", &json!([sid, {}])) { host.push_operation_failure("generateSessionTitle", Some(&sid), &error); }
        }
        Ok((sid, outcome))
    })();
    receipt.owner = owner;
    receipt.queue_entry_id = queue_entry_id;
    match result {
        Ok((sid, outcome)) => {
            receipt.outcome = outcome;
            let mut state = host.state.lock().unwrap_or_else(|error| error.into_inner());
            if let Some(result) = state.last_submit.remove(&sid) {
                receipt.failed_prompt = result.status == "failed";
                receipt.prompt_id = result.prompt_id;
            }
            receipt.error = state.failures.remove(&sid);
            if outcome == PipelineSendOutcome::Rejected && receipt.error.is_none() { receipt.error = Some("prompt rejected before acceptance".into()); }
        }
        Err(error) => receipt.error = Some(error),
    }
    receipt
}

pub fn app_workspace_from_value(value: &Value) -> Result<crate::packages::app_core::src::api::types::AppWorkspace, String> {
    let string = |key| value.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let id = string("id"); if id.is_empty() { return Err("workspace response requires id".into()); }
    Ok(crate::packages::app_core::src::api::types::AppWorkspace { id, root: string("root"), hostId: string("hostId"), name: string("name"), kind: string("kind"),
        additionalDirs: value.get("additionalDirs").and_then(Value::as_array).into_iter().flatten().filter_map(|value| value.as_str().map(str::to_string)).collect(),
        lastOpenedAt: string("lastOpenedAt"), sessionCount: value.get("sessionCount").and_then(Value::as_f64).unwrap_or(0.0), clientKind: string("clientKind"),
        visibility: value.get("visibility").and_then(Value::as_array).into_iter().flatten().filter_map(|value| value.as_str().map(str::to_string)).collect() })
}

#[derive(Default)]
struct ClientReadGuard {
    sessions: Vec<crate::packages::app_core::src::api::types::AppSession>,
    workspaces: Vec<crate::packages::app_core::src::api::types::AppWorkspace>,
    teardowns: HashMap<String, u64>,
    connection: u64,
}

impl ClientReadGuard {
    fn capture() -> Self {
        use crate::packages::app_client::src::stores;
        let sessions = stores::sessions::sessions_store_snapshot().sessions;
        let permissions = stores::permissions::permissions_store();
        let permissions = permissions.lock().unwrap_or_else(|error| error.into_inner());
        let teardowns = sessions.iter().map(|session| (session.id.clone(), permissions.session_teardown_gen_for(&session.id))).collect();
        Self { sessions, teardowns, workspaces: stores::workspaces::workspacesStore().workspaces(),
            connection: stores::connection::shared_connection_store().lock().unwrap_or_else(|error| error.into_inner()).connection_generation }
    }

    fn session_current(&self, sid: &str) -> bool {
        use crate::packages::app_client::src::stores;
        let before = self.sessions.iter().find(|session| session.id == sid);
        let current = stores::sessions::sessions_store_snapshot();
        let after = current.sessions.iter().find(|session| session.id == sid);
        if before != after { return false; }
        let generation = stores::permissions::permissions_store().lock().unwrap_or_else(|error| error.into_inner()).session_teardown_gen_for(sid);
        generation == self.teardowns.get(sid).copied().unwrap_or(0)
    }

    fn connection_current(&self) -> bool {
        self.connection == crate::packages::app_client::src::stores::connection::shared_connection_store().lock().unwrap_or_else(|error| error.into_inner()).connection_generation
    }
}

fn read_client_value(host: &super::usePromptPipeline::DesktopPromptPipelineHost, method: &str, params: &Value) -> Result<Value, String> {
    if matches!(method, "@hostCatalog" | "@hostAccount") {
        let host_id = params.get(0).and_then(Value::as_str).filter(|id| !id.is_empty()).ok_or("host read requires hostId")?;
        let api = host.routing.device_api(Some(host_id)).ok_or("host is unavailable")?;
        if method == "@hostAccount" { return api.call("getAuth", &json!([])); }
        let models = api.call("listModels", &json!([]))?;
        let config = api.call("getConfig", &json!([]))?;
        let providers = api.call("listProviders", &json!([]))?;
        return Ok(json!({ "models": models, "providers": providers, "defaultModel": config.get("defaultModel") }));
    }
    host.api.call(method, params)
}

pub fn apply_client_read(method: &str, params: &Value, value: Value) {
    apply_client_read_guarded(method, params, value, &ClientReadGuard::capture());
}

fn apply_client_read_guarded(method: &str, params: &Value, value: Value, guard: &ClientReadGuard) {
    use crate::packages::app_client::src::stores::{models, sessions, workspaces, sessionList, hosts};
    if !guard.connection_current() { return; }
    let result: Result<(), String> = (|| {
        match method {
            "listWorkspaces" => {
                let values = value.as_array().ok_or("listWorkspaces: missing workspace array")?;
                let workspaces = values.iter().map(app_workspace_from_value).collect::<Result<Vec<_>, _>>()?;
                if guard.workspaces == workspaces::workspacesStore().workspaces() { workspaces::workspacesStore().set_workspaces(workspaces); }
            }
            "listModels" => models::models_store().set_models(value.as_array().cloned().ok_or("listModels: missing model array")?),
            "listProviders" => models::models_store().set_providers(value.as_array().cloned().ok_or("listProviders: missing provider array")?),
            "getSession" | "listSessions" => {
                let values = if method == "getSession" { vec![value] } else {
                    value.get("sessions").or_else(|| value.get("items")).and_then(Value::as_array).cloned().ok_or("listSessions: missing sessions")?
                };
                for value in values {
                    let session = super::usePromptPipeline::app_session_from_value(value)?;
                    let list = sessionList::shared_session_list_store();
                    let list = list.lock().unwrap_or_else(|error| error.into_inner());
                    if session.archived || list.tombstones.has_deleted_tombstone(&session.id) || list.tombstones.has_archive_tombstone(&session.id) { continue; }
                    drop(list);
                    if guard.session_current(&session.id) { sessions::upsert_session_sorted(session); }
                }
            }
            "listSkills" | "listSkillsForWorkspace" => {
                let target = params.get(0).and_then(Value::as_str).ok_or("listSkills: missing owner")?;
                let skills = value.as_array().or_else(|| value.get("skills").and_then(Value::as_array)).cloned().ok_or("listSkills: missing skills")?;
                if method == "listSkills" { models::models_store().set_skills_for_session(target, skills); }
                else { models::models_store().set_skills_for_workspace(target, skills); }
            }
            "@hostCatalog" | "@hostAccount" => {
                let host_id = params.get(0).and_then(Value::as_str).ok_or("host read requires hostId")?;
                let store = hosts::hosts_store();
                if !store.hosts().iter().any(|host| host.get("id").and_then(Value::as_str) == Some(host_id) && host.get("status").and_then(Value::as_str) == Some("ready")) { return Ok(()); }
                if method == "@hostCatalog" {
                    models::models_store().apply_host_catalog(host_id, value.get("models").and_then(Value::as_array).cloned().ok_or("host catalog requires models")?,
                        value.get("providers").and_then(Value::as_array).cloned().ok_or("host catalog requires providers")?, value.get("defaultModel").and_then(Value::as_str).map(str::to_string));
                } else {
                    let models_ready = value.get("modelsReady").and_then(Value::as_bool).unwrap_or(false);
                    let signed_in = value.get("managedProvider").and_then(|provider| provider.get("status")).and_then(Value::as_str) == Some("authenticated");
                    store.set_account(host_id, Some(if signed_in { hosts::HostAccount::SignedIn { models_ready } } else { hosts::HostAccount::SignedOut { models_ready } }));
                }
            }
            _ => return Err(format!("unhandled desktop client read: {method}")),
        }
        Ok(())
    })();
    if let Err(error) = result { crate::packages::app_client::src::stores::warnings::push_shared_operation_failure(method, &error, None); }
}

pub fn has_active_local_managed_work(
    active_sessions: &[Value],
) -> bool {
    active_sessions.iter().any(|s| {
        let is_local = s.get("hostId").and_then(Value::as_str).unwrap_or("").is_empty();
        let is_busy = s.get("busy").and_then(Value::as_bool).unwrap_or(false)
            || s.get("turnRunning").and_then(Value::as_bool).unwrap_or(false);
        is_local && is_busy
    })
}

pub fn load_more_flat_sessions(
    has_more: bool,
    next_token: Option<&str>,
    loading: bool,
) -> Option<String> {
    if loading || !has_more {
        return None;
    }
    next_token.filter(|t| !t.is_empty()).map(str::to_string)
}

pub fn mode_availability(
    config_models_count: usize,
    is_authenticated: bool,
    has_provider_key: bool,
) -> bool {
    config_models_count > 0 && (is_authenticated || has_provider_key)
}

pub fn recent_sessions_for_workspace<'a>(
    sessions: &'a [Value],
    workspace_id: &str,
    limit: usize,
) -> Vec<&'a Value> {
    let mut matching: Vec<&'a Value> = sessions
        .iter()
        .filter(|s| {
            s.get("workspaceId").and_then(Value::as_str) == Some(workspace_id)
                && !s.get("archived").and_then(Value::as_bool).unwrap_or(false)
        })
        .collect();
    matching.sort_by(|a, b| {
        let ta = a.get("updatedAt").and_then(Value::as_str).unwrap_or("");
        let tb = b.get("updatedAt").and_then(Value::as_str).unwrap_or("");
        tb.cmp(ta)
    });
    matching.into_iter().take(limit).collect()
}

pub fn takeover_external_session(
    session_id: &str,
    owner: Option<&str>,
) -> Value {
    serde_json::json!({
        "sessionId": session_id,
        "owner": owner,
        "action": "takeover",
    })
}

#[cfg(test)]
mod native_client_tests {
    use super::*;
    use super::super::deps::{HostRoutingControls, KimiWebApi};
    use super::super::usePromptPipeline::{DesktopPipelineState, DesktopPromptPipelineHost, PipelineSendOutcome, create_prompt_pipeline};
    use crate::packages::app_client::src::stores::{sessions, prompt, sessionList, permissions, workspaces};
    use std::sync::{Mutex, atomic::{AtomicBool, Ordering}};

    struct Api {
        calls: Mutex<Vec<(String, Value)>>,
        status: &'static str,
    }
    impl KimiWebApi for Api {
        fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
            self.calls.lock().unwrap().push((method.into(), params.clone()));
            match method {
                "submitPrompt" | "steerPrompt" => Ok(json!({ "status": self.status, "acceptedAs": if method == "steerPrompt" { "steer" } else { "queue" }, "promptId": params[1]["promptId"] })),
                "updateSession" => Ok(json!({ "session": { "id": params[0] }, "agent": { "towerMode": params[1].get("towerMode").and_then(Value::as_bool).unwrap_or(false), "planMode": false } })),
                "resolveSessionReferences" => Ok(params[0].clone()),
                "steerPrompts" => Ok(json!({ "steered": true, "promptIds": params[1] })),
                other => Err(format!("unexpected native client call: {other}")),
            }
        }
    }
    struct Routing(Arc<Api>);
    impl HostRoutingControls for Routing {
        fn device_api(&self, _: Option<&str>) -> Option<Arc<dyn KimiWebApi>> { Some(self.0.clone()) }
    }
    fn host(sid: &str, status: &'static str) -> (Arc<Api>, DesktopPromptPipelineHost) {
        sessions::upsert_session_sorted(AppSession { id: sid.into(), title: "native".into(), cwd: "/project".into(), ..Default::default() });
        let api = Arc::new(Api { calls: Mutex::new(vec![]), status });
        let (sender, _) = std::sync::mpsc::channel();
        let host = DesktopPromptPipelineHost::new(api.clone(), Arc::new(Routing(api.clone())), Arc::new(AtomicBool::new(true)),
            Arc::new(Mutex::new(DesktopPipelineState::default())), DesktopCommandSender::new(sender));
        (api, host)
    }
    fn submission(sid: &str, command: UiCmd) -> NativePromptSubmission {
        NativePromptSubmission { command, snapshot: None, root: "/project".into(), origin: AttachmentOrigin { session_id: Some(sid.into()), workspace_root: "/project".into(), channel: "main".into(), ..Default::default() },
            model: None, recovery: None, navigation: None, owner: SessionMessageOwner::new(sid, "main"), input_generation: 9, root_epoch: 7, request_id: 11 }
    }
    fn cleanup(sid: &str) {
        crate::packages::app_client::src::composables::useStoreHooks::forget_client_session(sid);
    }

    #[core::prelude::v1::test]
    fn native_queue_dispatch_submits_once_without_steering_or_aborting_running_turn() {
        let sid = "native-client-queue-dispatch";
        let (api, mut host) = host(sid, "queued");
        host.state.lock().unwrap().running.insert(sid.into(), true);
        let receipt = execute_native_prompt(&mut create_prompt_pipeline(), &mut host,
            submission(sid, UiCmd::FlushLocalQueued("stable-queue-id".into(), sid.into(), "排队消息甲".into(), vec![], vec![("review".into(), "/skills/review".into(), "--strict".into())], false, false)));
        assert_eq!(receipt.outcome, PipelineSendOutcome::Queued);
        assert_eq!(receipt.queue_entry_id.as_deref(), Some("stable-queue-id"));
        assert_eq!(receipt.prompt_id.as_deref(), Some("stable-queue-id"));
        assert_eq!((receipt.root_epoch, receipt.input_generation, receipt.request_id), (7, 9, 11));
        assert!(!receipt.failed_prompt);
        let calls = api.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "submitPrompt");
        assert_eq!(calls[0].1[1]["delivery"], "queue");
        assert_eq!(calls[0].1[1]["content"][0]["text"], "排队消息甲");
        assert_eq!(calls[0].1[1]["skills"][0]["args"], "--strict");
        drop(calls); cleanup(sid);
    }

    #[core::prelude::v1::test]
    fn native_dispatch_preserves_session_media_and_composer_metadata() {
        let sid = "native-client-media-snapshot";
        let (api, mut host) = host(sid, "queued");
        let file = UploadedFile { id: "s:image-one".into(), name: "截图.png".into(), media_type: "image/png".into(), size: 3,
            origin: AttachmentOrigin { session_id: Some(sid.into()), ..Default::default() } };
        let snapshot = crate::packages::app_composer::src::model::snapshot::ComposerDocumentSnapshot::new(
            crate::packages::app_composer::src::runtime::createEditor::text_to_doc_node("draft", &[]), vec![], vec![], vec![], vec![]).to_json();
        let mut input = submission(sid, UiCmd::SendPrompt(sid.into(), "actual text".into(), vec![file], vec![], false, false));
        input.snapshot = Some(snapshot);
        let receipt = execute_native_prompt(&mut create_prompt_pipeline(), &mut host, input);
        assert_eq!(receipt.outcome, PipelineSendOutcome::Queued);
        let calls = api.calls.lock().unwrap();
        let body = &calls.iter().find(|(method, _)| method == "submitPrompt").unwrap().1[1];
        assert_eq!(body["content"][1]["source"], json!({ "kind": "sessionMedia", "fileId": "image-one" }));
        assert_eq!(body["metadata"]["display_text"], "actual text");
        assert!(body["metadata"]["kimi_code_composer"]["doc"].is_object());
        drop(calls); cleanup(sid);
    }

    #[core::prelude::v1::test]
    fn native_goal_dispatch_persists_objective_and_criterion_before_submission() {
        let sid = "native-client-goal-dispatch";
        let (api, mut host) = host(sid, "queued");
        let receipt = execute_native_prompt(&mut create_prompt_pipeline(), &mut host,
            submission(sid, UiCmd::GoalAndPrompt(sid.into(), "objective".into(), vec![], vec![], false, false, Some("criterion".into()))));
        assert_eq!(receipt.outcome, PipelineSendOutcome::Queued);
        let calls = api.calls.lock().unwrap();
        assert_eq!(calls[0], ("updateSession".into(), json!([sid, { "goalObjective": "objective", "goalCompletionCriterion": "criterion", "planMode": false, "towerMode": false }])));
        assert_eq!(calls[1].0, "submitPrompt");
        assert!(calls[1].1[1].get("goalObjective").is_none());
        drop(calls); cleanup(sid);
    }

    #[core::prelude::v1::test]
    fn native_flush_reports_definitive_failure_for_identity_rotation() {
        let sid = "native-client-failed-flush";
        let (_, mut host) = host(sid, "failed");
        let receipt = execute_native_prompt(&mut create_prompt_pipeline(), &mut host,
            submission(sid, UiCmd::FlushLocalQueued("failed-id".into(), sid.into(), "keep".into(), vec![], vec![], false, false)));
        assert_eq!(receipt.outcome, PipelineSendOutcome::Rejected);
        assert!(receipt.failed_prompt);
        assert_eq!(receipt.prompt_id.as_deref(), Some("failed-id"));
        assert!(prompt::shared_prompt_store().lock().unwrap().optimistic_messages_by_session.get(sid).is_none_or(Vec::is_empty));
        cleanup(sid);
    }

    #[core::prelude::v1::test]
    fn native_disposed_dispatch_does_not_call_the_api() {
        let sid = "native-client-disposed-prompt";
        let (api, mut host) = host(sid, "queued");
        host.alive.store(false, Ordering::Release);
        let receipt = execute_native_prompt(&mut create_prompt_pipeline(), &mut host,
            submission(sid, UiCmd::SendPrompt(sid.into(), "retained".into(), vec![], vec![], false, false)));
        assert_eq!(receipt.outcome, PipelineSendOutcome::Rejected);
        assert!(api.calls.lock().unwrap().is_empty());
        cleanup(sid);
    }

    #[core::prelude::v1::test]
    fn native_read_guards_preserve_events_and_deleted_tombstones() {
        let sid = "native-client-read-guard";
        sessions::upsert_session_sorted(AppSession { id: sid.into(), title: "before".into(), ..Default::default() });
        let guard = ClientReadGuard::capture();
        sessions::update_session(sid, |current| { let mut next = current.clone(); next.title = "event".into(); next });
        apply_client_read_guarded("getSession", &json!([sid]), json!({ "id": sid, "title": "stale" }), &guard);
        assert_eq!(sessions::sessions_store_snapshot().sessions.iter().find(|session| session.id == sid).unwrap().title, "event");
        let guard = ClientReadGuard::capture();
        sessionList::shared_session_list_store().lock().unwrap().note_session_deleted(sid);
        cleanup(sid);
        apply_client_read_guarded("listSessions", &json!([{}]), json!({ "items": [{ "id": sid, "title": "resurrect" }] }), &guard);
        assert!(!sessions::sessions_store_snapshot().sessions.iter().any(|session| session.id == sid));
    }

    #[core::prelude::v1::test]
    fn native_shared_session_changes_project_back_without_overwriting_fresh_turns() {
        let sid = "native-client-bidirectional";
        let mut root = ClientHookRegistry { started: true, ..Default::default() };
        let mut rows = vec![SessionRow { id: sid.into(), title: "native".into(), ..Default::default() }];
        let page = json!({ "turns": [], "hasMore": false });
        root.synchronize(&mut rows, Some(sid), &page, false, false, false);
        sessions::update_session(sid, |current| { let mut next = current.clone(); next.title = "shared".into(); next });
        root.state.lock().unwrap().conversations.insert(sid.into(), json!({ "turns": [{ "turn_id": "fresh", "status": "running" }] }));
        root.synchronize(&mut rows, Some(sid), &page, false, false, false);
        assert_eq!(rows.iter().find(|row| row.id == sid).unwrap().title, "shared");
        assert_eq!(root.state.lock().unwrap().conversations[sid]["turns"][0]["turn_id"], "fresh");
        rows.iter_mut().find(|row| row.id == sid).unwrap().title = "native edit".into();
        root.synchronize(&mut rows, Some(sid), &page, false, false, false);
        assert_eq!(sessions::sessions_store_snapshot().sessions.iter().find(|session| session.id == sid).unwrap().title, "native edit");
        release(&mut root); assert!(!root.started); assert!(root.released); cleanup(sid);
    }
}
