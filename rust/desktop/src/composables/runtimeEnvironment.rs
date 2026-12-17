// Runtime environment overrides (apps/desktop/src/main/app/runtime-environment.ts).

fn kimi_home() -> PathBuf {
    if let Ok(home) = std::env::var("KIMI_CODE_HOME") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }
    let base = std::env::var("USERPROFILE")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| std::env::var("HOME").unwrap_or_else(|_| ".".into()));
    PathBuf::from(base).join(".kimi-code")
}

const RUNTIME_ENV_KEYS: [&str; 4] = [
    "KIMI_CODE_HOME",
    "KIMI_CODE_OAUTH_HOST",
    "KIMI_CODE_BASE_URL",
    "KIMI_CODE_REMOTE_CONTROL_RELAY_URL",
];

fn default_kimi_home() -> PathBuf {
    let base = std::env::var("USERPROFILE")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| std::env::var("HOME").unwrap_or_else(|_| ".".into()));
    PathBuf::from(base).join(".kimi-code")
}

fn runtime_environment_path() -> PathBuf {
    match electron_ui_state_path() {
        Some(state_path) => state_path
            .parent()
            .map(|dir| dir.join("runtime-environment.json"))
            .unwrap_or_else(|| default_kimi_home().join("runtime-environment.json")),
        None => default_kimi_home().join("runtime-environment.json"),
    }
}

fn inherited_runtime_env() -> &'static Vec<(String, Option<String>)> {
    static INHERITED: std::sync::OnceLock<Vec<(String, Option<String>)>> =
        std::sync::OnceLock::new();
    INHERITED.get_or_init(|| {
        RUNTIME_ENV_KEYS
            .iter()
            .map(|k| (k.to_string(), std::env::var(k).ok()))
            .collect()
    })
}

fn normalize_runtime_endpoint(value: &str) -> bool {
    if value.chars().any(|c| c <= ' ' || c == '\u{7f}') {
        return false;
    }
    let Some(rest) = value
        .strip_prefix("http://")
        .or_else(|| value.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let valid_port = |port: &str| {
        !port.is_empty()
            && port.chars().all(|c| c.is_ascii_digit())
            && port.parse::<u64>().map(|n| n <= 65535).unwrap_or(false)
    };
    let host = if let Some(end) = authority.strip_prefix('[').and_then(|_| authority.find(']')) {
        let tail = &authority[end + 1..];
        if tail.is_empty() {
            &authority[..=end]
        } else if let Some(port) = tail.strip_prefix(':') {
            if !valid_port(port) {
                return false;
            }
            &authority[..=end]
        } else {
            return false;
        }
    } else if authority.starts_with('[') {
        return false;
    } else {
        match authority.rfind(':') {
            Some(idx) => {
                if !valid_port(&authority[idx + 1..]) {
                    return false;
                }
                &authority[..idx]
            }
            None => authority,
        }
    };
    !host.is_empty()
}

fn normalize_runtime_home(value: &str) -> Option<String> {
    if value.contains('\0') {
        return None;
    }
    let home = std::env::var("USERPROFILE")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("HOME").ok())
        .unwrap_or_default();
    let expanded = if value == "~" {
        home.clone()
    } else if let Some(rest) = value.strip_prefix("~/").or_else(|| value.strip_prefix("~\\")) {
        format!("{home}/{rest}")
    } else {
        value.to_string()
    };
    let p = PathBuf::from(&expanded);
    if !p.is_absolute() {
        return None;
    }
    Some(p.to_string_lossy().to_string())
}

