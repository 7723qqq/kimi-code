//! Port of `packages/app-components/src/settings/ProviderForm.vue` (942 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use serde_json::{json, Map, Value};

use crate::prelude::*;
use crate::packages::app_client::src::composables::useConfirmDialog::{
    ConfirmOptions, ConfirmVariant,
};
use crate::packages::app_core::src::api::types::{
    AppProvider, AppProviderRegistryRef, ImportCatalogProviderInput,
};
use crate::packages::app_core::src::lib::model_display::{
    provider_display_name, provider_registry_host,
};
use crate::packages::app_core::src::lib::provider_form::{
    adaptBaseUrlForType, applyCatalogDefaults, buildAddProviderInput, buildUpdateProviderInput,
    catalogModelToRow, emptyModelRow, findCatalogModel, flattenCatalogModels,
    formatKeyValueLines, importedProviderDisplayName, isManagedOAuthProvider,
    providerIdFromName, providerModelRows, validateProviderForm, ModelRow, ProviderFormState,
    PROVIDER_TYPES,
};
use crate::packages::app_core::src::lib::provider_presets::{
    kimiCodingProviderFor, matchProviderPreset, presetCatalogEntry, presetCatalogId,
    presetDisplayName, presetProviderId, ProviderPreset, PROVIDER_PRESETS,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "packages/app-components/src/settings/ProviderForm.vue";
pub const TS_LINES: usize = 942;

pub const TS_FUNCTIONS: &[&str] = &[
    "onIdEdited",
    "onNameInput",
    "fill",
    "onTypeChange",
    "loadApiKey",
    "useOfficialBaseUrl",
    "runFetchModels",
    "showError",
    "submit",
    "requestDelete",
    "confirmDelete",
    "confirmRemoveRegistry",
    "restoreRegistry",
    "isRegistryLocked",
    "isLastOfRegistry",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn provider_form_el(title: &str, body: AnyElement, th: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(th.text_strong).child(title.to_string()))
        .child(body)
}

pub const FETCH_MODELS_CONTEXT_SIZE: &str = "256000";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderFormMode {
    Preset,
    Edit,
    Add,
}

impl ProviderFormMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preset => "preset",
            Self::Edit => "edit",
            Self::Add => "add",
        }
    }
}

impl Default for ProviderFormMode {
    fn default() -> Self {
        Self::Add
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub mode: ProviderFormMode,
    pub preset_key: Option<String>,
    pub provider: Option<AppProvider>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProviderFormEvent {
    Added(String),
    Saved(String),
    Deleting,
    Deleted(String),
    Cancel,
    Notify {
        severity: String,
        title: String,
        message: Option<String>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderModelsRequest {
    pub provider_type: String,
    pub base_url: String,
    pub api_key: String,
    pub provider_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderModelsFetchError {
    pub kind: String,
    pub status: Option<u16>,
    pub detail: Option<String>,
}

pub trait ProviderFormHost {
    fn providers(&self) -> Vec<AppProvider>;
    fn config_models(&self) -> Option<Value>;
    fn configured_default_model(&self, provider_id: &str) -> Option<String>;
    fn preset_catalog_providers(&self) -> Vec<Value>;
    fn preset_catalog_state(&self) -> String;
    fn load_preset_catalog(&mut self) -> Vec<Value>;
    fn load_catalog_providers(&mut self) -> Option<Vec<Value>>;
    fn get_provider_api_key(&mut self, provider_id: &str) -> Option<String>;
    fn fetch_provider_models(
        &mut self,
        request: &ProviderModelsRequest,
    ) -> Result<Vec<Value>, ProviderModelsFetchError>;
    fn import_catalog_provider(&mut self, input: &ImportCatalogProviderInput) -> Option<String>;
    fn add_provider(&mut self, input: &Value) -> Option<String>;
    fn update_provider(&mut self, provider_id: &str, input: &Value) -> Option<String>;
    fn delete_provider(&mut self, provider_id: &str) -> bool;
    fn delete_provider_registry(&mut self, registry_id: &str) -> bool;
    fn import_custom_registry(&mut self, url: &str) -> Result<(), String>;
}

#[derive(Default)]
pub struct DesktopProviderFormHost {
    pub list: Vec<AppProvider>,
    pub presets: Vec<Value>,
}

impl ProviderFormHost for DesktopProviderFormHost {
    fn providers(&self) -> Vec<AppProvider> { self.list.clone() }
    fn config_models(&self) -> Option<Value> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::call("getConfig", json!([])).map(|config| config["models"].clone()).map_err(|error| host::warn(&error)).ok()
    }
    fn configured_default_model(&self, provider_id: &str) -> Option<String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::call("getConfig", json!([])).map_err(|error| host::warn(&error)).ok()?.get("providers")?.get(provider_id)?.get("defaultModel")?.as_str().map(str::to_string)
    }
    fn preset_catalog_providers(&self) -> Vec<Value> { self.presets.clone() }
    fn preset_catalog_state(&self) -> String { if self.presets.is_empty() { "idle" } else { "ready" }.into() }
    fn load_preset_catalog(&mut self) -> Vec<Value> { self.load_catalog_providers().unwrap_or_else(|| self.presets.clone()) }
    fn load_catalog_providers(&mut self) -> Option<Vec<Value>> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        match host::call("listCatalogProviders", json!([])).and_then(|value| host::array(&value)) {
            Ok(items) => { self.presets = items.clone(); Some(items) }, Err(error) => { host::warn(&error); None }
        }
    }
    fn get_provider_api_key(&mut self, provider_id: &str) -> Option<String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::call("getProvider", json!([provider_id])).map_err(|error| host::warn(&error)).ok()?.get("apiKey")?.as_str().map(str::to_string)
    }
    fn fetch_provider_models(&mut self, request: &ProviderModelsRequest) -> Result<Vec<Value>, ProviderModelsFetchError> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        let response = host::call("fetchProviderModels", json!([{ "type": request.provider_type, "baseUrl": request.base_url, "apiKey": request.api_key, "providerId": request.provider_id }]))
            .map_err(|detail| ProviderModelsFetchError { kind: "request".into(), status: None, detail: Some(detail) })?;
        if response["ok"].as_bool() == Some(true) {
            host::array(&response["models"]).map_err(|detail| ProviderModelsFetchError { kind: "request".into(), status: None, detail: Some(detail) })
        } else { Err(ProviderModelsFetchError { kind: host::string(&response, "kind"), status: response["status"].as_u64().and_then(|status| u16::try_from(status).ok()), detail: response["detail"].as_str().map(str::to_string) }) }
    }
    fn import_catalog_provider(&mut self, input: &ImportCatalogProviderInput) -> Option<String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        match host::call("importCatalogProvider", json!([host::catalog_import(input)])).and_then(|value| host::provider(&value["provider"])) {
            Ok(provider) => { self.list.retain(|item| item.id != provider.id); self.list.push(provider); None }, Err(error) => Some(error)
        }
    }
    fn add_provider(&mut self, input: &Value) -> Option<String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        match host::call("addProvider", json!([input])).and_then(|value| host::provider(&value)) {
            Ok(provider) => { self.list.retain(|item| item.id != provider.id); self.list.push(provider); None }, Err(error) => Some(error)
        }
    }
    fn update_provider(&mut self, provider_id: &str, input: &Value) -> Option<String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        match host::call("updateProvider", json!([provider_id, input])).and_then(|value| host::provider(&value["provider"])) {
            Ok(provider) => { self.list.retain(|item| item.id != provider_id); self.list.push(provider); None }, Err(error) => Some(error)
        }
    }
    fn delete_provider(&mut self, provider_id: &str) -> bool {
        use crate::packages::app_components::src::composables::desktopHost as host;
        match host::call("deleteProvider", json!([provider_id])) {
            Ok(value) => { if value["deleted"].as_str() != Some(provider_id) && value["deleted"].as_bool() != Some(true) { return false; } self.list.retain(|item| item.id != provider_id); true },
            Err(error) => { host::warn(&error); false }
        }
    }
    fn delete_provider_registry(&mut self, registry_id: &str) -> bool {
        use crate::packages::app_components::src::composables::desktopHost as host;
        match host::call("deleteProviderRegistry", json!([registry_id])) {
            Ok(_) => { self.list.retain(|provider| provider.registry.id != registry_id); true }, Err(error) => { host::warn(&error); false }
        }
    }
    fn import_custom_registry(&mut self, url: &str) -> Result<(), String> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        let imported = host::providers(&host::call("importCustomRegistry", json!([{ "url": url }]))?["providers"])?;
        for provider in imported { self.list.retain(|item| item.id != provider.id); self.list.push(provider); }
        Ok(())
    }
}

