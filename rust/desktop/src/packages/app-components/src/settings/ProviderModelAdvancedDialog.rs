//! Port of `packages/app-components/src/settings/ProviderModelAdvancedDialog.vue` (338 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::packages::app_core::src::lib::provider_form::{
    normalizeEfforts, setManagedCapabilities, ModelRow,
};
use crate::packages::app_ui::src::composables::ime_composition::ImeCompositionState;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/ProviderModelAdvancedDialog.vue";
pub const TS_LINES: usize = 338;

pub const TS_FUNCTIONS: &[&str] = &[
    "effortDraft",
    "setEffortInput",
    "focusEffort",
    "addEffort",
    "splitEffort",
    "setEffortValue",
    "removeEffort",
    "onEffortBlur",
    "onEffortKeydown",
    "setCapability",
    "confirm",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn provider_model_advanced_dialog_el(title: &str, body: AnyElement, th: Theme) -> Div {
    div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(title.to_string()))
        .child(body)
}

pub fn capability_label_key(capability: &str) -> Option<&'static str> {
    match capability {
        "image_in" => Some("providers.advanced.capImageIn"),
        "video_in" => Some("providers.advanced.capVideoIn"),
        "dynamically_loaded_tools" => Some("providers.advanced.capDynamicTools"),
        _ => None,
    }
}

