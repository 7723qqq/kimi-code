//! Port of `apps/desktop/src/renderer/components/PrPreviewModal.vue` (342 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/PrPreviewModal.vue";
pub const TS_LINES: usize = 342;

pub const TS_FUNCTIONS: &[&str] = &[
    "formatBytes",
    "formatFailureKey",
    "progressRatio",
    "canUpdateCurrentInPlace",
    "resolveSubmitValue",
    "pullRequestUrl",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub open: bool,
}

pub fn format_bytes(bytes: f64) -> String {
    if !bytes.is_finite() || bytes <= 0.0 {
        return "0 B".to_string();
    }
    if bytes < 1024.0 {
        return format!("{} B", bytes.round() as u64);
    }
    if bytes < 1024.0 * 1024.0 {
        return format!("{:.1} KB", bytes / 1024.0);
    }
    format!("{:.1} MB", bytes / (1024.0 * 1024.0))
}

pub fn format_failure_key(code: &str, has_detail: bool) -> Option<&'static str> {
    match code {
        "invalid-pr" => Some("settings.prPreviewErrInvalidPr"),
        "not-found" => Some("settings.prPreviewErrNotFound"),
        "fork-not-allowed" => Some("settings.prPreviewErrForkBlocked"),
        "artifact-not-ready" => Some(if has_detail {
            "settings.prPreviewErrNotReady"
        } else {
            "settings.prPreviewErrNotReadyNoSha"
        }),
        "incompatible-abi" => Some("settings.prPreviewHostIncompatible"),
        "unavailable" => Some("settings.prPreviewChannelUnavailable"),
        "corrupt-bundle" => Some("settings.prPreviewErrCorrupt"),
        "network-error" => Some("settings.prPreviewErrNetwork"),
        _ => None,
    }
}

pub fn progress_ratio(phase: &str, downloaded_bytes: Option<f64>, total_bytes: Option<f64>) -> Option<f64> {
    if phase == "downloading" {
        if let Some(total) = total_bytes.filter(|t| *t > 0.0) {
            return Some((downloaded_bytes.unwrap_or(0.0) / total).min(1.0));
        }
        return None;
    }
    if phase == "ready" {
        return Some(1.0);
    }
    None
}

pub fn can_update_current_in_place(
    pr_input: &str,
    has_active: bool,
    update_phase: Option<&str>,
) -> bool {
    pr_input.trim().is_empty() && has_active && update_phase == Some("ready")
}

pub fn resolve_submit_value(
    pr_input: &str,
    active_pr: Option<u64>,
    update_phase: Option<&str>,
) -> Option<String> {
    let typed = pr_input.trim();
    if !typed.is_empty() {
        return Some(typed.to_string());
    }
    if can_update_current_in_place(pr_input, active_pr.is_some(), update_phase) {
        return active_pr.map(|pr| pr.to_string());
    }
    None
}

pub fn pull_request_url(pr_number: u64) -> String {
    format!("https://github.com/MoonshotAI/kimi-code/pull/{pr_number}")
}


use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone, Debug, PartialEq)]
pub struct PreviewProgress {
    pub phase: String,
    pub pr: u64,
    pub downloaded_bytes: Option<f64>,
    pub total_bytes: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrPreviewModalEvent {
    UpdateOpen(bool),
    RefreshState,
    CheckUpdate,
    Start(String),
    Exit,
    OpenUrl(String),
}

#[derive(Clone, Debug)]
pub struct PrPreviewModalState {
    pub props: Props,
    pub locale: Locale,
    pub pr_input: String,
    pub error_message: Option<String>,
    pub exiting: bool,
    pub busy: bool,
    pub active_pr: Option<u64>,
    pub active_update_phase: Option<String>,
    pub requested_pr_input: Option<String>,
    pub progress: Option<PreviewProgress>,
    pub cancelling: bool,
    pub notice: Option<String>,
    pub seen_rollback: Option<String>,
    pub focus_input: bool,
    pub events: Vec<PrPreviewModalEvent>,
}

impl Default for PrPreviewModalState {
    fn default() -> Self {
        Self {
            props: Props::default(),
            locale: Locale::En,
            pr_input: String::new(),
            error_message: None,
            exiting: false,
            busy: false,
            active_pr: None,
            active_update_phase: None,
            requested_pr_input: None,
            progress: None,
            cancelling: false,
            notice: None,
            seen_rollback: None,
            focus_input: false,
            events: Vec::new(),
        }
    }
}

impl PrPreviewModalState {
    pub fn open_request(&mut self, prefill: Option<&str>) {
        self.props.open = true;
        self.focus_input = true;
        if let Some(prefill) = prefill {
            self.requested_pr_input = Some(prefill.to_string());
        }
    }

