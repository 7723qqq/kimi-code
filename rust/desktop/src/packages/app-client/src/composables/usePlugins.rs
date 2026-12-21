//! Port of `packages/app-client/src/composables/usePlugins.ts`.
//!
//! The TS module is a large Pinia-style plugin manager. Rust keeps the pure
//! helpers: error classification/messages, catalog identity and version
//! reconciliation, capability-reconcile error clearing and locale resolution.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePlugins.ts";
pub const TS_LINES: usize = 1102;

pub const TS_FUNCTIONS: &[&str] = &[
    "__setSettleTimersForTests",
    "__resetPluginsForTests",
    "handlePluginsShelfEvent",
    "canUpdateCustomPlugin",
    "pluginRowShowsInstall",
    "isWebBridgeExtensionDisconnected",
    "isKimiCuMacCapability",
    "readKimiCuPermissions",
    "isKimiCuPermissionMissing",
    "usePlugins",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PluginViewModel", "interface"),
    ("KimiCuPermissionSnapshot", "interface"),
    ("canUpdateCustomPlugin", "function"),
    ("pluginRowShowsInstall", "function"),
    ("isWebBridgeExtensionDisconnected", "function"),
    ("isKimiCuMacCapability", "function"),
    ("readKimiCuPermissions", "function"),
    ("isKimiCuPermissionMissing", "function"),
    ("usePlugins", "function"),
];

pub const PLUGIN_NOT_FOUND_CODE: i64 = 40419;
pub const PLUGIN_CATALOG_CHANGED_CODE: i64 = 40934;
pub const DEFAULT_SETTLE_TIMEOUT_MS: u64 = 180_000;
pub const DEFAULT_SETTLE_READ_SLICE_MS: u64 = 5_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DaemonErrorLike {
    pub api_code: Option<i64>,
    pub network_status: Option<f64>,
    pub message: String,
    pub details: Option<Value>,
    pub is_network: bool,
}

pub fn is_plugin_not_found(error: &DaemonErrorLike) -> bool {
    !error.is_network && error.api_code == Some(PLUGIN_NOT_FOUND_CODE)
}

pub fn is_plugin_catalog_changed(error: &DaemonErrorLike) -> bool {
    !error.is_network && error.api_code == Some(PLUGIN_CATALOG_CHANGED_CODE)
}

/// `isMissingRoute`: a 404 network status or the 404 daemon code.
pub fn is_missing_route(error: &DaemonErrorLike) -> bool {
    if error.is_network {
        return error.network_status == Some(404.0);
    }
    error.api_code == Some(404)
}

