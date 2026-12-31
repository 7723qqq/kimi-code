//! Port of `packages/app-core/src/lib/defaultTools.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::AppToolsConfig;

pub const TS_SOURCE: &str = "packages/app-core/src/lib/defaultTools.ts";
pub const TS_LINES: usize = 54;

pub const TS_FUNCTIONS: &[&str] = &[
    "isDefaultToolEnabled",
    "setDefaultToolEnabled",
    "rebaseDefaultToolsConfig",
];

pub const TOWER_MODE_TOOL_NAMES: &[&str] = &["TowerExec"];

fn sorted_unique(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        if !out.iter().any(|existing| existing == value) {
            out.push(value.clone());
        }
    }
    out.sort_by(|left, right| {
        left.to_lowercase()
            .cmp(&right.to_lowercase())
            .then_with(|| left.cmp(right))
    });
    out
}

pub fn is_default_tool_enabled(config: Option<&AppToolsConfig>, name: &str) -> bool {
    let Some(config) = config else {
        return true;
    };
    let allowed = match config.enabled.as_ref() {
        None => true,
        Some(enabled) => enabled.is_empty() || enabled.iter().any(|entry| entry == name),
    };
    allowed
        && !config
            .disabled
            .as_ref()
            .is_some_and(|disabled| disabled.iter().any(|entry| entry == name))
}

pub fn set_default_tool_enabled(
    config: Option<&AppToolsConfig>,
    name: &str,
    enabled: bool,
) -> AppToolsConfig {
    let allowlist = config.and_then(|config| config.enabled.as_ref());
    let next_enabled = match allowlist {
        None => None,
        Some(allowlist) => {
            if enabled && !allowlist.is_empty() {
                let mut values = allowlist.clone();
                values.push(name.to_string());
                Some(sorted_unique(&values))
            } else {
                Some(sorted_unique(allowlist))
            }
        }
    };
    let disabled = config
        .and_then(|config| config.disabled.clone())
        .unwrap_or_default();
    let next_disabled = if enabled {
        sorted_unique(
            &disabled
                .into_iter()
                .filter(|candidate| candidate != name)
                .collect::<Vec<_>>(),
        )
    } else {
        let mut values = disabled;
        values.push(name.to_string());
        sorted_unique(&values)
    };
    AppToolsConfig { enabled: next_enabled, disabled: Some(next_disabled) }
}

pub fn rebase_default_tools_config(
    base: Option<&AppToolsConfig>,
    draft: &AppToolsConfig,
    next: Option<&AppToolsConfig>,
) -> AppToolsConfig {
    let mut candidates: Vec<String> = Vec::new();
    let mut push = |values: &[String]| {
        for value in values {
            if !candidates.contains(value) {
                candidates.push(value.clone());
            }
        }
    };
    if let Some(base) = base {
        push(base.enabled.as_deref().unwrap_or(&[]));
        push(base.disabled.as_deref().unwrap_or(&[]));
    }
    push(draft.enabled.as_deref().unwrap_or(&[]));
    push(draft.disabled.as_deref().unwrap_or(&[]));
    let mut rebased = AppToolsConfig {
        enabled: next.and_then(|next| next.enabled.clone()),
        disabled: next.and_then(|next| next.disabled.clone()),
    };
    for name in candidates {
        if is_default_tool_enabled(base, &name) == is_default_tool_enabled(Some(draft), &name) {
            continue;
        }
        rebased = set_default_tool_enabled(Some(&rebased), &name, is_default_tool_enabled(Some(draft), &name));
    }
    rebased
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(enabled: Option<&[&str]>, disabled: Option<&[&str]>) -> AppToolsConfig {
        AppToolsConfig {
            enabled: enabled.map(|v| v.iter().map(|s| s.to_string()).collect()),
            disabled: disabled.map(|v| v.iter().map(|s| s.to_string()).collect()),
        }
    }

    #[core::prelude::v1::test]
    fn checks_enabled_state_with_allowlist_and_denylist() {
        assert!(is_default_tool_enabled(None, "Read"));
        assert!(!is_default_tool_enabled(Some(&config(None, Some(&["Read"]))), "Read"));
        assert!(is_default_tool_enabled(Some(&config(None, Some(&["Bash"]))), "Read"));
        assert!(is_default_tool_enabled(Some(&config(Some(&[]), None)), "Read"));
        assert!(is_default_tool_enabled(Some(&config(Some(&["Read"]), None)), "Read"));
        assert!(!is_default_tool_enabled(Some(&config(Some(&["Write"]), None)), "Read"));
        assert!(!is_default_tool_enabled(Some(&config(Some(&["Read"]), Some(&["Read"]))), "Read"));
    }

    #[core::prelude::v1::test]
    fn toggles_tools_with_sorted_unique_lists() {
        let no_allowlist = set_default_tool_enabled(None, "Read", false);
        assert_eq!(no_allowlist.enabled, None);
        assert_eq!(no_allowlist.disabled, Some(vec!["Read".to_string()]));
        let enabled_again = set_default_tool_enabled(Some(&no_allowlist), "Read", true);
        assert_eq!(enabled_again.enabled, None);
        assert_eq!(enabled_again.disabled, Some(vec![]));

        let pool = set_default_tool_enabled(Some(&config(Some(&["Write", "Read"]), None)), "Edit", true);
        assert_eq!(pool.enabled, Some(vec!["Edit".to_string(), "Read".to_string(), "Write".to_string()]));
        let removed = set_default_tool_enabled(Some(&pool), "Edit", false);
        assert_eq!(removed.enabled, Some(vec!["Edit".to_string(), "Read".to_string(), "Write".to_string()]));
        assert_eq!(removed.disabled, Some(vec!["Edit".to_string()]));
        let empty_allowlist = set_default_tool_enabled(Some(&config(Some(&[]), None)), "Read", true);
        assert_eq!(empty_allowlist.enabled, Some(vec![]));
        let disabled_added = set_default_tool_enabled(Some(&config(None, Some(&["Zed"]))), "Alpha", false);
        assert_eq!(disabled_added.disabled, Some(vec!["Alpha".to_string(), "Zed".to_string()]));
    }

    #[core::prelude::v1::test]
    fn rebases_draft_changes_over_next_config() {
        let base = config(Some(&["Read", "Write"]), None);
        let draft = config(Some(&["Read", "Write", "Edit"]), Some(&["Bash"]));
        let next = config(Some(&["Read", "Write", "Grep"]), None);
        let rebased = rebase_default_tools_config(Some(&base), &draft, Some(&next));
        assert_eq!(
            rebased.enabled,
            Some(vec!["Edit".into(), "Grep".into(), "Read".into(), "Write".into()])
        );
        assert_eq!(rebased.disabled, Some(vec![]));

        let unchanged = rebase_default_tools_config(Some(&base), &base, Some(&next));
        assert_eq!(unchanged.enabled, next.enabled);
        assert_eq!(unchanged.disabled, None);
        let from_none = rebase_default_tools_config(None, &config(None, Some(&["Bash"])), Some(&config(None, None)));
        assert_eq!(from_none.disabled, Some(vec!["Bash".into()]));
    }
}