    pub fn can_update_current_in_place(&self) -> bool {
        can_update_current_in_place(
            &self.pr_input,
            self.active_pr.is_some(),
            self.active_update_phase.as_deref(),
        )
    }

    pub fn on_open_change(&mut self, is_open: bool) {
        if !is_open {
            return;
        }
        self.error_message = None;
        self.events.push(PrPreviewModalEvent::RefreshState);
        self.events.push(PrPreviewModalEvent::CheckUpdate);
    }

    pub fn sync_requested_pr_input(&mut self) -> bool {
        if !self.props.open || self.busy || self.exiting {
            return false;
        }
        let Some(requested) = self.requested_pr_input.take() else {
            return false;
        };
        self.pr_input = requested;
        self.error_message = None;
        true
    }

    pub fn set_pr_input(&mut self, value: &str) {
        self.pr_input = value.to_string();
        self.error_message = None;
    }

    pub fn submit_preview(&mut self) -> Option<String> {
        self.begin_submit()
    }

    pub fn on_exit_preview(&mut self) {
        self.exiting = true;
        self.events.push(PrPreviewModalEvent::Exit);
    }

    pub fn begin_submit(&mut self) -> Option<String> {
        if self.busy {
            return None;
        }
        let value = resolve_submit_value(
            &self.pr_input,
            self.active_pr,
            self.active_update_phase.as_deref(),
        )?;
        self.error_message = None;
        self.busy = true;
        self.events.push(PrPreviewModalEvent::Start(value.clone()));
        Some(value)
    }

    pub fn finish_submit(
        &mut self,
        status: &str,
        code: Option<&str>,
        message: &str,
        detail: Option<&str>,
    ) -> bool {
        self.busy = false;
        if status == "error" {
            self.error_message = Some(self.format_failure(
                code.unwrap_or(""),
                message,
                detail,
            ));
            return false;
        }
        if status == "relaunching" {
            self.events.push(PrPreviewModalEvent::UpdateOpen(false));
            return true;
        }
        true
    }

    pub fn format_failure(&self, code: &str, fallback: &str, detail: Option<&str>) -> String {
        let has_detail = detail.is_some_and(|d| !d.is_empty());
        match format_failure_key(code, has_detail) {
            Some(key) => {
                let detail = detail.unwrap_or(fallback);
                let fallback_detail = match code {
                    "fork-not-allowed" => "fork",
                    _ => fallback,
                };
                t(self.locale, key).replace(
                    "{detail}",
                    if detail.is_empty() { fallback_detail } else { detail },
                )
            }
            None => fallback.to_string(),
        }
    }

    pub fn begin_exit(&mut self) -> bool {
        if self.exiting || self.busy {
            return false;
        }
        self.exiting = true;
        self.error_message = None;
        self.events.push(PrPreviewModalEvent::Exit);
        true
    }

    pub fn finish_exit(&mut self, status: &str, error: Option<&str>) -> bool {
        self.exiting = false;
        if status == "error" {
            if let Some(error) = error {
                self.error_message = Some(error.to_string());
            }
            return false;
        }
        if status == "relaunching" {
            self.events.push(PrPreviewModalEvent::UpdateOpen(false));
            return true;
        }
        true
    }

    pub fn open_pull_in_browser(&mut self, pr_number: u64) -> String {
        let url = pull_request_url(pr_number);
        self.events
            .push(PrPreviewModalEvent::OpenUrl(url.clone()));
        url
    }

