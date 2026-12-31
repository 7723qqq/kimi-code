// Port of packages/app-core/src/api/hostRouting.ts.
// Public names follow the TS source exactly (HostRouter, setSessionHost,
// sessionHost, applyHostRecords, ...); storage fields stay private because
// each map needs its own lock in Rust.
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::pathEncoding::{percent_decode, url_escape_segment};

#[derive(Clone, Default)]
pub struct HostRouter {
    session_host: Arc<Mutex<HashMap<String, String>>>,
    workspace_host: Arc<Mutex<HashMap<String, String>>>,
    session_workspace: Arc<Mutex<HashMap<String, String>>>,
    hosts: Arc<Mutex<HashMap<String, String>>>,
    hosts_loaded: Arc<std::sync::atomic::AtomicBool>,
    hosts_revision: Arc<std::sync::atomic::AtomicU64>,
}

impl HostRouter {
    pub fn setSessionHost(&self, sessionId: &str, hostId: &str) {
        lock_set(&self.session_host, sessionId, hostId);
    }

    pub fn sessionHost(&self, sessionId: &str) -> Option<String> {
        lock_get(&self.session_host, sessionId)
    }

    pub fn setWorkspaceHost(&self, workspaceId: &str, hostId: &str) {
        lock_set(&self.workspace_host, workspaceId, hostId);
    }

    pub fn workspaceHost(&self, workspaceId: &str) -> Option<String> {
        lock_get(&self.workspace_host, workspaceId)
    }

    // Rust carrier for the TS session.workspaceId field (the TS router reads
    // the AppSession object; the Rust side only keeps ids).
    pub fn setSessionWorkspace(&self, sessionId: &str, workspaceId: &str) {
        lock_set(&self.session_workspace, sessionId, workspaceId);
    }

    pub fn sessionWorkspace(&self, sessionId: &str) -> Option<String> {
        lock_get(&self.session_workspace, sessionId)
    }

    // HostRouter.sessionHost dispatch lookup: a session's own tag, else the
    // host of the workspace it belongs to (dispatchSession -> workspaceHost).
    pub fn ownerOf(&self, sessionId: &str) -> Option<String> {
        if let Some(hostId) = self.sessionHost(sessionId) {
            if !hostId.is_empty() {
                return Some(hostId);
            }
        }
        let workspaceId = self.sessionWorkspace(sessionId)?;
        self.workspaceHost(&workspaceId).filter(|h| !h.is_empty())
    }

