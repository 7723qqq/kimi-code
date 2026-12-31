//! Port of `packages/product/src/client-configs/node/upgrade-policy.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;
use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/product/src/client-configs/node/upgrade-policy.ts";
pub const TS_LINES: usize = 66;
pub const CLIENT_UPGRADE_POLICY_CONFIG_NAME: &str = "client_upgrade_policy";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientUpgradeChannelPolicy {
    pub cli_min_version: Option<String>,
    pub desktop_min_version: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientUpgradePolicy {
    pub cli_min_version: Option<String>,
    pub desktop_min_version: Option<String>,
    pub channels: BTreeMap<String, ClientUpgradeChannelPolicy>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Vec<String>,
}

fn parse_semver(value: &str) -> Option<SemVer> {
    let trimmed = value.trim();
    let body = trimmed.strip_prefix('v').or_else(|| trimmed.strip_prefix('=')).unwrap_or(trimmed);
    if body.is_empty() || body != trimmed.trim_start_matches(['v', '=']) {
        return None;
    }
    let (core_and_pre, build) = match body.split_once('+') {
        Some((a, b)) => (a, Some(b)),
        None => (body, None),
    };
    if let Some(build) = build {
        if build.is_empty() || build.split('.').any(|id| id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
            return None;
        }
    }
    let (core, pre) = match core_and_pre.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (core_and_pre, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty() || (p.len() > 1 && p.starts_with('0')) || !p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let major = parts[0].parse().ok()?;
    let minor = parts[1].parse().ok()?;
    let patch = parts[2].parse().ok()?;
    let mut prerelease = vec![];
    if let Some(pre) = pre {
        if pre.is_empty() { return None; }
        for id in pre.split('.') {
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') { return None; }
            if id.chars().all(|c| c.is_ascii_digit()) && id.len() > 1 && id.starts_with('0') { return None; }
            prerelease.push(id.to_string());
        }
    }
    Some(SemVer { major, minor, patch, prerelease })
}

pub fn valid_version(value: &str) -> Option<String> {
    let parsed = parse_semver(value)?;
    let mut out = format!("{}.{}.{}", parsed.major, parsed.minor, parsed.patch);
    if !parsed.prerelease.is_empty() {
        out.push('-');
        out.push_str(&parsed.prerelease.join("."));
    }
    Some(out)
}

fn compare_ident(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let an = a.chars().all(|c| c.is_ascii_digit());
    let bn = b.chars().all(|c| c.is_ascii_digit());
    match (an, bn) {
        (true, true) => a.len().cmp(&b.len()).then_with(|| a.cmp(b)),
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.cmp(b),
    }
}

fn compare_semver(a: &SemVer, b: &SemVer) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    (a.major, a.minor, a.patch).cmp(&(b.major, b.minor, b.patch)).then_with(|| {
        match (a.prerelease.is_empty(), b.prerelease.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (x, y) in a.prerelease.iter().zip(b.prerelease.iter()) {
                    let ord = compare_ident(x, y);
                    if ord != Ordering::Equal { return ord; }
                }
                a.prerelease.len().cmp(&b.prerelease.len())
            }
        }
    })
}

fn minimum_version(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    if text.trim().is_empty() { return None; }
    valid_version(text)
}

fn parse_channel_policy(raw: &Value) -> ClientUpgradeChannelPolicy {
    let record = raw.as_object();
    ClientUpgradeChannelPolicy {
        cli_min_version: record.and_then(|r| minimum_version(r.get("cli_min_version"))),
        desktop_min_version: record.and_then(|r| minimum_version(r.get("desktop_min_version"))),
    }
}

pub fn transform_client_upgrade_policy(raw: &Value) -> ClientUpgradePolicy {
    let record = raw.as_object();
    let mut channels = BTreeMap::new();
    if let Some(raw_channels) = record.and_then(|r| r.get("channels")).and_then(Value::as_object) {
        for (channel, value) in raw_channels {
            if value.is_object() {
                channels.insert(channel.clone(), parse_channel_policy(value));
            }
        }
    }
    let top = parse_channel_policy(raw);
    ClientUpgradePolicy { cli_min_version: top.cli_min_version, desktop_min_version: top.desktop_min_version, channels }
}

pub fn resolve_upgrade_minimum_version(policy: &ClientUpgradePolicy, client: &str, channel: &str) -> Option<String> {
    let get = |p: &ClientUpgradeChannelPolicy| {
        if client == "cli" { p.cli_min_version.clone() } else { p.desktop_min_version.clone() }
    };
    if channel == "latest" || channel == "canary" {
        return if client == "cli" { policy.cli_min_version.clone() } else { policy.desktop_min_version.clone() };
    }
    policy.channels.get(channel).and_then(get)
}

pub fn is_upgrade_required(current_version: &str, minimum_version: Option<&str>) -> bool {
    let Some(minimum_version) = minimum_version else { return false; };
    let (Some(current), Some(minimum)) = (parse_semver(current_version), parse_semver(minimum_version)) else { return false; };
    compare_semver(&current, &minimum) == std::cmp::Ordering::Less
}

fn is_record(value: &serde_json::Value) -> bool {
    value.is_object()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn transforms_policy_and_compares_semver() {
        let policy = transform_client_upgrade_policy(&json!({
            "cli_min_version": " 1.2.3 ",
            "desktop_min_version": "bad",
            "channels": {
                "beta": {"cli_min_version": "2.0.0-beta.2", "desktop_min_version": "not-a-version"},
                "ignored": "x"
            }
        }));
        assert_eq!(policy.cli_min_version.as_deref(), Some("1.2.3"));
        assert!(policy.desktop_min_version.is_none());
        assert_eq!(policy.channels.len(), 1);
        assert_eq!(policy.channels["beta"].cli_min_version.as_deref(), Some("2.0.0-beta.2"));
        assert_eq!(resolve_upgrade_minimum_version(&policy, "cli", "latest").as_deref(), Some("1.2.3"));
        assert_eq!(resolve_upgrade_minimum_version(&policy, "desktop", "latest"), None);
        assert_eq!(resolve_upgrade_minimum_version(&policy, "cli", "beta").as_deref(), Some("2.0.0-beta.2"));
        assert_eq!(resolve_upgrade_minimum_version(&policy, "desktop", "beta"), None);
        assert_eq!(resolve_upgrade_minimum_version(&policy, "cli", "missing"), None);
        assert!(is_upgrade_required("1.2.3", Some("1.2.4")));
        assert!(!is_upgrade_required("1.2.4", Some("1.2.4")));
        assert!(is_upgrade_required("1.0.0-alpha", Some("1.0.0-alpha.1")));
        assert!(is_upgrade_required("1.0.0-1", Some("1.0.0-alpha")));
        assert!(!is_upgrade_required("1.0.0", Some("1.0.0-rc.1")));
        assert!(!is_upgrade_required("bad", Some("1.0.0")));
        assert!(!is_upgrade_required("1.0.0", None));
        assert_eq!(valid_version("v1.2.3+build.5").as_deref(), Some("1.2.3"));
        assert_eq!(valid_version("01.2.3"), None);
    }
}