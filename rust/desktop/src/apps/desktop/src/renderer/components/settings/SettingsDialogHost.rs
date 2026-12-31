use crate::prelude::*;
use super::settings_dialog::{SettingsDialogController, SettingsDialogHost};
use crate::apps::desktop::src::main::{app::ui_state, shell::dock_icon, system::prevent_lid_sleep};
use crate::apps::desktop::src::renderer::lib::daemonConnection;
use crate::packages::app_core::src::api::daemon::{client, http::{Http, HttpCancellation}};
use crate::packages::app_core::src::lib::safe_storage::DesktopStringStorage;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{sync_channel, SyncSender, TryRecvError};

#[derive(Clone, Debug)]
enum NativeSettingsRequest {
    Confirm { title: String, message: String, confirm: String, cancel: String, notice: bool },
    Choose { title: String, message: String, choices: Vec<String> },
    Copy(String),
    Preference(String, Value),
    Vibrancy(bool),
    DockIcon(String),
    Notify(String, String),
    Close,
    SelectSession(String),
    ConfigChanged(Value, Value),
    SessionChanged(String, bool),
    UpdateChecking,
    DiscardAgentsMd,
    DiscardDefaultTools,
    AutoDownload(bool),
    RuntimeEnvironment,
}

enum SettingsBridgeMessage {
    Request(NativeSettingsRequest, SyncSender<Result<Value, String>>),
    Finished(Result<(), String>),
}

#[derive(Default)]
struct SettingsControllerFlights(std::rc::Rc<std::cell::RefCell<HashMap<EntityId, VecDeque<SettingsAction>>>>);
impl Global for SettingsControllerFlights {}

struct SettingsRequestLifetime {
    cancellation: HttpCancellation,
    flights: std::rc::Rc<std::cell::RefCell<HashMap<EntityId, VecDeque<SettingsAction>>>>,
    owner: EntityId,
}
impl Drop for SettingsRequestLifetime {
    fn drop(&mut self) {
        self.cancellation.cancel();
        self.flights.borrow_mut().remove(&self.owner);
    }
}

#[derive(Clone)]
pub struct DesktopSettingsDialogHost {
    pub ui_state_path: PathBuf,
    pub last_copied: Option<String>,
    pub notifications: Vec<(String, String)>,
    pub server_version: Option<String>,
    pub daemon_endpoint: String,
    pub config: Value,
    pub meta: Value,
    pub workspaces: Vec<Value>,
    pub hosts: Vec<Value>,
    pub archived_sessions: Vec<Value>,
    pub agents_md_dirty: bool,
    pub default_tools_dirty: bool,
    pub last_error: Option<String>,
    pub signed_in: bool,
    pub session_count: usize,
    pub selected_session: Option<String>,
    pub shortcut_count: usize,
    backend_tx: Option<Sender<BackendMsg>>,
    cancellation: HttpCancellation,
    deleted_sessions: HashSet<String>,
    http: Option<Http>,
    ui: Option<SyncSender<SettingsBridgeMessage>>,
}

impl std::fmt::Debug for DesktopSettingsDialogHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DesktopSettingsDialogHost").field("ui_state_path", &self.ui_state_path)
            .field("server_version", &self.server_version).field("connected", &self.http.is_some())
            .field("native_ui_attached", &self.ui.is_some()).finish()
    }
}

impl Default for DesktopSettingsDialogHost {
    fn default() -> Self {
        let cancellation = HttpCancellation::default();
        let http = daemonConnection::desktop_daemon_http().ok().map(|mut http| {
            http.token = Arc::new(std::sync::Mutex::new(http.token()));
            http.attach_lifecycle(cancellation.clone());
            http
        });
        let daemon_endpoint = http.as_ref().map(|http| format!("http://{}", http.addr)).unwrap_or_default();
        Self {
            ui_state_path: ui_state::default_ui_state_file(), last_copied: None,
            notifications: Vec::new(), server_version: None, daemon_endpoint,
            config: Value::Null, meta: Value::Null, workspaces: Vec::new(), hosts: Vec::new(),
            archived_sessions: Vec::new(), agents_md_dirty: false, default_tools_dirty: false,
            last_error: None, signed_in: false, session_count: 0, selected_session: None, shortcut_count: 0,
            backend_tx: None, cancellation, deleted_sessions: HashSet::new(), http, ui: None,
        }
    }
}