    pub fn progress_ratio(&self) -> Option<f64> {
        let prog = self.progress.as_ref()?;
        progress_ratio(&prog.phase, prog.downloaded_bytes, prog.total_bytes)
    }

    pub fn progress_text(&self) -> String {
        let Some(prog) = self.progress.as_ref() else {
            return String::new();
        };
        match prog.phase.as_str() {
            "resolving" => t(self.locale, "settings.prPreviewPhaseResolving")
                .replace("{pr}", &prog.pr.to_string()),
            "downloading" => {
                let downloaded = format_bytes(prog.downloaded_bytes.unwrap_or(0.0));
                if let Some(total) = prog.total_bytes.filter(|total| *total > 0.0) {
                    t(self.locale, "settings.prPreviewPhaseDownloading")
                        .replace("{pr}", &prog.pr.to_string())
                        .replace("{downloaded}", &downloaded)
                        .replace("{total}", &format_bytes(total))
                } else {
                    t(self.locale, "settings.prPreviewPhaseDownloadingIndeterminate")
                        .replace("{pr}", &prog.pr.to_string())
                        .replace("{downloaded}", &downloaded)
                }
            }
            "extracting" => t(self.locale, "settings.prPreviewPhaseExtracting").to_string(),
            "verifying" => t(self.locale, "settings.prPreviewPhaseVerifying").to_string(),
            "ready" => t(self.locale, "settings.prPreviewPhaseReady").to_string(),
            _ => String::new(),
        }
    }
}

use crate::apps::desktop::src::renderer::composables::usePrPreview::{DesktopPrPreviewEvent, PrPreviewBridge};
use crate::apps::desktop::src::shared::pr_preview::{PrPreviewExitStatus, PrPreviewProgressPhase, PrPreviewRollbackReason, PrPreviewStartFailureCode, PrPreviewStartResult};

fn failure_code_name(code: PrPreviewStartFailureCode) -> &'static str {
    match code {
        PrPreviewStartFailureCode::InvalidPr => "invalid-pr",
        PrPreviewStartFailureCode::NotFound => "not-found",
        PrPreviewStartFailureCode::ForkNotAllowed => "fork-not-allowed",
        PrPreviewStartFailureCode::ArtifactNotReady => "artifact-not-ready",
        PrPreviewStartFailureCode::IncompatibleAbi => "incompatible-abi",
        PrPreviewStartFailureCode::CorruptBundle => "corrupt-bundle",
        PrPreviewStartFailureCode::NetworkError => "network-error",
        PrPreviewStartFailureCode::Cancelled => "cancelled",
        PrPreviewStartFailureCode::Unavailable => "unavailable",
    }
}

