#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalProcessInfo {
    pub pid: i64,
    pub binary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalActivity {
    pub id: String,
    pub state: String,
    pub binary: String,
    pub cwd: String,
    pub processes: Vec<TerminalProcessInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeTerminalSshTarget {
    pub host: String,
    pub identity_file: Option<String>,
}

pub fn normalize_terminal_ssh_target(value: Option<&serde_json::Value>) -> Option<NativeTerminalSshTarget> {
    let raw = value?.as_object()?;
    let host = raw.get("host")?.as_str()?;
    if host.is_empty() || host.starts_with('-') {
        return None;
    }
    let identity_file = raw
        .get("identityFile")
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    Some(NativeTerminalSshTarget { host: host.to_string(), identity_file })
}

pub fn is_terminal_activity_list(value: &serde_json::Value) -> bool {
    let Some(items) = value.as_array() else { return false };
    items.iter().all(|item| {
        let Some(record) = item.as_object() else { return false };
        let Some(id) = record.get("id").and_then(|v| v.as_str()) else { return false };
        if id.is_empty() {
            return false;
        }
        let state_ok = record
            .get("state")
            .and_then(|v| v.as_str())
            .map(|s| matches!(s, "idle" | "busy" | "unknown" | "exited"))
            .unwrap_or(false);
        if !state_ok {
            return false;
        }
        if record.get("binary").and_then(|v| v.as_str()).is_none() {
            return false;
        }
        if record.get("cwd").and_then(|v| v.as_str()).is_none() {
            return false;
        }
        let Some(processes) = record.get("processes").and_then(|v| v.as_array()) else {
            return false;
        };
        processes.iter().all(|process| {
            let Some(entry) = process.as_object() else { return false };
            let pid_ok = entry
                .get("pid")
                .and_then(|v| v.as_f64())
                .map(|pid| pid.is_finite() && pid.fract() == 0.0 && pid > 0.0 && pid <= 9_007_199_254_740_991.0)
                .unwrap_or(false);
            pid_ok && entry.get("binary").and_then(|v| v.as_str()).is_some()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_ssh_targets() {
        let target = normalize_terminal_ssh_target(Some(&serde_json::json!({
            "host": "example.com", "identityFile": "/key"
        })))
        .unwrap();
        assert_eq!(target.host, "example.com");
        assert_eq!(target.identity_file.as_deref(), Some("/key"));
        assert!(normalize_terminal_ssh_target(Some(&serde_json::json!({"host": "-oProxy"}))).is_none());
        assert!(normalize_terminal_ssh_target(Some(&serde_json::json!({"host": ""}))).is_none());
        assert!(normalize_terminal_ssh_target(None).is_none());
        let no_key = normalize_terminal_ssh_target(Some(&serde_json::json!({"host": "h", "identityFile": ""}))).unwrap();
        assert!(no_key.identity_file.is_none());
    }

    #[core::prelude::v1::test]
    fn validates_terminal_activity_lists() {
        let valid = serde_json::json!([{
            "id": "t1", "state": "busy", "binary": "zsh", "cwd": "/repo",
            "processes": [{"pid": 42, "binary": "node"}]
        }]);
        assert!(is_terminal_activity_list(&valid));
        let bad_state = serde_json::json!([{
            "id": "t1", "state": "running", "binary": "zsh", "cwd": "/repo", "processes": []
        }]);
        assert!(!is_terminal_activity_list(&bad_state));
        let bad_pid = serde_json::json!([{
            "id": "t1", "state": "idle", "binary": "zsh", "cwd": "/repo",
            "processes": [{"pid": 1.5, "binary": "node"}]
        }]);
        assert!(!is_terminal_activity_list(&bad_pid));
        assert!(!is_terminal_activity_list(&serde_json::json!({})));
    }
}