impl DesktopSettingsDialogHost {
    fn native(&self, request: NativeSettingsRequest) -> Result<Value, String> {
        let ui = self.ui.as_ref().ok_or("Settings window is no longer attached")?;
        let (tx, rx) = sync_channel(1);
        ui.send(SettingsBridgeMessage::Request(request, tx)).map_err(|_| "Settings window closed".to_string())?;
        rx.recv().map_err(|_| "Settings window closed before completing the operation".to_string())?
    }

    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
        let http = self.http.clone().map(Ok).unwrap_or_else(daemonConnection::desktop_daemon_http)
            .map_err(|error| error.message())?;
        self.cancellation.check()?;
        http.request_detailed_cancellable(method, path, body, &self.cancellation)
            .map_err(|(code, message, _)| if code == 0 { message } else { format!("Daemon API {code}: {message}") })
    }

    fn failure(&mut self, error: String) {
        self.last_error = Some(error.clone());
        if self.cancellation.is_cancelled() { return; }
        if self.native(NativeSettingsRequest::Notify("warning".into(), error.clone())).is_err() {
            crate::apps::desktop::src::main::app::native_dialog::warning(&self.translate("settings.title"), &error);
        }
    }

    fn finish(&mut self, result: Result<(), String>) -> bool {
        match result { Ok(()) => true, Err(error) => { self.failure(error); false } }
    }

    fn save_pref(&self, key: &str, value: Value) -> Result<(), String> {
        ui_state::write_ui_state_strict(&[(key.to_string(), Some(value.clone()))], &kimi_home().join("desktop-prefs.json"))
            .map_err(|error| error.to_string())?;
        self.native(NativeSettingsRequest::Preference(key.into(), value)).map(|_| ())
    }

    fn refresh_meta(&mut self) -> Result<(), String> {
        self.meta = self.request("GET", "/api/v1/meta", None)?;
        self.server_version = self.meta.get("server_version").or_else(|| self.meta.get("serverVersion"))
            .and_then(Value::as_str).map(str::to_string);
        Ok(())
    }

    pub fn update_wire_config(&mut self, patch: &Value) -> Result<(), String> {
        if !patch.is_object() { return Err("Config patch must be an object".into()); }
        let next = self.request("POST", "/api/v1/config", Some(patch.clone()))?;
        self.config = if next.is_object() { next } else { self.request("GET", "/api/v1/config", None)? };
        self.native(NativeSettingsRequest::ConfigChanged(self.config.clone(), self.meta.clone()))?;
        let models = self.request("GET", "/api/v1/models", None)?;
        let models = models.get("items").and_then(Value::as_array).ok_or("Invalid model catalog response")?
            .iter().filter_map(ModelInfo::from_api_value).collect();
        self.backend_tx.as_ref().ok_or("Desktop model message receiver is unavailable")?
            .send(BackendMsg::Models(models)).map_err(|error| error.to_string())?;
        Ok(())
    }

    fn refresh_session_list(&self) -> Result<(), String> {
        let http = self.http.clone().map(Ok).unwrap_or_else(daemonConnection::desktop_daemon_http).map_err(|error| error.message())?;
        self.cancellation.check()?;
        let sessions = client::fetch_sessions(&http)?;
        self.cancellation.check()?;
        self.backend_tx.as_ref().ok_or("Desktop session message receiver is unavailable")?
            .send(BackendMsg::Sessions(sessions)).map_err(|error| error.to_string())
    }

    fn confirm(&self, title: &str, message: &str, confirm: &str, notice: bool) -> Result<bool, String> {
        self.native(NativeSettingsRequest::Confirm {
            title: self.translate(title), message: self.translate(message), confirm: self.translate(confirm),
            cancel: self.translate("common.cancel"), notice,
        }).map(|value| value.as_bool() == Some(true))
    }

    fn experimental_features(&self) -> Vec<crate::packages::app_client::src::stores::config::ServerExperimentalFeature> {
        self.meta.get("experimental_features").or_else(|| self.meta.get("experimentalFeatures"))
            .and_then(Value::as_array).into_iter().flatten().filter_map(|feature| {
                Some(crate::packages::app_client::src::stores::config::ServerExperimentalFeature {
                    id: feature.get("id")?.as_str()?.to_string(),
                    effect_timing: feature.get("effect_timing").or_else(|| feature.get("effectTiming")).and_then(Value::as_str).unwrap_or("").into(),
                    enabled: feature["enabled"].as_bool().unwrap_or(false), active: feature["active"].as_bool().unwrap_or(false),
                    stage: feature["stage"].as_str().unwrap_or("").into(), source: feature["source"].as_str().unwrap_or("").into(),
                    config_value: feature.get("config_value").or_else(|| feature.get("configValue")).and_then(Value::as_bool),
                })
            }).collect()
    }

    fn beta(&self) -> &Value {
        self.meta.get("experimental_beta").or_else(|| self.meta.get("experimentalBeta")).unwrap_or(&Value::Null)
    }

    fn archived_page(&mut self) -> Result<Vec<Value>, String> {
        let http = self.http.clone().map(Ok).unwrap_or_else(daemonConnection::desktop_daemon_http).map_err(|error| error.message())?;
        let mut result = Vec::new();
        let mut seen_ids = HashSet::new();
        let mut seen_tokens = HashSet::new();
        let mut token: Option<String> = None;
        loop {
            let mut path = "/api/v1/sessions?archived=true&page_size=100&hosts=include".to_string();
            if let Some(token) = &token { path.push_str(&format!("&page_token={}", url_escape_segment(token))); }
            let page = self.request("GET", &path, None)?;
            if page["unavailable_hosts"].as_array().is_some_and(|hosts| !hosts.is_empty()) {
                return Err("Archived sessions could not be loaded from every host".into());
            }
            let items = page["items"].as_array().ok_or("Invalid archived session response")?;
            for session in items {
                let id = session["id"].as_str().filter(|id| !id.is_empty()).ok_or("Archived session is missing its id")?;
                if !seen_ids.insert(id.to_string()) { continue; }
                let host = session.get("host_id").or_else(|| session.get("hostId")).and_then(Value::as_str).unwrap_or("");
                http.remember_session_host(id, host);
                http.host_router.setSessionHost(id, host);
                if let Some(workspace) = session.get("workspace_id").or_else(|| session.get("workspaceId")).and_then(Value::as_str) {
                    http.host_router.setSessionWorkspace(id, workspace);
                    http.host_router.setWorkspaceHost(workspace, host);
                }
                if !self.deleted_sessions.contains(id) { result.push(session.clone()); }
            }
            token = page["next_page_token"].as_str().filter(|token| !token.is_empty()).map(str::to_string);
            if page["has_more"].as_bool() == Some(true) && token.is_none() { return Err("Archived session pagination is missing its next cursor".into()); }
            match &token {
                None => break,
                Some(token) if !seen_tokens.insert(token.clone()) => return Err("Archived session pagination repeated its cursor".into()),
                Some(_) => {}
            }
        }
        let workspaces = self.request("GET", "/api/v1/workspaces?hosts=include", None)?;
        if workspaces["unavailable_hosts"].as_array().is_some_and(|hosts| !hosts.is_empty()) {
            return Err("Archived workspace metadata could not be loaded from every host".into());
        }
        client::remember_workspace_hosts(&http, &workspaces);
        self.workspaces = workspaces["items"].as_array().cloned().ok_or("Invalid workspace response")?;
        let hosts = self.request("GET", "/api/v1/hosts", None)?;
        self.hosts = hosts.get("items").unwrap_or(&hosts).as_array().cloned().ok_or("Invalid host metadata response")?;
        self.archived_sessions = result.clone();
        Ok(result)
    }
}

impl SettingsDialogHost for DesktopSettingsDialogHost {
    fn set_running_send_mode(&mut self, mode: &str) {
        let result = crate::packages::app_client::src::composables::useRunningSendMode::RunningSendMode::parse(mode)
            .ok_or_else(|| format!("Invalid running send mode: {mode}")).and_then(|mode| {
                ui_state::write_ui_state_strict(&[
                    ("runningSendMode".into(), Some(json!(mode.as_str()))),
                    ("runningSteerTipSeen".into(), Some(json!(true))),
                ], &kimi_home().join("desktop-prefs.json")).map_err(|error| error.to_string())?;
                self.native(NativeSettingsRequest::Preference("runningSendMode".into(), json!(mode.as_str()))).map(|_| ())
            });
        self.finish(result);
    }

    fn set_experimental_flag(&mut self, id: &str, on: bool) -> bool {
        let result = (|| {
            self.refresh_meta()?;
            let features = self.experimental_features();
            let feature = features.iter().find(|feature| feature.id == id).ok_or_else(|| format!("Unknown experimental feature: {id}"))?;
            let beta = self.beta();
            if SettingsDialogController::experimental_toggle_locked(id, &feature.source, beta["source"].as_str() == Some("env")) {
                return Err("Experimental feature is controlled by its master setting or the environment".into());
            }
            let master = crate::packages::app_client::src::stores::config::BetaMaster {
                enabled: beta["enabled"].as_bool().unwrap_or(false), source: beta["source"].as_str().unwrap_or("").into(),
            };
            let plan = crate::packages::app_client::src::stores::config::plan_experimental_flag(id, on, Some(feature), Some(&master), &features);
            let patch = plan.bucket_patch.ok_or("Beta features are controlled by the environment")?;
            let profile = beta["profile"].as_str().unwrap_or("desktop").to_string();
            self.update_wire_config(&json!({"experimental": {profile: patch}}))?;
            self.refresh_meta()?;
            self.native(NativeSettingsRequest::ConfigChanged(self.config.clone(), self.meta.clone()))?;
            if let Some((key, action)) = crate::packages::app_client::src::stores::config::sync_legacy_local_experimental_key(id, on, true) {
                let value = match action {
                    crate::packages::app_client::src::stores::config::LegacyKeyAction::Remove => None,
                    crate::packages::app_client::src::stores::config::LegacyKeyAction::Set(value) => Some(value),
                };
                DesktopStringStorage::shared().set_string(&key, value)?;
            }
            Ok(())
        })();
        self.finish(result)
    }

    fn set_beta_features_enabled(&mut self, on: bool) -> bool {
        let result = (|| {
            self.refresh_meta()?;
            if self.beta()["source"].as_str() == Some("env") { return Err("Beta features are controlled by the environment".into()); }
            let profile = self.beta()["profile"].as_str().unwrap_or("desktop").to_string();
            self.update_wire_config(&json!({"experimental": {profile: {"beta": on}}}))?;
            self.refresh_meta()?;
            self.native(NativeSettingsRequest::ConfigChanged(self.config.clone(), self.meta.clone()))?;
            Ok(())
        })();
        self.finish(result)
    }

    fn set_notify_user_enabled(&mut self, on: bool) -> bool { self.set_experimental_flag("notify_user", on) }

    fn show_auto_review_fallback_notice(&self) -> bool {
        !self.signed_in
            && self.config.get("auto_review").or_else(|| self.config.get("autoReview")).and_then(|review| review.get("model")).and_then(Value::as_str).is_none_or(|model| model.trim().is_empty())
    }

