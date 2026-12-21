//! Port of `packages/app-client/src/testing/worktreeFixtures.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

use crate::packages::app_core::src::api::errors::{DaemonApiError, WORKTREE_REMOVE_FAILED_CODE};
use crate::packages::app_core::src::api::types::{
    AppGitBranch, AppSession, AppSessionUsage, AppSessionWorktree, AppWorktree, AppWorktreeHeldPrompt,
    AppWorktreeRisk, AppWorktreeSetup, AppWorktreeSetupRequest, AppWorkspace, WorkspaceGitBranches,
};

pub const TS_SOURCE: &str = "packages/app-client/src/testing/worktreeFixtures.ts";
pub const TS_LINES: usize = 137;

pub const TS_FUNCTIONS: &[&str] = &[
    "worktreeSetup",
    "sessionWorktree",
    "heldPromptFixture",
    "workspaceGitBranches",
    "appWorkspace",
    "appSession",
    "appWorktree",
    "worktreeRisk",
    "worktreeRemoveFailed",
    "memoryStorage",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("worktreeSetup", "function"),
    ("sessionWorktree", "function"),
    ("heldPromptFixture", "function"),
    ("workspaceGitBranches", "function"),
    ("appWorkspace", "function"),
    ("appSession", "function"),
    ("appWorktree", "function"),
    ("worktreeRisk", "function"),
    ("worktreeRemoveFailed", "function"),
    ("memoryStorage", "function"),
];

pub const FIXTURE_STARTED_AT: &str = "2026-11-18T00:00:00.000Z";
pub const FIXTURE_COMMITTED_TOPIC: &str = "2026-11-18T00:00:00.000Z";
pub const FIXTURE_COMMITTED_MAIN: &str = "2026-11-17T00:00:00.000Z";

/// TS spread semantics: `{ ...defaults, ...overrides }` keeps a default when the
/// override still holds its type's zero value.
fn pick<T: Default + PartialEq>(override_value: T, default_value: T) -> T {
    if override_value == T::default() { default_value } else { override_value }
}

pub fn worktree_setup(overrides: AppWorktreeSetup) -> AppWorktreeSetup {
    let defaults = AppWorktreeSetup {
        status: json!("ready"),
        purpose: "create".to_string(),
        request: AppWorktreeSetupRequest {
            sourceBranch: "main".to_string(),
            includeLocalChanges: false,
            useRemote: false,
        },
        steps: vec![],
        commandsRan: 0.0,
        startedAt: FIXTURE_STARTED_AT.to_string(),
        endedAt: String::new(),
        stoppedStep: String::new(),
        failure: Default::default(),
    };
    AppWorktreeSetup {
        status: pick(overrides.status, defaults.status),
        purpose: pick(overrides.purpose, defaults.purpose),
        request: pick(overrides.request, defaults.request),
        steps: if overrides.steps.is_empty() { defaults.steps } else { overrides.steps },
        commandsRan: pick(overrides.commandsRan, defaults.commandsRan),
        startedAt: pick(overrides.startedAt, defaults.startedAt),
        endedAt: pick(overrides.endedAt, defaults.endedAt),
        stoppedStep: pick(overrides.stoppedStep, defaults.stoppedStep),
        failure: pick(overrides.failure, defaults.failure),
    }
}

pub fn session_worktree(status: Value, overrides: AppSessionWorktree, setup: AppWorktreeSetup) -> AppSessionWorktree {
    let mut merged = worktree_setup(setup);
    merged.status = status;
    let defaults = AppSessionWorktree::default();
    AppSessionWorktree {
        path: pick(overrides.path, defaults.path),
        branch: pick(overrides.branch, defaults.branch),
        base: pick(overrides.base, defaults.base),
        includedLocalChanges: overrides.includedLocalChanges || defaults.includedLocalChanges,
        missing: overrides.missing || defaults.missing,
        branchMissing: overrides.branchMissing || defaults.branchMissing,
        setup: merged,
        heldPrompt: pick(overrides.heldPrompt, defaults.heldPrompt),
    }
}

