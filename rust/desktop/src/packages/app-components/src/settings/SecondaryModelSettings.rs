//! Port of `packages/app-components/src/settings/SecondaryModelSettings.vue` (1080 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Map, Value};

use crate::prelude::*;
use crate::packages::app_client::src::composables::useConfirmDialog::{
    ConfirmOptions, ConfirmVariant,
};
use crate::packages::app_components::src::settings::SecondaryModelPicker::SecondaryModelGroup;
use crate::packages::app_core::src::api::types::AppProvider;
use crate::packages::app_core::src::lib::model_display::provider_display_name;
use crate::packages::app_core::src::lib::model_thinking::{
    default_thinking_level_for, effort_label, model_thinking_availability, segments_for,
    ModelThinkingInfo,
};
use crate::packages::app_core::src::lib::secondary_model::{
    arrange_provider_models, build_secondary_model_config,
    normalize_secondary_model_description, read_secondary_model_selection,
    to_secondary_model_config_patch, SecondaryModelOptionRef, SecondaryModelProviderGroup,
    SecondaryModelSelection, SecondaryModelSelectionItem,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "packages/app-components/src/settings/SecondaryModelSettings.vue";
pub const TS_LINES: usize = 1080;

pub fn secondary_model_settings_el(title: &str, summary: &str, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(title.to_string()))
        .child(div().text_size(px(11.)).text_color(th.muted).child(summary.to_string()))
}