/// Returns Err(field) on validation failure.
fn normalize_runtime_overrides(input: &Value, require_endpoints: bool) -> Result<Value, String> {
    let Some(obj) = input.as_object() else {
        return Err(String::new());
    };
    if obj
        .iter()
        .any(|(k, v)| !RUNTIME_ENV_KEYS.contains(&k.as_str()) || !v.is_string())
    {
        return Err(String::new());
    }
    let mut out = serde_json::Map::new();
    for key in RUNTIME_ENV_KEYS {
        let raw = obj.get(key).and_then(Value::as_str).map(|s| s.trim());
        match raw {
            None | Some("") => {
                if require_endpoints && key != "KIMI_CODE_HOME" {
                    return Err(key.to_string());
                }
            }
            Some(v) if key == "KIMI_CODE_HOME" => match normalize_runtime_home(v) {
                Some(norm) => {
                    out.insert(key.to_string(), Value::String(norm));
                }
                None => return Err(key.to_string()),
            },
            Some(v) => {
                if !normalize_runtime_endpoint(v) {
                    return Err(key.to_string());
                }
                out.insert(key.to_string(), Value::String(v.to_string()));
            }
        }
    }
    Ok(Value::Object(out))
}

fn read_runtime_environment_overrides() -> Value {
    let path = runtime_environment_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return json!({});
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
        return json!({});
    };
    normalize_runtime_overrides(&parsed, false).unwrap_or_else(|_| json!({}))
}

fn write_runtime_environment_overrides(overrides: &Value) -> std::io::Result<()> {
    let path = runtime_environment_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(overrides).unwrap_or_else(|_| "{}".to_string())
    );
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}

fn apply_runtime_environment_overrides() {
    let _ = inherited_runtime_env();
    let overrides = read_runtime_environment_overrides();
    if let Some(obj) = overrides.as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                std::env::set_var(k, s);
            }
        }
    }
}

fn restore_inherited_runtime_env() {
    for (k, v) in inherited_runtime_env() {
        match v {
            Some(s) => std::env::set_var(k, s),
            None => std::env::remove_var(k),
        }
    }
}

fn relaunch_self() {
    mark_quit_started();
    mark_clean_exit();
    restore_inherited_runtime_env();
    if let Ok(exe) = std::env::current_exe() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let _ = Command::new(exe).args(&args).spawn();
    }
    std::process::exit(0);
}
fn kimi_home() -> PathBuf {
    if let Ok(home) = std::env::var("KIMI_CODE_HOME") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }
    let base = std::env::var("USERPROFILE")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| std::env::var("HOME").unwrap_or_else(|_| ".".into()));
    PathBuf::from(base).join(".kimi-code")
}

const RUNTIME_ENV_KEYS: [&str; 4] = [
    "KIMI_CODE_HOME",
    "KIMI_CODE_OAUTH_HOST",
    "KIMI_CODE_BASE_URL",
    "KIMI_CODE_REMOTE_CONTROL_RELAY_URL",
];

fn default_kimi_home() -> PathBuf {
    let base = std::env::var("USERPROFILE")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| std::env::var("HOME").unwrap_or_else(|_| ".".into()));
    PathBuf::from(base).join(".kimi-code")
}

fn runtime_environment_path() -> PathBuf {
    match electron_ui_state_path() {
        Some(state_path) => state_path
            .parent()
            .map(|dir| dir.join("runtime-environment.json"))
            .unwrap_or_else(|| default_kimi_home().join("runtime-environment.json")),
        None => default_kimi_home().join("runtime-environment.json"),
    }
}

fn inherited_runtime_env() -> &'static Vec<(String, Option<String>)> {
    static INHERITED: std::sync::OnceLock<Vec<(String, Option<String>)>> =
        std::sync::OnceLock::new();
    INHERITED.get_or_init(|| {
        RUNTIME_ENV_KEYS
            .iter()
            .map(|k| (k.to_string(), std::env::var(k).ok()))
            .collect()
    })
}

