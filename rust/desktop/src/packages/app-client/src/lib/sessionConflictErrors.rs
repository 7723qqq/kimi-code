//! Port of packages/app-client/src/lib/sessionConflictErrors.ts.

use crate::packages::app_core::src::api::errors::{
    is_session_occupied_error, is_session_stale_error, session_occupied_holder_display_name,
    DaemonError,
};
use crate::packages::app_core::src::contracts::{translate, Translator};
use serde_json::Value;

pub fn session_occupied_message(t: &Translator<'_>, err: &DaemonError) -> String {
    match session_occupied_holder_display_name(err) {
        None => translate(t, "warnings.sessionOccupied.message", &[]),
        Some(client) => translate(
            t,
            "warnings.sessionOccupied.messageWithClient",
            &[("client", Value::String(client))],
        ),
    }
}

pub fn session_conflict_error_message(t: &Translator<'_>, err: &DaemonError) -> Option<String> {
    if is_session_occupied_error(err) {
        return Some(session_occupied_message(t, err));
    }
    if is_session_stale_error(err) {
        return Some(translate(t, "warnings.sessionStale.retryMessage", &[]));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::errors::{
        api_error, api_error_with_details, error_details_holder, SESSION_OCCUPIED_CODE,
        SESSION_STALE_CODE,
    };
    use serde_json::{json, Map, Value};

    fn translator(key: &str, params: Option<&Map<String, Value>>) -> String {
        match params.and_then(|map| map.get("client")).and_then(Value::as_str) {
            Some(client) => format!("{key}:{client}"),
            None => key.to_string(),
        }
    }

    #[core::prelude::v1::test]
    fn maps_occupied_and_stale_errors() {
        let occupied = api_error_with_details(
            SESSION_OCCUPIED_CODE,
            "busy",
            error_details_holder("Alice", "web"),
        );
        assert_eq!(
            session_conflict_error_message(&translator, &occupied).as_deref(),
            Some("warnings.sessionOccupied.messageWithClient:Alice")
        );
        let other_holder = api_error(Some(SESSION_OCCUPIED_CODE), "busy");
        assert_eq!(
            session_conflict_error_message(&translator, &other_holder).as_deref(),
            Some("warnings.sessionOccupied.message")
        );
        let stale = api_error(Some(SESSION_STALE_CODE), "stale");
        assert_eq!(
            session_conflict_error_message(&translator, &stale).as_deref(),
            Some("warnings.sessionStale.retryMessage")
        );
        assert_eq!(session_conflict_error_message(&translator, &api_error(Some(1), "x")), None);
    }

    #[core::prelude::v1::test]
    fn occupied_message_uses_display_name_only() {
        let value = json!({"holder": {"clientDisplayName": "Bob"}});
        let err = api_error_with_details(SESSION_OCCUPIED_CODE, "busy", value);
        assert_eq!(
            session_occupied_message(&translator, &err),
            "warnings.sessionOccupied.messageWithClient:Bob"
        );
    }
}