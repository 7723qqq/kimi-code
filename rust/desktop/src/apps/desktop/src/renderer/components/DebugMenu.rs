//! Port of `apps/desktop/src/renderer/components/DebugMenu.vue` (558 lines).
//!
//! Full state & formatting model: build info, PR-preview pill/badge/tooltip,
//! runtime environment target stripping, rollback notice deduplication &
//! formatting, menu positioning, and canary import/update outcome handling.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::collections::HashMap;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/DebugMenu.vue";
pub const TS_LINES: usize = 558;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const DEBUG_MENU_GAP_PX: f64 = 4.0;
pub const DEBUG_MENU_MARGIN_PX: f64 = 8.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebugBuildInfo {
    pub version: String,
    pub sha: String,
    pub short: String,
    pub built: String,
}

impl DebugBuildInfo {
    pub fn new(version: &str, sha: &str, built: &str) -> Self {
        let version = version.trim().to_string();
        let short = if sha.is_empty() {
            String::new()
        } else {
            sha.chars().take(8).collect()
        };
        Self {
            version,
            sha: sha.to_string(),
            short,
            built: built.to_string(),
        }
    }

    pub fn canary_target_version(&self) -> Option<&str> {
        self.version
            .split_once("-canary.")
            .map(|(target, _)| target)
    }

    pub fn commit_path(&self) -> Option<String> {
        if self.sha.is_empty() {
            None
        } else {
            Some(format!("MoonshotAI/kimi-code/commit/{}", self.sha))
        }
    }
}

pub fn debug_branch_label(branch: Option<&str>) -> String {
    match branch.map(str::trim).filter(|s| !s.is_empty()) {
        Some(label) => label.to_string(),
        None => "debug".to_string(),
    }
}

pub fn strip_url_protocol(raw: &str) -> String {
    let without_scheme = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("HTTPS://"))
        .or_else(|| raw.strip_prefix("http://"))
        .or_else(|| raw.strip_prefix("HTTP://"))
        .unwrap_or(raw);
    without_scheme.strip_suffix('/').unwrap_or(without_scheme).to_string()
}

