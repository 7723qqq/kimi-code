//! Port of `apps/desktop/src/renderer/composables/useRemoteControl.ts` (309 lines).
//!
//! The TS composable keeps Vue refs plus a small state machine over the daemon
//! Remote Control API and the desktop restore bridge. Rust keeps the same state
//! machine in a controller struct: every ref becomes a field, the API, the
//! restore bridge and the settle timer are injectable traits, and the
//! generation counters that drop stale async responses are preserved.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::cell::Cell;
use std::rc::Rc;

use crate::packages::app_core::src::api::errors::{DaemonApiError, DaemonError};
use crate::packages::app_core::src::lib::rcDevicesApi::{RcDevice, RcDeviceList};
use crate::packages::app_core::src::api::types::RemoteControlStatus;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useRemoteControl.ts";
pub const TS_LINES: usize = 309;

pub const TS_FUNCTIONS: &[&str] = &["alreadyRunningHolder", "remoteControlErrorText", "useRemoteControl"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("RemoteControlConflictHolder", "interface"),
    ("RemoteControlApi", "type"),
    ("RemoteControlController", "type"),
    ("alreadyRunningHolder", "function"),
    ("remoteControlErrorText", "function"),
    ("useRemoteControl", "function"),
];

/// `REMOTE_CONTROL_ALREADY_RUNNING_CODE`: another process holds the lock.
pub const REMOTE_CONTROL_ALREADY_RUNNING_CODE: i64 = 40928;

/// `scheduleSettlePoll` delay while the status is `starting` or `stopping`.
pub const SETTLE_POLL_DELAY_MS: u64 = 1000;

