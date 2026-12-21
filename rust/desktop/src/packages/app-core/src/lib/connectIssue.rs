//! Port of packages/app-core/src/lib/connectIssue.ts.

use crate::packages::app_core::src::api::errors::{
    is_daemon_api_error, is_daemon_network_error, is_daemon_timeout_error, DaemonError,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectIssueKind {
    Network,
    Timeout,
    Api,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectIssue {
    pub kind: ConnectIssueKind,
    pub message: String,
}

fn truncate_utf16(input: &str, max_units: usize) -> String {
    let mut out = String::new();
    let mut units = 0usize;
    for ch in input.chars() {
        let len = ch.len_utf16();
        if units + len > max_units {
            break;
        }
        out.push(ch);
        units += len;
    }
    out
}

pub fn classify_connect_issue(err: &DaemonError) -> ConnectIssue {
    let message = truncate_utf16(&err.message(), 140);
    let kind = if is_daemon_timeout_error(err) {
        ConnectIssueKind::Timeout
    } else if is_daemon_network_error(err) {
        ConnectIssueKind::Network
    } else if is_daemon_api_error(err) {
        ConnectIssueKind::Api
    } else {
        ConnectIssueKind::Unknown
    };
    ConnectIssue { kind, message }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::errors::{
        api_error, DaemonApiError, DaemonError,
    };

    #[core::prelude::v1::test]
    fn truncates_message_to_140_utf16_units() {
        let long = "a".repeat(200);
        let issue = classify_connect_issue(&api_error(Some(500), &long));
        assert_eq!(issue.kind, ConnectIssueKind::Api);
        assert_eq!(issue.message.encode_utf16().count(), 140);
        assert_eq!(classify_connect_issue(&api_error(Some(500), "short")).message, "short");
    }

    #[core::prelude::v1::test]
    fn classifies_unknown_errors() {
        let issue = classify_connect_issue(&DaemonError::Other {
            name: None,
            message: "boom".to_string(),
        });
        assert_eq!(issue.kind, ConnectIssueKind::Unknown);
        assert_eq!(issue.message, "boom");
        let api = DaemonError::Api(DaemonApiError::new(None, "m", "r"));
        assert_eq!(classify_connect_issue(&api).kind, ConnectIssueKind::Unknown);
    }
}