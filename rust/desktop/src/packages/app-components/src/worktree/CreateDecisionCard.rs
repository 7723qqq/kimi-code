//! Port of `packages/app-components/src/worktree/CreateDecisionCard.vue` (139 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::worktree::create_presentation::CreateCardView;
use crate::packages::app_components::src::worktree::createCardActions::CreateCardActionId;
use crate::packages::app_i18n::src::i18n::{self, Locale};
use crate::prelude::*;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/CreateDecisionCard.vue";
pub const TS_LINES: usize = 139;

pub const TS_FUNCTIONS: &[&str] = &["labelOf", "shouldRunPrimaryOnEnter"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn label_of(id: &str, default_label: &str, output_open: bool) -> String {
    if id == "viewOutput" && output_open {
        tr_en("worktreeCreate.action.hideOutput")
    } else {
        default_label.to_string()
    }
}

pub fn should_run_primary_on_enter(
    key: &str,
    repeat: bool,
    default_prevented: bool,
    has_modifier: bool,
    is_ime: bool,
    open_dialog_count: usize,
    is_interactive_focus: bool,
) -> bool {
    key == "Enter"
        && !repeat
        && !default_prevented
        && !has_modifier
        && !is_ime
        && open_dialog_count == 0
        && !is_interactive_focus
}


pub fn label_of_for(
    id: CreateCardActionId,
    default_label: &str,
    output_open: bool,
    locale: Locale,
) -> String {
    if id == CreateCardActionId::ViewOutput && output_open {
        i18n::t(locale, "worktreeCreate.action.hideOutput").to_string()
    } else {
        default_label.to_string()
    }
}

pub fn create_decision_card_el(
    title: &str,
    body: &str,
    actions: Vec<AnyElement>,
    th: Theme,
) -> Div {
    let mut card = div()
        .rounded(px(12.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(th.text_strong).child(title.to_string()));
    if !body.is_empty() {
        card = card.child(div().text_size(px(12.)).text_color(th.muted).child(body.to_string()));
    }
    if !actions.is_empty() {
        let mut foot = div().flex().flex_row().justify_end().gap(px(6.));
        for a in actions {
            foot = foot.child(a);
        }
        card = card.child(foot);
    }
    card
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateDecisionCardEvent {
    Action(CreateCardActionId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateDecisionCardState {
    pub view: CreateCardView,
    pub busy_action: Option<CreateCardActionId>,
    pub locale: Locale,
    pub output_open: bool,
    pub mounted: bool,
    pub active: bool,
    pub listeners_attached: bool,
    pub events: Vec<CreateDecisionCardEvent>,
}

impl CreateDecisionCardState {
    pub fn new(view: CreateCardView, busy_action: Option<CreateCardActionId>, locale: Locale) -> Self {
        Self {
            view,
            busy_action,
            locale,
            output_open: false,
            mounted: false,
            active: false,
            listeners_attached: false,
            events: Vec::new(),
        }
    }

    pub fn kind(&self) -> Option<&str> {
        self.view.kind.as_deref()
    }

    pub fn phase(&self) -> Option<&str> {
        self.view.phase.as_deref()
    }

    pub fn sync_props(
        &mut self,
        view: CreateCardView,
        busy_action: Option<CreateCardActionId>,
    ) {
        let kind_changed = self.view.kind != view.kind;
        let phase_changed = self.view.phase != view.phase;
        self.view = view;
        self.busy_action = busy_action;
        if kind_changed || phase_changed {
            self.output_open = false;
        }
    }

    pub fn label_of(&self, id: CreateCardActionId, label: &str) -> String {
        label_of_for(id, label, self.output_open, self.locale)
    }

    pub fn action_label(&self, action_index: usize) -> Option<String> {
        let action = self.view.actions.get(action_index)?;
        Some(self.label_of(action.id, &action.label))
    }

    pub fn run(&mut self, id: CreateCardActionId) -> bool {
        if id == CreateCardActionId::ViewOutput {
            self.output_open = !self.output_open;
            return true;
        }
        if self.busy_action.is_some() {
            return false;
        }
        self.events.push(CreateDecisionCardEvent::Action(id));
        true
    }

    pub fn on_mounted(&mut self) {
        self.mounted = true;
        self.active = true;
        self.listeners_attached = true;
    }

    pub fn on_activated(&mut self) {
        self.mounted = true;
        self.active = true;
        self.listeners_attached = true;
    }

    pub fn on_deactivated(&mut self) {
        self.active = false;
        self.listeners_attached = false;
    }

    pub fn on_unmounted(&mut self) {
        self.mounted = false;
        self.active = false;
        self.listeners_attached = false;
    }

    pub fn on_keydown(
        &mut self,
        key: &str,
        repeat: bool,
        default_prevented: bool,
        meta_key: bool,
        ctrl_key: bool,
        alt_key: bool,
        shift_key: bool,
        is_ime: bool,
        open_dialog_count: usize,
        active_tag: &str,
        active_content_editable: bool,
        active_closest_interactive: bool,
    ) -> Option<CreateCardActionId> {
        if key != "Enter"
            || repeat
            || default_prevented
            || meta_key
            || ctrl_key
            || alt_key
            || shift_key
            || is_ime
            || open_dialog_count > 0
        {
            return None;
        }
        let tag = active_tag.to_lowercase();
        if tag == "input"
            || tag == "textarea"
            || active_content_editable
            || active_closest_interactive
        {
            return None;
        }
        let primary = self.view.actions.iter().find(|item| item.primary)?;
        let id = primary.id;
        if self.run(id) {
            Some(id)
        } else {
            None
        }
    }
}

pub type NativeCardCallback = std::rc::Rc<dyn Fn(CreateCardActionId, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct NativeCreateDecisionCard {
    id: ElementId,
    view: CreateCardView,
    busy_action: Option<CreateCardActionId>,
    locale: Locale,
    callback: NativeCardCallback,
}

impl NativeCreateDecisionCard {
    pub fn new(id: impl Into<ElementId>, view: CreateCardView, busy_action: Option<CreateCardActionId>, locale: Locale,
        callback: impl Fn(CreateCardActionId, &mut Window, &mut App) + 'static) -> Self {
        Self { id: id.into(), view, busy_action, locale, callback: std::rc::Rc::new(callback) }
    }
}

impl RenderOnce for NativeCreateDecisionCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Spinner};
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| CreateDecisionCardState::new(self.view.clone(), self.busy_action, self.locale));
        state.update(cx, |state, _| { state.sync_props(self.view, self.busy_action); state.locale = self.locale; });
        let native = state.read(cx);
        let view = native.view.clone();
        let output_open = native.output_open;
        let busy = native.busy_action;
        let th = theme();
        let mut header = div().flex().items_center().gap(px(8.));
        if view.phase.as_deref() == Some("recreating") {
            header = header.child(Spinner::Props { size: "xs".into(), ..Default::default() }.spinner_el(self.locale));
        } else { header = header.child(div().size(px(6.)).rounded_full().bg(th.muted)); }
        header = header.child(div().flex_1().min_w_0().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(view.title.clone()));
        let mut card = div().id(self.id).w_full().rounded(px(12.)).border_1().border_color(th.line).bg(th.surface).p(px(12.))
            .flex().flex_col().gap(px(8.)).text_color(th.text).child(header);
        if let Some(body) = view.body { card = card.child(div().text_size(px(13.)).child(body)); }
        if let Some(command) = view.command { card = card.child(super::WorktreeCommand::worktree_command_el(&command, th)); }
        if !view.files.is_empty() {
            let mut files = div().flex().flex_col().gap(px(1.));
            for (index, file) in view.files.into_iter().enumerate() {
                files = files.child(crate::packages::app_markdown::src::markdown::native_code_text(file, th, &window.text_style(), 12., 18., th.muted));
            }
            card = card.child(div().id("files").max_h(px(160.)).overflow_y_scroll().bg(th.well).rounded(px(8.)).p(px(8.)).child(files));
        }
        if output_open {
            if let Some(output) = view.output { card = card.child(super::WorktreeOutput::worktree_output_el(&output, th)); }
        }
        let mut buttons = div().flex().items_center().justify_end().gap(px(8.));
        for action in view.actions {
            let id = action.id;
            let label = label_of_for(id, &action.label, output_open, self.locale);
            let weak = state.downgrade();
            let callback = self.callback.clone();
            buttons = buttons.child(Button::NativeButton::new(id.as_str(), Button::Props {
                variant: if action.primary { "primary" } else { "secondary" }.into(),
                keys: if action.primary { vec!["enter".into()] } else { Vec::new() },
                loading: busy == Some(id), disabled: id != CreateCardActionId::ViewOutput && busy.is_some(), ..Default::default()
            }, label).on_click(move |window, cx| {
                let accepted = weak.update(cx, |state, cx| { let accepted = state.run(id); state.events.clear(); if accepted { cx.notify(); } accepted }).unwrap_or(false);
                if accepted && id != CreateCardActionId::ViewOutput { callback(id, window, cx); }
            }));
        }
        card.child(buttons)
    }
}

impl Desktop {
    pub fn worktree_card_keydown(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        use super::CreateProgressBlock::worktree_presentation;
        use super::create_presentation::{create_decision_card_view, create_invalid_card_view};
        let modifiers = event.keystroke.modifiers;
        let interactive = crate::packages::app_ui::src::components::ui::Dialog::native_interactive_focus(window, cx)
            || self.input.read(cx).focus_handle(cx).is_focused(window)
            || self.transcript_comment_input.read(cx).focus_handle(cx).is_focused(window);
        if !should_run_primary_on_enter(if event.keystroke.key.eq_ignore_ascii_case("enter") { "Enter" } else { "" },
            event.is_held, window.default_prevented(), modifiers.platform || modifiers.control || modifiers.alt || modifiers.shift,
            self.input.read(cx).is_composing(), crate::packages::app_ui::src::components::ui::Dialog::native_open_dialog_count(window, cx), interactive)
            || self.pending.is_some() || self.wt_card_busy.is_some() { return false; }
        let Some(worktree) = self.selected_worktree_value().as_ref().map(worktree_presentation) else { return false; };
        let Some(view) = create_invalid_card_view(Some(&worktree), self.locale()).or_else(|| create_decision_card_view(Some(&worktree), self.locale())) else { return false; };
        let Some(primary) = view.actions.iter().find(|action| action.primary) else { return false; };
        self.wt_run_card_action(primary.id.as_str(), cx);
        window.prevent_default(); cx.stop_propagation(); true
    }
}

fn handle_keydown(key: &str, repeat: bool, default_prevented: bool, has_modifier: bool, open_dialog_count: usize) -> bool {
    key == "Enter" && !repeat && !default_prevented && !has_modifier && open_dialog_count == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn guards_primary_enter_shortcut_and_output_toggle_label() {
        assert!(should_run_primary_on_enter("Enter", false, false, false, false, 0, false));
        assert!(!should_run_primary_on_enter("Enter", true, false, false, false, 0, false));
        assert!(!should_run_primary_on_enter("Enter", false, false, true, false, 0, false));
        assert!(!should_run_primary_on_enter("Enter", false, false, false, false, 1, false));
        assert!(!should_run_primary_on_enter("Enter", false, false, false, false, 0, true));
        assert_eq!(label_of("confirm", "Retry", true), "Retry");
    }
}