/// `errorMessage`: daemon messages append non-duplicated string details.
pub fn plugin_error_message(error: &DaemonErrorLike) -> String {
    if !error.is_network && error.api_code.is_some() {
        if let Some(details) = error.details.as_ref().and_then(Value::as_str) {
            if !details.is_empty() && !error.message.contains(details) {
                return format!("{} — {}", error.message, details);
            }
        }
        return error.message.clone();
    }
    error.message.clone()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginSummary {
    pub id: String,
    pub catalogId: Option<String>,
    pub origin: String,
    pub version: Option<String>,
    pub enabled: bool,
    pub originalSource: Option<String>,
}

/// `installedCatalogId`: the catalog id, or the plugin id for unknown origins.
pub fn installed_catalog_id(plugin: &PluginSummary) -> Option<String> {
    plugin
        .catalogId
        .clone()
        .or_else(|| if plugin.origin == "unknown" { Some(plugin.id.clone()) } else { None })
}

/// `installedPluginForCatalogEntry`: catalog id first, then plugin id, but only
/// when the origin is unknown or the catalog ids agree.
pub fn installed_plugin_for_catalog_entry<'a>(
    entry_id: &str,
    installed_by_catalog_id: &'a std::collections::HashMap<String, PluginSummary>,
    installed_by_id: &'a std::collections::HashMap<String, PluginSummary>,
) -> Option<&'a PluginSummary> {
    let installed = installed_by_catalog_id
        .get(entry_id)
        .or_else(|| installed_by_id.get(entry_id))?;
    if installed.origin == "unknown" || installed.catalogId.as_deref() == Some(entry_id) {
        Some(installed)
    } else {
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CatalogEntry {
    pub id: String,
    pub version: Option<String>,
    pub updateAvailable: Option<bool>,
}

/// `reconcileCatalogVersions`: clears the badge on equal versions and reports
/// whether any installed version diverges without a badge yet.
pub fn reconcile_catalog_versions(entries: &mut [CatalogEntry], installed: &[PluginSummary]) -> bool {
    let mut versions_diverged = false;
    for entry in entries.iter_mut() {
        let record = installed.iter().find(|plugin| installed_catalog_id(plugin) == Some(entry.id.clone()));
        let Some(record) = record else {
            continue;
        };
        let (Some(record_version), Some(entry_version)) = (record.version.as_deref(), entry.version.as_deref()) else {
            continue;
        };
        if record_version == entry_version {
            entry.updateAvailable = None;
        } else if entry.updateAvailable != Some(true) {
            versions_diverged = true;
        }
    }
    versions_diverged
}

/// `reconcileCatalogVersions` re-queues a refresh only on divergence when asked.
pub fn should_requeue_catalog(versions_diverged: bool, requeue: bool) -> bool {
    versions_diverged && requeue
}

/// `busyKey`: `id:action`.
pub fn busy_key(id: &str, action: &str) -> String {
    format!("{id}:{action}")
}

/// `clearResolvedCapabilityReconcileErrors`: capabilities whose plugin is now
/// installed clear their row error.
pub fn resolved_capability_error_ids(
    capabilities: &[(String, Option<String>)],
    installed_ids: &[String],
) -> Vec<String> {
    capabilities
        .iter()
        .filter(|(id, plugin_id)| {
            let owner = plugin_id.as_deref().unwrap_or(id.as_str());
            installed_ids.iter().any(|installed| installed == owner)
        })
        .map(|(id, _)| id.clone())
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyCapability {
    Replaced,
    Pushed,
}

/// `applyCapabilityStatus`: replace in place or append.
pub fn apply_capability_status(statuses: &mut Vec<(String, String)>, id: &str, status: &str) -> ApplyCapability {
    if let Some(existing) = statuses.iter_mut().find(|(existing, _)| existing == id) {
        existing.1 = status.to_string();
        ApplyCapability::Replaced
    } else {
        statuses.push((id.to_string(), status.to_string()));
        ApplyCapability::Pushed
    }
}

/// `applyEnabledLocally` returns a rollback closure; the restored value is the
/// previous one only when the plugin existed with a known state.
pub fn apply_enabled_locally(plugin: Option<&mut bool>, enabled: bool) -> Option<bool> {
    match plugin {
        Some(flag) => {
            let previous = *flag;
            *flag = enabled;
            Some(previous)
        }
        None => None,
    }
}

/// `nonEmptyString`: trimmed non-empty strings pass through.
pub fn non_empty_string(value: Option<&str>) -> Option<&str> {
    value.filter(|text| !text.trim().is_empty())
}

/// `normalizedLocale`: underscores become dashes and the whole tag lowercases.
pub fn normalized_locale(locale: &str) -> String {
    locale.replace('_', "-").to_lowercase()
}

/// `sameLocale`: equal tags or equal primary subtags.
pub fn same_locale(a: Option<&str>, b: Option<&str>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    let (a, b) = (normalized_locale(a), normalized_locale(b));
    a == b || a.split('-').next() == b.split('-').next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn summary(id: &str, catalog: Option<&str>, origin: &str) -> PluginSummary {
        PluginSummary {
            id: id.to_string(),
            catalogId: catalog.map(str::to_string),
            origin: origin.to_string(),
            version: Some("1.0.0".to_string()),
            enabled: true,
            originalSource: None,
        }
    }

    #[core::prelude::v1::test]
    fn classifies_errors_and_messages() {
        let not_found = DaemonErrorLike { api_code: Some(PLUGIN_NOT_FOUND_CODE), message: "missing".into(), ..Default::default() };
        assert!(is_plugin_not_found(&not_found));
        assert!(!is_plugin_catalog_changed(&not_found));
        assert!(is_missing_route(&DaemonErrorLike { api_code: Some(404), ..Default::default() }));
        assert!(is_missing_route(&DaemonErrorLike { is_network: true, network_status: Some(404.0), ..Default::default() }));
        assert!(!is_missing_route(&DaemonErrorLike { is_network: true, network_status: Some(500.0), ..Default::default() }));
        let with_details = DaemonErrorLike { api_code: Some(500), message: "boom".into(), details: Some(json!("why")), ..Default::default() };
        assert_eq!(plugin_error_message(&with_details), "boom — why");
        let already = DaemonErrorLike { api_code: Some(500), message: "boom why".into(), details: Some(json!("why")), ..Default::default() };
        assert_eq!(plugin_error_message(&already), "boom why");
        let network = DaemonErrorLike { is_network: true, message: "offline".into(), ..Default::default() };
        assert_eq!(plugin_error_message(&network), "offline");
    }

    #[core::prelude::v1::test]
    fn resolves_catalog_identity() {
        assert_eq!(installed_catalog_id(&summary("p1", Some("cat"), "marketplace")), Some("cat".to_string()));
        assert_eq!(installed_catalog_id(&summary("p1", None, "unknown")), Some("p1".to_string()));
        assert_eq!(installed_catalog_id(&summary("p1", None, "custom")), None);
        let by_catalog = std::collections::HashMap::from([("cat".to_string(), summary("p1", Some("cat"), "marketplace"))]);
        let by_id = std::collections::HashMap::from([("p1".to_string(), summary("p1", Some("cat"), "marketplace"))]);
        assert_eq!(installed_plugin_for_catalog_entry("cat", &by_catalog, &by_id).map(|p| p.id.as_str()), Some("p1"));
        assert_eq!(installed_plugin_for_catalog_entry("p1", &by_catalog, &by_id).map(|p| p.id.as_str()), Some("p1"));
        let unknown = std::collections::HashMap::from([("x".to_string(), summary("x", None, "unknown"))]);
        assert!(installed_plugin_for_catalog_entry("x", &unknown, &unknown).is_some());
        let mismatched = std::collections::HashMap::from([("y".to_string(), summary("y", Some("other"), "marketplace"))]);
        assert!(installed_plugin_for_catalog_entry("y", &mismatched, &mismatched).is_none());
    }

    #[core::prelude::v1::test]
    fn reconciles_versions_and_errors() {
        let mut entries = vec![
            CatalogEntry { id: "cat".into(), version: Some("1.0.0".into()), updateAvailable: Some(true) },
            CatalogEntry { id: "other".into(), version: Some("2.0.0".into()), updateAvailable: None },
            CatalogEntry { id: "unknown-version".into(), version: None, updateAvailable: Some(true) },
        ];
        let installed = vec![summary("p1", Some("cat"), "marketplace"), summary("p2", Some("other"), "marketplace")];
        assert!(reconcile_catalog_versions(&mut entries, &installed));
        assert_eq!(entries[0].updateAvailable, None, "equal versions clear the badge");
        assert!(should_requeue_catalog(true, true));
        assert!(!should_requeue_catalog(true, false));
        assert!(!should_requeue_catalog(false, true));
        assert_eq!(busy_key("p1", "install"), "p1:install");
    }

    #[core::prelude::v1::test]
    fn applies_local_capability_changes() {
        let capabilities = vec![
            ("cap1".to_string(), Some("p1".to_string())),
            ("cap2".to_string(), None),
            ("cap3".to_string(), Some("p3".to_string())),
        ];
        let installed = vec!["p1".to_string(), "cap2".to_string()];
        assert_eq!(resolved_capability_error_ids(&capabilities, &installed), vec!["cap1".to_string(), "cap2".to_string()]);
        let mut statuses = vec![("cap1".to_string(), "old".to_string())];
        assert_eq!(apply_capability_status(&mut statuses, "cap1", "new"), ApplyCapability::Replaced);
        assert_eq!(statuses[0].1, "new");
        assert_eq!(apply_capability_status(&mut statuses, "cap9", "x"), ApplyCapability::Pushed);

        let mut flag = true;
        assert_eq!(apply_enabled_locally(Some(&mut flag), false), Some(true));
        assert!(!flag);
        assert_eq!(apply_enabled_locally(None, true), None);

        assert_eq!(non_empty_string(Some("  x ")), Some("  x "));
        assert_eq!(non_empty_string(Some("   ")), None);
        assert_eq!(normalized_locale("zh_CN"), "zh-cn");
        assert!(same_locale(Some("en"), Some("en-US")));
        assert!(same_locale(Some("zh_CN"), Some("zh-Hans")));
        assert!(!same_locale(Some("en"), Some("zh")));
        assert!(!same_locale(None, Some("en")));
    }
}