pub const TS_FUNCTIONS: &[&str] = &[
    "emptyProvidersSummary",
    "summaryText",
    "candidatesHint",
    "isKnownModel",
    "optionLabel",
    "optionProvider",
    "supportsThinking",
    "effectiveEffort",
    "effortOptionsFor",
    "canonicalize",
    "signatureOf",
    "committedConfig",
    "restoreCommittedSelection",
    "emitConfig",
    "emitSelection",
    "syncFromConfig",
    "onToggleFollow",
    "onToggleProvider",
    "onToggleModel",
    "removeModel",
    "releaseProviderModel",
    "onEffortChange",
    "hasActiveTextSelection",
    "focusDescTrigger",
    "focusRuleTrigger",
    "onDescTriggerClick",
    "onRuleTextClick",
    "startEditDesc",
    "cancelEditDesc",
    "onEditorSaveShortcut",
    "shouldSkipBlurSave",
    "onDescBlur",
    "saveDesc",
    "onDescPointerEnter",
    "openRuleEditor",
    "cancelRuleEdit",
    "onRuleBlur",
    "saveRule",
    "toggleRuleExpanded",
    "measureRuleClamp",
    "measureListScroll",
    "measureOnResize",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub config: Option<Value>,
    pub groups: Vec<SecondaryModelGroup>,
    pub model_info_by_id: HashMap<String, ModelThinkingInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecondaryModelOptionInfo {
    pub label: String,
    pub provider: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LastEmittedConfig {
    pub value: Option<Value>,
    pub sig: String,
}

pub fn is_empty_selection(follow_main: bool, item_count: usize, all_provider_count: usize) -> bool {
    !follow_main && item_count == 0 && all_provider_count == 0
}

pub fn has_invalid_empty_pool(follow_main: bool, item_count: usize, all_provider_count: usize) -> bool {
    !follow_main && item_count == 0 && all_provider_count > 0
}

pub fn candidate_count(follow_main: bool, item_count: usize) -> usize {
    item_count + usize::from(follow_main)
}

fn translate(locale: Locale, key: &str, params: &[(&str, String)]) -> String {
    let mut text = t(locale, key).to_string();
    for (name, value) in params {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

fn provider_groups(groups: &[SecondaryModelGroup]) -> Vec<SecondaryModelProviderGroup> {
    groups
        .iter()
        .map(|group| SecondaryModelProviderGroup {
            provider: group.provider.clone(),
            options: group
                .options
                .iter()
                .map(|option| SecondaryModelOptionRef { id: option.id.clone() })
                .collect(),
        })
        .collect()
}

pub fn canonicalize(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(canonicalize).collect()),
        Value::Object(object) => {
            let mut sorted: BTreeMap<&String, &Value> = BTreeMap::new();
            for (key, entry) in object {
                sorted.insert(key, entry);
            }
            let mut next = Map::new();
            for (key, entry) in sorted {
                next.insert(key.clone(), canonicalize(entry));
            }
            Value::Object(next)
        }
        other => other.clone(),
    }
}

pub fn signature_of(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "null".to_string();
    };
    if let Value::Object(object) = value {
        if object.is_empty() {
            return "null".to_string();
        }
    }
    serde_json::to_string(&canonicalize(value)).unwrap_or_else(|_| "null".to_string())
}

pub fn has_active_text_selection(
    container_is_node: bool,
    selection_collapsed: bool,
    selection_text_len: usize,
    anchor_inside: bool,
    focus_inside: bool,
) -> bool {
    container_is_node && !selection_collapsed && selection_text_len > 0 && (anchor_inside || focus_inside)
}

pub fn editor_save_shortcut(is_enter: bool, meta_key: bool, ctrl_key: bool, is_ime: bool) -> bool {
    is_enter && (meta_key || ctrl_key) && !is_ime
}

pub fn should_skip_blur_save(target_is_active_without_focus: bool, related_inside_skip: bool) -> bool {
    target_is_active_without_focus || related_inside_skip
}

fn find_locked_group<'a>(
    groups: &'a [SecondaryModelGroup],
    all_providers: &[String],
    alias: &str,
) -> Option<&'a SecondaryModelGroup> {
    groups.iter().find(|group| {
        all_providers.contains(&group.provider)
            && group.options.iter().any(|option| option.id == alias)
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct SecondaryModelSettingsState {
    pub props: Props,
    pub providers: Vec<AppProvider>,
    pub locale: Locale,
    pub follow_main: bool,
    pub all_providers: Vec<String>,
    pub items: Vec<SecondaryModelSelectionItem>,
    pub rule: String,
    pub editing_desc_alias: Option<String>,
    pub desc_draft: String,
    pub desc_edit_original: String,
    pub rule_editing: bool,
    pub rule_draft: String,
    pub rule_edit_original: String,
    pub rule_expanded: bool,
    pub rule_clamped: bool,
    pub desc_truncated: BTreeMap<String, bool>,
    pub picker_open: bool,
    pub list_can_scroll_up: bool,
    pub list_can_scroll_down: bool,
    pub last_emitted: Option<LastEmittedConfig>,
    pub last_synced_sig: Option<String>,
    pub emitted_patches: Vec<Value>,
    pub measure_list_pending: bool,
    pub measure_rule_pending: bool,
    pub focus_desc_alias_pending: Option<String>,
    pub focus_rule_pending: bool,
    pub scroll_desc_into_view_pending: bool,
    pub scroll_rule_into_view_pending: bool,
}

impl SecondaryModelSettingsState {
    pub fn new(props: Props) -> Self {
        Self {
            props,
            providers: Vec::new(),
            locale: Locale::En,
            follow_main: true,
            all_providers: Vec::new(),
            items: Vec::new(),
            rule: String::new(),
            editing_desc_alias: None,
            desc_draft: String::new(),
            desc_edit_original: String::new(),
            rule_editing: false,
            rule_draft: String::new(),
            rule_edit_original: String::new(),
            rule_expanded: false,
            rule_clamped: false,
            desc_truncated: BTreeMap::new(),
            picker_open: false,
            list_can_scroll_up: false,
            list_can_scroll_down: false,
            last_emitted: None,
            last_synced_sig: None,
            emitted_patches: Vec::new(),
            measure_list_pending: false,
            measure_rule_pending: false,
            focus_desc_alias_pending: None,
            focus_rule_pending: false,
            scroll_desc_into_view_pending: false,
            scroll_rule_into_view_pending: false,
        }
    }

    pub fn with_providers(mut self, providers: Vec<AppProvider>) -> Self {
        self.providers = providers;
        self
    }

    pub fn schedule_measure(&mut self) {
        self.measure_list_pending = true;
        self.measure_rule_pending = true;
    }

    pub fn take_emitted_patches(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.emitted_patches)
    }

    pub fn option_by_id(&self) -> HashMap<String, SecondaryModelOptionInfo> {
        let mut map = HashMap::new();
        for group in &self.props.groups {
            for option in &group.options {
                map.insert(
                    option.id.clone(),
                    SecondaryModelOptionInfo {
                        label: option.label.clone(),
                        provider: group.provider.clone(),
                    },
                );
            }
        }
        map
    }

    pub fn picker_groups(&self) -> Vec<SecondaryModelGroup> {
        let mut groups = self.props.groups.clone();
        for provider in &self.all_providers {
            if !groups.iter().any(|group| &group.provider == provider) {
                groups.push(SecondaryModelGroup { provider: provider.clone(), options: Vec::new() });
            }
        }
        groups
    }

    pub fn selected_aliases(&self) -> Vec<String> {
        self.items.iter().map(|item| item.alias.clone()).collect()
    }

    pub fn is_empty_selection(&self) -> bool {
        is_empty_selection(self.follow_main, self.items.len(), self.all_providers.len())
    }

    pub fn has_invalid_empty_pool(&self) -> bool {
        has_invalid_empty_pool(self.follow_main, self.items.len(), self.all_providers.len())
    }

    pub fn candidate_count(&self) -> usize {
        candidate_count(self.follow_main, self.items.len())
    }

    pub fn empty_providers_summary(&self, locale: Locale) -> String {
        if self.all_providers.len() == 1 {
            let provider_id = &self.all_providers[0];
            let display = provider_display_name(
                provider_id,
                &|key| t(locale, key).to_string(),
                Some(&self.providers),
            );
            return translate(
                locale,
                "settings.secondaryModelEmptyProviderSummary",
                &[("provider", display)],
            );
        }
        translate(
            locale,
            "settings.secondaryModelEmptyProvidersSummary",
            &[("count", self.all_providers.len().to_string())],
        )
    }

    pub fn summary_text(&self, locale: Locale) -> String {
        if self.is_empty_selection() {
            return t(locale, "settings.secondaryModelSelectAtLeastOne").to_string();
        }
        if self.items.is_empty() && !self.all_providers.is_empty() {
            let empty = self.empty_providers_summary(locale);
            return if self.follow_main {
                format!(
                    "{} · {}",
                    t(locale, "settings.secondaryModelFollowMain"),
                    empty
                )
            } else {
                empty
            };
        }
        if self.follow_main && self.items.is_empty() {
            return t(locale, "settings.secondaryModelFollowMain").to_string();
        }
        if self.candidate_count() == 1 {
            return self.option_label(&self.items[0].alias);
        }
        translate(
            locale,
            "settings.secondaryModelSelectedCount",
            &[("count", self.candidate_count().to_string())],
        )
    }

    pub fn candidates_hint(&self, locale: Locale) -> String {
        if self.is_empty_selection() {
            return t(locale, "settings.secondaryModelHintSelectAtLeastOne").to_string();
        }
        if self.follow_main && self.items.is_empty() {
            return t(locale, "settings.secondaryModelHintFollowOnly").to_string();
        }
        if self.candidate_count() == 0 {
            return t(locale, "settings.secondaryModelHintEmptyProvider").to_string();
        }
        if !self.follow_main && self.items.len() == 1 && self.all_providers.is_empty() {
            return translate(
                locale,
                "settings.secondaryModelHintFixedSingle",
                &[("model", self.option_label(&self.items[0].alias))],
            );
        }
        t(locale, "settings.secondaryModelHintMulti").to_string()
    }

    pub fn is_known_model(&self, alias: &str) -> bool {
        self.option_by_id().contains_key(alias)
    }

    pub fn option_label(&self, alias: &str) -> String {
        self.option_by_id()
            .get(alias)
            .map(|option| option.label.clone())
            .unwrap_or_else(|| alias.to_string())
    }

    pub fn option_provider(&self, alias: &str, locale: Locale) -> String {
        let Some(provider) = self.option_by_id().get(alias).map(|option| option.provider.clone()) else {
            return String::new();
        };
        if provider.is_empty() {
            return String::new();
        }
        provider_display_name(
            &provider,
            &|key| t(locale, key).to_string(),
            Some(&self.providers),
        )
    }

    pub fn supports_thinking(&self, alias: &str) -> bool {
        model_thinking_availability(self.props.model_info_by_id.get(alias)) != "unsupported"
    }

    pub fn effective_effort(&self, alias: &str) -> String {
        if let Some(item) = self.items.iter().find(|item| item.alias == alias) {
            if !item.effort.is_empty() {
                return item.effort.clone();
            }
        }
        default_thinking_level_for(self.props.model_info_by_id.get(alias))
    }

    pub fn effort_options_for(&self, alias: &str) -> Vec<(String, String)> {
        let mut segments = segments_for(self.props.model_info_by_id.get(alias));
        let current = self.effective_effort(alias);
        if !current.is_empty() && !segments.contains(&current) {
            segments.insert(0, current);
        }
        segments
            .into_iter()
            .map(|value| {
                let label = effort_label(&value);
                (value, label)
            })
            .collect()
    }

    pub fn committed_config(&self) -> Option<Value> {
        match &self.last_emitted {
            Some(last) => last.value.clone(),
            None => self.props.config.clone(),
        }
    }

    pub fn restore_committed_selection(&mut self) -> bool {
        if !self.is_empty_selection() {
            return false;
        }
        let groups = provider_groups(&self.props.groups);
        let selection = read_secondary_model_selection(self.committed_config().as_ref(), &groups);
        self.follow_main = selection.follow_main;
        self.all_providers = selection.all_providers;
        self.items = selection.items;
        self.schedule_measure();
        true
    }

    pub fn emit_config(&mut self, next: Option<Value>) -> Option<Value> {
        let base = self.committed_config();
        let sig = signature_of(next.as_ref());
        if sig == signature_of(base.as_ref()) {
            return None;
        }
        let patch = to_secondary_model_config_patch(base.as_ref(), next.as_ref());
        self.last_emitted = Some(LastEmittedConfig { value: next, sig });
        self.emitted_patches.push(patch.clone());
        Some(patch)
    }

    pub fn emit_selection(&mut self) -> Option<Value> {
        if self.is_empty_selection() {
            if self.picker_open {
                self.schedule_measure();
                return None;
            }
            self.follow_main = true;
        }
        let selection = SecondaryModelSelection {
            follow_main: self.follow_main,
            all_providers: self.all_providers.clone(),
            items: self.items.clone(),
            rule: self.rule.clone(),
        };
        let next = build_secondary_model_config(&selection);
        let patch = self.emit_config(next);
        self.schedule_measure();
        patch
    }

    pub fn sync_from_config(&mut self, next: Option<&Value>) {
        let next_sig = signature_of(next);
        if let Some(last) = self.last_emitted.clone() {
            if next_sig == last.sig {
                self.last_emitted = None;
                self.last_synced_sig = Some(next_sig);
            }
            if !self.is_empty_selection() {
                let groups = provider_groups(&self.props.groups);
                self.items = arrange_provider_models(&self.items, &groups, &self.all_providers);
            }
            return;
        }
        if self.picker_open
            && self.is_empty_selection()
            && self.last_synced_sig.as_deref() == Some(next_sig.as_str())
        {
            return;
        }
        self.last_synced_sig = Some(next_sig);
        let groups = provider_groups(&self.props.groups);
        let selection = read_secondary_model_selection(next, &groups);
        self.follow_main = selection.follow_main;
        self.all_providers = selection.all_providers;
        self.items = selection.items;
        self.rule = selection.rule.clone();

        if let Some(alias) = self.editing_desc_alias.clone() {
            let current = self.items.iter().find(|item| item.alias == alias);
            if current.is_none_or(|item| item.description != self.desc_edit_original) {
                self.editing_desc_alias = None;
            }
        }
        if self.rule_editing && selection.rule != self.rule_edit_original {
            self.rule_editing = false;
        }
        self.rule_expanded = false;
        self.schedule_measure();
    }

    pub fn on_toggle_follow(&mut self) -> Option<Value> {
        self.follow_main = !self.follow_main;
        self.emit_selection()
    }

    pub fn on_toggle_provider(&mut self, provider: &str) -> Option<Value> {
        if self.all_providers.iter().any(|entry| entry == provider) {
            let group_ids: BTreeSet<String> = self
                .props
                .groups
                .iter()
                .find(|group| group.provider == provider)
                .map(|group| group.options.iter().map(|option| option.id.clone()).collect())
                .unwrap_or_default();
            if let Some(alias) = self.editing_desc_alias.as_deref() {
                if group_ids.contains(alias) {
                    self.editing_desc_alias = None;
                }
            }
            self.all_providers.retain(|entry| entry != provider);
            self.items.retain(|item| !group_ids.contains(&item.alias));
        } else {
            self.all_providers.push(provider.to_string());
            let groups = provider_groups(&self.props.groups);
            self.items = arrange_provider_models(&self.items, &groups, &self.all_providers);
        }
        self.emit_selection()
    }

    pub fn on_toggle_model(&mut self, alias: &str) -> Option<Value> {
        if self.selected_aliases().iter().any(|selected| selected == alias) {
            let before = self.emitted_patches.len();
            let mut confirm = |_options: &ConfirmOptions| true;
            let _ = self.remove_model(alias, false, &mut confirm);
            return if self.emitted_patches.len() > before {
                self.emitted_patches.last().cloned()
            } else {
                None
            };
        }
        let item = SecondaryModelSelectionItem {
            alias: alias.to_string(),
            description: String::new(),
            effort: String::new(),
            provider_locked: false,
        };
        let mut items = self.items.clone();
        items.push(item);
        let groups = provider_groups(&self.props.groups);
        self.items = arrange_provider_models(&items, &groups, &self.all_providers);
        self.emit_selection()
    }

    pub fn remove_model(
        &mut self,
        alias: &str,
        confirm_provider_release: bool,
        confirm: &mut dyn FnMut(&ConfirmOptions) -> bool,
    ) -> bool {
        if self
            .items
            .iter()
            .any(|item| item.alias == alias && item.provider_locked)
        {
            return self.release_provider_model(alias, confirm_provider_release, confirm);
        }
        if self.editing_desc_alias.as_deref() == Some(alias) {
            self.editing_desc_alias = None;
        }
        self.items.retain(|item| item.alias != alias);
        self.emit_selection();
        true
    }

    pub fn release_provider_model(
        &mut self,
        alias: &str,
        should_confirm: bool,
        confirm: &mut dyn FnMut(&ConfirmOptions) -> bool,
    ) -> bool {
        let locale = self.locale;
        let Some(initial_group) = find_locked_group(&self.props.groups, &self.all_providers, alias) else {
            return false;
        };
        let provider = initial_group.provider.clone();
        let option_count = initial_group.options.len();
        if should_confirm && option_count > 1 {
            let display = provider_display_name(
                &provider,
                &|key| t(locale, key).to_string(),
                Some(&self.providers),
            );
            let options = ConfirmOptions {
                title: translate(
                    locale,
                    "settings.secondaryModelReleaseProviderTitle",
                    &[("provider", display)],
                ),
                message: Some(translate(
                    locale,
                    "settings.secondaryModelReleaseProviderMessage",
                    &[("model", self.option_label(alias))],
                )),
                confirm_label: Some(t(locale, "settings.secondaryModelRemove").to_string()),
                cancel_label: Some(t(locale, "common.cancel").to_string()),
                variant: Some(ConfirmVariant::Danger),
                ..ConfirmOptions::default()
            };
            if !confirm(&options) {
                return false;
            }
            if find_locked_group(&self.props.groups, &self.all_providers, alias).is_none() {
                return false;
            }
        }
        let Some(group) = find_locked_group(&self.props.groups, &self.all_providers, alias) else {
            return false;
        };
        let group_ids: BTreeSet<String> = group.options.iter().map(|option| option.id.clone()).collect();
        let provider = group.provider.clone();
        if self.editing_desc_alias.as_deref() == Some(alias) {
            self.editing_desc_alias = None;
        }
        self.all_providers.retain(|entry| entry != &provider);
        let groups = provider_groups(&self.props.groups);
        let items: Vec<SecondaryModelSelectionItem> = self
            .items
            .iter()
            .filter(|item| item.alias != alias)
            .map(|item| {
                let mut next = item.clone();
                if group_ids.contains(&next.alias) {
                    next.provider_locked = false;
                }
                next
            })
            .collect();
        self.items = arrange_provider_models(&items, &groups, &self.all_providers);
        self.emit_selection();
        true
    }

    pub fn on_effort_change(&mut self, alias: &str, effort: &str) -> bool {
        if self.effective_effort(alias) == effort {
            return false;
        }
        let default_effort = default_thinking_level_for(self.props.model_info_by_id.get(alias));
        let next_effort = if effort == default_effort { String::new() } else { effort.to_string() };
        for item in &mut self.items {
            if item.alias == alias {
                item.effort = next_effort.clone();
            }
        }
        self.emit_selection();
        true
    }

    pub fn on_desc_trigger_click(&mut self, alias: &str, active_selection: bool) -> bool {
        if active_selection {
            return false;
        }
        self.start_edit_desc(alias)
    }

    pub fn on_rule_text_click(&mut self, active_selection: bool) -> bool {
        if active_selection {
            return false;
        }
        self.open_rule_editor()
    }

    pub fn start_edit_desc(&mut self, alias: &str) -> bool {
        let Some(item) = self.items.iter().find(|item| item.alias == alias).cloned() else {
            return false;
        };
        if self.editing_desc_alias.as_deref() == Some(alias) {
            return false;
        }
        self.save_desc(false);
        self.save_rule(false);
        self.editing_desc_alias = Some(alias.to_string());
        self.desc_edit_original = item.description.clone();
        self.desc_draft = item.description;
        self.measure_list_pending = true;
        self.scroll_desc_into_view_pending = true;
        true
    }

    pub fn cancel_edit_desc(&mut self, restore_focus: bool) -> Option<String> {
        let alias = self.editing_desc_alias.take();
        if restore_focus {
            if let Some(alias) = &alias {
                self.focus_desc_alias_pending = Some(alias.clone());
            }
        } else {
            self.measure_list_pending = true;
        }
        alias
    }

    pub fn on_desc_blur(&mut self, skip_save: bool, restore_focus: bool) -> bool {
        if skip_save {
            return false;
        }
        self.save_desc(restore_focus)
    }

    pub fn save_desc(&mut self, restore_focus: bool) -> bool {
        let Some(alias) = self.editing_desc_alias.take() else {
            return false;
        };
        let description = normalize_secondary_model_description(&self.desc_draft);
        let current = self.items.iter().find(|item| item.alias == alias).cloned();
        let mut changed = false;
        if let Some(current) = current {
            if current.description != description {
                for item in &mut self.items {
                    if item.alias == alias {
                        item.description = description.clone();
                    }
                }
                self.emit_selection();
                changed = true;
            } else {
                self.measure_list_pending = true;
            }
        } else {
            self.measure_list_pending = true;
        }
        if restore_focus {
            self.focus_desc_alias_pending = Some(alias);
        }
        changed
    }

    pub fn on_desc_pointer_enter(
        &mut self,
        alias: &str,
        has_description: bool,
        scroll_width: f64,
        client_width: f64,
    ) -> bool {
        let truncated = has_description && scroll_width > client_width + 1.0;
        if !truncated && !self.desc_truncated.contains_key(alias) {
            return false;
        }
        self.desc_truncated.insert(alias.to_string(), truncated);
        true
    }

    pub fn open_rule_editor(&mut self) -> bool {
        if self.picker_open && self.is_empty_selection() {
            return false;
        }
        self.save_desc(false);
        self.rule_edit_original = self.rule.clone();
        self.rule_draft = self.rule.clone();
        self.rule_editing = true;
        self.measure_rule_pending = true;
        self.scroll_rule_into_view_pending = true;
        true
    }

    pub fn cancel_rule_edit(&mut self, restore_focus: bool) -> bool {
        if !self.rule_editing {
            return false;
        }
        self.rule_editing = false;
        if restore_focus {
            self.focus_rule_pending = true;
        }
        true
    }

    pub fn on_rule_blur(&mut self, skip_save: bool, restore_focus: bool) -> bool {
        if skip_save {
            return false;
        }
        self.save_rule(restore_focus)
    }

    pub fn save_rule(&mut self, restore_focus: bool) -> bool {
        if !self.rule_editing {
            return false;
        }
        let next_rule = self.rule_draft.trim().to_string();
        self.rule_editing = false;
        self.rule_expanded = false;
        let mut changed = false;
        if next_rule != self.rule {
            self.rule = next_rule;
            self.emit_selection();
            changed = true;
        }
        self.measure_rule_pending = true;
        if restore_focus {
            self.focus_rule_pending = true;
        }
        changed
    }

    pub fn toggle_rule_expanded(&mut self) -> bool {
        self.rule_expanded = !self.rule_expanded;
        self.measure_rule_pending = true;
        self.rule_expanded
    }

    pub fn measure_rule_clamp(&mut self, has_element: bool, scroll_height: f64, client_height: f64) {
        if !has_element || self.rule_expanded {
            self.rule_clamped = false;
            return;
        }
        self.rule_clamped = scroll_height > client_height + 1.0;
    }

    pub fn measure_list_scroll(
        &mut self,
        has_element: bool,
        scroll_top: f64,
        client_height: f64,
        scroll_height: f64,
    ) {
        if !has_element {
            self.list_can_scroll_up = false;
            self.list_can_scroll_down = false;
            return;
        }
        self.list_can_scroll_up = scroll_top > 1.0;
        self.list_can_scroll_down = scroll_top + client_height < scroll_height - 1.0;
    }

    pub fn on_before_unmount(&mut self) {
        self.restore_committed_selection();
        self.save_desc(false);
        self.save_rule(false);
    }

    pub fn focus_desc_trigger(&mut self) -> bool {
        true
    }

    pub fn focus_rule_trigger(&mut self) -> bool {
        true
    }

    pub fn on_editor_save_shortcut(&mut self, key: &str, cmd_or_ctrl: bool, is_rule: bool) -> bool {
        if !cmd_or_ctrl || !key.eq_ignore_ascii_case("Enter") {
            return false;
        }
        if is_rule {
            self.save_rule(true);
        } else {
            self.save_desc(true);
        }
        true
    }

    pub fn measure_on_resize(
        &mut self,
        has_element: bool,
        scroll_top: f64,
        client_height: f64,
        scroll_height: f64,
    ) {
        self.measure_list_scroll(has_element, scroll_top, client_height, scroll_height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::secondary_model::SecondaryModelSelectionItem;

    fn group(provider: &str, ids: &[(&str, &str)]) -> SecondaryModelGroup {
        SecondaryModelGroup {
            provider: provider.to_string(),
            options: ids
                .iter()
                .map(|(id, label)| crate::packages::app_components::src::settings::SecondaryModelPicker::SecondaryModelOption {
                    id: (*id).to_string(),
                    label: (*label).to_string(),
                })
                .collect(),
        }
    }

    fn groups() -> Vec<SecondaryModelGroup> {
        vec![
            group("openai", &[("gpt-4o", "GPT-4o"), ("o3", "o3")]),
            group("moonshot", &[("kimi-k2", "Kimi K2")]),
            group("empty", &[]),
        ]
    }

    fn info(capabilities: &[&str], efforts: &[&str], default: &str) -> ModelThinkingInfo {
        ModelThinkingInfo {
            capabilities: capabilities.iter().map(|s| s.to_string()).collect(),
            supportEfforts: efforts.iter().map(|s| s.to_string()).collect(),
            defaultEffort: default.to_string(),
            adaptiveThinking: false,
        }
    }

    fn state(config: Option<Value>) -> SecondaryModelSettingsState {
        let mut info_map = HashMap::new();
        info_map.insert("gpt-4o".to_string(), info(&["thinking"], &["low", "medium", "high"], "medium"));
        info_map.insert("o3".to_string(), info(&[], &[], ""));
        info_map.insert("kimi-k2".to_string(), info(&["always_thinking"], &["low", "high"], "high"));
        let props = Props { config, groups: groups(), model_info_by_id: info_map };
        let mut state = SecondaryModelSettingsState::new(props);
        state.sync_from_config(state.props.config.clone().as_ref());
        state
    }

    #[core::prelude::v1::test]
    fn reads_and_emits_selection_patches() {
        let mut state = state(None);
        assert!(state.follow_main);
        assert!(state.items.is_empty());
        assert_eq!(state.summary_text(Locale::En), "Follow current session");
        assert_eq!(state.candidates_hint(Locale::En), "Subagents use the same model as the current session");

        let patch = state.on_toggle_follow();
        assert!(state.follow_main);
        assert_eq!(patch, None);
        assert!(state.follow_main);

        state.on_toggle_model("gpt-4o");
        assert_eq!(state.items.len(), 1);
        assert_eq!(state.selected_aliases(), vec!["gpt-4o"]);
        assert_eq!(state.summary_text(Locale::En), "2 selected");
        let patch = state.on_toggle_follow().unwrap();
        assert_eq!(patch["followMain"], Value::Null);
        assert_eq!(patch["models"], json!({ "gpt-4o": "" }));
        assert_eq!(state.summary_text(Locale::En), "GPT-4o");
        let patch = state.on_toggle_follow().unwrap();
        assert_eq!(patch["followMain"], json!(true));
        assert_eq!(state.on_toggle_model("gpt-4o"), Some(Value::Null));
        assert!(state.items.is_empty());
        assert!(state.follow_main);
    }

    #[core::prelude::v1::test]
    fn provider_toggles_lock_and_release_models_with_confirmation() {
        let mut state = state(None);
        state.on_toggle_model("gpt-4o");
        state.on_toggle_provider("openai");
        assert!(state.all_providers.contains(&"openai".to_string()));
        assert_eq!(state.items.len(), 2);
        assert!(state.items.iter().all(|item| item.provider_locked));
        assert_eq!(state.summary_text(Locale::En), "3 selected");

        let mut asked = Vec::new();
        let mut confirm = |options: &ConfirmOptions| {
            asked.push(options.clone());
            false
        };
        assert!(!state.release_provider_model("o3", true, &mut confirm));
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].variant, Some(ConfirmVariant::Danger));
        assert_eq!(asked[0].title, "Stop selecting all openai models?");
        assert_eq!(state.items.len(), 2);

        let mut approve = |_options: &ConfirmOptions| true;
        assert!(state.release_provider_model("o3", true, &mut approve));
        assert!(!state.all_providers.contains(&"openai".to_string()));
        assert_eq!(state.items.len(), 1);
        assert_eq!(state.items[0].alias, "gpt-4o");
        assert!(!state.items[0].provider_locked);
    }

    #[core::prelude::v1::test]
    fn toggling_provider_off_clears_pending_description_edit_and_rule() {
        let mut state = state(None);
        state.on_toggle_provider("moonshot");
        assert_eq!(state.items.len(), 1);
        assert_eq!(state.items[0].alias, "kimi-k2");
        state.desc_truncated.insert("kimi-k2".into(), true);
        assert!(state.start_edit_desc("kimi-k2"));
        assert_eq!(state.editing_desc_alias.as_deref(), Some("kimi-k2"));
        state.on_toggle_provider("moonshot");
        assert_eq!(state.editing_desc_alias, None);
        assert!(state.items.is_empty());
        assert!(state.follow_main);
    }

    #[core::prelude::v1::test]
    fn sync_from_config_tracks_external_updates_and_pending_emits() {
        let config = serde_json::json!({
            "providers": ["openai"],
            "rule": "prefer cheap",
            "models": { "gpt-4o": { "description": "fast", "effort": "high" } }
        });
        let mut state = state(Some(config));
        assert!(!state.follow_main);
        assert_eq!(state.all_providers, vec!["openai"]);
        assert_eq!(state.items.len(), 2);
        assert_eq!(state.rule, "prefer cheap");
        let gpt = state.items.iter().find(|item| item.alias == "gpt-4o").unwrap();
        assert!(gpt.provider_locked);
        assert_eq!(state.effective_effort("gpt-4o"), "high");
        assert_eq!(
            state.effort_options_for("gpt-4o"),
            vec![
                ("off".to_string(), "Off".to_string()),
                ("low".to_string(), "Low".to_string()),
                ("medium".to_string(), "Medium".to_string()),
                ("high".to_string(), "High".to_string()),
            ]
        );
        assert_eq!(state.option_label("gpt-4o"), "GPT-4o");
        assert_eq!(state.option_provider("gpt-4o", Locale::En), "openai");
        assert_eq!(state.picker_groups().len(), 3);
        assert!(state.supports_thinking("gpt-4o"));
        assert!(!state.supports_thinking("o3"));
        assert_eq!(state.effective_effort("o3"), "off");
        assert_eq!(state.effort_options_for("o3"), vec![("off".to_string(), "Off".to_string())]);

        state.editing_desc_alias = Some("gpt-4o".into());
        state.desc_edit_original = "fast".into();
        state.rule_editing = true;
        state.rule_edit_original = "prefer cheap".into();
        let next = serde_json::json!({
            "providers": ["moonshot"],
            "rule": "changed",
            "models": { "kimi-k2": { "effort": "low" } }
        });
        state.sync_from_config(Some(&next));
        assert_eq!(state.editing_desc_alias, None);
        assert!(!state.rule_editing);
        assert_eq!(state.rule, "changed");
        assert_eq!(state.items.len(), 1);
        assert_eq!(state.items[0].alias, "kimi-k2");
    }

    #[core::prelude::v1::test]
    fn edits_descriptions_with_save_cancel_and_blur_guards() {
        let mut state = state(None);
        state.on_toggle_model("gpt-4o");
        assert!(state.on_desc_trigger_click("gpt-4o", false));
        assert_eq!(state.editing_desc_alias.as_deref(), Some("gpt-4o"));
        state.desc_draft = "  Fast\n   model  ".into();
        assert!(state.on_desc_blur(false, false));
        let item = state.items.iter().find(|item| item.alias == "gpt-4o").unwrap();
        assert_eq!(item.description, "Fast model");
        assert_eq!(state.editing_desc_alias, None);
        assert!(state.on_desc_trigger_click("gpt-4o", false));
        state.desc_draft = "changed".into();
        assert!(!state.on_desc_blur(true, false));
        assert_eq!(state.editing_desc_alias.as_deref(), Some("gpt-4o"));
        assert_eq!(state.cancel_edit_desc(true).as_deref(), Some("gpt-4o"));
        assert_eq!(state.focus_desc_alias_pending.as_deref(), Some("gpt-4o"));
        assert!(!state.start_edit_desc("missing"));
        assert!(editor_save_shortcut(true, false, true, false));
        assert!(!editor_save_shortcut(true, true, false, true));
        assert!(!editor_save_shortcut(false, true, true, false));
        assert!(should_skip_blur_save(true, false));
        assert!(should_skip_blur_save(false, true));
        assert!(!should_skip_blur_save(false, false));
        assert!(has_active_text_selection(true, false, 1, true, false));
        assert!(!has_active_text_selection(true, true, 1, true, true));
        assert!(!has_active_text_selection(true, false, 0, true, true));
    }

    #[core::prelude::v1::test]
    fn tracks_description_truncation_and_effort_changes() {
        let mut state = state(None);
        state.on_toggle_model("gpt-4o");
        assert!(state.on_desc_pointer_enter("gpt-4o", true, 120.0, 100.0));
        assert_eq!(state.desc_truncated.get("gpt-4o"), Some(&true));
        assert!(!state.on_desc_pointer_enter("missing", false, 120.0, 100.0));
        assert_eq!(state.effective_effort("gpt-4o"), "medium");
        assert!(state.on_effort_change("gpt-4o", "high"));
        assert_eq!(state.items[0].effort, "high");
        assert_eq!(state.effective_effort("gpt-4o"), "high");
        assert!(!state.on_effort_change("gpt-4o", "high"));
        assert!(state.on_effort_change("gpt-4o", "medium"));
        assert_eq!(state.items[0].effort, "");
    }

    #[core::prelude::v1::test]
    fn edits_rules_and_clamps_rule_text() {
        let mut state = state(None);
        state.on_toggle_model("gpt-4o");
        state.on_toggle_follow();
        assert!(!state.follow_main);
        assert!(state.on_rule_text_click(false));
        assert!(state.rule_editing);
        state.rule_draft = "  Prefer cheap  ".into();
        assert!(state.save_rule(false));
        assert_eq!(state.rule, "Prefer cheap");
        assert!(!state.rule_editing);
        assert!(state.measure_rule_pending);
        state.measure_rule_clamp(true, 120.0, 100.0);
        assert!(state.rule_clamped);
        assert!(state.toggle_rule_expanded());
        state.measure_rule_clamp(true, 120.0, 100.0);
        assert!(!state.rule_clamped);
        state.measure_list_scroll(true, 10.0, 100.0, 200.0);
        assert!(state.list_can_scroll_up && state.list_can_scroll_down);
        state.measure_list_scroll(true, 100.0, 100.0, 200.0);
        assert!(state.list_can_scroll_up && !state.list_can_scroll_down);
        state.measure_list_scroll(false, 10.0, 100.0, 200.0);
        assert!(!state.list_can_scroll_up && !state.list_can_scroll_down);
        state.picker_open = true;
        state.on_toggle_model("gpt-4o");
        assert!(state.is_empty_selection());
        assert!(state.restore_committed_selection());
        assert_eq!(state.items.len(), 1);
        assert_eq!(state.rule, "Prefer cheap");
    }

    #[core::prelude::v1::test]
    fn picker_open_defers_empty_selection_restore_and_before_unmount_restores() {
        let mut state = state(None);
        state.picker_open = true;
        state.on_toggle_follow();
        assert!(!state.follow_main);
        assert!(state.is_empty_selection());
        assert_eq!(state.emit_selection(), None);
        assert!(!state.follow_main);
        assert_eq!(state.emitted_patches.len(), 0);
        state.picker_open = false;
        state.on_before_unmount();
        assert!(state.follow_main);
        assert!(!state.is_empty_selection());
    }

    #[core::prelude::v1::test]
    fn helper_predicates_and_signatures_match_contract() {
        assert!(is_empty_selection(false, 0, 0));
        assert!(!is_empty_selection(true, 0, 0));
        assert!(has_invalid_empty_pool(false, 0, 1));
        assert!(!has_invalid_empty_pool(false, 1, 1));
        assert_eq!(candidate_count(true, 2), 3);
        assert_eq!(candidate_count(false, 2), 2);

        let a = serde_json::json!({ "b": 1, "a": { "d": 2, "c": [3, 4] } });
        let b = serde_json::json!({ "a": { "c": [3, 4], "d": 2 }, "b": 1 });
        assert_eq!(canonicalize(&a), canonicalize(&b));
        assert_eq!(signature_of(Some(&a)), signature_of(Some(&b)));
        assert_eq!(signature_of(None), "null");
        assert_eq!(signature_of(Some(&serde_json::json!({}))), "null");
    }
}
