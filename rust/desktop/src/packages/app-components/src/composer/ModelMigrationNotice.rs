//! Port of `packages/app-components/src/composer/ModelMigrationNotice.vue` (162 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ModelMigrationNotice.vue";
pub const TS_LINES: usize = 162;

pub const TS_FUNCTIONS: &[&str] = &["matchesModel", "resolveMigrationTarget", "acknowledge"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const ACK_STORAGE_KEY: &str = "kimi-code.model-migration-ack.v1";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelMigrationCandidate {
    pub id: String,
    pub provider: String,
    pub model: String,
    pub display_name: Option<String>,
    pub upgrade_model: Option<String>,
    pub migration_markdown: String,
    pub retirement_at: Option<String>,
}

pub fn matches_model(model: &ModelMigrationCandidate, ref_id: &str) -> bool {
    model.id == ref_id
        || model.model == ref_id
        || format!("{}/{}", model.provider, model.model) == ref_id
}

pub fn resolve_migration<'a>(
    models: &'a [ModelMigrationCandidate],
    current_id: &str,
    acks: &BTreeMap<String, String>,
) -> Option<(&'a ModelMigrationCandidate, &'a ModelMigrationCandidate)> {
    let from = models
        .iter()
        .find(|m| matches_model(m, current_id) || m.model == current_id)?;
    let upgrade_model = from.upgrade_model.as_deref().filter(|s| !s.is_empty())?;
    if upgrade_model == from.id || upgrade_model == from.model {
        return None;
    }
    let same_provider = models
        .iter()
        .find(|m| m.id != from.id && m.provider == from.provider && matches_model(m, upgrade_model));
    let target = same_provider
        .or_else(|| models.iter().find(|m| m.id != from.id && matches_model(m, upgrade_model)))?;
    if target.id == from.id || acks.get(&from.id).map(String::as_str) == Some(target.id.as_str()) {
        return None;
    }
    Some((from, target))
}

pub fn acknowledge(acks: &mut BTreeMap<String, String>, from_id: &str, to_id: &str) {
    acks.insert(from_id.to_string(), to_id.to_string());
}

