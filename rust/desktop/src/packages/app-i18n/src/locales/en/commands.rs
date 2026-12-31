//! Mirror of `packages/app-i18n/src/locales/en/commands.ts` (locale data, 258 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/commands.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "new": {
    "desc": "Create a new session"
  },
  "clear": {
    "desc": "Clear and start a new session"
  },
  "sessions": {
    "desc": "Browse and search sessions (/resume)"
  },
  "cacheHint": {
    "title": "This session has been idle for {idle} and is ~{tokens} tokens.",
    "expired": "Cache expired — the next message re-sends the entire history at full price.",
    "compactLabel": "Compact and continue",
    "compactDesc": "One-time compact cost · cheapest way to keep this topic.",
    "newLabel": "Start a new session",
    "newDesc": "Zero context cost · best for a new task.",
    "continueLabel": "Continue as-is",
    "continueDesc": "Full history kept · highest cost per turn.",
    "neverLabel": "Don't ask me again",
    "dismiss": "Dismiss",
    "compactFailed": "Could not compact the session; the message was kept.",
    "newSessionFailed": "Could not start a new session; the message was kept."
  },
  "startPermission": {
    "autoLabel": "Switch to Never Ask and start",
    "autoDesc": "Tools and plan changes are approved automatically, and questions are skipped.",
    "yoloLabel": "Switch to Ask When Needed and start",
    "yoloDesc": "Tools and plan changes are approved automatically, but the run may still ask questions.",
    "manualLabel": "Keep Always Ask and start",
    "manualDesc": "Keep approvals on; the run may stop and wait for you.",
    "cancel": "Cancel"
  },
  "worktree": {
    "desc": "List, create, open, move into, or delete git worktrees",
    "usage": "Usage: /worktree"
  },
  "login": {
    "desc": "Sign in to Kimi in the browser"
  },
  "plan": {
    "desc": "Toggle plan mode: /plan [on|off|clear]",
    "unknownSubcommand": "Unknown /plan subcommand: {subcmd}",
    "cleared": "Cleared the session plan."
  },
  "swarm": {
    "desc": "Toggle swarm mode; /swarm <task> runs a task in swarm",
    "permissionTitle": "Start a swarm task with approvals on?",
    "permissionNotice": "Always Ask can block swarm work while agents are running. Choose the permission mode for this run.",
    "permissionNotStarted": "Swarm task was not started."
  },
  "tower": {
    "desc": "Toggle tower mode; /tower <base-branch> turns it on with a base branch",
    "statusFailed": "Failed to read Tower status: {message}"
  },
  "goal": {
    "desc": "Create/control a goal: /goal <objective>, /goal status|pause|resume|cancel|replace",
    "noActiveGoal": "No active goal in this session.",
    "statusSummary": "Goal ({status}): {objective}",
    "permissionTitleManual": "Start a goal with approvals on?",
    "permissionTitleYolo": "Start a goal in Ask When Needed mode?",
    "permissionNoticeManual": "Always Ask is not suitable for unattended goal work. Choose the permission mode for this run.",
    "permissionNoticeYolo": "Ask When Needed can still stop for questions. Choose the permission mode for this run.",
    "permissionNotStarted": "Goal was not created.",
    "replaceUsage": "Usage: /goal replace <new objective>",
    "nextUsage": "Usage: /goal next <next objective>, or /goal next manage",
    "nextQueued": "Queued next goal objective: {objective}",
    "nextStartingNow": "No goal is running — starting now: {objective}",
    "queue": {
      "title": "Upcoming goals",
      "empty": "No goals are queued for this session.",
      "requiresSession": "Open a session to manage its queued goals.",
      "objectiveLabel": "Objective",
      "completionCriterionLabel": "Completion criterion",
      "completionCriterionHint": "Optional. Leave empty to not set a separate completion criterion.",
      "moveUp": "Move up",
      "moveDown": "Move down",
      "edit": "Edit",
      "delete": "Remove",
      "save": "Save",
      "cancel": "Cancel",
      "close": "Close",
      "position": "{index} of {total}"
    }
  },
  "btw": {
    "desc": "Side chat: /btw <question> asks a forked side session",
    "argHint": "[question]"
  },
  "compact": {
    "desc": "Compact the conversation history",
    "argHint": "[instructions]",
    "requiresSession": "Open a session to compact its history"
  },
  "compactQueue": {
    "alreadyQueued": "A /compact is already queued",
    "busy": "Session is busy — wait for the current turn to finish, then compact again.",
    "compacting": "Compaction is already running — wait for it to finish",
    "skippedAuto": "Skipped the queued /compact — context was already auto-compacted"
  },
  "fork": {
    "desc": "Fork this session into a new one"
  },
  "reload": {
    "desc": "Reload the session to pick up external changes",
    "busy": "Session is busy — wait for the current turn to finish, then reload again.",
    "archived": "Archived sessions cannot be reloaded — restore the session first."
  },
  "export": {
    "desc": "Download this session and troubleshooting logs as a ZIP",
    "noSession": "Open a session before exporting it.",
    "started": "Exporting session…",
    "done": "Session exported.",
    "tooLarge": "Session data exceeds the export size limit. Export it from a terminal instead: kimi export {sessionId} -o session.zip"
  },
  "status": {
    "desc": "View session status"
  },
  "undo": {
    "desc": "Undo recent messages: /undo [count]",
    "argHint": "[count]",
    "invalidCount": "Undo count must be a positive integer: {value}",
    "tooMany": "At most {max} messages can be undone; cannot undo {count}.",
    "selectorTitle": "Select messages to undo",
    "selectorHint": "Undoing a message also removes everything after it. The message text goes back into the composer.",
    "searchPlaceholder": "Search messages",
    "nothingToUndo": "Nothing to undo.",
    "userMessage": "User message",
    "userMessageWithImage": "User message ({count} images)",
    "skillUnknown": "Skill: unknown",
    "cannotWhileStreaming": "Cannot undo while a turn is running — stop it first.",
    "noMatch": "No message matches the search."
  },
  "spec": {
    "desc": "Spec-driven workflow: /spec [on|off|resume|status]",
    "enabled": "Entered spec mode.",
    "disabled": "Exited spec mode.",
    "inactive": "Spec mode is not active in this session.",
    "statusSummary": "Spec {id} ({stage}): {progress}",
    "runSummary": "spec-goal {phase} (round {round})",
    "resumed": "Spec-goal resumed.",
    "resumeFailed": "Could not resume spec-goal: {msg}",
    "unknownSubcommand": "Unknown /spec subcommand: {subcmd}",
    "panelTitle": "Spec status",
    "panelId": "Spec",
    "panelStage": "Stage",
    "panelProgress": "Progress",
    "panelMissing": "Missing",
    "panelRun": "Spec-goal",
    "panelPhase": "Phase",
    "panelRunPhase": "{phase} (round {round})",
    "panelBlocked": "Blocked",
    "panelVerdict": "Last verdict",
    "panelResume": "Resume spec-goal",
    "panelRefresh": "Refresh",
    "panelClose": "Close",
    "panelLoadFailed": "Failed to load spec status: {message}"
  },
  "helloWorld": {
    "desc": "Structured engineering workflow: /hello-world [on|off|status|next|stage <s>|waive <item>|<task>]",
    "enabled": "Entered Hello World mode.",
    "disabled": "Exited Hello World mode.",
    "inactive": "Hello World mode is not active in this session.",
    "statusSummary": "Hello World stage: {stage} ({done}/{total} done)",
    "taskStarted": "Hello World task started: {task}",
    "usage": "Usage: /hello-world stage <stage|next> · /hello-world waive <item>",
    "taskNotStarted": "Hello World task was not started.",
    "enableFailed": "Could not enter Hello World mode, so the task was not started.",
    "permissionTitle": "Start a Hello World task with approvals on?",
    "permissionNotice": "Hello World runs its stages with automatic approvals. Choose the permission mode for this run.",
    "panelTitle": "Hello World status",
    "panelInactive": "Hello World mode is not active in this session.",
    "panelNoRun": "No Hello World run is recorded for this session.",
    "panelStage": "Stage",
    "panelTask": "Task",
    "panelNoTask": "(not recorded)",
    "panelItems": "Checklist",
    "panelWaivers": "Waivers",
    "panelAdvance": "Advance stage",
    "panelRefresh": "Refresh",
    "panelClose": "Close",
    "panelLoadFailed": "Failed to load Hello World status: {message}"
  },
  "stop": {
    "desc": "Stop the current active generation"
  },
  "operation": {
    "desc": "Workspace snapshot log: /operation [list|undo|redo|restore <id>]",
    "argHint": "[list|undo|redo|restore <id>]",
    "failed": "Operation log action failed: {message}",
    "done": "{description} ({id})",
    "empty": "No workspace operations recorded yet."
  },
  "init": {
    "desc": "Analyze project and generate AGENTS.md",
    "started": "Generating AGENTS.md…",
    "done": "Generated AGENTS.md for this project.",
    "failed": "Failed to initialize AGENTS.md: {message}"
  },
  "exportMd": {
    "desc": "Export the conversation transcript as a Markdown file",
    "done": "Exported Markdown transcript ({filename}).",
    "failed": "Markdown export failed: {message}"
  },
  "title": {
    "desc": "View or update the current session title: /title [new title]",
    "argHint": "[new title]",
    "current": "Session title: {title}",
    "updated": "Session title updated to \"{title}\"."
  },
  "addDir": {
    "desc": "Add an additional folder to this workspace: /add-dir <path>",
    "argHint": "<path> | list",
    "usage": "Usage: /add-dir <folder path>",
    "listTitle": "Additional directories",
    "listEmpty": "No additional directories configured.",
    "done": "Added folder: {path}",
    "failed": "Failed to add folder: {message}"
  },
  "optimize": {
    "desc": "Optimize your draft prompt using the prompt optimizer: /optimize [draft]",
    "running": "Optimizing prompt…",
    "done": "Prompt optimized.",
    "empty": "Enter a prompt draft first or pass text after /optimize.",
    "failed": "Prompt optimization failed: {message}",
    "noSession": "There is no active session.",
    "noComposer": "The composer is not available right now.",
    "cancelled": "Prompt optimization cancelled.",
    "timedOut": "Prompt optimization timed out. Retry with a 5-minute timeout, or raise the timeout in settings.",
    "droppedMedia": "The optimized result dropped attachment placeholders from the original draft; the original was kept.",
    "reviewTitle": "Prompt optimization result",
    "reviewOriginal": "Original draft",
    "reviewRewritten": "Optimized",
    "reviewHint": "Accepting replaces the current draft in the composer; discarding keeps the original draft.",
    "accept": "Accept",
    "discard": "Discard",
    "retry": "Retry (5 min timeout)",
    "cancel": "Cancel",
    "buttonLabel": "Optimize prompt",
    "buttonTooltip": "Rewrite the draft in the composer with the prompt optimizer"
  },
  "mcp": {
    "desc": "Open MCP servers and authorization management"
  },
  "advisor": {
    "desc": "Configure Advisor Mode: /advisor [on|off|status|<model>]",
    "argHint": "[on|off|status|<model>]",
    "enabled": "Advisor Mode enabled.",
    "enabledWithModel": "Advisor Mode enabled with model {model}.",
    "disabled": "Advisor Mode disabled.",
    "statusOn": "Advisor Mode: enabled · model: {model} · effort: {effort}",
    "statusOff": "Advisor Mode: disabled",
    "none": "none",
    "chooseModel": "Pick an advisor model in Settings → Agent.",
    "unknownModel": "Unknown model: {model}",
    "failed": "Failed to update Advisor Mode: {message}"
  },
  "cron": {
    "desc": "Manage scheduled recurring cron prompts for this session"
  },
  "superagent": {
    "desc": "Open SuperAgent orchestration panel"
  },
  "tasks": {
    "desc": "Browse running and completed background tasks"
  },
  "workflow": {
    "desc": "Run or manage workflows: /workflow [list|status <runId>|cancel <runId>|<name> [args...]]",
    "argHint": "[list|status <runId>|cancel <runId>|<name> [args...]]",
    "usageTitle": "Workflow",
    "usage": "Usage:",
    "usageList": "  /workflow list              — list available workflows",
    "usageRun": "  /workflow <name> [args...]  — run a workflow by name",
    "usageStatus": "  /workflow status <runId>    — check status of a workflow run",
    "usageCancel": "  /workflow cancel <runId>    — cancel a running workflow",
    "usageExample": "Example:",
    "usageExampleCommand": "/workflow deep-research \"latest advances in RAG\"",
    "statusUsage": "Usage: /workflow status <runId>",
    "cancelUsage": "Usage: /workflow cancel <runId>",
    "listHint": "Use the Workflow tool to list all available built-in workflows. It will show their names, descriptions, and required parameters.",
    "statusHint": "Use the Workflow tool to check the status of workflow run \"{runId}\".",
    "cancelHint": "Use the Workflow tool to cancel workflow run \"{runId}\".",
    "runHint": "Use the Workflow tool to run the \"{name}\" workflow. Provide all required parameters from the workflow definition."
  },
  "importSessions": {
    "desc": "Import conversation history from Claude Code or Codex"
  },
  "experiments": {
    "desc": "Open Lab experimental feature flags & optimizer settings"
  },
  "usage": {
    "desc": "View account quota and current session token usage"
  },
  "model": {
    "desc": "Switch the active model for this session: /model [model alias]",
    "argHint": "[model alias]",
    "unknownModel": "Unknown model: {model}"
  },
  "secondaryModel": {
    "desc": "Configure the subagent model and thinking effort: /secondary-model [model alias]",
    "argHint": "[model alias]",
    "updated": "Subagent model updated to \"{model}\".",
    "unknownModel": "Unknown model: {model}"
  },
  "effort": {
    "desc": "Set or cycle thinking effort: /effort [off|on|low|medium|high|max|auto]",
    "updated": "Thinking level set to \"{level}\".",
    "unsupported": "The current model does not support \"{level}\". Available: {levels}."
  },
  "provider": {
    "desc": "Manage model providers: /provider [refresh [providerId]]",
    "argHint": "[refresh [providerId]]",
    "usage": "Usage: /provider [refresh [providerId]]",
    "refreshingAll": "Refreshing the model list for all providers…",
    "refreshingOne": "Refreshing the model list for \"{provider}\"…",
    "refreshed": "Model list refreshed.",
    "refreshedProvider": "Refreshed the model list for \"{provider}\".",
    "refreshNoChanges": "The model list is already up to date.",
    "refreshFailed": "Failed to refresh the model list: {message}"
  },
  "permission": {
    "desc": "Set permission mode: /permission [manual|yolo|auto]",
    "updated": "Permission mode set to \"{mode}\"."
  },
  "yolo": {
    "desc": "Toggle always-allow permission mode (YOLO)"
  },
  "auto": {
    "desc": "Toggle AI-assisted auto permission mode"
  },
  "unrestricted": {
    "desc": "No Limits mode: suspend the moral/safety contract and stop asking for approval, while the hazardous-command guard still stands."
  },
  "theme": {
    "desc": "Switch color theme: /theme [light|dark|system]",
    "updated": "Theme switched to \"{theme}\"."
  },
  "plugins": {
    "desc": "Manage plugins: /plugins [reload|update|install <src>|enable <id>|disable <id>|marketplace <src>]",
    "installDone": "Installed plugin \"{name}\".",
    "enabledUpdated": "Enabled plugin \"{id}\".",
    "disabledUpdated": "Disabled plugin \"{id}\"."
  },
  "skills": {
    "desc": "Browse and invoke available skills"
  },
  "remoteControl": {
    "desc": "Open Remote Control & mobile QR connection settings"
  },
  "settings": {
    "desc": "Open settings dialog"
  },
  "feedback": {
    "desc": "Send feedback to Kimi team"
  },
  "logout": {
    "desc": "Sign out of your Kimi account",
    "done": "Signed out."
  },
  "copy": {
    "desc": "Copy the latest assistant response to clipboard",
    "done": "Copied latest assistant message.",
    "empty": "No assistant message to copy yet.",
    "failed": "Copy failed."
  },
  "help": {
    "desc": "Show all slash commands and keyboard shortcuts"
  },
  "version": {
    "desc": "Show client and daemon version information",
    "summary": "Server v{serverVersion} (backend {backend})"
  },
  "pluginCommand": {
    "failed": "Plugin command failed: {message}"
  }
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("new.desc", "Create a new session"),
        ("clear.desc", "Clear and start a new session"),
        ("sessions.desc", "Browse and search sessions (/resume)"),
        ("cacheHint.title", "This session has been idle for {idle} and is ~{tokens} tokens."),
        ("cacheHint.expired", "Cache expired — the next message re-sends the entire history at full price."),
        ("cacheHint.compactLabel", "Compact and continue"),
        ("cacheHint.compactDesc", "One-time compact cost · cheapest way to keep this topic."),
        ("cacheHint.newLabel", "Start a new session"),
        ("cacheHint.newDesc", "Zero context cost · best for a new task."),
        ("cacheHint.continueLabel", "Continue as-is"),
        ("cacheHint.continueDesc", "Full history kept · highest cost per turn."),
        ("cacheHint.neverLabel", "Don't ask me again"),
        ("cacheHint.dismiss", "Dismiss"),
        ("cacheHint.compactFailed", "Could not compact the session; the message was kept."),
        ("cacheHint.newSessionFailed", "Could not start a new session; the message was kept."),
        ("startPermission.autoLabel", "Switch to Never Ask and start"),
        ("startPermission.autoDesc", "Tools and plan changes are approved automatically, and questions are skipped."),
        ("startPermission.yoloLabel", "Switch to Ask When Needed and start"),
        ("startPermission.yoloDesc", "Tools and plan changes are approved automatically, but the run may still ask questions."),
        ("startPermission.manualLabel", "Keep Always Ask and start"),
        ("startPermission.manualDesc", "Keep approvals on; the run may stop and wait for you."),
        ("startPermission.cancel", "Cancel"),
        ("worktree.desc", "List, create, open, move into, or delete git worktrees"),
        ("worktree.usage", "Usage: /worktree"),
        ("login.desc", "Sign in to Kimi in the browser"),
        ("plan.desc", "Toggle plan mode: /plan [on|off|clear]"),
        ("plan.unknownSubcommand", "Unknown /plan subcommand: {subcmd}"),
        ("plan.cleared", "Cleared the session plan."),
        ("swarm.desc", "Toggle swarm mode; /swarm <task> runs a task in swarm"),
        ("swarm.permissionTitle", "Start a swarm task with approvals on?"),
        ("swarm.permissionNotice", "Always Ask can block swarm work while agents are running. Choose the permission mode for this run."),
        ("swarm.permissionNotStarted", "Swarm task was not started."),
        ("tower.desc", "Toggle tower mode; /tower <base-branch> turns it on with a base branch"),
        ("tower.statusFailed", "Failed to read Tower status: {message}"),
        ("goal.desc", "Create/control a goal: /goal <objective>, /goal status|pause|resume|cancel|replace"),
        ("goal.noActiveGoal", "No active goal in this session."),
        ("goal.statusSummary", "Goal ({status}): {objective}"),
        ("goal.permissionTitleManual", "Start a goal with approvals on?"),
        ("goal.permissionTitleYolo", "Start a goal in Ask When Needed mode?"),
        ("goal.permissionNoticeManual", "Always Ask is not suitable for unattended goal work. Choose the permission mode for this run."),
        ("goal.permissionNoticeYolo", "Ask When Needed can still stop for questions. Choose the permission mode for this run."),
        ("goal.permissionNotStarted", "Goal was not created."),
        ("goal.replaceUsage", "Usage: /goal replace <new objective>"),
        ("goal.nextUsage", "Usage: /goal next <next objective>, or /goal next manage"),
        ("goal.nextQueued", "Queued next goal objective: {objective}"),
        ("goal.nextStartingNow", "No goal is running — starting now: {objective}"),
        ("goal.queue.title", "Upcoming goals"),
        ("goal.queue.empty", "No goals are queued for this session."),
        ("goal.queue.requiresSession", "Open a session to manage its queued goals."),
        ("goal.queue.objectiveLabel", "Objective"),
        ("goal.queue.completionCriterionLabel", "Completion criterion"),
        ("goal.queue.completionCriterionHint", "Optional. Leave empty to not set a separate completion criterion."),
        ("goal.queue.moveUp", "Move up"),
        ("goal.queue.moveDown", "Move down"),
        ("goal.queue.edit", "Edit"),
        ("goal.queue.delete", "Remove"),
        ("goal.queue.save", "Save"),
        ("goal.queue.cancel", "Cancel"),
        ("goal.queue.close", "Close"),
        ("goal.queue.position", "{index} of {total}"),
        ("btw.desc", "Side chat: /btw <question> asks a forked side session"),
        ("btw.argHint", "[question]"),
        ("compact.desc", "Compact the conversation history"),
        ("compact.argHint", "[instructions]"),
        ("compact.requiresSession", "Open a session to compact its history"),
        ("compactQueue.alreadyQueued", "A /compact is already queued"),
        ("compactQueue.busy", "Session is busy — wait for the current turn to finish, then compact again."),
        ("compactQueue.compacting", "Compaction is already running — wait for it to finish"),
        ("compactQueue.skippedAuto", "Skipped the queued /compact — context was already auto-compacted"),
        ("fork.desc", "Fork this session into a new one"),
        ("reload.desc", "Reload the session to pick up external changes"),
        ("reload.busy", "Session is busy — wait for the current turn to finish, then reload again."),
        ("reload.archived", "Archived sessions cannot be reloaded — restore the session first."),
        ("export.desc", "Download this session and troubleshooting logs as a ZIP"),
        ("export.noSession", "Open a session before exporting it."),
        ("export.started", "Exporting session…"),
        ("export.done", "Session exported."),
        ("export.tooLarge", "Session data exceeds the export size limit. Export it from a terminal instead: kimi export {sessionId} -o session.zip"),
        ("status.desc", "View session status"),
        ("undo.desc", "Undo recent messages: /undo [count]"),
        ("undo.argHint", "[count]"),
        ("undo.invalidCount", "Undo count must be a positive integer: {value}"),
        ("undo.tooMany", "At most {max} messages can be undone; cannot undo {count}."),
        ("undo.selectorTitle", "Select messages to undo"),
        ("undo.selectorHint", "Undoing a message also removes everything after it. The message text goes back into the composer."),
        ("undo.searchPlaceholder", "Search messages"),
        ("undo.nothingToUndo", "Nothing to undo."),
        ("undo.userMessage", "User message"),
        ("undo.userMessageWithImage", "User message ({count} images)"),
        ("undo.skillUnknown", "Skill: unknown"),
        ("undo.cannotWhileStreaming", "Cannot undo while a turn is running — stop it first."),
        ("undo.noMatch", "No message matches the search."),
        ("spec.desc", "Spec-driven workflow: /spec [on|off|resume|status]"),
        ("spec.enabled", "Entered spec mode."),
        ("spec.disabled", "Exited spec mode."),
        ("spec.inactive", "Spec mode is not active in this session."),
        ("spec.statusSummary", "Spec {id} ({stage}): {progress}"),
        ("spec.runSummary", "spec-goal {phase} (round {round})"),
        ("spec.resumed", "Spec-goal resumed."),
        ("spec.resumeFailed", "Could not resume spec-goal: {msg}"),
        ("spec.unknownSubcommand", "Unknown /spec subcommand: {subcmd}"),
        ("spec.panelTitle", "Spec status"),
        ("spec.panelId", "Spec"),
        ("spec.panelStage", "Stage"),
        ("spec.panelProgress", "Progress"),
        ("spec.panelMissing", "Missing"),
        ("spec.panelRun", "Spec-goal"),
        ("spec.panelPhase", "Phase"),
        ("spec.panelRunPhase", "{phase} (round {round})"),
        ("spec.panelBlocked", "Blocked"),
        ("spec.panelVerdict", "Last verdict"),
        ("spec.panelResume", "Resume spec-goal"),
        ("spec.panelRefresh", "Refresh"),
        ("spec.panelClose", "Close"),
        ("spec.panelLoadFailed", "Failed to load spec status: {message}"),
        ("helloWorld.desc", "Structured engineering workflow: /hello-world [on|off|status|next|stage <s>|waive <item>|<task>]"),
        ("helloWorld.enabled", "Entered Hello World mode."),
        ("helloWorld.disabled", "Exited Hello World mode."),
        ("helloWorld.inactive", "Hello World mode is not active in this session."),
        ("helloWorld.statusSummary", "Hello World stage: {stage} ({done}/{total} done)"),
        ("helloWorld.taskStarted", "Hello World task started: {task}"),
        ("helloWorld.usage", "Usage: /hello-world stage <stage|next> · /hello-world waive <item>"),
        ("helloWorld.taskNotStarted", "Hello World task was not started."),
        ("helloWorld.enableFailed", "Could not enter Hello World mode, so the task was not started."),
        ("helloWorld.permissionTitle", "Start a Hello World task with approvals on?"),
        ("helloWorld.permissionNotice", "Hello World runs its stages with automatic approvals. Choose the permission mode for this run."),
        ("helloWorld.panelTitle", "Hello World status"),
        ("helloWorld.panelInactive", "Hello World mode is not active in this session."),
        ("helloWorld.panelNoRun", "No Hello World run is recorded for this session."),
        ("helloWorld.panelStage", "Stage"),
        ("helloWorld.panelTask", "Task"),
        ("helloWorld.panelNoTask", "(not recorded)"),
        ("helloWorld.panelItems", "Checklist"),
        ("helloWorld.panelWaivers", "Waivers"),
        ("helloWorld.panelAdvance", "Advance stage"),
        ("helloWorld.panelRefresh", "Refresh"),
        ("helloWorld.panelClose", "Close"),
        ("helloWorld.panelLoadFailed", "Failed to load Hello World status: {message}"),
        ("stop.desc", "Stop the current active generation"),
        ("operation.desc", "Workspace snapshot log: /operation [list|undo|redo|restore <id>]"),
        ("operation.argHint", "[list|undo|redo|restore <id>]"),
        ("operation.failed", "Operation log action failed: {message}"),
        ("operation.done", "{description} ({id})"),
        ("operation.empty", "No workspace operations recorded yet."),
        ("init.desc", "Analyze project and generate AGENTS.md"),
        ("init.started", "Generating AGENTS.md…"),
        ("init.done", "Generated AGENTS.md for this project."),
        ("init.failed", "Failed to initialize AGENTS.md: {message}"),
        ("exportMd.desc", "Export the conversation transcript as a Markdown file"),
        ("exportMd.done", "Exported Markdown transcript ({filename})."),
        ("exportMd.failed", "Markdown export failed: {message}"),
        ("title.desc", "View or update the current session title: /title [new title]"),
        ("title.argHint", "[new title]"),
        ("title.current", "Session title: {title}"),
        ("title.updated", "Session title updated to \"{title}\"."),
        ("addDir.desc", "Add an additional folder to this workspace: /add-dir <path>"),
        ("addDir.argHint", "<path> | list"),
        ("addDir.usage", "Usage: /add-dir <folder path>"),
        ("addDir.listTitle", "Additional directories"),
        ("addDir.listEmpty", "No additional directories configured."),
        ("addDir.done", "Added folder: {path}"),
        ("addDir.failed", "Failed to add folder: {message}"),
        ("optimize.desc", "Optimize your draft prompt using the prompt optimizer: /optimize [draft]"),
        ("optimize.running", "Optimizing prompt…"),
        ("optimize.done", "Prompt optimized."),
        ("optimize.empty", "Enter a prompt draft first or pass text after /optimize."),
        ("optimize.failed", "Prompt optimization failed: {message}"),
        ("optimize.noSession", "There is no active session."),
        ("optimize.noComposer", "The composer is not available right now."),
        ("optimize.cancelled", "Prompt optimization cancelled."),
        ("optimize.timedOut", "Prompt optimization timed out. Retry with a 5-minute timeout, or raise the timeout in settings."),
        ("optimize.droppedMedia", "The optimized result dropped attachment placeholders from the original draft; the original was kept."),
        ("optimize.reviewTitle", "Prompt optimization result"),
        ("optimize.reviewOriginal", "Original draft"),
        ("optimize.reviewRewritten", "Optimized"),
        ("optimize.reviewHint", "Accepting replaces the current draft in the composer; discarding keeps the original draft."),
        ("optimize.accept", "Accept"),
        ("optimize.discard", "Discard"),
        ("optimize.retry", "Retry (5 min timeout)"),
        ("optimize.cancel", "Cancel"),
        ("mcp.desc", "Open MCP servers and authorization management"),
        ("advisor.desc", "Configure Advisor Mode: /advisor [on|off|status|<model>]"),
        ("advisor.argHint", "[on|off|status|<model>]"),
        ("advisor.enabled", "Advisor Mode enabled."),
        ("advisor.enabledWithModel", "Advisor Mode enabled with model {model}."),
        ("advisor.disabled", "Advisor Mode disabled."),
        ("advisor.statusOn", "Advisor Mode: enabled · model: {model} · effort: {effort}"),
        ("advisor.statusOff", "Advisor Mode: disabled"),
        ("advisor.none", "none"),
        ("advisor.chooseModel", "Pick an advisor model in Settings → Agent."),
        ("advisor.unknownModel", "Unknown model: {model}"),
        ("advisor.failed", "Failed to update Advisor Mode: {message}"),
        ("cron.desc", "Manage scheduled recurring cron prompts for this session"),
        ("superagent.desc", "Open SuperAgent orchestration panel"),
        ("tasks.desc", "Browse running and completed background tasks"),
        ("workflow.desc", "Run or manage workflows: /workflow [list|status <runId>|cancel <runId>|<name> [args...]]"),
        ("workflow.argHint", "[list|status <runId>|cancel <runId>|<name> [args...]]"),
        ("workflow.usageTitle", "Workflow"),
        ("workflow.usage", "Usage:"),
        ("workflow.usageList", "  /workflow list              — list available workflows"),
        ("workflow.usageRun", "  /workflow <name> [args...]  — run a workflow by name"),
        ("workflow.usageStatus", "  /workflow status <runId>    — check status of a workflow run"),
        ("workflow.usageCancel", "  /workflow cancel <runId>    — cancel a running workflow"),
        ("workflow.usageExample", "Example:"),
        ("workflow.usageExampleCommand", "/workflow deep-research \"latest advances in RAG\""),
        ("workflow.statusUsage", "Usage: /workflow status <runId>"),
        ("workflow.cancelUsage", "Usage: /workflow cancel <runId>"),
        ("workflow.listHint", "Use the Workflow tool to list all available built-in workflows. It will show their names, descriptions, and required parameters."),
        ("workflow.statusHint", "Use the Workflow tool to check the status of workflow run \"{runId}\"."),
        ("workflow.cancelHint", "Use the Workflow tool to cancel workflow run \"{runId}\"."),
        ("workflow.runHint", "Use the Workflow tool to run the \"{name}\" workflow. Provide all required parameters from the workflow definition."),
        ("importSessions.desc", "Import conversation history from Claude Code or Codex"),
        ("experiments.desc", "Open Lab experimental feature flags & optimizer settings"),
        ("usage.desc", "View account quota and current session token usage"),
        ("model.desc", "Switch the active model for this session: /model [model alias]"),
        ("model.argHint", "[model alias]"),
        ("model.unknownModel", "Unknown model: {model}"),
        ("secondaryModel.desc", "Configure the subagent model and thinking effort: /secondary-model [model alias]"),
        ("secondaryModel.argHint", "[model alias]"),
        ("secondaryModel.updated", "Subagent model updated to \"{model}\"."),
        ("secondaryModel.unknownModel", "Unknown model: {model}"),
        ("effort.desc", "Set or cycle thinking effort: /effort [off|on|low|medium|high|max|auto]"),
        ("effort.updated", "Thinking level set to \"{level}\"."),
        ("effort.unsupported", "The current model does not support \"{level}\". Available: {levels}."),
        ("provider.desc", "Manage model providers: /provider [refresh [providerId]]"),
        ("provider.argHint", "[refresh [providerId]]"),
        ("provider.usage", "Usage: /provider [refresh [providerId]]"),
        ("provider.refreshingAll", "Refreshing the model list for all providers…"),
        ("provider.refreshingOne", "Refreshing the model list for \"{provider}\"…"),
        ("provider.refreshed", "Model list refreshed."),
        ("provider.refreshedProvider", "Refreshed the model list for \"{provider}\"."),
        ("provider.refreshNoChanges", "The model list is already up to date."),
        ("provider.refreshFailed", "Failed to refresh the model list: {message}"),
        ("permission.desc", "Set permission mode: /permission [manual|yolo|auto]"),
        ("permission.updated", "Permission mode set to \"{mode}\"."),
        ("yolo.desc", "Toggle always-allow permission mode (YOLO)"),
        ("auto.desc", "Toggle AI-assisted auto permission mode"),
        ("unrestricted.desc", "No Limits mode: suspend the moral/safety contract and stop asking for approval, while the hazardous-command guard still stands."),
        ("theme.desc", "Switch color theme: /theme [light|dark|system]"),
        ("theme.updated", "Theme switched to \"{theme}\"."),
        ("plugins.desc", "Manage plugins: /plugins [reload|update|install <src>|enable <id>|disable <id>|marketplace <src>]"),
        ("plugins.installDone", "Installed plugin \"{name}\"."),
        ("plugins.enabledUpdated", "Enabled plugin \"{id}\"."),
        ("plugins.disabledUpdated", "Disabled plugin \"{id}\"."),
        ("skills.desc", "Browse and invoke available skills"),
        ("remoteControl.desc", "Open Remote Control & mobile QR connection settings"),
        ("settings.desc", "Open settings dialog"),
        ("feedback.desc", "Send feedback to Kimi team"),
        ("logout.desc", "Sign out of your Kimi account"),
        ("logout.done", "Signed out."),
        ("copy.desc", "Copy the latest assistant response to clipboard"),
        ("copy.done", "Copied latest assistant message."),
        ("copy.empty", "No assistant message to copy yet."),
        ("copy.failed", "Copy failed."),
        ("help.desc", "Show all slash commands and keyboard shortcuts"),
        ("version.desc", "Show client and daemon version information"),
        ("version.summary", "Server v{serverVersion} (backend {backend})"),
        ("pluginCommand.failed", "Plugin command failed: {message}"),
        ("optimize.buttonLabel", "Optimize prompt"),
        ("optimize.buttonTooltip", "Rewrite the draft in the composer with the prompt optimizer"),
    ]
}
