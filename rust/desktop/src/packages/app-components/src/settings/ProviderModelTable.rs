//! Port of `packages/app-components/src/settings/ProviderModelTable.vue` (545 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::packages::app_core::src::lib::provider_form::{
    applyCatalogDefaults, emptyModelRow, findCatalogModel, ModelRow,
};
use crate::packages::app_components::src::settings::provider_model_advanced_dialog::ModelAdvancedPatch;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/ProviderModelTable.vue";
pub const TS_LINES: usize = 545;

pub const TS_FUNCTIONS: &[&str] = &[
    "rowKey",
    "addRow",
    "removeRow",
    "fillFromCatalog",
    "cancelFill",
    "onModelInput",
    "openAdvanced",
    "closeAdvanced",
    "confirmAdvanced",
    "customValues",
    "customValue",
    "splitCustom",
    "toggleCapability",
    "toggleEffort",
    "setDefaultEfforts",
    "useSuggestedEfforts",
    "hasThinking",
    "onCustomListInput",
    "onCustomListBlur",
    "effortListId",
    "offEffortListId",
    "effortOptions",
    "offEffortOptions",
    "setOptionalNumber",
    "setOptionalString",
    "setProtocol",
    "setAdaptiveThinking",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const CATALOG_FILL_DELAY_MS: u64 = 300;

pub fn provider_model_table_el(rows: &[String], th: Theme) -> Div {
    let mut table = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .flex()
        .flex_col();
    for r in rows {
        table = table.child(
            div()
                .border_b(px(1.))
                .border_color(th.line)
                .px(px(10.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(r.clone()),
        );
    }
    table
}

pub const CAPABILITY_OPTIONS: &[&str] = &[
    "tool_use",
    "thinking",
    "always_thinking",
    "image_in",
    "video_in",
    "audio_in",
    "pdf_in",
    "dynamically_loaded_tools",
];
pub const EFFORT_OPTIONS: &[&str] = &["low", "medium", "high", "max", "xhigh"];
pub const OFF_EFFORT_OPTIONS: &[&str] = &["none"];
pub const SUGGESTED_EFFORTS: &[&str] = &["low", "medium", "high"];

pub fn can_remove_row(row_count: usize) -> bool {
    row_count > 1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKey {
    Capabilities,
    SupportEfforts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionalNumberKey {
    MaxInputSize,
    MaxOutputSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionalStringKey {
    DefaultEffort,
    OffEffort,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModelTableEvent {
    Change,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelTableRow {
    pub id: u64,
    pub row: ModelRow,
    pub fresh: bool,
    pub pending_fill_at: Option<f64>,
    pub capability_draft: Option<String>,
    pub support_efforts_draft: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderModelTableState {
    pub managed: bool,
    pub catalog_models: Vec<Value>,
    pub rows: Vec<ModelTableRow>,
    pub editing_row: Option<u64>,
    pub row_seq: u64,
    pub events: Vec<ModelTableEvent>,
}

impl Default for ProviderModelTableState {
    fn default() -> Self {
        Self::new(false, Vec::new(), vec![emptyModelRow()])
    }
}

impl ProviderModelTableState {
    pub fn new(managed: bool, catalog_models: Vec<Value>, rows: Vec<ModelRow>) -> Self {
        let mut state = Self {
            managed,
            catalog_models,
            rows: Vec::new(),
            editing_row: None,
            row_seq: 0,
            events: Vec::new(),
        };
        for row in rows {
            state.push_row(row);
        }
        if state.rows.is_empty() {
            state.push_row(emptyModelRow());
        }
        state
    }

    fn push_row(&mut self, row: ModelRow) -> u64 {
        self.row_seq += 1;
        let id = self.row_seq;
        let fresh = row.model.trim().is_empty();
        self.rows.push(ModelTableRow {
            id,
            row,
            fresh,
            pending_fill_at: None,
            capability_draft: None,
            support_efforts_draft: None,
        });
        id
    }

    fn emit_change(&mut self) {
        self.events.push(ModelTableEvent::Change);
    }

    pub fn row(&self, id: u64) -> Option<&ModelTableRow> {
        self.rows.iter().find(|item| item.id == id)
    }

    pub fn row_mut(&mut self, id: u64) -> Option<&mut ModelTableRow> {
        self.rows.iter_mut().find(|item| item.id == id)
    }

    pub fn row_values(&self) -> Vec<ModelRow> {
        self.rows.iter().map(|item| item.row.clone()).collect()
    }

    pub fn row_key(&self, id: u64) -> Option<u64> {
        self.row(id).map(|item| item.id)
    }

    pub fn add_row(&mut self) -> u64 {
        let id = self.push_row(emptyModelRow());
        self.emit_change();
        id
    }

    pub fn remove_row(&mut self, id: u64) -> bool {
        if !can_remove_row(self.rows.len()) {
            return false;
        }
        let before = self.rows.len();
        self.rows.retain(|item| item.id != id);
        if self.editing_row == Some(id) {
            self.editing_row = None;
        }
        if self.rows.len() == before {
            return false;
        }
        self.emit_change();
        true
    }

    fn fill_from_catalog(&mut self, id: u64) -> bool {
        let Some(item) = self.rows.iter().find(|item| item.id == id).cloned() else {
            return false;
        };
        let Some(found) = findCatalogModel(&self.catalog_models, &item.row.model) else {
            return false;
        };
        let updated = applyCatalogDefaults(&item.row, &found, item.fresh);
        if let Some(target) = self.rows.iter_mut().find(|item| item.id == id) {
            target.row = updated;
            return true;
        }
        false
    }

    pub fn cancel_fill(&mut self, id: u64) -> bool {
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        item.pending_fill_at.take().is_some()
    }

    pub fn on_model_input(&mut self, id: u64, now_ms: f64) -> bool {
        if self.rows.iter().all(|item| item.id != id) {
            return false;
        }
        self.emit_change();
        self.cancel_fill(id);
        if let Some(item) = self.rows.iter_mut().find(|item| item.id == id) {
            item.pending_fill_at = Some(now_ms + CATALOG_FILL_DELAY_MS as f64);
        }
        true
    }

    pub fn tick(&mut self, now_ms: f64) -> usize {
        let due: Vec<u64> = self
            .rows
            .iter()
            .filter(|item| item.pending_fill_at.is_some_and(|at| at <= now_ms))
            .map(|item| item.id)
            .collect();
        let mut changed = 0;
        for id in due {
            if let Some(item) = self.rows.iter_mut().find(|item| item.id == id) {
                item.pending_fill_at = None;
            }
            if self.fill_from_catalog(id) {
                changed += 1;
            }
        }
        changed
    }

    pub fn on_before_unmount(&mut self) {
        for item in &mut self.rows {
            item.pending_fill_at = None;
        }
    }

    pub fn open_advanced(&mut self, id: u64, now_ms: f64) -> bool {
        let _ = now_ms;
        if self.rows.iter().all(|item| item.id != id) {
            return false;
        }
        if self.cancel_fill(id) {
            self.fill_from_catalog(id);
        }
        self.editing_row = Some(id);
        true
    }

    pub fn close_advanced(&mut self) {
        self.editing_row = None;
    }

    pub fn confirm_advanced(&mut self, patch: &ModelAdvancedPatch) -> bool {
        let Some(id) = self.editing_row else {
            return false;
        };
        self.cancel_fill(id);
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            self.editing_row = None;
            return false;
        };
        item.row.model = patch.model.clone();
        item.row.max_context_size = patch.max_context_size.clone();
        item.row.max_output_size = patch.max_output_size;
        item.row.support_efforts = patch.support_efforts.clone();
        item.row.capabilities = patch.capabilities.clone();
        item.fresh = false;
        self.editing_row = None;
        self.emit_change();
        true
    }

    fn list_values<'a>(&self, row: &'a ModelRow, key: ListKey) -> &'a [String] {
        match key {
            ListKey::Capabilities => &row.capabilities,
            ListKey::SupportEfforts => &row.support_efforts,
        }
    }

    pub fn custom_values(&self, id: u64, key: ListKey) -> Vec<String> {
        let Some(item) = self.row(id) else {
            return Vec::new();
        };
        let canonical: &[&str] = match key {
            ListKey::Capabilities => CAPABILITY_OPTIONS,
            ListKey::SupportEfforts => EFFORT_OPTIONS,
        };
        self.list_values(&item.row, key)
            .iter()
            .filter(|value| !canonical.contains(&value.as_str()))
            .cloned()
            .collect()
    }

    pub fn custom_value(&self, id: u64, key: ListKey) -> String {
        if let Some(item) = self.row(id) {
            let draft = match key {
                ListKey::Capabilities => item.capability_draft.clone(),
                ListKey::SupportEfforts => item.support_efforts_draft.clone(),
            };
            if let Some(draft) = draft {
                return draft;
            }
        }
        self.custom_values(id, key).join(", ")
    }

    pub fn split_custom(value: &str) -> Vec<String> {
        value
            .split(',')
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect()
    }

    pub fn toggle_capability(&mut self, id: u64, capability: &str, checked: bool) -> bool {
        let custom = self.custom_values(id, ListKey::Capabilities);
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        let selected: HashSet<&str> = item
            .row
            .capabilities
            .iter()
            .filter(|value| CAPABILITY_OPTIONS.contains(&value.as_str()))
            .map(String::as_str)
            .collect();
        let mut selected: HashSet<String> = selected.into_iter().map(str::to_string).collect();
        if checked {
            selected.insert(capability.to_string());
        } else {
            selected.remove(capability);
        }
        let mut next: Vec<String> = CAPABILITY_OPTIONS
            .iter()
            .filter(|value| selected.contains(**value))
            .map(|value| value.to_string())
            .collect();
        next.extend(custom);
        item.row.capabilities = next;
        self.emit_change();
        true
    }

    pub fn toggle_effort(&mut self, id: u64, effort: &str, checked: bool) -> bool {
        let custom = self.custom_values(id, ListKey::SupportEfforts);
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        let selected: HashSet<String> = item
            .row
            .support_efforts
            .iter()
            .filter(|value| EFFORT_OPTIONS.contains(&value.as_str()))
            .cloned()
            .collect();
        let mut selected = selected;
        if checked {
            selected.insert(effort.to_string());
        } else {
            selected.remove(effort);
        }
        let mut next: Vec<String> = EFFORT_OPTIONS
            .iter()
            .filter(|value| selected.contains(**value))
            .map(|value| value.to_string())
            .collect();
        next.extend(custom);
        item.row.support_efforts = next;
        self.emit_change();
        true
    }

    pub fn set_default_efforts(&mut self, id: u64, checked: bool) -> bool {
        if !checked {
            return false;
        }
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        item.row.support_efforts.clear();
        self.emit_change();
        true
    }

    pub fn use_suggested_efforts(&mut self, id: u64) -> bool {
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        item.row.support_efforts = SUGGESTED_EFFORTS.iter().map(|v| v.to_string()).collect();
        self.emit_change();
        true
    }

    pub fn has_thinking(&self, id: u64) -> bool {
        self.row(id).is_some_and(|item| {
            item.row
                .capabilities
                .iter()
                .any(|cap| cap == "thinking" || cap == "always_thinking")
        })
    }

    pub fn on_custom_list_input(&mut self, id: u64, key: ListKey, value: &str) -> bool {
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        match key {
            ListKey::Capabilities => item.capability_draft = Some(value.to_string()),
            ListKey::SupportEfforts => item.support_efforts_draft = Some(value.to_string()),
        }
        let canonical: &[&str] = match key {
            ListKey::Capabilities => CAPABILITY_OPTIONS,
            ListKey::SupportEfforts => EFFORT_OPTIONS,
        };
        let selected: HashSet<String> = match key {
            ListKey::Capabilities => item
                .row
                .capabilities
                .iter()
                .filter(|v| canonical.contains(&v.as_str()))
                .cloned()
                .collect(),
            ListKey::SupportEfforts => item
                .row
                .support_efforts
                .iter()
                .filter(|v| canonical.contains(&v.as_str()))
                .cloned()
                .collect(),
        };
        let mut next: Vec<String> = canonical
            .iter()
            .filter(|v| selected.contains(**v))
            .map(|v| v.to_string())
            .collect();
        next.extend(Self::split_custom(value));
        match key {
            ListKey::Capabilities => item.row.capabilities = next,
            ListKey::SupportEfforts => item.row.support_efforts = next,
        }
        self.emit_change();
        true
    }

    pub fn on_custom_list_blur(&mut self, id: u64, key: ListKey) -> bool {
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        match key {
            ListKey::Capabilities => item.capability_draft = None,
            ListKey::SupportEfforts => item.support_efforts_draft = None,
        }
        match key {
            ListKey::Capabilities => {
                let cloned = item.row.capabilities.clone();
                item.row.capabilities = cloned;
            }
            ListKey::SupportEfforts => {
                let cloned = item.row.support_efforts.clone();
                item.row.support_efforts = cloned;
            }
        }
        true
    }

    pub fn effort_list_id(&self, id: u64) -> String {
        format!("pmt-efforts-{}", id)
    }

    pub fn off_effort_list_id(&self, id: u64) -> String {
        format!("pmt-off-efforts-{}", id)
    }

    pub fn effort_options(&self, id: u64) -> Vec<String> {
        let Some(item) = self.row(id) else {
            return Vec::new();
        };
        let mut values: Vec<String> = Vec::new();
        for value in &item.row.support_efforts {
            if !values.contains(value) {
                values.push(value.clone());
            }
        }
        if let Some(current) = item.row.default_effort.as_deref().map(str::trim) {
            if !current.is_empty() && !values.iter().any(|v| v == current) {
                values.push(current.to_string());
            }
        }
        values
    }

    pub fn off_effort_options(&self, id: u64) -> Vec<String> {
        let Some(item) = self.row(id) else {
            return Vec::new();
        };
        let mut values: Vec<String> = OFF_EFFORT_OPTIONS.iter().map(|v| v.to_string()).collect();
        if let Some(current) = item.row.off_effort.as_deref().map(str::trim) {
            if !current.is_empty() && !values.iter().any(|v| v == current) {
                values.push(current.to_string());
            }
        }
        values
    }

    pub fn set_optional_number(&mut self, id: u64, key: OptionalNumberKey, value: &str) -> bool {
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        let trimmed = value.trim();
        let size = trimmed.parse::<f64>().ok();
        let next = match size {
            Some(size) if !trimmed.is_empty() && size.is_finite() && size > 0.0 => Some(size.trunc()),
            _ => None,
        };
        match key {
            OptionalNumberKey::MaxInputSize => item.row.max_input_size = next,
            OptionalNumberKey::MaxOutputSize => item.row.max_output_size = next,
        }
        self.emit_change();
        true
    }

    pub fn set_optional_string(&mut self, id: u64, key: OptionalStringKey, value: &str) -> bool {
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        let trimmed = value.trim();
        let next = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
        match key {
            OptionalStringKey::DefaultEffort => item.row.default_effort = next,
            OptionalStringKey::OffEffort => item.row.off_effort = next,
        }
        self.emit_change();
        true
    }

    pub fn set_protocol(&mut self, id: u64, value: &str) -> bool {
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        item.row.protocol = if value.is_empty() { None } else { Some(value.to_string()) };
        self.emit_change();
        true
    }

    pub fn set_adaptive_thinking(&mut self, id: u64, value: bool) -> bool {
        let Some(item) = self.rows.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        item.row.adaptive_thinking = Some(value);
        self.emit_change();
        true
    }

    pub fn protocol_options(&self, locale: Locale) -> Vec<(String, String)> {
        vec![
            (String::new(), t(locale, "providers.protocolDefault").to_string()),
            ("anthropic".into(), "Anthropic".into()),
            ("openai".into(), "OpenAI".into()),
            ("openai_responses".into(), "OpenAI Responses".into()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_components::src::settings::provider_model_advanced_dialog::ModelAdvancedPatch;
    use serde_json::json;

    fn catalog() -> Vec<Value> {
        vec![json!({
            "id": "m1",
            "name": "Model One",
            "maxContextSize": 128000,
            "maxOutputSize": 16000,
            "capabilities": ["tool_use", "image_in"],
            "supportEfforts": ["low", "high"]
        })]
    }

    #[core::prelude::v1::test]
    fn prevents_removing_last_model_row() {
        assert!(!can_remove_row(0));
        assert!(!can_remove_row(1));
        assert!(can_remove_row(2));
        let mut state = ProviderModelTableState::new(false, Vec::new(), vec![emptyModelRow()]);
        let first = state.rows[0].id;
        assert!(!state.remove_row(first));
        let second = state.add_row();
        assert!(state.remove_row(first));
        assert_eq!(state.rows.len(), 1);
        assert_eq!(state.rows[0].id, second);
    }

    #[core::prelude::v1::test]
    fn fills_from_catalog_after_debounce_and_on_advanced() {
        let mut state =
            ProviderModelTableState::new(false, catalog(), vec![emptyModelRow()]);
        let id = state.rows[0].id;
        state.row_mut(id).unwrap().row.model = "m1".into();
        state.on_model_input(id, 1000.0);
        assert_eq!(state.tick(1200.0), 0);
        assert_eq!(state.tick(1300.0), 1);
        let row = state.row(id).unwrap();
        assert_eq!(row.row.max_context_size, "128000");
        assert_eq!(row.row.max_output_size, Some(16000.0));
        assert_eq!(row.row.capabilities, vec!["tool_use", "thinking", "image_in"]);

        let second = state.add_row();
        state.row_mut(second).unwrap().row.model = "m1".into();
        state.on_model_input(second, 2000.0);
        assert!(state.open_advanced(second, 2000.0));
        assert_eq!(state.editing_row, Some(second));
        assert_eq!(state.row(second).unwrap().row.capabilities, vec!["tool_use", "thinking", "image_in"]);
        state.confirm_advanced(&ModelAdvancedPatch {
            model: "m1".into(),
            max_context_size: "64000".into(),
            max_output_size: None,
            support_efforts: vec!["low".into()],
            capabilities: vec!["tool_use".into()],
        });
        let row = state.row(second).unwrap();
        assert_eq!(row.row.max_context_size, "64000");
        assert_eq!(row.row.support_efforts, vec!["low"]);
        assert!(!row.fresh);
        assert_eq!(state.editing_row, None);
        assert_eq!(state.events.iter().filter(|e| **e == ModelTableEvent::Change).count(), 4);
    }

    #[core::prelude::v1::test]
    fn manages_efforts_capabilities_and_custom_lists() {
        let mut state =
            ProviderModelTableState::new(false, catalog(), vec![emptyModelRow()]);
        let id = state.rows[0].id;
        state.toggle_capability(id, "thinking", true);
        state.toggle_capability(id, "image_in", true);
        assert!(state.has_thinking(id));
        assert_eq!(
            state.row(id).unwrap().row.capabilities,
            vec!["tool_use", "thinking", "image_in"]
        );
        state.toggle_capability(id, "thinking", false);
        assert!(!state.has_thinking(id));

        state.toggle_effort(id, "high", true);
        state.toggle_effort(id, "low", true);
        assert_eq!(state.row(id).unwrap().row.support_efforts, vec!["low", "high"]);
        state.set_optional_string(id, OptionalStringKey::DefaultEffort, " high ");
        assert_eq!(state.effort_options(id), vec!["low", "high"]);
        state.set_default_efforts(id, true);
        assert!(state.row(id).unwrap().row.support_efforts.is_empty());
        state.use_suggested_efforts(id);
        assert_eq!(
            state.row(id).unwrap().row.support_efforts,
            vec!["low", "medium", "high"]
        );

        state.on_custom_list_input(id, ListKey::Capabilities, "custom_a, custom_b");
        assert_eq!(
            state.row(id).unwrap().row.capabilities,
            vec!["tool_use", "image_in", "custom_a", "custom_b"]
        );
        assert_eq!(state.custom_value(id, ListKey::Capabilities), "custom_a, custom_b");
        assert!(state.on_custom_list_blur(id, ListKey::Capabilities));
        assert_eq!(state.custom_value(id, ListKey::Capabilities), "custom_a, custom_b");
        assert_eq!(state.effort_list_id(id), format!("pmt-efforts-{id}"));
        assert_eq!(state.off_effort_options(id), vec!["none"]);
        assert_eq!(
            state.protocol_options(Locale::En)[0].1,
            t(Locale::En, "providers.protocolDefault")
        );

        state.set_optional_number(id, OptionalNumberKey::MaxOutputSize, "4096");
        assert_eq!(state.row(id).unwrap().row.max_output_size, Some(4096.0));
        state.set_optional_number(id, OptionalNumberKey::MaxOutputSize, "-1");
        assert_eq!(state.row(id).unwrap().row.max_output_size, None);
        state.set_protocol(id, "openai_responses");
        assert_eq!(state.row(id).unwrap().row.protocol.as_deref(), Some("openai_responses"));
        state.set_protocol(id, "");
        assert_eq!(state.row(id).unwrap().row.protocol, None);
        state.set_adaptive_thinking(id, false);
        assert_eq!(state.row(id).unwrap().row.adaptive_thinking, Some(false));
    }
}