    fn confirm_dialog(&mut self, title: &str, message: &str) -> bool {
        let (label, notice) = match title {
            "settings.lab.enableAllBetaConfirmTitle" => ("settings.lab.enableAllBetaConfirmAction", false),
            "settings.nativeTitleBarRestartTitle" => ("settings.nativeTitleBarRestartConfirm", false),
            "settings.lab.autoReviewFallbackNoticeTitle" => ("settings.lab.autoReviewFallbackNoticeConfirm", true),
            "settings.globalAgentsMdDiscardTitle" => ("settings.globalAgentsMdDiscardConfirm", false),
            "settings.defaultToolsDiscardTitle" => ("settings.defaultToolsDiscardConfirm", false),
            _ => ("common.confirm", false),
        };
        match self.confirm(title, message, label, notice) { Ok(confirmed) => confirmed, Err(error) => { self.failure(error); false } }
    }

    fn emit_color_scheme(&mut self, scheme: &str) {
        let result = if matches!(scheme, "system" | "light" | "dark") {
            ui_state::write_ui_state_strict(&[("colorScheme".into(), Some(json!(scheme)))], &self.ui_state_path).map_err(|error| error.to_string())
                .and_then(|()| self.native(NativeSettingsRequest::Preference("colorScheme".into(), json!(scheme))).map(|_| ()))
        } else { Err(format!("Invalid color scheme: {scheme}")) };
        self.finish(result);
    }

    fn emit_font_scale(&mut self, scale: &str) {
        let result = if matches!(scale, "small" | "medium" | "large" | "xlarge") { self.save_pref("fontScale", json!(scale)) }
            else { Err(format!("Invalid font scale: {scale}")) };
        self.finish(result);
    }

    fn set_vibrancy(&mut self, on: bool) {
        let result = self.native(NativeSettingsRequest::Vibrancy(on)).and_then(|_| {
            ui_state::write_ui_state_strict(&[("vibrancy".into(), Some(json!(on)))], &self.ui_state_path).map_err(|error| error.to_string())
        });
        self.finish(result);
    }

    fn set_prevent_system_sleep(&mut self, mode: &str) -> Result<(), String> {
        let state = prevent_lid_sleep::set_system_sleep_prevention_enabled(mode)?;
        self.native(NativeSettingsRequest::Preference("preventSleep".into(), json!(state.system)))?;
        self.native(NativeSettingsRequest::Preference("preventLidSleep".into(), json!(state.lid)))?;
        Ok(())
    }

    fn set_prevent_lid_sleep(&mut self, on: bool) -> Result<(), String> {
        let state = prevent_lid_sleep::set_lid_sleep_prevention_enabled(on)?;
        self.native(NativeSettingsRequest::Preference("preventSleep".into(), json!(state.system)))?;
        self.native(NativeSettingsRequest::Preference("preventLidSleep".into(), json!(state.lid)))?;
        Ok(())
    }

    fn prevent_lid_sleep_current(&self) -> bool { prevent_lid_sleep::get_prevent_lid_sleep() }

    fn set_linux_native_title_bar(&mut self, on: bool) -> Result<String, String> {
        let result = (|| {
            if !cfg!(target_os = "linux") { return Err("Native Linux title bars require a Linux desktop".into()); }
            let previous = ui_state::load_ui_state_strict(&self.ui_state_path).map_err(|error| error.to_string())?.get("linuxNativeTitleBar").cloned();
            ui_state::write_ui_state_strict(&[("linuxNativeTitleBar".into(), Some(json!(on)))], &self.ui_state_path).map_err(|error| error.to_string())?;
            let argv = std::env::args().skip(1).collect::<Vec<_>>();
            if let Err(error) = crate::release::pr_preview_launcher::request_environment_restart(&argv) {
                let rollback = ui_state::write_ui_state_strict(&[("linuxNativeTitleBar".into(), previous)], &self.ui_state_path);
                return Err(match rollback { Ok(()) => error, Err(rollback) => format!("{error}; restore title bar preference: {rollback}") });
            }
            Ok("relaunching".into())
        })();
        if let Err(error) = &result { self.failure(error.clone()); }
        result
    }

    fn emit_set_notify(&mut self, on: bool) { let result = self.save_pref("notifyEnabled", json!(on)); self.finish(result); }
    fn open_external(&mut self, url: &str) {
        let result = crate::apps::desktop::src::main::shell::external_links::open_external_url(url);
        self.finish(result);
    }

    fn save_default_open_in_target(&mut self, app_id: &str) {
        let result = (|| {
            let mut storage = DesktopStringStorage::shared();
            crate::packages::app_components::src::lib::open_in_target::save_default_open_in_target(&mut storage, app_id);
            let errors = storage.take_errors();
            if !errors.is_empty() { return Err(errors.join("; ")); }
            self.save_pref("openInDefaultTarget", json!(app_id))
        })();
        self.finish(result);
    }

    fn set_dock_icon_choice(&mut self, choice: &str) {
        let result = self.native(NativeSettingsRequest::DockIcon(choice.into())).and_then(|_| {
            ui_state::write_ui_state_strict(&[("dockIconChoice".into(), Some(json!(choice)))], &self.ui_state_path).map_err(|error| error.to_string())
        });
        self.finish(result);
    }

    fn download_trace_log(&mut self) {
        let result = ui_state::load_ui_state_strict(&self.ui_state_path).map_err(|error| error.to_string()).and_then(|prefs| {
            crate::apps::desktop::src::main::diagnostics::diagnostics_export::export_diagnostics_zip(
                self.server_version.as_deref().unwrap_or(""), &self.daemon_endpoint(), ui_state::initial_locale().as_str(),
                prefs.get("colorScheme").and_then(Value::as_str).unwrap_or("system"),
                &prevent_lid_sleep::get_prevent_system_sleep(), self.session_count, self.selected_session.as_deref(), self.shortcut_count,
            )
        }).and_then(|path| {
            let text = crate::packages::app_i18n::src::i18n::tr_fmt(ui_state::initial_locale(), "诊断日志已导出: {}", &[path.to_string_lossy().to_string()]);
            self.native(NativeSettingsRequest::Notify("info".into(), text))?;
            Ok(())
        });
        self.finish(result);
    }

    fn refresh_runtime_environment(&mut self) -> bool {
        use crate::apps::desktop::src::renderer::composables::useRuntimeEnvironment::{DesktopRuntimeEnvironmentBridge, RuntimeEnvironmentBridge};
        let result = DesktopRuntimeEnvironmentBridge::default().get_runtime_environment_state().and_then(|state| {
            if !state.available { return Err(self.translate("settings.runtimeEnvironmentUnavailable")); }
            self.native(NativeSettingsRequest::RuntimeEnvironment).map(|_| ())
        });
        self.finish(result)
    }

    fn copy_text(&mut self, text: &str) -> bool {
        match self.native(NativeSettingsRequest::Copy(text.into())) {
            Ok(_) => { self.last_copied = Some(text.into()); true }
            Err(error) => { self.failure(error); false }
        }
    }

    fn set_auto_download(&mut self, on: bool) {
        let result = ui_state::write_ui_state_strict(&[("updateAutoDownload".into(), Some(json!(on)))], &self.ui_state_path)
            .map_err(|error| error.to_string()).and_then(|()| self.native(NativeSettingsRequest::AutoDownload(on)).map(|_| ()));
        self.finish(result);
    }

    fn check_and_open_update(&mut self) -> String {
        let result = (|| {
            self.native(NativeSettingsRequest::UpdateChecking)?;
            let backend = self.backend_tx.clone().ok_or("Desktop update message receiver is unavailable")?;
            let (result_tx, result_rx) = sync_channel(1);
            std::thread::Builder::new().name("settings-update-status".into()).spawn(move || {
                let (tx, rx) = channel();
                std::thread::scope(|scope| {
                    scope.spawn(move || crate::apps::desktop::src::main::release::updater::update_check_worker(tx, true));
                    for message in rx {
                        if let BackendMsg::UpdateCheckOutcome(outcome, _, _) = &message { let _ = result_tx.try_send(outcome.clone()); }
                        if backend.send(message).is_err() { break; }
                    }
                });
            }).map_err(|error| error.to_string())?;
            result_rx.recv().map_err(|_| "Update check ended without an outcome".to_string())
        })();
        match result { Ok(outcome) => outcome, Err(error) => { self.failure(error); "error".into() } }
    }

