//! Port of packages/app-client/src/client/sendFailure.ts (classification and copy).

use crate::packages::app_core::src::api::errors::{DaemonError};
use crate::packages::app_core::src::contracts::{translate, Translator};
use crate::packages::app_client::src::lib::chat_gate::AUTH_MODEL_NOT_RESOLVED_CODE;
use crate::packages::app_client::src::lib::session_conflict_errors::session_conflict_error_message;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptFailedError {
    pub prompt_id: String,
}

impl PromptFailedError {
    pub fn new(prompt_id: impl Into<String>) -> Self {
        Self { prompt_id: prompt_id.into() }
    }

    pub fn message(&self) -> String {
        format!("prompt {} failed before its turn started", self.prompt_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FailureCopy {
    pub title: Option<String>,
    pub message: Option<String>,
}

pub fn is_default_model_missing(err: &DaemonError) -> bool {
    let DaemonError::Api(api) = err else {
        return false;
    };
    if api.code != Some(AUTH_MODEL_NOT_RESOLVED_CODE) {
        return false;
    }
    let Some(details) = api.details.as_ref() else {
        return true;
    };
    let Some(obj) = details.as_object() else {
        return true;
    };
    !matches!(obj.get("model_id"), Some(serde_json::Value::String(_)))
}

pub fn failure_copy(err: &DaemonError, t: &Translator<'_>) -> FailureCopy {
    if is_default_model_missing(err) {
        return FailureCopy {
            title: Some(translate(t, "warnings.sendFailedTitle", &[])),
            message: Some(translate(t, "warnings.sendFailedNoDefaultModelMessage", &[])),
        };
    }
    FailureCopy::default()
}

pub fn prompt_failed_copy(prompt_id: &str, t: &Translator<'_>) -> FailureCopy {
    let error = PromptFailedError::new(prompt_id);
    let _ = error;
    FailureCopy {
        title: Some(translate(t, "warnings.sendFailedTitle", &[])),
        message: Some(translate(t, "warnings.promptFailedMessage", &[])),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendFailureClassification {
    pub conflict_message: Option<String>,
    pub copy: FailureCopy,
    pub should_map_auth_failure: bool,
}

pub fn request_body_limit_bytes(limit: usize) -> usize {
    limit
}

pub fn create_send_failure_notifier(err: &DaemonError, t: &Translator<'_>) -> SendFailureClassification {
    classify_send_failure(err, t)
}

pub fn classify_send_failure(err: &DaemonError, t: &Translator<'_>) -> SendFailureClassification {
    let conflict_message = session_conflict_error_message(t, err);
    let copy = if conflict_message.is_some() {
        FailureCopy::default()
    } else {
        failure_copy(err, t)
    };
    SendFailureClassification {
        conflict_message,
        copy,
        should_map_auth_failure: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::errors::{
        api_error, api_error_with_details, SESSION_OCCUPIED_CODE,
    };
    use crate::packages::app_client::src::lib::chat_gate::AUTH_MODEL_NOT_RESOLVED_CODE;
    use serde_json::{json, Map, Value};

    fn t(key: &str, _params: Option<&Map<String, Value>>) -> String {
        format!("T:{key}")
    }

    #[core::prelude::v1::test]
    fn detects_missing_default_model() {
        assert!(is_default_model_missing(&api_error(
            Some(AUTH_MODEL_NOT_RESOLVED_CODE),
            "no model"
        )));
        assert!(is_default_model_missing(&api_error_with_details(
            AUTH_MODEL_NOT_RESOLVED_CODE,
            "no model",
            json!({"other": 1})
        )));
        assert!(is_default_model_missing(&api_error_with_details(
            AUTH_MODEL_NOT_RESOLVED_CODE,
            "no model",
            Value::Null
        )));
        assert!(!is_default_model_missing(&api_error_with_details(
            AUTH_MODEL_NOT_RESOLVED_CODE,
            "no model",
            json!({"model_id": "m1"})
        )));
        assert!(!is_default_model_missing(&api_error(Some(1), "x")));
    }

    #[core::prelude::v1::test]
    fn builds_failure_copy_and_classifies_conflicts() {
        let missing = api_error(Some(AUTH_MODEL_NOT_RESOLVED_CODE), "no model");
        let copy = failure_copy(&missing, &t);
        assert_eq!(copy.title.as_deref(), Some("T:warnings.sendFailedTitle"));
        assert_eq!(
            copy.message.as_deref(),
            Some("T:warnings.sendFailedNoDefaultModelMessage")
        );
        let prompt_copy = prompt_failed_copy("p1", &t);
        assert_eq!(prompt_copy.message.as_deref(), Some("T:warnings.promptFailedMessage"));
        assert_eq!(PromptFailedError::new("p1").message(), "prompt p1 failed before its turn started");
        let occupied = api_error(Some(SESSION_OCCUPIED_CODE), "busy");
        let classified = classify_send_failure(&occupied, &t);
        assert_eq!(classified.conflict_message.as_deref(), Some("T:warnings.sessionOccupied.message"));
        assert_eq!(classified.copy, FailureCopy::default());
        assert!(classified.should_map_auth_failure);
        let classified = classify_send_failure(&api_error(Some(7), "x"), &t);
        assert_eq!(classified.conflict_message, None);
        assert_eq!(classified.copy, FailureCopy::default());
    }
}