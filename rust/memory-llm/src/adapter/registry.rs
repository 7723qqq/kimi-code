use super::AdapterManifest;
use crate::types::EngineError;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

const MAX_VERSION_HISTORY: usize = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotState {
    pub active: Option<AdapterManifest>,
    pub history: VecDeque<AdapterManifest>,
}

impl Default for SlotState {
    fn default() -> Self {
        Self {
            active: None,
            history: VecDeque::with_capacity(MAX_VERSION_HISTORY),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AdapterRegistry {
    base_model_sha256: String,
    tokenizer_sha256: String,
    schema_version: u32,
    slots: HashMap<String, SlotState>,
}

impl AdapterRegistry {
    pub fn new(base_model_sha256: String, tokenizer_sha256: String, schema_version: u32) -> Self {
        Self {
            base_model_sha256,
            tokenizer_sha256,
            schema_version,
            slots: HashMap::new(),
        }
    }

    pub fn list(&self) -> HashMap<String, SlotState> {
        self.slots.clone()
    }

    pub fn active_summary(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .slots
            .iter()
            .filter_map(|(k, v)| v.active.as_ref().map(|m| format!("{k}@{}", m.version)))
            .collect();
        out.sort();
        out
    }

    pub fn active_stack(&self) -> Vec<AdapterManifest> {
        let mut stack: Vec<AdapterManifest> = self
            .slots
            .values()
            .filter_map(|v| v.active.clone())
            .collect();
        stack.sort_by(|a, b| a.tier.cmp(&b.tier).then_with(|| a.slot.cmp(&b.slot)));
        stack
    }

    pub fn activate(&mut self, slot: &str, manifest: AdapterManifest) -> Result<(), EngineError> {
        manifest.validate_compatibility(
            &self.base_model_sha256,
            &self.tokenizer_sha256,
            self.schema_version,
        )?;
        let entry = self.slots.entry(slot.to_string()).or_default();
        if let Some(prev) = entry.active.take() {
            entry.history.push_back(prev);
            while entry.history.len() > MAX_VERSION_HISTORY {
                entry.history.pop_front();
            }
        }
        entry.active = Some(manifest);
        Ok(())
    }

    pub fn rollback(&mut self, slot: &str) -> Result<Option<AdapterManifest>, EngineError> {
        let entry = self
            .slots
            .get_mut(slot)
            .ok_or_else(|| EngineError::Adapter(format!("unknown slot: {slot}")))?;
        entry.active = entry.history.pop_back();
        Ok(entry.active.clone())
    }

    pub fn clear(&mut self, slot: &str) {
        if let Some(entry) = self.slots.get_mut(slot) {
            entry.active = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::super::AdapterTier;

    fn mk(slot: &str, ver: &str, base: &str) -> AdapterManifest {
        AdapterManifest {
            slot: slot.into(),
            version: ver.into(),
            path: format!("{ver}.gguf"),
            base_model_sha256: base.into(),
            tokenizer_sha256: "tok".into(),
            schema_version: 1,
            tier: AdapterTier::Task,
            language: None,
            active_vocab: None,
            temperature_scale: "1.0".into(),
            upstream_id: Some(1),
            scale: "0.75".into(),
        }
    }

    #[test]
    fn stacks_core_language_and_task_tiers_deterministically() {
        let mut reg = AdapterRegistry::new("base1".into(), "tok".into(), 1);
        let mut lang = mk("lang:zh", "v1", "base1");
        lang.tier = AdapterTier::Language;
        lang.language = Some("zh".into());
        lang.active_vocab = Some("zh".into());
        lang.tokenizer_sha256 = "zh-subtok".into();
        let mut core = mk("core:align", "v1", "base1");
        core.tier = AdapterTier::Core;
        let task = mk("task:review", "v1", "base1");
        reg.activate("task:review", task).unwrap();
        reg.activate("lang:zh", lang).unwrap();
        reg.activate("core:align", core).unwrap();
        let slots: Vec<String> = reg.active_stack().into_iter().map(|m| m.slot).collect();
        assert_eq!(slots, vec!["core:align", "lang:zh", "task:review"]);
    }

    #[test]
    fn rejects_stale_adapter_and_rolls_back() {
        let mut reg = AdapterRegistry::new("base1".into(), "tok".into(), 1);
        assert!(reg.activate("memory", mk("memory", "v0", "wrong")).is_err());
        reg.activate("memory", mk("memory", "v1", "base1")).unwrap();
        let mut v2 = mk("memory", "v2", "base1");
        v2.upstream_id = Some(2);
        v2.scale = "1.0".into();
        reg.activate("memory", v2).unwrap();
        assert_eq!(reg.active_summary(), vec!["memory@v2"]);
        let prev = reg.rollback("memory").unwrap().unwrap();
        assert_eq!(prev.version, "v1");
        assert_eq!(prev.upstream_id, Some(1));
        assert_eq!(prev.scale, "0.75");
    }
}