pub fn model_migration_notice_el(title: &str, body: &str, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.warning_bd)
        .bg(th.warning_soft)
        .px(px(10.))
        .py(px(8.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.warning).child(title.to_string()))
        .when(!body.is_empty(), |d| d.child(div().text_size(px(11.)).text_color(th.text).child(body.to_string())))
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelMigrationNotice {
    pub from: ModelMigrationCandidate,
    pub to: ModelMigrationCandidate,
    pub upgrade_model: String,
    pub migration_markdown: String,
    pub retirement_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MigrationStorageError {
    SecurityError,
    QuotaExceededError,
    Other(String),
}

pub trait ModelMigrationNoticeHost {
    fn current_model_id(&self) -> String;
    fn models(&self) -> Vec<ModelMigrationCandidate>;
    fn read_ack_storage(&mut self) -> Option<String>;
    fn write_ack_storage(&mut self, value: &str) -> Result<(), MigrationStorageError>;
    fn select_model(&mut self, model_id: &str) -> bool;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopModelMigrationNoticeHost {
    pub model_id: String,
    pub ack: Option<String>,
}

impl ModelMigrationNoticeHost for DesktopModelMigrationNoticeHost {
    fn current_model_id(&self) -> String { self.model_id.clone() }
    fn models(&self) -> Vec<ModelMigrationCandidate> { Vec::new() }
    fn read_ack_storage(&mut self) -> Option<String> { self.ack.clone() }
    fn write_ack_storage(&mut self, value: &str) -> Result<(), MigrationStorageError> {
        self.ack = Some(value.to_string());
        Ok(())
    }
    fn select_model(&mut self, model_id: &str) -> bool {
        self.model_id = model_id.to_string();
        true
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelMigrationNoticeState {
    pub locale: Locale,
    pub current_model_id: String,
    pub models: Vec<ModelMigrationCandidate>,
    pub acks: BTreeMap<String, String>,
    pub busy: bool,
    pub warnings: Vec<String>,
}

impl Default for ModelMigrationNoticeState {
    fn default() -> Self {
        Self {
            locale: Locale::En,
            current_model_id: String::new(),
            models: Vec::new(),
            acks: BTreeMap::new(),
            busy: false,
            warnings: Vec::new(),
        }
    }
}

impl ModelMigrationNoticeState {
    pub fn new(host: &mut dyn ModelMigrationNoticeHost, locale: Locale) -> Self {
        let mut state = Self { locale, ..Self::default() };
        state.read_acks(host);
        state.sync(host);
        state
    }

    fn read_acks(&mut self, host: &mut dyn ModelMigrationNoticeHost) {
        self.acks.clear();
        let Some(raw) = host.read_ack_storage() else {
            return;
        };
        let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
            return;
        };
        let Some(map) = parsed.as_object() else {
            return;
        };
        for (key, value) in map {
            if let Some(text) = value.as_str() {
                self.acks.insert(key.clone(), text.to_string());
            }
        }
    }

    pub fn sync(&mut self, host: &dyn ModelMigrationNoticeHost) {
        self.current_model_id = host.current_model_id();
        self.models = host.models();
    }

    pub fn migration(&self) -> Option<ModelMigrationNotice> {
        let (from, to) = resolve_migration(&self.models, &self.current_model_id, &self.acks)?;
        let upgrade_model = from.upgrade_model.clone().unwrap_or_default();
        Some(ModelMigrationNotice {
            from: from.clone(),
            to: to.clone(),
            upgrade_model,
            migration_markdown: from.migration_markdown.clone(),
            retirement_at: from.retirement_at.clone().filter(|value| !value.is_empty()),
        })
    }

    pub fn open(&self) -> bool {
        self.migration().is_some()
    }

    pub fn notice_text(&self) -> String {
        let Some(item) = self.migration() else {
            return String::new();
        };
        let custom = item.migration_markdown.trim();
        let base = if !custom.is_empty() {
            custom.to_string()
        } else {
            let from_label = item
                .from
                .display_name
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| item.from.id.clone());
            let to_label = item
                .to
                .display_name
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| item.to.id.clone());
            t(self.locale, "composer.modelMigrationRecommend")
                .replace("{from}", &from_label)
                .replace("{to}", &to_label)
        };
        let Some(retirement) = item.retirement_at.as_deref().filter(|value| !value.is_empty()) else {
            return base;
        };
        let date = retirement
            .split('T')
            .next()
            .filter(|value| !value.is_empty())
            .unwrap_or(retirement);
        if date.is_empty() {
            return base;
        }
        let retirement_text = t(self.locale, "composer.modelMigrationRetirement")
            .replace("{date}", date);
        format!("{base}\n\n{retirement_text}")
    }

    fn persist_acks(&mut self, host: &mut dyn ModelMigrationNoticeHost) {
        let value = Value::Object(
            self.acks
                .iter()
                .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                .collect(),
        )
        .to_string();
        match host.write_ack_storage(&value) {
            Ok(()) => {}
            Err(MigrationStorageError::SecurityError)
            | Err(MigrationStorageError::QuotaExceededError) => {}
            Err(MigrationStorageError::Other(error)) => {
                self.warnings.push(format!(
                    "[model-migration] failed to persist acknowledgement: {error}"
                ));
            }
        }
    }

    pub fn acknowledge_current(&mut self, host: &mut dyn ModelMigrationNoticeHost) -> bool {
        let Some(item) = self.migration() else {
            return false;
        };
        acknowledge(&mut self.acks, &item.from.id, &item.to.id);
        self.persist_acks(host);
        true
    }

    pub fn switch_to_target(&mut self, host: &mut dyn ModelMigrationNoticeHost) -> bool {
        if self.busy {
            return false;
        }
        let Some(item) = self.migration() else {
            return false;
        };
        self.busy = true;
        let ok = host.select_model(&item.to.id);
        if ok {
            acknowledge(&mut self.acks, &item.from.id, &item.to.id);
            self.persist_acks(host);
        }
        self.busy = false;
        ok
    }

    pub fn resolve_migration_target(&self) -> Option<ModelMigrationCandidate> {
        self.migration().map(|m| m.to)
    }
}

fn keep_current(from_id: Option<&str>, to_id: Option<&str>) -> Option<(String, String)> {
    Some((from_id?.to_string(), to_id?.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_same_provider_migration_and_respects_acknowledgements() {
        let models = vec![
            ModelMigrationCandidate {
                id: "m1".into(),
                provider: "kimi".into(),
                model: "k1".into(),
                upgrade_model: Some("k2".into()),
                ..Default::default()
            },
            ModelMigrationCandidate {
                id: "m2".into(),
                provider: "kimi".into(),
                model: "k2".into(),
                ..Default::default()
            },
        ];
        let mut acks = BTreeMap::new();
        let (from, to) = resolve_migration(&models, "kimi/k1", &acks).unwrap();
        assert_eq!(from.id, "m1");
        assert_eq!(to.id, "m2");
        acknowledge(&mut acks, "m1", "m2");
        assert!(resolve_migration(&models, "kimi/k1", &acks).is_none());
    }
}