/// `RemoteControlStatus['state']` values.
pub const REMOTE_CONTROL_STATE_VALUES: &[&str] = &["off", "starting", "on", "stopping"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteControlConflictHolder {
    pub pid: f64,
    pub local_origin: String,
    pub device_id: String,
    pub url: String,
    pub started_at: f64,
}

/// Reads a holder out of a `conflict` / `details` object, requiring every
/// field with the exact JS types (`number` for pid/started_at, string
/// otherwise). Anything else is dropped.
pub fn holder_from_value(value: &Value) -> Option<RemoteControlConflictHolder> {
    Some(RemoteControlConflictHolder {
        pid: value.get("pid").and_then(Value::as_f64)?,
        local_origin: value.get("local_origin").and_then(Value::as_str)?.to_string(),
        device_id: value.get("device_id").and_then(Value::as_str)?.to_string(),
        url: value.get("url").and_then(Value::as_str)?.to_string(),
        started_at: value.get("started_at").and_then(Value::as_f64)?,
    })
}

/// `alreadyRunningHolder`: only a `DaemonApiError` with code 40928 whose
/// details carry every holder field (with the exact JS types) yields a holder.
pub fn alreadyRunningHolder(error: Option<&DaemonError>) -> Option<RemoteControlConflictHolder> {
    let DaemonError::Api(error) = error? else {
        return None;
    };
    if error.code != Some(REMOTE_CONTROL_ALREADY_RUNNING_CODE) {
        return None;
    }
    holder_from_value(error.details.as_ref()?)
}

/// `remoteControlErrorText`: the trimmed error message when non-empty, else
/// the fallback. Non-`Error` values have no message, so they fall back.
pub fn remoteControlErrorText(message: Option<&str>, fallback: &str) -> String {
    let message = message.unwrap_or("").trim();
    if message.is_empty() {
        fallback.to_string()
    } else {
        message.to_string()
    }
}

/// The six daemon calls `RemoteControlApi` picks from `KimiWebApi`.
pub trait RemoteControlApi {
    fn get_remote_control_status(&mut self) -> Result<RemoteControlStatus, DaemonError>;
    fn set_remote_control_enabled(&mut self, enabled: bool) -> Result<RemoteControlStatus, DaemonError>;
    fn list_remote_control_devices(&mut self) -> Result<RcDeviceList, DaemonError>;
    fn rename_remote_control_device(&mut self, device_id: &str, alias: &str) -> Result<(), DaemonError>;
    fn deactivate_remote_control_device(&mut self, device_id: &str) -> Result<(), DaemonError>;
    fn delete_remote_control_device(&mut self, device_id: &str) -> Result<(), DaemonError>;
}

#[derive(Default)]
pub struct DesktopRemoteControlApi;

impl DesktopRemoteControlApi {
    fn invalid_response() -> DaemonError {
        DaemonError::Other { name: Some("InvalidResponse".to_string()), message: "Invalid remote control daemon response".to_string() }
    }

    fn request_status(method: &str, body: Option<Value>) -> Result<RemoteControlStatus, DaemonError> {
        let value = crate::apps::desktop::src::renderer::lib::daemonConnection::request(method, "/api/v1/remote-control", body)?;
        let enabled = value["enabled"].as_bool().ok_or_else(Self::invalid_response)?;
        let state = value["state"].as_str().filter(|state| REMOTE_CONTROL_STATE_VALUES.contains(state)).ok_or_else(Self::invalid_response)?;
        let text = |key| value.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        Ok(RemoteControlStatus {
            enabled, state: state.to_string(), url: text("url"), device_id: text("device_id"), device_name: text("device_name"),
            error: text("error"), conflict: value.get("conflict").cloned().unwrap_or(Value::Null),
            pid: value["pid"].as_f64().unwrap_or_default(), local_origin: text("local_origin"), started_at: value["started_at"].as_f64().unwrap_or_default(),
        })
    }

    fn mutate_device(method: &str, device_id: &str, suffix: &str, body: Option<Value>) -> Result<(), DaemonError> {
        let path = format!("/api/v1/remote-control/devices/{}{suffix}", crate::pathEncoding::url_escape_segment(device_id));
        let value = crate::apps::desktop::src::renderer::lib::daemonConnection::request(method, &path, body)?;
        if value["ok"] == true { Ok(()) } else { Err(Self::invalid_response()) }
    }
}

impl RemoteControlApi for DesktopRemoteControlApi {
    fn get_remote_control_status(&mut self) -> Result<RemoteControlStatus, DaemonError> {
        Self::request_status("GET", None)
    }
    fn set_remote_control_enabled(&mut self, enabled: bool) -> Result<RemoteControlStatus, DaemonError> {
        Self::request_status("POST", Some(json!({ "enabled": enabled })))
    }
    fn list_remote_control_devices(&mut self) -> Result<RcDeviceList, DaemonError> {
        let value = crate::apps::desktop::src::renderer::lib::daemonConnection::request("GET", "/api/v1/remote-control/devices", None)?;
        if !value["devices"].is_array() { return Err(Self::invalid_response()); }
        Ok(crate::packages::app_core::src::lib::rcDevicesApi::parse_rc_device_list(&value))
    }
    fn rename_remote_control_device(&mut self, device_id: &str, alias: &str) -> Result<(), DaemonError> {
        Self::mutate_device("PATCH", device_id, "", Some(json!({ "alias": alias })))
    }
    fn deactivate_remote_control_device(&mut self, device_id: &str) -> Result<(), DaemonError> {
        Self::mutate_device("POST", device_id, "/deactivate", Some(json!({})))
    }
    fn delete_remote_control_device(&mut self, device_id: &str) -> Result<(), DaemonError> {
        Self::mutate_device("DELETE", device_id, "", None)
    }
}

/// The `kimiDesktop` restore bridge; every member is optional in the TS.
pub trait RemoteControlRestoreBridge {
    fn get_restore_state(&mut self) -> Option<Result<RemoteControlRestoreState, String>> {
        None
    }
    fn set_restore_state(&mut self, patch: RemoteControlRestorePatch) -> Option<Result<(), String>> {
        let _ = patch;
        None
    }
    fn on_restore_finished(&mut self, callback: Box<dyn FnMut()>) -> Option<Box<dyn FnOnce()>> {
        let _ = callback;
        None
    }
}

pub struct DesktopRemoteControlRestoreBridge {
    pub state_file: std::path::PathBuf,
    listeners: std::rc::Rc<std::cell::RefCell<Vec<(u64, Box<dyn FnMut()>)>>>,
    next_id: u64,
}

impl Default for DesktopRemoteControlRestoreBridge {
    fn default() -> Self {
        Self {
            state_file: crate::apps::desktop::src::main::app::ui_state::default_ui_state_file(),
            listeners: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
            next_id: 1,
        }
    }
}

impl DesktopRemoteControlRestoreBridge {
    pub fn notify_restore_finished(&mut self) {
        for (_, cb) in self.listeners.borrow_mut().iter_mut() {
            cb();
        }
    }
}

impl RemoteControlRestoreBridge for DesktopRemoteControlRestoreBridge {
    fn get_restore_state(&mut self) -> Option<Result<RemoteControlRestoreState, String>> {
        let st = crate::apps::desktop::src::main::app::ui_state::get_remote_control_restore_state(&self.state_file);
        Some(Ok(RemoteControlRestoreState {
            restoreEnabled: st.restore_enabled,
            previousEnabled: st.previous_enabled,
        }))
    }

    fn set_restore_state(&mut self, patch: RemoteControlRestorePatch) -> Option<Result<(), String>> {
        if let Some(enabled) = patch.restoreEnabled {
            crate::apps::desktop::src::main::app::ui_state::set_remote_control_restore_enabled(enabled, &self.state_file);
        }
        if let Some(prev) = patch.previousEnabled {
            crate::apps::desktop::src::main::app::ui_state::set_remote_control_previous_enabled(prev, &self.state_file);
        }
        Some(Ok(()))
    }

    fn on_restore_finished(&mut self, callback: Box<dyn FnMut()>) -> Option<Box<dyn FnOnce()>> {
        let id = self.next_id;
        self.next_id += 1;
        self.listeners.borrow_mut().push((id, callback));
        let listeners = self.listeners.clone();
        Some(Box::new(move || {
            listeners.borrow_mut().retain(|(existing, _)| *existing != id);
        }))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemoteControlRestoreState {
    pub restoreEnabled: bool,
    pub previousEnabled: bool,
}

/// `setRemoteControlRestoreState(patch)`: only the provided keys are sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemoteControlRestorePatch {
    pub restoreEnabled: Option<bool>,
    pub previousEnabled: Option<bool>,
}

impl RemoteControlRestorePatch {
    pub fn restore_enabled(enabled: bool) -> Self {
        Self { restoreEnabled: Some(enabled), previousEnabled: None }
    }

    pub fn previous_enabled(enabled: bool) -> Self {
        Self { restoreEnabled: None, previousEnabled: Some(enabled) }
    }
}

/// `setTimeout` / `clearTimeout` for the settle poll.
pub trait RemoteControlTimerScheduler {
    fn set_timeout(&mut self, delay_ms: u64) -> u64;
    fn clear_timeout(&mut self, handle: u64);
}

/// How the composable's owner disposes it: `onScopeDispose(dispose)` only runs
/// inside an effect scope, otherwise the caller disposes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteControlDisposal {
    EffectScope,
    CallerOwned,
}

impl RemoteControlDisposal {
    /// `getCurrentScope() !== undefined ? 'effect-scope' : 'caller'`.
    pub fn for_current_scope(in_effect_scope: bool) -> Self {
        if in_effect_scope {
            Self::EffectScope
        } else {
            Self::CallerOwned
        }
    }
}

pub struct RemoteControlController<'a> {
    pub status: Option<RemoteControlStatus>,
    pub statusLoading: bool,
    pub statusError: Option<String>,
    pub toggleError: Option<String>,
    pub conflict: Option<RemoteControlConflictHolder>,
    pub enabling: bool,
    pub disabling: bool,
    pub devices: Option<Vec<RcDevice>>,
    pub devicesLoading: bool,
    pub devicesRefreshing: bool,
    pub devicesError: Option<String>,
    pub takingOver: bool,
    pub conflictDialogOpen: bool,
    pub restoreEnabled: bool,
    pub restoreStateLoading: bool,
    pub restoreStateSaving: bool,
    pub restoreStateError: Option<String>,
    status_generation: u64,
    devices_generation: u64,
    devices_pending: u64,
    settle_timer: Option<u64>,
    disposed: bool,
    record_previous_on_terminal: bool,
    restore_finish_off: Option<Box<dyn FnOnce()>>,
    restore_finished: Rc<Cell<bool>>,
    api: &'a mut dyn RemoteControlApi,
    bridge: Option<&'a mut dyn RemoteControlRestoreBridge>,
}

