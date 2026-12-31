//! Port of packages/app-client/src/client/sessionOccupancy.ts (pure notification logic).

use crate::packages::app_core::src::api::errors::{
    is_session_occupied_error, is_session_stale_error, DaemonError,
};
use crate::packages::app_core::src::contracts::{translate, Translator};
use crate::packages::app_client::src::lib::session_conflict_errors::session_occupied_message;
use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionWarning {
    pub severity: &'static str,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaleOrigin {
    Send,
    Operation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenerClient {
    Web,
    Desktop,
}

impl OpenerClient {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Desktop => "desktop",
        }
    }
}

pub fn occupied_warning(err: &DaemonError, t: &Translator<'_>) -> SessionWarning {
    SessionWarning {
        severity: "warning",
        title: translate(t, "warnings.sessionOccupied.title", &[]),
        message: session_occupied_message(t, err),
    }
}

pub fn push_session_occupied_warning(
    err: &DaemonError,
    t: &Translator<'_>,
    mut push: impl FnMut(SessionWarning),
) -> bool {
    if !is_session_occupied_error(err) {
        return false;
    }
    push(occupied_warning(err, t));
    true
}

pub fn notify_session_occupied(
    err: &DaemonError,
    t: &Translator<'_>,
    push: impl FnMut(SessionWarning),
) -> bool {
    push_session_occupied_warning(err, t, push)
}