impl PrPreviewModalState {
    pub fn apply_service_event(&mut self, event: &DesktopPrPreviewEvent) {
        match event {
            DesktopPrPreviewEvent::State(state) => {
                self.active_pr = state.active.as_ref().map(|active| active.pr);
                self.active_update_phase = state.update.as_ref().map(|update| update.phase.as_str().to_string());
                if let Some(rollback) = &state.last_rollback {
                    let key = format!("{}:{}:{}", rollback.pr, rollback.commit_sha, rollback.rolled_back_at);
                    if self.seen_rollback.as_ref() != Some(&key) {
                        self.seen_rollback = Some(key);
                        self.props.open = true;
                    }
                }
            }
            DesktopPrPreviewEvent::Progress(progress) => {
                self.progress = Some(PreviewProgress {
                    pr: progress.pr,
                    phase: match progress.phase {
                        PrPreviewProgressPhase::Resolving => "resolving",
                        PrPreviewProgressPhase::Downloading => "downloading",
                        PrPreviewProgressPhase::Extracting => "extracting",
                        PrPreviewProgressPhase::Verifying => "verifying",
                        PrPreviewProgressPhase::Ready => "ready",
                    }.to_string(),
                    downloaded_bytes: progress.downloaded_bytes,
                    total_bytes: progress.total_bytes,
                });
            }
            DesktopPrPreviewEvent::Started(result) => {
                self.busy = false;
                self.cancelling = false;
                self.progress = None;
                match result {
                    PrPreviewStartResult::Relaunching(_) => self.props.open = false,
                    PrPreviewStartResult::Cancelled => self.notice = Some(t(self.locale, "settings.prPreviewCancelled").to_string()),
                    PrPreviewStartResult::Unavailable => self.error_message = Some(t(self.locale, "settings.prPreviewUnavailable").to_string()),
                    PrPreviewStartResult::Error { code, message, detail } => {
                        self.error_message = Some(self.format_failure(failure_code_name(*code), message, detail.as_deref()));
                    }
                }
            }
            DesktopPrPreviewEvent::Exited(result) => {
                self.exiting = false;
                match result.status {
                    PrPreviewExitStatus::Relaunching => self.props.open = false,
                    PrPreviewExitStatus::Noop => self.notice = Some(t(self.locale, "settings.prPreviewNotActive").to_string()),
                    PrPreviewExitStatus::Cancelled => self.notice = Some(t(self.locale, "settings.prPreviewCancelled").to_string()),
                    PrPreviewExitStatus::Unavailable => self.error_message = Some(t(self.locale, "settings.prPreviewUnavailable").to_string()),
                    PrPreviewExitStatus::Error => self.error_message = Some(result.error.clone().unwrap_or_else(|| t(self.locale, "settings.prPreviewOperationFailed").to_string())),
                }
            }
            DesktopPrPreviewEvent::Error(error) => {
                self.busy = false;
                self.exiting = false;
                self.cancelling = false;
                self.progress = None;
                self.error_message = Some(error.clone());
                self.props.open = true;
            }
            DesktopPrPreviewEvent::Complete => {}
        }
    }
}

impl Desktop {
    pub fn open_native_pr_preview(&mut self, prefill: Option<&str>, cx: &mut Context<Self>) {
        self.open_panel_page(PanelPage::Settings, cx);
        self.pr_preview_modal.locale = self.locale();
        self.pr_preview_modal.open_request(prefill);
        if !self.pr_preview_bridge.busy() {
            if let Err(error) = self.pr_preview_bridge.refresh_async() {
                self.pr_preview_modal.error_message = Some(error);
            }
        }
        cx.notify();
    }

    pub fn drain_native_pr_preview(&mut self, cx: &mut Context<Self>) {
        if crate::release::pr_preview_launcher::shutdown_requested() { cx.quit(); return; }
        if self.native_launch_ready {
            if let Err(error) = crate::release::pr_preview_launcher::mark_native_ready() {
                self.pr_preview_modal.error_message = Some(error);
            }
        }
        let events = self.pr_preview_bridge.poll();
        if events.is_empty() { return; }
        self.pr_preview_modal.locale = self.locale();
        let was_open = self.pr_preview_modal.props.open;
        for event in events { self.pr_preview_modal.apply_service_event(&event); }
        if !was_open && self.pr_preview_modal.props.open {
            self.open_panel_page(PanelPage::Settings, cx);
        }
        cx.notify();
    }

    pub fn submit_native_pr_preview(&mut self, cx: &mut Context<Self>) {
        if self.pr_preview_bridge.busy() || self.pr_preview_modal.exiting { return; }
        let Some(value) = self.pr_preview_modal.begin_submit() else { return; };
        self.pr_preview_modal.events.clear();
        self.pr_preview_modal.notice = None;
        if let Err(error) = self.pr_preview_bridge.start_async(value) {
            self.pr_preview_modal.busy = false;
            self.pr_preview_modal.error_message = Some(error);
        }
        cx.notify();
    }

    pub fn cancel_native_pr_preview(&mut self, cx: &mut Context<Self>) {
        if !self.pr_preview_modal.busy { return; }
        match self.pr_preview_bridge.cancel_pr_preview_download() {
            Ok(()) => self.pr_preview_modal.cancelling = true,
            Err(error) => self.pr_preview_modal.error_message = Some(error),
        }
        cx.notify();
    }

