//! Port of `packages/app-client/src/composables/useAccount.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::isBusinessMembershipRevokedCode;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useAccount.ts";
pub const TS_LINES: usize = 103;

pub const TS_FUNCTIONS: &[&str] = &["useAccount"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthSnapshot {
    pub signed_in: bool,
    pub auth_checked: bool,
    pub user_info_status: String,
    pub workspaces_status: String,
    pub has_business_workspace: bool,
    pub managed_workspace_name: Option<String>,
    pub current_workspace_kind: Option<String>,
}

pub fn business_member(auth: &AuthSnapshot) -> Option<bool> {
    if !auth.signed_in {
        return Some(false);
    }
    if auth.workspaces_status == "ready" {
        return Some(auth.has_business_workspace);
    }
    auth.managed_workspace_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .map(|_| true)
        .or(Some(false)).and_then(|_| {
            // TS returns null when userInfo has no workspaceName and status not ready
            if auth.managed_workspace_name.as_deref().is_some_and(|name| !name.is_empty()) {
                Some(true)
            } else {
                None
            }
        })
}

pub fn in_business_workspace(auth: &AuthSnapshot) -> Option<bool> {
    if !auth.signed_in {
        return Some(false);
    }
    if auth.workspaces_status == "ready" {
        if let Some(kind) = auth.current_workspace_kind.as_deref() {
            return Some(kind == "business");
        }
        if !auth.has_business_workspace {
            return Some(false);
        }
    }
    if auth.managed_workspace_name.as_deref().is_some_and(|name| !name.is_empty()) {
        Some(true)
    } else {
        None
    }
}

pub fn account_settled(auth: &AuthSnapshot) -> bool {
    auth.auth_checked && auth.user_info_status != "loading" && auth.workspaces_status != "loading"
}

pub fn should_handle_revoked_quota_error(error_code: Option<&str>, signed_in: bool) -> bool {
    isBusinessMembershipRevokedCode(error_code) && signed_in
}

/// `whenSettled(auth)`.
pub fn when_settled(auth: &AuthSnapshot) -> bool {
    account_settled(auth)
}

/// `listQuotaResetCards`.
pub fn list_quota_reset_cards<T>(
    fetch: &mut dyn FnMut() -> Result<Vec<T>, String>,
) -> Result<Vec<T>, String> {
    fetch()
}

/// `getQuotaResetCardEligibility(cardId)`.
pub fn get_quota_reset_card_eligibility<T>(
    card_id: &str,
    fetch: &mut dyn FnMut(&str) -> Result<T, String>,
) -> Result<T, String> {
    fetch(card_id)
}

pub fn use_account(auth: &AuthSnapshot) -> bool {
    when_settled(auth)
}

pub fn use_quota_reset_card(is_business_membership_revoked: bool, signed_in: bool) -> bool {
    is_business_membership_revoked && signed_in
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auth() -> AuthSnapshot {
        AuthSnapshot {
            signed_in: true,
            auth_checked: true,
            user_info_status: "loaded".into(),
            workspaces_status: "ready".into(),
            has_business_workspace: true,
            managed_workspace_name: None,
            current_workspace_kind: Some("business".into()),
        }
    }

    #[core::prelude::v1::test]
    fn computes_business_membership_and_workspace_flags() {
        assert_eq!(business_member(&AuthSnapshot::default()), Some(false));
        assert_eq!(in_business_workspace(&AuthSnapshot::default()), Some(false));
        let ready = auth();
        assert_eq!(business_member(&ready), Some(true));
        assert_eq!(in_business_workspace(&ready), Some(true));
        let personal = AuthSnapshot { current_workspace_kind: Some("personal".into()), ..ready.clone() };
        assert_eq!(in_business_workspace(&personal), Some(false));
        let pending = AuthSnapshot {
            workspaces_status: "loading".into(),
            has_business_workspace: false,
            managed_workspace_name: Some("Biz".into()),
            current_workspace_kind: None,
            ..ready.clone()
        };
        assert_eq!(business_member(&pending), Some(true));
        assert_eq!(in_business_workspace(&pending), Some(true));
        let unknown = AuthSnapshot {
            workspaces_status: "loading".into(),
            managed_workspace_name: None,
            current_workspace_kind: None,
            has_business_workspace: false,
            ..ready.clone()
        };
        assert_eq!(business_member(&unknown), None);
        assert_eq!(in_business_workspace(&unknown), None);
        let not_ready_no_business = AuthSnapshot { workspaces_status: "loading".into(), has_business_workspace: false, ..ready.clone() };
        assert_eq!(in_business_workspace(&not_ready_no_business), None);
    }

    #[core::prelude::v1::test]
    fn settles_and_detects_revoked_membership_errors() {
        let ready = auth();
        assert!(account_settled(&ready));
        assert!(!account_settled(&AuthSnapshot { auth_checked: false, ..ready.clone() }));
        assert!(!account_settled(&AuthSnapshot { user_info_status: "loading".into(), ..ready.clone() }));
        assert!(!account_settled(&AuthSnapshot { workspaces_status: "loading".into(), ..ready.clone() }));
        assert!(should_handle_revoked_quota_error(Some("REASON_BUSINESS_MEMBER_REMOVED"), true));
        assert!(!should_handle_revoked_quota_error(Some("REASON_BUSINESS_MEMBER_REMOVED"), false));
        assert!(!should_handle_revoked_quota_error(Some("OTHER"), true));
        assert!(!should_handle_revoked_quota_error(None, true));
    }
}
