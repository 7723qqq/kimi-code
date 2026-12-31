//! Port of `packages/app-components/src/worktree/CreateProgressBlock.vue` (225 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppSessionWorktree;
use crate::packages::app_components::src::worktree::createBlockMemory::{
    recall_create_run, remember_create_run,
};
use crate::packages::app_components::src::worktree::create_presentation::{
    create_block_view, CreateBlockView,
};
use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/CreateProgressBlock.vue";
pub const TS_LINES: usize = 225;

pub const TS_FUNCTIONS: &[&str] = &["effectiveOpen", "shouldShowStepOutput"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const OPEN_STATE_KEY: &str = "worktree-create:open";

pub fn effective_open(expandable: bool, open: bool) -> bool {
    expandable && open
}

pub fn should_show_step_output(has_output: bool, tone: &str) -> bool {
    has_output && tone != "done"
}

pub fn create_progress_block_el(
    title: &str,
    open: bool,
    expandable: bool,
    th: Theme,
    body: Option<AnyElement>,
) -> Div {
    let mut root = div()
        .rounded(px(12.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .text_size(px(12.))
                .child(div().font_weight(FontWeight::MEDIUM).text_color(th.text).child(title.to_string()))
                .when(expandable, |d| d.child(div().text_color(th.faint).child(if open { "▾" } else { "▸" }))),
        );
    if effective_open(expandable, open) {
        if let Some(b) = body {
            root = root.child(b);
        }
    }
    root
}


#[derive(Clone, Debug, PartialEq)]
pub struct CreateProgressBlockState {
    pub worktree: AppSessionWorktree,
    pub session_id: Option<String>,
    pub locale: Locale,
    pub view: CreateBlockView,
    pub open: bool,
}

impl CreateProgressBlockState {
    pub fn new(
        worktree: AppSessionWorktree,
        session_id: Option<String>,
        locale: Locale,
    ) -> Self {
        if let Some(session_id) = session_id.as_deref() {
            remember_create_run(session_id, worktree.clone());
        }
        let original = session_id
            .as_deref()
            .and_then(recall_create_run);
        let view = create_block_view(&worktree, locale, original.as_ref());
        let open = view.default_open;
        Self { worktree, session_id, locale, view, open }
    }

    pub fn effective_open(&self) -> bool {
        effective_open(self.view.expandable, self.open)
    }

    pub fn sync_props(
        &mut self,
        worktree: AppSessionWorktree,
        session_id: Option<String>,
        locale: Locale,
    ) {
        let previous_key = format!(
            "{}:{}",
            self.worktree.setup.purpose,
            self.worktree.setup.status.as_str().unwrap_or("")
        );
        let next_key = format!(
            "{}:{}",
            worktree.setup.purpose,
            worktree.setup.status.as_str().unwrap_or("")
        );
        self.worktree = worktree;
        self.session_id = session_id;
        self.locale = locale;
        if let Some(session_id) = self.session_id.as_deref() {
            remember_create_run(session_id, self.worktree.clone());
        }
        let original = self.session_id.as_deref().and_then(recall_create_run);
        self.view = create_block_view(&self.worktree, self.locale, original.as_ref());
        if previous_key != next_key {
            self.open = self.view.default_open;
        }
    }

    pub fn open_for_session(
        session_id: Option<String>,
        worktree: AppSessionWorktree,
        locale: Locale,
    ) -> Self {
        Self::new(worktree, session_id, locale)
    }

    pub fn toggle(&mut self) -> bool {
        if !self.view.expandable {
            return false;
        }
        self.open = !self.open;
        true
    }

    pub fn step_output_visible(&self, step_index: usize) -> bool {
        self.view
            .steps
            .get(step_index)
            .is_some_and(|step| should_show_step_output(step.output.is_some(), &step.tone))
    }
}

pub fn worktree_presentation(value: &Value) -> AppSessionWorktree {
    use crate::packages::app_core::src::api::types::{AppWorktreeBase, AppWorktreeSetup, AppWorktreeSetupFailure, AppWorktreeSetupRequest, AppWorktreeSetupStep};
    let field = |value: &Value, camel: &str, snake: &str| value.get(camel).or_else(|| value.get(snake)).cloned().unwrap_or(Value::Null);
    let text = |value: Value| value.as_str().unwrap_or_default().to_string();
    let setup = &value["setup"];
    let request = &setup["request"];
    let failure = &setup["failure"];
    let base = &value["base"];
    AppSessionWorktree {
        path: text(value["path"].clone()), branch: text(value["branch"].clone()),
        base: AppWorktreeBase { r#ref: text(base["ref"].clone()), remote: base["remote"].as_bool().unwrap_or(false), commit: text(base["commit"].clone()) },
        includedLocalChanges: field(value, "includedLocalChanges", "included_local_changes").as_bool().unwrap_or(false),
        missing: value["missing"].as_bool().unwrap_or(false), branchMissing: field(value, "branchMissing", "branch_missing").as_bool().unwrap_or(false),
        setup: AppWorktreeSetup {
            status: setup["status"].clone(), purpose: text(setup["purpose"].clone()),
            request: AppWorktreeSetupRequest { sourceBranch: text(field(request, "sourceBranch", "source_branch")),
                includeLocalChanges: field(request, "includeLocalChanges", "include_local_changes").as_bool().unwrap_or(false),
                useRemote: field(request, "useRemote", "use_remote").as_bool().unwrap_or(false) },
            steps: setup["steps"].as_array().into_iter().flatten().map(|step| AppWorktreeSetupStep {
                kind: text(step["kind"].clone()), state: text(step["state"].clone()), r#ref: text(step["ref"].clone()),
                command: text(step["command"].clone()), output: text(step["output"].clone()),
                timedOut: field(step, "timedOut", "timed_out").as_bool().unwrap_or(false),
            }).collect(),
            commandsRan: field(setup, "commandsRan", "commands_ran").as_f64().unwrap_or(0.),
            startedAt: text(field(setup, "startedAt", "started_at")), endedAt: text(field(setup, "endedAt", "ended_at")),
            stoppedStep: text(field(setup, "stoppedStep", "stopped_step")),
            failure: AppWorktreeSetupFailure { kind: failure["kind"].clone(), remoteRef: text(field(failure, "remoteRef", "remote_ref")),
                conflictFiles: field(failure, "conflictFiles", "conflict_files").as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect(),
                timeoutSeconds: field(failure, "timeoutSeconds", "timeout_seconds").as_f64().unwrap_or(0.) },
        },
        ..Default::default()
    }
}

#[derive(IntoElement)]
pub struct NativeCreateProgressBlock {
    id: ElementId,
    worktree: AppSessionWorktree,
    session_id: Option<String>,
    locale: Locale,
}

impl NativeCreateProgressBlock {
    pub fn new(id: impl Into<ElementId>, worktree: AppSessionWorktree, session_id: Option<String>, locale: Locale) -> Self {
        Self { id: id.into(), worktree, session_id, locale }
    }
}

impl RenderOnce for NativeCreateProgressBlock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Icon, Spinner};
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| CreateProgressBlockState::new(self.worktree.clone(), self.session_id.clone(), self.locale));
        state.update(cx, |state, _| state.sync_props(self.worktree, self.session_id, self.locale));
        let native = state.read(cx);
        let view = native.view.clone();
        let open = native.effective_open();
        let toggle = state.downgrade();
        let th = theme();
        let mut header = div().w_full().flex().items_center().gap(px(8.))
            .child(div().flex_1().min_w_0().text_size(px(14.)).text_color(th.text).child(view.title.clone()));
        if let Some(meta) = view.meta { header = header.child(div().text_size(px(12.)).text_color(th.muted).child(meta)); }
        if view.expandable { header = header.children(Icon::native_icon(if open { "chevron-down" } else { "chevron-right" }, 13., th.muted)); }
        let mut root = div().id(self.id).w_full().mt(px(12.)).p(px(12.)).rounded(px(12.)).border_1().border_color(th.line).bg(th.bg).flex().flex_col().gap(px(6.));
        if view.expandable {
            root = root.child(Button::NativeButton::new("toggle", Button::Props { variant: "ghost".into(), ..Default::default() }, header)
                .label(t(self.locale, if open { "worktreeCreate.block.collapse" } else { "worktreeCreate.block.expand" }))
                .selected(open).on_click(move |_, cx| { let _ = toggle.update(cx, |state, cx| { if state.toggle() { cx.notify(); } }); }));
        } else { root = root.child(header); }
        if let Some(note) = view.note { root = root.child(div().text_size(px(12.)).text_color(th.muted).child(note)); }
        if open {
            for step in view.steps {
                let color = match step.tone.as_str() { "done" => th.success, "failed" => th.danger, _ => th.muted };
                let glyph = if step.tone == "running" { Spinner::Props { size: "sm".into(), ..Default::default() }.spinner_el(self.locale) }
                    else { Icon::native_icon(match step.tone.as_str() { "done" => "check", "failed" => "alert-triangle", _ => "circle" }, 14., color).unwrap_or_else(|| div().size(px(10.)).border_1().border_color(color).rounded_full().into_any_element()) };
                let mut details = div().min_w_0().flex_1().flex().flex_col().gap(px(4.)).text_size(px(13.)).text_color(th.text).child(step.label);
                if let Some(command) = step.command { details = details.child(super::WorktreeCommand::worktree_command_el(&command, th)); }
                if should_show_step_output(step.output.is_some(), &step.tone) {
                    if let Some(output) = step.output { details = details.child(super::WorktreeOutput::worktree_output_el(&output, th)); }
                }
                root = root.child(div().id(SharedString::from(step.key)).relative().flex().items_start().gap(px(8.)).py(px(3.))
                    .when(step.connected, |el| el.child(div().absolute().left(px(6.)).top(px(19.)).bottom(px(-4.)).w(px(1.)).bg(th.line)))
                    .child(div().flex_none().w(px(15.)).child(glyph)).child(details));
            }
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn hides_output_for_completed_steps_and_gates_effective_open() {
        assert!(!effective_open(false, true));
        assert!(effective_open(true, true));
        assert!(!should_show_step_output(true, "done"));
        assert!(should_show_step_output(true, "failed"));
    }
}