    fn emit_update_config(&mut self, patch: &Value) { let result = self.update_config_api(patch); self.finish(result); }
    fn confirm_global_agents_md_discard(&mut self) -> bool {
        if !self.agents_md_dirty { return true; }
        let confirmed = self.confirm_dialog("settings.globalAgentsMdDiscardTitle", "settings.globalAgentsMdDiscardMessage");
        if confirmed {
            let result = self.native(NativeSettingsRequest::DiscardAgentsMd).map(|_| ());
            if !self.finish(result) { return false; }
            self.agents_md_dirty = false;
        }
        confirmed
    }
    fn confirm_default_tools_discard(&mut self) -> bool {
        if !self.default_tools_dirty { return true; }
        let confirmed = self.confirm_dialog("settings.defaultToolsDiscardTitle", "settings.defaultToolsDiscardMessage");
        if confirmed {
            let result = self.native(NativeSettingsRequest::DiscardDefaultTools).map(|_| ());
            if !self.finish(result) { return false; }
            self.default_tools_dirty = false;
        }
        confirmed
    }
    fn emit_close(&mut self) { let result = self.native(NativeSettingsRequest::Close).map(|_| ()); self.finish(result); }
    fn update_config_api(&mut self, patch: &Value) -> Result<(), String> {
        let result = self.update_wire_config(&client::to_wire_config_patch(patch));
        if let Err(error) = &result { self.last_error = Some(error.clone()); }
        result
    }
    fn load_archived_sessions(&mut self) -> Result<Vec<Value>, String> {
        let result = self.archived_page();
        if let Err(error) = &result { self.last_error = Some(error.clone()); }
        result
    }

    fn restore_session(&mut self, id: &str) -> bool {
        let result = (|| {
            self.request("POST", &format!("/api/v1/sessions/{}:restore", url_escape_segment(id)), Some(json!({})))?;
            self.native(NativeSettingsRequest::SessionChanged(id.into(), false))?;
            self.refresh_session_list()
        })();
        self.finish(result)
    }

    fn delete_session_with_toast(&mut self, id: &str) {
        let result = (|| {
            let session = self.archived_sessions.iter().find(|session| session["id"].as_str() == Some(id)).cloned()
                .map(Ok).unwrap_or_else(|| self.request("GET", &client::find_session_path(id), None))?;
            let session = session.get("session").unwrap_or(&session);
            let worktree = session.get("worktree").filter(|value| value["path"].as_str().is_some() && value["setup"]["status"].as_str() != Some("local"));
            let title = session["title"].as_str().unwrap_or(id);
            let locale = ui_state::initial_locale();
            let translate = |key: &str, params: &[(&str, String)]| settings_translation(locale, key, params);
            let mut remove_worktree = worktree.is_some();
            let mut branch: Option<String> = None;
            let mut other_sessions = 0;
            let mut risk = None;
            if let Some(worktree) = worktree {
                let path = worktree["path"].as_str().ok_or("Worktree path is missing")?;
                let host = session.get("host_id").or_else(|| session.get("hostId")).and_then(Value::as_str).unwrap_or("");
                let inspect_path = if host.is_empty() { "/api/v1/worktrees:inspect".into() }
                    else { format!("/api/v1/hosts/{}/proxy/api/v1/worktrees:inspect", url_escape_segment(host)) };
                let inspection = self.request("POST", &inspect_path, Some(json!({"paths": [path]})))?;
                if inspection["errors"][path]["code"].as_i64() == Some(crate::packages::app_core::src::api::errors::WORKTREE_NOT_FOUND_CODE) {
                    remove_worktree = false;
                } else if let Some(fresh) = inspection["items"].as_array().and_then(|items| items.iter().find(|item| item["path"].as_str() == Some(path))) {
                    other_sessions = fresh["sessions"].as_array().map(|sessions| sessions.iter().filter(|session| session["id"].as_str() != Some(id)).count()).unwrap_or(0);
                    branch = fresh["branch"].as_str().map(str::to_string);
                    risk = match (fresh["uncommitted_files"].as_f64(), fresh["unpushed_commits"].as_f64()) {
                        (Some(files), Some(commits)) => Some(crate::packages::app_client::src::lib::worktree_manage::WorktreeDeleteRisk { uncommitted_files: files, unpushed_commits: commits, detached: Some(branch.is_none()) }),
                        _ => None,
                    };
                }
            }
            let can_delete_branch = remove_worktree && other_sessions == 0 && branch.is_some();
            let message = if remove_worktree {
                crate::packages::app_client::src::lib::worktree_manage::worktree_session_delete_rows(
                    &crate::packages::app_client::src::lib::worktree_manage::WorktreeSessionDeleteInput { title, other_sessions: other_sessions as f64, risk, delete_branch: can_delete_branch }, &translate,
                ).into_iter().map(|row| row.text).collect::<Vec<_>>().join("\n\n")
            } else { translate("sidebar.deleteConfirmMessage", &[("title", title.into())]) };
            let mut choices = vec![self.translate("common.cancel"), self.translate("sidebar.deleteConfirmButton")];
            if can_delete_branch { choices.push(translate("worktreeManage.alsoDeleteNamedBranch", &[("branch", branch.clone().unwrap_or_default())])); }
            let selection = self.native(NativeSettingsRequest::Choose { title: self.translate("sidebar.deleteConfirmTitle"), message, choices })?;
            let choice = selection.as_u64().unwrap_or(0);
            if choice == 0 { return Ok(()); }
            let result = self.request("POST", &format!("/api/v1/sessions/{}:delete", url_escape_segment(id)),
                Some(json!({"remove_worktree": remove_worktree, "delete_branch": can_delete_branch && choice == 2})))?;
            if result["deleted"].as_bool() != Some(true) { return Err("Daemon did not confirm session deletion".into()); }
            self.deleted_sessions.insert(id.into());
            self.native(NativeSettingsRequest::SessionChanged(id.into(), true))?;
            self.refresh_session_list()?;
            if result["worktree"]["outcome"].as_str() == Some("failed") {
                let message = format!("{}\n{}\n{}", self.translate("worktreeManage.toastSessionDirectoryKept"), result["worktree"]["reason"].as_str().unwrap_or(""), result["worktree"]["output"].as_str().unwrap_or(""));
                self.notify("warning", &message);
            } else { self.notify("info", "sidebar.deleteToast"); }
            Ok(())
        })();
        self.finish(result);
    }

    fn is_session_deleted(&self, id: &str) -> bool { self.deleted_sessions.contains(id) }
    fn select_session(&mut self, id: &str) { let result = self.native(NativeSettingsRequest::SelectSession(id.into())).map(|_| ()); self.finish(result); }
    fn notify(&mut self, severity: &str, key: &str) {
        let text = if key == "settings.githubTokenFailed" {
            settings_translation(ui_state::initial_locale(), key, &[("message", self.last_error.clone().unwrap_or_default())])
        } else { self.translate(key) };
        self.notifications.push((severity.into(), text.clone()));
        if self.notifications.len() > 32 { self.notifications.remove(0); }
        if let Err(error) = self.native(NativeSettingsRequest::Notify(severity.into(), text)) { self.last_error = Some(error); }
    }
    fn track_setting_changed(&mut self, key: &str, value: &str) {
        if self.last_error.is_none() {
            crate::apps::desktop::src::main::diagnostics::track::track_desktop_event("settings_changed", json!({"key": key, "value": value, "source_panel": "settings"}));
        }
    }
    fn translate_exists(&self, key: &str) -> bool { self.translate(key) != key }
    fn translate(&self, key: &str) -> String { settings_translation(ui_state::initial_locale(), key, &[]) }
    fn workspace_of_session(&self, session: &Value) -> (String, String, Option<String>) {
        archived_workspace_of(session, &self.workspaces, &self.hosts)
    }
    fn server_version(&self) -> Option<String> { self.server_version.clone().or_else(|| self.meta["server_version"].as_str().map(str::to_string)) }
    fn daemon_endpoint(&self) -> String { self.http.as_ref().map(|http| format!("http://{}", http.addr)).unwrap_or_else(|| self.daemon_endpoint.clone()) }
}

