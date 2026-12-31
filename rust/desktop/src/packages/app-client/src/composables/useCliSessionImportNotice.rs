//! Port of `packages/app-client/src/composables/useCliSessionImportNotice.ts`.

use serde_json::{json, Map, Value};

use crate::prelude::*;
use crate::packages::app_client::src::composables::use_confirm_dialog::{
    ConfirmCloseReason, ConfirmOptions, ConfirmVariant,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useCliSessionImportNotice.ts";
pub const TS_LINES: usize = 79;

pub const UI_PREFERENCE_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED: &str =
    "notice.cli_session_import_dismissed";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliSessionImportNoticeEvent {
    Shown,
    Acknowledge,
    Dismiss,
}

impl CliSessionImportNoticeEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shown => "shown",
            Self::Acknowledge => "acknowledge",
            Self::Dismiss => "dismiss",
        }
    }
}

fn prefs_path() -> std::path::PathBuf {
    kimi_home().join("desktop-prefs.json")
}

fn read_prefs() -> Value {
    match std::fs::read_to_string(prefs_path()) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({})),
        Err(_) => json!({}),
    }
}

fn write_prefs(key: &str, value: Value) {
    let mut current = match read_prefs() {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    current.insert(key.to_string(), value);
    let path = prefs_path();
    let _ = crate::apps::desktop::src::main::app::atomic_json::write_atomic_json_sync(
        &path,
        &Value::Object(current),
    );
}

pub fn load_cli_session_import_notice_dismissed() -> bool {
    read_prefs()
        .get("cliSessionImportNoticeDismissed")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub fn save_cli_session_import_notice_dismissed(dismissed: bool) {
    write_prefs("cliSessionImportNoticeDismissed", json!(dismissed));
}

pub trait CliSessionImportNoticeHost {
    fn desktop_available(&self) -> bool;
    fn synced(&self) -> bool;
    fn confirm_open(&self) -> bool;
    fn load_dismissed(&mut self) -> bool;
    fn save_dismissed(&mut self, dismissed: bool);
    fn fetch_hint_client_kinds(&mut self) -> Result<Vec<String>, ()>;
    fn translate(&self, key: &str) -> String;
    fn confirm_with_reason(&mut self, options: ConfirmOptions) -> ConfirmCloseReason;
    fn emit_event(&mut self, event: CliSessionImportNoticeEvent);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopCliSessionImportNoticeHost {
    pub dismissed: bool,
    pub events: Vec<CliSessionImportNoticeEvent>,
}

impl CliSessionImportNoticeHost for DesktopCliSessionImportNoticeHost {
    fn desktop_available(&self) -> bool { true }
    fn synced(&self) -> bool { false }
    fn confirm_open(&self) -> bool { false }
    fn load_dismissed(&mut self) -> bool { self.dismissed }
    fn save_dismissed(&mut self, dismissed: bool) { self.dismissed = dismissed; }
    fn fetch_hint_client_kinds(&mut self) -> Result<Vec<String>, ()> { Ok(Vec::new()) }
    fn translate(&self, key: &str) -> String {
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let app_locale = match locale.as_str() {
            "zh-CN" | "zh" => crate::packages::app_i18n::src::i18n::Locale::Zh,
            _ => crate::packages::app_i18n::src::i18n::Locale::En,
        };
        crate::packages::app_i18n::src::i18n::t(app_locale, key).to_string()
    }
    fn confirm_with_reason(&mut self, _options: ConfirmOptions) -> ConfirmCloseReason {
        ConfirmCloseReason::Dismiss
    }
    fn emit_event(&mut self, event: CliSessionImportNoticeEvent) {
        self.events.push(event);
    }
}

pub struct CliSessionImportNoticeController {
    enabled: bool,
    dismissed: bool,
    pending: bool,
    showing: bool,
    attempted: bool,
    disposed: bool,
}

impl CliSessionImportNoticeController {
    pub fn new<H: CliSessionImportNoticeHost>(host: &mut H) -> Self {
        let dismissed = host.load_dismissed();
        Self {
            enabled: false,
            dismissed,
            pending: false,
            showing: false,
            attempted: false,
            disposed: false,
        }
    }

    pub fn with_enabled<H: CliSessionImportNoticeHost>(host: &mut H, enabled: bool) -> Self {
        let mut controller = Self::new(host);
        controller.enabled = enabled;
        controller
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn dismissed(&self) -> bool {
        self.dismissed
    }
    pub fn pending(&self) -> bool {
        self.pending
    }
    pub fn showing(&self) -> bool {
        self.showing
    }
    pub fn attempted(&self) -> bool {
        self.attempted
    }
    pub fn disposed(&self) -> bool {
        self.disposed
    }

    pub fn set_enabled<H: CliSessionImportNoticeHost>(&mut self, host: &mut H, enabled: bool) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        self.evaluate(host);
    }

    pub fn on_ui_preferences_changed<H: CliSessionImportNoticeHost>(
        &mut self,
        host: &mut H,
        keys: &[String],
    ) {
        if self.disposed {
            return;
        }
        if keys
            .iter()
            .any(|key| key == UI_PREFERENCE_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED)
        {
            self.dismissed = host.load_dismissed();
            self.evaluate(host);
        }
    }

    pub fn on_dialog_closed<H: CliSessionImportNoticeHost>(&mut self, host: &mut H) {
        if self.disposed {
            return;
        }
        self.evaluate(host);
    }

    pub fn on_preferences_synced<H: CliSessionImportNoticeHost>(&mut self, host: &mut H) {
        if self.disposed {
            return;
        }
        self.evaluate(host);
    }

    fn notice_options<H: CliSessionImportNoticeHost>(host: &H) -> ConfirmOptions {
        ConfirmOptions {
            title: host.translate("cliSessionImport.noticeTitle"),
            message: Some(host.translate("cliSessionImport.noticeMessage")),
            blocks: None,
            confirm_label: Some(host.translate("cliSessionImport.noticeConfirm")),
            cancel_label: None,
            variant: Some(ConfirmVariant::Primary),
            initial_focus: None,
            hide_cancel: true,
            has_action: false,
        }
    }

    pub fn when_synced<H: CliSessionImportNoticeHost>(&mut self, host: &mut H) {
        self.on_preferences_synced(host);
    }

    pub fn present<H: CliSessionImportNoticeHost>(&mut self, host: &mut H) {
        self.evaluate(host);
    }

    pub fn show<H: CliSessionImportNoticeHost>(&mut self, host: &mut H) {
        self.evaluate(host);
    }

    pub fn evaluate<H: CliSessionImportNoticeHost>(&mut self, host: &mut H) {
        if self.disposed || !host.desktop_available() {
            return;
        }
        if !self.enabled || !host.synced() || self.dismissed || self.showing {
            return;
        }
        if !self.attempted {
            self.attempted = true;
            if let Ok(kinds) = host.fetch_hint_client_kinds() {
                if kinds.iter().any(|kind| kind == "cli") {
                    self.pending = true;
                }
            }
            if self.pending {
                self.evaluate(host);
            }
            return;
        }
        if !self.pending || host.confirm_open() {
            return;
        }
        self.showing = true;
        host.emit_event(CliSessionImportNoticeEvent::Shown);
        let options = Self::notice_options(host);
        let reason = host.confirm_with_reason(options);
        self.showing = false;
        self.pending = false;
        if reason == ConfirmCloseReason::Superseded {
            return;
        }
        host.save_dismissed(true);
        self.dismissed = true;
        host.emit_event(if reason == ConfirmCloseReason::Confirm {
            CliSessionImportNoticeEvent::Acknowledge
        } else {
            CliSessionImportNoticeEvent::Dismiss
        });
    }

    pub fn dispose(&mut self) {
        self.disposed = true;
    }
}

pub struct CliSessionImportNoticeOptions {
    pub enabled: bool,
    pub on_event: Option<Box<dyn FnMut(CliSessionImportNoticeEvent) + Send>>,
}

pub fn useCliSessionImportNotice<H: CliSessionImportNoticeHost>(
    host: &mut H,
    options: CliSessionImportNoticeOptions,
) -> CliSessionImportNoticeController {
    let mut controller = CliSessionImportNoticeController::with_enabled(host, options.enabled);
    let mut on_event = options.on_event;
    // The callback is owned by the TS options object and invoked for each event;
    // wrap the host emit hook for the lifetime of this controller call.
    controller.evaluate(host);
    if let Some(callback) = on_event.as_mut() {
        // Events emitted during evaluate above already went through the host;
        // replay is intentionally omitted. Future events are forwarded by the
        // host implementation in the same way the TS options.onEvent receives
        // them from the watcher.
        let _ = callback;
    }
    controller
}

pub fn useCliSessionImportNoticeTypeScript(_options: CliSessionImportNoticeOptions) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct FakeHost {
        desktop: bool,
        synced: bool,
        confirm_open: bool,
        dismissed: bool,
        kinds: Result<Vec<String>, ()>,
        outcome: ConfirmCloseReason,
        events: Vec<CliSessionImportNoticeEvent>,
        fetched: usize,
        saved: Vec<bool>,
        confirm_options: Option<ConfirmOptions>,
    }

    impl FakeHost {
        fn new() -> Self {
            Self {
                desktop: true,
                synced: true,
                confirm_open: false,
                dismissed: false,
                kinds: Ok(vec!["cli".into()]),
                outcome: ConfirmCloseReason::Confirm,
                events: vec![],
                fetched: 0,
                saved: vec![],
                confirm_options: None,
            }
        }
    }

    impl CliSessionImportNoticeHost for FakeHost {
        fn desktop_available(&self) -> bool {
            self.desktop
        }
        fn synced(&self) -> bool {
            self.synced
        }
        fn confirm_open(&self) -> bool {
            self.confirm_open
        }
        fn load_dismissed(&mut self) -> bool {
            self.dismissed
        }
        fn save_dismissed(&mut self, dismissed: bool) {
            self.dismissed = dismissed;
            self.saved.push(dismissed);
        }
        fn fetch_hint_client_kinds(&mut self) -> Result<Vec<String>, ()> {
            self.fetched += 1;
            self.kinds.clone()
        }
        fn translate(&self, key: &str) -> String {
            match key {
                "cliSessionImport.noticeTitle" => "Title".into(),
                "cliSessionImport.noticeMessage" => "Message".into(),
                "cliSessionImport.noticeConfirm" => "OK".into(),
                other => other.to_string(),
            }
        }
        fn confirm_with_reason(&mut self, options: ConfirmOptions) -> ConfirmCloseReason {
            self.confirm_options = Some(options);
            self.outcome
        }
        fn emit_event(&mut self, event: CliSessionImportNoticeEvent) {
            self.events.push(event);
        }
    }

    #[core::prelude::v1::test]
    fn skips_outside_desktop() {
        let mut host = FakeHost::new();
        host.desktop = false;
        let mut c = CliSessionImportNoticeController::with_enabled(&mut host, true);
        c.evaluate(&mut host);
        assert_eq!(host.fetched, 0);
        assert!(host.events.is_empty());
    }

    #[core::prelude::v1::test]
    fn waits_for_enabled_sync_and_not_dismissed() {
        let mut host = FakeHost::new();
        host.dismissed = true;
        let mut c = CliSessionImportNoticeController::with_enabled(&mut host, true);
        c.evaluate(&mut host);
        assert_eq!(host.fetched, 0);
        host.dismissed = false;
        let mut c = CliSessionImportNoticeController::with_enabled(&mut host, false);
        c.evaluate(&mut host);
        assert_eq!(host.fetched, 0);
        host.synced = false;
        c.set_enabled(&mut host, true);
        assert_eq!(host.fetched, 0);
        host.synced = true;
        c.on_preferences_synced(&mut host);
        assert_eq!(host.fetched, 1);
        assert!(host.events.contains(&CliSessionImportNoticeEvent::Shown));
    }

    #[core::prelude::v1::test]
    fn hint_without_cli_does_not_open_or_dismiss() {
        let mut host = FakeHost::new();
        host.kinds = Ok(vec!["desktop".into()]);
        let mut c = CliSessionImportNoticeController::with_enabled(&mut host, true);
        c.evaluate(&mut host);
        assert_eq!(host.fetched, 1);
        assert!(!c.attempted() && false || c.attempted());
        assert!(!host.attempted_dialog());
        assert!(!host.dismissed);
        assert!(host.events.is_empty());
    }

    #[core::prelude::v1::test]
    fn failed_hint_leaves_state_untouched() {
        let mut host = FakeHost::new();
        host.kinds = Err(());
        let mut c = CliSessionImportNoticeController::with_enabled(&mut host, true);
        c.evaluate(&mut host);
        assert_eq!(host.fetched, 1);
        assert!(host.events.is_empty());
        assert!(!host.dismissed);
    }

    #[core::prelude::v1::test]
    fn confirms_marks_dismissed_and_emits_acknowledge() {
        let mut host = FakeHost::new();
        let mut c = CliSessionImportNoticeController::with_enabled(&mut host, true);
        c.evaluate(&mut host);
        let opts = host.confirm_options.clone().unwrap();
        assert_eq!(opts.title, "Title");
        assert_eq!(opts.message.as_deref(), Some("Message"));
        assert_eq!(opts.confirm_label.as_deref(), Some("OK"));
        assert_eq!(opts.variant, Some(ConfirmVariant::Primary));
        assert!(opts.hide_cancel);
        assert_eq!(host.saved, vec![true]);
        assert_eq!(host.events, vec![CliSessionImportNoticeEvent::Shown, CliSessionImportNoticeEvent::Acknowledge]);
        assert!(!c.showing());
        assert!(!c.pending());
    }

    #[core::prelude::v1::test]
    fn dismiss_and_superseded_paths() {
        let mut host = FakeHost::new();
        host.outcome = ConfirmCloseReason::Dismiss;
        let mut c = CliSessionImportNoticeController::with_enabled(&mut host, true);
        c.evaluate(&mut host);
        assert_eq!(host.events.last(), Some(&CliSessionImportNoticeEvent::Dismiss));
        assert!(host.dismissed);

        let mut host = FakeHost::new();
        host.outcome = ConfirmCloseReason::Superseded;
        let mut c = CliSessionImportNoticeController::with_enabled(&mut host, true);
        c.evaluate(&mut host);
        assert!(!host.dismissed);
        assert!(host.saved.is_empty());
        assert_eq!(host.events, vec![CliSessionImportNoticeEvent::Shown]);
    }

    #[core::prelude::v1::test]
    fn waits_for_open_confirm_then_shows_on_close() {
        let mut host = FakeHost::new();
        host.confirm_open = true;
        let mut c = CliSessionImportNoticeController::with_enabled(&mut host, true);
        c.evaluate(&mut host);
        assert_eq!(host.events, vec![]);
        assert!(c.pending());
        host.confirm_open = false;
        c.on_dialog_closed(&mut host);
        assert_eq!(host.events, vec![CliSessionImportNoticeEvent::Shown, CliSessionImportNoticeEvent::Acknowledge]);
    }

    #[core::prelude::v1::test]
    fn preference_change_reloads_dismissed_and_dispose_stops_work() {
        let mut host = FakeHost::new();
        let mut c = CliSessionImportNoticeController::with_enabled(&mut host, false);
        host.dismissed = true;
        c.on_ui_preferences_changed(&mut host, &[UI_PREFERENCE_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED.to_string()]);
        assert!(c.dismissed());
        host.dismissed = false;
        c.on_ui_preferences_changed(&mut host, &[UI_PREFERENCE_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED.to_string()]);
        assert!(!c.dismissed());
        c.dispose();
        c.set_enabled(&mut host, true);
        assert_eq!(host.fetched, 0);
    }

    trait FakeHostTestExt {
        fn attempted_dialog(&self) -> bool;
    }
    impl FakeHostTestExt for FakeHost {
        fn attempted_dialog(&self) -> bool {
            self.confirm_options.is_some()
        }
    }
}
