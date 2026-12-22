//! Port of `packages/app-client/src/stores/config.ts`.
//!
//! The TS store binds Vue refs to the daemon config API. Rust keeps the pure
//! decisions: legacy local experimental key sync, active-flag merging, the
//! one-time legacy migration plan, optimistic feature resolution and the
//! detach-from-beta bucket patch.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/config.ts";
pub const TS_LINES: usize = 555;

pub const TS_FUNCTIONS: &[&str] = &["setConfigHooks", "useConfigStore"];

/// `ConfigHooks`: callbacks the config store depends on.
#[derive(Clone, Default)]
pub struct ConfigHooks {
    pub push_operation_failure: Option<std::rc::Rc<dyn Fn(&str, &str)>>,
    pub on_config_changed: Option<std::rc::Rc<dyn Fn()>>,
}

impl std::fmt::Debug for ConfigHooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigHooks")
            .field("has_failure_reporter", &self.push_operation_failure.is_some())
            .field("has_change_listener", &self.on_config_changed.is_some())
            .finish()
    }
}

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ConfigHooks", "interface"),
    ("useConfigStore", "function"),
    ("configStore", "function"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegacyExperimentalEntry {
    pub id: &'static str,
    pub storage_key: &'static str,
    pub true_literal: &'static str,
}

pub const LEGACY_LOCAL_EXPERIMENTAL_ENTRIES: &[LegacyExperimentalEntry] = &[
    LegacyExperimentalEntry { id: "context_inspector", storage_key: "kimi-web.context-inspector", true_literal: "true" },
    LegacyExperimentalEntry { id: "session_mentions", storage_key: "kimi-web.session-mentions", true_literal: "1" },
    LegacyExperimentalEntry { id: "sidebar_multi_tab", storage_key: "kimi-web.sidebar-multi-tab", true_literal: "1" },
];

/// What to do with one legacy localStorage key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegacyKeyAction {
    Remove,
    Set(&'static str),
}

/// `syncLegacyLocalExperimentalKey`: server-owned features or a turned-off
/// flag remove the key, otherwise the legacy literal is written.
pub fn sync_legacy_local_experimental_key(id: &str, on: bool, server_owns_feature: bool) -> Option<(String, LegacyKeyAction)> {
    let entry = LEGACY_LOCAL_EXPERIMENTAL_ENTRIES.iter().find(|entry| entry.id == id)?;
    if server_owns_feature || !on {
        Some((entry.storage_key.to_string(), LegacyKeyAction::Remove))
    } else {
        Some((entry.storage_key.to_string(), LegacyKeyAction::Set(entry.true_literal)))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerExperimentalFeature {
    pub id: String,
    /// `"restart"` or anything else (live).
    pub effect_timing: String,
    pub active: bool,
    pub enabled: bool,
    pub config_value: Option<bool>,
    pub stage: String,
    pub source: String,
}

/// `buildActiveExperimentalFlags`: server features override raw flags, with
/// restart-timed ones reporting `active` and the rest `enabled`.
pub fn build_active_experimental_flags(
    raw_flags: &BTreeMap<String, bool>,
    features: &[ServerExperimentalFeature],
) -> BTreeMap<String, bool> {
    if features.is_empty() {
        return raw_flags.clone();
    }
    let mut merged = raw_flags.clone();
    for feature in features {
        merged.insert(
            feature.id.clone(),
            if feature.effect_timing == "restart" { feature.active } else { feature.enabled },
        );
    }
    merged
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LegacyLocalExperimentalMigrationPlan {
    pub patch: BTreeMap<String, bool>,
    pub clear_immediately: Vec<String>,
}

/// `planLegacyLocalExperimentalMigration`: a stored key is cleared when the
/// server already owns a value or the literal differs; otherwise the feature
/// is patched on.
pub fn plan_legacy_local_experimental_migration(
    features: &[ServerExperimentalFeature],
    stored: &dyn Fn(&str) -> Option<String>,
) -> LegacyLocalExperimentalMigrationPlan {
    let mut plan = LegacyLocalExperimentalMigrationPlan::default();
    if features.is_empty() {
        return plan;
    }
    for entry in LEGACY_LOCAL_EXPERIMENTAL_ENTRIES {
        let Some(raw) = stored(entry.storage_key) else {
            continue;
        };
        let Some(feature) = features.iter().find(|feature| feature.id == entry.id) else {
            continue;
        };
        if feature.config_value.is_some() || raw != entry.true_literal {
            plan.clear_immediately.push(entry.storage_key.to_string());
            continue;
        }
        plan.patch.insert(entry.id.to_string(), true);
    }
    plan
}

/// `resolveOptimisticFeatureActive`: restart features only show active when the
/// next state is on and either the server says active or it was assembled.
pub fn resolve_optimistic_feature_active(
    feature: &ServerExperimentalFeature,
    next_enabled: bool,
    assembled_restart_features: &[String],
) -> bool {
    if feature.effect_timing != "restart" {
        return next_enabled;
    }
    next_enabled && (feature.active || assembled_restart_features.iter().any(|id| id == &feature.id))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BetaMaster {
    pub enabled: bool,
    pub source: String,
}

/// Result of turning a beta feature off (or on) while the beta master is on.
#[derive(Clone, Debug, PartialEq)]
pub struct ExperimentalFlagPlan {
    /// `None` means the change is refused (env-owned master).
    pub bucket_patch: Option<BTreeMap<String, bool>>,
    pub detach_from_beta_master: bool,
}

/// `setExperimentalFlagNow` bucket construction: detaching from an enabled beta
/// master writes `beta: false` plus the toggled id and keeps other enabled
/// non-env beta features on.
pub fn plan_experimental_flag(
    id: &str,
    on: bool,
    existing: Option<&ServerExperimentalFeature>,
    master: Option<&BetaMaster>,
    features: &[ServerExperimentalFeature],
) -> ExperimentalFlagPlan {
    let detach = !on
        && existing.map(|feature| feature.stage == "beta").unwrap_or(false)
        && master.map(|master| master.enabled).unwrap_or(false);
    if detach && master.map(|master| master.source == "env").unwrap_or(false) {
        return ExperimentalFlagPlan { bucket_patch: None, detach_from_beta_master: true };
    }
    let mut bucket: BTreeMap<String, bool> = BTreeMap::new();
    if detach {
        bucket.insert("beta".to_string(), false);
        bucket.insert(id.to_string(), false);
        for feature in features {
            if feature.stage == "beta" && feature.id != id && feature.source != "env" && feature.enabled {
                bucket.insert(feature.id.clone(), true);
            }
        }
    } else {
        bucket.insert(id.to_string(), on);
    }
    ExperimentalFlagPlan { bucket_patch: Some(bucket), detach_from_beta_master: detach }
}

/// The optimistic enabled value for a beta feature after a detach patch.
pub fn detached_feature_enabled(feature: &ServerExperimentalFeature, bucket_patch: &BTreeMap<String, bool>) -> bool {
    bucket_patch
        .get(&feature.id)
        .copied()
        .or(feature.config_value)
        .unwrap_or(false)
}

/// `syncClientExperimentalSignals` fallback for one feature: the server
/// feature wins; otherwise the flag or the legacy stored value decides.
pub fn experimental_signal_enabled(
    feature: Option<&ServerExperimentalFeature>,
    flag_on: bool,
    legacy_raw: Option<&str>,
    legacy_literal: &str,
) -> bool {
    match feature {
        Some(feature) => feature.enabled,
        None => flag_on || legacy_raw == Some(legacy_literal),
    }
}

/// `context_inspector` also considers the beta master being on.
pub fn context_inspector_enabled(
    feature: Option<&ServerExperimentalFeature>,
    beta_enabled: bool,
    flag_on: bool,
    legacy_json_true: bool,
) -> bool {
    match feature {
        Some(feature) => feature.enabled,
        None => beta_enabled || flag_on || legacy_json_true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feature(id: &str, enabled: bool) -> ServerExperimentalFeature {
        ServerExperimentalFeature { id: id.to_string(), enabled, ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn syncs_legacy_keys() {
        assert_eq!(
            sync_legacy_local_experimental_key("session_mentions", true, false),
            Some(("kimi-web.session-mentions".to_string(), LegacyKeyAction::Set("1")))
        );
        assert_eq!(
            sync_legacy_local_experimental_key("context_inspector", true, false),
            Some(("kimi-web.context-inspector".to_string(), LegacyKeyAction::Set("true")))
        );
        assert_eq!(
            sync_legacy_local_experimental_key("session_mentions", false, false),
            Some(("kimi-web.session-mentions".to_string(), LegacyKeyAction::Remove))
        );
        assert_eq!(
            sync_legacy_local_experimental_key("sidebar_multi_tab", true, true),
            Some(("kimi-web.sidebar-multi-tab".to_string(), LegacyKeyAction::Remove))
        );
        assert_eq!(sync_legacy_local_experimental_key("unknown", true, false), None);
    }

    #[core::prelude::v1::test]
    fn merges_active_flags() {
        let raw = BTreeMap::from([("a".to_string(), true), ("b".to_string(), true)]);
        assert_eq!(build_active_experimental_flags(&raw, &[]), raw);
        let restart = ServerExperimentalFeature { effect_timing: "restart".into(), enabled: true, active: false, ..feature("a", false) };
        let live = feature("b", false);
        let merged = build_active_experimental_flags(&raw, &[restart, live]);
        assert_eq!(merged.get("a"), Some(&false));
        assert_eq!(merged.get("b"), Some(&false));
    }

    #[core::prelude::v1::test]
    fn plans_legacy_migration() {
        let features = vec![feature("context_inspector", true), ServerExperimentalFeature { config_value: Some(true), ..feature("session_mentions", true) }];
        let stored = |key: &str| match key {
            "kimi-web.context-inspector" => Some("true".to_string()),
            "kimi-web.session-mentions" => Some("1".to_string()),
            "kimi-web.sidebar-multi-tab" => Some("0".to_string()),
            _ => None,
        };
        let plan = plan_legacy_local_experimental_migration(&features, &stored);
        assert_eq!(plan.patch.get("context_inspector"), Some(&true));
        assert_eq!(plan.clear_immediately, vec!["kimi-web.session-mentions".to_string()], "only entries with a matching feature are cleared");
        assert!(plan_legacy_local_experimental_migration(&[], &stored).patch.is_empty());
    }

    #[core::prelude::v1::test]
    fn resolves_optimistic_and_beta_detach() {
        let restart = ServerExperimentalFeature { effect_timing: "restart".into(), active: false, ..feature("x", true) };
        assert!(!resolve_optimistic_feature_active(&restart, true, &[]));
        assert!(resolve_optimistic_feature_active(&restart, true, &["x".to_string()]));
        assert!(!resolve_optimistic_feature_active(&restart, false, &["x".to_string()]));
        let live = feature("y", true);
        assert!(resolve_optimistic_feature_active(&live, true, &[]));
        assert!(!resolve_optimistic_feature_active(&live, false, &["y".to_string()]));

        let beta = ServerExperimentalFeature { stage: "beta".into(), enabled: true, ..feature("beta1", true) };
        let other = ServerExperimentalFeature { stage: "beta".into(), enabled: true, ..feature("beta2", true) };
        let env = ServerExperimentalFeature { stage: "beta".into(), source: "env".into(), enabled: true, ..feature("beta3", true) };
        let master = BetaMaster { enabled: true, source: "config".into() };
        let plan = plan_experimental_flag("beta1", false, Some(&beta), Some(&master), &[beta.clone(), other.clone(), env.clone()]);
        assert!(plan.detach_from_beta_master);
        let bucket = plan.bucket_patch.unwrap();
        assert_eq!(bucket.get("beta"), Some(&false));
        assert_eq!(bucket.get("beta1"), Some(&false));
        assert_eq!(bucket.get("beta2"), Some(&true));
        assert_eq!(bucket.get("beta3"), None);
        assert!(!detached_feature_enabled(&beta, &bucket));

        let env_master = BetaMaster { enabled: true, source: "env".into() };
        let refused = plan_experimental_flag("beta1", false, Some(&beta), Some(&env_master), &[beta.clone()]);
        assert_eq!(refused.bucket_patch, None);
        let plain = plan_experimental_flag("beta1", true, Some(&beta), Some(&master), &[]).bucket_patch.unwrap();
        assert_eq!(plain.get("beta1"), Some(&true));
    }

    #[core::prelude::v1::test]
    fn resolves_experimental_signals() {
        assert!(experimental_signal_enabled(Some(&feature("f", true)), false, None, "1"));
        assert!(!experimental_signal_enabled(Some(&feature("f", false)), true, Some("1"), "1"));
        assert!(experimental_signal_enabled(None, true, None, "1"));
        assert!(experimental_signal_enabled(None, false, Some("1"), "1"));
        assert!(!experimental_signal_enabled(None, false, Some("0"), "1"));
        assert!(context_inspector_enabled(None, true, false, false));
        assert!(context_inspector_enabled(None, false, true, false));
        assert!(context_inspector_enabled(None, false, false, true));
        assert!(!context_inspector_enabled(None, false, false, false));
        assert!(!context_inspector_enabled(Some(&feature("c", false)), true, true, true));
    }
}