impl<'a> RemoteControlController<'a> {
    pub fn new(api: &'a mut dyn RemoteControlApi, bridge: Option<&'a mut dyn RemoteControlRestoreBridge>) -> Self {
        Self {
            status: None,
            statusLoading: false,
            statusError: None,
            toggleError: None,
            conflict: None,
            enabling: false,
            disabling: false,
            devices: None,
            devicesLoading: false,
            devicesRefreshing: false,
            devicesError: None,
            takingOver: false,
            conflictDialogOpen: false,
            restoreEnabled: false,
            restoreStateLoading: false,
            restoreStateSaving: false,
            restoreStateError: None,
            status_generation: 0,
            devices_generation: 0,
            devices_pending: 0,
            settle_timer: None,
            disposed: false,
            record_previous_on_terminal: false,
            restore_finish_off: None,
            restore_finished: Rc::new(Cell::new(false)),
            api,
            bridge,
        }
    }

    fn bridge_mut(&mut self) -> Option<&mut (dyn RemoteControlRestoreBridge + 'a)> {
        self.bridge.as_deref_mut()
    }

    /// `status.value?.enabled === true`.
    fn current_enabled(&self) -> bool {
        self.status.as_ref().map(|status| status.enabled).unwrap_or(false)
    }

    fn is_settling(&self) -> bool {
        matches!(self.status.as_ref().map(|status| status.state.as_str()), Some("starting") | Some("stopping"))
    }

    /// `scheduleSettlePoll`: one pending poll at most, none after dispose, and
    /// only while the state is transitional.
    fn schedule_settle_poll(&mut self, timers: &mut dyn RemoteControlTimerScheduler) {
        if self.disposed || self.settle_timer.is_some() || !self.is_settling() {
            return;
        }
        self.settle_timer = Some(timers.set_timeout(SETTLE_POLL_DELAY_MS));
    }

    /// A fired settle timer: clear the handle, reload, reschedule if still
    /// transitional.
    pub fn on_settle_timer(&mut self, timers: &mut dyn RemoteControlTimerScheduler) {
        self.settle_timer = None;
        self.load_status(timers);
        self.schedule_settle_poll(timers);
    }

    /// `dispose`: mark disposed, unsubscribe the restore-finished listener and
    /// clear the settle timer.
    pub fn dispose(&mut self, timers: &mut dyn RemoteControlTimerScheduler) {
        self.disposed = true;
        if let Some(off) = self.restore_finish_off.take() {
            off();
        }
        if let Some(handle) = self.settle_timer.take() {
            timers.clear_timeout(handle);
        }
    }

    /// `loadStatus`: a toggle in flight suppresses the read; a stale
    /// generation drops the response; the conflict is adopted from the status.
    pub fn load_status(&mut self, timers: &mut dyn RemoteControlTimerScheduler) {
        if self.enabling || self.disabling {
            return;
        }
        self.status_generation += 1;
        let generation = self.status_generation;
        if self.status.is_none() {
            self.statusLoading = true;
        }
        let result = self.api.get_remote_control_status();
        if generation != self.status_generation {
            return;
        }
        match result {
            Ok(next) => {
                self.status = Some(next.clone());
                self.record_terminal_previous_state(&next);
                self.statusError = None;
                self.conflict = holder_from_value(&next.conflict);
                self.schedule_settle_poll(timers);
            }
            Err(error) => {
                self.statusError = Some(error.message());
            }
        }
        if generation == self.status_generation {
            self.statusLoading = false;
        }
    }

    /// `loadRestoreState`: reads the restore preference from the bridge.
    pub fn load_restore_state(&mut self) {
        self.restoreStateLoading = true;
        let result = self.bridge_mut().and_then(|bridge| bridge.get_restore_state());
        match result {
            Some(Ok(state)) => {
                self.restoreEnabled = state.restoreEnabled;
                self.restoreStateError = None;
            }
            Some(Err(message)) => self.restoreStateError = Some(message),
            None => {
                self.restoreEnabled = false;
                self.restoreStateError = None;
            }
        }
        self.restoreStateLoading = false;
    }

    /// `setRestoreEnabled`: one save at a time; enabling also records whether
    /// the switch is currently on. A failed save leaves the preference as is.
    pub fn set_restore_enabled(&mut self, enabled: bool) {
        if self.restoreStateSaving {
            return;
        }
        self.restoreStateSaving = true;
        self.restoreStateError = None;
        let result = self
            .bridge_mut()
            .and_then(|bridge| bridge.set_restore_state(RemoteControlRestorePatch::restore_enabled(enabled)));
        match result {
            Some(Ok(())) => {
                if enabled {
                    self.persist_previous_enabled(self.current_enabled());
                }
                self.restoreEnabled = enabled;
            }
            Some(Err(message)) => self.restoreStateError = Some(message),
            None => {
                if enabled {
                    self.persist_previous_enabled(self.current_enabled());
                }
                self.restoreEnabled = enabled;
            }
        }
        self.restoreStateSaving = false;
    }

