//! Port of `packages/app-components/src/settings/AddProviderPage.vue` (683 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::{
    AppProvider, ImportCatalogProviderInput,
};
use crate::packages::app_core::src::lib::provider_form::{
    buildAddProviderInput, catalogModelToRow, flattenCatalogModels, importedProviderDisplayName,
    provider_id_valid, ModelRow, ProviderFormState,
};
use crate::packages::app_core::src::lib::provider_presets::{
    catalogNameToProviderId, kimiCodingProviderFor, presetCatalogEntry, presetDisplayName,
    ProviderPreset, PROVIDER_PRESETS,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/AddProviderPage.vue";
pub const TS_LINES: usize = 683;

pub const TS_FUNCTIONS: &[&str] = &[
    "selectSource",
    "selectPreset",
    "presetChipName",
    "loadCatalog",
    "rejectReasonText",
    "entryDisplayType",
    "selectEntry",
    "backToCatalogList",
    "showImportError",
    "validateImport",
    "submitImport",
    "showRegistryError",
    "submitRegistry",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderSource {
    Preset,
    Catalog,
    Registry,
    Manual,
}

pub fn add_provider_page_el(title: &str, body: AnyElement, th: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(title.to_string()))
        .child(body)
}

impl Default for ProviderSource {
    fn default() -> Self {
        Self::Preset
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogLoadState {
    Loading,
    Ready,
    Error,
    Unsupported,
}

impl Default for CatalogLoadState {
    fn default() -> Self {
        Self::Loading
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CatalogLoadResult {
    Ok(Vec<Value>),
    Unsupported,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AddProviderPageEvent {
    Added(String),
    Cancel,
    Notify {
        severity: String,
        title: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportForm {
    pub name: String,
    pub id: String,
    pub api_key: String,
    pub base_url: String,
    pub models: Vec<ModelRow>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegistryForm {
    pub url: String,
    pub api_key: String,
}

pub trait AddProviderPageHost {
    fn providers(&self) -> Vec<AppProvider>;
    fn preset_catalog_providers(&self) -> Vec<Value>;
    fn preset_catalog_state(&self) -> String;
    fn load_catalog_providers(&mut self) -> CatalogLoadResult;
    fn add_provider(&mut self, input: &Value) -> Option<String>;
    fn import_catalog_provider(&mut self, input: &ImportCatalogProviderInput) -> Option<String>;
    fn update_provider(&mut self, provider_id: &str, input: &Value) -> Option<String>;
    fn import_custom_registry(
        &mut self,
        url: &str,
        api_key: Option<&str>,
    ) -> Result<Vec<AppProvider>, String>;
}

#[derive(Default)]
pub struct DesktopAddProviderPageHost {
    pub list: Vec<AppProvider>,
    pub presets: Vec<Value>,
}

impl AddProviderPageHost for DesktopAddProviderPageHost {
    fn providers(&self) -> Vec<AppProvider> { self.list.clone() }
    fn preset_catalog_providers(&self) -> Vec<Value> { self.presets.clone() }
    fn preset_catalog_state(&self) -> String { if self.presets.is_empty() { "idle" } else { "ready" }.to_string() }
    fn load_catalog_providers(&mut self) -> CatalogLoadResult {
        use crate::packages::app_components::src::composables::desktopHost as host;
        match host::call("listCatalogProviders", json!([])).and_then(|value| host::array(&value)) {
            Ok(items) => { self.presets = items.clone(); CatalogLoadResult::Ok(items) }
            Err(error) => { host::warn(&error); if host::api_code(&error) == Some(404) || error.starts_with("HTTP 404") { CatalogLoadResult::Unsupported } else { CatalogLoadResult::Error } }
        }
    }
    fn add_provider(&mut self, input: &Value) -> Option<String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        match host::call("addProvider", json!([input])).and_then(|value| host::provider(&value)) {
            Ok(provider) => { self.list.retain(|item| item.id != provider.id); self.list.push(provider); None }, Err(error) => Some(error)
        }
    }
    fn import_catalog_provider(&mut self, input: &ImportCatalogProviderInput) -> Option<String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        match host::call("importCatalogProvider", json!([host::catalog_import(input)])).and_then(|value| host::provider(&value["provider"])) {
            Ok(provider) => { self.list.retain(|item| item.id != provider.id); self.list.push(provider); None }, Err(error) => Some(error)
        }
    }
    fn update_provider(&mut self, provider_id: &str, input: &Value) -> Option<String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        match host::call("updateProvider", json!([provider_id, input])).and_then(|value| host::provider(&value["provider"])) {
            Ok(provider) => { self.list.retain(|item| item.id != provider_id); self.list.push(provider); None }, Err(error) => Some(error)
        }
    }
    fn import_custom_registry(&mut self, url: &str, api_key: Option<&str>) -> Result<Vec<AppProvider>, String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        let imported = host::providers(&host::call("importCustomRegistry", json!([{ "url": url, "apiKey": api_key }]))?["providers"])?;
        for provider in &imported { self.list.retain(|item| item.id != provider.id); self.list.push(provider.clone()); }
        Ok(imported)
    }
}

pub fn matches_catalog_filter(name: &str, id: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty() || name.to_lowercase().contains(&q) || id.to_lowercase().contains(&q)
}

fn entry_string(entry: &Value, key: &str) -> String {
    entry
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn entry_string_opt(entry: &Value, key: &str) -> Option<String> {
    entry.get(key).and_then(Value::as_str).map(str::to_string)
}

fn translate(locale: Locale, key: &str, params: &[(&str, String)]) -> String {
    let mut text = t(locale, key).to_string();
    for (name, value) in params {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

#[derive(Clone, Debug, PartialEq)]
pub struct AddProviderPageState {
    pub source: ProviderSource,
    pub preset_key: String,
    pub preset_catalog_items: Vec<Value>,
    pub preset_catalog_state: String,
    pub catalog_state: CatalogLoadState,
    pub catalog_items: Vec<Value>,
    pub search: String,
    pub selected: Option<Value>,
    pub import_form: ImportForm,
    pub name_edited: bool,
    pub table_touched: bool,
    pub show_api_key: bool,
    pub importing: bool,
    pub import_error: String,
    pub scroll_import_error_pending: bool,
    pub registry_form: RegistryForm,
    pub show_registry_key: bool,
    pub importing_registry: bool,
    pub registry_error: String,
    pub scroll_registry_error_pending: bool,
    pub events: Vec<AddProviderPageEvent>,
}

impl Default for AddProviderPageState {
    fn default() -> Self {
        Self {
            source: ProviderSource::Preset,
            preset_key: PROVIDER_PRESETS
                .first()
                .map(|preset| preset.key.to_string())
                .unwrap_or_default(),
            preset_catalog_items: Vec::new(),
            preset_catalog_state: "idle".to_string(),
            catalog_state: CatalogLoadState::Loading,
            catalog_items: Vec::new(),
            search: String::new(),
            selected: None,
            import_form: ImportForm::default(),
            name_edited: false,
            table_touched: false,
            show_api_key: false,
            importing: false,
            import_error: String::new(),
            scroll_import_error_pending: false,
            registry_form: RegistryForm::default(),
            show_registry_key: false,
            importing_registry: false,
            registry_error: String::new(),
            scroll_registry_error_pending: false,
            events: Vec::new(),
        }
    }
}

impl AddProviderPageState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn select_source(&mut self, next: ProviderSource) {
        self.source = next;
    }

    pub fn select_preset(&mut self, key: &str) {
        self.preset_key = key.to_string();
        self.source = ProviderSource::Preset;
    }

    pub fn sync_preset_catalog(&mut self, host: &dyn AddProviderPageHost) {
        self.preset_catalog_items = host.preset_catalog_providers();
        self.preset_catalog_state = host.preset_catalog_state();
        self.watch_visible_presets();
    }

    pub fn visible_presets(&self) -> Vec<&'static ProviderPreset> {
        if self.preset_catalog_state != "ready" {
            return PROVIDER_PRESETS.iter().collect();
        }
        PROVIDER_PRESETS
            .iter()
            .filter(|preset| presetCatalogEntry(preset, &self.preset_catalog_items).is_some())
            .collect()
    }

    pub fn watch_visible_presets(&mut self) {
        let presets = self.visible_presets();
        if presets.iter().any(|preset| preset.key == self.preset_key) {
            return;
        }
        if let Some(first) = presets.first() {
            self.select_preset(first.key);
        } else {
            self.select_source(ProviderSource::Manual);
        }
    }

    pub fn preset_chip_name(&self, preset: &ProviderPreset, locale: Locale) -> String {
        let fallback = t(locale, preset.name_key).to_string();
        presetDisplayName(
            preset,
            presetCatalogEntry(preset, &self.preset_catalog_items)
                .and_then(|entry| entry.get("name"))
                .and_then(Value::as_str),
            &fallback,
        )
    }

    pub fn load_catalog(&mut self, host: &mut dyn AddProviderPageHost) {
        self.catalog_state = CatalogLoadState::Loading;
        match host.load_catalog_providers() {
            CatalogLoadResult::Ok(items) => {
                self.catalog_items = items;
                self.catalog_state = CatalogLoadState::Ready;
            }
            CatalogLoadResult::Unsupported => {
                self.catalog_state = CatalogLoadState::Unsupported;
                self.catalog_items.clear();
            }
            CatalogLoadResult::Error => {
                self.catalog_state = CatalogLoadState::Error;
                self.catalog_items.clear();
            }
        }
    }

    pub fn on_mounted(&mut self, host: &mut dyn AddProviderPageHost) {
        self.sync_preset_catalog(host);
        self.load_catalog(host);
    }

    pub fn set_search(&mut self, search: &str) {
        self.search = search.to_string();
    }

    pub fn filtered_catalog(&self) -> Vec<Value> {
        let query = self.search.trim().to_lowercase();
        if query.is_empty() {
            return self.catalog_items.clone();
        }
        self.catalog_items
            .iter()
            .filter(|entry| {
                matches_catalog_filter(
                    &entry_string(entry, "name"),
                    &entry_string(entry, "id"),
                    &query,
                )
            })
            .cloned()
            .collect()
    }

    pub fn reject_reason_text(&self, entry: &Value, locale: Locale) -> String {
        if let Some(reason) = entry_string_opt(entry, "rejectReason") {
            let key = match reason.as_str() {
                "unknown-explicit-type" => Some("providers.catalog.rejectReason.unknown-explicit-type"),
                "proprietary-sdk" => Some("providers.catalog.rejectReason.proprietary-sdk"),
                "empty-base-url" => Some("providers.catalog.rejectReason.empty-base-url"),
                "placeholder-base-url" => Some("providers.catalog.rejectReason.placeholder-base-url"),
                _ => None,
            };
            if let Some(key) = key {
                return t(locale, key).to_string();
            }
        }
        t(locale, "providers.catalog.rejected").to_string()
    }

    pub fn entry_display_type(entry: &Value) -> Option<String> {
        let id = entry_string(entry, "id");
        if let Some((kind, _)) = kimiCodingProviderFor(&id) {
            return Some(kind.to_string());
        }
        entry.get("wireType").and_then(Value::as_str).map(str::to_string)
    }

    pub fn selected_catalog_models(&self) -> Vec<Value> {
        let selected_id = self
            .selected
            .as_ref()
            .and_then(|entry| entry.get("id"))
            .and_then(Value::as_str);
        flattenCatalogModels(&self.catalog_items, selected_id)
    }

    pub fn select_entry(&mut self, entry: &Value) {
        let entry_id = entry_string(entry, "id");
        let name = entry_string(entry, "name");
        let base_url = kimiCodingProviderFor(&entry_id)
            .map(|(_, url)| url.to_string())
            .or_else(|| entry_string_opt(entry, "baseUrl"))
            .unwrap_or_default();
        let models = entry
            .get("models")
            .and_then(Value::as_array)
            .map(|items| items.iter().map(catalogModelToRow).collect())
            .unwrap_or_default();
        self.import_form = ImportForm {
            id: catalogNameToProviderId(&name, &entry_id),
            name,
            api_key: String::new(),
            base_url,
            models,
        };
        self.selected = Some(entry.clone());
        self.name_edited = false;
        self.table_touched = false;
        self.import_error.clear();
        self.scroll_import_error_pending = false;
        self.show_api_key = false;
    }

    pub fn back_to_catalog_list(&mut self) {
        self.selected = None;
        self.import_error.clear();
        self.scroll_import_error_pending = false;
    }

    pub fn overwritten(&self, host: &dyn AddProviderPageHost) -> Option<AppProvider> {
        self.selected.as_ref()?;
        let id = self.import_form.id.trim();
        if id.is_empty() {
            return None;
        }
        host.providers().into_iter().find(|provider| provider.id == id)
    }

    pub fn show_import_error(&mut self, message: String) {
        self.import_error = message;
        self.scroll_import_error_pending = true;
    }

    pub fn validate_import(&self, locale: Locale) -> Option<String> {
        let form = &self.import_form;
        let id = form.id.trim();
        if form.name.trim().is_empty() {
            return Some(t(locale, "providers.error.nameRequired").to_string());
        }
        if id.is_empty() {
            return Some(t(locale, "providers.error.idRequired").to_string());
        }
        if !provider_id_valid(id) {
            return Some(t(locale, "providers.error.idInvalid").to_string());
        }
        if form.api_key.trim().is_empty() {
            return Some(t(locale, "providers.error.apiKeyRequired").to_string());
        }
        if self
            .selected
            .as_ref()
            .and_then(|entry| entry.get("needsBaseUrl"))
            .and_then(Value::as_bool)
            == Some(true)
            && form.base_url.trim().is_empty()
        {
            return Some(t(locale, "providers.error.baseUrlRequired").to_string());
        }
        if form.models.is_empty() {
            return Some(t(locale, "providers.error.modelRequired").to_string());
        }
        None
    }

    fn notify(&mut self, severity: &str, title: String) {
        self.events.push(AddProviderPageEvent::Notify {
            severity: severity.to_string(),
            title,
        });
    }

    fn form_for_provider_input(
        id: &str,
        display_name: &str,
        provider_type: &str,
        api_key: &str,
        base_url: &str,
        models: &[ModelRow],
    ) -> ProviderFormState {
        ProviderFormState {
            id: id.to_string(),
            display_name: Some(display_name.to_string()),
            provider_type: provider_type.to_string(),
            api_key: api_key.to_string(),
            api_key_env: Some(String::new()),
            custom_headers: Some(String::new()),
            env: Some(String::new()),
            base_url: base_url.to_string(),
            default_model: Some(String::new()),
            models: models.to_vec(),
        }
    }

    pub fn submit_import(
        &mut self,
        host: &mut dyn AddProviderPageHost,
        locale: Locale,
    ) -> Option<String> {
        let entry = self.selected.clone()?;
        if self.importing {
            return None;
        }
        if let Some(invalid) = self.validate_import(locale) {
            self.show_import_error(invalid);
            return None;
        }
        self.import_error.clear();
        self.importing = true;
        let result = self.submit_import_inner(host, locale, &entry);
        self.importing = false;
        result
    }

    fn submit_import_inner(
        &mut self,
        host: &mut dyn AddProviderPageHost,
        locale: Locale,
        entry: &Value,
    ) -> Option<String> {
        let entry_id = entry_string(entry, "id");
        let id = self.import_form.id.trim().to_string();
        let base_url = self.import_form.base_url.trim().to_string();
        let existing = self.overwritten(host).is_some();
        let display_name = importedProviderDisplayName(
            &self.import_form.name,
            &id,
            existing,
            self.name_edited,
        );
        if let Some((kind, _)) = kimiCodingProviderFor(&entry_id) {
            if base_url.is_empty() {
                self.show_import_error(t(locale, "providers.error.baseUrlRequired").to_string());
                return None;
            }
            let form = Self::form_for_provider_input(
                &id,
                &self.import_form.name,
                kind,
                &self.import_form.api_key,
                &base_url,
                &self.import_form.models,
            );
            let input = buildAddProviderInput(&form);
            if let Some(message) = host.add_provider(&input) {
                self.show_import_error(message);
                return None;
            }
            self.notify("success", t(locale, "providers.added").to_string());
            self.events.push(AddProviderPageEvent::Added(id.clone()));
            return Some(id);
        }
        let input = ImportCatalogProviderInput {
            catalogId: entry_id.clone(),
            apiKey: self.import_form.api_key.clone(),
            baseUrl: if base_url.is_empty() { String::new() } else { base_url.clone() },
            id: if id == entry_id { String::new() } else { id.clone() },
            displayName: display_name.unwrap_or_default(),
        };
        if let Some(message) = host.import_catalog_provider(&input) {
            self.show_import_error(message);
            return None;
        }
        if self.table_touched {
            let imported = host.providers().into_iter().find(|item| item.id == id);
            let provider_type = imported
                .as_ref()
                .map(|item| item.r#type.clone())
                .filter(|value| !value.is_empty())
                .or_else(|| entry_string_opt(entry, "wireType"))
                .unwrap_or_else(|| "openai".to_string());
            let form = Self::form_for_provider_input(
                &id,
                "",
                &provider_type,
                "",
                "",
                &self.import_form.models,
            );
            let models = buildAddProviderInput(&form)
                .get("models")
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new()));
            let patch = serde_json::json!({
                "type": provider_type,
                "models": models,
            });
            if let Some(message) = host.update_provider(&id, &patch) {
                self.show_import_error(message);
                return None;
            }
        }
        self.notify("success", t(locale, "providers.added").to_string());
        self.events.push(AddProviderPageEvent::Added(id.clone()));
        Some(id)
    }

    pub fn show_registry_error(&mut self, message: String) {
        self.registry_error = message;
        self.scroll_registry_error_pending = true;
    }

    pub fn submit_registry(
        &mut self,
        host: &mut dyn AddProviderPageHost,
        locale: Locale,
    ) -> Option<String> {
        if self.importing_registry {
            return None;
        }
        let url = self.registry_form.url.trim().to_string();
        if url.is_empty() {
            self.show_registry_error(
                t(locale, "providers.error.registryUrlRequired").to_string(),
            );
            return None;
        }
        self.registry_error.clear();
        self.importing_registry = true;
        let api_key = self.registry_form.api_key.trim().to_string();
        let api_key = if api_key.is_empty() { None } else { Some(api_key) };
        let result = host.import_custom_registry(&url, api_key.as_deref());
        self.importing_registry = false;
        match result {
            Err(message) => {
                self.show_registry_error(message);
                None
            }
            Ok(providers) => {
                let count = providers.len();
                self.notify(
                    "success",
                    translate(
                        locale,
                        "providers.catalog.registryImported",
                        &[("count", count.to_string())],
                    ),
                );
                if let Some(first) = providers.first() {
                    let id = first.id.clone();
                    self.events.push(AddProviderPageEvent::Added(id.clone()));
                    Some(id)
                } else {
                    self.events.push(AddProviderPageEvent::Cancel);
                    None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::types::AppProviderRegistryRef;
    use serde_json::json;

    #[derive(Default)]
    struct Host {
        providers: Vec<AppProvider>,
        preset_catalog: Vec<Value>,
        preset_state: String,
        catalog_result: Option<CatalogLoadResult>,
        catalog_loaded: bool,
        add_error: Option<String>,
        import_error: Option<String>,
        update_error: Option<String>,
        registry_result: Option<Result<Vec<AppProvider>, String>>,
        added: Vec<Value>,
        imported: Vec<ImportCatalogProviderInput>,
        updated: Vec<(String, Value)>,
        registry_calls: Vec<(String, Option<String>)>,
    }

    impl AddProviderPageHost for Host {
        fn providers(&self) -> Vec<AppProvider> {
            self.providers.clone()
        }
        fn preset_catalog_providers(&self) -> Vec<Value> {
            self.preset_catalog.clone()
        }
        fn preset_catalog_state(&self) -> String {
            self.preset_state.clone()
        }
        fn load_catalog_providers(&mut self) -> CatalogLoadResult {
            self.catalog_loaded = true;
            self.catalog_result
                .clone()
                .unwrap_or_else(|| CatalogLoadResult::Ok(Vec::new()))
        }
        fn add_provider(&mut self, input: &Value) -> Option<String> {
            self.added.push(input.clone());
            self.add_error.clone()
        }
        fn import_catalog_provider(&mut self, input: &ImportCatalogProviderInput) -> Option<String> {
            self.imported.push(input.clone());
            self.import_error.clone()
        }
        fn update_provider(&mut self, provider_id: &str, input: &Value) -> Option<String> {
            self.updated.push((provider_id.to_string(), input.clone()));
            self.update_error.clone()
        }
        fn import_custom_registry(
            &mut self,
            url: &str,
            api_key: Option<&str>,
        ) -> Result<Vec<AppProvider>, String> {
            self.registry_calls
                .push((url.to_string(), api_key.map(str::to_string)));
            self.registry_result.clone().unwrap_or_else(|| Ok(Vec::new()))
        }
    }

    fn catalog_entry(id: &str, name: &str) -> Value {
        json!({
            "id": id,
            "name": name,
            "baseUrl": "https://api.example.com/v1",
            "wireType": "openai",
            "models": [{"id": "m1", "maxContextSize": 128000}]
        })
    }

    fn provider(id: &str) -> AppProvider {
        AppProvider {
            id: id.to_string(),
            displayName: id.to_string(),
            r#type: "openai".into(),
            registry: AppProviderRegistryRef::default(),
            ..AppProvider::default()
        }
    }

    #[core::prelude::v1::test]
    fn filters_catalog_providers_by_name_or_id() {
        assert!(matches_catalog_filter("OpenAI", "openai", "open"));
        assert!(matches_catalog_filter("Moonshot", "kimi-code", "KIMI"));
        assert!(!matches_catalog_filter("OpenAI", "openai", "anthropic"));
        let mut state = AddProviderPageState::new();
        state.catalog_items = vec![catalog_entry("openai", "OpenAI"), catalog_entry("deepseek", "DeepSeek")];
        assert_eq!(state.filtered_catalog().len(), 2);
        state.set_search(" deep ");
        assert_eq!(state.filtered_catalog().len(), 1);
        state.set_search("open");
        assert_eq!(state.filtered_catalog()[0]["id"], "openai");
    }

    #[core::prelude::v1::test]
    fn selects_visible_presets_and_catalog_entries() {
        let mut host = Host {
            preset_state: "ready".into(),
            preset_catalog: vec![catalog_entry("deepseek", "DeepSeek")],
            ..Host::default()
        };
        let mut state = AddProviderPageState::new();
        state.sync_preset_catalog(&host);
        assert_eq!(state.visible_presets().len(), 1);
        assert_eq!(state.preset_key, "deepseek");
        assert_eq!(
            state.preset_chip_name(&PROVIDER_PRESETS[4], Locale::En),
            "DeepSeek"
        );
        host.preset_catalog.clear();
        state.sync_preset_catalog(&host);
        assert_eq!(state.source, ProviderSource::Manual);

        state.catalog_items = vec![catalog_entry("deepseek", "DeepSeek")];
        state.select_entry(&state.catalog_items[0].clone());
        assert!(state.selected.is_some());
        assert_eq!(state.import_form.id, "DeepSeek");
        assert_eq!(state.import_form.name, "DeepSeek");
        assert_eq!(state.import_form.models.len(), 1);
        assert_eq!(state.import_form.models[0].model, "m1");
        state.back_to_catalog_list();
        assert!(state.selected.is_none());
        assert_eq!(AddProviderPageState::entry_display_type(&catalog_entry("x", "X")), Some("openai".into()));
    }

    #[core::prelude::v1::test]
    fn validates_and_submits_catalog_imports_and_kimi_overrides() {
        let mut host = Host {
            registry_result: Some(Ok(Vec::new())),
            ..Host::default()
        };
        let mut state = AddProviderPageState::new();
        let entry = catalog_entry("deepseek", "DeepSeek");
        state.select_entry(&entry);
        state.import_form.api_key = "sk".into();
        assert_eq!(state.validate_import(Locale::En), None);

        state.import_form.api_key = String::new();
        assert!(state.validate_import(Locale::En).unwrap().to_lowercase().contains("api key"));
        state.import_form.api_key = "sk".into();
        state.import_form.id = "-bad".into();
        assert!(state.validate_import(Locale::En).is_some());
        state.import_form.id = "deepseek".into();
        state.import_form.models.clear();
        assert!(state.validate_import(Locale::En).is_some());
        state.import_form.models = entry["models"].as_array().unwrap().iter().map(catalogModelToRow).collect();

        host.providers = vec![provider("DeepSeek")];
        state.import_form.id = "DeepSeek".into();
        assert!(state.overwritten(&host).is_some());
        state.table_touched = true;
        assert_eq!(state.submit_import(&mut host, Locale::En).as_deref(), Some("DeepSeek"));
        assert_eq!(host.imported.len(), 1);
        assert_eq!(host.imported[0].catalogId, "deepseek");
        assert_eq!(host.imported[0].id, "DeepSeek");
        assert_eq!(host.updated.len(), 1);
        assert_eq!(host.updated[0].0, "DeepSeek");
        assert!(state.events.iter().any(|e| matches!(e, AddProviderPageEvent::Added(id) if id == "DeepSeek")));

        let mut kimi = AddProviderPageState::new();
        let kimi_entry = catalog_entry("kimi-for-coding", "Kimi For Coding");
        kimi.select_entry(&kimi_entry);
        kimi.import_form.api_key = "sk".into();
        assert_eq!(kimi.import_form.base_url, "https://api.kimi.com/coding/v1");
        assert_eq!(kimi.submit_import(&mut host, Locale::En).as_deref(), Some("Kimi For Coding"));
        assert_eq!(host.added.len(), 1);
        assert_eq!(host.added[0]["type"], "kimi");

        host.import_error = Some("boom".into());
        state.import_form.id = "other".into();
        assert_eq!(state.submit_import(&mut host, Locale::En), None);
        assert_eq!(state.import_error, "boom");
        assert!(state.scroll_import_error_pending);
    }

    #[core::prelude::v1::test]
    fn loads_catalog_and_submits_registry() {
        let mut host = Host {
            catalog_result: Some(CatalogLoadResult::Error),
            ..Host::default()
        };
        let mut state = AddProviderPageState::new();
        state.load_catalog(&mut host);
        assert_eq!(state.catalog_state, CatalogLoadState::Error);
        assert!(state.catalog_items.is_empty());

        state.registry_form.url = " ".into();
        assert_eq!(state.submit_registry(&mut host, Locale::En), None);
        assert!(state.registry_error.to_lowercase().contains("url"));

        host.registry_result = Some(Err("bad registry".into()));
        state.registry_form.url = "https://reg.example/api.json".into();
        state.registry_form.api_key = " token ".into();
        assert_eq!(state.submit_registry(&mut host, Locale::En), None);
        assert_eq!(state.registry_error, "bad registry");
        assert_eq!(host.registry_calls[0], ("https://reg.example/api.json".into(), Some("token".into())));

        host.registry_result = Some(Ok(vec![provider("p1"), provider("p2")]));
        assert_eq!(state.submit_registry(&mut host, Locale::En).as_deref(), Some("p1"));
        assert!(state.events.iter().any(|e| matches!(e, AddProviderPageEvent::Notify { severity, title } if severity == "success" && title.contains('2'))));
        host.registry_result = Some(Ok(Vec::new()));
        assert_eq!(state.submit_registry(&mut host, Locale::En), None);
        assert!(state.events.contains(&AddProviderPageEvent::Cancel));
    }
}