    // HostRouter.applyHostRecords: records missing from the new list drop
    // their sessions'/workspaces' host mappings.
    pub fn applyHostRecords(&self, records: &[(String, String)]) {
        self.hosts_loaded.store(true, std::sync::atomic::Ordering::SeqCst);
        let removed: Vec<String> = {
            let mut guard = self.lock_hosts();
            let changed = guard.len() != records.len()
                || records.iter().any(|(id, status)| guard.get(id) != Some(status));
            let known: std::collections::HashSet<&str> =
                records.iter().map(|(id, _)| id.as_str()).collect();
            let removed: Vec<String> = guard
                .keys()
                .filter(|id| !known.contains(id.as_str()))
                .cloned()
                .collect();
            guard.clear();
            for (id, status) in records {
                guard.insert(id.clone(), status.clone());
            }
            if changed {
                self.hosts_revision.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            removed
        };
        if removed.is_empty() {
            return;
        }
        for cell in [&self.session_host, &self.workspace_host] {
            let mut guard = match cell.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            guard.retain(|_, hostId| !removed.iter().any(|id| id == hostId));
        }
    }

    pub fn hostStatus(&self, hostId: &str) -> Option<String> {
        lock_get(&self.hosts, hostId)
    }

    pub fn hostsKnown(&self) -> bool {
        self.hosts_loaded.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn hostsRevision(&self) -> u64 {
        self.hosts_revision.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn lock_hosts(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        match self.hosts.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    // rewriteEvent + the hostsChanged branch of fanOut: a dialed remote
    // socket tags the events it carries with its host.
    pub fn learnFrame(
        &self,
        frame: &serde_json::Value,
        dialedHost: Option<&str>,
        frameSessionId: impl Fn(&serde_json::Value) -> String,
    ) {
        let ty = frame.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if ty == "event.host.changed" {
            if dialedHost.is_some() {
                return;
            }
            let hosts = frame
                .get("payload")
                .and_then(|p| p.get("hosts"))
                .or_else(|| frame.get("hosts"))
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let records: Vec<(String, String)> = hosts
                .iter()
                .filter_map(|entry| {
                    let id = entry.get("id").and_then(|v| v.as_str())?;
                    Some((
                        id.to_string(),
                        entry
                            .get("status")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                    ))
                })
                .collect();
            self.applyHostRecords(&records);
            return;
        }
        let Some(hostId) = dialedHost else {
            return;
        };
        match ty {
            "event.workspace.created" | "event.workspace.updated" => {
                if let Some(wid) = frame
                    .get("payload")
                    .and_then(|p| p.get("workspace"))
                    .or_else(|| frame.get("workspace"))
                    .and_then(|w| w.get("id"))
                    .and_then(|v| v.as_str())
                {
                    self.setWorkspaceHost(wid, hostId);
                }
            }
            "event.workspace.deleted" => {
                let wid = frame
                    .get("payload")
                    .and_then(|p| p.get("workspace_id"))
                    .or_else(|| frame.get("workspace_id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !wid.is_empty() {
                    self.setWorkspaceHost(wid, "");
                }
            }
            "event.session.created" => {
                if let Some(sid) = frame
                    .get("payload")
                    .and_then(|p| p.get("session"))
                    .and_then(|s| s.get("id"))
                    .and_then(|v| v.as_str())
                {
                    self.setSessionHost(sid, hostId);
                }
            }
            "event.session.archived"
            | "event.session.restored"
            | "event.session.work_changed"
            | "session.meta.updated"
            | "interaction" => {
                let sid = frameSessionId(frame);
                if !sid.is_empty() {
                    self.setSessionHost(&sid, hostId);
                }
            }
            "event.session.deleted" => {
                let sid = frameSessionId(frame);
                if !sid.is_empty() {
                    self.setSessionHost(&sid, "");
                    self.setSessionWorkspace(&sid, "");
                }
            }
            _ => {}
        }
    }

    // route_createSession (hostRouting.ts:664-667): create the session on the
    // workspace owner's host when the workspace is owned by a remote host.
    pub fn routeCreateSessionPath(&self, workspaceId: Option<&str>) -> String {
        if let Some(wid) = workspaceId {
            if let Some(hostId) = self.workspaceHost(wid) {
                if !hostId.is_empty() {
                    return proxyPath(&hostId, "/api/v1/sessions");
                }
            }
        }
        "/api/v1/sessions".to_string()
    }

    // Rust equivalent of the per-host client dispatch for REST paths
    // (hostRouting.ts ROUTES table + createKimiWebApi.ts origin prefix):
    // session-keyed paths go to the session owner, workspace-keyed paths to
    // the workspace owner, everything else stays on the local server.
    pub fn routePath(&self, path: &str) -> String {
        if path.starts_with("/api/v1/hosts/") {
            return path.to_string();
        }
        if let Some(rest) = path.strip_prefix("/api/v1/workspaces/") {
            let end = rest
                .find(|c| c == '/' || c == '?' || c == ':')
                .unwrap_or(rest.len());
            if end > 0 {
                let workspaceId = percent_decode(&rest[..end]);
                if let Some(hostId) = self.workspaceHost(&workspaceId) {
                    if !hostId.is_empty() {
                        return proxyPath(&hostId, path);
                    }
                }
            }
            return path.to_string();
        }
        let Some(rest) = path.strip_prefix("/api/v1/sessions/") else {
            return path.to_string();
        };
        let end = rest
            .find(|c| c == '/' || c == '?' || c == ':')
            .unwrap_or(rest.len());
        if end == 0 {
            return path.to_string();
        }
        let sessionId = percent_decode(&rest[..end]);
        match self.ownerOf(&sessionId) {
            Some(hostId) => proxyPath(&hostId, path),
            None => path.to_string(),
        }
    }

    // dispatchSession (hostRouting.ts:416-420): localSession routes
    // (openFile/revealFile/openInApp) reject a session owned by a remote host.
    pub fn localSessionBlocked(&self, sessionId: &str) -> bool {
        self.ownerOf(sessionId).is_some()
    }

    // batchByHost (hostRouting.ts:721-735): group ids by owner and run one
    // request per host, flattening the per-host results.
    pub fn batchByHost(
        &self,
        ids: &[String],
        run: impl Fn(Option<&str>, &[String]) -> Result<serde_json::Value, String>,
    ) -> Result<serde_json::Value, String> {
        let mut groups: Vec<(Option<String>, Vec<String>)> = Vec::new();
        for id in ids {
            let owner = self.ownerOf(id);
            match groups.iter_mut().find(|(h, _)| *h == owner) {
                Some((_, group)) => group.push(id.clone()),
                None => groups.push((owner, vec![id.clone()])),
            }
        }
        let mut merged: Option<serde_json::Value> = None;
        for (hostId, group) in groups {
            let response = run(hostId.as_deref(), &group)?;
            merged = Some(match merged {
                None => response,
                Some(mut acc) => {
                    if let Some(results) = response.get("results").and_then(|r| r.as_array()).cloned() {
                        if let Some(acc_results) = acc.get_mut("results").and_then(|r| r.as_array_mut()) {
                            acc_results.extend(results);
                        }
                    }
                    acc
                }
            });
        }
        Ok(merged.unwrap_or_else(|| serde_json::json!({ "results": [] })))
    }
}

fn proxyPath(hostId: &str, path: &str) -> String {
    format!(
        "/api/v1/hosts/{}/proxy{}",
        url_escape_segment(hostId),
        path
    )
}

fn lock_get(cell: &Arc<Mutex<HashMap<String, String>>>, key: &str) -> Option<String> {
    let guard = match cell.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    guard.get(key).cloned()
}

fn lock_set(cell: &Arc<Mutex<HashMap<String, String>>>, key: &str, value: &str) {
    if key.is_empty() {
        return;
    }
    let mut guard = match cell.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if value.is_empty() {
        guard.remove(key);
    } else {
        guard.insert(key.to_string(), value.to_string());
    }
}

fn is_routed_method(method: &str) -> bool {
    matches!(
        method,
        "dispose"
            | "getHealth"
            | "getMeta"
            | "getRemoteControlStatus"
            | "setRemoteControlEnabled"
            | "listRemoteControlDevices"
            | "renameRemoteControlDevice"
            | "deactivateRemoteControlDevice"
            | "deleteRemoteControlDevice"
            | "listSessions"
            | "listSessionIds"
            | "listSessionGroups"
            | "createSession"
            | "getSession"
            | "updateSession"
            | "moveSession"
            | "createWorktree"
            | "listWorkspaceWorktrees"
            | "removeWorkspaceWorktree"
            | "inspectWorktreeRemoval"
            | "getSessionSpec"
            | "resumeSessionSpec"
            | "getSessionTowerStatus"
            | "getSessionGoalQueue"
            | "appendSessionGoalQueueItem"
            | "updateSessionGoalQueueItem"
            | "removeSessionGoalQueueItem"
            | "moveSessionGoalQueueItem"
            | "restoreSessionGoalQueueItem"
            | "getEngineLocale"
            | "setEngineLocale"
            | "getSessionHelloWorld"
            | "advanceSessionHelloWorld"
            | "waiveSessionHelloWorld"
            | "evaluateSessionRating"
            | "reportSessionRating"
            | "getTurnFileChanges"
            | "getTurnFileContent"
            | "getSessionWarnings"
            | "archiveSession"
            | "restoreSession"
            | "reloadSession"
            | "takeoverSessionLock"
            | "deleteSession"
            | "sessionWorktreeAction"
            | "archiveSessions"
            | "restoreSessions"
            | "listImportableSessions"
            | "getSessionImportHint"
            | "importSessions"
            | "createFeedback"
            | "updateFeedback"
            | "uploadFeedbackAttachment"
            | "uploadFeedbackSession"
            | "getSessionContextSummary"
            | "getSessionContextItems"
            | "getSessionContextItem"
            | "getAgentTurns"
            | "exportSession"
            | "exportSessionMarkdown"
            | "submitPrompt"
            | "steerPrompt"
            | "steerPrompts"
            | "abortPrompt"
            | "abortQueuedPrompt"
            | "moveQueuedPrompt"
            | "cancelSession"
            | "continueSession"
            | "compactSession"
            | "clearPlan"
            | "initSession"
            | "optimizePrompt"
            | "optimizeGoal"
            | "editSessionGoal"
            | "undoSession"
            | "listSessionOperations"
            | "undoSessionOperation"
            | "redoSessionOperation"
            | "restoreSessionOperation"
            | "generateSessionTitle"
            | "forkSession"
            | "startBtw"
            | "closeAgent"
            | "predictNextPrompt"
            | "cancelPromptPrediction"
            | "respondApproval"
            | "respondQuestion"
            | "dismissQuestion"
            | "listSkills"
            | "listSkillsForWorkspace"
            | "activateSkill"
            | "listCapabilities"
            | "getCapability"
            | "installCapability"
            | "requestCapabilityPermissions"
            | "listPlugins"
            | "listPluginCommands"
            | "activatePluginCommand"
            | "getPluginInfo"
            | "previewPlugin"
            | "listPluginMarketplace"
            | "installPlugin"
            | "setPluginEnabled"
            | "setPluginMcpServerEnabled"
            | "removePlugin"
            | "reloadPlugins"
            | "checkPluginUpdates"
            | "listMcpServers"
            | "getMcpServer"
            | "addMcpServer"
            | "updateMcpServer"
            | "removeMcpServer"
            | "testMcpServer"
            | "inspectMcpServers"
            | "getMcpAuthStatuses"
            | "inspectMcpAuthStatuses"
            | "beginMcpAuth"
            | "completeMcpAuth"
            | "cancelMcpAuth"
            | "resetMcpAuth"
            | "listCronTasks"
            | "createCronTask"
            | "deleteCronTask"
            | "listImportCandidates"
            | "importExternalSessions"
            | "getSuperAgentStatus"
            | "getSuperAgentHealth"
            | "listSuperAgentTickets"
            | "getSuperAgentTicket"
            | "runSuperAgentTicketAction"
            | "getSuperAgentPolicy"
            | "updateSuperAgentPolicy"
            | "resetSuperAgentPolicy"
            | "listSuperAgentEvaluations"
            | "pauseSuperAgent"
            | "resumeSuperAgent"
            | "listSuperAgentSources"
            | "pollSuperAgentSource"
            | "listSuperAgentSpaces"
            | "createSuperAgentSpace"
            | "updateSuperAgentSpace"
            | "writeSuperAgentSpaceContext"
            | "getSuperAgentMode"
            | "setSuperAgentMode"
            | "runShellCommand"
            | "cancelShellCommand"
            | "listOpenPlatformModels"
            | "applyOpenPlatformLogin"
            | "startGoogleAIPlanLogin"
            | "pollGoogleAIPlanLogin"
            | "cancelGoogleAIPlanLogin"
            | "connectSuperAgentEvents"
            | "listDirectory"
            | "listWorkspaceDirectory"
            | "readFile"
            | "searchFiles"
            | "suggestFiles"
            | "suggestFilesAtRoots"
            | "grepFiles"
            | "getGitStatus"
            | "getPullRequest"
            | "getGitStatusBatch"
            | "getPullRequestBatch"
            | "getFileDiff"
            | "getFileDownloadUrl"
            | "downloadSessionFile"
            | "openFile"
            | "revealFile"
            | "openInApp"
            | "connectEvents"
            | "listWorkspaces"
            | "addWorkspace"
            | "updateWorkspace"
            | "addWorkspaceDir"
            | "setWorkspacePrimary"
            | "getWorkspaceProjectConfigDirs"
            | "deleteWorkspace"
            | "getWorkspaceTrust"
            | "trustWorkspace"
            | "getWorkspaceGitBranches"
            | "listWorktrees"
            | "inspectWorktrees"
            | "removeWorktree"
            | "lookupWorktree"
            | "enclosingRepoRoot"
            | "browseFs"
            | "mkdirFs"
            | "listHosts"
            | "putHost"
            | "deleteHost"
            | "connectHost"
            | "testHost"
            | "copyProvidersToHost"
            | "listHostSshConfig"
            | "getFsHome"
            | "listModels"
            | "listProviders"
            | "getProvider"
            | "addProvider"
            | "updateProvider"
            | "deleteProvider"
            | "deleteProviderRegistry"
            | "refreshProvider"
            | "refreshAllProviders"
            | "refreshOAuthProviderModels"
            | "listCatalogProviders"
            | "getCatalogProvider"
            | "importCatalogProvider"
            | "importCustomRegistry"
            | "fetchProviderModels"
            | "uploadFile"
            | "getFileUrl"
            | "getFileBlob"
            | "getSessionMediaUrl"
            | "getSessionMediaBlob"
            | "readHostFileContent"
            | "downloadHostFile"
            | "listToolCatalog"
            | "readHostTextFile"
            | "writeHostTextFile"
            | "getConfig"
            | "setConfig"
            | "getAuth"
            | "startOAuthLogin"
            | "pollOAuthLogin"
            | "cancelOAuthLogin"
            | "logout"
            | "getUsage"
            | "getUserInfo"
            | "listManagedWorkspaces"
            | "switchManagedWorkspace"
            | "listQuotaResetCards"
            | "getQuotaResetCardEligibility"
            | "useQuotaResetCard"
            | "getOAuthRegion"
            | "getClientConfig"
            | "getResourceConfigItem"
            | "markResourceConfigItemShown"
            | "getUiPreferences"
            | "getUrlMetadata"
            | "patchUiPreferences"
            | "importUiPreferences"
    )
}
