// Deep links + launch args (apps/desktop/src/main/app/deep-link.ts).

fn deep_link_pending_slot() -> &'static std::sync::Mutex<Option<String>> {
    static SLOT: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
        std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(None))
}

fn parse_launch_args(argv: &[String]) -> (bool, Option<String>) {
    let mut new_chat = false;
    let mut workspace: Option<String> = None;
    for arg in argv {
        if arg == "--new-chat" {
            new_chat = true;
        } else if let Some(mut value) = arg.strip_prefix("--workspace=") {
            if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
                value = &value[1..value.len() - 1];
            }
            if !value.is_empty() {
                workspace = Some(value.to_string());
            }
        }
    }
    (new_chat, workspace)
}

fn parse_deep_link(raw: &str) -> Option<DeepLinkAction> {
    let scheme_ok = raw
        .get(..11)
        .map(|prefix| prefix.eq_ignore_ascii_case("kimi-code://"))
        .unwrap_or(false);
    if !scheme_ok {
        return None;
    }
    let rest = &raw[11..];
    if rest.contains('#') {
        return None;
    }
    let (authority, after) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    let (path, query) = match after.find('?') {
        Some(idx) => (&after[..idx], Some(&after[idx + 1..])),
        None => (after, None),
    };
    let (host, has_userinfo) = match authority.rfind('@') {
        Some(at) => (&authority[at + 1..], !authority[..at].is_empty()),
        None => (authority, false),
    };
    if path.contains('@') {
        return None;
    }
    let lowered = host.to_lowercase();
    if has_userinfo && lowered != "auth" {
        return None;
    }
    match lowered.as_str() {
        "sessions" => {
            if query.is_some() {
                return None;
            }
            let id = path.strip_prefix('/')?;
            if id.is_empty()
                || id.len() > 128
                || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return None;
            }
            Some(DeepLinkAction::OpenSession(id.to_string()))
        }
        "settings" => {
            if query.is_some() {
                return None;
            }
            let tab = path.strip_prefix('/')?;
            if tab.is_empty() || !tab.chars().all(|c| c.is_ascii_alphabetic()) {
                return None;
            }
            const KNOWN: [&str; 15] = [
                "general",
                "account",
                "agent",
                "mcp",
                "providers",
                "hosts",
                "remoteControl",
                "browser",
                "worktrees",
                "plugins",
                "superagent",
                "shortcuts",
                "advanced",
                "lab",
                "archived",
            ];
            if KNOWN.contains(&tab) {
                Some(DeepLinkAction::OpenSettings(tab.to_string()))
            } else {
                None
            }
        }
        "plugins" => {
            if query.is_none() && (path.is_empty() || path == "/") {
                Some(DeepLinkAction::OpenSettings("plugins".to_string()))
            } else {
                None
            }
        }
        "open" => {
            if !(path.is_empty() || path == "/") {
                return None;
            }
            let query = query?;
            let mut root: Option<String> = None;
            let mut new_flag: Option<String> = None;
            let mut root_count = 0;
            for pair in query.split('&') {
                let mut kv = pair.splitn(2, '=');
                let k = kv.next().unwrap_or("");
                let v = kv.next().unwrap_or("");
                let decoded = percent_decode(&v.replace('+', " "));
                match k {
                    "root" => {
                        root_count += 1;
                        root = Some(decoded);
                    }
                    "new" => new_flag = Some(decoded),
                    _ => {}
                }
            }
            if root_count != 1 {
                return None;
            }
            if let Some(n) = &new_flag {
                if n != "1" {
                    return None;
                }
            }
            let root = root?;
            let is_abs = root.starts_with('/')
                || root.starts_with('\\')
                || (root.len() >= 3
                    && root.as_bytes()[1] == b':'
                    && (root.as_bytes()[2] == b'\\' || root.as_bytes()[2] == b'/'));
            if !is_abs || root.contains('\0') {
                return None;
            }
            Some(DeepLinkAction::OpenWorkspace(root))
        }
        "auth" => {
            if path == "/success" && query.is_none() {
                Some(DeepLinkAction::AuthSuccess)
            } else {
                None
            }
        }
        _ => None,
    }
}