    pub fn exit_native_pr_preview(&mut self, cx: &mut Context<Self>) {
        if self.pr_preview_bridge.busy() || !self.pr_preview_modal.begin_exit() { return; }
        self.pr_preview_modal.events.clear();
        self.pr_preview_modal.notice = None;
        if let Err(error) = self.pr_preview_bridge.exit_async() {
            self.pr_preview_modal.exiting = false;
            self.pr_preview_modal.error_message = Some(error);
        }
        cx.notify();
    }

    fn native_pr_preview_button(
        &self, id: &'static str, label: &str, enabled: bool, th: Theme, cx: &mut Context<Self>,
        action: impl Fn(&mut Desktop, &mut Context<Desktop>) + 'static,
    ) -> AnyElement {
        div().id(id).px(px(10.)).py(px(6.)).rounded(px(7.)).border_1().border_color(th.line)
            .text_size(px(12.)).text_color(if enabled { th.text } else { th.muted })
            .child(label.to_string()).when(enabled, |button| button.cursor_pointer().hover(|d| d.bg(th.hover))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    action(this, cx);
                    if !this.pr_preview_modal.props.open { this.root_focus.focus(window, cx); }
                }))).into_any_element()
    }

    pub fn native_pr_preview_modal_el(&mut self, th: Theme, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.pr_preview_modal.props.open { return None; }
        let locale = self.locale();
        self.pr_preview_modal.locale = locale;
        if self.pr_preview_modal.sync_requested_pr_input() {
            let value = self.pr_preview_modal.pr_input.clone();
            self.pr_preview_input.update(cx, |input, cx| input.set_value(&value, window, cx));
        }
        if self.pr_preview_modal.focus_input && !self.pr_preview_modal.busy {
            self.pr_preview_modal.focus_input = false;
            self.pr_preview_input.update(cx, |input, cx| input.focus(window, cx));
        }
        let idle = !self.pr_preview_bridge.busy();
        let state = self.pr_preview_bridge.state.clone();
        let host = t(locale, "settings.prPreviewHostLabel").replace("{version}", &state.host_version);
        let runtime = t(locale, "settings.prPreviewNativeHost")
            .replace("{target}", &format!("{}-{}", crate::release::pr_preview_runtime::native_preview_platform(), crate::release::pr_preview_runtime::native_preview_arch()))
            .replace("{mode}", t(locale, if cfg!(debug_assertions) { "settings.prPreviewDevelopment" } else { "settings.prPreviewPackaged" }));
        let mut card = div().id("pr-preview-modal").w(px(560.)).max_w(relative(0.94))
            .max_h(px((f32::from(window.viewport_size().height) - 48.).max(160.))).overflow_y_scroll()
            .p(px(18.)).rounded(px(12.)).border_1().border_color(th.line).bg(th.bg)
            .flex().flex_col().gap(px(10.))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                cx.stop_propagation();
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    this.pr_preview_modal.props.open = false;
                    this.root_focus.focus(window, cx);
                    cx.notify();
                }
            }))
            .child(div().flex().items_center().justify_between()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(t(locale, "settings.prPreviewTitle")))
                .child(self.native_pr_preview_button("pr-preview-close", t(locale, "common.close"), true, th, cx, |this, cx| {
                    this.pr_preview_modal.props.open = false;
                    cx.notify();
                })))
            .child(div().text_size(px(12.)).text_color(th.muted).child(format!("{host} · {runtime}")));
        if let Some(issue) = self.pr_preview_bridge.host_issue() {
            let key = if issue.code == PrPreviewStartFailureCode::Unavailable { "settings.prPreviewChannelUnavailable" } else { "settings.prPreviewHostIncompatible" };
            card = card.child(div().id("pr-preview-host-issue").text_size(px(12.)).text_color(th.danger)
                .child(t(locale, key).replace("{detail}", &issue.detail)));
        }
        if let Some(active) = &state.active {
            card = card.child(div().text_size(px(12.)).text_color(th.text)
                .child(t(locale, "settings.prPreviewActiveInfo").replace("{pr}", &active.pr.to_string()).replace("{sha}", &active.short_sha)));
            if let Some(update) = &state.update {
                card = card.child(div().text_size(px(12.)).text_color(th.muted)
                    .child(t(locale, if update.phase.as_str() == "ready" { "settings.prPreviewMenuUpdateReady" } else { "settings.prPreviewMenuOutdated" })
                        .replace("{sha}", &update.latest_short_sha)));
            }
        }
        if let Some(rollback) = &state.last_rollback {
            let key = match rollback.reason {
                PrPreviewRollbackReason::CrashLoop => "settings.prPreviewNativeRollbackCrashLoop",
                PrPreviewRollbackReason::BootError => "settings.prPreviewNativeRollbackBootError",
                PrPreviewRollbackReason::IncompatibleHost => "settings.prPreviewNativeRollbackIncompatible",
                PrPreviewRollbackReason::MissingBundle => "settings.prPreviewNativeRollbackMissing",
                PrPreviewRollbackReason::DisabledByFlag => "settings.prPreviewRollbackDisabled",
            };
            let mut notice = div().id("pr-preview-rollback").flex().flex_col().gap(px(6.))
                .child(div().text_size(px(13.)).text_color(th.text).child(t(locale, "settings.prPreviewRollbackTitle")))
                .child(div().text_size(px(12.)).text_color(th.muted).child(t(locale, key).replace("{pr}", &rollback.pr.to_string()).replace("{sha}", &rollback.short_sha)));
            if let Some(detail) = &rollback.detail {
                notice = notice.child(div().text_size(px(12.)).text_color(th.muted).child(detail.clone()));
            }
            card = card.child(notice.child(self.native_pr_preview_button("pr-preview-dismiss-rollback", t(locale, "common.confirm"), idle, th, cx, |this, cx| {
                if let Err(error) = this.pr_preview_bridge.dismiss_rollback_async() { this.pr_preview_modal.error_message = Some(error); }
                cx.notify();
            })));
        }
        let input: AnyElement = if self.pr_preview_modal.busy || self.pr_preview_modal.exiting {
            div().text_size(px(13.)).text_color(th.muted).child(self.pr_preview_modal.pr_input.clone()).into_any_element()
        } else {
            Textarea::new(&self.pr_preview_input).appearance(false).bordered(false).w_full().into_any_element()
        };
        card = card.child(div().id("pr-preview-input").px(px(10.)).py(px(6.)).rounded(px(8.))
            .border_1().border_color(th.line).bg(th.sidebar_bg).child(input));
        let progress = if self.pr_preview_modal.cancelling {
            t(locale, "settings.prPreviewCancelling").to_string()
        } else { self.pr_preview_modal.progress_text() };
        if !progress.is_empty() {
            card = card.child(div().id("pr-preview-progress").text_size(px(12.)).text_color(th.muted).child(progress));
        }
        if let Some(ratio) = self.pr_preview_modal.progress_ratio() {
            card = card.child(div().h(px(4.)).w_full().bg(th.surface)
                .child(div().h(px(4.)).w(relative(ratio.clamp(0., 1.) as f32)).bg(th.accent)));
        }
        if let Some(error) = &self.pr_preview_modal.error_message {
            card = card.child(div().id("pr-preview-error").text_size(px(12.)).text_color(th.danger).child(error.clone()));
        }
        if let Some(notice) = &self.pr_preview_modal.notice {
            card = card.child(div().text_size(px(12.)).text_color(th.muted).child(notice.clone()));
        }
        let mut actions = div().flex().flex_wrap().gap(px(8.));
        if self.pr_preview_modal.busy {
            actions = actions.child(self.native_pr_preview_button("pr-preview-cancel", t(locale, "settings.prPreviewCancelBtn"), !self.pr_preview_modal.cancelling, th, cx, |this, cx| this.cancel_native_pr_preview(cx)));
        } else {
            let label = if self.pr_preview_modal.error_message.is_some() { "settings.prPreviewRetry" }
                else if self.pr_preview_modal.can_update_current_in_place() { "settings.prPreviewModalUpdateBtn" }
                else { "settings.prPreviewApplyBtn" };
            actions = actions.child(self.native_pr_preview_button("pr-preview-submit", t(locale, label), idle && resolve_submit_value(&self.pr_preview_modal.pr_input, self.pr_preview_modal.active_pr, self.pr_preview_modal.active_update_phase.as_deref()).is_some(), th, cx, |this, cx| this.submit_native_pr_preview(cx)));
        }
        if state.active.is_some() {
            actions = actions.child(self.native_pr_preview_button("pr-preview-exit", t(locale, "settings.prPreviewExitBtn"), idle, th, cx, |this, cx| this.exit_native_pr_preview(cx)))
                .child(self.native_pr_preview_button("pr-preview-check-update", t(locale, "settings.prPreviewCheckUpdate"), idle, th, cx, |this, cx| {
                    if let Err(error) = this.pr_preview_bridge.check_update_async() { this.pr_preview_modal.error_message = Some(error); }
                    cx.notify();
                }));
        }
        card = card.child(actions);
        Some(div().id("pr-preview-backdrop").absolute().top_0().left_0().size_full()
            .bg(hsla(0., 0., 0., 0.4)).flex().items_center().justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.pr_preview_modal.props.open = false;
                this.root_focus.focus(window, cx);
                cx.notify();
            })).child(card).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn native_pr_preview_handoff_opens_editable_modal_and_preserves_busy_prefill() {
        use crate::app::lifecycle::{collect_native_launch, AppEnvironment, LaunchActionRequest};
        use crate::app::single_instance::InstanceLaunch;
        let request = InstanceLaunch::new(vec!["fixture".into(), "kimi-code-canary://pr-preview/42".into()], std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let routed = collect_native_launch(&request, &AppEnvironment {
            version: "1.0.0-canary.1".into(), is_packaged: true, ..Default::default()
        });
        let LaunchActionRequest::PrPreview { pr } = routed.actions[0] else { panic!("missing preview action"); };
        let mut modal = PrPreviewModalState::default();
        modal.open_request(Some(&pr.to_string()));
        assert!(modal.props.open);
        assert!(modal.sync_requested_pr_input());
        assert_eq!(modal.pr_input, "42");
        modal.set_pr_input("https://github.com/MoonshotAI/kimi-code/pull/43");
        assert_eq!(modal.begin_submit().as_deref(), Some("https://github.com/MoonshotAI/kimi-code/pull/43"));
        modal.open_request(Some("44"));
        assert!(!modal.sync_requested_pr_input());
        assert_eq!(modal.requested_pr_input.as_deref(), Some("44"));
        modal.apply_service_event(&DesktopPrPreviewEvent::Started(PrPreviewStartResult::Cancelled));
        assert!(modal.notice.as_ref().is_some_and(|notice| notice.contains("cancelled")));
        assert!(modal.sync_requested_pr_input());
        assert_eq!(modal.pr_input, "44");
        modal.props.open = false;
        modal.open_request(None);
        assert_eq!(modal.pr_input, "44");
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_modal_consumes_progress_failure_retry_exit_and_rollback() {
        use crate::apps::desktop::src::shared::pr_preview::{PrPreviewExitResult, PrPreviewProgress, PrPreviewState, PrPreviewRollbackNotice};
        for locale in [Locale::En, Locale::Zh] {
            let mut modal = PrPreviewModalState { locale, ..Default::default() };
            modal.open_request(Some("42"));
            modal.sync_requested_pr_input();
            assert_eq!(modal.begin_submit().as_deref(), Some("42"));
            modal.apply_service_event(&DesktopPrPreviewEvent::Progress(PrPreviewProgress {
                pr: 42, phase: PrPreviewProgressPhase::Downloading, downloaded_bytes: Some(50.), total_bytes: Some(100.),
            }));
            assert_eq!(modal.progress_ratio(), Some(0.5));
            assert!(!modal.progress_text().is_empty());
            modal.apply_service_event(&DesktopPrPreviewEvent::Started(PrPreviewStartResult::Error {
                code: PrPreviewStartFailureCode::IncompatibleAbi, message: "host mismatch".into(), detail: Some("GPUI / Electron".into()),
            }));
            assert!(modal.error_message.as_ref().unwrap().contains("GPUI / Electron"));
            assert!(modal.props.open);
            assert!(!modal.busy);
            assert_eq!(modal.begin_submit().as_deref(), Some("42"));
            modal.apply_service_event(&DesktopPrPreviewEvent::Started(PrPreviewStartResult::Cancelled));
            assert!(modal.begin_exit());
            modal.apply_service_event(&DesktopPrPreviewEvent::Exited(PrPreviewExitResult { status: PrPreviewExitStatus::Error, error: Some("write denied".into()) }));
            assert!(!modal.exiting);
            assert_eq!(modal.error_message.as_deref(), Some("write denied"));
            modal.props.open = false;
            let rollback = PrPreviewRollbackNotice {
                pr: 42, commit_sha: "a".repeat(40), short_sha: "aaaaaaa".into(), branch: "fixture".into(), title: None,
                reason: PrPreviewRollbackReason::IncompatibleHost, detail: Some("GPUI".into()), rolled_back_at: "t".into(),
            };
            let state = PrPreviewState { last_rollback: Some(rollback), ..Default::default() };
            modal.apply_service_event(&DesktopPrPreviewEvent::State(state.clone()));
            assert!(modal.props.open);
            modal.props.open = false;
            modal.apply_service_event(&DesktopPrPreviewEvent::State(state));
            assert!(!modal.props.open);
        }
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_ui_locales_include_host_operation_and_rollback_copy() {
        for locale in [Locale::En, Locale::Zh] {
            let tree = match locale {
                Locale::En => crate::packages::app_i18n::src::locales::en::settings::locale_tree(),
                Locale::Zh => crate::packages::app_i18n::src::locales::zh::settings::locale_tree(),
            };
            for key in [
                "settings.prPreviewNativeHost", "settings.prPreviewDevelopment", "settings.prPreviewPackaged",
                "settings.prPreviewChannelUnavailable", "settings.prPreviewHostIncompatible", "settings.prPreviewUnavailable",
                "settings.prPreviewActiveInfo", "settings.prPreviewCancelled", "settings.prPreviewCancelling",
                "settings.prPreviewNotActive", "settings.prPreviewOperationFailed", "settings.prPreviewRetry",
                "settings.prPreviewCheckUpdate", "settings.prPreviewNativeRollbackCrashLoop", "settings.prPreviewNativeRollbackBootError",
                "settings.prPreviewNativeRollbackIncompatible", "settings.prPreviewNativeRollbackMissing", "settings.prPreviewRollbackDisabled",
            ] {
                assert_ne!(t(locale, key), key);
                assert!(!t(locale, key).is_empty());
                assert_eq!(Some(t(locale, key)), tree[key.strip_prefix("settings.").unwrap()].as_str());
            }
        }
    }

    #[core::prelude::v1::test]
    fn formats_bytes_failures_progress_and_submit_value() {
        assert_eq!(format_bytes(0.0), "0 B");
        assert_eq!(format_bytes(512.0), "512 B");
        assert_eq!(format_bytes(2048.0), "2.0 KB");
        assert_eq!(format_bytes(2.0 * 1024.0 * 1024.0), "2.0 MB");

        assert_eq!(format_failure_key("artifact-not-ready", true), Some("settings.prPreviewErrNotReady"));
        assert_eq!(format_failure_key("artifact-not-ready", false), Some("settings.prPreviewErrNotReadyNoSha"));
        assert_eq!(format_failure_key("unknown", false), None);

        assert_eq!(progress_ratio("downloading", Some(50.0), Some(100.0)), Some(0.5));
        assert_eq!(progress_ratio("downloading", Some(150.0), Some(100.0)), Some(1.0));
        assert_eq!(progress_ratio("downloading", Some(10.0), None), None);
        assert_eq!(progress_ratio("ready", None, None), Some(1.0));
        assert_eq!(progress_ratio("extracting", None, None), None);

        assert_eq!(resolve_submit_value(" 123 ", Some(42), Some("ready")).as_deref(), Some("123"));
        assert_eq!(resolve_submit_value("   ", Some(42), Some("ready")).as_deref(), Some("42"));
        assert_eq!(resolve_submit_value("   ", Some(42), Some("pending")), None);
        assert_eq!(pull_request_url(42), "https://github.com/MoonshotAI/kimi-code/pull/42");
    }
}
