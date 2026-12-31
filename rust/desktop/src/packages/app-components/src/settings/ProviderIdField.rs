//! Port of `packages/app-components/src/settings/ProviderIdField.vue` (65 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/ProviderIdField.vue";
pub const TS_LINES: usize = 65;

pub const TS_FUNCTIONS: &[&str] = &["canEditId", "onInput", "startEditing"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn can_edit_id(editable: bool, editing: bool) -> bool {
    editable && !editing
}

pub fn provider_id_field_el(id: &str, editable: bool, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(if editable { th.line_strong } else { th.line })
        .bg(th.sunken)
        .px(px(8.))
        .py(px(4.))
        .text_size(px(12.))
        .text_color(th.text)
        .child(id.to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProviderIdFieldEvent {
    Edited,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderIdFieldState {
    pub editable: bool,
    pub id: String,
    pub editing: bool,
    pub events: Vec<ProviderIdFieldEvent>,
}

impl Default for ProviderIdFieldState {
    fn default() -> Self {
        Self {
            editable: false,
            id: String::new(),
            editing: false,
            events: Vec::new(),
        }
    }
}

impl ProviderIdFieldState {
    pub fn new(editable: bool, id: &str) -> Self {
        Self {
            editable,
            id: id.to_string(),
            editing: false,
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, editable: bool, id: &str) {
        self.editable = editable;
        self.id = id.to_string();
    }

    pub fn can_edit(&self) -> bool {
        can_edit_id(self.editable, self.editing)
    }

    pub fn start_editing(&mut self) -> bool {
        if !self.can_edit() {
            return false;
        }
        self.editing = true;
        true
    }

    pub fn on_input(&mut self, value: &str) {
        self.id = value.to_string();
        self.events.push(ProviderIdFieldEvent::Edited);
    }

    pub fn finish_editing(&mut self) {
        self.editing = false;
    }

    pub fn cancel_editing(&mut self) {
        self.editing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn shows_edit_link_only_when_editable_and_not_already_editing() {
        assert!(can_edit_id(true, false));
        assert!(!can_edit_id(true, true));
        assert!(!can_edit_id(false, false));
    }

    #[core::prelude::v1::test]
    fn starts_editing_emits_edited_on_input_and_finishes() {
        let mut state = ProviderIdFieldState::new(false, "p1");
        assert!(!state.start_editing());
        state.editable = true;
        assert!(state.start_editing());
        assert!(state.editing);
        assert!(!state.start_editing());
        state.on_input("p2");
        assert_eq!(state.id, "p2");
        assert_eq!(state.events, vec![ProviderIdFieldEvent::Edited]);
        state.finish_editing();
        assert!(!state.editing);
        assert!(state.start_editing());
        state.cancel_editing();
        assert!(!state.editing);
        state.sync_props(false, "p3");
        assert_eq!(state.id, "p3");
        assert!(!state.editable);
    }
}