pub fn held_prompt_fixture(overrides: AppWorktreeHeldPrompt) -> AppWorktreeHeldPrompt {
    let defaults = AppWorktreeHeldPrompt {
        promptId: "held-1".to_string(),
        kind: "prompt".to_string(),
        createdAt: FIXTURE_STARTED_AT.to_string(),
        content: vec![json!({ "type": "text", "text": "hello" })],
        skill: Default::default(),
        skills: vec![],
        metadata: Value::Null,
        failure: Value::Null,
    };
    AppWorktreeHeldPrompt {
        promptId: pick(overrides.promptId, defaults.promptId),
        kind: pick(overrides.kind, defaults.kind),
        createdAt: pick(overrides.createdAt, defaults.createdAt),
        content: if overrides.content.is_empty() { defaults.content } else { overrides.content },
        skill: pick(overrides.skill, defaults.skill),
        skills: if overrides.skills.is_empty() { defaults.skills } else { overrides.skills },
        metadata: pick(overrides.metadata, defaults.metadata),
        failure: pick(overrides.failure, defaults.failure),
    }
}

pub fn workspace_git_branches(overrides: WorkspaceGitBranches) -> WorkspaceGitBranches {
    let defaults = WorkspaceGitBranches {
        isRepo: true,
        remotes: vec!["origin".to_string()],
        headBranch: "main".to_string(),
        dirty: false,
        branches: vec![
            AppGitBranch { name: "topic".to_string(), committedAt: FIXTURE_COMMITTED_TOPIC.to_string(), ..Default::default() },
            AppGitBranch {
                name: "main".to_string(),
                committedAt: FIXTURE_COMMITTED_MAIN.to_string(),
                remoteRef: "origin/main".to_string(),
                ..Default::default()
            },
        ],
        worktreeUnavailableReason: Default::default(),
    };
    WorkspaceGitBranches {
        isRepo: overrides.isRepo || defaults.isRepo,
        headBranch: pick(overrides.headBranch, defaults.headBranch),
        dirty: overrides.dirty || defaults.dirty,
        remotes: if overrides.remotes.is_empty() { defaults.remotes } else { overrides.remotes },
        branches: if overrides.branches.is_empty() { defaults.branches } else { overrides.branches },
        worktreeUnavailableReason: pick(overrides.worktreeUnavailableReason, defaults.worktreeUnavailableReason),
    }
}

pub fn app_workspace(id: &str, overrides: AppWorkspace) -> AppWorkspace {
    let defaults = AppWorkspace {
        id: id.to_string(),
        root: format!("/{id}"),
        name: id.to_string(),
        kind: "managed".to_string(),
        additionalDirs: vec![],
        sessionCount: 0.0,
        ..Default::default()
    };
    AppWorkspace {
        id: pick(overrides.id, defaults.id),
        root: pick(overrides.root, defaults.root),
        hostId: pick(overrides.hostId, defaults.hostId),
        name: pick(overrides.name, defaults.name),
        kind: pick(overrides.kind, defaults.kind),
        additionalDirs: if overrides.additionalDirs.is_empty() { defaults.additionalDirs } else { overrides.additionalDirs },
        lastOpenedAt: pick(overrides.lastOpenedAt, defaults.lastOpenedAt),
        sessionCount: pick(overrides.sessionCount, defaults.sessionCount),
        clientKind: pick(overrides.clientKind, defaults.clientKind),
        visibility: if overrides.visibility.is_empty() { defaults.visibility } else { overrides.visibility },
    }
}

