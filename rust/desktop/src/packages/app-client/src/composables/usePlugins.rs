//! Port of `packages/app-client/src/composables/usePlugins.ts`.
//!
//! The TS module is a large Pinia-style plugin manager. Rust keeps the pure
//! helpers: error classification/messages, catalog identity and version
//! reconciliation, capability-reconcile error clearing and locale resolution.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::app_core::src::api::types::AppPluginGithubMetadata;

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
    pub displayName: Option<String>,
    pub description: Option<String>,
    pub shortDescription: Option<String>,
    pub longDescription: Option<String>,
    pub installedAt: Option<String>,
    pub source: String,
    pub hookCount: f64,
    pub commandCount: f64,
    pub managed: bool,
    pub github: Option<AppPluginGithubMetadata>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapabilityStep {
    pub id: String,
    pub state: String,
    pub detail: Option<String>,
    pub optional: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapabilityInstall {
    pub running: bool,
    pub step: Option<String>,
    pub percent: Option<f64>,
    pub error: Option<String>,
    pub note: Option<String>,
    pub confirmationRequired: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapabilityStatus {
    pub id: String,
    pub pluginId: Option<String>,
    pub displayName: String,
    pub description: String,
    pub supported: bool,
    pub state: String,
    pub version: Option<String>,
    pub steps: Vec<CapabilityStep>,
    pub install: CapabilityInstall,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarketplaceDistribution {
    pub category: Option<String>,
    pub region: Option<String>,
    pub defaultInstall: Option<bool>,
    pub weight: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarketplaceEntry {
    pub id: String,
    pub tier: Option<String>,
    pub displayName: String,
    pub homepage: String,
    pub source: String,
    pub description: Option<String>,
    pub shortDescription: Option<String>,
    pub longDescription: Option<String>,
    pub version: Option<String>,
    pub sha256sum: Option<String>,
    pub capabilityId: Option<String>,
    pub updateAvailable: Option<bool>,
    pub iconUrl: Option<String>,
    pub defaultLocale: Option<String>,
    pub locale: Vec<(String, Value)>,
    pub platforms: Option<Vec<String>>,
    pub distribution: Option<MarketplaceDistribution>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateStatus {
    pub updateAvailable: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginRowParts {
    pub catalogEntry: Option<MarketplaceEntry>,
    pub installedPlugin: Option<PluginSummary>,
    pub capability: Option<CapabilityStatus>,
    pub updateStatus: Option<UpdateStatus>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginViewModel {
    pub id: String,
    pub installId: String,
    pub catalogEntry: Option<MarketplaceEntry>,
    pub installedPlugin: Option<PluginSummary>,
    pub capability: Option<CapabilityStatus>,
    pub capabilityRequired: bool,
    pub capabilityUnavailable: bool,
    pub cloudOnly: bool,
    pub official: bool,
    pub displayName: String,
    pub shortDescription: String,
    pub longDescription: Option<String>,
    pub iconUrl: Option<String>,
    pub updateAvailable: bool,
    pub updateStatus: Option<UpdateStatus>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KimiCuPermissionSnapshot {
    pub accessibility: bool,
    pub screenRecording: bool,
    pub granted: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginListState {
    pub loaded: bool,
    pub error: Option<String>,
    pub catalogError: Option<String>,
    pub busy: std::collections::HashMap<String, bool>,
    pub installed: Vec<PluginSummary>,
    pub row_errors: std::collections::HashMap<String, String>,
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

/// `findLocaleBlock`: exact/base locale match over `entry.locale`, with a
/// recursion into the default locale when the requested locale is only a
/// base tag that shares its language with the default.
pub fn find_locale_block(entry: &MarketplaceEntry, locale: Option<&str>) -> Option<Value> {
    let locale = locale?;
    if locale.is_empty() {
        return None;
    }
    let normalized = normalized_locale(locale);
    let base = normalized.split('-').next().unwrap_or("").to_string();
    if base == normalized {
        if let Some(default_locale) = entry.defaultLocale.as_deref() {
            if normalized_locale(default_locale) != normalized && same_locale(Some(locale), Some(default_locale)) {
                if let Some(block) = find_locale_block(entry, Some(default_locale)) {
                    return Some(block);
                }
            }
        }
    }
    let candidates: Vec<&str> = if base == normalized { vec![&normalized] } else { vec![&normalized, &base] };
    for candidate in candidates {
        for (key, value) in &entry.locale {
            let normalized_key = normalized_locale(key);
            if normalized_key != candidate && normalized_key.split('-').next() != Some(candidate) {
                continue;
            }
            if value.is_object() {
                return Some(value.clone());
            }
        }
    }
    None
}

/// `localizedDescription`: locale block first, then the top-level field, then
/// the default-locale block, keeping the TS fallback order.
pub fn localized_description(entry: &MarketplaceEntry, locale: &str, field: &str) -> Option<String> {
    let block = find_locale_block(entry, Some(locale));
    let block_field = block.as_ref().and_then(|block| block.get(field));
    if let Some(localized) = non_empty_string(block_field.and_then(Value::as_str)) {
        return Some(localized.to_string());
    }
    let top_level = match field {
        "shortDescription" => entry.shortDescription.as_deref(),
        _ => entry.longDescription.as_deref().or(entry.description.as_deref()),
    };
    if entry.defaultLocale.is_none() || same_locale(Some(locale), entry.defaultLocale.as_deref()) {
        return non_empty_string(top_level)
            .map(str::to_string)
            .or_else(|| non_empty_string(block_field.and_then(Value::as_str)).map(str::to_string));
    }
    let default_block = find_locale_block(entry, entry.defaultLocale.as_deref());
    let default_field = default_block.as_ref().and_then(|block| block.get(field));
    if let Some(default_value) = non_empty_string(default_field.and_then(Value::as_str)) {
        return Some(default_value.to_string());
    }
    non_empty_string(top_level).map(str::to_string)
}

/// `shortDescription`: undefined entry stays undefined, otherwise `-` when
/// nothing localizes.
pub fn short_description(entry: Option<&MarketplaceEntry>, locale: &str) -> Option<String> {
    let entry = entry?;
    Some(localized_description(entry, locale, "shortDescription").unwrap_or_else(|| "-".to_string()))
}

/// `longDescription`: no `-` fallback.
pub fn long_description(entry: Option<&MarketplaceEntry>, locale: &str) -> Option<String> {
    localized_description(entry?, locale, "longDescription")
}

/// `localizedDisplayName`: locale block, then the plain name when the locale
/// is unset or matches the default, then the default-locale block.
pub fn localized_display_name(entry: &MarketplaceEntry, locale: &str) -> String {
    let block = find_locale_block(entry, Some(locale));
    let block_name = block.as_ref().and_then(|block| block.get("displayName"));
    if let Some(localized) = non_empty_string(block_name.and_then(Value::as_str)) {
        return localized.to_string();
    }
    if entry.defaultLocale.is_none() || same_locale(Some(locale), entry.defaultLocale.as_deref()) {
        return entry.displayName.clone();
    }
    let default_block = find_locale_block(entry, entry.defaultLocale.as_deref());
    non_empty_string(default_block.as_ref().and_then(|block| block.get("displayName")).and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_else(|| entry.displayName.clone())
}

/// `isOfficial`: the distribution category wins over the tier.
pub fn is_official(entry: &MarketplaceEntry) -> bool {
    match entry.distribution.as_ref().and_then(|distribution| distribution.category.as_deref()) {
        Some(category) => category == "official",
        None => entry.tier.as_deref() == Some("official"),
    }
}

/// `makeRow`: assembles the view model and throws when no part provides an id.
pub fn make_row(parts: PluginRowParts, locale: &str, is_macos_desktop: bool) -> Result<PluginViewModel, String> {
    let PluginRowParts { catalogEntry, installedPlugin, capability, updateStatus } = parts;
    let capability_required = catalogEntry.as_ref().and_then(|entry| entry.capabilityId.as_ref()).is_some()
        || capability.is_some();
    let id = catalogEntry
        .as_ref()
        .map(|entry| entry.id.clone())
        .or_else(|| capability.as_ref().map(|capability| capability.id.clone()))
        .or_else(|| installedPlugin.as_ref().map(|plugin| plugin.id.clone()))
        .ok_or_else(|| "Plugin row requires an entry, installation, or capability".to_string())?;
    let _ = is_macos_desktop;
    let same_version = match (&installedPlugin, &catalogEntry) {
        (Some(installed), Some(entry)) => match (&installed.version, &entry.version) {
            (Some(installed_version), Some(entry_version)) => installed_version == entry_version,
            _ => false,
        },
        _ => false,
    };
    let catalog_update_available = installedPlugin.is_some()
        && catalogEntry.as_ref().is_some_and(|entry| entry.updateAvailable == Some(true))
        && !same_version;
    let github_update_available = installedPlugin.is_some()
        && updateStatus.as_ref().is_some_and(|status| status.updateAvailable == Some(true));
    let install_id = catalogEntry
        .as_ref()
        .and_then(|entry| entry.capabilityId.clone())
        .or_else(|| capability.as_ref().map(|capability| capability.id.clone()))
        .or_else(|| catalogEntry.as_ref().map(|entry| entry.id.clone()))
        .or_else(|| installedPlugin.as_ref().map(|plugin| plugin.id.clone()))
        .unwrap_or_else(|| id.clone());
    let cloud_only = catalogEntry.as_ref().is_some_and(|entry| {
        entry.platforms.as_ref().is_some_and(|platforms| {
            !platforms.is_empty() && platforms.iter().all(|platform| platform == "cloud")
        })
    });
    let official = match &catalogEntry {
        Some(entry) => is_official(entry),
        None => capability.is_some(),
    };
    let display_name = match &catalogEntry {
        Some(entry) => localized_display_name(entry, locale),
        None => capability
            .as_ref()
            .map(|capability| capability.displayName.clone())
            .or_else(|| installedPlugin.as_ref().and_then(|plugin| plugin.displayName.clone()))
            .unwrap_or_else(|| id.clone()),
    };
    let short = short_description(catalogEntry.as_ref(), locale)
        .or_else(|| installedPlugin.as_ref().and_then(|plugin| non_empty_string(plugin.shortDescription.as_deref())).map(str::to_string))
        .unwrap_or_else(|| "-".to_string());
    let long = long_description(catalogEntry.as_ref(), locale)
        .or_else(|| installedPlugin.as_ref().and_then(|plugin| non_empty_string(plugin.longDescription.as_deref())).map(str::to_string))
        .or_else(|| installedPlugin.as_ref().and_then(|plugin| non_empty_string(plugin.description.as_deref())).map(str::to_string))
        .or_else(|| capability.as_ref().and_then(|capability| non_empty_string(Some(capability.description.as_str()))).map(str::to_string));
    Ok(PluginViewModel {
        id,
        installId: install_id,
        catalogEntry: catalogEntry.clone(),
        installedPlugin: installedPlugin.clone(),
        capability: capability.clone(),
        capabilityRequired: capability_required,
        capabilityUnavailable: capability_required && capability.is_none(),
        cloudOnly: cloud_only,
        official,
        displayName: display_name,
        shortDescription: short,
        longDescription: long,
        iconUrl: catalogEntry.as_ref().and_then(|entry| entry.iconUrl.clone()),
        updateAvailable: catalog_update_available || github_update_available,
        updateStatus,
    })
}

/// `capabilityStepOk`: a step with the id exists and is `ok`.
pub fn capability_step_ok(row: &PluginViewModel, step_id: &str) -> bool {
    row.capability
        .as_ref()
        .is_some_and(|capability| capability.steps.iter().any(|step| step.id == step_id && step.state == "ok"))
}

/// `rowInstallInProgress`: capability install running or the install busy key.
pub fn row_install_in_progress(row: &PluginViewModel, state: &PluginListState) -> bool {
    row.capability.as_ref().is_some_and(|capability| capability.install.running)
        || state.busy.get(&busy_key(&row.installId, "install")) == Some(&true)
}

/// `canUpdateCustomPlugin`: only custom-origin installs without catalog entry.
pub fn can_update_custom_plugin(row: &PluginViewModel) -> bool {
    !row.cloudOnly
        && row.catalogEntry.is_none()
        && !row.capabilityRequired
        && row.installedPlugin.is_some()
        && row.updateStatus.as_ref().is_some_and(|status| status.updateAvailable == Some(true))
        && row.installedPlugin.as_ref().is_some_and(|plugin| {
            plugin.originalSource.as_deref().is_some_and(|source| !source.trim().is_empty())
        })
}

/// `pluginRowShowsInstall`.
pub fn plugin_row_shows_install(row: &PluginViewModel, state: &PluginListState) -> bool {
    if row.cloudOnly {
        return false;
    }
    let Some(catalog_entry) = row.catalogEntry.as_ref() else {
        return can_update_custom_plugin(row);
    };
    let _ = catalog_entry;
    if row.capabilityRequired {
        let Some(capability) = row.capability.as_ref() else {
            return false;
        };
        if !capability.supported {
            return false;
        }
        if capability.install.running {
            return true;
        }
        return row.installedPlugin.is_none()
            || (row.updateAvailable
                && (capability.id == "kimi-webbridge" || capability.state == "ready"));
    }
    row.installedPlugin.is_none() || row.updateAvailable
}

/// `isWebBridgeExtensionDisconnected`.
pub fn is_web_bridge_extension_disconnected(row: &PluginViewModel, state: &PluginListState) -> bool {
    let Some(capability) = row.capability.as_ref() else {
        return false;
    };
    if capability.id != "kimi-webbridge" || !capability.supported {
        return false;
    }
    let Some(installed) = row.installedPlugin.as_ref() else {
        return false;
    };
    if !installed.enabled {
        return false;
    }
    if row_install_in_progress(row, state) {
        return false;
    }
    if !capability_step_ok(row, "daemon") || !capability_step_ok(row, "skill") {
        return false;
    }
    capability.steps.iter().find(|step| step.id == "extension").map(|step| step.state.as_str()) != Some("ok")
}

/// `isKimiCuMacCapability`.
pub fn is_kimi_cu_mac_capability(row: &PluginViewModel, is_macos_desktop: bool) -> bool {
    is_macos_desktop
        && row.capability.as_ref().is_some_and(|capability| {
            capability.id == "kimi-cu" && capability.pluginId.as_deref() != Some("kimi-cu-win") && capability.supported
        })
}

/// `readKimiCuPermissions`.
pub fn read_kimi_cu_permissions(row: &PluginViewModel) -> KimiCuPermissionSnapshot {
    let steps = row.capability.as_ref().map(|capability| capability.steps.as_slice()).unwrap_or(&[]);
    let accessibility = steps.iter().any(|step| step.id == "permissions.accessibility" && step.state == "ok");
    let screen_recording = steps.iter().any(|step| step.id == "permissions.screenRecording" && step.state == "ok");
    KimiCuPermissionSnapshot { accessibility, screenRecording: screen_recording, granted: accessibility && screen_recording }
}

/// `isKimiCuPermissionMissing`.
pub fn is_kimi_cu_permission_missing(row: &PluginViewModel, is_macos_desktop: bool, state: &PluginListState) -> bool {
    if !is_kimi_cu_mac_capability(row, is_macos_desktop) {
        return false;
    }
    let Some(installed) = row.installedPlugin.as_ref() else {
        return false;
    };
    if !installed.enabled {
        return false;
    }
    if row_install_in_progress(row, state) {
        return false;
    }
    if !capability_step_ok(row, "app") || !capability_step_ok(row, "service") {
        return false;
    }
    !read_kimi_cu_permissions(row).granted
}

/// `pluginUsesInstalledCapabilities`.
pub fn plugin_uses_installed_capabilities(row: &PluginViewModel, source_view: &str) -> bool {
    let Some(installed) = row.installedPlugin.as_ref() else {
        return false;
    };
    if source_view != "marketplace" || row.catalogEntry.is_none() {
        return true;
    }
    let version = row.catalogEntry.as_ref().and_then(|entry| entry.version.as_deref());
    version.is_some_and(|version| Some(version) == installed.version.as_deref())
}

/// `installedPluginForCapability`: skips custom installs, with the legacy
/// `kimi-webbridge` id fallback for the webbridge capability.
pub fn installed_plugin_for_capability<'a>(
    capability: &CapabilityStatus,
    installed_by_id: &'a std::collections::HashMap<String, PluginSummary>,
) -> Option<&'a PluginSummary> {
    let key = capability.pluginId.as_deref().unwrap_or(capability.id.as_str());
    if let Some(current) = installed_by_id.get(key) {
        if current.origin != "custom" {
            return Some(current);
        }
    }
    if capability.id != "kimi-webbridge" {
        return None;
    }
    let legacy = installed_by_id.get("kimi-webbridge")?;
    if legacy.origin == "custom" {
        None
    } else {
        Some(legacy)
    }
}

/// `installedTimestamp`: `Date.parse` of `installedAt`, undefined when NaN.
pub fn installed_timestamp(row: &PluginViewModel) -> Option<f64> {
    let value = row.installedPlugin.as_ref().and_then(|plugin| plugin.installedAt.as_deref())?;
    parse_iso_millis(value)
}

/// The subset of `Date.parse` that matters here: ISO-8601 timestamps with a
/// date and an optional time and zone. Returns milliseconds since the epoch.
fn parse_iso_millis(value: &str) -> Option<f64> {
    let (date, rest) = value.split_at_checked(10)?;
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (mut hour, mut minute, mut second, mut millis) = (0i64, 0i64, 0i64, 0i64);
    let mut offset_minutes = 0i64;
    let time_and_zone = rest.strip_prefix(['T', ' ']).unwrap_or("");
    if !time_and_zone.is_empty() {
        let zone_index = time_and_zone.find(['Z', '+', '-']).unwrap_or(time_and_zone.len());
        let (time, zone) = time_and_zone.split_at(zone_index);
        let mut time_parts = time.split(':');
        hour = time_parts.next()?.parse().ok()?;
        minute = time_parts.next().unwrap_or("0").parse().ok()?;
        let seconds_part = time_parts.next().unwrap_or("0");
        let (whole, fraction) = match seconds_part.split_once('.') {
            Some((whole, fraction)) => (whole, fraction),
            None => (seconds_part, ""),
        };
        second = whole.parse().ok()?;
        millis = format!("{fraction:0<3}").get(..3).unwrap_or("0").parse().ok()?;
        if time_parts.next().is_some() || hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        if zone.starts_with('+') || zone.starts_with('-') {
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            let (hours, minutes) = zone[1..].split_once(':').unwrap_or((&zone[1..], "0"));
            offset_minutes = sign * (hours.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?);
        }
    }
    let days_from_civil = |year: i64, month: i64, day: i64| -> i64 {
        let year = if month <= 2 { year - 1 } else { year };
        let era = (if year >= 0 { year } else { year - 399 }) / 400;
        let yoe = year - era * 400;
        let mp = (month + 9) % 12;
        let doy = (153 * mp + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    };
    let days = days_from_civil(year, month, day);
    let total_millis = ((days * 24 + hour) * 60 + minute - offset_minutes) * 60_000
        + second * 1000
        + millis;
    Some(total_millis as f64)
}

/// `originRank`: marketplace sorts before everything else.
pub fn origin_rank(group: &str) -> i32 {
    if group == "marketplace" { 0 } else { 1 }
}

/// `installedGroup`: trusts the recorded origin; unknown origins fall back to
/// catalog presence only when the catalog loaded without errors.
pub fn installed_group(row: &PluginViewModel, state: &PluginListState) -> String {
    let origin = row
        .installedPlugin
        .as_ref()
        .map(|plugin| plugin.origin.as_str())
        .unwrap_or("unknown");
    if origin == "marketplace" || origin == "custom" {
        return origin.to_string();
    }
    if state.loaded && state.error.is_none() && state.catalogError.is_none() {
        return if row.catalogEntry.is_none() { "custom".to_string() } else { "marketplace".to_string() };
    }
    "custom".to_string()
}

/// `compareInstalledRows`: group rank, then newest install first, then id.
pub fn compare_installed_rows(a: &PluginViewModel, b: &PluginViewModel, state: &PluginListState) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let origin_difference = origin_rank(&installed_group(a, state)) - origin_rank(&installed_group(b, state));
    if origin_difference != 0 {
        return if origin_difference < 0 { Ordering::Less } else { Ordering::Greater };
    }
    let a_time = installed_timestamp(a);
    let b_time = installed_timestamp(b);
    match (a_time, b_time) {
        (Some(a_time), Some(b_time)) if a_time != b_time => {
            return if b_time < a_time { Ordering::Less } else { Ordering::Greater };
        }
        (Some(_), None) => return Ordering::Less,
        (None, Some(_)) => return Ordering::Greater,
        _ => {}
    }
    let a_id = a.installedPlugin.as_ref().map(|plugin| plugin.id.clone()).unwrap_or_else(|| a.id.clone());
    let b_id = b.installedPlugin.as_ref().map(|plugin| plugin.id.clone()).unwrap_or_else(|| b.id.clone());
    a_id.cmp(&b_id)
}

pub fn apply_installed_locally(installed: &mut Vec<PluginSummary>, summary: PluginSummary) {
    if let Some(existing) = installed.iter_mut().find(|plugin| plugin.id == summary.id) {
        *existing = summary;
    } else {
        installed.push(summary);
    }
}

pub fn apply_remove_locally(installed: &mut Vec<PluginSummary>, id: &str) {
    installed.retain(|plugin| plugin.id != id);
}

pub fn is_capability_permission_interruption(
    message: &str,
    is_abort_error: bool,
    is_network_fetch_error: bool,
    has_http_status: bool,
) -> bool {
    if message.starts_with("command timed out after ") || is_abort_error {
        return true;
    }
    is_network_fetch_error && !has_http_status
}

/// Event delivered to `handlePluginsShelfEvent`.
#[derive(Clone, Debug, PartialEq)]
pub enum PluginsShelfEvent {
    PluginsChanged,
    CapabilityChanged {
        capability_id: String,
        install: CapabilityInstall,
    },
}

/// Capability entry mutated by `handlePluginsShelfEvent`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShelfCapability {
    pub id: String,
    pub install: Option<CapabilityInstall>,
}

/// Port of `handlePluginsShelfEvent(event)` from `usePlugins.ts`.
pub fn handle_plugins_shelf_event(
    event: PluginsShelfEvent,
    unsupported: bool,
    loading: bool,
    pending_force_refresh: &mut bool,
    capabilities: &mut [ShelfCapability],
    reconcile_plugins: &mut dyn FnMut(),
    reconcile_capabilities: &mut dyn FnMut(),
    notify_settle: &mut dyn FnMut(&str),
    settle_from_server_event: &mut dyn FnMut(&str),
) {
    if unsupported {
        return;
    }
    match event {
        PluginsShelfEvent::PluginsChanged => {
            reconcile_plugins();
            reconcile_capabilities();
        }
        PluginsShelfEvent::CapabilityChanged {
            capability_id,
            install,
        } => {
            if loading {
                *pending_force_refresh = true;
            }
            let running = install.running;
            if let Some(cap) = capabilities.iter_mut().find(|c| c.id == capability_id) {
                cap.install = Some(install);
            }
            if !running {
                notify_settle(&capability_id);
                settle_from_server_event(&capability_id);
            }
        }
    }
}

pub const CUSTOM_INSTALL_ROW_ID: &str = "__custom__";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginsShelfState {
    pub entries: Vec<MarketplaceEntry>,
    pub installed: Vec<PluginSummary>,
    pub capabilities: Vec<CapabilityStatus>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub catalog_error: Option<String>,
    pub unsupported: bool,
    pub capabilities_unsupported: bool,
    pub capabilities_load_failed: bool,
    pub marketplace_source: Option<String>,
    pub updates_by_id: std::collections::HashMap<String, UpdateStatus>,
    pub checking_updates: bool,
    pub reloading: bool,
    pub last_reload_summary: Option<Value>,
    pub busy: std::collections::HashMap<String, bool>,
    pub row_errors: std::collections::HashMap<String, String>,
    pub plugin_commands: Vec<Value>,
    pub capability_reconcile_errors: std::collections::HashSet<String>,
    pub pending_force_refresh: bool,
    pub installed_read_generation: u64,
    pub capability_read_generations: std::collections::HashMap<String, u64>,
    pub settle_timeout_ms: u64,
    pub settle_read_slice_ms: u64,
}

impl PluginsShelfState {
    pub fn new() -> Self {
        Self {
            settle_timeout_ms: DEFAULT_SETTLE_TIMEOUT_MS,
            settle_read_slice_ms: DEFAULT_SETTLE_READ_SLICE_MS,
            ..Default::default()
        }
    }

    pub fn list_state_view(&self) -> PluginListState {
        PluginListState {
            loaded: self.loaded,
            error: self.error.clone(),
            catalogError: self.catalog_error.clone(),
            busy: self.busy.clone(),
            installed: self.installed.clone(),
            row_errors: self.row_errors.clone(),
        }
    }

    pub fn clear_installed_snapshot(&mut self) {
        self.installed.clear();
        self.loaded = false;
    }

    pub fn clear_capability_reconcile_error(&mut self, id: &str) {
        if self.capability_reconcile_errors.remove(id) {
            self.row_errors.remove(id);
        }
    }

    pub fn clear_resolved_capability_reconcile_errors(&mut self) {
        let caps: Vec<(String, Option<String>)> = self
            .capabilities
            .iter()
            .map(|c| (c.id.clone(), c.pluginId.clone()))
            .collect();
        let installed_ids: Vec<String> = self.installed.iter().map(|p| p.id.clone()).collect();
        for id in resolved_capability_error_ids(&caps, &installed_ids) {
            self.clear_capability_reconcile_error(&id);
        }
    }

    pub fn clear_row_errors(&mut self) {
        self.capability_reconcile_errors.clear();
        self.row_errors.clear();
    }

    pub fn upsert_capability_status(&mut self, status: CapabilityStatus) {
        if let Some(existing) = self.capabilities.iter_mut().find(|c| c.id == status.id) {
            *existing = status;
        } else {
            self.capabilities.push(status);
        }
    }

    pub fn rows(&self, locale: &str, is_macos_desktop: bool) -> Vec<PluginViewModel> {
        let entries_by_cap: std::collections::HashMap<String, CapabilityStatus> = self
            .capabilities
            .iter()
            .map(|c| (c.id.clone(), c.clone()))
            .collect();
        let installed_by_id: std::collections::HashMap<String, PluginSummary> = self
            .installed
            .iter()
            .map(|p| (p.id.clone(), p.clone()))
            .collect();
        let installed_by_catalog_id: std::collections::HashMap<String, PluginSummary> = self
            .installed
            .iter()
            .filter_map(|p| p.catalogId.as_ref().map(|cid| (cid.clone(), p.clone())))
            .collect();
        let mut claimed_installed = std::collections::HashSet::new();
        let mut claimed_caps = std::collections::HashSet::new();
        let mut result = Vec::new();

        for entry in &self.entries {
            let cap = entry
                .capabilityId
                .as_ref()
                .and_then(|cid| entries_by_cap.get(cid))
                .cloned();
            let inst = match &cap {
                None => installed_plugin_for_catalog_entry(&entry.id, &installed_by_catalog_id, &installed_by_id).cloned(),
                Some(c) => installed_plugin_for_capability(c, &installed_by_id).cloned(),
            };
            if let Some(ref p) = inst {
                claimed_installed.insert(p.id.clone());
            }
            if let Some(ref c) = cap {
                claimed_caps.insert(c.id.clone());
            }
            let upd = inst.as_ref().and_then(|p| self.updates_by_id.get(&p.id)).cloned();
            if let Ok(row) = make_row(
                PluginRowParts {
                    catalogEntry: Some(entry.clone()),
                    installedPlugin: inst,
                    capability: cap,
                    updateStatus: upd,
                },
                locale,
                is_macos_desktop,
            ) {
                result.push(row);
            }
        }

        let catalog_is_empty = self.loaded && self.catalog_error.is_none() && self.entries.is_empty();
        for cap in &self.capabilities {
            if catalog_is_empty || claimed_caps.contains(&cap.id) {
                continue;
            }
            let Some(inst) = installed_plugin_for_capability(cap, &installed_by_id).cloned() else {
                continue;
            };
            claimed_installed.insert(inst.id.clone());
            let upd = self.updates_by_id.get(&inst.id).cloned();
            if let Ok(row) = make_row(
                PluginRowParts {
                    catalogEntry: None,
                    installedPlugin: Some(inst),
                    capability: Some(cap.clone()),
                    updateStatus: upd,
                },
                locale,
                is_macos_desktop,
            ) {
                result.push(row);
            }
        }

        for inst in &self.installed {
            if claimed_installed.contains(&inst.id) {
                continue;
            }
            let upd = self.updates_by_id.get(&inst.id).cloned();
            if let Ok(row) = make_row(
                PluginRowParts {
                    catalogEntry: None,
                    installedPlugin: Some(inst.clone()),
                    capability: None,
                    updateStatus: upd,
                },
                locale,
                is_macos_desktop,
            ) {
                result.push(row);
            }
        }
        result
    }

    pub fn refresh_plugin_commands(&mut self, api: &dyn PluginsApi) {
        self.plugin_commands = api.list_plugin_commands().unwrap_or_default();
    }

    pub fn probe_support(&mut self, api: &dyn PluginsApi) {
        match api.list_plugins() {
            Ok(_) => self.unsupported = false,
            Err(err) if is_missing_route(&err) => {
                self.unsupported = true;
                self.entries.clear();
                self.clear_installed_snapshot();
            }
            Err(_) => self.unsupported = false,
        }
    }

    pub fn reconcile_plugins(&mut self, api: &dyn PluginsApi, mark_stale: bool, error_id: Option<&str>) {
        if mark_stale && self.loading {
            self.pending_force_refresh = true;
        }
        self.installed_read_generation += 1;
        let generation = self.installed_read_generation;
        match api.list_plugins() {
            Ok(installed) => {
                if generation != self.installed_read_generation {
                    return;
                }
                self.installed = installed;
                self.refresh_plugin_commands(api);
                if let Some(eid) = error_id {
                    self.clear_capability_reconcile_error(eid);
                }
                self.clear_resolved_capability_reconcile_errors();
                let mut catalog: Vec<CatalogEntry> = self
                    .entries
                    .iter()
                    .map(|e| CatalogEntry {
                        id: e.id.clone(),
                        version: e.version.clone(),
                        updateAvailable: e.updateAvailable,
                    })
                    .collect();
                let diverged = reconcile_catalog_versions(&mut catalog, &self.installed);
                for (entry, updated) in self.entries.iter_mut().zip(catalog.iter()) {
                    entry.updateAvailable = updated.updateAvailable;
                }
                if should_requeue_catalog(diverged, true) {
                    self.refresh(api, true);
                }
            }
            Err(err) => {
                if generation != self.installed_read_generation {
                    return;
                }
                if let Some(eid) = error_id {
                    self.capability_reconcile_errors.insert(eid.to_string());
                    self.row_errors.insert(eid.to_string(), plugin_error_message(&err));
                }
            }
        }
    }

    pub fn reconcile_capabilities(&mut self, api: &dyn PluginsApi) {
        if self.capabilities_unsupported {
            return;
        }
        if let Ok(caps) = api.list_capabilities() {
            self.capabilities = caps;
            self.capabilities_load_failed = false;
        }
    }

    pub fn apply_settled(&mut self, api: &dyn PluginsApi, id: &str, settled: CapabilityStatus) {
        self.upsert_capability_status(settled);
        self.reconcile_plugins(api, true, Some(id));
    }

    pub fn settle_from_server_event(&mut self, api: &dyn PluginsApi, id: &str) {
        if let Ok(status) = api.get_capability(id) {
            self.apply_settled(api, id, status);
        }
    }

    pub fn follow_and_settle(&mut self, api: &dyn PluginsApi, id: &str) {
        if let Ok(status) = api.get_capability(id) {
            if !status.install.running {
                self.apply_settled(api, id, status);
                self.refresh(api, true);
            }
        }
    }

    pub fn run(
        &mut self,
        api: &dyn PluginsApi,
        id: &str,
        action: &str,
        full_refresh: bool,
        task: impl FnOnce(&mut Self) -> Result<(), DaemonErrorLike>,
    ) -> bool {
        let key = busy_key(id, action);
        if self.busy.get(&key).copied().unwrap_or(false) {
            return false;
        }
        self.busy.insert(key.clone(), true);
        self.capability_reconcile_errors.remove(id);
        self.row_errors.remove(id);
        let result = task(self);
        self.busy.remove(&key);
        if let Err(err) = result {
            self.row_errors.insert(id.to_string(), plugin_error_message(&err));
            if is_plugin_catalog_changed(&err) {
                self.refresh(api, true);
            }
            return false;
        }
        if full_refresh {
            self.refresh(api, true);
        } else {
            self.reconcile_plugins(api, true, None);
        }
        true
    }

    pub fn refresh(&mut self, api: &dyn PluginsApi, force: bool) {
        if self.loading {
            if force {
                self.pending_force_refresh = true;
            }
            return;
        }
        if self.loaded && !force {
            return;
        }
        self.installed_read_generation += 1;
        self.loading = true;
        self.error = None;
        let marketplace_res = api.list_plugin_marketplace(self.marketplace_source.as_deref());
        let installed_res = api.list_plugins();
        let caps_res = api.list_capabilities();
        self.loading = false;
        if self.pending_force_refresh {
            self.pending_force_refresh = false;
            self.refresh(api, true);
            return;
        }
        if let Err(ref err) = marketplace_res {
            self.entries.clear();
            self.catalog_error = Some(plugin_error_message(err));
        }
        let installed_ok = installed_res.is_ok();
        match installed_res {
            Err(err) => {
                self.entries.clear();
                self.unsupported = is_missing_route(&err);
                self.error = if self.unsupported { None } else { Some(plugin_error_message(&err)) };
                if self.unsupported {
                    self.clear_installed_snapshot();
                    self.plugin_commands.clear();
                }
            }
            Ok(installed) => {
                self.installed = installed;
                self.loaded = true;
                self.unsupported = false;
                if let Ok(entries) = marketplace_res {
                    self.entries = entries;
                    self.catalog_error = None;
                }
                let mut catalog: Vec<CatalogEntry> = self
                    .entries
                    .iter()
                    .map(|e| CatalogEntry {
                        id: e.id.clone(),
                        version: e.version.clone(),
                        updateAvailable: e.updateAvailable,
                    })
                    .collect();
                let _ = reconcile_catalog_versions(&mut catalog, &self.installed);
                for (entry, updated) in self.entries.iter_mut().zip(catalog.iter()) {
                    entry.updateAvailable = updated.updateAvailable;
                }
                self.error = None;
                self.refresh_plugin_commands(api);
            }
        }
        match caps_res {
            Ok(caps) => {
                self.capabilities = caps;
                self.capabilities_unsupported = false;
                self.capabilities_load_failed = false;
            }
            Err(err) => {
                self.capabilities.clear();
                self.capabilities_unsupported = is_missing_route(&err);
                self.capabilities_load_failed = !self.capabilities_unsupported;
            }
        }
        if installed_ok {
            self.clear_resolved_capability_reconcile_errors();
            let missing_cap = self.capabilities.iter().find(|c| {
                if c.state != "ready" {
                    return false;
                }
                let pid = c.pluginId.as_deref().unwrap_or(&c.id);
                !self.installed.iter().any(|p| p.id == pid)
            });
            if let Some(cap) = missing_cap.map(|c| c.id.clone()) {
                self.reconcile_plugins(api, false, Some(&cap));
            }
        }
    }

    pub fn load_plugin_capabilities(
        &self,
        api: &dyn PluginsApi,
        row: &PluginViewModel,
        source_view: &str,
        locale: &str,
    ) -> Result<Value, DaemonErrorLike> {
        if !plugin_uses_installed_capabilities(row, source_view) {
            if let Some(ref entry) = row.catalogEntry {
                return api.preview_plugin(
                    &entry.id,
                    entry.version.as_deref(),
                    entry.sha256sum.as_deref(),
                    self.marketplace_source.as_deref(),
                    locale,
                );
            }
        }
        if let Some(ref installed) = row.installedPlugin {
            return api.get_plugin_info(&installed.id, locale);
        }
        if let Some(ref entry) = row.catalogEntry {
            return api.preview_plugin(
                &entry.id,
                entry.version.as_deref(),
                entry.sha256sum.as_deref(),
                self.marketplace_source.as_deref(),
                locale,
            );
        }
        Ok(serde_json::json!({ "skills": [], "mcpServers": [] }))
    }

    pub fn install_entry(&mut self, api: &dyn PluginsApi, entry_id: &str) -> &'static str {
        let Some(entry) = self.entries.iter().find(|e| e.id == entry_id).cloned() else {
            return "failed";
        };
        if let Some(cap_id) = entry.capabilityId {
            return self.setup_capability(api, &cap_id, false);
        }
        let source = self.marketplace_source.clone();
        let ok = self.run(api, &entry.id, "install", true, |state| {
            let installed = api.install_plugin(
                &entry.id,
                entry.version.as_deref(),
                entry.sha256sum.as_deref(),
                source.as_deref(),
            )?;
            apply_installed_locally(&mut state.installed, installed);
            Ok(())
        });
        if ok { "installed" } else { "failed" }
    }

    pub fn setup_capability(&mut self, api: &dyn PluginsApi, id: &str, stop_running_processes: bool) -> &'static str {
        let mut outcome = "failed";
        let ok = self.run(api, id, "install", true, |state| {
            if let Err(err) = api.install_capability(id, stop_running_processes) {
                if err.api_code != Some(40924) {
                    return Err(err);
                }
            }
            if let Ok(settled) = api.get_capability(id) {
                state.apply_settled(api, id, settled.clone());
                if settled.install.confirmationRequired.as_deref() == Some("stop-processes") && !stop_running_processes {
                    outcome = "cancelled";
                    return Ok(());
                }
                if let Some(err_msg) = settled.install.error {
                    return Err(DaemonErrorLike { message: err_msg, ..Default::default() });
                }
                outcome = "installed";
            }
            Ok(())
        });
        if ok { outcome } else { "failed" }
    }

    pub fn refresh_capability(&mut self, api: &dyn PluginsApi, id: &str) -> Option<CapabilityStatus> {
        if self.capabilities_unsupported {
            return None;
        }
        let gen = self.capability_read_generations.get(id).copied().unwrap_or(0) + 1;
        self.capability_read_generations.insert(id.to_string(), gen);
        let status = api.get_capability(id).ok()?;
        if self.capability_read_generations.get(id).copied() != Some(gen) {
            return None;
        }
        self.upsert_capability_status(status.clone());
        Some(status)
    }

    pub fn request_capability_permissions(&mut self, api: &dyn PluginsApi, id: &str) -> (Option<CapabilityStatus>, bool) {
        let gen = self.capability_read_generations.get(id).copied().unwrap_or(0) + 1;
        self.capability_read_generations.insert(id.to_string(), gen);
        match api.request_capability_permissions(id) {
            Ok(status) => {
                if self.capability_read_generations.get(id).copied() == Some(gen) {
                    self.upsert_capability_status(status.clone());
                }
                (Some(status), false)
            }
            Err(err) => {
                if is_capability_permission_interruption(&err.message, false, err.is_network, err.is_network && err.network_status.is_none()) {
                    let refreshed = self
                        .refresh_capability(api, id)
                        .or_else(|| self.capabilities.iter().find(|c| c.id == id).cloned());
                    (refreshed, false)
                } else {
                    (None, true)
                }
            }
        }
    }

    pub fn reset_for_tests(&mut self) {
        *self = Self::new();
    }
}

pub trait PluginsApi {
    fn list_plugin_marketplace(&self, source: Option<&str>) -> Result<Vec<MarketplaceEntry>, DaemonErrorLike>;
    fn list_plugins(&self) -> Result<Vec<PluginSummary>, DaemonErrorLike>;
    fn list_capabilities(&self) -> Result<Vec<CapabilityStatus>, DaemonErrorLike>;
    fn list_plugin_commands(&self) -> Result<Vec<Value>, DaemonErrorLike>;
    fn get_capability(&self, id: &str) -> Result<CapabilityStatus, DaemonErrorLike>;
    fn install_capability(&self, id: &str, stop_running_processes: bool) -> Result<(), DaemonErrorLike>;
    fn request_capability_permissions(&self, id: &str) -> Result<CapabilityStatus, DaemonErrorLike>;
    fn preview_plugin(
        &self,
        marketplace_id: &str,
        expected_version: Option<&str>,
        expected_sha256: Option<&str>,
        marketplace_source: Option<&str>,
        locale: &str,
    ) -> Result<Value, DaemonErrorLike>;
    fn get_plugin_info(&self, id: &str, locale: &str) -> Result<Value, DaemonErrorLike>;
    fn install_plugin(
        &self,
        marketplace_id: &str,
        expected_version: Option<&str>,
        expected_sha256: Option<&str>,
        marketplace_source: Option<&str>,
    ) -> Result<PluginSummary, DaemonErrorLike>;
}

#[derive(Default)]
pub struct DesktopPluginsApi;

fn plugin_api_error(message: String) -> DaemonErrorLike {
    let api_code = message.strip_prefix("api code ").and_then(|rest| rest.split_once(':')).and_then(|(code, _)| code.parse().ok());
    let network_status = message.strip_prefix("HTTP ").and_then(|rest| rest.split_whitespace().next()).and_then(|status| status.parse().ok());
    let is_network = network_status.is_some() || message.starts_with("connect ") || message.starts_with("read:") || message.starts_with("write:");
    DaemonErrorLike { api_code, network_status, message, details: None, is_network }
}

fn plugin_string(value: &Value, key: &str) -> Option<String> { value.get(key).and_then(Value::as_str).map(str::to_string) }

fn plugin_summary_from_value(value: &Value) -> Result<PluginSummary, DaemonErrorLike> {
    Ok(PluginSummary { id: plugin_string(value, "id").ok_or_else(|| plugin_api_error("plugin requires id".into()))?,
        catalogId: plugin_string(value, "catalogId"), origin: plugin_string(value, "origin").unwrap_or_default(), version: plugin_string(value, "version"),
        enabled: value.get("enabled").and_then(Value::as_bool).unwrap_or(false), originalSource: plugin_string(value, "originalSource"),
        displayName: plugin_string(value, "displayName"), description: plugin_string(value, "description"), shortDescription: plugin_string(value, "shortDescription"),
        longDescription: plugin_string(value, "longDescription"), installedAt: plugin_string(value, "installedAt"), source: plugin_string(value, "source").unwrap_or_default(),
        hookCount: value.get("hookCount").and_then(Value::as_f64).unwrap_or(0.0), commandCount: value.get("commandCount").and_then(Value::as_f64).unwrap_or(0.0),
        managed: value.get("managed").and_then(Value::as_bool).unwrap_or(false), github: value.get("github").filter(|github| github.is_object()).map(|github| AppPluginGithubMetadata {
            owner: plugin_string(github, "owner").unwrap_or_default(), repo: plugin_string(github, "repo").unwrap_or_default(),
            r#ref: github.get("ref").cloned().unwrap_or(Value::Null), installedSha: plugin_string(github, "installedSha").unwrap_or_default(),
        }) })
}

fn capability_from_value(value: &Value) -> Result<CapabilityStatus, DaemonErrorLike> {
    let install = &value["install"];
    Ok(CapabilityStatus { id: plugin_string(value, "id").ok_or_else(|| plugin_api_error("capability requires id".into()))?,
        pluginId: plugin_string(value, "pluginId"), displayName: plugin_string(value, "displayName").unwrap_or_default(),
        description: plugin_string(value, "description").unwrap_or_default(), supported: value.get("supported").and_then(Value::as_bool).unwrap_or(false),
        state: plugin_string(value, "state").unwrap_or_default(), version: plugin_string(value, "version"),
        steps: value.get("steps").and_then(Value::as_array).into_iter().flatten().map(|step| CapabilityStep {
            id: plugin_string(step, "id").unwrap_or_default(), state: plugin_string(step, "state").unwrap_or_default(), detail: plugin_string(step, "detail"),
            optional: step.get("optional").and_then(Value::as_bool),
        }).collect(),
        install: CapabilityInstall { running: install.get("running").and_then(Value::as_bool).unwrap_or(false), step: plugin_string(install, "step"),
            percent: install.get("percent").and_then(Value::as_f64), error: plugin_string(install, "error"), note: plugin_string(install, "note"), confirmationRequired: plugin_string(install, "confirmationRequired") } })
}

fn marketplace_from_value(value: &Value) -> Result<MarketplaceEntry, DaemonErrorLike> {
    Ok(MarketplaceEntry { id: plugin_string(value, "id").ok_or_else(|| plugin_api_error("marketplace entry requires id".into()))?,
        tier: plugin_string(value, "tier"), displayName: plugin_string(value, "displayName").unwrap_or_default(), homepage: plugin_string(value, "homepage").unwrap_or_default(),
        source: plugin_string(value, "source").unwrap_or_default(), description: plugin_string(value, "description"), shortDescription: plugin_string(value, "shortDescription"),
        longDescription: plugin_string(value, "longDescription"), version: plugin_string(value, "version"), sha256sum: plugin_string(value, "sha256sum"),
        capabilityId: plugin_string(value, "capabilityId"), updateAvailable: value.get("updateAvailable").and_then(Value::as_bool), iconUrl: plugin_string(value, "iconUrl"),
        defaultLocale: plugin_string(value, "defaultLocale"), locale: value.get("locale").and_then(Value::as_object).map(|map| map.iter().map(|(key, value)| (key.clone(), value.clone())).collect()).unwrap_or_default(),
        platforms: value.get("platforms").and_then(Value::as_array).map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect()),
        distribution: value.get("distribution").filter(|value| value.is_object()).map(|distribution| MarketplaceDistribution {
            category: plugin_string(distribution, "category"), region: plugin_string(distribution, "region"),
            defaultInstall: distribution.get("defaultInstall").and_then(Value::as_bool), weight: distribution.get("weight").and_then(Value::as_f64),
        }) })
}

fn plugin_marketplace_input(marketplace_id: &str, expected_version: Option<&str>, expected_sha256: Option<&str>, marketplace_source: Option<&str>) -> Value {
    let mut input = serde_json::json!({ "marketplaceId": marketplace_id });
    for (key, value) in [("expectedVersion", expected_version), ("expectedSha256", expected_sha256), ("marketplaceSource", marketplace_source)] {
        if let Some(value) = value { input[key] = Value::String(value.to_string()); }
    }
    input
}

impl DesktopPluginsApi {
    fn call(&self, method: &str, params: Value) -> Result<Value, DaemonErrorLike> {
        crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| api.call(method, &params)).map_err(plugin_api_error)
    }
    fn list<T>(&self, method: &str, params: Value, map: fn(&Value) -> Result<T, DaemonErrorLike>) -> Result<Vec<T>, DaemonErrorLike> {
        self.call(method, params)?.as_array().ok_or_else(|| plugin_api_error(format!("{method}: expected array")))?.iter().map(map).collect()
    }
}

impl PluginsApi for DesktopPluginsApi {
    fn list_plugin_marketplace(&self, source: Option<&str>) -> Result<Vec<MarketplaceEntry>, DaemonErrorLike> { self.list("listPluginMarketplace", serde_json::json!([source]), marketplace_from_value) }
    fn list_plugins(&self) -> Result<Vec<PluginSummary>, DaemonErrorLike> { self.list("listPlugins", serde_json::json!([]), plugin_summary_from_value) }
    fn list_capabilities(&self) -> Result<Vec<CapabilityStatus>, DaemonErrorLike> { self.list("listCapabilities", serde_json::json!([]), capability_from_value) }
    fn list_plugin_commands(&self) -> Result<Vec<Value>, DaemonErrorLike> { self.call("listPluginCommands", serde_json::json!([]))?.as_array().cloned().ok_or_else(|| plugin_api_error("listPluginCommands: expected array".into())) }
    fn get_capability(&self, id: &str) -> Result<CapabilityStatus, DaemonErrorLike> { capability_from_value(&self.call("getCapability", serde_json::json!([id]))?) }
    fn install_capability(&self, id: &str, stop_running_processes: bool) -> Result<(), DaemonErrorLike> { self.call("installCapability", serde_json::json!([id, { "stopRunningProcesses": stop_running_processes }])).map(|_| ()) }
    fn request_capability_permissions(&self, id: &str) -> Result<CapabilityStatus, DaemonErrorLike> { capability_from_value(&self.call("requestCapabilityPermissions", serde_json::json!([id]))?) }
    fn preview_plugin(&self, marketplace_id: &str, expected_version: Option<&str>, expected_sha256: Option<&str>, marketplace_source: Option<&str>, locale: &str) -> Result<Value, DaemonErrorLike> {
        let mut input = plugin_marketplace_input(marketplace_id, expected_version, expected_sha256, marketplace_source);
        input["locale"] = Value::String(locale.to_string());
        self.call("previewPlugin", serde_json::json!([input]))
    }
    fn get_plugin_info(&self, id: &str, locale: &str) -> Result<Value, DaemonErrorLike> { self.call("getPluginInfo", serde_json::json!([id, locale])) }
    fn install_plugin(&self, marketplace_id: &str, expected_version: Option<&str>, expected_sha256: Option<&str>, marketplace_source: Option<&str>) -> Result<PluginSummary, DaemonErrorLike> {
        let input = plugin_marketplace_input(marketplace_id, expected_version, expected_sha256, marketplace_source);
        plugin_summary_from_value(&self.call("installPlugin", serde_json::json!([input]))?)
    }
}

pub fn use_plugins() -> PluginsShelfState {
    PluginsShelfState::new()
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
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn plugin_marketplace_requests_omit_absent_optional_fields() {
        assert_eq!(plugin_marketplace_input("tool", None, None, None), json!({ "marketplaceId": "tool" }));
        assert_eq!(plugin_marketplace_input("tool", Some(""), Some("digest"), Some("local")),
            json!({ "marketplaceId": "tool", "expectedVersion": "", "expectedSha256": "digest", "marketplaceSource": "local" }));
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
        assert_eq!(installed_plugin_for_catalog_entry("p1", &by_catalog, &by_id).map(|p| p.id.as_str()), None, "found by id but its catalogId disagrees with the entry id");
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

    #[core::prelude::v1::test]
    fn resolves_localized_names_and_descriptions() {
        let mut locale = std::collections::BTreeMap::new();
        locale.insert("en".to_string(), json!({ "displayName": "Web Bridge", "shortDescription": "Short EN" }));
        locale.insert("zh-CN".to_string(), json!({ "displayName": "网页桥接", "longDescription": "长描述" }));
        let entry = MarketplaceEntry {
            id: "kimi-webbridge".into(),
            displayName: "Default name".into(),
            shortDescription: Some("Top short".into()),
            longDescription: Some("Top long".into()),
            description: Some("Top description".into()),
            tier: Some("official".into()),
            defaultLocale: Some("en".into()),
            locale: locale.into_iter().collect(),
            ..Default::default()
        };
        assert_eq!(find_locale_block(&entry, Some("zh-CN")).and_then(|b| b.get("displayName").cloned()), Some(json!("网页桥接")));
        assert!(find_locale_block(&entry, Some("zh")).is_some(), "base tag falls back into the default-locale recursion");
        assert!(find_locale_block(&entry, Some("")).is_none());
        assert!(find_locale_block(&entry, None).is_none());

        assert_eq!(localized_display_name(&entry, "zh-CN"), "网页桥接");
        assert_eq!(localized_display_name(&entry, "en"), "Web Bridge");
        assert_eq!(localized_display_name(&entry, "ja"), "Web Bridge", "unknown locale falls back to the default-locale block");
        assert_eq!(short_description(Some(&entry), "zh-CN"), Some("Short EN".to_string()));
        assert_eq!(long_description(Some(&entry), "zh-CN"), Some("长描述".to_string()));
        assert_eq!(long_description(Some(&entry), "ja"), Some("Top long".to_string()));
        assert_eq!(short_description(None, "en"), None);
        assert!(is_official(&entry));

        let mut unofficial = entry.clone();
        unofficial.tier = Some("community".into());
        assert!(!is_official(&unofficial));
        let mut distributed = entry.clone();
        distributed.tier = Some("official".into());
        distributed.distribution = Some(MarketplaceDistribution { category: Some("community".into()), ..Default::default() });
        assert!(!is_official(&distributed), "distribution category wins over tier");
    }

    #[core::prelude::v1::test]
    fn builds_rows_from_parts() {
        let capability = CapabilityStatus {
            id: "kimi-webbridge".into(),
            displayName: "Web Bridge".into(),
            supported: true,
            state: "ready".into(),
            steps: vec![
                CapabilityStep { id: "daemon".into(), state: "ok".into(), ..Default::default() },
                CapabilityStep { id: "skill".into(), state: "ok".into(), ..Default::default() },
                CapabilityStep { id: "extension".into(), state: "missing".into(), ..Default::default() },
            ],
            ..Default::default()
        };
        let entry = MarketplaceEntry {
            id: "kimi-webbridge".into(),
            capabilityId: Some("kimi-webbridge".into()),
            displayName: "Web Bridge".into(),
            platforms: Some(vec!["cloud".into()]),
            ..Default::default()
        };
        let row = make_row(
            PluginRowParts { catalogEntry: Some(entry.clone()), capability: Some(capability.clone()), ..Default::default() },
            "en",
            false,
        )
        .unwrap();
        assert_eq!(row.id, "kimi-webbridge");
        assert_eq!(row.installId, "kimi-webbridge");
        assert!(row.capabilityRequired);
        assert!(!row.capabilityUnavailable);
        assert!(row.cloudOnly);
        assert!(!row.official, "an entry without tier or distribution category is not official");
        assert_eq!(row.displayName, "Web Bridge");
        assert_eq!(row.shortDescription, "-");
        assert_eq!(row.longDescription, None);
        assert!(make_row(PluginRowParts::default(), "en", false).is_err());

        let installed = summary("kimi-webbridge", Some("kimi-webbridge"), "marketplace");
        let mut installed = installed;
        installed.displayName = Some("Installed".into());
        let row = make_row(
            PluginRowParts { installedPlugin: Some(installed), capability: Some(capability.clone()), ..Default::default() },
            "en",
            false,
        )
        .unwrap();
        assert_eq!(row.id, "kimi-webbridge");
        assert!(!row.capabilityUnavailable);
        assert!(!row.cloudOnly);
        assert!(row.official, "capability-only rows are official");

        let state = PluginListState::default();
        assert!(is_web_bridge_extension_disconnected(&row, &state));
        let mut ok = capability.clone();
        ok.steps[2].state = "ok".into();
        let ok_row = PluginRowParts { installedPlugin: row.installedPlugin.clone(), capability: Some(ok), ..Default::default() };
        assert!(!is_web_bridge_extension_disconnected(&make_row(ok_row, "en", false).unwrap(), &state));

        let kimi_cu = CapabilityStatus {
            id: "kimi-cu".into(),
            pluginId: Some("kimi-cu".into()),
            displayName: "KimiCU".into(),
            supported: true,
            steps: vec![
                CapabilityStep { id: "permissions.accessibility".into(), state: "ok".into(), ..Default::default() },
                CapabilityStep { id: "permissions.screenRecording".into(), state: "missing".into(), ..Default::default() },
            ],
            ..Default::default()
        };
        let cu_row = make_row(
            PluginRowParts { installedPlugin: Some(row.installedPlugin.clone().unwrap()), capability: Some(kimi_cu.clone()), ..Default::default() },
            "en",
            true,
        )
        .unwrap();
        assert!(is_kimi_cu_mac_capability(&cu_row, true));
        assert!(!is_kimi_cu_mac_capability(&cu_row, false));
        let snapshot = read_kimi_cu_permissions(&cu_row);
        assert!(snapshot.accessibility);
        assert!(!snapshot.screenRecording);
        assert!(!snapshot.granted);
        assert!(!is_kimi_cu_permission_missing(&cu_row, true, &state), "app/service steps are missing");
    }

    #[core::prelude::v1::test]
    fn ranks_and_groups_installed_rows() {
        let state = PluginListState { loaded: true, ..Default::default() };
        let mut custom_row = make_row(
            PluginRowParts { installedPlugin: Some(summary("p1", None, "custom")), ..Default::default() },
            "en",
            false,
        )
        .unwrap();
        custom_row.installedPlugin.as_mut().unwrap().installedAt = Some("2026-01-02T03:04:05Z".into());
        let mut market_row = make_row(
            PluginRowParts {
                installedPlugin: Some(summary("p2", Some("cat"), "marketplace")),
                catalogEntry: Some(MarketplaceEntry { id: "cat".into(), ..Default::default() }),
                ..Default::default()
            },
            "en",
            false,
        )
        .unwrap();
        market_row.installedPlugin.as_mut().unwrap().installedAt = Some("2025-12-01T00:00:00Z".into());
        assert_eq!(installed_group(&custom_row, &state), "custom");
        assert_eq!(installed_group(&market_row, &state), "marketplace");
        assert!(compare_installed_rows(&market_row, &custom_row, &state).is_lt(), "marketplace rows sort first");
        let unknown = make_row(
            PluginRowParts { installedPlugin: Some(summary("p3", None, "unknown")), ..Default::default() },
            "en",
            true,
        )
        .unwrap();
        assert_eq!(installed_group(&unknown, &state), "custom", "unknown origin without catalog entry is custom");
        let failed_state = PluginListState { loaded: true, error: Some("boom".into()), ..Default::default() };
        let with_entry = make_row(
            PluginRowParts {
                installedPlugin: Some(summary("p4", Some("cat"), "unknown")),
                catalogEntry: Some(MarketplaceEntry { id: "cat".into(), ..Default::default() }),
                ..Default::default()
            },
            "en",
            false,
        )
        .unwrap();
        assert_eq!(installed_group(&with_entry, &failed_state), "custom", "catalog errors force custom");

        assert_eq!(installed_timestamp(&market_row), parse_iso_millis("2025-12-01T00:00:00Z"));
        assert!(installed_timestamp(&market_row).is_some());
        assert_eq!(parse_iso_millis("not a date"), None);
        assert_eq!(parse_iso_millis("2026-13-01"), None);
        assert_eq!(
            parse_iso_millis("1970-01-01T00:00:01Z"),
            Some(1000.0)
        );
        assert_eq!(
            parse_iso_millis("1970-01-01T01:00:00+01:00"),
            Some(0.0)
        );
        let mut same_time = custom_row.clone();
        same_time.installedPlugin.as_mut().unwrap().installedAt = Some("2025-12-01T00:00:00Z".into());
        assert_eq!(compare_installed_rows(&market_row, &same_time, &state), std::cmp::Ordering::Less, "ties fall back to id");

        assert!(plugin_uses_installed_capabilities(&market_row, "installed"));
        assert!(!plugin_uses_installed_capabilities(&market_row, "marketplace"), "an unknown catalog version does not match");
        let mut equal = market_row.clone();
        equal.catalogEntry.as_mut().unwrap().version = Some("1.0.0".into());
        assert!(plugin_uses_installed_capabilities(&equal, "marketplace"), "equal versions use installed data");
        let mut newer = market_row.clone();
        newer.catalogEntry.as_mut().unwrap().version = Some("9.9.9".into());
        assert!(!plugin_uses_installed_capabilities(&newer, "marketplace"));

        assert!(can_update_custom_plugin(&{
            let mut row = custom_row.clone();
            row.updateStatus = Some(UpdateStatus { updateAvailable: Some(true) });
            row.installedPlugin.as_mut().unwrap().originalSource = Some(" https://github.com/x/y ".into());
            row
        }));
        assert!(!can_update_custom_plugin(&custom_row));

        let by_id = std::collections::HashMap::from([
            ("p1".to_string(), summary("p1", None, "marketplace")),
            ("kimi-webbridge".to_string(), summary("kimi-webbridge", None, "custom")),
        ]);
        let capability = CapabilityStatus { id: "kimi-webbridge".into(), ..Default::default() };
        assert!(installed_plugin_for_capability(&capability, &by_id).is_none(), "custom webbridge is skipped");
        let capability = CapabilityStatus { id: "cap".into(), pluginId: Some("p1".into()), ..Default::default() };
        assert_eq!(installed_plugin_for_capability(&capability, &by_id).map(|p| p.id.as_str()), Some("p1"));
    }

    #[core::prelude::v1::test]
    fn applies_local_install_remove_and_permission_interruption_rules() {
        let mut p1_v1 = summary("p1", None, "marketplace");
        p1_v1.version = Some("1.0.0".into());
        let mut p1_v2 = summary("p1", None, "marketplace");
        p1_v2.version = Some("1.1.0".into());
        let mut p2 = summary("p2", None, "custom");
        p2.version = Some("2.0.0".into());
        let mut installed = vec![p1_v1];
        apply_installed_locally(&mut installed, p1_v2);
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].version.as_deref(), Some("1.1.0"));
        apply_installed_locally(&mut installed, p2);
        assert_eq!(installed.len(), 2);
        apply_remove_locally(&mut installed, "p1");
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].id, "p2");

        assert!(is_capability_permission_interruption("command timed out after 30s", false, false, false));
        assert!(is_capability_permission_interruption("aborted", true, false, false));
        assert!(is_capability_permission_interruption("net", false, true, false));
        assert!(!is_capability_permission_interruption("http 500", false, true, true));
        assert!(!is_capability_permission_interruption("bad input", false, false, false));
    }
}

pub fn on_settle_once(
    listeners: &mut Vec<(String, u64)>,
    id: &str,
    token: u64,
) {
    listeners.push((id.to_string(), token));
}

pub fn dispose(listeners: &mut Vec<(String, u64)>, token: u64) {
    listeners.retain(|(_, t)| *t != token);
}

pub fn await_capability_settle(
    timeout_ms: u64,
    elapsed_ms: u64,
    running: bool,
) -> &'static str {
    if !running {
        "settled"
    } else if elapsed_ms >= timeout_ms {
        "timeout"
    } else {
        "waiting"
    }
}

pub fn error_message(message: &str, details: Option<&str>) -> String {
    if let Some(d) = details.filter(|s| !s.is_empty()) {
        if !message.contains(d) {
            return format!("{message} — {d}");
        }
    }
    message.to_string()
}

pub fn locale(preferred: Option<&str>) -> &'static str {
    match preferred {
        Some(tag) if tag.to_ascii_lowercase().starts_with("zh") => "zh",
        _ => "en",
    }
}