pub(super) fn archived_workspace_of(session: &Value, workspaces: &[Value], hosts: &[Value]) -> (String, String, Option<String>) {
    let cwd = session["cwd"].as_str().unwrap_or("");
    let id = session.get("workspace_id").or_else(|| session.get("workspaceId")).and_then(Value::as_str).filter(|id| !id.is_empty());
    let session_host = session.get("host_id").or_else(|| session.get("hostId")).and_then(Value::as_str).unwrap_or("");
    let workspace = workspaces.iter().find(|workspace| id.map(|id| workspace["id"].as_str() == Some(id)).unwrap_or_else(|| {
        let host = workspace.get("host_id").or_else(|| workspace.get("hostId")).and_then(Value::as_str).unwrap_or("");
        host == session_host && !cwd.is_empty() && crate::packages::app_core::src::lib::root_key::workspaceRootKey(workspace["root"].as_str().unwrap_or(""))
            == crate::packages::app_core::src::lib::root_key::workspaceRootKey(cwd)
    }));
    match workspace {
        Some(workspace) => {
            let root = workspace["root"].as_str().unwrap_or(cwd);
            let host = workspace.get("host_id").or_else(|| workspace.get("hostId")).and_then(Value::as_str).unwrap_or("");
            let host_name = hosts.iter().find(|entry| entry["id"].as_str() == Some(host)).and_then(|entry| entry["name"].as_str()).filter(|name| !name.is_empty()).unwrap_or(host);
            let short = workspace.get("short_path").or_else(|| workspace.get("shortPath")).and_then(Value::as_str).unwrap_or(root);
            let path = if host.is_empty() { short.into() } else { format!("{host_name}: {short}") };
            (workspace["id"].as_str().unwrap_or("").into(), workspace["name"].as_str().filter(|name| !name.is_empty()).unwrap_or(root).into(), Some(path))
        }
        None => (crate::packages::app_core::src::lib::root_key::workspaceRootKey(cwd), crate::packages::app_core::src::lib::native_path::native_path(cwd), None),
    }
}

pub(super) fn settings_translation(locale: Locale, key: &str, params: &[(&str, String)]) -> String {
    static MESSAGES: OnceLock<std::collections::BTreeMap<String, Value>> = OnceLock::new();
    let messages = MESSAGES.get_or_init(crate::packages::app_i18n::src::createKimiI18n::default_messages);
    let resolve = |locale: &str| messages.get(locale).and_then(|tree| crate::packages::i18n_shared::src::core::resolve_message(tree, key));
    let mut text = resolve(locale.as_str()).or_else(|| resolve("en")).unwrap_or_else(|| key.into());
    if let Some(count) = params.iter().find(|(name, _)| *name == "n").and_then(|(_, value)| value.parse::<f64>().ok()) {
        let forms = text.split('|').collect::<Vec<_>>();
        if forms.len() > 1 {
            let index = if forms.len() == 2 { usize::from(count != 1.0) } else if count == 0.0 { 0 } else if count == 1.0 { 1 } else { 2 };
            text = forms[index].trim().into();
        }
    }
    for (key, value) in params { text = text.replace(&format!("{{{key}}}"), value); }
    text
}

pub enum SettingsAction {
    RunningSendMode(String), Experimental(String, bool), Beta(bool), Notify(bool), ColorScheme(String), FontScale(String),
    Vibrancy(bool), PreventSleep(String), PreventLidSleep(bool), RepairLidSleep, NativeTitleBar(bool), OpenExternal(String),
    OpenIn(String), DockIcon(String), ExportLog, RuntimeEnvironment, CopyVersion, CopyAddress, AutoDownload(bool), CheckUpdate,
    Config(Value), LocalPreferences(Value), GitHubToken(String), LoadArchived, Restore(String), Delete(String), SelectSession(String), Close, Tab(String),
}

impl SettingsAction {
    fn run(self, controller: &mut SettingsDialogController, host: &mut DesktopSettingsDialogHost) -> Result<(), String> {
        match self {
            Self::RunningSendMode(mode) => controller.on_running_send_mode_change(host, &mode),
            Self::Experimental(id, on) => match id.as_str() {
                "context_inspector" => controller.on_context_inspector_change(host, on),
                "notify_user" => controller.on_notify_user_change(host, on),
                "session_mentions" => controller.on_session_mentions_change(host, on),
                "sidebar_multi_tab" => controller.on_sidebar_tabs_change(host, on),
                "tower" => controller.on_tower_change(host, on),
                "auto_review" => controller.on_auto_review_change(host, on),
                _ => controller.on_other_experimental_feature_change(host, &id, on),
            },
            Self::Beta(on) => controller.on_beta_master_change(host, on),
            Self::Notify(on) => controller.on_notify_change(host, on),
            Self::ColorScheme(value) => controller.on_color_scheme(host, &value),
            Self::FontScale(value) => controller.on_font_scale(host, &value),
            Self::Vibrancy(on) => controller.on_vibrancy_change(host, on),
            Self::PreventSleep(mode) => controller.on_prevent_system_sleep_change(host, &mode),
            Self::PreventLidSleep(on) => controller.on_prevent_lid_sleep_change(host, on),
            Self::RepairLidSleep => controller.on_prevent_lid_sleep_repair(host),
            Self::NativeTitleBar(on) => controller.on_native_title_bar_change(host, on),
            Self::OpenExternal(url) => controller.open_agreement(host, &url),
            Self::OpenIn(value) => controller.on_default_open_in_change(host, &value),
            Self::DockIcon(value) => controller.on_dock_icon_change(host, &value),
            Self::ExportLog => controller.export_log(host),
            Self::RuntimeEnvironment => controller.open_runtime_environment(host),
            Self::CopyVersion => controller.copy_server_version(host),
            Self::CopyAddress => controller.copy_server_address(host),
            Self::AutoDownload(on) => controller.on_auto_download_change(host, on),
            Self::CheckUpdate => controller.on_check_update(host),
            Self::Config(patch) => host.update_wire_config(&patch)?,
            Self::LocalPreferences(patch) => {
                for (key, value) in patch.as_object().ok_or("Local preferences patch must be an object")? {
                    match key.as_str() {
                        "fontScale" => controller.on_font_scale(host, value.as_str().ok_or("Invalid font scale")?),
                        "notifyEnabled" => controller.on_notify_change(host, value.as_bool().ok_or("Invalid notification preference")?),
                        "runningSendMode" => controller.on_running_send_mode_change(host, value.as_str().ok_or("Invalid running send mode")?),
                        "openInDefaultTarget" => controller.on_default_open_in_change(host, value.as_str().ok_or("Invalid default open-in target")?),
                        "preventSleep" => controller.on_prevent_system_sleep_change(host, value.as_str().ok_or("Invalid sleep prevention mode")?),
                        "vibrancy" => controller.on_vibrancy_change(host, value.as_bool().ok_or("Invalid vibrancy preference")?),
                        "preventLidSleep" => controller.on_prevent_lid_sleep_change(host, value.as_bool().ok_or("Invalid lid sleep preference")?),
                        "linuxNativeTitleBar" => controller.on_native_title_bar_change(host, value.as_bool().ok_or("Invalid title bar preference")?),
                        _ => { host.save_pref(key, value.clone())?; }
                    }
                    if let Some(error) = &host.last_error { return Err(error.clone()); }
                }
            }
            Self::GitHubToken(token) => {
                controller.github_token = token; controller.save_github_token(host);
                if controller.github_token.is_empty() { host.native(NativeSettingsRequest::Preference("githubTokenSaved".into(), json!(true)))?; }
            }
            Self::LoadArchived => controller.load_all_archived(host),
            Self::Restore(id) => controller.on_restore(host, &id),
            Self::Delete(id) => controller.on_delete_archived(host, &id),
            Self::SelectSession(id) => controller.open_worktree_session(host, &id),
            Self::Close => controller.request_close(host),
            Self::Tab(tab) => controller.set_tab(host, &tab),
        }
        if controller.prevent_system_sleep_failed || controller.prevent_lid_sleep_failed {
            return Err(host.translate(if controller.prevent_lid_sleep_failed { "settings.preventLidSleepFailed" } else { "settings.preventSystemSleepFailed" }));
        }
        host.last_error.clone().map(Err).unwrap_or(Ok(()))
    }
}