pub fn app_session(overrides: AppSession) -> AppSession {
    let defaults = AppSession {
        id: "s1".to_string(),
        title: "s1".to_string(),
        createdAt: FIXTURE_STARTED_AT.to_string(),
        updatedAt: FIXTURE_STARTED_AT.to_string(),
        busy: false,
        archived: false,
        cwd: "/workspace".to_string(),
        model: "kimi-k3".to_string(),
        usage: AppSessionUsage {
            inputTokens: 0.0,
            outputTokens: 0.0,
            cacheReadTokens: 0.0,
            cacheCreationTokens: 0.0,
            totalCostUsd: 0.0,
            contextTokens: 0.0,
            contextLimit: 0.0,
            turnCount: 0.0,
        },
        messageCount: 0.0,
        workspaceId: "workspace".to_string(),
        ..Default::default()
    };
    AppSession {
        id: pick(overrides.id, defaults.id),
        title: pick(overrides.title, defaults.title),
        createdAt: pick(overrides.createdAt, defaults.createdAt),
        updatedAt: pick(overrides.updatedAt, defaults.updatedAt),
        busy: overrides.busy || defaults.busy,
        mainTurnActive: overrides.mainTurnActive || defaults.mainTurnActive,
        pendingInteraction: pick(overrides.pendingInteraction, defaults.pendingInteraction),
        lastTurnReason: pick(overrides.lastTurnReason, defaults.lastTurnReason),
        archived: overrides.archived || defaults.archived,
        archivedAt: pick(overrides.archivedAt, defaults.archivedAt),
        lastPrompt: pick(overrides.lastPrompt, defaults.lastPrompt),
        cwd: pick(overrides.cwd, defaults.cwd),
        model: pick(overrides.model, defaults.model),
        usage: pick(overrides.usage, defaults.usage),
        messageCount: pick(overrides.messageCount, defaults.messageCount),
        workspaceId: pick(overrides.workspaceId, defaults.workspaceId),
        parentSessionId: pick(overrides.parentSessionId, defaults.parentSessionId),
        pullRequest: pick(overrides.pullRequest, defaults.pullRequest),
        hostId: pick(overrides.hostId, defaults.hostId),
        externalOwner: pick(overrides.externalOwner, defaults.externalOwner),
        worktree: pick(overrides.worktree, defaults.worktree),
        clientKind: pick(overrides.clientKind, defaults.clientKind),
        visibility: if overrides.visibility.is_empty() { defaults.visibility } else { overrides.visibility },
    }
}

pub fn app_worktree(name: &str, overrides: AppWorktree) -> AppWorktree {
    let defaults = AppWorktree {
        path: format!("/wt/{name}"),
        name: name.to_string(),
        repoRoot: "/repo".to_string(),
        workspaceId: "ws-1".to_string(),
        workspaceName: "Repo".to_string(),
        branch: format!("kimi/{name}"),
        origin: "product".to_string(),
        sessions: vec![],
        ..Default::default()
    };
    AppWorktree {
        path: pick(overrides.path, defaults.path),
        name: pick(overrides.name, defaults.name),
        repoRoot: pick(overrides.repoRoot, defaults.repoRoot),
        workspaceId: pick(overrides.workspaceId, defaults.workspaceId),
        workspaceName: pick(overrides.workspaceName, defaults.workspaceName),
        branch: pick(overrides.branch, defaults.branch),
        origin: pick(overrides.origin, defaults.origin),
        sizeBytes: pick(overrides.sizeBytes, defaults.sizeBytes),
        sessions: if overrides.sessions.is_empty() { defaults.sessions } else { overrides.sessions },
    }
}

pub fn worktree_risk(name: &str, overrides: AppWorktreeRisk) -> AppWorktreeRisk {
    let defaults = AppWorktreeRisk {
        path: format!("/wt/{name}"),
        branch: format!("kimi/{name}"),
        uncommittedFiles: 0.0,
        unpushedCommits: 0.0,
        sessions: vec![],
    };
    AppWorktreeRisk {
        path: pick(overrides.path, defaults.path),
        branch: pick(overrides.branch, defaults.branch),
        uncommittedFiles: pick(overrides.uncommittedFiles, defaults.uncommittedFiles),
        unpushedCommits: pick(overrides.unpushedCommits, defaults.unpushedCommits),
        sessions: if overrides.sessions.is_empty() { defaults.sessions } else { overrides.sessions },
    }
}