pub fn is_registry_locked(managed: bool, has_registry: bool) -> bool {
    managed || has_registry
}

pub fn is_last_of_registry(has_registry: bool, registry_provider_count: usize) -> bool {
    has_registry && registry_provider_count <= 1
}

fn translate(locale: Locale, key: &str, params: &[(&str, String)]) -> String {
    let mut text = t(locale, key).to_string();
    for (name, value) in params {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

fn provider_value(provider: &AppProvider) -> Value {
    json!({
        "id": provider.id,
        "displayName": provider.displayName,
        "type": provider.r#type,
        "baseUrl": provider.baseUrl,
        "apiKeyEnv": provider.apiKeyEnv,
        "customHeaders": provider.customHeaders,
        "env": provider.env,
        "hasApiKey": provider.hasApiKey,
        "registry": {
            "id": provider.registry.id,
            "url": provider.registry.url,
            "excluded": provider.registry.excluded,
        }
    })
}

fn entry_string(entry: &Value, key: &str) -> Option<String> {
    entry
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub fn provider_form_from_value(value: &Value) -> Option<AppProvider> {
    let object = value.as_object()?;
    let id = object.get("id").and_then(Value::as_str)?.to_string();
    Some(AppProvider {
        id,
        displayName: object.get("displayName").and_then(Value::as_str).unwrap_or("").to_string(),
        r#type: object.get("type").and_then(Value::as_str).unwrap_or("openai").to_string(),
        baseUrl: object.get("baseUrl").and_then(Value::as_str).unwrap_or("").to_string(),
        defaultModel: object.get("defaultModel").and_then(Value::as_str).unwrap_or("").to_string(),
        apiKeyEnv: object.get("apiKeyEnv").and_then(Value::as_str).unwrap_or("").to_string(),
        customHeaders: object.get("customHeaders").cloned().unwrap_or(Value::Null),
        env: object.get("env").cloned().unwrap_or(Value::Null),
        hasApiKey: object.get("hasApiKey").and_then(Value::as_bool).unwrap_or(false),
        status: object.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
        models: object
            .get("models")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default(),
        registry: object
            .get("registry")
            .and_then(Value::as_object)
            .map(|registry| AppProviderRegistryRef {
                id: registry.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                url: registry.get("url").and_then(Value::as_str).unwrap_or("").to_string(),
                excluded: registry
                    .get("excluded")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default(),
            })
            .unwrap_or_default(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderFormControllerState {
    pub props: Props,
    pub form: ProviderFormState,
    pub hidden_open: bool,
    pub catalog_items: Vec<Value>,
    pub catalog_state: String,
    pub all_catalog_providers: Vec<Value>,
    pub content_touched: bool,
    pub name_edited: bool,
    pub id_edited: bool,
    pub last_entry_snapshot: Option<Value>,
    pub key_loaded: bool,
    pub loaded_api_key: String,
    pub fetching_models: bool,
    pub fetch_seq: u64,
    pub fetch_disposed: bool,
    pub error: String,
    pub submitting: bool,
    pub confirming_delete: bool,
    pub deleting: bool,
    pub restoring: bool,
    pub show_api_key: bool,
    pub scroll_error_box_pending: bool,
    pub events: Vec<ProviderFormEvent>,
}

impl ProviderFormControllerState {
    pub fn new(props: Props) -> Self {
        let form = ProviderFormState {
            id: String::new(),
            display_name: None,
            provider_type: "openai".to_string(),
            api_key: String::new(),
            api_key_env: None,
            custom_headers: None,
            env: None,
            base_url: String::new(),
            default_model: None,
            models: vec![emptyModelRow()],
        };
        Self {
            props,
            form,
            hidden_open: false,
            catalog_items: Vec::new(),
            catalog_state: "idle".to_string(),
            all_catalog_providers: Vec::new(),
            content_touched: false,
            name_edited: false,
            id_edited: false,
            last_entry_snapshot: None,
            key_loaded: false,
            loaded_api_key: String::new(),
            fetching_models: false,
            fetch_seq: 0,
            fetch_disposed: false,
            error: String::new(),
            submitting: false,
            confirming_delete: false,
            deleting: false,
            restoring: false,
            show_api_key: false,
            scroll_error_box_pending: false,
            events: Vec::new(),
        }
    }

    fn preset(&self, host: &dyn ProviderFormHost) -> Option<&'static ProviderPreset> {
        match self.props.mode {
            ProviderFormMode::Preset => {
                let key = self.props.preset_key.as_deref()?;
                PROVIDER_PRESETS.iter().find(|preset| preset.key == key)
            }
            ProviderFormMode::Edit => {
                let provider = self.props.provider.as_ref()?;
                matchProviderPreset(&provider.id, Some(&host.preset_catalog_providers()))
            }
            ProviderFormMode::Add => None,
        }
    }

    fn catalog_entry<'a>(&self, host: &dyn ProviderFormHost, catalog: &'a [Value]) -> Option<&'a Value> {
        let preset = self.preset(host)?;
        presetCatalogEntry(preset, catalog)
    }

    fn preset_name(&self, host: &dyn ProviderFormHost, catalog: &[Value], locale: Locale) -> String {
        let Some(preset) = self.preset(host) else {
            return String::new();
        };
        let entry_name = self.catalog_entry(host, catalog).and_then(|entry| entry_string(entry, "name"));
        presetDisplayName(preset, entry_name.as_deref(), t(locale, preset.name_key))
    }

    fn managed(&self, host: &dyn ProviderFormHost) -> bool {
        self.props
            .provider
            .as_ref()
            .is_some_and(|provider| isManagedOAuthProvider(&provider_value(provider)))
            || (self.props.mode == ProviderFormMode::Edit && self.props.provider.is_none() && false && host.providers().is_empty())
    }

    fn registry(&self) -> Option<&AppProviderRegistryRef> {
        if self.props.mode != ProviderFormMode::Edit {
            return None;
        }
        let registry = &self.props.provider.as_ref()?.registry;
        (!registry.id.is_empty() || !registry.url.is_empty()).then_some(registry)
    }

    fn registry_locked(&self, host: &dyn ProviderFormHost) -> bool {
        is_registry_locked(self.managed(host), self.registry().is_some())
    }

    fn registry_host(&self) -> String {
        self.registry()
            .map(|registry| provider_registry_host(&registry.url))
            .unwrap_or_default()
    }

    fn registry_providers(&self, host: &dyn ProviderFormHost) -> Vec<AppProvider> {
        let Some(registry) = self.registry() else {
            return Vec::new();
        };
        host.providers()
            .into_iter()
            .filter(|provider| !registry.id.is_empty() && provider.registry.id == registry.id)
            .collect()
    }

    fn is_last_of_registry(&self, host: &dyn ProviderFormHost) -> bool {
        self.registry().is_some() && self.registry_providers(host).len() <= 1
    }

    fn registry_model_count(&self, host: &dyn ProviderFormHost) -> usize {
        let models = host.config_models();
        self.registry_providers(host)
            .iter()
            .map(|provider| providerModelRows(&provider.id, models.as_ref()).len())
            .sum()
    }

    pub fn catalog_models(&self, host: &dyn ProviderFormHost) -> Vec<Value> {
        let entries = host.preset_catalog_providers();
        let entry_id = self
            .catalog_entry(host, &entries)
            .and_then(|entry| entry_string(entry, "id"));
        flattenCatalogModels(
            &self.all_catalog_providers,
            entry_id.as_deref().or_else(|| {
                let id = self.form.id.trim();
                (!id.is_empty()).then_some(id)
            }),
        )
    }

    pub fn type_options(&self, locale: Locale) -> Vec<(String, String)> {
        PROVIDER_TYPES
            .iter()
            .map(|provider_type| {
                (
                    (*provider_type).to_string(),
                    t(locale, &format!("providers.types.{provider_type}")).to_string(),
                )
            })
            .collect()
    }

    pub fn existing_provider(&self, host: &dyn ProviderFormHost) -> Option<AppProvider> {
        let id = self.form.id.trim();
        host.providers().into_iter().find(|provider| provider.id == id)
    }

    pub fn on_id_edited(&mut self) {
        self.id_edited = true;
        self.content_touched = true;
    }

    pub fn on_name_input(&mut self, host: &dyn ProviderFormHost) {
        self.name_edited = true;
        if self.props.mode == ProviderFormMode::Add && !self.id_edited {
            let taken: HashSet<String> = host.providers().into_iter().map(|provider| provider.id).collect();
            self.form.id = providerIdFromName(self.form.display_name.as_deref().unwrap_or(""), &taken);
        }
    }

    pub fn fill(&mut self, host: &dyn ProviderFormHost, locale: Locale) {
        self.catalog_items = host.preset_catalog_providers();
        let catalog = self.catalog_items.clone();
        match self.props.mode {
            ProviderFormMode::Preset => {
                let Some(preset) = self.preset(host) else {
                    return;
                };
                let override_entry = kimiCodingProviderFor(preset.catalog_id);
                let entry = self.catalog_entry(host, &catalog).cloned();
                let entry_name = entry.as_ref().and_then(|entry| entry_string(entry, "name"));
                self.form.id = presetProviderId(preset, entry_name.as_deref());
                self.form.display_name = Some(self.preset_name(host, &catalog, locale));
                self.form.provider_type = override_entry
                    .map(|(kind, _)| kind.to_string())
                    .or_else(|| entry.as_ref().and_then(|entry| entry_string(entry, "wireType")))
                    .unwrap_or_else(|| "openai".to_string());
                self.form.base_url = override_entry
                    .map(|(_, url)| url.to_string())
                    .or_else(|| entry.as_ref().and_then(|entry| entry_string(entry, "baseUrl")))
                    .unwrap_or_default();
                self.form.api_key.clear();
                self.form.api_key_env = Some(String::new());
                self.form.custom_headers = Some(String::new());
                self.form.env = Some(String::new());
                self.form.default_model = Some(String::new());
                let rows: Vec<ModelRow> = entry
                    .as_ref()
                    .and_then(|entry| entry.get("models"))
                    .and_then(Value::as_array)
                    .filter(|items| !items.is_empty())
                    .map(|items| items.iter().map(catalogModelToRow).collect())
                    .unwrap_or_else(|| vec![emptyModelRow()]);
                self.form.models = rows;
                self.last_entry_snapshot = entry;
            }
            ProviderFormMode::Edit => {
                let Some(provider) = self.props.provider.as_ref() else {
                    return;
                };
                self.form.id = provider.id.clone();
                self.form.display_name = Some(if provider.displayName.is_empty() {
                    provider.id.clone()
                } else {
                    provider.displayName.clone()
                });
                self.form.provider_type = provider.r#type.clone();
                self.form.api_key.clear();
                self.form.api_key_env = Some(provider.apiKeyEnv.clone());
                self.form.custom_headers = Some(formatKeyValueLines(provider.customHeaders.as_object()));
                self.form.env = Some(formatKeyValueLines(provider.env.as_object()));
                self.form.base_url = provider.baseUrl.clone();
                let configured = host.configured_default_model(&provider.id).unwrap_or_default();
                let prefix = format!("{}/", provider.id);
                self.form.default_model = Some(configured.strip_prefix(&prefix).unwrap_or(&configured).to_string());
                let rows = providerModelRows(&provider.id, host.config_models().as_ref());
                self.form.models = if rows.is_empty() { vec![emptyModelRow()] } else { rows };
                self.last_entry_snapshot = None;
            }
            ProviderFormMode::Add => {
                self.form = ProviderFormState {
                    id: String::new(),
                    display_name: Some(String::new()),
                    provider_type: "openai".to_string(),
                    api_key: String::new(),
                    api_key_env: Some(String::new()),
                    custom_headers: Some(String::new()),
                    env: Some(String::new()),
                    base_url: String::new(),
                    default_model: Some(String::new()),
                    models: vec![emptyModelRow()],
                };
                self.last_entry_snapshot = None;
            }
        }
        self.content_touched = false;
        self.name_edited = false;
        self.id_edited = false;
    }

    pub fn watch_preset_key(&mut self, host: &dyn ProviderFormHost, locale: Locale) -> bool {
        if self.props.mode == ProviderFormMode::Preset {
            self.fill(host, locale);
            return true;
        }
        false
    }

    pub fn watch_catalog_entry(&mut self, host: &dyn ProviderFormHost, locale: Locale) -> bool {
        let catalog = host.preset_catalog_providers();
        let entry = self.catalog_entry(host, &catalog).cloned();
        let Some(entry) = entry else {
            return false;
        };
        if self.last_entry_snapshot.as_ref() == Some(&entry)
            || self.props.mode != ProviderFormMode::Preset
            || self.content_touched
        {
            self.last_entry_snapshot = Some(entry);
            return false;
        }
        let Some(preset) = self.preset(host) else {
            return false;
        };
        let override_entry = kimiCodingProviderFor(preset.catalog_id);
        let entry_name = entry_string(&entry, "name");
        if self.form.id == preset.catalog_id && !self.id_edited {
            self.form.id = presetProviderId(preset, entry_name.as_deref());
        }
        if !self.name_edited {
            self.form.display_name = Some(self.preset_name(host, &catalog, locale));
        }
        self.form.provider_type = override_entry
            .map(|(kind, _)| kind.to_string())
            .or_else(|| entry_string(&entry, "wireType"))
            .unwrap_or_else(|| "openai".to_string());
        self.form.base_url = override_entry
            .map(|(_, url)| url.to_string())
            .or_else(|| entry_string(&entry, "baseUrl"))
            .unwrap_or_default();
        let models: Vec<ModelRow> = entry
            .get("models")
            .and_then(Value::as_array)
            .filter(|items| !items.is_empty())
            .map(|items| items.iter().map(catalogModelToRow).collect())
            .unwrap_or_else(|| vec![emptyModelRow()]);
        self.form.models = models;
        self.last_entry_snapshot = Some(entry);
        true
    }

    pub fn on_type_change(&mut self, provider_type: &str) {
        self.form.provider_type = provider_type.to_string();
        self.content_touched = true;
        let base_url = self.form.base_url.trim().to_string();
        if !base_url.is_empty() {
            self.form.base_url = adaptBaseUrlForType(&base_url, provider_type);
        }
    }

    pub fn load_api_key(&mut self, host: &mut dyn ProviderFormHost) -> bool {
        let Some(provider) = self.props.provider.clone() else {
            return false;
        };
        if self.props.mode != ProviderFormMode::Edit
            || self.managed(host)
            || !provider.hasApiKey
        {
            return false;
        }
        if let Some(detail) = host.get_provider_api_key(&provider.id) {
            if !detail.is_empty() {
                self.form.api_key = detail.clone();
                self.loaded_api_key = detail;
                self.key_loaded = true;
                return true;
            }
        }
        false
    }

    pub fn sync_registry_provider_fields(&mut self, host: &dyn ProviderFormHost) -> bool {
        let Some(registry) = self.registry() else {
            return false;
        };
        let _ = registry;
        let Some(provider) = self.props.provider.as_ref() else {
            return false;
        };
        self.form.provider_type = provider.r#type.clone();
        self.form.base_url = provider.baseUrl.clone();
        let rows = providerModelRows(&provider.id, host.config_models().as_ref());
        self.form.models = if rows.is_empty() { vec![emptyModelRow()] } else { rows };
        true
    }

    pub fn load_catalog(&mut self, host: &mut dyn ProviderFormHost, locale: Locale) {
        self.catalog_items = host.load_preset_catalog();
        self.watch_catalog_entry(host, locale);
    }

    pub fn load_all_catalog_providers(&mut self, host: &mut dyn ProviderFormHost) {
        if let Some(items) = host.load_catalog_providers() {
            self.all_catalog_providers = items;
        }
    }

    pub fn on_mounted(&mut self, host: &mut dyn ProviderFormHost, locale: Locale) {
        self.fill(host, locale);
        let needs_catalog = self.props.mode == ProviderFormMode::Preset && host.preset_catalog_state() == "idle";
        if needs_catalog {
            self.catalog_items = host.load_preset_catalog();
            self.watch_catalog_entry(host, locale);
        }
        if !self.managed(host) {
            if let Some(items) = host.load_catalog_providers() {
                self.all_catalog_providers = items;
            }
        }
        self.load_api_key(host);
    }

    pub fn can_fetch_models(&self, host: &dyn ProviderFormHost) -> bool {
        !self.registry_locked(host)
            && self.form.provider_type != "vertexai"
            && !self.form.base_url.trim().is_empty()
            && !self.fetching_models
    }

    pub fn is_model_list_empty(&self) -> bool {
        self.form.models.len() == 1 && self.form.models[0].model.trim().is_empty()
    }

    pub fn official_base_url(&self) -> String {
        crate::packages::app_core::src::lib::providerModelsFetch::default_models_base_url(
            &self.form.provider_type,
        )
        .unwrap_or("")
        .to_string()
    }

    pub fn use_official_base_url(&mut self) -> bool {
        let official = self.official_base_url();
        if official.is_empty() {
            return false;
        }
        self.form.base_url = official;
        self.content_touched = true;
        true
    }

    pub fn on_fetch_inputs_changed(&mut self) {
        self.fetch_seq += 1;
        self.fetching_models = false;
    }

    pub fn on_unmounted(&mut self) {
        self.fetch_disposed = true;
        self.fetch_seq += 1;
        self.fetching_models = false;
    }

    fn notify(&mut self, severity: &str, title: String, message: Option<String>) {
        self.events.push(ProviderFormEvent::Notify {
            severity: severity.to_string(),
            title,
            message,
        });
    }

    fn show_error(&mut self, message: String) {
        self.error = message;
        self.scroll_error_box_pending = true;
    }

    pub fn run_fetch_models(&mut self, host: &mut dyn ProviderFormHost, locale: Locale) -> bool {
        if !self.can_fetch_models(host) {
            return false;
        }
        if self.props.mode == ProviderFormMode::Edit
            && self.form.api_key.trim().is_empty()
            && !self.key_loaded
        {
            self.load_api_key(host);
            if self.fetch_disposed {
                return false;
            }
        }
        let seq = {
            self.fetch_seq += 1;
            self.fetch_seq
        };
        self.fetching_models = true;
        let provider_id = if self.props.mode == ProviderFormMode::Edit {
            self.props.provider.as_ref().map(|provider| provider.id.clone())
        } else {
            None
        };
        let request = ProviderModelsRequest {
            provider_type: self.form.provider_type.clone(),
            base_url: self.form.base_url.clone(),
            api_key: self.form.api_key.clone(),
            provider_id,
        };
        let result = host.fetch_provider_models(&request);
        if seq != self.fetch_seq {
            return false;
        }
        match result {
            Err(error) => {
                let title = if error.kind == "http" {
                    match error.status {
                        Some(status) => translate(
                            locale,
                            "providers.fetchModels.error.http",
                            &[("status", status.to_string())],
                        ),
                        None => t(locale, "providers.fetchModels.error.request").to_string(),
                    }
                } else {
                    translate(
                        locale,
                        &format!("providers.fetchModels.error.{}", error.kind),
                        &[],
                    )
                };
                let message = error.detail.filter(|detail| !detail.is_empty());
                self.notify("error", title, message);
                self.fetching_models = false;
                false
            }
            Ok(models) => {
                if models.is_empty() {
                    self.notify("info", t(locale, "providers.fetchModels.empty").to_string(), None);
                    self.fetching_models = false;
                    return false;
                }
                let existing: HashSet<String> = self
                    .form
                    .models
                    .iter()
                    .map(|row| row.model.trim().to_string())
                    .filter(|id| !id.is_empty())
                    .collect();
                let adding: Vec<Value> = models
                    .into_iter()
                    .filter(|model| {
                        let id = model.get("id").and_then(Value::as_str).unwrap_or("");
                        !existing.contains(id)
                    })
                    .collect();
                if adding.is_empty() {
                    self.notify("info", t(locale, "providers.fetchModels.noNew").to_string(), None);
                    self.fetching_models = false;
                    return false;
                }
                let catalog_models = self.catalog_models(host);
                let kept: Vec<ModelRow> = self
                    .form
                    .models
                    .iter()
                    .filter(|row| {
                        !row.model.trim().is_empty()
                            || !row.max_context_size.trim().is_empty()
                            || !row.display_name.trim().is_empty()
                    })
                    .cloned()
                    .collect();
                let mut next = kept;
                for model in &adding {
                    let id = model.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                    let row = ModelRow { model: id.clone(), ..emptyModelRow() };
                    let filled = match findCatalogModel(&catalog_models, &id) {
                        Some(found) => applyCatalogDefaults(&row, &found, true),
                        None => row,
                    };
                    next.push(if filled.max_context_size.is_empty() {
                        ModelRow { max_context_size: FETCH_MODELS_CONTEXT_SIZE.to_string(), ..filled }
                    } else {
                        filled
                    });
                }
                let count = adding.len();
                self.form.models = next;
                self.content_touched = true;
                self.notify(
                    "success",
                    translate(
                        locale,
                        "providers.fetchModels.done",
                        &[("count", count.to_string())],
                    ),
                    None,
                );
                self.fetching_models = false;
                true
            }
        }
    }

    pub fn api_key_placeholder(&self, host: &dyn ProviderFormHost, locale: Locale) -> String {
        if self.managed(host) {
            return t(locale, "providers.apiKeyManaged").to_string();
        }
        if self.props.mode == ProviderFormMode::Edit
            && self.props.provider.as_ref().is_some_and(|provider| provider.hasApiKey)
        {
            return t(locale, "providers.apiKeySet").to_string();
        }
        "sk-…".to_string()
    }

    pub fn submit(&mut self, host: &mut dyn ProviderFormHost, locale: Locale) -> Option<String> {
        if self.submitting {
            return None;
        }
        let invalid = validateProviderForm(
            &self.form,
            self.props.mode != ProviderFormMode::Edit,
            true,
            self.props.mode == ProviderFormMode::Edit,
        );
        if let Some(invalid) = invalid {
            self.show_error(translate(locale, &format!("providers.error.{invalid}"), &[]));
            return None;
        }
        self.error.clear();
        self.submitting = true;
        let result = self.submit_inner(host, locale);
        self.submitting = false;
        result
    }

    fn submit_inner(&mut self, host: &mut dyn ProviderFormHost, locale: Locale) -> Option<String> {
        match self.props.mode {
            ProviderFormMode::Preset => {
                let preset = self.preset(host)?.clone();
                let catalog = host.preset_catalog_providers();
                let id = self.form.id.trim().to_string();
                if !self.content_touched && kimiCodingProviderFor(preset.catalog_id).is_none() {
                    let existing = self.existing_provider(host).is_some();
                    let display_name = importedProviderDisplayName(
                        self.form.display_name.as_deref().unwrap_or(""),
                        &id,
                        existing,
                        self.name_edited,
                    );
                    let input = ImportCatalogProviderInput {
                        catalogId: presetCatalogId(&preset, &catalog),
                        apiKey: self.form.api_key.clone(),
                        baseUrl: String::new(),
                        id: if id == preset.catalog_id { String::new() } else { id.clone() },
                        displayName: display_name.unwrap_or_default(),
                    };
                    if let Some(message) = host.import_catalog_provider(&input) {
                        self.show_error(message);
                        return None;
                    }
                } else {
                    let input = buildAddProviderInput(&self.form);
                    if let Some(message) = host.add_provider(&input) {
                        self.show_error(message);
                        return None;
                    }
                }
                self.notify("success", t(locale, "providers.added").to_string(), None);
                self.events.push(ProviderFormEvent::Added(id.clone()));
                Some(id)
            }
            ProviderFormMode::Add => {
                let input = buildAddProviderInput(&self.form);
                if let Some(message) = host.add_provider(&input) {
                    self.show_error(message);
                    return None;
                }
                self.notify("success", t(locale, "providers.added").to_string(), None);
                let id = self.form.id.trim().to_string();
                self.events.push(ProviderFormEvent::Added(id.clone()));
                Some(id)
            }
            ProviderFormMode::Edit => {
                let provider = self.props.provider.clone()?;
                let configured_default = host.configured_default_model(&provider.id);
                let existing = provider_value(&provider);
                let input = buildUpdateProviderInput(
                    &self.form,
                    Some(&existing),
                    self.key_loaded,
                    configured_default.as_deref(),
                );
                if let Some(message) = host.update_provider(&provider.id, &input) {
                    self.show_error(message);
                    return None;
                }
                let key_changed = self.registry().is_some()
                    && self.form.api_key.trim() != self.loaded_api_key.trim();
                let title = if key_changed {
                    translate(
                        locale,
                        "providers.registry.keySaved",
                        &[("count", self.registry_providers(host).len().to_string())],
                    )
                } else {
                    t(locale, "providers.saved").to_string()
                };
                self.notify("success", title, None);
                let id = self.form.id.trim().to_string();
                self.events.push(ProviderFormEvent::Saved(id.clone()));
                Some(id)
            }
        }
    }

    pub fn request_delete(
        &mut self,
        host: &mut dyn ProviderFormHost,
        locale: Locale,
        confirm: &mut dyn FnMut(&ConfirmOptions) -> bool,
    ) -> bool {
        let Some(provider) = self.props.provider.clone() else {
            return false;
        };
        if self.deleting {
            return false;
        }
        if self.registry().is_none() {
            self.confirming_delete = true;
            return false;
        }
        let id = provider_display_name(
            &provider.id,
            &|key| t(locale, key).to_string(),
            Some(&[provider.clone()]),
        );
        let message = if self.is_last_of_registry(host) {
            translate(locale, "providers.registry.deleteLastConfirm", &[("id", id)])
        } else {
            translate(locale, "providers.registry.deleteConfirm", &[("id", id)])
        };
        let options = ConfirmOptions {
            title: t(locale, "providers.deleteProvider").to_string(),
            message: Some(message),
            confirm_label: Some(t(locale, "providers.deleteConfirmYes").to_string()),
            variant: Some(ConfirmVariant::Danger),
            ..ConfirmOptions::default()
        };
        if confirm(&options) {
            self.confirm_delete(host, locale)
        } else {
            false
        }
    }

    pub fn confirm_delete(&mut self, host: &mut dyn ProviderFormHost, locale: Locale) -> bool {
        let _ = locale;
        let Some(provider) = self.props.provider.clone() else {
            return false;
        };
        if self.deleting {
            return false;
        }
        self.deleting = true;
        self.events.push(ProviderFormEvent::Deleting);
        let success = host.delete_provider(&provider.id);
        if !success {
            self.confirming_delete = false;
            self.deleting = false;
            return false;
        }
        let deleted_id = provider.id;
        self.events.push(ProviderFormEvent::Deleted(deleted_id));
        self.deleting = false;
        true
    }

    pub fn confirm_remove_registry(
        &mut self,
        host: &mut dyn ProviderFormHost,
        locale: Locale,
        confirm: &mut dyn FnMut(&ConfirmOptions) -> bool,
    ) -> bool {
        let Some(provider) = self.props.provider.clone() else {
            return false;
        };
        let Some(registry) = self.registry().cloned() else {
            return false;
        };
        if self.deleting {
            return false;
        }
        let providers_count = self.registry_providers(host).len();
        let models_count = self.registry_model_count(host);
        let message = translate(
            locale,
            "providers.registry.removeConfirm",
            &[
                ("count", providers_count.to_string()),
                ("models", models_count.to_string()),
            ],
        );
        let options = ConfirmOptions {
            title: t(locale, "providers.registry.remove").to_string(),
            message: Some(message),
            confirm_label: Some(t(locale, "providers.registry.removeConfirmYes").to_string()),
            variant: Some(ConfirmVariant::Danger),
            ..ConfirmOptions::default()
        };
        if !confirm(&options) {
            return false;
        }
        self.deleting = true;
        self.events.push(ProviderFormEvent::Deleting);
        if !host.delete_provider_registry(&registry.id) {
            self.deleting = false;
            return false;
        }
        let host_name = self.registry_host();
        self.notify(
            "success",
            translate(locale, "providers.registry.removed", &[("host", host_name)]),
            None,
        );
        self.events.push(ProviderFormEvent::Deleted(provider.id));
        self.deleting = false;
        true
    }

    pub fn restore_registry(&mut self, host: &mut dyn ProviderFormHost, locale: Locale) -> bool {
        let Some(registry) = self.registry().cloned() else {
            return false;
        };
        if self.restoring {
            return false;
        }
        self.restoring = true;
        let result = host.import_custom_registry(&registry.url);
        match result {
            Err(message) => {
                self.show_error(message);
                self.restoring = false;
                false
            }
            Ok(()) => {
                self.notify(
                    "success",
                    translate(
                        locale,
                        "providers.registry.restored",
                        &[("count", registry.excluded.len().to_string())],
                    ),
                    None,
                );
                self.restoring = false;
                true
            }
        }
    }

    pub fn persisted_model_count(&self, host: &dyn ProviderFormHost) -> usize {
        let Some(provider) = self.props.provider.as_ref() else {
            return 0;
        };
        providerModelRows(&provider.id, host.config_models().as_ref()).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    struct Host {
        providers: Vec<AppProvider>,
        config_models: Option<Value>,
        configured_defaults: std::collections::HashMap<String, String>,
        preset_catalog: Vec<Value>,
        catalog_state: String,
        loaded_preset_catalog: bool,
        loaded_catalog_providers: Option<Vec<Value>>,
        api_keys: std::collections::HashMap<String, String>,
        fetch_result: Result<Vec<Value>, ProviderModelsFetchError>,
        imported_catalog: Vec<ImportCatalogProviderInput>,
        added: Vec<Value>,
        updated: Vec<(String, Value)>,
        delete_result: bool,
        delete_registry_result: bool,
        import_registry_result: Result<(), String>,
        fetch_requests: Vec<ProviderModelsRequest>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                providers: Vec::new(),
                config_models: None,
                configured_defaults: std::collections::HashMap::new(),
                preset_catalog: Vec::new(),
                catalog_state: "idle".to_string(),
                loaded_preset_catalog: false,
                loaded_catalog_providers: None,
                api_keys: std::collections::HashMap::new(),
                fetch_result: Ok(Vec::new()),
                imported_catalog: Vec::new(),
                added: Vec::new(),
                updated: Vec::new(),
                delete_result: true,
                delete_registry_result: true,
                import_registry_result: Ok(()),
                fetch_requests: Vec::new(),
            }
        }
    }

    impl ProviderFormHost for Host {
        fn providers(&self) -> Vec<AppProvider> {
            self.providers.clone()
        }
        fn config_models(&self) -> Option<Value> {
            self.config_models.clone()
        }
        fn configured_default_model(&self, provider_id: &str) -> Option<String> {
            self.configured_defaults.get(provider_id).cloned()
        }
        fn preset_catalog_providers(&self) -> Vec<Value> {
            self.preset_catalog.clone()
        }
        fn preset_catalog_state(&self) -> String {
            self.catalog_state.clone()
        }
        fn load_preset_catalog(&mut self) -> Vec<Value> {
            self.loaded_preset_catalog = true;
            self.preset_catalog.clone()
        }
        fn load_catalog_providers(&mut self) -> Option<Vec<Value>> {
            self.loaded_catalog_providers.clone()
        }
        fn get_provider_api_key(&mut self, provider_id: &str) -> Option<String> {
            self.api_keys.get(provider_id).cloned()
        }
        fn fetch_provider_models(
            &mut self,
            request: &ProviderModelsRequest,
        ) -> Result<Vec<Value>, ProviderModelsFetchError> {
            self.fetch_requests.push(request.clone());
            self.fetch_result.clone()
        }
        fn import_catalog_provider(&mut self, input: &ImportCatalogProviderInput) -> Option<String> {
            self.imported_catalog.push(input.clone());
            None
        }
        fn add_provider(&mut self, input: &Value) -> Option<String> {
            self.added.push(input.clone());
            None
        }
        fn update_provider(&mut self, provider_id: &str, input: &Value) -> Option<String> {
            self.updated.push((provider_id.to_string(), input.clone()));
            None
        }
        fn delete_provider(&mut self, _provider_id: &str) -> bool {
            self.delete_result
        }
        fn delete_provider_registry(&mut self, _registry_id: &str) -> bool {
            self.delete_registry_result
        }
        fn import_custom_registry(&mut self, _url: &str) -> Result<(), String> {
            self.import_registry_result.clone()
        }
    }

    fn provider(id: &str, display: &str, provider_type: &str) -> AppProvider {
        AppProvider {
            id: id.to_string(),
            displayName: display.to_string(),
            r#type: provider_type.to_string(),
            baseUrl: "https://api.example.com/v1".into(),
            apiKeyEnv: "API_KEY".into(),
            customHeaders: json!({"X-Test": "1"}),
            env: json!({"REGION": "us"}),
            hasApiKey: true,
            registry: AppProviderRegistryRef {
                id: "reg".into(),
                url: "https://registry.example.com/api.json".into(),
                excluded: vec!["x".into()],
            },
            ..AppProvider::default()
        }
    }

    fn base_host() -> Host {
        Host {
            catalog_state: "idle".into(),
            delete_result: true,
            delete_registry_result: true,
            import_registry_result: Ok(()),
            fetch_result: Ok(vec![]),
            ..Host::default()
        }
        .with_loaded_catalog(Some(vec![]))
    }

    impl Host {
        fn with_loaded_catalog(mut self, value: Option<Vec<Value>>) -> Self {
            self.loaded_catalog_providers = value;
            self
        }
    }

    #[core::prelude::v1::test]
    fn registry_helpers_match_contract() {
        assert!(is_registry_locked(true, false));
        assert!(is_registry_locked(false, true));
        assert!(!is_registry_locked(false, false));
        assert!(is_last_of_registry(true, 1));
        assert!(!is_last_of_registry(true, 2));
        assert!(!is_last_of_registry(false, 1));
    }

    #[core::prelude::v1::test]
    fn fills_add_edit_and_preset_forms() {
        let mut state = ProviderFormControllerState::new(Props {
            mode: ProviderFormMode::Add,
            preset_key: None,
            provider: None,
        });
        let mut host = base_host();
        state.fill(&host, Locale::En);
        assert_eq!(state.form.provider_type, "openai");
        assert_eq!(state.form.models.len(), 1);
        state.form.display_name = Some("My OpenAI".into());
        host.providers = vec![provider("My OpenAI", "My OpenAI", "openai")];
        state.on_name_input(&host);
        assert_eq!(state.form.id, "My OpenAI-2");
        state.on_id_edited();
        assert!(state.id_edited && state.content_touched);

        let mut edit = ProviderFormControllerState::new(Props {
            mode: ProviderFormMode::Edit,
            preset_key: None,
            provider: Some(provider("openai2", "OpenAI Two", "openai")),
        });
        host.config_models = Some(json!({
            "openai2/gpt": {
                "provider": "openai2",
                "model": "gpt",
                "maxContextSize": 100,
                "displayName": "GPT"
            }
        }));
        host.configured_defaults.insert("openai2".into(), "openai2/gpt".into());
        edit.fill(&host, Locale::En);
        assert_eq!(edit.form.id, "openai2");
        assert_eq!(edit.form.display_name.as_deref(), Some("OpenAI Two"));
        assert_eq!(edit.form.default_model.as_deref(), Some("gpt"));
        assert_eq!(edit.form.custom_headers.as_deref(), Some("X-Test=1"));
        assert_eq!(edit.form.env.as_deref(), Some("REGION=us"));
        assert_eq!(edit.form.models.len(), 1);
        assert_eq!(edit.form.models[0].model, "gpt");
        assert!(edit.registry().is_some());
        assert!(edit.registry_locked(&host));
        assert!(!edit.can_fetch_models(&host));
        assert_eq!(edit.registry_host(), "registry.example.com");
        assert_eq!(edit.registry_providers(&host).len(), 1);
        assert!(edit.is_last_of_registry(&host));
        host.providers = vec![provider("openai2", "OpenAI Two", "openai")];
        assert_eq!(edit.registry_providers(&host).len(), 1);
        assert_eq!(edit.persisted_model_count(&host), 1);
        assert_eq!(edit.registry_model_count(&host), 1);

        let mut host = base_host();
        host.preset_catalog = vec![json!({
            "id": "deepseek",
            "name": "DeepSeek",
            "wireType": "openai",
            "baseUrl": "https://api.deepseek.com/v1",
            "models": [{ "id": "deepseek-chat", "name": "DeepSeek Chat", "maxContextSize": 128000 }]
        })];
        let mut preset = ProviderFormControllerState::new(Props {
            mode: ProviderFormMode::Preset,
            preset_key: Some("deepseek".into()),
            provider: None,
        });
        preset.fill(&host, Locale::En);
        assert_eq!(preset.form.id, "DeepSeek");
        assert_eq!(preset.form.display_name.as_deref(), Some("DeepSeek"));
        assert_eq!(preset.form.provider_type, "openai");
        assert_eq!(preset.form.base_url, "https://api.deepseek.com/v1");
        assert_eq!(preset.form.models[0].model, "deepseek-chat");
    }

    #[core::prelude::v1::test]
    fn type_changes_base_url_updates_and_fetch_models_flow() {
        let mut state = ProviderFormControllerState::new(Props {
            mode: ProviderFormMode::Add,
            preset_key: None,
            provider: None,
        });
        let mut host = base_host();
        state.fill(&host, Locale::En);
        state.use_official_base_url();
        assert_eq!(state.form.base_url, "https://api.openai.com/v1");
        assert!(state.content_touched);
        state.on_type_change("anthropic");
        assert_eq!(state.form.provider_type, "anthropic");
        assert!(state.can_fetch_models(&host));
        state.on_fetch_inputs_changed();
        assert_eq!(state.fetch_seq, 1);

        host.fetch_result = Err(ProviderModelsFetchError {
            kind: "http".into(),
            status: Some(401),
            detail: Some("bad key".into()),
        });
        assert!(!state.run_fetch_models(&mut host, Locale::En));
        assert!(matches!(
            state.events.last(),
            Some(ProviderFormEvent::Notify { severity, title, message })
                if severity == "error" && title.contains("401") && message.as_deref() == Some("bad key")
        ));
        assert!(!state.fetching_models);

        host.fetch_result = Ok(vec![json!({"id": "m1"}), json!({"id": "m2"})]);
        state.all_catalog_providers = Vec::new();
        state.form.models = vec![ModelRow { model: "m1".into(), ..emptyModelRow() }];
        assert!(state.run_fetch_models(&mut host, Locale::En));
        assert_eq!(state.form.models.len(), 2);
        assert_eq!(state.form.models[1].model, "m2");
        assert_eq!(state.form.models[1].max_context_size, "256000");
        assert!(state.emitted_notify_success(Locale::En));
        host.fetch_result = Ok(vec![json!({"id": "m1"})]);
        assert!(!state.run_fetch_models(&mut host, Locale::En));
        host.fetch_result = Ok(vec![]);
        assert!(!state.run_fetch_models(&mut host, Locale::En));
        state.on_unmounted();
        assert!(state.fetch_disposed && !state.fetching_models);
        state.form.provider_type = "vertexai".into();
        assert!(!state.can_fetch_models(&host));
    }

    impl ProviderFormControllerState {
        fn emitted_notify_success(&self, locale: Locale) -> bool {
            let _ = locale;
            self.events.iter().any(|event| {
                matches!(event, ProviderFormEvent::Notify { severity, title, .. }
                    if severity == "success" && title.contains("1"))
            })
        }
    }

    #[core::prelude::v1::test]
    fn submit_add_and_edit_validate_and_update() {
        let mut state = ProviderFormControllerState::new(Props {
            mode: ProviderFormMode::Add,
            preset_key: None,
            provider: None,
        });
        let mut host = base_host();
        state.fill(&host, Locale::En);
        assert_eq!(state.submit(&mut host, Locale::En), None);
        assert!(state.error.contains("Name"));
        assert!(state.scroll_error_box_pending);
        state.form.id = "my-openai".into();
        state.form.display_name = Some("My OpenAI".into());
        state.form.api_key = "sk-test".into();
        state.form.base_url = "https://api.example.com/v1".into();
        state.form.models = vec![ModelRow {
            model: "gpt".into(),
            max_context_size: "128000".into(),
            ..emptyModelRow()
        }];
        assert_eq!(state.submit(&mut host, Locale::En).as_deref(), Some("my-openai"));
        assert_eq!(host.added.len(), 1);
        assert_eq!(host.added[0]["id"], "my-openai");
        assert!(!state.submitting);

        let mut edit = ProviderFormControllerState::new(Props {
            mode: ProviderFormMode::Edit,
            preset_key: None,
            provider: Some(provider("p1", "P1", "openai")),
        });
        let mut host = base_host();
        host.config_models = Some(json!({
            "p1/m": { "provider": "p1", "model": "m", "maxContextSize": 100 }
        }));
        edit.fill(&host, Locale::En);
        edit.form.models.push(ModelRow {
            model: "m2".into(),
            max_context_size: "200".into(),
            ..emptyModelRow()
        });
        edit.form.default_model = Some("m2".into());
        assert_eq!(edit.submit(&mut host, Locale::En).as_deref(), Some("p1"));
        assert_eq!(host.updated.len(), 1);
        assert_eq!(host.updated[0].0, "p1");
        assert_eq!(host.updated[0].1["defaultModel"], "m2");
    }

    #[core::prelude::v1::test]
    fn preset_submit_imports_or_adds_and_notifies() {
        let mut host = base_host();
        host.preset_catalog = vec![json!({
            "id": "deepseek",
            "name": "DeepSeek",
            "wireType": "openai",
            "baseUrl": "https://api.deepseek.com/v1",
            "models": [{ "id": "deepseek-chat", "maxContextSize": 128000 }]
        })];
        let mut state = ProviderFormControllerState::new(Props {
            mode: ProviderFormMode::Preset,
            preset_key: Some("deepseek".into()),
            provider: None,
        });
        state.fill(&host, Locale::En);
        assert_eq!(state.submit(&mut host, Locale::En), None);
        state.form.api_key = "sk-key".into();
        assert_eq!(state.submit(&mut host, Locale::En).as_deref(), Some("DeepSeek"));
        assert_eq!(host.imported_catalog.len(), 1);
        assert_eq!(host.imported_catalog[0].catalogId, "deepseek");
        assert!(state.events.contains(&ProviderFormEvent::Added("DeepSeek".into())));

        let mut add = ProviderFormControllerState::new(Props {
            mode: ProviderFormMode::Preset,
            preset_key: Some("deepseek".into()),
            provider: None,
        });
        add.fill(&host, Locale::En);
        add.on_type_change("openai");
        assert!(add.content_touched);
        add.form.api_key = "sk-key".into();
        assert_eq!(add.submit(&mut host, Locale::En).as_deref(), Some("DeepSeek"));
        assert_eq!(host.added.len(), 1);
        assert!(add.events.iter().any(|event| matches!(event, ProviderFormEvent::Added(_))));
    }

    #[core::prelude::v1::test]
    fn delete_registry_restore_and_mounted_loading() {
        let mut host = base_host();
        host.providers = vec![provider("p1", "P1", "openai")];
        host.preset_catalog = vec![json!({
            "id": "deepseek", "name": "DeepSeek", "wireType": "openai", "baseUrl": "https://api.deepseek.com/v1", "models": []
        })];
        let mut state = ProviderFormControllerState::new(Props {
            mode: ProviderFormMode::Edit,
            preset_key: None,
            provider: Some(provider("p1", "P1", "openai")),
        });
        state.on_mounted(&mut host, Locale::En);
        assert!(host.loaded_preset_catalog == false);
        assert_eq!(host.added.len(), 0);
        state.form.api_key.clear();
        state.key_loaded = false;

        let mut asked = Vec::new();
        let mut confirm = |options: &ConfirmOptions| {
            asked.push(options.clone());
            true
        };
        assert!(state.request_delete(&mut host, Locale::En, &mut confirm));
        assert!(state.events.contains(&ProviderFormEvent::Deleting));
        assert!(state.events.contains(&ProviderFormEvent::Deleted("p1".into())));

        host.delete_registry_result = false;
        assert!(!state.confirm_remove_registry(&mut host, Locale::En, &mut confirm));
        host.delete_registry_result = true;
        assert!(state.confirm_remove_registry(&mut host, Locale::En, &mut confirm));
        drop(confirm);
        assert!(asked[0].message.as_deref().unwrap().contains("P1"));
        assert!(state.events.iter().any(|event| matches!(
            event,
            ProviderFormEvent::Notify { title, .. } if title.contains("registry.example.com")
        )));
        host.import_registry_result = Err("bad registry".into());
        assert!(!state.restore_registry(&mut host, Locale::En));
        assert_eq!(state.error, "bad registry");
        host.import_registry_result = Ok(());
        assert!(state.restore_registry(&mut host, Locale::En));

        let mut add_state = ProviderFormControllerState::new(Props {
            mode: ProviderFormMode::Add,
            preset_key: None,
            provider: None,
        });
        host.preset_catalog = Vec::new();
        host.loaded_preset_catalog = false;
        host.catalog_state = "idle".into();
        add_state.on_mounted(&mut host, Locale::En);
        assert!(!host.loaded_preset_catalog);
        assert_eq!(add_state.form.provider_type, "openai");
    }

    #[core::prelude::v1::test]
    fn mounted_preset_loads_catalog_and_detects_hidden_provider() {
        let mut host = base_host();
        host.preset_catalog = vec![json!({
            "id": "deepseek", "name": "DeepSeek", "wireType": "openai",
            "baseUrl": "https://api.deepseek.com/v1",
            "models": [{ "id": "deepseek-chat", "maxContextSize": 128000 }]
        })];
        host.catalog_state = "idle".into();
        let mut state = ProviderFormControllerState::new(Props {
            mode: ProviderFormMode::Preset,
            preset_key: Some("deepseek".into()),
            provider: None,
        });
        state.on_mounted(&mut host, Locale::En);
        assert!(host.loaded_preset_catalog);
        assert_eq!(state.catalog_items.len(), 1);
        assert_eq!(state.form.id, "DeepSeek");
        let mut new_entry = host.preset_catalog[0].clone();
        new_entry["baseUrl"] = json!("https://new.example.com/v1");
        host.preset_catalog[0] = new_entry;
        assert!(state.watch_catalog_entry(&host, Locale::En));
        assert_eq!(state.form.base_url, "https://new.example.com/v1");
        assert!(!state.watch_catalog_entry(&host, Locale::En));
        state.content_touched = true;
        host.preset_catalog[0]["baseUrl"] = json!("https://ignored.example.com/v1");
        assert!(!state.watch_catalog_entry(&host, Locale::En));
    }
}