    /// `persistPreviousEnabled`: best effort, errors are swallowed.
    pub fn persist_previous_enabled(&mut self, enabled: bool) {
        if let Some(bridge) = self.bridge_mut() {
            let _ = bridge.set_restore_state(RemoteControlRestorePatch::previous_enabled(enabled));
        }
    }

    fn record_terminal_previous_state(&mut self, next: &RemoteControlStatus) {
        if !self.record_previous_on_terminal || (next.state != "on" && next.state != "off") {
            return;
        }
        self.record_previous_on_terminal = false;
        self.persist_previous_enabled(next.enabled);
    }

    /// `open`: re-arm after disposal, clear the conflict, subscribe the restore
    /// finished listener once, then load restore state, status and devices.
    pub fn open(&mut self, timers: &mut dyn RemoteControlTimerScheduler) {
        self.disposed = false;
        self.conflict = None;
        if self.restore_finish_off.is_none() {
            let finished = self.restore_finished.clone();
            let subscription = self
                .bridge_mut()
                .and_then(|bridge| bridge.on_restore_finished(Box::new(move || finished.set(true))));
            self.restore_finish_off = subscription;
        }
        self.load_restore_state();
        self.load_status(timers);
        self.refresh_devices();
    }

    /// `onRemoteControlRestoreFinished` fired: reload the status once.
    /// Returns whether an event was pending.
    pub fn flush_restore_finished(&mut self, timers: &mut dyn RemoteControlTimerScheduler) -> bool {
        if !self.restore_finished.replace(false) {
            return false;
        }
        self.load_status(timers);
        true
    }

    /// `setEnabled`: bumps the status generation (stale reads are dropped
    /// later), records the terminal state once, and maps a 40928 enable error
    /// to a conflict instead of a toggle error.
    pub fn set_enabled(&mut self, enabled: bool, timers: &mut dyn RemoteControlTimerScheduler) {
        if self.enabling || self.disabling {
            return;
        }
        self.status_generation += 1;
        self.record_previous_on_terminal = true;
        self.toggleError = None;
        self.conflict = None;
        if enabled {
            self.enabling = true;
        } else {
            self.disabling = true;
        }
        match self.api.set_remote_control_enabled(enabled) {
            Ok(next) => {
                self.status = Some(next.clone());
                self.record_terminal_previous_state(&next);
                self.statusError = None;
                self.schedule_settle_poll(timers);
                self.refresh_devices();
            }
            Err(error) => {
                self.record_previous_on_terminal = false;
                if enabled {
                    if let Some(holder) = alreadyRunningHolder(Some(&error)) {
                        self.conflict = Some(holder);
                        self.enabling = false;
                        self.disabling = false;
                        return;
                    }
                }
                self.toggleError = Some(error.message());
            }
        }
        self.enabling = false;
        self.disabling = false;
    }

    /// `refreshDevices`: a newer refresh supersedes an older response; the
    /// pending count keeps `devicesRefreshing` true while any request is open.
    pub fn refresh_devices(&mut self) {
        self.devices_generation += 1;
        let generation = self.devices_generation;
        self.devices_pending += 1;
        self.devicesRefreshing = true;
        if self.devices.is_none() {
            self.devicesLoading = true;
        }
        let result = self.api.list_remote_control_devices();
        self.devices_pending = self.devices_pending.saturating_sub(1);
        self.devicesRefreshing = self.devices_pending > 0;
        match result {
            Ok(list) => {
                if generation != self.devices_generation {
                    return;
                }
                self.devices = Some(list.devices);
                self.devicesError = None;
            }
            Err(error) => {
                if generation != self.devices_generation {
                    return;
                }
                self.devicesError = Some(error.message());
            }
        }
        if generation == self.devices_generation {
            self.devicesLoading = false;
        }
    }

    pub fn rename_device(&mut self, device_id: &str, alias: &str, timers: &mut dyn RemoteControlTimerScheduler) -> Result<(), DaemonError> {
        self.api.rename_remote_control_device(device_id, alias.trim())?;
        self.load_status(timers);
        self.refresh_devices();
        Ok(())
    }

    pub fn deactivate_device(&mut self, device_id: &str, timers: &mut dyn RemoteControlTimerScheduler) -> Result<(), DaemonError> {
        let current_device = self.status.as_ref().map(|status| status.device_id.as_str()) == Some(device_id);
        self.api.deactivate_remote_control_device(device_id)?;
        if current_device {
            self.persist_previous_enabled(false);
        }
        self.load_status(timers);
        self.refresh_devices();
        Ok(())
    }

    pub fn delete_device(&mut self, device_id: &str, timers: &mut dyn RemoteControlTimerScheduler) -> Result<(), DaemonError> {
        self.api.delete_remote_control_device(device_id)?;
        self.load_status(timers);
        self.refresh_devices();
        Ok(())
    }

    /// `takeover`: deactivate the holder, reloading status and rethrowing when
    /// that fails, otherwise enable locally. A remaining conflict stays.
    pub fn takeover(&mut self, timers: &mut dyn RemoteControlTimerScheduler) -> Result<(), DaemonError> {
        let Some(holder) = self.conflict.clone() else {
            return Ok(());
        };
        if self.takingOver || self.enabling || self.disabling {
            return Ok(());
        }
        self.takingOver = true;
        if let Err(error) = self.api.deactivate_remote_control_device(&holder.device_id) {
            self.load_status(timers);
            self.takingOver = false;
            return Err(error);
        }
        self.set_enabled(true, timers);
        self.takingOver = false;
        Ok(())
    }
}