enum DeepLinkAction {
    OpenSession(String),
    OpenSettings(String),
    OpenWorkspace(String),
    AuthSuccess,
}
fn deep_link_pending_slot() -> &'static std::sync::Mutex<Option<String>> {
    static SLOT: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
        std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(None))
}

fn parse_launch_args(argv: &[String]) -> (bool, Option<String>) {
    let mut new_chat = false;
    let mut workspace: Option<String> = None;
    for arg in argv {
        if arg == "--new-chat" {
            new_chat = true;
        } else if let Some(mut value) = arg.strip_prefix("--workspace=") {
            if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
                value = &value[1..value.len() - 1];
            }
            if !value.is_empty() {
                workspace = Some(value.to_string());
            }
        }
    }
    (new_chat, workspace)
}

fn parse_deep_link(raw: &str) -> Option<DeepLinkAction> {
    let scheme_ok = raw
        .get(..11)
        .map(|prefix| prefix.eq_ignore_ascii_case("kimi-code://"))
        .unwrap_or(false);
    if !scheme_ok {
        return None;
    }
    let rest = &raw[11..];
    if rest.contains('#') {
        return None;
    }
    let (authority, after) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    let (path, query) = match after.find('?') {
        Some(idx) => (&after[..idx], Some(&after[idx + 1..])),
        None => (after, None),
    };
    let (host, has_userinfo) = match authority.rfind('@') {
        Some(at) => (&authority[at + 1..], !authority[..at].is_empty()),
        None => (authority, false),
    };
    if path.contains('@') {
        return None;
    }
    let lowered = host.to_lowercase();
    if has_userinfo && lowered != "auth" {
        return None;
    }
    match lowered.as_str() {
        "sessions" => {
            if query.is_some() {
                return None;
            }
            let id = path.strip_prefix('/')?;
            if id.is_empty()
                || id.len() > 128
                || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return None;
            }
            Some(DeepLinkAction::OpenSession(id.to_string()))
        }
        "settings" => {
            if query.is_some() {
                return None;
            }
            let tab = path.strip_prefix('/')?;
            if tab.is_empty() || !tab.chars().all(|c| c.is_ascii_alphabetic()) {
                return None;
            }
            const KNOWN: [&str; 15] = [
                "general",
                "account",
                "agent",
                "mcp",
                "providers",
                "hosts",
                "remoteControl",
                "browser",
                "worktrees",
                "plugins",
                "superagent",
                "shortcuts",
                "advanced",
                "lab",
                "archived",
            ];
            if KNOWN.contains(&tab) {
                Some(DeepLinkAction::OpenSettings(tab.to_string()))
            } else {
                None
            }
        }
        "plugins" => {
            if query.is_none() && (path.is_empty() || path == "/") {
                Some(DeepLinkAction::OpenSettings("plugins".to_string()))
            } else {
                None
            }
        }
        "open" => {
            if !(path.is_empty() || path == "/") {
                return None;
            }
            let query = query?;
            let mut root: Option<String> = None;
            let mut new_flag: Option<String> = None;
            let mut root_count = 0;
            for pair in query.split('&') {
                let mut kv = pair.splitn(2, '=');
                let k = kv.next().unwrap_or("");
                let v = kv.next().unwrap_or("");
                let decoded = percent_decode(&v.replace('+', " "));
                match k {
                    "root" => {
                        root_count += 1;
                        root = Some(decoded);
                    }
                    "new" => new_flag = Some(decoded),
                    _ => {}
                }
            }
            if root_count != 1 {
                return None;
            }
            if let Some(n) = &new_flag {
                if n != "1" {
                    return None;
                }
            }
            let root = root?;
            let is_abs = root.starts_with('/')
                || root.starts_with('\\')
                || (root.len() >= 3
                    && root.as_bytes()[1] == b':'
                    && (root.as_bytes()[2] == b'\\' || root.as_bytes()[2] == b'/'));
            if !is_abs || root.contains('\0') {
                return None;
            }
            Some(DeepLinkAction::OpenWorkspace(root))
        }
        "auth" => {
            if path == "/success" && query.is_none() {
                Some(DeepLinkAction::AuthSuccess)
            } else {
                None
            }
        }
        _ => None,
    }
}

enum DeepLinkAction {
    OpenSession(String),
    OpenSettings(String),
    OpenWorkspace(String),
    AuthSuccess,
}