pub fn configured_test_target(overrides: &HashMap<String, String>) -> String {
    let raw = overrides
        .get("KIMI_CODE_BASE_URL")
        .or_else(|| overrides.get("KIMI_CODE_OAUTH_HOST"))
        .or_else(|| overrides.get("KIMI_CODE_REMOTE_CONTROL_RELAY_URL"))
        .or_else(|| overrides.get("KIMI_CODE_HOME"))
        .map(String::as_str)
        .unwrap_or("");
    strip_url_protocol(raw)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebugPrPreviewActive {
    pub pr: u64,
    pub branch: String,
    pub short_sha: String,
    pub commit_sha: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugPrUpdatePhase {
    Pending,
    Ready,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugPrUpdateInfo {
    pub phase: DebugPrUpdatePhase,
    pub latest_short_sha: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebugPrProgress {
    pub phase: String,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
}

pub fn pr_status_badge(
    updating_in_background: bool,
    progress: Option<&DebugPrProgress>,
    update: Option<&DebugPrUpdateInfo>,
    updating_label: &str,
    ready_label: &str,
    outdated_label: &str,
) -> String {
    if updating_in_background {
        if let Some(prog) = progress {
            if prog.phase == "downloading" {
                if let Some(total) = prog.total_bytes.filter(|&t| t > 0) {
                    let downloaded = prog.downloaded_bytes.unwrap_or(0);
                    let pct = ((downloaded as f64 / total as f64) * 100.0).round() as u64;
                    return format!("{}%", pct.min(100));
                }
            }
        }
        return updating_label.to_string();
    }
    match update.map(|u| u.phase) {
        Some(DebugPrUpdatePhase::Ready) => ready_label.to_string(),
        Some(DebugPrUpdatePhase::Pending) => outdated_label.to_string(),
        None => String::new(),
    }
}

pub fn debug_pill_label(
    active_pr: Option<&DebugPrPreviewActive>,
    status_badge: &str,
    runtime_env_applied: bool,
    env_pill_label: &str,
    branch_label: &str,
) -> String {
    if let Some(active) = active_pr {
        let mut parts = vec![format!("PR #{}", active.pr)];
        if !status_badge.is_empty() {
            parts.push(status_badge.to_string());
        }
        if runtime_env_applied {
            parts.push(env_pill_label.to_string());
        }
        return parts.join(" · ");
    }
    if runtime_env_applied {
        env_pill_label.to_string()
    } else {
        branch_label.to_string()
    }
}

pub fn debug_pill_tooltip(
    active_pr: Option<&DebugPrPreviewActive>,
    update: Option<&DebugPrUpdateInfo>,
    runtime_env_applied: bool,
    configured_target: &str,
    env_pill_label: &str,
    branch_label: &str,
    format_ready: impl Fn(&str, &str) -> String,
    format_outdated: impl Fn(&str, &str) -> String,
) -> String {
    let mut parts = vec![match active_pr {
        Some(active) => format!("PR #{} ({})", active.pr, active.branch),
        None => branch_label.to_string(),
    }];
    if let (Some(active), Some(upd)) = (active_pr, update) {
        parts.push(match upd.phase {
            DebugPrUpdatePhase::Ready => format_ready(&active.short_sha, &upd.latest_short_sha),
            DebugPrUpdatePhase::Pending => format_outdated(&active.short_sha, &upd.latest_short_sha),
        });
    }
    if runtime_env_applied {
        if configured_target.is_empty() {
            parts.push(env_pill_label.to_string());
        } else {
            parts.push(format!("{env_pill_label} ({configured_target})"));
        }
    }
    parts.join(" · ")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RollbackNotice {
    pub pr: u64,
    pub commit_sha: String,
    pub short_sha: String,
    pub rolled_back_at: String,
    pub reason: String,
    pub detail: Option<String>,
}

impl RollbackNotice {
    pub fn dedupe_key(&self) -> String {
        format!("{}:{}:{}", self.pr, self.commit_sha, self.rolled_back_at)
    }

    pub fn should_display(&self) -> bool {
        self.reason != "disabled-by-flag"
    }

    pub fn message_key(&self) -> &'static str {
        match self.reason.as_str() {
            "crash-loop" => "settings.prPreviewRollbackCrashLoop",
            "incompatible-host" => "settings.prPreviewRollbackIncompatible",
            "missing-bundle" => "settings.prPreviewRollbackMissing",
            _ => "settings.prPreviewRollbackBootError",
        }
    }

    pub fn format_message(&self, base: &str) -> String {
        match self.detail.as_deref().filter(|s| !s.is_empty()) {
            Some(detail) => format!("{base}\n\n{detail}"),
            None => base.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebugMenuPosition {
    pub top: i64,
    pub left: i64,
}

pub fn position_debug_menu(
    button_left: f64,
    button_top: f64,
    button_bottom: f64,
    menu_height: f64,
    viewport_height: f64,
) -> DebugMenuPosition {
    let mut top = button_bottom + DEBUG_MENU_GAP_PX;
    if top + menu_height > viewport_height - DEBUG_MENU_MARGIN_PX {
        top = (button_top - menu_height - DEBUG_MENU_GAP_PX).max(DEBUG_MENU_MARGIN_PX);
    }
    DebugMenuPosition {
        top: top.round() as i64,
        left: button_left.max(DEBUG_MENU_MARGIN_PX).round() as i64,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebugMenuState {
    pub menu_open: bool,
    pub env_modal_open: bool,
    pub checking: bool,
    pub shown_rollback_key: Option<String>,
    pub shown_env_error: Option<String>,
}

impl DebugMenuState {
    pub fn should_show_rollback(&mut self, notice: &RollbackNotice) -> bool {
        if !notice.should_display() {
            return false;
        }
        let key = notice.dedupe_key();
        if self.shown_rollback_key.as_deref() == Some(key.as_str()) {
            return false;
        }
        self.shown_rollback_key = Some(key);
        true
    }

    pub fn should_show_env_error(&mut self, error: Option<&str>) -> bool {
        let Some(err) = error else {
            return false;
        };
        if self.shown_env_error.as_deref() == Some(err) {
            return false;
        }
        self.shown_env_error = Some(err.to_string());
        true
    }

    /// 1. `closeMenu`
    pub fn close_menu(&mut self) {
        self.menu_open = false;
    }

    /// 2. `toggleMenu`
    pub fn toggle_menu(
        &mut self,
        host: &mut dyn DebugMenuHost,
        button_left: f64,
        button_top: f64,
        button_bottom: f64,
        menu_height: f64,
        viewport_height: f64,
    ) -> Option<DebugMenuPosition> {
        if self.menu_open {
            self.close_menu();
            return None;
        }
        host.refresh_runtime_env();
        if host.active_pr_preview().is_some() {
            host.check_pr_preview_update();
        }
        self.menu_open = true;
        Some(position_debug_menu(button_left, button_top, button_bottom, menu_height, viewport_height))
    }

    /// 3. `onDocClick`
    pub fn on_doc_click(&mut self, inside_pill: bool, inside_menu: bool) -> bool {
        if inside_pill || inside_menu {
            return false;
        }
        self.close_menu();
        true
    }

    /// 4. `showResult`
    pub fn show_result(&self, host: &mut dyn DebugMenuHost, title: &str, message: &str) {
        let close_label = host.translate("common.close");
        host.confirm_alert(title, message, &close_label);
    }

    /// 5. `openCommit`
    pub fn open_commit(&mut self, host: &mut dyn DebugMenuHost, build_info: &DebugBuildInfo) -> bool {
        let Some(path) = build_info.commit_path() else {
            return false;
        };
        self.close_menu();
        host.open_external_url(&format!("https://github.com/{path}"));
        true
    }

    /// 6. `openActivePr`
    pub fn open_active_pr(&mut self, host: &mut dyn DebugMenuHost) -> bool {
        let Some(active) = host.active_pr_preview() else {
            return false;
        };
        self.close_menu();
        host.open_external_url(&format!("https://github.com/MoonshotAI/kimi-code/pull/{}", active.pr));
        true
    }

    /// 7. `openPrPreviewModal`
    pub fn open_pr_preview_modal(&mut self, host: &mut dyn DebugMenuHost) {
        self.close_menu();
        host.open_pr_preview_modal();
    }

    /// 8. `openEnvModal`
    pub fn open_env_modal(&mut self) {
        self.close_menu();
        self.env_modal_open = true;
    }

    /// 9. `onCheck`
    pub fn on_check(&mut self, host: &mut dyn DebugMenuHost) {
        if self.checking {
            return;
        }
        self.close_menu();
        self.checking = true;
        let outcome = host.check_updates();
        let title = host.translate("settings.canaryUpdate");
        match outcome {
            DebugUpdateCheckOutcome::Available => {}
            DebugUpdateCheckOutcome::Latest => {
                let msg = host.translate("settings.updateCheckLatest");
                self.show_result(host, &title, &msg);
            }
            DebugUpdateCheckOutcome::Unsupported => {
                let msg = host.translate("settings.updateCheckUnsupported");
                self.show_result(host, &title, &msg);
            }
            DebugUpdateCheckOutcome::Error => {
                let msg = host.translate("settings.updateCheckFailed");
                self.show_result(host, &title, &msg);
            }
        }
        self.checking = false;
    }

    /// 10. `onImportStable`
    pub fn on_import_stable(&mut self, host: &mut dyn DebugMenuHost) {
        self.close_menu();
        let title = host.translate("settings.canaryImportStableTitle");
        let hint = host.translate("settings.canaryImportStableHint");
        let btn = host.translate("settings.canaryImportStableBtn");
        if !host.confirm_action(&title, &hint, &btn) {
            return;
        }
        match host.import_stable_settings() {
            DebugImportStableOutcome::Relaunching
            | DebugImportStableOutcome::Cancelled
            | DebugImportStableOutcome::Unavailable => {}
            DebugImportStableOutcome::StableRunning => {
                let msg = host.translate("settings.canaryImportStableRunning");
                self.show_result(host, &title, &msg);
            }
            DebugImportStableOutcome::NoStableData => {
                let msg = host.translate("settings.canaryImportStableNoData");
                self.show_result(host, &title, &msg);
            }
            DebugImportStableOutcome::Error(err) => {
                let msg = host.translate_with("settings.canaryImportStableFailed", &err);
                self.show_result(host, &title, &msg);
            }
        }
    }

    /// 11. `onUpdateActivePrPreview`
    pub fn on_update_active_pr_preview(&mut self, host: &mut dyn DebugMenuHost) {
        let Some(active) = host.active_pr_preview() else {
            return;
        };
        if host.pr_preview_busy() {
            return;
        }
        self.close_menu();
        if let Err(message) = host.start_pr_preview(active.pr) {
            let title = host.translate("settings.prPreviewTitle");
            self.show_result(host, &title, &message);
        }
    }

    /// 12. `onSelectProductionEnv`
    pub fn on_select_production_env(&mut self, host: &mut dyn DebugMenuHost) {
        if !host.runtime_env_applied_enabled() {
            self.close_menu();
            return;
        }
        if host.runtime_env_busy() {
            return;
        }
        self.close_menu();
        if let Err(err) = host.switch_to_production_env() {
            let title = host.translate("settings.runtimeEnvironmentTitle");
            let msg = host.translate_with("settings.runtimeEnvironmentSaveFailed", &err);
            self.show_result(host, &title, &msg);
        }
    }

    /// 13. `onSelectTestEnv`
    pub fn on_select_test_env(&mut self, host: &mut dyn DebugMenuHost) {
        if host.runtime_env_applied_enabled() || !host.has_saved_test_overrides() {
            self.open_env_modal();
            return;
        }
        if host.runtime_env_busy() {
            return;
        }
        self.close_menu();
        match host.save_test_env() {
            DebugSaveEnvOutcome::Saved => {}
            DebugSaveEnvOutcome::Invalid => {
                self.env_modal_open = true;
            }
            DebugSaveEnvOutcome::Error(err) => {
                let title = host.translate("settings.runtimeEnvironmentTitle");
                let msg = host.translate_with("settings.runtimeEnvironmentSaveFailed", &err);
                self.show_result(host, &title, &msg);
            }
        }
    }

    /// 14. `onExitPrPreview`
    pub fn on_exit_pr_preview(&mut self, host: &mut dyn DebugMenuHost) {
        self.close_menu();
        if let Err(Some(err)) = host.exit_pr_preview() {
            let title = host.translate("settings.prPreviewTitle");
            self.show_result(host, &title, &err);
        }
    }

    /// 15. `formatRollbackMessage`
    pub fn format_rollback_message(&self, notice: &RollbackNotice, base: &str) -> String {
        notice.format_message(base)
    }
}

pub fn format_rollback_message(notice: &RollbackNotice, base: &str) -> String {
    notice.format_message(base)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugUpdateCheckOutcome {
    Available,
    Latest,
    Unsupported,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugImportStableOutcome {
    Relaunching,
    Cancelled,
    StableRunning,
    NoStableData,
    Unavailable,
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugSaveEnvOutcome {
    Saved,
    Invalid,
    Error(String),
}

pub trait DebugMenuHost {
    fn translate(&self, key: &str) -> String;
    fn translate_with(&self, key: &str, value: &str) -> String;
    fn confirm_alert(&mut self, title: &str, message: &str, close_label: &str);
    fn confirm_action(&mut self, title: &str, message: &str, confirm_label: &str) -> bool;
    fn open_external_url(&mut self, url: &str);
    fn refresh_runtime_env(&mut self);
    fn check_pr_preview_update(&mut self);
    fn active_pr_preview(&self) -> Option<DebugPrPreviewActive>;
    fn pr_preview_busy(&self) -> bool;
    fn open_pr_preview_modal(&mut self);
    fn start_pr_preview(&mut self, pr: u64) -> Result<(), String>;
    fn exit_pr_preview(&mut self) -> Result<(), Option<String>>;
    fn check_updates(&mut self) -> DebugUpdateCheckOutcome;
    fn import_stable_settings(&mut self) -> DebugImportStableOutcome;
    fn runtime_env_applied_enabled(&self) -> bool;
    fn runtime_env_busy(&self) -> bool;
    fn has_saved_test_overrides(&self) -> bool;
    fn switch_to_production_env(&mut self) -> Result<(), String>;
    fn save_test_env(&mut self) -> DebugSaveEnvOutcome;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopDebugMenuHost {
    pub alerts: Vec<(String, String, String)>,
    pub active_preview: Option<DebugPrPreviewActive>,
    pub preview_busy: bool,
    pub runtime_applied: bool,
    pub runtime_busy: bool,
    pub saved_overrides: bool,
}

impl DebugMenuHost for DesktopDebugMenuHost {
    fn translate(&self, key: &str) -> String {
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let app_locale = match locale.as_str() {
            "zh-CN" | "zh" => crate::packages::app_i18n::src::i18n::Locale::Zh,
            _ => crate::packages::app_i18n::src::i18n::Locale::En,
        };
        crate::packages::app_i18n::src::i18n::t(app_locale, key).to_string()
    }
    fn translate_with(&self, key: &str, value: &str) -> String {
        self.translate(key).replace("{value}", value)
    }
    fn confirm_alert(&mut self, title: &str, message: &str, close_label: &str) {
        self.alerts.push((title.to_string(), message.to_string(), close_label.to_string()));
    }
    fn confirm_action(&mut self, _title: &str, _message: &str, _confirm_label: &str) -> bool {
        false
    }
    fn open_external_url(&mut self, _url: &str) {}
    fn refresh_runtime_env(&mut self) {}
    fn check_pr_preview_update(&mut self) {}
    fn active_pr_preview(&self) -> Option<DebugPrPreviewActive> {
        self.active_preview.clone()
    }
    fn pr_preview_busy(&self) -> bool { self.preview_busy }
    fn open_pr_preview_modal(&mut self) {}
    fn start_pr_preview(&mut self, _pr: u64) -> Result<(), String> {
        Err("PR preview requires active release IPC bridge".to_string())
    }
    fn exit_pr_preview(&mut self) -> Result<(), Option<String>> {
        Err(Some("PR preview requires active release IPC bridge".to_string()))
    }
    fn check_updates(&mut self) -> DebugUpdateCheckOutcome {
        DebugUpdateCheckOutcome::Unsupported
    }
    fn import_stable_settings(&mut self) -> DebugImportStableOutcome {
        DebugImportStableOutcome::Unavailable
    }
    fn runtime_env_applied_enabled(&self) -> bool { self.runtime_applied }
    fn runtime_env_busy(&self) -> bool { self.runtime_busy }
    fn has_saved_test_overrides(&self) -> bool { self.saved_overrides }
    fn switch_to_production_env(&mut self) -> Result<(), String> {
        self.runtime_applied = false;
        Ok(())
    }
    fn save_test_env(&mut self) -> DebugSaveEnvOutcome {
        DebugSaveEnvOutcome::Saved
    }
}

pub fn debug_menu_el(
    pill_label: &str,
    tooltip: &str,
    menu_open: bool,
    checking: bool,
    build_info: &DebugBuildInfo,
    active_pr: Option<&DebugPrPreviewActive>,
) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let mut root = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(999.0))
                .border_1()
                .border_color(th.line)
                .bg(th.surface)
                .text_xs()
                .text_color(th.text)
                .child(if pill_label.is_empty() { "debug".to_string() } else { pill_label.to_string() }),
        );
    if menu_open {
        let mut menu = div()
            .w(px(260.0))
            .p(px(8.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(th.line)
            .bg(th.bg)
            .flex()
            .flex_col()
            .gap(px(4.0));
        if !tooltip.is_empty() {
            menu = menu.child(div().text_xs().text_color(th.muted).child(tooltip.to_string()));
        }
        menu = menu.child(
            div()
                .text_xs()
                .text_color(th.text)
                .child(format!("{} {}", build_info.version, build_info.short)),
        );
        if let Some(pr) = active_pr {
            menu = menu.child(
                div()
                    .text_xs()
                    .text_color(th.accent)
                    .child(format!("PR #{} · {}", pr.pr, pr.branch)),
            );
        }
        if checking {
            menu = menu.child(div().text_xs().text_color(th.muted).child("Checking…"));
        }
        root = root.child(menu);
    }
    root.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_info_pill_badge_and_tooltip() {
        let info = DebugBuildInfo::new("2.1.0-canary.4", "abcdef1234567890", "2026-12-28");
        assert_eq!(info.short, "abcdef12");
        assert_eq!(info.canary_target_version(), Some("2.1.0"));
        assert_eq!(info.commit_path().as_deref(), Some("MoonshotAI/kimi-code/commit/abcdef1234567890"));
        assert_eq!(debug_branch_label(Some("  ")), "debug");
        assert_eq!(debug_branch_label(Some("feat/x")), "feat/x");

        let active = DebugPrPreviewActive {
            pr: 42,
            branch: "fix/nav".into(),
            short_sha: "11111111".into(),
            commit_sha: "11111111aaaa".into(),
        };
        let prog = DebugPrProgress {
            phase: "downloading".into(),
            downloaded_bytes: Some(50),
            total_bytes: Some(100),
        };
        let badge = pr_status_badge(true, Some(&prog), None, "Updating", "Ready", "Outdated");
        assert_eq!(badge, "50%");
        let label = debug_pill_label(Some(&active), &badge, true, "Test", "debug");
        assert_eq!(label, "PR #42 · 50% · Test");

        let mut overrides = HashMap::new();
        overrides.insert("KIMI_CODE_HOME".into(), "https://staging.local/".into());
        assert_eq!(configured_test_target(&overrides), "staging.local");

        let upd = DebugPrUpdateInfo {
            phase: DebugPrUpdatePhase::Ready,
            latest_short_sha: "22222222".into(),
        };
        let tooltip = debug_pill_tooltip(
            Some(&active),
            Some(&upd),
            true,
            "staging.local",
            "Test",
            "debug",
            |c, l| format!("ready {c}->{l}"),
            |c, l| format!("outdated {c}->{l}"),
        );
        assert_eq!(tooltip, "PR #42 (fix/nav) · ready 11111111->22222222 · Test (staging.local)");
    }

    #[core::prelude::v1::test]
    fn dedupes_rollback_and_positions_menu() {
        let mut state = DebugMenuState::default();
        let notice = RollbackNotice {
            pr: 7,
            commit_sha: "aaa".into(),
            short_sha: "aaa".into(),
            rolled_back_at: "t1".into(),
            reason: "crash-loop".into(),
            detail: Some("boom".into()),
        };
        assert_eq!(notice.message_key(), "settings.prPreviewRollbackCrashLoop");
        assert_eq!(notice.format_message("Base"), "Base\n\nboom");
        assert!(state.should_show_rollback(&notice));
        assert!(!state.should_show_rollback(&notice));

        let pos = position_debug_menu(2.0, 600.0, 630.0, 120.0, 700.0);
        assert_eq!(pos.top, 476);
        assert_eq!(pos.left, 8);
    }
}