/// `useRemoteControl(api = getKimiWebApi())`: `getKimiWebApi` is the host's
/// injected API, so the constructor takes it directly.
pub fn useRemoteControl<'a>(api: &'a mut dyn RemoteControlApi, bridge: Option<&'a mut dyn RemoteControlRestoreBridge>) -> RemoteControlController<'a> {
    RemoteControlController::new(api, bridge)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::{json, Value};
    use std::cell::RefCell;

    #[derive(Clone)]
    struct Shared {
        calls: Rc<RefCell<Vec<String>>>,
        status: Rc<RefCell<RemoteControlStatus>>,
        toggled: Rc<RefCell<RemoteControlStatus>>,
        toggle_error: Rc<RefCell<Option<DaemonError>>>,
        devices: Rc<RefCell<Vec<RcDevice>>>,
        devices_error: Rc<RefCell<Option<DaemonError>>>,
        deactivate_error: Rc<RefCell<Option<DaemonError>>>,
        rename_args: Rc<RefCell<Option<(String, String)>>>,
        deactivated: Rc<RefCell<Vec<String>>>,
        deleted: Rc<RefCell<Vec<String>>>,
        status_calls: Rc<Cell<usize>>,
        patches: Rc<RefCell<Vec<RemoteControlRestorePatch>>>,
        listener: Rc<RefCell<Option<Box<dyn FnMut()>>>>,
        off_calls: Rc<Cell<usize>>,
    }

    impl Default for Shared {
        fn default() -> Self {
            Self {
                calls: Rc::default(),
                status: Rc::default(),
                toggled: Rc::default(),
                toggle_error: Rc::default(),
                devices: Rc::default(),
                devices_error: Rc::default(),
                deactivate_error: Rc::default(),
                rename_args: Rc::default(),
                deactivated: Rc::default(),
                deleted: Rc::default(),
                status_calls: Rc::default(),
                patches: Rc::default(),
                listener: Rc::default(),
                off_calls: Rc::default(),
            }
        }
    }

    struct FakeApi {
        shared: Shared,
    }

    impl RemoteControlApi for FakeApi {
        fn get_remote_control_status(&mut self) -> Result<RemoteControlStatus, DaemonError> {
            self.shared.calls.borrow_mut().push("status".into());
            self.shared.status_calls.set(self.shared.status_calls.get() + 1);
            Ok(self.shared.status.borrow().clone())
        }
        fn set_remote_control_enabled(&mut self, enabled: bool) -> Result<RemoteControlStatus, DaemonError> {
            self.shared.calls.borrow_mut().push(format!("toggle:{enabled}"));
            if let Some(error) = self.shared.toggle_error.borrow().clone() {
                return Err(error);
            }
            Ok(self.shared.toggled.borrow().clone())
        }
        fn list_remote_control_devices(&mut self) -> Result<RcDeviceList, DaemonError> {
            self.shared.calls.borrow_mut().push("devices".into());
            if let Some(error) = self.shared.devices_error.borrow().clone() {
                return Err(error);
            }
            Ok(RcDeviceList { devices: self.shared.devices.borrow().clone(), max_devices: Some(3.0) })
        }
        fn rename_remote_control_device(&mut self, device_id: &str, alias: &str) -> Result<(), DaemonError> {
            *self.shared.rename_args.borrow_mut() = Some((device_id.to_string(), alias.to_string()));
            Ok(())
        }
        fn deactivate_remote_control_device(&mut self, device_id: &str) -> Result<(), DaemonError> {
            self.shared.deactivated.borrow_mut().push(device_id.to_string());
            match self.shared.deactivate_error.borrow().clone() {
                Some(error) => Err(error),
                None => Ok(()),
            }
        }
        fn delete_remote_control_device(&mut self, device_id: &str) -> Result<(), DaemonError> {
            self.shared.deleted.borrow_mut().push(device_id.to_string());
            Ok(())
        }
    }

    struct FakeBridge {
        shared: Shared,
        state: Option<Result<RemoteControlRestoreState, String>>,
        set_error: Option<String>,
    }

    impl RemoteControlRestoreBridge for FakeBridge {
        fn get_restore_state(&mut self) -> Option<Result<RemoteControlRestoreState, String>> {
            self.state.clone()
        }
        fn set_restore_state(&mut self, patch: RemoteControlRestorePatch) -> Option<Result<(), String>> {
            self.shared.patches.borrow_mut().push(patch);
            match &self.set_error {
                Some(message) => Some(Err(message.clone())),
                None => Some(Ok(())),
            }
        }
        fn on_restore_finished(&mut self, callback: Box<dyn FnMut()>) -> Option<Box<dyn FnOnce()>> {
            *self.shared.listener.borrow_mut() = Some(callback);
            let off_calls = self.shared.off_calls.clone();
            Some(Box::new(move || off_calls.set(off_calls.get() + 1)))
        }
    }

    #[derive(Default)]
    struct Timers {
        handle: u64,
        pending: Vec<u64>,
        cleared: Vec<u64>,
    }

    impl RemoteControlTimerScheduler for Timers {
        fn set_timeout(&mut self, _: u64) -> u64 {
            self.handle += 1;
            self.pending.push(self.handle);
            self.handle
        }
        fn clear_timeout(&mut self, handle: u64) {
            self.cleared.push(handle);
        }
    }

    fn status(enabled: bool, state: &str) -> RemoteControlStatus {
        RemoteControlStatus { enabled, state: state.to_string(), ..Default::default() }
    }

    fn device(alias: &str) -> RcDevice {
        RcDevice {
            device_id: "device-1".into(),
            alias: alias.into(),
            status: "online".into(),
            platform: "darwin".into(),
            client_version: "Kimi Code/1.0.0".into(),
            local_base_url: "http://127.0.0.1:58627".into(),
            created_at: "2026-01-01T00:00:00.000Z".into(),
            updated_at: "2026-01-01T00:00:00.000Z".into(),
            last_remote_access_at: "2026-01-01T00:00:00.000Z".into(),
        }
    }

    fn daemon_error(code: i64, details: Option<Value>) -> DaemonError {
        DaemonError::Api(DaemonApiError { code: Some(code), message: "already running".into(), request_id: "r".into(), details, timestamp: None, duration_ms: None })
    }

    fn holder_details() -> Value {
        json!({
            "pid": 1234,
            "local_origin": "http://127.0.0.1:58627",
            "device_id": "device-1",
            "url": "https://rc.example.test/devices/device-1/",
            "started_at": 1700000000000i64,
        })
    }

    #[core::prelude::v1::test]
    fn extracts_the_lock_holder_only_from_a_matching_api_error() {
        let holder = alreadyRunningHolder(Some(&daemon_error(REMOTE_CONTROL_ALREADY_RUNNING_CODE, Some(holder_details())))).unwrap();
        assert_eq!(holder.pid, 1234.0);
        assert_eq!(holder.local_origin, "http://127.0.0.1:58627");
        assert_eq!(holder.device_id, "device-1");
        assert_eq!(holder.url, "https://rc.example.test/devices/device-1/");
        assert_eq!(holder.started_at, 1700000000000.0);
        assert_eq!(alreadyRunningHolder(None), None);
        assert_eq!(alreadyRunningHolder(Some(&daemon_error(40001, Some(holder_details())))), None);
        assert_eq!(alreadyRunningHolder(Some(&daemon_error(REMOTE_CONTROL_ALREADY_RUNNING_CODE, Some(json!({}))))), None);
        // A string pid fails the exact JS type check.
        let mut wrong = holder_details();
        wrong["pid"] = json!("1234");
        assert_eq!(alreadyRunningHolder(Some(&daemon_error(REMOTE_CONTROL_ALREADY_RUNNING_CODE, Some(wrong)))), None);
        let mut missing = holder_details();
        missing.as_object_mut().unwrap().remove("started_at");
        assert_eq!(alreadyRunningHolder(Some(&daemon_error(REMOTE_CONTROL_ALREADY_RUNNING_CODE, Some(missing)))), None);
        // A non-API error (network/other) is never a holder, even with a code-like payload.
        let network = DaemonError::Other { name: Some("DaemonApiError".into()), message: "x".into() };
        assert_eq!(alreadyRunningHolder(Some(&network)), None);
    }

    #[core::prelude::v1::test]
    fn error_text_trims_and_falls_back() {
        assert_eq!(remoteControlErrorText(Some("cloud unavailable"), "fallback"), "cloud unavailable");
        assert_eq!(remoteControlErrorText(Some("  padded  "), "fallback"), "padded");
        assert_eq!(remoteControlErrorText(Some(" "), "fallback"), "fallback");
        assert_eq!(remoteControlErrorText(None, "fallback"), "fallback");
    }

    #[core::prelude::v1::test]
    fn open_loads_restore_state_status_and_devices() {
        let shared = Shared::default();
        *shared.status.borrow_mut() = status(false, "off");
        shared.devices.borrow_mut().push(device("Workstation"));
        let mut api = FakeApi { shared: shared.clone() };
        let mut bridge = FakeBridge {
            shared: shared.clone(),
            state: Some(Ok(RemoteControlRestoreState { restoreEnabled: true, previousEnabled: false })),
            set_error: None,
        };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, Some(&mut bridge));
        controller.open(&mut timers);
        assert_eq!(controller.status.as_ref().map(|status| status.enabled), Some(false));
        assert!(controller.restoreEnabled);
        assert_eq!(controller.devices.as_ref().map(|devices| devices[0].alias.clone()), Some("Workstation".to_string()));
        assert!(shared.listener.borrow().is_some());
        // A second open reuses the single restore-finished subscription.
        controller.open(&mut timers);
        assert_eq!(shared.status_calls.get(), 2);
        // The bridge listener flags a reload, flushed once.
        if let Some(callback) = shared.listener.borrow_mut().as_mut() {
            callback();
        }
        assert!(controller.flush_restore_finished(&mut timers));
        assert_eq!(shared.status_calls.get(), 3);
        assert!(!controller.flush_restore_finished(&mut timers));
    }

    #[core::prelude::v1::test]
    fn enabling_restore_preference_captures_the_current_switch() {
        let shared = Shared::default();
        let mut api = FakeApi { shared: shared.clone() };
        let mut bridge = FakeBridge { shared: shared.clone(), state: None, set_error: None };
        let mut controller = RemoteControlController::new(&mut api, Some(&mut bridge));
        controller.status = Some(status(true, "on"));
        controller.set_restore_enabled(true);
        assert!(controller.restoreEnabled);
        assert_eq!(
            *shared.patches.borrow(),
            vec![RemoteControlRestorePatch::restore_enabled(true), RemoteControlRestorePatch::previous_enabled(true)]
        );
        // Unknown status captures `false`.
        controller.status = None;
        controller.set_restore_enabled(true);
        assert_eq!(
            *shared.patches.borrow(),
            vec![
                RemoteControlRestorePatch::restore_enabled(true),
                RemoteControlRestorePatch::previous_enabled(true),
                RemoteControlRestorePatch::restore_enabled(true),
                RemoteControlRestorePatch::previous_enabled(false),
            ]
        );

        // A failed save keeps the preference and records the message.
        let mut api = FakeApi { shared: shared.clone() };
        let mut failing = FakeBridge { shared: shared.clone(), state: None, set_error: Some("denied".into()) };
        let mut controller = RemoteControlController::new(&mut api, Some(&mut failing));
        controller.set_restore_enabled(true);
        assert!(!controller.restoreEnabled);
        assert_eq!(controller.restoreStateError.as_deref(), Some("denied"));

        // No bridge at all: the preference still flips locally.
        let mut api = FakeApi { shared: shared.clone() };
        let mut controller = RemoteControlController::new(&mut api, None);
        controller.set_restore_enabled(true);
        assert!(controller.restoreEnabled);
        assert_eq!(controller.restoreStateError, None);
    }

    #[core::prelude::v1::test]
    fn restore_state_reads_and_errors() {
        let shared = Shared::default();
        let mut api = FakeApi { shared: shared.clone() };
        let mut bridge = FakeBridge {
            shared: shared.clone(),
            state: Some(Ok(RemoteControlRestoreState { restoreEnabled: true, previousEnabled: false })),
            set_error: None,
        };
        let mut controller = RemoteControlController::new(&mut api, Some(&mut bridge));
        controller.load_restore_state();
        assert!(controller.restoreEnabled);
        assert_eq!(controller.restoreStateError, None);
        assert!(!controller.restoreStateLoading);

        let mut api = FakeApi { shared: shared.clone() };
        let mut failing = FakeBridge { shared: shared.clone(), state: Some(Err("boom".into())), set_error: None };
        let mut controller = RemoteControlController::new(&mut api, Some(&mut failing));
        controller.load_restore_state();
        assert!(!controller.restoreEnabled);
        assert_eq!(controller.restoreStateError.as_deref(), Some("boom"));
    }

    #[core::prelude::v1::test]
    fn persists_previous_state_only_after_a_terminal_toggle() {
        let shared = Shared::default();
        *shared.toggled.borrow_mut() = status(true, "on");
        let mut api = FakeApi { shared: shared.clone() };
        let mut bridge = FakeBridge { shared: shared.clone(), state: None, set_error: None };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, Some(&mut bridge));
        controller.set_enabled(true, &mut timers);
        assert_eq!(shared.patches.borrow().last(), Some(&RemoteControlRestorePatch::previous_enabled(true)));

        // A transitional toggle response records nothing...
        *shared.toggled.borrow_mut() = status(false, "starting");
        *shared.status.borrow_mut() = status(false, "off");
        controller.set_enabled(true, &mut timers);
        assert_eq!(shared.patches.borrow().len(), 1);
        // ...the terminal state is recorded when a later read lands.
        controller.load_status(&mut timers);
        assert_eq!(shared.patches.borrow().last(), Some(&RemoteControlRestorePatch::previous_enabled(false)));
    }

    #[core::prelude::v1::test]
    fn settle_poll_reschedules_only_while_transitional() {
        let shared = Shared::default();
        *shared.status.borrow_mut() = status(false, "starting");
        let mut api = FakeApi { shared: shared.clone() };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, None);
        controller.load_status(&mut timers);
        assert_eq!(timers.pending, vec![1]);
        // A second load does not stack timers.
        controller.load_status(&mut timers);
        assert_eq!(timers.pending, vec![1]);
        // The fired poll reloads and stops at a terminal state.
        *shared.status.borrow_mut() = status(true, "on");
        controller.on_settle_timer(&mut timers);
        assert_eq!(controller.settle_timer, None);
        assert_eq!(timers.pending, vec![1]);
        assert_eq!(controller.status.as_ref().map(|status| status.enabled), Some(true));
    }

    #[core::prelude::v1::test]
    fn dispose_clears_the_timer_and_unsubscribes() {
        let shared = Shared::default();
        *shared.status.borrow_mut() = status(false, "stopping");
        let mut api = FakeApi { shared: shared.clone() };
        let mut bridge = FakeBridge { shared: shared.clone(), state: None, set_error: None };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, Some(&mut bridge));
        controller.open(&mut timers);
        let handle = controller.settle_timer.unwrap();
        controller.dispose(&mut timers);
        assert_eq!(timers.cleared, vec![handle]);
        assert_eq!(shared.off_calls.get(), 1);
        assert_eq!(controller.settle_timer, None);
        // Disposed controllers no longer schedule polls.
        controller.load_status(&mut timers);
        assert_eq!(controller.settle_timer, None);
        assert_eq!(timers.pending, vec![handle]);
    }

    #[core::prelude::v1::test]
    fn suppresses_status_reads_while_a_toggle_is_in_flight() {
        let shared = Shared::default();
        let mut api = FakeApi { shared: shared.clone() };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, None);
        controller.enabling = true;
        controller.load_status(&mut timers);
        assert_eq!(shared.status_calls.get(), 0);
        controller.enabling = false;
        controller.disabling = true;
        controller.load_status(&mut timers);
        assert_eq!(shared.status_calls.get(), 0);
        controller.disabling = false;
        controller.load_status(&mut timers);
        assert_eq!(shared.status_calls.get(), 1);
    }

    #[core::prelude::v1::test]
    fn toggles_bump_the_status_generation() {
        let shared = Shared::default();
        let mut api = FakeApi { shared: shared.clone() };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, None);
        let before = controller.status_generation;
        controller.set_enabled(true, &mut timers);
        assert_eq!(controller.status_generation, before + 1);
        controller.load_status(&mut timers);
        assert_eq!(controller.status_generation, before + 2);
        assert!(!controller.enabling);
        assert!(!controller.disabling);
    }

    #[core::prelude::v1::test]
    fn conflict_error_replaces_the_toggle_error() {
        let shared = Shared::default();
        *shared.toggle_error.borrow_mut() = Some(daemon_error(REMOTE_CONTROL_ALREADY_RUNNING_CODE, Some(holder_details())));
        let mut api = FakeApi { shared: shared.clone() };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, None);
        controller.set_enabled(true, &mut timers);
        assert_eq!(controller.conflict.as_ref().map(|holder| holder.pid), Some(1234.0));
        assert_eq!(controller.toggleError, None);
        assert!(!controller.enabling);

        // Any other error surfaces as the toggle error.
        *shared.toggle_error.borrow_mut() = Some(daemon_error(500, None));
        controller.set_enabled(true, &mut timers);
        assert_eq!(controller.toggleError.as_deref(), Some("already running"));
        assert_eq!(controller.conflict, None);
    }

    #[core::prelude::v1::test]
    fn device_refreshes_set_the_list_and_report_errors() {
        let shared = Shared::default();
        shared.devices.borrow_mut().push(device("A"));
        let mut api = FakeApi { shared: shared.clone() };
        let mut controller = RemoteControlController::new(&mut api, None);
        controller.refresh_devices();
        assert_eq!(controller.devices.as_ref().unwrap()[0].alias, "A");
        assert!(!controller.devicesRefreshing);
        assert!(!controller.devicesLoading);
        *shared.devices_error.borrow_mut() = Some(daemon_error(500, None));
        controller.refresh_devices();
        assert_eq!(controller.devicesError.as_deref(), Some("already running"));
        // A failed refresh keeps the last good list.
        assert_eq!(controller.devices.as_ref().unwrap()[0].alias, "A");
    }

    #[core::prelude::v1::test]
    fn rename_trims_and_reloads() {
        let shared = Shared::default();
        let mut api = FakeApi { shared: shared.clone() };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, None);
        controller.rename_device("device-1", "  Renamed  ", &mut timers).unwrap();
        assert_eq!(*shared.rename_args.borrow(), Some(("device-1".to_string(), "Renamed".to_string())));
        assert_eq!(shared.status_calls.get(), 1);
        assert_eq!(shared.calls.borrow().iter().filter(|call| call.as_str() == "devices").count(), 1);
    }

    #[core::prelude::v1::test]
    fn deactivating_the_current_device_clears_previous_state() {
        let shared = Shared::default();
        *shared.status.borrow_mut() = RemoteControlStatus { enabled: true, device_id: "device-1".into(), ..status(true, "on") };
        let mut api = FakeApi { shared: shared.clone() };
        let mut bridge = FakeBridge { shared: shared.clone(), state: None, set_error: None };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, Some(&mut bridge));
        controller.load_status(&mut timers);
        controller.deactivate_device("device-1", &mut timers).unwrap();
        assert_eq!(*shared.deactivated.borrow(), vec!["device-1"]);
        assert_eq!(*shared.patches.borrow(), vec![RemoteControlRestorePatch::previous_enabled(false)]);
        // Another device does not touch the restore state.
        controller.deactivate_device("device-2", &mut timers).unwrap();
        assert_eq!(shared.patches.borrow().len(), 1);
    }

    #[core::prelude::v1::test]
    fn deletes_through_the_registry() {
        let shared = Shared::default();
        let mut api = FakeApi { shared: shared.clone() };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, None);
        controller.delete_device("device-1", &mut timers).unwrap();
        assert_eq!(*shared.deleted.borrow(), vec!["device-1"]);
        assert!(shared.deactivated.borrow().is_empty());
        assert_eq!(shared.status_calls.get(), 1);
    }

    #[core::prelude::v1::test]
    fn takeover_deactivates_then_enables() {
        let shared = Shared::default();
        *shared.toggled.borrow_mut() = status(true, "on");
        let mut api = FakeApi { shared: shared.clone() };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, None);
        controller.conflict = alreadyRunningHolder(Some(&daemon_error(REMOTE_CONTROL_ALREADY_RUNNING_CODE, Some(holder_details()))));
        controller.takeover(&mut timers).unwrap();
        assert_eq!(*shared.deactivated.borrow(), vec!["device-1"]);
        assert_eq!(*shared.calls.borrow(), vec!["toggle:true".to_string(), "devices".to_string()]);
        assert_eq!(controller.status.as_ref().map(|status| status.enabled), Some(true));
        assert_eq!(controller.conflict, None);
        assert!(!controller.takingOver);
        // Without a conflict nothing happens.
        controller.takeover(&mut timers).unwrap();
        assert_eq!(shared.deactivated.borrow().len(), 1);
    }

    #[core::prelude::v1::test]
    fn takeover_reloads_and_rethrows_when_deactivation_fails() {
        let shared = Shared::default();
        let mut with_conflict = status(false, "off");
        with_conflict.conflict = holder_details();
        *shared.status.borrow_mut() = with_conflict;
        *shared.deactivate_error.borrow_mut() = Some(daemon_error(500, None));
        let mut api = FakeApi { shared: shared.clone() };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, None);
        controller.conflict = alreadyRunningHolder(Some(&daemon_error(REMOTE_CONTROL_ALREADY_RUNNING_CODE, Some(holder_details()))));
        let error = controller.takeover(&mut timers).unwrap_err();
        assert_eq!(error.message(), "already running");
        assert!(matches!(error, DaemonError::Api(_)));
        assert_eq!(*shared.calls.borrow(), vec!["status".to_string()]);
        assert!(!controller.takingOver);
        // The reloaded status re-adopts the live holder.
        assert_eq!(controller.conflict.as_ref().map(|holder| holder.device_id.clone()), Some("device-1".to_string()));
        assert_eq!(controller.status.as_ref().map(|status| status.enabled), Some(false));
    }

    #[core::prelude::v1::test]
    fn status_conflict_is_adopted() {
        let shared = Shared::default();
        let mut with_conflict = status(false, "off");
        with_conflict.conflict = holder_details();
        *shared.status.borrow_mut() = with_conflict;
        let mut api = FakeApi { shared: shared.clone() };
        let mut timers = Timers::default();
        let mut controller = RemoteControlController::new(&mut api, None);
        controller.load_status(&mut timers);
        assert_eq!(controller.conflict.as_ref().map(|holder| holder.url.clone()), Some("https://rc.example.test/devices/device-1/".to_string()));
        // An incomplete conflict object is dropped to null.
        shared.status.borrow_mut().conflict = json!({ "pid": 1 });
        controller.load_status(&mut timers);
        assert_eq!(controller.conflict, None);
    }

    #[core::prelude::v1::test]
    fn scope_decides_who_disposes() {
        assert_eq!(RemoteControlDisposal::for_current_scope(true), RemoteControlDisposal::EffectScope);
        assert_eq!(RemoteControlDisposal::for_current_scope(false), RemoteControlDisposal::CallerOwned);
    }
}
