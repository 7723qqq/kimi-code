//! Worktree/session view helpers and misc normalizers
//! (renderer/lib/sessionWorktree.ts, app-core/src/lib/*).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::prelude::*;

pub fn wt_step_label(locale: Locale, kind: &str, state: &str, step_ref: Option<&str>) -> String {
    let has_ref = step_ref.map(|s| !s.is_empty()).unwrap_or(false);
    let text: &str = match locale {
        Locale::Zh => match (kind, state, has_ref) {
            ("prune", "pending", _) => "清理失效的工作树记录",
            ("prune", "running", _) => "正在清理失效的工作树记录",
            ("prune", "done", _) => "已清理失效的工作树记录",
            ("prune", "failed", _) => "清理失效的工作树记录失败",
            ("prune", "timedOut", _) => "清理失效的工作树记录失败",
            ("prune", "stopped", _) => "已终止清理失效的工作树记录",
            ("prune", "skipped", _) => "已跳过清理失效的工作树记录",
            ("fetch", "pending", true) => "拉取 {ref}",
            ("fetch", "running", true) => "正在拉取 {ref}",
            ("fetch", "done", true) => "已拉取 {ref}",
            ("fetch", "failed", true) => "拉取 {ref} 失败",
            ("fetch", "timedOut", true) => "拉取 {ref} 超时",
            ("fetch", "stopped", true) => "已终止拉取 {ref}",
            ("fetch", "skipped", true) => "已跳过拉取 {ref}",
            ("fetch", "pending", false) => "拉取远端",
            ("fetch", "running", false) => "正在拉取远端",
            ("fetch", "done", false) => "已拉取远端",
            ("fetch", "failed", false) => "拉取远端失败",
            ("fetch", "timedOut", false) => "拉取远端超时",
            ("fetch", "stopped", false) => "已终止拉取远端",
            ("fetch", "skipped", false) => "已跳过拉取远端",
            ("create", "pending", true) => "创建工作树",
            ("create", "running", true) => "正在基于 {ref} 创建工作树",
            ("create", "done", true) => "已基于 {ref} 创建工作树",
            ("create", "failed", true) => "创建工作树失败",
            ("create", "timedOut", true) => "创建工作树失败",
            ("create", "stopped", true) => "已终止创建工作树",
            ("create", "skipped", true) => "已跳过创建工作树",
            ("create", _, false) => match state {
                "pending" => "创建工作树",
                "running" => "正在创建工作树",
                "done" => "已创建工作树",
                "stopped" => "已终止创建工作树",
                "skipped" => "已跳过创建工作树",
                _ => "创建工作树失败",
            },
            ("changes", "pending", _) => "带入本地未提交的改动",
            ("changes", "running", _) => "正在带入本地未提交的改动",
            ("changes", "done", _) => "已带入本地未提交的改动",
            ("changes", "failed", _) => "带入本地改动失败",
            ("changes", "timedOut", _) => "带入本地改动失败",
            ("changes", "stopped", _) => "已终止带入本地改动",
            ("changes", "skipped", _) => "已跳过带入本地改动",
            ("include", "pending", _) => "复制 .worktreeinclude 列出的文件",
            ("include", "running", _) => "正在复制 .worktreeinclude 列出的文件",
            ("include", "done", _) => "已复制 .worktreeinclude 列出的文件",
            ("include", "failed", _) => "复制 .worktreeinclude 列出的文件失败",
            ("include", "timedOut", _) => "复制 .worktreeinclude 列出的文件失败",
            ("include", "stopped", _) => "已终止复制 .worktreeinclude 列出的文件",
            ("include", "skipped", _) => "已跳过复制 .worktreeinclude 列出的文件",
            _ => kind,
        },
        Locale::En => match (kind, state, has_ref) {
            ("prune", "pending", _) => "Clean up invalid Worktree record",
            ("prune", "running", _) => "Cleaning up invalid Worktree record",
            ("prune", "done", _) => "Invalid Worktree record cleaned up",
            ("prune", "failed", _) => "Failed to clean up the invalid Worktree record",
            ("prune", "timedOut", _) => "Failed to clean up the invalid Worktree record",
            ("prune", "stopped", _) => "Stopped cleaning up the invalid Worktree record",
            ("prune", "skipped", _) => "Skipped cleaning up the invalid Worktree record",
            ("fetch", "pending", true) => "Fetch {ref}",
            ("fetch", "running", true) => "Fetching {ref}",
            ("fetch", "done", true) => "Fetched {ref}",
            ("fetch", "failed", true) => "Failed to fetch {ref}",
            ("fetch", "timedOut", true) => "Fetching {ref} timed out",
            ("fetch", "stopped", true) => "Stopped fetching {ref}",
            ("fetch", "skipped", true) => "Skipped fetching {ref}",
            ("fetch", "pending", false) => "Fetch the remote",
            ("fetch", "running", false) => "Fetching the remote",
            ("fetch", "done", false) => "Fetched the remote",
            ("fetch", "failed", false) => "Failed to fetch the remote",
            ("fetch", "timedOut", false) => "Fetching the remote timed out",
            ("fetch", "stopped", false) => "Stopped fetching the remote",
            ("fetch", "skipped", false) => "Skipped fetching the remote",
            ("create", "pending", true) => "Create Worktree",
            ("create", "running", true) => "Creating Worktree from {ref}",
            ("create", "done", true) => "Worktree created from {ref}",
            ("create", "failed", true) => "Worktree creation failed",
            ("create", "timedOut", true) => "Worktree creation failed",
            ("create", "stopped", true) => "Worktree creation stopped",
            ("create", "skipped", true) => "Worktree creation skipped",
            ("create", _, false) => match state {
                "pending" => "Create Worktree",
                "running" => "Creating Worktree",
                "done" => "Worktree created",
                "stopped" => "Worktree creation stopped",
                "skipped" => "Worktree creation skipped",
                _ => "Worktree creation failed",
            },
            ("changes", "pending", _) => "Include local uncommitted changes",
            ("changes", "running", _) => "Including local uncommitted changes",
            ("changes", "done", _) => "Local uncommitted changes included",
            ("changes", "failed", _) => "Failed to include local changes",
            ("changes", "timedOut", _) => "Failed to include local changes",
            ("changes", "stopped", _) => "Stopped including local changes",
            ("changes", "skipped", _) => "Skipped including local changes",
            ("include", "pending", _) => "Copy files listed in .worktreeinclude",
            ("include", "running", _) => "Copying files listed in .worktreeinclude",
            ("include", "done", _) => "Files listed in .worktreeinclude copied",
            ("include", "failed", _) => "Failed to copy files listed in .worktreeinclude",
            ("include", "timedOut", _) => "Failed to copy files listed in .worktreeinclude",
            ("include", "stopped", _) => "Stopped copying files listed in .worktreeinclude",
            ("include", "skipped", _) => "Skipped copying files listed in .worktreeinclude",
            _ => kind,
        },
    };
    match step_ref {
        Some(r) if !r.is_empty() => text.replace("{ref}", r),
        _ => text.to_string(),
    }
}