impl Desktop {
    pub fn settings_controller_action(&mut self, action: SettingsAction, cx: &mut Context<Self>) {
        if !cx.has_global::<SettingsControllerFlights>() { cx.set_global(SettingsControllerFlights::default()); }
        let flights = cx.global::<SettingsControllerFlights>().0.clone();
        let owner_id = cx.entity_id();
        if let Some(pending) = flights.borrow_mut().get_mut(&owner_id) {
            if pending.len() >= 32 {
                self.settings_error = Some(settings_translation(self.locale(), "common.loading", &[]));
                cx.notify();
            } else { pending.push_back(action); }
            return;
        }
        let Some(window) = self.root_window else {
            self.settings_error = Some("Settings window is unavailable".into()); cx.notify(); return;
        };
        flights.borrow_mut().insert(owner_id, VecDeque::new());
        if let SettingsAction::Config(patch) = &action {
            if let Some(mode) = patch.get("default_permission_mode").and_then(Value::as_str) {
                self.perm_settings_write_pending = Some(self.perm_note_daemon_default_write_initiated(mode));
            }
        }
        let loading_archive = matches!(&action, SettingsAction::LoadArchived);
        let (tx, rx) = sync_channel(8);
        let mut host = DesktopSettingsDialogHost::default();
        let lifetime = SettingsRequestLifetime { cancellation: host.cancellation.clone(), flights, owner: owner_id };
        host.ui = Some(tx.clone());
        host.backend_tx = Some(self.term_tx.clone());
        host.signed_in = self.auth_signed_in == Some(true);
        host.session_count = self.sessions.len();
        host.selected_session = self.selected.clone();
        host.shortcut_count = self.shortcut_overrides.len();
        host.agents_md_dirty = self.agents_md_dirty;
        host.default_tools_dirty = self.tool_draft_dirty;
        for section in ["agent", "advanced", "lab", "general"] {
            if let Some(data) = self.settings_data.get(section) {
                if let Some(config) = data.get("config").filter(|value| value.is_object()) { host.config = config.clone(); }
                if let Some(meta) = data.get("meta").filter(|value| value.is_object()) { host.meta = meta.clone(); }
            }
        }
        host.server_version = host.meta["server_version"].as_str().map(str::to_string);
        if let Some(archived) = self.settings_data.get("archived") {
            host.archived_sessions = archived["items"].as_array().cloned().unwrap_or_default();
            host.workspaces = archived["workspaces"]["items"].as_array().cloned().unwrap_or_default();
        }
        host.hosts = self.settings_data.get("hosts").and_then(|data| data.get("items").or_else(|| data.get("hosts"))).and_then(Value::as_array).cloned().unwrap_or_default();
        let mut controller = SettingsDialogController {
            active_tab: self.settings_section.clone(), native_title_bar: ui_state::is_linux_native_title_bar(&host.ui_state_path),
            global_agents_md_open: self.agents_md_dirty, default_tools_open: self.tool_draft_dirty,
            archived_items: host.archived_sessions.clone(), ..Default::default()
        };
        self.settings_loading = true;
        self.settings_error = None;
        cx.background_executor().spawn(async move {
            let result = action.run(&mut controller, &mut host).and_then(|()| {
                host.native(NativeSettingsRequest::Preference("settingsTab".into(), json!(controller.active_tab)))?;
                if controller.archived_loaded {
                    let payload = json!({"items": controller.archived_items, "workspaces": {"items": host.workspaces}, "hosts": host.hosts});
                    host.native(NativeSettingsRequest::Preference("archivedSessions".into(), payload))?;
                }
                Ok(())
            });
            let _ = tx.send(SettingsBridgeMessage::Finished(result));
        }).detach();
        cx.spawn(async move |owner, cx| {
            let lifetime = lifetime;
            loop {
                let message = match rx.try_recv() {
                    Ok(message) => message,
                    Err(TryRecvError::Empty) => {
                        if owner.update(cx, |_, _| ()).is_err() || window.update(cx, |_, _, _| ()).is_err() { break; }
                        cx.background_executor().timer(Duration::from_millis(12)).await;
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => {
                        let _ = owner.update(cx, |desktop, cx| {
                            desktop.settings_loading = false;
                            if let Some(stamp) = desktop.perm_settings_write_pending.take() { desktop.perm_clear_daemon_default_write_initiated(stamp); }
                            desktop.settings_error = Some("Settings worker disconnected".into()); cx.notify();
                        });
                        break;
                    }
                };
                match message {
                    SettingsBridgeMessage::Finished(result) => {
                        let pending = lifetime.flights.borrow_mut().remove(&owner_id).unwrap_or_default();
                        drop(lifetime);
                        let _ = owner.update(cx, |desktop, cx| {
                            desktop.settings_loading = false;
                            if let Err(error) = result {
                                if let Some(stamp) = desktop.perm_settings_write_pending.take() { desktop.perm_clear_daemon_default_write_initiated(stamp); }
                                if loading_archive && !desktop.settings_fetch_failed.iter().any(|section| section == "archived") {
                                    desktop.settings_fetch_failed.push("archived".into());
                                }
                                desktop.settings_error = Some(error);
                            }
                            for action in pending { desktop.settings_controller_action(action, cx); }
                            cx.notify();
                        });
                        break;
                    }
                    SettingsBridgeMessage::Request(request, reply) => {
                        let result = match request {
                            NativeSettingsRequest::Confirm { title, message, confirm, cancel, notice } => {
                                match window.update(cx, |_, window, cx| {
                                    let labels = if notice { vec![confirm.as_str()] } else { vec![cancel.as_str(), confirm.as_str()] };
                                    window.prompt(PromptLevel::Warning, &title, Some(&message), &labels, cx)
                                }) {
                                    Ok(response) => Ok(json!(response.await == Ok(if notice { 0 } else { 1 }))),
                                    Err(error) => Err(error.to_string()),
                                }
                            }
                            NativeSettingsRequest::Choose { title, message, choices } => {
                                match window.update(cx, |_, window, cx| {
                                    let labels = choices.iter().map(String::as_str).collect::<Vec<_>>();
                                    window.prompt(PromptLevel::Warning, &title, Some(&message), &labels, cx)
                                }) {
                                    Ok(response) => Ok(response.await.map(|index| json!(index)).unwrap_or(Value::Null)),
                                    Err(error) => Err(error.to_string()),
                                }
                            }
                            NativeSettingsRequest::Vibrancy(on) => window.update(cx, |_, window, _cx| {
                                window.set_background_appearance(if on { WindowBackgroundAppearance::Blurred } else { WindowBackgroundAppearance::Opaque });
                                window.refresh(); Value::Null
                            }).map_err(|error| error.to_string()),
                            request => owner.update(cx, |desktop, cx| desktop.apply_native_settings_request(request, cx)).map_err(|error| error.to_string()).and_then(|result| result),
                        };
                        let _ = reply.send(result);
                    }
                }
            }
        }).detach();
        cx.notify();
    }

    fn apply_native_settings_request(&mut self, request: NativeSettingsRequest, cx: &mut Context<Self>) -> Result<Value, String> {
        match request {
            NativeSettingsRequest::Copy(text) => { cx.write_to_clipboard(ClipboardItem::new_string(text)); self.status = self.tr_text("已复制"); }
            NativeSettingsRequest::Preference(key, value) => {
                match key.as_str() {
                    "colorScheme" => { self.theme_scheme = value.as_str().ok_or("Invalid color scheme")?.into(); self.save_ui_state(); }
                    "runningSendMode" => {
                        let mode = crate::packages::app_client::src::composables::useRunningSendMode::RunningSendMode::parse(value.as_str().unwrap_or("")).ok_or("Invalid running send mode")?;
                        self.running_send_steer = mode.as_str() == "steer";
                        self.running_tip_seen = true; self.running_tip_visible = false;
                        self.ui_pref_write("composer.running_send_mode", Some(value.clone()));
                        self.ui_pref_write("notice.running_send_steer_tip_dismissed", Some(json!(true)));
                    }
                    "notifyEnabled" => self.notify_enabled = value.as_bool().ok_or("Invalid notification preference")?,
                    "preventSleep" => self.prevent_sleep_mode = value.as_str().ok_or("Invalid sleep prevention mode")?.into(),
                    "windowMode" => self.window_mode_pref = value.as_str().filter(|mode| matches!(*mode, "fullscreen" | "windowed")).ok_or("Invalid window mode")?.into(),
                    "settingsTab" => { if let Some(tab) = value.as_str() { self.settings_section = tab.into(); } }
                    "archivedSessions" => {
                        self.settings_data.insert("archived".into(), value.clone());
                        self.settings_fetch_failed.retain(|section| section != "archived");
                    }
                    "githubTokenSaved" => self.agent_prefill_pending.push((self.github_token_in.clone(), String::new())),
                    "fontScale" | "fonts" => { refresh_font_cache_from(&read_local_json_for_init()); cx.refresh_windows(); }
                    _ => {}
                }
                for data in self.settings_data.values_mut() {
                    if let Some(local) = data.get_mut("local").and_then(Value::as_object_mut) { local.insert(key.clone(), value.clone()); }
                }
            }
            NativeSettingsRequest::DockIcon(choice) => {
                let parsed = match choice.as_str() { "dark" => dock_icon::DockIconChoice::Dark, "light" => dock_icon::DockIconChoice::Light, _ => return Err("Invalid Dock icon choice".into()) };
                dock_icon::apply_native_dock_icon(parsed)?;
                self.dock_icon_choice = choice;
            }
            NativeSettingsRequest::Notify(severity, text) => {
                self.status = text.clone();
                if severity == "warning" || severity == "error" { self.settings_error = Some(text); }
            }
            NativeSettingsRequest::Close => { self.panel_open = false; }
            NativeSettingsRequest::DiscardAgentsMd => {
                if let Some(saved) = &self.agents_md_text { self.agent_prefill_pending.push((self.agents_md_in.clone(), saved.clone())); }
                self.agents_md_dirty = false; self.agents_md_discard_pending = false;
            }
            NativeSettingsRequest::DiscardDefaultTools => {
                self.tool_draft_dirty = false; self.tool_draft_enabled = None; self.tool_draft_disabled = None;
                self.tool_draft_seed.clear(); self.tool_draft_discard_pending = false;
            }
            NativeSettingsRequest::UpdateChecking => {
                self.update_check_pending = true;
                self.update_check_message = Some(self.tr("settings.updateChecking").into());
            }
            NativeSettingsRequest::SelectSession(id) => self.open_session(id, cx),
            NativeSettingsRequest::ConfigChanged(config, meta) => {
                for data in self.settings_data.values_mut() {
                    if let Some(object) = data.as_object_mut() {
                        if object.contains_key("config") { object.insert("config".into(), config.clone()); }
                        if object.contains_key("meta") && meta.is_object() { object.insert("meta".into(), meta.clone()); }
                    }
                }
                if let Some(stamp) = self.perm_settings_write_pending.take() { self.perm_consume_daemon_default_write_stamp(stamp); }
                let mut agent_data = self.settings_data.get("agent").cloned().unwrap_or_else(|| json!({}));
                agent_data["config"] = config.clone();
                self.term_tx.send(BackendMsg::SettingsData("agent".into(), agent_data)).map_err(|error| error.to_string())?;
                self.settings_data.insert("config".into(), config);
                self.settings_data.remove("lab");
                self.settings_fetch_failed.retain(|section| section != "lab");
                self.cmd_tx.send(UiCmd::SettingsFetch("agent".into())).map_err(|error| error.to_string())?;
                self.cmd_tx.send(UiCmd::FetchMeta).map_err(|error| error.to_string())?;
            }
            NativeSettingsRequest::SessionChanged(id, deleted) => {
                if let Some(items) = self.settings_data.get_mut("archived").and_then(|data| data.get_mut("items")).and_then(Value::as_array_mut) {
                    items.retain(|session| session["id"].as_str() != Some(&id));
                }
                if deleted {
                    self.sessions.retain(|session| session.id != id);
                    self.pinned.retain(|session| session != &id);
                    self.unread.remove(&id); self.last_seen.remove(&id);
                    if self.selected.as_deref() == Some(&id) {
                        self.cmd_tx.send(UiCmd::ClearSession).map_err(|error| error.to_string())?;
                        self.selected = None; self.lines.clear(); self.loaded = false;
                    }
                    self.save_ui_state();
                }
                self.settings_data.remove("worktrees");
            }
            NativeSettingsRequest::AutoDownload(on) => {
                self.cmd_tx.send(UiCmd::UpdateSetAutoDownload(on)).map_err(|error| error.to_string())?;
                self.update_auto_download = on;
            }
            NativeSettingsRequest::RuntimeEnvironment => self.runtime_env_open = true,
            NativeSettingsRequest::Confirm { .. } | NativeSettingsRequest::Choose { .. } | NativeSettingsRequest::Vibrancy(_) => return Err("Window-bound setting was dispatched outside its window".into()),
        }
        cx.notify();
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod settings_host_tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    fn http_at(addr: String) -> Http {
        Http {
            addr, token: Default::default(), token_from_file: false,
            host_router: Default::default(), session_hosts: Default::default(), ws_hosts: Default::default(),
        }
    }

    fn serve(responses: Vec<(&'static str, Value)>) -> (Http, std::thread::JoinHandle<Vec<Value>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let http = http_at(listener.local_addr().unwrap().to_string());
        let worker = std::thread::spawn(move || {
            let mut bodies = Vec::new();
            for (expected, data) in responses {
                let started = std::time::Instant::now();
                let stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(started.elapsed() < Duration::from_secs(5), "missing settings request: {expected}");
                            std::thread::yield_now();
                        }
                        Err(error) => panic!("settings listener: {error}"),
                    }
                };
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(stream);
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                assert_eq!(first, format!("{expected} HTTP/1.1\r\n"));
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" { break; }
                    if let Some((name, value)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") { length = value.trim().parse::<usize>().unwrap(); }
                    }
                }
                let mut bytes = vec![0; length];
                reader.read_exact(&mut bytes).unwrap();
                bodies.push(if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap() });
                let body = json!({"code": 0, "data": data}).to_string();
                write!(reader.get_mut(), "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            bodies
        });
        (http, worker)
    }