pub fn split_effort_values(raw: &str) -> Vec<String> {
    let mut parts = raw.split([',', '，']);
    let first = parts.next().unwrap_or("").trim().to_string();
    let rest: Vec<String> = parts.map(|p| p.trim().to_string()).collect();
    let mut out = vec![first];
    let rest_len = rest.len();
    for (idx, part) in rest.into_iter().enumerate() {
        if !part.is_empty() || idx + 1 == rest_len {
            out.push(part);
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffortDraft {
    pub id: u64,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelAdvancedPatch {
    pub model: String,
    pub max_context_size: String,
    pub max_output_size: Option<f64>,
    pub support_efforts: Vec<String>,
    pub capabilities: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProviderModelAdvancedDialogEvent {
    Close,
    Confirm(ModelAdvancedPatch),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderModelAdvancedDialogState {
    pub open: bool,
    pub row: Option<ModelRow>,
    pub model: String,
    pub max_context_size: String,
    pub max_output_size: String,
    pub efforts: Vec<EffortDraft>,
    pub enabled: HashSet<String>,
    pub error: String,
    pub effort_seq: u64,
    pub effort_inputs: Vec<u64>,
    pub pending_focus: Option<u64>,
    pub events: Vec<ProviderModelAdvancedDialogEvent>,
    pub ime: ImeCompositionState,
}

impl Default for ProviderModelAdvancedDialogState {
    fn default() -> Self {
        Self {
            open: false,
            row: None,
            model: String::new(),
            max_context_size: String::new(),
            max_output_size: String::new(),
            efforts: Vec::new(),
            enabled: HashSet::new(),
            error: String::new(),
            effort_seq: 0,
            effort_inputs: Vec::new(),
            pending_focus: None,
            events: Vec::new(),
            ime: ImeCompositionState::new(),
        }
    }
}

impl ProviderModelAdvancedDialogState {
    pub fn new(open: bool, row: Option<ModelRow>) -> Self {
        let mut state = Self { open, row, ..Self::default() };
        state.watch_open(open);
        state
    }

    pub fn sync_props(&mut self, open: bool, row: Option<ModelRow>) {
        self.open = open;
        self.row = row;
        self.watch_open(open);
    }

    fn effort_draft(&mut self, value: String) -> EffortDraft {
        self.effort_seq += 1;
        EffortDraft { id: self.effort_seq, value }
    }

    pub fn watch_open(&mut self, is_open: bool) {
        let Some(row) = self.row.clone() else {
            return;
        };
        if !is_open {
            return;
        }
        self.model = row.model.clone();
        self.max_context_size = row.max_context_size.clone();
        self.max_output_size = row
            .max_output_size
            .map(|value| {
                if value.fract() == 0.0 {
                    format!("{}", value as i64)
                } else {
                    value.to_string()
                }
            })
            .unwrap_or_default();
        let prior_seq = self.effort_seq;
        self.efforts = row
            .support_efforts
            .iter()
            .map(|effort| {
                self.effort_seq += 1;
                EffortDraft { id: self.effort_seq, value: effort.clone() }
            })
            .collect();
        let _ = prior_seq;
        self.enabled = row.capabilities.iter().cloned().collect();
        self.error.clear();
        self.pending_focus = None;
        self.events.clear();
    }

    pub fn set_effort_input(&mut self, id: u64, present: bool) {
        if present {
            if !self.effort_inputs.contains(&id) {
                self.effort_inputs.push(id);
            }
        } else {
            self.effort_inputs.retain(|item| *item != id);
        }
    }

    fn focus_effort(&mut self, id: u64) {
        self.pending_focus = Some(id);
    }

    pub fn take_pending_focus(&mut self) -> Option<u64> {
        self.pending_focus.take()
    }

    pub fn add_effort(&mut self) -> u64 {
        let item = self.effort_draft(String::new());
        let id = item.id;
        self.efforts.push(item);
        self.focus_effort(id);
        id
    }

    pub fn split_effort(&mut self, id: u64) -> bool {
        let Some(index) = self.efforts.iter().position(|item| item.id == id) else {
            return false;
        };
        let item = self.efforts[index].clone();
        let parts = split_effort_values(&item.value);
        let first = parts.first().cloned().unwrap_or_default();
        let rest = if parts.len() > 1 { &parts[1..] } else { &[] };
        let added_values: Vec<String> = rest
            .iter()
            .enumerate()
            .filter(|(i, part)| !part.is_empty() || *i + 1 == rest.len())
            .map(|(_, part)| part.clone())
            .collect();
        let prior_seq = self.effort_seq;
        self.effort_seq = self.effort_seq.max(prior_seq);
        self.efforts[index].value = first;
        let mut inserted = Vec::new();
        for value in added_values {
            self.effort_seq += 1;
            inserted.push(EffortDraft { id: self.effort_seq, value });
        }
        let tail = inserted.last().map(|item| item.id);
        let mut next = Vec::with_capacity(self.efforts.len() + inserted.len());
        next.extend(self.efforts[..=index].iter().cloned());
        next.extend(inserted);
        next.extend(self.efforts[index + 1..].iter().cloned());
        self.efforts = next;
        if let Some(tail) = tail {
            self.focus_effort(tail);
        }
        true
    }

    pub fn set_effort_value(&mut self, id: u64, value: &str) -> bool {
        let Some(item) = self.efforts.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        item.value = value.to_string();
        if value.contains(',') || value.contains('，') {
            self.split_effort(id);
        }
        true
    }

    pub fn remove_effort(&mut self, id: u64) -> bool {
        let before = self.efforts.len();
        self.efforts.retain(|item| item.id != id);
        self.effort_inputs.retain(|item| *item != id);
        self.efforts.len() != before
    }

    pub fn on_effort_blur(&mut self, id: u64) -> bool {
        let Some(index) = self.efforts.iter().position(|item| item.id == id) else {
            return false;
        };
        if self.efforts[index].value.trim().is_empty() {
            self.remove_effort(id);
        } else {
            self.efforts[index].value = self.efforts[index].value.trim().to_lowercase();
        }
        true
    }

    pub fn on_effort_keydown(
        &mut self,
        id: u64,
        key: &str,
        is_composing: bool,
        key_code: i32,
        now_ms: f64,
    ) -> EffortKeyAction {
        if self.ime.is_ime_key_event(is_composing, key_code, now_ms) {
            return EffortKeyAction::Ignored;
        }
        if key == "Enter" {
            return EffortKeyAction::Blur(id);
        }
        if key == "Backspace"
            && self.efforts.iter().any(|item| item.id == id && item.value.is_empty())
        {
            self.remove_effort(id);
            return EffortKeyAction::Removed;
        }
        EffortKeyAction::Ignored
    }

    pub fn set_capability(&mut self, cap: &str, on: bool) {
        if on {
            self.enabled.insert(cap.to_string());
        } else {
            self.enabled.remove(cap);
        }
    }

    pub fn capability_enabled(&self, cap: &str) -> bool {
        self.enabled.contains(cap)
    }

    pub fn confirm(&mut self, locale: Locale) -> Option<ModelAdvancedPatch> {
        let row = self.row.as_ref()?;
        if self.model.trim().is_empty() {
            self.error = t(locale, "providers.error.modelRequired").to_string();
            return None;
        }
        let size = self.max_context_size.trim().to_string();
        if size.is_empty() {
            self.error = t(locale, "providers.error.contextSizeRequired").to_string();
            return None;
        }
        if !size.chars().all(|c| c.is_ascii_digit()) || size.parse::<u64>().map(|v| v < 1).unwrap_or(true) {
            self.error = t(locale, "providers.error.contextSizeInvalid").to_string();
            return None;
        }
        let output = self.max_output_size.trim().to_string();
        let max_output_size = if output.is_empty() {
            None
        } else if !output.chars().all(|c| c.is_ascii_digit())
            || output.parse::<u64>().map(|v| v < 1).unwrap_or(true)
        {
            self.error = t(locale, "providers.error.maxOutputSizeInvalid").to_string();
            return None;
        } else {
            output.parse::<f64>().ok()
        };
        let efforts: Vec<String> = self.efforts.iter().map(|item| item.value.clone()).collect();
        let patch = ModelAdvancedPatch {
            model: self.model.trim().to_string(),
            max_context_size: size,
            max_output_size,
            support_efforts: normalizeEfforts(&efforts),
            capabilities: setManagedCapabilities(&row.capabilities, &self.enabled),
        };
        self.error.clear();
        self.events
            .push(ProviderModelAdvancedDialogEvent::Confirm(patch.clone()));
        Some(patch)
    }

    pub fn close(&mut self) {
        self.events.push(ProviderModelAdvancedDialogEvent::Close);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffortKeyAction {
    Ignored,
    Blur(u64),
    Removed,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> ModelRow {
        ModelRow {
            model: "gpt".into(),
            max_context_size: "128000".into(),
            max_output_size: Some(16000.0),
            support_efforts: vec!["low".into(), "high".into()],
            capabilities: vec!["tool_use".into(), "image_in".into()],
            ..ModelRow::default()
        }
    }

    #[core::prelude::v1::test]
    fn splits_ascii_and_cjk_comma_separated_efforts() {
        assert_eq!(split_effort_values("low, medium，high"), vec!["low", "medium", "high"]);
        assert_eq!(split_effort_values("low, ,"), vec!["low", ""]);
        assert_eq!(capability_label_key("image_in"), Some("providers.advanced.capImageIn"));
        assert_eq!(capability_label_key("other"), None);
    }

    #[core::prelude::v1::test]
    fn syncs_row_edits_efforts_and_validates() {
        let mut state = ProviderModelAdvancedDialogState::new(true, Some(row()));
        assert_eq!(state.model, "gpt");
        assert_eq!(state.max_output_size, "16000");
        assert_eq!(state.efforts.len(), 2);
        assert!(state.capability_enabled("image_in"));

        let new_id = state.add_effort();
        assert_eq!(state.take_pending_focus(), Some(new_id));
        state.set_effort_value(new_id, "low,medium，HIGH");
        assert_eq!(
            state.efforts.iter().map(|e| e.value.as_str()).collect::<Vec<_>>(),
            vec!["low", "high", "low", "medium", "HIGH"]
        );
        state.on_effort_blur(new_id);
        assert_eq!(state.efforts[2].value, "low");
        state.set_effort_value(new_id, "   ");
        state.on_effort_blur(new_id);
        assert!(state.efforts.iter().all(|e| e.id != new_id));

        state.set_capability("image_in", false);
        state.set_capability("video_in", true);
        let patch = state.confirm(Locale::En).unwrap();
        assert_eq!(patch.model, "gpt");
        assert_eq!(patch.max_context_size, "128000");
        assert_eq!(patch.max_output_size, Some(16000.0));
        assert_eq!(patch.support_efforts, vec!["low", "high", "medium"]);
        assert!(!patch.capabilities.contains(&"image_in".to_string()));
        assert!(patch.capabilities.contains(&"video_in".to_string()));
        assert!(state.events.contains(&ProviderModelAdvancedDialogEvent::Confirm(patch)));

        state.model = "  ".into();
        assert!(state.confirm(Locale::En).is_none());
        assert!(!state.error.is_empty());
        state.model = "gpt".into();
        state.max_context_size = "12x".into();
        assert!(state.confirm(Locale::En).is_none());
        state.max_context_size = "128".into();
        state.max_output_size = "0".into();
        assert!(state.confirm(Locale::En).is_none());
        state.max_output_size = "".into();
        assert!(state.confirm(Locale::En).is_some());
    }

    #[core::prelude::v1::test]
    fn handles_effort_keyboard_and_ime_guard() {
        let mut state = ProviderModelAdvancedDialogState::new(true, Some(row()));
        let id = state.add_effort();
        assert_eq!(
            state.on_effort_keydown(id, "Enter", false, 13, 1000.0),
            EffortKeyAction::Blur(id)
        );
        assert_eq!(
            state.on_effort_keydown(id, "Backspace", false, 8, 1000.0),
            EffortKeyAction::Removed
        );
        assert!(!state.efforts.iter().any(|item| item.id == id));
        state.ime.on_composition_start();
        assert_eq!(
            state.on_effort_keydown(1, "Enter", false, 13, 1000.0),
            EffortKeyAction::Ignored
        );
    }
}