pub fn worktree_remove_failed(reason: &str, output: &str) -> DaemonApiError {
    DaemonApiError {
        code: Some(WORKTREE_REMOVE_FAILED_CODE),
        message: "remove failed".to_string(),
        request_id: "r1".to_string(),
        details: Some(json!({ "reason": reason, "output": output })),
        timestamp: None,
        duration_ms: None,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryStorage {
    data: std::collections::HashMap<String, String>,
}

impl MemoryStorage {
    pub fn new(data: std::collections::HashMap<String, String>) -> Self {
        Self { data }
    }

    pub fn get_item(&self, key: &str) -> Option<String> {
        self.data.get(key).cloned()
    }

    pub fn set_item(&mut self, key: &str, value: &str) {
        self.data.insert(key.to_string(), value.to_string());
    }

    pub fn remove_item(&mut self, key: &str) {
        self.data.remove(key);
    }

    pub fn clear(&mut self) {
        self.data.clear();
    }
}

pub fn memory_storage(data: std::collections::HashMap<String, String>) -> MemoryStorage {
    MemoryStorage::new(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_worktree_setup_and_session_overrides() {
        let setup = worktree_setup(AppWorktreeSetup::default());
        assert_eq!(setup.status, json!("ready"));
        assert_eq!(setup.purpose, "create");
        assert_eq!(setup.request.sourceBranch, "main");
        assert_eq!(setup.startedAt, FIXTURE_STARTED_AT);

        let custom = worktree_setup(AppWorktreeSetup { commandsRan: 3.0, ..Default::default() });
        assert_eq!(custom.commandsRan, 3.0);
        assert_eq!(custom.status, json!("ready"));

        let session = session_worktree(json!("setting_up"), AppSessionWorktree::default(), AppWorktreeSetup::default());
        assert_eq!(session.setup.status, json!("setting_up"));
        let with_step = session_worktree(
            json!("ready"),
            AppSessionWorktree::default(),
            AppWorktreeSetup { purpose: "resume".to_string(), ..Default::default() },
        );
        assert_eq!(with_step.setup.purpose, "resume");
    }

    #[core::prelude::v1::test]
    fn builds_held_prompts_and_git_branches() {
        let held = held_prompt_fixture(AppWorktreeHeldPrompt::default());
        assert_eq!(held.promptId, "held-1");
        assert_eq!(held.content, vec![json!({ "type": "text", "text": "hello" })]);
        let custom = held_prompt_fixture(AppWorktreeHeldPrompt { kind: "skill".to_string(), ..Default::default() });
        assert_eq!(custom.kind, "skill");

        let branches = workspace_git_branches(WorkspaceGitBranches::default());
        assert!(branches.isRepo);
        assert_eq!(branches.remotes, vec!["origin".to_string()]);
        assert_eq!(branches.branches.len(), 2);
        assert_eq!(branches.branches[0].name, "topic");
        assert_eq!(branches.branches[1].remoteRef, "origin/main");
        let dirty = workspace_git_branches(WorkspaceGitBranches { dirty: true, ..Default::default() });
        assert!(dirty.dirty);
    }

    #[core::prelude::v1::test]
    fn builds_workspace_session_and_worktree_records() {
        let workspace = app_workspace("w1", AppWorkspace::default());
        assert_eq!(workspace.id, "w1");
        assert_eq!(workspace.root, "/w1");
        assert_eq!(workspace.kind, "managed");
        let renamed = app_workspace("w2", AppWorkspace { name: "Custom".to_string(), sessionCount: 4.0, ..Default::default() });
        assert_eq!(renamed.name, "Custom");
        assert_eq!(renamed.sessionCount, 4.0);

        let session = app_session(AppSession::default());
        assert_eq!(session.model, "kimi-k3");
        assert_eq!(session.workspaceId, "workspace");
        assert_eq!(session.usage.turnCount, 0.0);
        let busy = app_session(AppSession { busy: true, ..Default::default() });
        assert!(busy.busy);

        let worktree = app_worktree("feat", AppWorktree::default());
        assert_eq!(worktree.path, "/wt/feat");
        assert_eq!(worktree.branch, "kimi/feat");
        let pinned = app_worktree("feat", AppWorktree { workspaceName: "Other".to_string(), ..Default::default() });
        assert_eq!(pinned.workspaceName, "Other");

        let risk = worktree_risk("feat", AppWorktreeRisk::default());
        assert_eq!(risk.path, "/wt/feat");
        assert_eq!(risk.uncommittedFiles, 0.0);
        let risky = worktree_risk("feat", AppWorktreeRisk { unpushedCommits: 2.0, ..Default::default() });
        assert_eq!(risky.unpushedCommits, 2.0);
    }

    #[core::prelude::v1::test]
    fn builds_errors_and_memory_storage() {
        let error = worktree_remove_failed("in_use", "output text");
        assert_eq!(error.code, Some(WORKTREE_REMOVE_FAILED_CODE));
        assert_eq!(error.message, "remove failed");
        assert_eq!(error.request_id, "r1");
        assert_eq!(error.details.as_ref().unwrap()["reason"], json!("in_use"));

        let mut storage = memory_storage(std::collections::HashMap::new());
        assert_eq!(storage.get_item("k"), None);
        storage.set_item("k", "v");
        assert_eq!(storage.get_item("k"), Some("v".to_string()));
        storage.remove_item("k");
        assert_eq!(storage.get_item("k"), None);
        storage.set_item("a", "1");
        storage.clear();
        assert_eq!(storage.get_item("a"), None);
    }
}