pub fn notify_session_stale(
    err: &DaemonError,
    origin: StaleOrigin,
    opener: OpenerClient,
    t: &Translator<'_>,
    mut track: impl FnMut(&str, &Map<String, Value>),
    mut push: impl FnMut(SessionWarning),
) -> bool {
    if !is_session_stale_error(err) {
        return false;
    }
    let mut props = Map::new();
    props.insert("opener_client".to_string(), Value::String(opener.as_str().to_string()));
    track("session_stale_shown", &props);
    let key = match origin {
        StaleOrigin::Operation => "warnings.sessionStale.retryMessage",
        StaleOrigin::Send => "warnings.sessionStale.message",
    };
    push(SessionWarning {
        severity: "warning",
        title: translate(t, "warnings.sessionStale.title", &[]),
        message: translate(t, key, &[]),
    });
    true
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmOutcome {
    pub push_warning: bool,
    pub result: bool,
    pub track_choice: Option<&'static str>,
}

pub fn confirm_session_occupied_decision(
    dialog_open: bool,
    confirmed: bool,
    active_session_id: Option<&str>,
    session_id: &str,
) -> ConfirmOutcome {
    if dialog_open {
        return ConfirmOutcome { push_warning: true, result: false, track_choice: None };
    }
    let choice = if confirmed { "retry" } else { "cancel" };
    ConfirmOutcome {
        push_warning: false,
        result: confirmed && active_session_id == Some(session_id),
        track_choice: Some(choice),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakeoverOutcome {
    pub push_warning: bool,
    pub result: bool,
    pub track_choice: Option<&'static str>,
}

pub fn confirm_session_takeover_decision(
    dialog_open: bool,
    confirmed: bool,
    active_session_id: Option<&str>,
    session_id: &str,
) -> TakeoverOutcome {
    if dialog_open {
        return TakeoverOutcome { push_warning: true, result: false, track_choice: None };
    }
    let choice = if confirmed { "takeover" } else { "cancel" };
    TakeoverOutcome {
        push_warning: false,
        result: confirmed && active_session_id == Some(session_id),
        track_choice: Some(choice),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetryStep {
    RetryOccupied,
    RetryTakeover,
    Abort,
}

pub fn next_occupied_retry_step(retried: bool, confirmed: bool) -> RetryStep {
    if !confirmed {
        RetryStep::Abort
    } else if retried {
        RetryStep::RetryTakeover
    } else {
        RetryStep::RetryOccupied
    }
}

pub fn opener_client(is_desktop: bool) -> OpenerClient {
    if is_desktop {
        OpenerClient::Desktop
    } else {
        OpenerClient::Web
    }
}

pub fn confirm_session_occupied(
    dialog_open: bool,
    confirmed: bool,
    active_session_id: Option<&str>,
    session_id: &str,
) -> ConfirmOutcome {
    confirm_session_occupied_decision(dialog_open, confirmed, active_session_id, session_id)
}

pub fn confirm_session_takeover(
    dialog_open: bool,
    confirmed: bool,
    active_session_id: Option<&str>,
    session_id: &str,
) -> TakeoverOutcome {
    confirm_session_takeover_decision(dialog_open, confirmed, active_session_id, session_id)
}

pub fn retry_while_occupied<T, E>(
    mut run: impl FnMut() -> Result<T, E>,
    mut is_occupied: impl FnMut(&E) -> bool,
    mut confirm: impl FnMut(bool, &E) -> bool,
) -> Result<T, E> {
    let mut retried = false;
    loop {
        match run() {
            Ok(val) => return Ok(val),
            Err(err) => {
                if !is_occupied(&err) || !confirm(retried, &err) {
                    return Err(err);
                }
                retried = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::errors::{
        api_error, api_error_with_details, error_details_holder, SESSION_OCCUPIED_CODE,
        SESSION_STALE_CODE,
    };
    use serde_json::{json, Map, Value};

    fn t(key: &str, params: Option<&Map<String, Value>>) -> String {
        match params.and_then(|map| map.get("client")).and_then(Value::as_str) {
            Some(client) => format!("{key}:{client}"),
            None => key.to_string(),
        }
    }

    #[core::prelude::v1::test]
    fn pushes_occupied_and_stale_warnings() {
        let occupied = api_error_with_details(
            SESSION_OCCUPIED_CODE,
            "busy",
            error_details_holder("Alice", "web"),
        );
        let mut warnings = Vec::new();
        assert!(notify_session_occupied(&occupied, &t, |w| warnings.push(w)));
        assert_eq!(warnings[0].title, "warnings.sessionOccupied.title");
        assert_eq!(warnings[0].message, "warnings.sessionOccupied.messageWithClient:Alice");
        assert!(!notify_session_occupied(&api_error(Some(1), "x"), &t, |w| warnings.push(w)));
        let stale = api_error(Some(SESSION_STALE_CODE), "stale");
        let mut tracked = Vec::new();
        let mut stale_warnings = Vec::new();
        assert!(notify_session_stale(
            &stale,
            StaleOrigin::Operation,
            OpenerClient::Desktop,
            &t,
            |event, props| tracked.push((event.to_string(), props.clone())),
            |w| stale_warnings.push(w),
        ));
        assert_eq!(tracked[0].0, "session_stale_shown");
        assert_eq!(tracked[0].1.get("opener_client"), Some(&json!("desktop")));
        assert_eq!(stale_warnings[0].message, "warnings.sessionStale.retryMessage");
        let mut send_warnings = Vec::new();
        assert!(notify_session_stale(
            &stale,
            StaleOrigin::Send,
            OpenerClient::Web,
            &t,
            |_, _| {},
            |w| send_warnings.push(w),
        ));
        assert_eq!(send_warnings[0].message, "warnings.sessionStale.message");
    }

    #[core::prelude::v1::test]
    fn computes_confirmation_decisions() {
        assert_eq!(
            confirm_session_occupied_decision(false, true, Some("s1"), "s1"),
            super::ConfirmOutcome { push_warning: false, result: true, track_choice: Some("retry") }
        );
        assert_eq!(
            confirm_session_occupied_decision(true, true, Some("s1"), "s1"),
            super::ConfirmOutcome { push_warning: true, result: false, track_choice: None }
        );
        assert_eq!(
            confirm_session_occupied_decision(false, true, Some("s2"), "s1").result,
            false
        );
        assert_eq!(
            confirm_session_takeover_decision(false, true, Some("s1"), "s1").track_choice,
            Some("takeover")
        );
        assert_eq!(next_occupied_retry_step(false, true), RetryStep::RetryOccupied);
        assert_eq!(next_occupied_retry_step(true, true), RetryStep::RetryTakeover);
        assert_eq!(next_occupied_retry_step(true, false), RetryStep::Abort);
    }
}