fn normalize_runtime_endpoint(value: &str) -> bool {
    if value.chars().any(|c| c <= ' ' || c == '\u{7f}') {
        return false;
    }
    let Some(rest) = value
        .strip_prefix("http://")
        .or_else(|| value.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let valid_port = |port: &str| {
        !port.is_empty()
            && port.chars().all(|c| c.is_ascii_digit())
            && port.parse::<u64>().map(|n| n <= 65535).unwrap_or(false)
    };
    let host = if let Some(end) = authority.strip_prefix('[').and_then(|_| authority.find(']')) {
        let tail = &authority[end + 1..];
        if tail.is_empty() {
            &authority[..=end]
        } else if let Some(port) = tail.strip_prefix(':') {
            if !valid_port(port) {
                return false;
            }
            &authority[..=end]
        } else {
            return false;
        }
    } else if authority.starts_with('[') {
        return false;
    } else {
        match authority.rfind(':') {
            Some(idx) => {
                if !valid_port(&authority[idx + 1..]) {
                    return false;
                }
                &authority[..idx]
            }
            None => authority,
        }
    };
    !host.is_empty()
}

fn normalize_runtime_home(value: &str) -> Option<String> {
    if value.contains('\0') {
        return None;
    }
    let home = std::env::var("USERPROFILE")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("HOME").ok())
        .unwrap_or_default();
    let expanded = if value == "~" {
        home.clone()
    } else if let Some(rest) = value.strip_prefix("~/").or_else(|| value.strip_prefix("~\\")) {
        format!("{home}/{rest}")
    } else {
        value.to_string()
    };
    let p = PathBuf::from(&expanded);
    if !p.is_absolute() {
        return None;
    }
    Some(p.to_string_lossy().to_string())
}

/// Returns Err(field) on validation failure.
fn normalize_runtime_overrides(input: &Value, require_endpoints: bool) -> Result<Value, String> {
    let Some(obj) = input.as_object() else {
        return Err(String::new());
    };
    if obj
        .iter()
        .any(|(k, v)| !RUNTIME_ENV_KEYS.contains(&k.as_str()) || !v.is_string())
    {
        return Err(String::new());
    }
    let mut out = serde_json::Map::new();
    for key in RUNTIME_ENV_KEYS {
        let raw = obj.get(key).and_then(Value::as_str).map(|s| s.trim());
        match raw {
            None | Some("") => {
                if require_endpoints && key != "KIMI_CODE_HOME" {
                    return Err(key.to_string());
                }
            }
            Some(v) if key == "KIMI_CODE_HOME" => match normalize_runtime_home(v) {
                Some(norm) => {
                    out.insert(key.to_string(), Value::String(norm));
                }
                None => return Err(key.to_string()),
            },
            Some(v) => {
                if !normalize_runtime_endpoint(v) {
                    return Err(key.to_string());
                }
                out.insert(key.to_string(), Value::String(v.to_string()));
            }
        }
    }
    Ok(Value::Object(out))
}

fn read_runtime_environment_overrides() -> Value {
    let path = runtime_environment_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return json!({});
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
        return json!({});
    };
    normalize_runtime_overrides(&parsed, false).unwrap_or_else(|_| json!({}))
}

fn write_runtime_environment_overrides(overrides: &Value) -> std::io::Result<()> {
    let path = runtime_environment_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(overrides).unwrap_or_else(|_| "{}".to_string())
    );
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}

fn apply_runtime_environment_overrides() {
    let _ = inherited_runtime_env();
    let overrides = read_runtime_environment_overrides();
    if let Some(obj) = overrides.as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                std::env::set_var(k, s);
            }
        }
    }
}

fn restore_inherited_runtime_env() {
    for (k, v) in inherited_runtime_env() {
        match v {
            Some(s) => std::env::set_var(k, s),
            None => std::env::remove_var(k),
        }
    }
}

fn relaunch_self() {
    mark_quit_started();
    mark_clean_exit();
    restore_inherited_runtime_env();
    if let Ok(exe) = std::env::current_exe() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let _ = Command::new(exe).args(&args).spawn();
    }
    std::process::exit(0);
}