pub struct WtStepView {
    pub tone: String,
    pub label: String,
    pub command: Option<String>,
    pub output: Option<String>,
}

pub struct WtBlockView {
    pub title: String,
    pub meta: Option<String>,
    pub note: Option<String>,
    pub steps: Vec<WtStepView>,
    pub expandable: bool,
    pub default_open: bool,
}

pub fn wt_setup_of(wt: &Value) -> Option<&Value> {
    wt.get("setup")
}

pub fn wt_card_kind(wt: &Value) -> Option<&'static str> {
    let setup = wt_setup_of(wt)?;
    let status = setup.get("status").and_then(Value::as_str).unwrap_or("");
    match status {
        "running" | "local" => None,
        "failed" => {
            let kind = setup
                .get("failure")
                .and_then(|f| f.get("kind"))
                .and_then(Value::as_str)
                .unwrap_or("");
            Some(match kind {
                "fetch_failed" => "fetchFailed",
                "fetch_timeout" => "fetchTimeout",
                "conflict" => "conflict",
                "disk_full" => "diskFull",
                _ => "createFailed",
            })
        }
        "stopped" => Some("stopped"),
        "ready" => {
            if wt.get("missing").and_then(Value::as_bool) == Some(true) {
                if wt.get("branch_missing").and_then(Value::as_bool) == Some(true) {
                    Some("missingBranchGone")
                } else {
                    Some("missing")
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn wt_block_view(wt: &Value, locale: Locale) -> Option<WtBlockView> {
    let setup = wt_setup_of(wt)?;
    let status = setup.get("status").and_then(Value::as_str).unwrap_or("");
    let failure_kind = setup
        .get("failure")
        .and_then(|f| f.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let title_key = match status {
        "running" => "wt.block_creating",
        "ready" => "wt.block_created",
        "stopped" => "wt.block_stopped",
        "local" => "wt.block_local",
        "failed" => match failure_kind {
            "fetch_failed" => "wt.block_fetch_failed",
            "fetch_timeout" => "wt.block_fetch_timeout",
            "conflict" => "wt.block_conflict",
            _ => "wt.block_create_failed",
        },
        _ => "wt.block_create_failed",
    };
    let steps_arr = setup
        .get("steps")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let steps: Vec<WtStepView> = steps_arr
        .iter()
        .map(|step| {
            let kind = step.get("kind").and_then(Value::as_str).unwrap_or("");
            let raw_state = step.get("state").and_then(Value::as_str).unwrap_or("");
            let timed_out = step.get("timed_out").and_then(Value::as_bool) == Some(true);
            let label_state = if raw_state == "failed" && timed_out {
                "timedOut"
            } else {
                raw_state
            };
            let step_ref = step.get("ref").and_then(Value::as_str);
            let command = step
                .get("command")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            let output = step
                .get("output")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim_end().to_string());
            WtStepView {
                tone: raw_state.to_string(),
                label: wt_step_label(locale, kind, label_state, step_ref),
                command,
                output,
            }
        })
        .collect();
    let any_running = steps_arr
        .iter()
        .any(|s| s.get("state").and_then(Value::as_str) == Some("running"));
    let commands_ran = setup.get("commands_ran").and_then(Value::as_i64).unwrap_or(0)
        + if any_running { 1 } else { 0 };
    let meta = if commands_ran == 0 {
        None
    } else {
        Some(
            t(locale, "wt.block_commands")
                .replace("{n}", &commands_ran.to_string()),
        )
    };
    let note = if wt.get("included_local_changes").and_then(Value::as_bool) == Some(true) {
        Some(t(locale, "wt.block_included").to_string())
    } else {
        None
    };
    Some(WtBlockView {
        title: t(locale, title_key).to_string(),
        meta,
        note,
        expandable: !steps.is_empty(),
        default_open: status == "running" || status == "failed",
        steps,
    })
}

pub struct WtCardAction {
    pub id: String,
    pub label: String,
    pub primary: bool,
}

pub struct WtCardView {
    pub title: String,
    pub body: Option<String>,
    pub files: Vec<String>,
    pub command: Option<String>,
    pub output: Option<String>,
    pub actions: Vec<WtCardAction>,
    pub spin: bool,
    pub key: String,
}

pub fn wt_action(id: &str, label: String) -> WtCardAction {
    WtCardAction {
        id: id.to_string(),
        label,
        primary: false,
    }
}

pub fn wt_with_primary(mut actions: Vec<WtCardAction>) -> Vec<WtCardAction> {
    if let Some(last) = actions.last_mut() {
        last.primary = true;
    }
    actions
}

pub fn wt_card_view(wt: &Value, locale: Locale) -> Option<WtCardView> {
    let setup = wt_setup_of(wt)?;
    let status = setup.get("status").and_then(Value::as_str).unwrap_or("");
    let purpose = setup.get("purpose").and_then(Value::as_str).unwrap_or("");
    let branch = wt.get("branch").and_then(Value::as_str).unwrap_or("").to_string();
    let path_none = wt.get("path").and_then(Value::as_str).is_none();
    let steps_arr = setup
        .get("steps")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let failure = setup.get("failure").cloned().unwrap_or(Value::Null);
    let failure_kind = failure.get("kind").and_then(Value::as_str).unwrap_or("");
    let txt = |key: &str| t(locale, key).to_string();
    let retry = |locale: Locale| WtCardAction {
        id: "retry".to_string(),
        label: t(locale, "wt.action_retry").to_string(),
        primary: false,
    };
    let use_local = |locale: Locale| WtCardAction {
        id: "useLocal".to_string(),
        label: t(locale, "wt.action_use_local").to_string(),
        primary: false,
    };
    let empty = WtCardView {
        title: String::new(),
        body: None,
        files: Vec::new(),
        command: None,
        output: None,
        actions: Vec::new(),
        spin: false,
        key: String::new(),
    };
    if purpose == "recreate" {
        if status == "running" {
            let current = steps_arr.iter().find(|s| {
                s.get("state").and_then(Value::as_str) == Some("running")
            });
            let creating = steps_arr.iter().any(|s| {
                s.get("kind").and_then(Value::as_str) == Some("create")
                    && s.get("state").and_then(Value::as_str) != Some("pending")
            });
            let mut view = empty;
            view.key = "recreating".to_string();
            view.spin = true;
            view.title = if !creating {
                txt("wt.invalid_cleaning_title")
            } else if branch.is_empty() {
                txt("wt.invalid_recreating_title_plain")
            } else {
                txt("wt.invalid_recreating_title").replace("{branch}", &branch)
            };
            view.command = current
                .and_then(|s| s.get("command"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            view.actions = vec![wt_action("stop", txt("wt.action_stop"))];
            return Some(view);
        }
        if status == "failed" && path_none {
            let failed = steps_arr
                .iter()
                .find(|s| s.get("state").and_then(Value::as_str) == Some("failed"))
                .or_else(|| {
                    steps_arr
                        .iter()
                        .find(|s| s.get("state").and_then(Value::as_str) == Some("stopped"))
                });
            let mut parts: Vec<String> = Vec::new();
            if let Some(f) = failed {
                if let Some(c) = f.get("command").and_then(Value::as_str) {
                    if !c.is_empty() {
                        parts.push(c.to_string());
                    }
                }
                if let Some(o) = f.get("output").and_then(Value::as_str) {
                    let trimmed = o.trim_end();
                    if !trimmed.is_empty() {
                        parts.push(trimmed.to_string());
                    }
                }
            }
            let disk_full = failure_kind == "disk_full";
            let mut view = empty;
            view.key = "recreate-failed".to_string();
            view.title = txt("wt.invalid_failed_title");
            view.body = Some(txt(if disk_full {
                "wt.invalid_disk_full_body"
            } else {
                "wt.invalid_failed_body"
            }));
            view.output = if parts.is_empty() {
                None
            } else {
                Some(parts.join("\n"))
            };
            let mut actions: Vec<WtCardAction> = Vec::new();
            if view.output.is_some() {
                actions.push(wt_action("viewOutput", txt("wt.action_view_output")));
            }
            if disk_full {
                actions.push(wt_action("manage", txt("wt.action_manage")));
            }
            actions.push(use_local(locale));
            actions.push(retry(locale));
            view.actions = wt_with_primary(actions);
            return Some(view);
        }
        if status == "stopped" && path_none {
            let mut view = empty;
            view.key = "recreate-stopped".to_string();
            view.title = txt("wt.invalid_stopped_title");
            view.body = Some(txt("wt.invalid_stopped_body"));
            view.actions = wt_with_primary(vec![use_local(locale), retry(locale)]);
            return Some(view);
        }
    }
    match wt_card_kind(wt) {
        Some("missingBranchGone") => {
            let mut view = empty;
            view.key = "branch-gone".to_string();
            view.title = txt("wt.invalid_missing_title");
            view.body = Some(if branch.is_empty() {
                txt("wt.invalid_missing_body_plain")
            } else {
                txt("wt.invalid_branch_gone_body").replace("{branch}", &branch)
            });
            view.actions = wt_with_primary(vec![use_local(locale)]);
            return Some(view);
        }
        Some("missing") => {
            let mut view = empty;
            view.key = "missing".to_string();
            view.title = txt("wt.invalid_missing_title");
            view.body = Some(if branch.is_empty() {
                txt("wt.invalid_missing_body_plain")
            } else {
                txt("wt.invalid_missing_body").replace("{branch}", &branch)
            });
            view.actions = wt_with_primary(vec![
                use_local(locale),
                wt_action("recreate", txt("wt.action_recreate")),
            ]);
            return Some(view);
        }
        _ => {}
    }
    let kind = wt_card_kind(wt)?;
    if purpose == "recreate" {
        return None;
    }
    let source_branch = setup
        .get("request")
        .and_then(|r| r.get("source_branch"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let create_from_local = wt_action(
        "createFromLocal",
        txt("wt.action_create_from_local").replace("{branch}", &source_branch),
    );
    let mut view = empty;
    view.key = kind.to_string();
    match kind {
        "fetchFailed" => {
            view.title = txt("wt.card_fetch_failed_title");
            view.body = Some(txt("wt.card_fetch_failed_body"));
            view.actions = wt_with_primary(vec![create_from_local, retry(locale)]);
        }
        "fetchTimeout" => {
            let seconds = failure
                .get("timeout_seconds")
                .and_then(Value::as_i64)
                .unwrap_or(30);
            view.title = txt("wt.card_fetch_timeout_title");
            view.body = Some(
                txt("wt.card_fetch_timeout_body").replace("{seconds}", &seconds.to_string()),
            );
            view.actions = wt_with_primary(vec![create_from_local, retry(locale)]);
        }
        "conflict" => {
            let remote_ref = failure
                .get("remote_ref")
                .and_then(Value::as_str)
                .map(|s| s.to_string())
                .or_else(|| {
                    steps_arr
                        .iter()
                        .find(|s| s.get("kind").and_then(Value::as_str) == Some("fetch"))
                        .and_then(|s| s.get("ref"))
                        .and_then(Value::as_str)
                        .map(|s| s.to_string())
                })
                .or_else(|| {
                    if wt.get("base").and_then(|b| b.get("remote")).and_then(Value::as_bool)
                        == Some(true)
                    {
                        wt.get("base")
                            .and_then(|b| b.get("ref"))
                            .and_then(Value::as_str)
                            .map(|s| s.to_string())
                    } else {
                        None
                    }
                });
            view.title = txt("wt.card_conflict_title");
            view.body = Some(match remote_ref {
                Some(r) => txt("wt.card_conflict_body").replace("{ref}", &r),
                None => txt("wt.card_conflict_body_plain"),
            });
            view.files = failure
                .get("conflict_files")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            view.actions = wt_with_primary(vec![
                wt_action("createFromRemote", txt("wt.action_create_from_remote")),
                create_from_local,
            ]);
        }
        "diskFull" => {
            view.title = txt("wt.card_create_failed_title");
            view.body = Some(txt("wt.card_disk_full_body"));
            view.actions = wt_with_primary(vec![
                wt_action("manage", txt("wt.action_manage")),
                use_local(locale),
                retry(locale),
            ]);
        }
        "stopped" => {
            let stopped_step = setup
                .get("stopped_step")
                .and_then(Value::as_str)
                .unwrap_or("");
            view.title = txt("wt.card_stopped_title");
            view.body = Some(txt("wt.card_stopped_body"));
            view.actions = if stopped_step == "fetch" {
                wt_with_primary(vec![create_from_local, retry(locale)])
            } else {
                wt_with_primary(vec![use_local(locale), retry(locale)])
            };
        }
        _ => {
            view.title = txt("wt.card_create_failed_title");
            view.body = Some(txt("wt.card_create_failed_body"));
            view.actions = wt_with_primary(vec![use_local(locale), retry(locale)]);
        }
    }
    Some(view)
}



use crate::packages::app_components::src::worktree::createCardActions::CreateCardActionId;
use crate::packages::app_core::src::api::types::{
    AppSessionWorktree, AppWorktreeSetup, AppWorktreeSetupStep,
};

pub const CREATE_FETCH_TIMEOUT_SECONDS: f64 = 30.0;

#[derive(Clone, Debug, PartialEq)]
pub struct CreateStepView {
    pub key: String,
    pub kind: String,
    pub tone: String,
    pub label: String,
    pub command: Option<String>,
    pub output: Option<String>,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateBlockView {
    pub title: String,
    pub meta: Option<String>,
    pub note: Option<String>,
    pub steps: Vec<CreateStepView>,
    pub expandable: bool,
    pub default_open: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateCardAction {
    pub id: CreateCardActionId,
    pub label: String,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateCardView {
    pub kind: Option<String>,
    pub phase: Option<String>,
    pub title: String,
    pub body: Option<String>,
    pub files: Vec<String>,
    pub command: Option<String>,
    pub output: Option<String>,
    pub actions: Vec<CreateCardAction>,
}

fn setup_status(setup: &AppWorktreeSetup) -> &str {
    setup.status.as_str().unwrap_or("")
}

fn failure_kind(setup: &AppWorktreeSetup) -> &str {
    setup.failure.kind.as_str().unwrap_or("")
}

fn tr(locale: Locale, key: &str, params: &[(&str, String)]) -> String {
    let mut text = t(locale, key).to_string();
    for (name, value) in params {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

fn is_recreate_run(setup: &AppWorktreeSetup) -> bool {
    setup.purpose == "recreate"
}

pub fn create_step_label(step: &AppWorktreeSetupStep, locale: Locale) -> String {
    let state = if step.state == "failed" && step.timedOut {
        "timedOut"
    } else {
        step.state.as_str()
    };
    let has_ref = !step.r#ref.is_empty();
    if step.kind == "fetch" {
        return if has_ref {
            tr(locale, &format!("worktreeCreate.step.fetch.{state}"), &[("ref", step.r#ref.clone())])
        } else {
            t(locale, &format!("worktreeCreate.step.fetchPlain.{state}")).to_string()
        };
    }
    if step.kind == "create" {
        return if has_ref {
            tr(locale, &format!("worktreeCreate.step.create.{state}"), &[("ref", step.r#ref.clone())])
        } else {
            t(locale, &format!("worktreeCreate.step.createPlain.{state}")).to_string()
        };
    }
    t(locale, &format!("worktreeCreate.step.{}.{state}", step.kind)).to_string()
}

fn block_title_key(setup: &AppWorktreeSetup) -> &'static str {
    match setup_status(setup) {
        "running" => "creating",
        "ready" => "created",
        "stopped" => "stopped",
        "local" => "local",
        "failed" => match failure_kind(setup) {
            "fetch_failed" => "fetchFailed",
            "fetch_timeout" => "fetchTimeout",
            "conflict" => "conflict",
            _ => "createFailed",
        },
        _ => "createFailed",
    }
}

fn static_block_view(setup: &AppWorktreeSetup, locale: Locale) -> CreateBlockView {
    CreateBlockView {
        title: t(
            locale,
            if setup_status(setup) == "local" {
                "worktreeCreate.block.local"
            } else {
                "worktreeCreate.block.created"
            },
        )
        .to_string(),
        meta: None,
        note: None,
        steps: Vec::new(),
        expandable: false,
        default_open: false,
    }
}

pub fn create_block_view(
    worktree: &AppSessionWorktree,
    locale: Locale,
    original: Option<&AppSessionWorktree>,
) -> CreateBlockView {
    let setup = &worktree.setup;
    if is_recreate_run(setup) {
        if setup_status(setup) == "local"
            || original.is_none()
            || original.is_some_and(|original| is_recreate_run(&original.setup))
        {
            return static_block_view(setup, locale);
        }
        return create_block_view(original.unwrap(), locale, None);
    }
    let steps: Vec<CreateStepView> = setup
        .steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let next = setup.steps.get(index + 1);
            let command = (!step.command.is_empty()).then(|| step.command.clone());
            let output = (!step.output.trim().is_empty()).then(|| step.output.trim_end().to_string());
            CreateStepView {
                key: format!("{index}:{}", step.kind),
                kind: step.kind.clone(),
                tone: step.state.clone(),
                label: create_step_label(step, locale),
                command,
                output,
                connected: next.is_some_and(|next| next.state != "pending"),
            }
        })
        .collect();
    let commands = setup.commandsRan
        + if setup.steps.iter().any(|step| step.state == "running") { 1.0 } else { 0.0 };
    let meta = if commands == 0.0 {
        None
    } else {
        Some(tr(
            locale,
            "worktreeCreate.block.commandsRan",
            &[("n", format_num(commands))],
        ))
    };
    CreateBlockView {
        title: t(locale, &format!("worktreeCreate.block.{}", block_title_key(setup))).to_string(),
        meta,
        note: worktree
            .includedLocalChanges
            .then(|| t(locale, "worktreeCreate.block.includedLocalChanges").to_string()),
        expandable: !steps.is_empty(),
        default_open: setup_status(setup) == "running" || setup_status(setup) == "failed",
        steps,
    }
}

fn format_num(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        value.to_string()
    }
}

fn typed_card_kind(worktree: &AppSessionWorktree) -> Option<&'static str> {
    match setup_status(&worktree.setup) {
        "running" | "local" => None,
        "failed" => Some(match failure_kind(&worktree.setup) {
            "fetch_failed" => "fetchFailed",
            "fetch_timeout" => "fetchTimeout",
            "conflict" => "conflict",
            "disk_full" => "diskFull",
            _ => "createFailed",
        }),
        "stopped" => Some("stopped"),
        "ready" => {
            if !worktree.missing {
                None
            } else if worktree.branchMissing {
                Some("missingBranchGone")
            } else {
                Some("missing")
            }
        }
        _ => None,
    }
}

fn action(id: CreateCardActionId, label: String) -> CreateCardAction {
    CreateCardAction { id, label, primary: false }
}

fn with_primary(mut actions: Vec<CreateCardAction>) -> Vec<CreateCardAction> {
    if let Some(last) = actions.last_mut() {
        last.primary = true;
    }
    actions
}

fn failed_step_of(setup: &AppWorktreeSetup) -> Option<&AppWorktreeSetupStep> {
    setup
        .steps
        .iter()
        .find(|step| step.state == "failed")
        .or_else(|| setup.steps.iter().find(|step| step.state == "stopped"))
}

fn remote_ref_of(worktree: &AppSessionWorktree) -> Option<String> {
    let setup = &worktree.setup;
    if !setup.failure.remoteRef.is_empty() {
        return Some(setup.failure.remoteRef.clone());
    }
    if let Some(step) = setup
        .steps
        .iter()
        .find(|step| step.kind == "fetch" && !step.r#ref.is_empty())
    {
        return Some(step.r#ref.clone());
    }
    if worktree.base.remote && !worktree.base.r#ref.is_empty() {
        return Some(worktree.base.r#ref.clone());
    }
    None
}

pub fn create_invalid_card_view(
    worktree: Option<&AppSessionWorktree>,
    locale: Locale,
) -> Option<CreateCardView> {
    let worktree = worktree?;
    let setup = &worktree.setup;
    let branch = (!worktree.branch.is_empty()).then_some(worktree.branch.as_str());
    let use_local = action(
        CreateCardActionId::UseLocal,
        t(locale, "worktreeCreate.action.useLocal").to_string(),
    );
    let retry = action(
        CreateCardActionId::Retry,
        t(locale, "worktreeCreate.action.retry").to_string(),
    );
    let empty = CreateCardView {
        kind: None,
        phase: None,
        title: String::new(),
        body: None,
        files: Vec::new(),
        command: None,
        output: None,
        actions: Vec::new(),
    };
    if is_recreate_run(setup) {
        if setup_status(setup) == "running" {
            let current = setup.steps.iter().find(|step| step.state == "running");
            let creating = setup
                .steps
                .iter()
                .any(|step| step.kind == "create" && step.state != "pending");
            let title = if !creating {
                t(locale, "worktreeCreate.invalid.cleaningTitle").to_string()
            } else if branch.is_none() {
                t(locale, "worktreeCreate.invalid.recreatingTitlePlain").to_string()
            } else {
                tr(
                    locale,
                    "worktreeCreate.invalid.recreatingTitle",
                    &[("branch", branch.unwrap_or("").to_string())],
                )
            };
            return Some(CreateCardView {
                phase: Some("recreating".into()),
                title,
                command: current
                    .map(|step| step.command.clone())
                    .filter(|command| !command.is_empty()),
                actions: vec![action(
                    CreateCardActionId::Stop,
                    t(locale, "worktreeCreate.action.stop").to_string(),
                )],
                ..empty
            });
        }
        if setup_status(setup) == "failed" && worktree.path.is_empty() {
            let failed = failed_step_of(setup);
            let output_parts: Vec<String> = failed
                .map(|step| {
                    let mut parts = Vec::new();
                    if !step.command.is_empty() {
                        parts.push(step.command.clone());
                    }
                    if !step.output.trim().is_empty() {
                        parts.push(step.output.trim_end().to_string());
                    }
                    parts
                })
                .unwrap_or_default();
            let disk_full = failure_kind(setup) == "disk_full";
            let mut actions: Vec<CreateCardAction> = Vec::new();
            if !output_parts.is_empty() {
                actions.push(action(
                    CreateCardActionId::ViewOutput,
                    t(locale, "worktreeCreate.action.viewOutput").to_string(),
                ));
            }
            if disk_full {
                actions.push(action(
                    CreateCardActionId::Manage,
                    t(locale, "worktreeCreate.action.manage").to_string(),
                ));
            }
            actions.push(use_local.clone());
            actions.push(retry.clone());
            return Some(CreateCardView {
                phase: Some("failed".into()),
                title: t(locale, "worktreeCreate.invalid.failedTitle").to_string(),
                body: Some(
                    t(
                        locale,
                        if disk_full {
                            "worktreeCreate.invalid.diskFullBody"
                        } else {
                            "worktreeCreate.invalid.failedBody"
                        },
                    )
                    .to_string(),
                ),
                output: (!output_parts.is_empty()).then(|| output_parts.join("\n")),
                actions: with_primary(actions),
                ..empty
            });
        }
        if setup_status(setup) == "stopped" && worktree.path.is_empty() {
            return Some(CreateCardView {
                phase: Some("stopped".into()),
                title: t(locale, "worktreeCreate.invalid.stoppedTitle").to_string(),
                body: Some(t(locale, "worktreeCreate.invalid.stoppedBody").to_string()),
                actions: with_primary(vec![use_local.clone(), retry.clone()]),
                ..empty
            });
        }
    }
    match typed_card_kind(worktree) {
        Some("missingBranchGone") => Some(CreateCardView {
            phase: Some("branchGone".into()),
            title: t(locale, "worktreeCreate.invalid.missingTitle").to_string(),
            body: Some(match branch {
                None => t(locale, "worktreeCreate.invalid.missingBodyPlain").to_string(),
                Some(branch) => tr(
                    locale,
                    "worktreeCreate.invalid.branchGoneBody",
                    &[("branch", branch.to_string())],
                ),
            }),
            actions: with_primary(vec![use_local]),
            ..empty
        }),
        Some("missing") => Some(CreateCardView {
            phase: Some("missing".into()),
            title: t(locale, "worktreeCreate.invalid.missingTitle").to_string(),
            body: Some(match branch {
                None => t(locale, "worktreeCreate.invalid.missingBodyPlain").to_string(),
                Some(branch) => tr(
                    locale,
                    "worktreeCreate.invalid.missingBody",
                    &[("branch", branch.to_string())],
                ),
            }),
            actions: with_primary(vec![
                use_local,
                action(
                    CreateCardActionId::Recreate,
                    t(locale, "worktreeCreate.action.recreate").to_string(),
                ),
            ]),
            ..empty
        }),
        _ => None,
    }
}

pub fn create_decision_card_view(
    worktree: Option<&AppSessionWorktree>,
    locale: Locale,
) -> Option<CreateCardView> {
    let worktree = worktree?;
    if create_invalid_card_view(Some(worktree), locale).is_some() {
        return None;
    }
    let kind = typed_card_kind(worktree)?;
    if kind == "missing" || kind == "missingBranchGone" {
        return None;
    }
    let setup = &worktree.setup;
    let branch = setup.request.sourceBranch.clone();
    let retry = action(
        CreateCardActionId::Retry,
        t(locale, "worktreeCreate.action.retry").to_string(),
    );
    let use_local = action(
        CreateCardActionId::UseLocal,
        t(locale, "worktreeCreate.action.useLocal").to_string(),
    );
    let create_from_local = action(
        CreateCardActionId::CreateFromLocal,
        tr(locale, "worktreeCreate.action.createFromLocal", &[("branch", branch.clone())]),
    );
    let base = CreateCardView {
        kind: Some(kind.to_string()),
        phase: None,
        title: String::new(),
        body: None,
        files: Vec::new(),
        command: None,
        output: None,
        actions: Vec::new(),
    };
    match kind {
        "fetchFailed" => Some(CreateCardView {
            title: t(locale, "worktreeCreate.card.fetchFailedTitle").to_string(),
            body: Some(t(locale, "worktreeCreate.card.fetchFailedBody").to_string()),
            actions: with_primary(vec![create_from_local, retry]),
            ..base
        }),
        "fetchTimeout" => {
            let seconds = if setup.failure.timeoutSeconds > 0.0 {
                setup.failure.timeoutSeconds
            } else {
                CREATE_FETCH_TIMEOUT_SECONDS
            };
            Some(CreateCardView {
                title: t(locale, "worktreeCreate.card.fetchTimeoutTitle").to_string(),
                body: Some(tr(
                    locale,
                    "worktreeCreate.card.fetchTimeoutBody",
                    &[("seconds", format_num(seconds))],
                )),
                actions: with_primary(vec![create_from_local, retry]),
                ..base
            })
        }
        "conflict" => {
            let remote_ref = remote_ref_of(worktree);
            Some(CreateCardView {
                title: t(locale, "worktreeCreate.card.conflictTitle").to_string(),
                body: Some(match remote_ref {
                    None => t(locale, "worktreeCreate.card.conflictBodyPlain").to_string(),
                    Some(reference) => tr(
                        locale,
                        "worktreeCreate.card.conflictBody",
                        &[("ref", reference)],
                    ),
                }),
                files: setup.failure.conflictFiles.clone(),
                actions: with_primary(vec![
                    action(
                        CreateCardActionId::CreateFromRemote,
                        t(locale, "worktreeCreate.action.createFromRemote").to_string(),
                    ),
                    create_from_local,
                ]),
                ..base
            })
        }
        "diskFull" => Some(CreateCardView {
            title: t(locale, "worktreeCreate.card.createFailedTitle").to_string(),
            body: Some(t(locale, "worktreeCreate.card.diskFullBody").to_string()),
            actions: with_primary(vec![
                action(
                    CreateCardActionId::Manage,
                    t(locale, "worktreeCreate.action.manage").to_string(),
                ),
                use_local,
                retry,
            ]),
            ..base
        }),
        "createFailed" => Some(CreateCardView {
            title: t(locale, "worktreeCreate.card.createFailedTitle").to_string(),
            body: Some(t(locale, "worktreeCreate.card.createFailedBody").to_string()),
            actions: with_primary(vec![use_local, retry]),
            ..base
        }),
        "stopped" => Some(CreateCardView {
            title: t(locale, "worktreeCreate.card.stoppedTitle").to_string(),
            body: Some(t(locale, "worktreeCreate.card.stoppedBody").to_string()),
            actions: with_primary(if setup.stoppedStep == "fetch" {
                vec![create_from_local, retry]
            } else {
                vec![use_local, retry]
            }),
            ..base
        }),
        _ => None,
    }
}