    #[core::prelude::v1::test]
    fn settings_config_write_reaches_daemon_ui_and_live_model_receiver() {
        let (http, server) = serve(vec![
            ("POST /api/v1/config", json!({"default_model": "model-a"})),
            ("GET /api/v1/models", json!({"items": []})),
        ]);
        let (ui, requests) = sync_channel(8);
        let (backend, messages) = channel();
        let mut host = DesktopSettingsDialogHost { http: Some(http), ui: Some(ui), backend_tx: Some(backend), ..Default::default() };
        let consumer = std::thread::spawn(move || {
            let SettingsBridgeMessage::Request(request, reply) = requests.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("expected UI request"); };
            match request {
                NativeSettingsRequest::ConfigChanged(config, _) => assert_eq!(config["default_model"], "model-a"),
                other => panic!("unexpected settings request: {other:?}"),
            }
            reply.send(Ok(Value::Null)).unwrap();
        });
        host.update_wire_config(&json!({"default_model": "model-a"})).unwrap();
        assert!(matches!(messages.recv_timeout(Duration::from_secs(5)).unwrap(), BackendMsg::Models(models) if models.is_empty()));
        consumer.join().unwrap();
        assert_eq!(server.join().unwrap()[0], json!({"default_model": "model-a"}));
    }

    #[core::prelude::v1::test]
    fn settings_archived_loads_every_page_and_workspace_host_metadata() {
        let (http, server) = serve(vec![
            ("GET /api/v1/sessions?archived=true&page_size=100&hosts=include", json!({"items": [{"id": "one", "workspace_id": "ws", "host_id": "remote"}], "next_page_token": "next"})),
            ("GET /api/v1/sessions?archived=true&page_size=100&hosts=include&page_token=next", json!({"items": [{"id": "one"}, {"id": "two"}], "next_page_token": null})),
            ("GET /api/v1/workspaces?hosts=include", json!({"items": [{"id": "ws", "root": "/repo", "name": "Project", "host_id": "remote"}]})),
            ("GET /api/v1/hosts", json!({"items": [{"id": "remote", "name": "Remote host"}]})),
        ]);
        let mut host = DesktopSettingsDialogHost { http: Some(http), ..Default::default() };
        assert_eq!(host.load_archived_sessions().unwrap().len(), 2);
        assert_eq!(host.http.as_ref().unwrap().routed_path("/api/v1/sessions/one:restore"), "/api/v1/hosts/remote/proxy/api/v1/sessions/one:restore");
        assert_eq!(host.workspace_of_session(&host.archived_sessions[0]), ("ws".into(), "Project".into(), Some("Remote host: /repo".into())));
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn settings_archived_repeated_cursor_is_an_error_and_preserves_cached_rows() {
        let (http, server) = serve(vec![
            ("GET /api/v1/sessions?archived=true&page_size=100&hosts=include", json!({"items": [{"id": "one"}], "next_page_token": "repeat"})),
            ("GET /api/v1/sessions?archived=true&page_size=100&hosts=include&page_token=repeat", json!({"items": [{"id": "two"}], "next_page_token": "repeat"})),
        ]);
        let saved = vec![json!({"id": "saved"})];
        let mut host = DesktopSettingsDialogHost { http: Some(http), archived_sessions: saved.clone(), ..Default::default() };
        assert!(host.load_archived_sessions().unwrap_err().contains("repeated its cursor"));
        assert_eq!(host.archived_sessions, saved);
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn settings_restore_refreshes_the_real_session_receiver() {
        let (http, server) = serve(vec![
            ("POST /api/v1/sessions/archived:restore", json!({})),
            ("GET /api/v1/sessions?page_size=100&archived=false&sort=updated_at_desc&include=git&hosts=include", json!({"items": []})),
            ("GET /api/v1/sessions?page_size=100&archived=true&sort=updated_at_desc&include=git&hosts=include", json!({"items": []})),
        ]);
        let (ui, requests) = sync_channel(8);
        let (backend, messages) = channel();
        let mut host = DesktopSettingsDialogHost { http: Some(http), ui: Some(ui), backend_tx: Some(backend), ..Default::default() };
        let consumer = std::thread::spawn(move || {
            let SettingsBridgeMessage::Request(request, reply) = requests.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("expected session update"); };
            assert!(matches!(request, NativeSettingsRequest::SessionChanged(id, false) if id == "archived"));
            reply.send(Ok(Value::Null)).unwrap();
        });
        assert!(host.restore_session("archived"));
        assert!(matches!(messages.recv_timeout(Duration::from_secs(5)).unwrap(), BackendMsg::Sessions(sessions) if sessions.is_empty()));
        consumer.join().unwrap();
        assert_eq!(server.join().unwrap()[0], json!({}));
    }

    #[core::prelude::v1::test]
    fn settings_declining_delete_preserves_the_session_without_transport() {
        let (ui, requests) = sync_channel(8);
        let mut host = DesktopSettingsDialogHost {
            http: Some(http_at("127.0.0.1:0".into())), ui: Some(ui),
            archived_sessions: vec![json!({"id": "saved", "title": "Saved"})], ..Default::default()
        };
        let consumer = std::thread::spawn(move || {
            let SettingsBridgeMessage::Request(request, reply) = requests.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("expected delete confirmation"); };
            assert!(matches!(request, NativeSettingsRequest::Choose { choices, .. } if choices.len() == 2));
            reply.send(Ok(json!(0))).unwrap();
        });
        host.delete_session_with_toast("saved");
        assert!(!host.is_session_deleted("saved"));
        assert!(host.last_error.is_none());
        consumer.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn settings_cancelled_request_and_invalid_config_stop_before_transport() {
        let mut host = DesktopSettingsDialogHost { http: Some(http_at("127.0.0.1:0".into())), ..Default::default() };
        host.cancellation.cancel();
        assert_eq!(host.request("GET", "/api/v1/config", None), Err("HTTP request cancelled".into()));
        assert_eq!(host.update_wire_config(&json!([])), Err("Config patch must be an object".into()));
    }

    #[core::prelude::v1::test]
    fn settings_tab_change_respects_real_native_discard_response() {
        let (ui, requests) = sync_channel(8);
        let mut host = DesktopSettingsDialogHost { ui: Some(ui), agents_md_dirty: true, ..Default::default() };
        let consumer = std::thread::spawn(move || {
            let SettingsBridgeMessage::Request(request, reply) = requests.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("expected confirmation"); };
            assert!(matches!(request, NativeSettingsRequest::Confirm { .. }));
            reply.send(Ok(json!(false))).unwrap();
        });
        let mut controller = SettingsDialogController { active_tab: "general".into(), global_agents_md_open: true, ..Default::default() };
        controller.set_tab(&mut host, "agent");
        assert_eq!(controller.active_tab, "general");
        assert!(host.agents_md_dirty);
        consumer.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn settings_workspace_projection_distinguishes_host_roots_and_handles_missing_metadata() {
        let workspaces = vec![
            json!({"id": "local", "root": "/repo", "name": "Local"}),
            json!({"id": "remote", "root": "/repo", "name": "Remote", "hostId": "host", "shortPath": "~/repo"}),
        ];
        let hosts = vec![json!({"id": "host", "name": "Builder"})];
        assert_eq!(archived_workspace_of(&json!({"cwd": "/repo", "workspaceId": "", "hostId": "host"}), &workspaces, &hosts),
            ("remote".into(), "Remote".into(), Some("Builder: ~/repo".into())));
        let fallback = archived_workspace_of(&json!({"cwd": "/missing", "workspace_id": "missing"}), &workspaces, &hosts);
        assert_eq!(fallback.0, crate::packages::app_core::src::lib::root_key::workspaceRootKey("/missing"));
        assert_eq!(fallback.2, None);
    }

    #[core::prelude::v1::test]
    fn settings_known_beta_toggles_can_detach_while_generic_master_rows_stay_locked() {
        assert!(!SettingsDialogController::experimental_toggle_locked("context_inspector", "beta-config", false));
        assert!(SettingsDialogController::experimental_toggle_locked("context_inspector", "beta-config", true));
        assert!(!SettingsDialogController::experimental_toggle_locked("notify_user", "master-env", true));
        assert!(SettingsDialogController::experimental_toggle_locked("notify_user", "env", false));
        assert!(SettingsDialogController::experimental_toggle_locked("other", "beta-config", false));
    }

    #[core::prelude::v1::test]
    fn settings_translation_preserves_unknown_ids_and_fills_failure_details() {
        assert_eq!(settings_translation(Locale::En, "settings.lab.features.unknown.title", &[]), "settings.lab.features.unknown.title");
        for locale in [Locale::En, Locale::Zh] {
            let message = settings_translation(locale, "settings.githubTokenFailed", &[("message", "request failed".into())]);
            assert!(message.contains("request failed"));
            assert!(!message.contains("{message}"));
        }
    }
}
