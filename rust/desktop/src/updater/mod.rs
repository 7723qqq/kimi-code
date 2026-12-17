//! Self-updater, mirroring the TS updater.
const UPDATE_INITIAL_DELAY_MS: u64 = 10_000;

const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(4 * 60 * 60);

const UPDATE_CANARY_CHECK_INTERVAL: Duration = Duration::from_secs(30 * 60);

const UPDATE_MANUAL_CHECK_TIMEOUT: Duration = Duration::from_secs(30);

const UPDATE_BACKGROUND_CHECK_TIMEOUT: Duration = Duration::from_secs(60);

const UPDATE_RELEASE_NOTES_TIMEOUT: Duration = Duration::from_secs(15);

const UPDATE_DOWNLOAD_CHUNK: usize = 64 * 1024;

const UNCOVERED_ROLLOUT_DELAY_SECONDS: i64 = 86_400;

fn update_is_preview_version(version: &str) -> bool {
    version.contains("-preview.")
}

fn update_is_canary_version(version: &str) -> bool {
    version.contains("-canary.")
}

fn update_channel_from_version(version: &str) -> &'static str {
    match version.split('-').nth(1).map(|s| s.split('.').next().unwrap_or("")) {
        Some("canary") => "canary",
        Some("preview") => "preview",
        _ => "latest",
    }
}

fn update_supported() -> bool {
    !update_is_preview_version(env!("CARGO_PKG_VERSION"))
}

fn update_check_interval() -> Duration {
    if update_channel_from_version(env!("CARGO_PKG_VERSION")) == "canary" {
        UPDATE_CANARY_CHECK_INTERVAL
    } else {
        UPDATE_CHECK_INTERVAL
    }
}

fn update_cdn_base() -> &'static str {
    let env_host = std::env::var("KIMI_CODE_OAUTH_HOST")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("KIMI_OAUTH_HOST").ok().filter(|v| !v.is_empty()));
    let global = match env_host {
        Some(host) => host.trim().trim_end_matches('/') == "https://auth.kimi.ai",
        None => std::fs::read_to_string(kimi_home().join("region"))
            .map(|v| v.trim() == "global")
            .unwrap_or(false),
    };
    if global {
        "https://code.kimi.ai/kimi-code"
    } else {
        "https://code.kimi.com/kimi-code"
    }
}

fn update_feed_url() -> String {
    format!("{}/desktop/", update_cdn_base())
}

fn update_log(message: &str) {
    let _ = std::fs::create_dir_all(telemetry_logs_dir());
    let path = telemetry_logs_dir().join("desktop-update.log");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "[{}] {}", telemetry_now_ms(), message);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum UpdateState {
    Idle,
    Available,
    Downloading,
    Downloaded,
    Error,
}

fn update_state_name(state: UpdateState) -> &'static str {
    match state {
        UpdateState::Idle => "idle",
        UpdateState::Available => "available",
        UpdateState::Downloading => "downloading",
        UpdateState::Downloaded => "downloaded",
        UpdateState::Error => "error",
    }
}

#[derive(Clone, Debug)]
struct UpdateStatus {
    state: UpdateState,
    version: Option<String>,
    percent: Option<u32>,
    message: Option<String>,
    release_date: Option<String>,
    notes_zh: Option<String>,
    notes_en: Option<String>,
}

struct UpdateShared {
    current: UpdateStatus,
    feed: Option<UpdateFeed>,
    downloaded_path: Option<PathBuf>,
    manually_approved: Option<String>,
    auto_download_in_flight: bool,
    checking: bool,
    downloading: bool,
    install_pending: bool,
    notes_requested_for: Option<String>,
}

fn update_shared() -> &'static std::sync::Mutex<UpdateShared> {
    static SHARED: OnceLock<std::sync::Mutex<UpdateShared>> = OnceLock::new();
    SHARED.get_or_init(|| {
        std::sync::Mutex::new(UpdateShared {
            current: UpdateStatus::idle(),
            feed: None,
            downloaded_path: None,
            manually_approved: None,
            auto_download_in_flight: false,
            checking: false,
            downloading: false,
            install_pending: false,
            notes_requested_for: None,
        })
    })
}

fn update_lock() -> std::sync::MutexGuard<'static, UpdateShared> {
    update_shared()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn update_set_status(tx: &Sender<BackendMsg>, next: UpdateStatus, error_class: Option<&str>) {
    let status = {
        let mut shared = update_lock();
        let previous_state = shared.current.state;
        let mut next = next;
        if next.notes_zh.is_none()
            && next.notes_en.is_none()
            && next.version.is_some()
            && next.version == shared.current.version
        {
            next.notes_zh = shared.current.notes_zh.clone();
            next.notes_en = shared.current.notes_en.clone();
        }
        let changed = next.state != previous_state;
        shared.current = next.clone();
        if changed {
            let mut properties = json!({
                "state": update_state_name(next.state),
                "from_version": env!("CARGO_PKG_VERSION"),
                "to_version": next.version,
                "prev_state": update_state_name(previous_state),
            });
            if next.state == UpdateState::Error {
                properties["error_class"] = json!(error_class.unwrap_or("Error"));
            }
            track_desktop_event("update_status_changed", properties);
        }
        next
    };
    let _ = tx.send(BackendMsg::UpdateStatusChanged(status));
}

fn update_send_outcome(
    tx: &Sender<BackendMsg>,
    outcome: &str,
    version: Option<String>,
    message: Option<String>,
) {
    let _ = tx.send(BackendMsg::UpdateCheckOutcome(
        outcome.to_string(),
        version,
        message,
    ));
}

fn update_auto_download_enabled() -> bool {
    read_ui_state_value()
        .get("updateAutoDownload")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn update_write_ui_state_key(key: &str, value: Value) {
    let path = kimi_home().join("desktop-ui-state.json");
    let mut object = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default(),
        Err(_) => serde_json::Map::new(),
    };
    object.insert(key.to_string(), value);
    let _ = std::fs::write(&path, Value::Object(object).to_string());
}

fn update_skipped_version() -> Option<String> {
    read_ui_state_value()
        .get("updateSkippedVersion")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn update_parse_semver(version: &str) -> Option<(Vec<u64>, Vec<String>)> {
    let core = version.trim().trim_start_matches('v').split('+').next().unwrap_or("");
    let (core, prerelease) = match core.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (core, None),
    };
    if core.is_empty() {
        return None;
    }
    let mut numbers = Vec::new();
    for part in core.split('.') {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        numbers.push(part.parse::<u64>().ok()?);
    }
    let identifiers = match prerelease {
        Some(p) => {
            if p.is_empty() {
                return None;
            }
            p.split('.').map(|s| s.to_string()).collect()
        }
        None => Vec::new(),
    };
    Some((numbers, identifiers))
}

fn update_semver_cmp(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    let (a_nums, a_pre) = update_parse_semver(a)?;
    let (b_nums, b_pre) = update_parse_semver(b)?;
    let len = a_nums.len().max(b_nums.len());
    for i in 0..len {
        let x = a_nums.get(i).copied().unwrap_or(0);
        let y = b_nums.get(i).copied().unwrap_or(0);
        if x != y {
            return Some(x.cmp(&y));
        }
    }
    match (a_pre.is_empty(), b_pre.is_empty()) {
        (true, true) => Some(Ordering::Equal),
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        (false, false) => {
            let len = a_pre.len().max(b_pre.len());
            for i in 0..len {
                let (Some(x), Some(y)) = (a_pre.get(i), b_pre.get(i)) else {
                    return Some(if a_pre.len() < b_pre.len() {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    });
                };
                if x == y {
                    continue;
                }
                let x_num = x.parse::<u64>().ok().filter(|_| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()));
                let y_num = y.parse::<u64>().ok().filter(|_| !y.is_empty() && y.chars().all(|c| c.is_ascii_digit()));
                return Some(match (x_num, y_num) {
                    (Some(xn), Some(yn)) => xn.cmp(&yn),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => x.cmp(y),
                });
            }
            Some(Ordering::Equal)
        }
    }
}

fn update_is_newer(current: &str, candidate: &str) -> bool {
    update_channel_from_version(candidate) == update_channel_from_version(current)
        && update_semver_cmp(candidate, current) == Some(std::cmp::Ordering::Greater)
}

fn update_rollout_bucket(device_id: &str, version: &str) -> u32 {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(format!("{device_id}:{version}").as_bytes());
    u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 100
}

#[derive(Clone, Debug)]
struct UpdateRolloutBatch {
    percent: i64,
    delay_seconds: i64,
}

fn update_rollout_delay(batches: &[UpdateRolloutBatch], bucket: u32) -> i64 {
    let mut cumulative: i64 = 0;
    let mut longest: i64 = 0;
    for batch in batches {
        cumulative += batch.percent;
        longest = longest.max(batch.delay_seconds);
        if (bucket as i64) < cumulative {
            return batch.delay_seconds.max(0);
        }
    }
    if batches.is_empty() {
        0
    } else {
        longest.max(UNCOVERED_ROLLOUT_DELAY_SECONDS)
    }
}

fn update_parse_rollout(value: &Value) -> Option<Vec<UpdateRolloutBatch>> {
    let arr = value.as_array()?;
    let mut rollout = Vec::new();
    for batch in arr {
        let object = batch.as_object()?;
        let percent = object.get("percent").and_then(Value::as_i64)?;
        if !(0..=100).contains(&percent) {
            return None;
        }
        let delay_seconds = object.get("delaySeconds").and_then(Value::as_i64)?;
        if delay_seconds < 0 {
            return None;
        }
        rollout.push(UpdateRolloutBatch {
            percent,
            delay_seconds,
        });
    }
    Some(rollout)
}

fn update_iso_ms(iso: &str) -> Option<i64> {
    let secs = parse_iso_secs(iso)?;
    let mut ms = secs * 1000;
    if let Some(dot) = iso.find('.') {
        let frac: String = iso[dot + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if !frac.is_empty() {
            let mut value: i64 = frac.parse().ok()?;
            if frac.len() > 3 {
                value /= 10i64.pow((frac.len() - 3) as u32);
            } else {
                for _ in frac.len()..3 {
                    value *= 10;
                }
            }
            ms += value;
        }
    }
    Some(ms)
}

fn update_rollout_eligible(
    rollout: Option<&Value>,
    published_at: Option<&str>,
    version: &str,
    device_id: &str,
    now_ms: i64,
) -> bool {
    let batches = match rollout.and_then(update_parse_rollout) {
        Some(batches) if !batches.is_empty() => batches,
        _ => return true,
    };
    let Some(published_at) = published_at else {
        return true;
    };
    let Some(published_ms) = update_iso_ms(published_at) else {
        return true;
    };
    let delay_seconds =
        update_rollout_delay(&batches, update_rollout_bucket(device_id, version));
    now_ms >= published_ms + delay_seconds * 1000
}

#[derive(Clone, Debug)]
struct UpdateFeedFile {
    url: String,
    sha512: String,
    size: Option<u64>,
}

#[derive(Clone, Debug)]
struct UpdateFeed {
    version: String,
    files: Vec<UpdateFeedFile>,
    packages: Vec<(String, UpdateFeedFile)>,
    release_date: Option<String>,
    sha512_fallback: String,
    rollout: Option<Value>,
    published_at: Option<String>,
}

fn uy_indent(line: &str) -> usize {
    line.bytes().take_while(|b| *b == b' ').count()
}

fn uy_skip(lines: &[&str], pos: &mut usize) {
    while *pos < lines.len() {
        let trimmed = lines[*pos].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" {
            *pos += 1;
        } else {
            break;
        }
    }
}

fn uy_unquote(text: &str) -> Option<String> {
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        Some(
            serde_json::from_str::<String>(text)
                .unwrap_or_else(|_| text[1..text.len() - 1].replace("\\\"", "\"")),
        )
    } else if text.len() >= 2 && text.starts_with('\'') && text.ends_with('\'') {
        Some(text[1..text.len() - 1].replace("''", "'"))
    } else {
        None
    }
}

fn uy_split_key(text: &str) -> Option<(String, String)> {
    let bytes = text.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut depth: i32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if in_double && c == '\\' {
            escaped = true;
            i += 1;
            continue;
        }
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '[' | '{' if !in_single && !in_double => depth += 1,
            ']' | '}' if !in_single && !in_double => depth -= 1,
            ':' if !in_single && !in_double && depth == 0 => {
                if i + 1 >= bytes.len() || bytes[i + 1] == b' ' {
                    let key_raw = text[..i].trim();
                    if key_raw.is_empty() {
                        return None;
                    }
                    let key = uy_unquote(key_raw).unwrap_or_else(|| key_raw.to_string());
                    return Some((key, text[i + 1..].trim_start().to_string()));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn uy_flow_split(inner: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth: i32 = 0;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut start = 0;
    for (i, c) in inner.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double && c == '\\' {
            escaped = true;
            continue;
        }
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '[' | '{' if !in_single && !in_double => depth += 1,
            ']' | '}' if !in_single && !in_double => depth -= 1,
            ',' if !in_single && !in_double && depth == 0 => {
                parts.push(inner[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = inner[start..].trim().to_string();
    if !last.is_empty() || parts.is_empty() {
        parts.push(last);
    }
    parts
}

fn uy_scalar(text: &str) -> Option<Value> {
    let text = text.trim();
    if text.starts_with('[') || text.starts_with('{') {
        return uy_flow(text);
    }
    if let Some(unquoted) = uy_unquote(text) {
        return Some(Value::String(unquoted));
    }
    match text {
        "true" => return Some(Value::Bool(true)),
        "false" => return Some(Value::Bool(false)),
        "null" | "~" | "" => return Some(Value::Null),
        _ => {}
    }
    if let Ok(int) = text.parse::<i64>() {
        return Some(json!(int));
    }
    if let Ok(float) = text.parse::<f64>() {
        if float.is_finite() {
            return Some(json!(float));
        }
    }
    Some(Value::String(text.to_string()))
}

fn uy_flow(text: &str) -> Option<Value> {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
        if inner.trim().is_empty() {
            return Some(Value::Array(Vec::new()));
        }
        let mut out = Vec::new();
        for part in uy_flow_split(inner) {
            out.push(uy_scalar(&part)?);
        }
        return Some(Value::Array(out));
    }
    if let Some(inner) = text.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
        let mut object = serde_json::Map::new();
        if !inner.trim().is_empty() {
            for part in uy_flow_split(inner) {
                let (key, value) = uy_split_key(part.trim())?;
                object.insert(key, uy_scalar(&value)?);
            }
        }
        return Some(Value::Object(object));
    }
    None
}

fn uy_is_block_header(rest: &str) -> bool {
    matches!(rest, "|" | "|-" | "|+" | ">" | ">-" | ">+")
}

fn uy_block_scalar(lines: &[&str], pos: &mut usize, key_indent: usize, header: &str) -> Option<Value> {
    let folded = header.starts_with('>');
    let strip_final = header.ends_with('-');
    let mut collected: Vec<String> = Vec::new();
    let mut content_indent: Option<usize> = None;
    while *pos < lines.len() {
        let line = lines[*pos];
        if line.trim().is_empty() {
            collected.push(String::new());
            *pos += 1;
            continue;
        }
        let indent = uy_indent(line);
        match content_indent {
            None => {
                if indent <= key_indent {
                    break;
                }
                content_indent = Some(indent);
                collected.push(line[indent..].to_string());
            }
            Some(ci) => {
                if indent < ci {
                    break;
                }
                collected.push(line[ci..].to_string());
            }
        }
        *pos += 1;
    }
    while collected.last().map(|s| s.is_empty()).unwrap_or(false) {
        collected.pop();
    }
    let text = if folded {
        collected.join(" ")
    } else {
        collected.join("\n")
    };
    let text = if strip_final || text.is_empty() {
        text
    } else {
        format!("{text}\n")
    };
    Some(Value::String(text))
}

fn uy_value_after_key(lines: &[&str], pos: &mut usize, key_indent: usize, rest: &str) -> Option<Value> {
    let rest = rest.trim();
    if rest.is_empty() {
        let mut look = *pos;
        uy_skip(lines, &mut look);
        if look >= lines.len() {
            return Some(Value::Null);
        }
        let next_indent = uy_indent(lines[look]);
        if next_indent > key_indent {
            return uy_block(lines, pos, key_indent + 1);
        }
        if next_indent == key_indent {
            let content = &lines[look][next_indent..];
            if content == "-" || content.starts_with("- ") {
                return uy_list(lines, pos, key_indent);
            }
        }
        return Some(Value::Null);
    }
    if uy_is_block_header(rest) {
        return uy_block_scalar(lines, pos, key_indent, rest);
    }
    uy_scalar(rest)
}

fn uy_map(lines: &[&str], pos: &mut usize, indent: usize, first: Option<String>) -> Option<Value> {
    let mut object = serde_json::Map::new();
    let mut pending = first;
    loop {
        let line_text = if let Some(first) = pending.take() {
            first
        } else {
            uy_skip(lines, pos);
            if *pos >= lines.len() {
                break;
            }
            let line_indent = uy_indent(lines[*pos]);
            if line_indent != indent {
                break;
            }
            let content = lines[*pos][line_indent..].trim_end();
            if content == "-" || content.starts_with("- ") {
                break;
            }
            let text = content.to_string();
            *pos += 1;
            text
        };
        let (key, rest) = uy_split_key(&line_text)?;
        let value = uy_value_after_key(lines, pos, indent, &rest)?;
        object.insert(key, value);
    }
    Some(Value::Object(object))
}

fn uy_list(lines: &[&str], pos: &mut usize, indent: usize) -> Option<Value> {
    let mut arr = Vec::new();
    loop {
        uy_skip(lines, pos);
        if *pos >= lines.len() {
            break;
        }
        let line_indent = uy_indent(lines[*pos]);
        if line_indent != indent {
            break;
        }
        let content = lines[*pos][line_indent..].trim_end();
        if !(content == "-" || content.starts_with("- ")) {
            break;
        }
        let after = if content == "-" { "" } else { &content[2..] };
        let after_trimmed = after.trim_start();
        let item_col = line_indent + (content.len() - after_trimmed.len());
        if after_trimmed.is_empty() {
            *pos += 1;
            arr.push(uy_block(lines, pos, indent + 1)?);
        } else if uy_split_key(after_trimmed).is_some() {
            let first = after_trimmed.to_string();
            *pos += 1;
            arr.push(uy_map(lines, pos, item_col, Some(first))?);
        } else {
            let scalar = after_trimmed.to_string();
            *pos += 1;
            arr.push(uy_scalar(&scalar)?);
        }
    }
    Some(Value::Array(arr))
}

fn uy_block(lines: &[&str], pos: &mut usize, min_indent: usize) -> Option<Value> {
    uy_skip(lines, pos);
    if *pos >= lines.len() {
        return Some(Value::Null);
    }
    let indent = uy_indent(lines[*pos]);
    if indent < min_indent {
        return Some(Value::Null);
    }
    let content = lines[*pos][indent..].trim_end().to_string();
    if content == "-" || content.starts_with("- ") {
        return uy_list(lines, pos, indent);
    }
    if uy_split_key(&content).is_some() {
        return uy_map(lines, pos, indent, None);
    }
    *pos += 1;
    uy_scalar(&content)
}

fn update_yaml_parse(text: &str) -> Option<Value> {
    let lines: Vec<&str> = text.lines().collect();
    let mut pos = 0;
    uy_block(&lines, &mut pos, 0)
}

fn parse_update_feed(text: &str) -> Option<UpdateFeed> {
    let root = update_yaml_parse(text)?;
    let object = root.as_object()?;
    let version = object.get("version")?.as_str()?.to_string();
    let parse_file = |value: &Value| -> Option<UpdateFeedFile> {
        Some(UpdateFeedFile {
            url: value.get("url")?.as_str()?.to_string(),
            sha512: value
                .get("sha512")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            size: value.get("size").and_then(Value::as_u64),
        })
    };
    let mut files = Vec::new();
    if let Some(arr) = object.get("files").and_then(Value::as_array) {
        for entry in arr {
            if let Some(file) = parse_file(entry) {
                files.push(file);
            }
        }
    }
    let mut packages = Vec::new();
    if let Some(map) = object.get("packages").and_then(Value::as_object) {
        for (arch, entry) in map {
            if let Some(file) = parse_file(entry) {
                packages.push((arch.clone(), file));
            }
        }
    }
    Some(UpdateFeed {
        version,
        files,
        packages,
        release_date: object
            .get("releaseDate")
            .and_then(Value::as_str)
            .map(|s| s.to_string()),
        sha512_fallback: object
            .get("sha512")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        rollout: object.get("rollout").cloned(),
        published_at: object
            .get("publishedAt")
            .and_then(Value::as_str)
            .map(|s| s.to_string()),
    })
}

fn update_arch_token() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    }
}

fn update_file_matches_platform(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if cfg!(windows) {
        lower.contains("win") && lower.ends_with(".exe")
    } else if cfg!(target_os = "macos") {
        lower.contains("mac") && lower.ends_with(".dmg")
    } else if cfg!(target_os = "linux") {
        lower.contains("linux")
            && (lower.ends_with(".appimage") || lower.ends_with(".deb") || lower.ends_with(".rpm"))
    } else {
        true
    }
}

fn update_pick_file(feed: &UpdateFeed) -> Option<UpdateFeedFile> {
    let arch = update_arch_token();
    for (package_arch, file) in &feed.packages {
        if package_arch == arch {
            return Some(file.clone());
        }
    }
    let candidates: Vec<&UpdateFeedFile> = feed
        .files
        .iter()
        .filter(|f| update_file_matches_platform(&f.url))
        .collect();
    if candidates.len() > 1 {
        if let Some(file) = candidates.iter().find(|f| f.url.to_ascii_lowercase().contains(arch)) {
            return Some((*file).clone());
        }
    }
    if let Some(file) = candidates.into_iter().next() {
        return Some(file.clone());
    }
    feed.files.first().cloned()
}

fn update_fetch_text(url: &str, timeout: Duration) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(url)
        .header("User-Agent", "kimi-code-desktop-updater")
        .send()
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    response.text().map_err(|e| e.to_string())
}

fn update_percent(done: u64, total: u64) -> u32 {
    if total == 0 {
        return 0;
    }
    (((done as f64) / (total as f64)) * 100.0).round().clamp(0.0, 100.0) as u32
}

fn update_copy_with_progress<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    total: Option<u64>,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    let mut buffer = vec![0u8; UPDATE_DOWNLOAD_CHUNK];
    let mut done: u64 = 0;
    loop {
        let read = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        writer.write_all(&buffer[..read]).map_err(|e| e.to_string())?;
        done += read as u64;
        on_progress(done, total);
    }
    Ok(done)
}

fn update_base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

fn update_sha512_b64_file(path: &Path) -> Option<String> {
    use sha2::Digest as _;
    let mut hasher = sha2::Sha512::new();
    let mut file = std::fs::File::open(path).ok()?;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buffer[..n]),
            Err(_) => return None,
        }
    }
    Some(update_base64_encode(&hasher.finalize()))
}

fn update_verify_sha512(path: &Path, expected_b64: &str) -> bool {
    let expected = expected_b64.trim();
    if expected.is_empty() {
        return false;
    }
    update_sha512_b64_file(path).map(|actual| actual == expected).unwrap_or(false)
}

fn update_installer_path(version: &str, file_url: &str) -> PathBuf {
    let name = file_url.rsplit('/').next().unwrap_or("installer");
    let name = name.split('?').next().unwrap_or(name);
    std::env::temp_dir().join(format!("kimi-code-update-{version}-{name}"))
}

fn update_file_url(feed_url: &str, file_url: &str) -> String {
    if file_url.starts_with("http://") || file_url.starts_with("https://") {
        file_url.to_string()
    } else {
        format!("{feed_url}{file_url}")
    }
}

fn update_download_to_file(
    tx: &Sender<BackendMsg>,
    url: &str,
    dest: &Path,
    total_hint: Option<u64>,
    version: &str,
    release_date: &Option<String>,
) -> Result<(), String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client
        .get(url)
        .header("User-Agent", "kimi-code-desktop-updater")
        .send()
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let total = response.content_length().or(total_hint);
    let mut out = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let version = version.to_string();
    let release_date = release_date.clone();
    let tx_progress = tx.clone();
    let mut last_percent: Option<u32> = None;
    update_copy_with_progress(&mut response, &mut out, total, |done, total| {
        if let Some(total) = total.filter(|t| *t > 0) {
            let percent = update_percent(done, total);
            if last_percent != Some(percent) {
                last_percent = Some(percent);
                let mut status = UpdateStatus::new(
                    UpdateState::Downloading,
                    Some(version.clone()),
                    release_date.clone(),
                );
                status.percent = Some(percent);
                update_set_status(&tx_progress, status, None);
            }
        }
    })?;
    Ok(())
}

fn update_fetch_release_notes(version: &str) -> (Option<String>, Option<String>) {
    let base = format!("{}/desktop/binaries/{version}/", update_cdn_base());
    let fetch = |lang: &'static str| {
        let base = base.clone();
        std::thread::spawn(move || {
            update_fetch_text(&format!("{base}changelog.{lang}.md"), UPDATE_RELEASE_NOTES_TIMEOUT).ok()
        })
    };
    let zh_handle = fetch("zh");
    let en_handle = fetch("en");
    (
        zh_handle.join().ok().flatten(),
        en_handle.join().ok().flatten(),
    )
}

fn update_request_notes(tx: &Sender<BackendMsg>, version: &str) {
    {
        let mut shared = update_lock();
        if shared.notes_requested_for.as_deref() == Some(version) {
            return;
        }
        shared.notes_requested_for = Some(version.to_string());
    }
    let tx = tx.clone();
    let version = version.to_string();
    std::thread::spawn(move || {
        let (zh, en) = update_fetch_release_notes(&version);
        if zh.is_none() && en.is_none() {
            let mut shared = update_lock();
            if shared.notes_requested_for.as_deref() == Some(version.as_str()) {
                shared.notes_requested_for = None;
            }
            return;
        }
        let current_version = update_lock().current.version.clone();
        if current_version.as_deref() == Some(version.as_str()) {
            let mut status = update_lock().current.clone();
            status.notes_zh = zh;
            status.notes_en = en;
            update_set_status(&tx, status, None);
        }
    });
}

fn update_expected_sha512(feed: &UpdateFeed, file: &UpdateFeedFile) -> String {
    if !file.sha512.is_empty() {
        file.sha512.clone()
    } else {
        feed.sha512_fallback.clone()
    }
}

fn update_download_worker(tx: Sender<BackendMsg>) {
    let (feed, file, version, release_date) = {
        let mut shared = update_lock();
        if shared.downloading || shared.install_pending {
            return;
        }
        let current = shared.current.clone();
        if current.state != UpdateState::Available && current.state != UpdateState::Error {
            return;
        }
        let Some(feed) = shared.feed.clone() else {
            return;
        };
        let Some(file) = update_pick_file(&feed) else {
            return;
        };
        let version = current
            .version
            .clone()
            .unwrap_or_else(|| feed.version.clone());
        let release_date = current
            .release_date
            .clone()
            .or_else(|| feed.release_date.clone());
        shared.downloading = true;
        shared.auto_download_in_flight = false;
        (feed, file, version, release_date)
    };
    let mut downloading = UpdateStatus::new(UpdateState::Downloading, Some(version.clone()), release_date.clone());
    downloading.percent = Some(0);
    update_set_status(&tx, downloading, None);
    update_log(&format!("update download started: {version}"));
    let dest = update_installer_path(&version, &file.url);
    let url = update_file_url(&update_feed_url(), &file.url);
    let result = update_download_to_file(&tx, &url, &dest, file.size, &version, &release_date).and_then(|()| {
        let expected = update_expected_sha512(&feed, &file);
        if expected.trim().is_empty() {
            let _ = std::fs::remove_file(&dest);
            return Err("update feed missing sha512".to_string());
        }
        if update_verify_sha512(&dest, &expected) {
            Ok(())
        } else {
            let _ = std::fs::remove_file(&dest);
            Err("update sha512 mismatch".to_string())
        }
    });
    match result {
        Ok(()) => {
            {
                let mut shared = update_lock();
                shared.downloading = false;
                shared.downloaded_path = Some(dest);
                if shared.manually_approved.as_deref() == Some(version.as_str()) {
                    shared.manually_approved = None;
                }
            }
            update_set_status(
                &tx,
                UpdateStatus::new(UpdateState::Downloaded, Some(version.clone()), release_date),
                None,
            );
            update_log(&format!("update downloaded: {version}"));
            update_request_notes(&tx, &version);
        }
        Err(message) => {
            {
                let mut shared = update_lock();
                shared.downloading = false;
            }
            update_log(&format!("update download failed: {message}"));
            let mut status = UpdateStatus::new(UpdateState::Error, Some(version), release_date);
            status.message = Some(message);
            update_set_status(&tx, status, Some("Error"));
        }
    }
}

fn update_start_download(tx: Sender<BackendMsg>) {
    {
        let shared = update_lock();
        if shared.downloading {
            return;
        }
        if shared.current.state != UpdateState::Available && shared.current.state != UpdateState::Error {
            return;
        }
    }
    std::thread::spawn(move || update_download_worker(tx));
}

fn update_check_worker(tx: Sender<BackendMsg>, manual: bool) {
    if !update_supported() {
        if manual {
            update_send_outcome(&tx, "unsupported", None, None);
        }
        return;
    }
    {
        let mut shared = update_lock();
        if shared.checking {
            update_log("previous update check still running — skipping this round");
            if manual {
                update_send_outcome(
                    &tx,
                    "error",
                    None,
                    Some("previous update check still running".to_string()),
                );
            }
            return;
        }
        shared.checking = true;
    }
    update_do_check(&tx, manual);
    update_lock().checking = false;
}

fn update_do_check(tx: &Sender<BackendMsg>, manual: bool) {
    let channel = update_channel_from_version(env!("CARGO_PKG_VERSION"));
    let url = format!("{}{channel}.yml", update_feed_url());
    let timeout = if manual {
        UPDATE_MANUAL_CHECK_TIMEOUT
    } else {
        UPDATE_BACKGROUND_CHECK_TIMEOUT
    };
    let text = match update_fetch_text(&url, timeout) {
        Ok(text) => text,
        Err(error) => {
            if manual {
                let message = if timeout == UPDATE_MANUAL_CHECK_TIMEOUT && error.to_lowercase().contains("timed out") {
                    "update check timed out".to_string()
                } else {
                    error
                };
                update_send_outcome(tx, "error", None, Some(message));
            } else {
                update_log(&format!("background update check failed: {error}"));
            }
            return;
        }
    };
    let Some(feed) = parse_update_feed(&text) else {
        if manual {
            update_send_outcome(tx, "error", None, Some("malformed update feed".to_string()));
        } else {
            update_log("background update check failed: malformed update feed");
        }
        return;
    };
    if !update_is_newer(env!("CARGO_PKG_VERSION"), &feed.version) {
        {
            let mut shared = update_lock();
            shared.auto_download_in_flight = false;
        }
        let current_state = update_lock().current.state;
        if current_state == UpdateState::Available || current_state == UpdateState::Error {
            update_set_status(tx, UpdateStatus::idle(), None);
        }
        if manual {
            update_send_outcome(tx, "latest", None, None);
        }
        return;
    }
    let manually_approved = update_lock().manually_approved.clone();
    let bypass_rollout = manual || manually_approved.as_deref() == Some(feed.version.as_str());
    if !bypass_rollout
        && !update_rollout_eligible(
            feed.rollout.as_ref(),
            feed.published_at.as_deref(),
            &feed.version,
            &kimi_device_id(),
            telemetry_now_ms(),
        )
    {
        update_log(&format!("update held by rollout: {}", feed.version));
        return;
    }
    let version = feed.version.clone();
    let release_date = feed.release_date.clone();
    let auto_download = update_auto_download_enabled();
    {
        let mut shared = update_lock();
        shared.feed = Some(feed);
        if manual {
            shared.manually_approved = Some(version.clone());
        } else if shared.manually_approved.as_deref() != Some(version.as_str()) {
            shared.manually_approved = None;
        }
        shared.auto_download_in_flight = auto_download;
    }
    let existing = update_lock().current.clone();
    if (existing.state == UpdateState::Downloading
        || existing.state == UpdateState::Downloaded)
        && existing.version.as_deref() == Some(version.as_str())
    {
        if manual {
            update_send_outcome(tx, "available", Some(version.clone()), None);
        }
        return;
    }
    update_set_status(
        tx,
        UpdateStatus::new(UpdateState::Available, Some(version.clone()), release_date),
        None,
    );
    update_log(&format!("update available: {version}"));
    update_request_notes(tx, &version);
    if manual {
        update_send_outcome(tx, "available", Some(version.clone()), None);
    }
    if auto_download {
        update_download_worker(tx.clone());
    }
}

fn update_launch_installer(path: &Path) -> bool {
    if cfg!(windows) {
        Command::new(path).arg("/S").spawn().is_ok()
    } else {
        false
    }
}

fn start_update_checks(tx: Sender<BackendMsg>) {
    if !update_supported() {
        return;
    }
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(UPDATE_INITIAL_DELAY_MS));
        loop {
            update_check_worker(tx.clone(), false);
            std::thread::sleep(update_check_interval());
        }
    });
}
const UPDATE_INITIAL_DELAY_MS: u64 = 10_000;

const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(4 * 60 * 60);

const UPDATE_CANARY_CHECK_INTERVAL: Duration = Duration::from_secs(30 * 60);

const UPDATE_MANUAL_CHECK_TIMEOUT: Duration = Duration::from_secs(30);

const UPDATE_BACKGROUND_CHECK_TIMEOUT: Duration = Duration::from_secs(60);

const UPDATE_RELEASE_NOTES_TIMEOUT: Duration = Duration::from_secs(15);

const UPDATE_DOWNLOAD_CHUNK: usize = 64 * 1024;

const UNCOVERED_ROLLOUT_DELAY_SECONDS: i64 = 86_400;

fn update_is_preview_version(version: &str) -> bool {
    version.contains("-preview.")
}

fn update_is_canary_version(version: &str) -> bool {
    version.contains("-canary.")
}

fn update_channel_from_version(version: &str) -> &'static str {
    match version.split('-').nth(1).map(|s| s.split('.').next().unwrap_or("")) {
        Some("canary") => "canary",
        Some("preview") => "preview",
        _ => "latest",
    }
}

fn update_supported() -> bool {
    !update_is_preview_version(env!("CARGO_PKG_VERSION"))
}

fn update_check_interval() -> Duration {
    if update_channel_from_version(env!("CARGO_PKG_VERSION")) == "canary" {
        UPDATE_CANARY_CHECK_INTERVAL
    } else {
        UPDATE_CHECK_INTERVAL
    }
}

fn update_cdn_base() -> &'static str {
    let env_host = std::env::var("KIMI_CODE_OAUTH_HOST")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("KIMI_OAUTH_HOST").ok().filter(|v| !v.is_empty()));
    let global = match env_host {
        Some(host) => host.trim().trim_end_matches('/') == "https://auth.kimi.ai",
        None => std::fs::read_to_string(kimi_home().join("region"))
            .map(|v| v.trim() == "global")
            .unwrap_or(false),
    };
    if global {
        "https://code.kimi.ai/kimi-code"
    } else {
        "https://code.kimi.com/kimi-code"
    }
}

fn update_feed_url() -> String {
    format!("{}/desktop/", update_cdn_base())
}

fn update_log(message: &str) {
    let _ = std::fs::create_dir_all(telemetry_logs_dir());
    let path = telemetry_logs_dir().join("desktop-update.log");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "[{}] {}", telemetry_now_ms(), message);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum UpdateState {
    Idle,
    Available,
    Downloading,
    Downloaded,
    Error,
}

fn update_state_name(state: UpdateState) -> &'static str {
    match state {
        UpdateState::Idle => "idle",
        UpdateState::Available => "available",
        UpdateState::Downloading => "downloading",
        UpdateState::Downloaded => "downloaded",
        UpdateState::Error => "error",
    }
}

#[derive(Clone, Debug)]
struct UpdateStatus {
    state: UpdateState,
    version: Option<String>,
    percent: Option<u32>,
    message: Option<String>,
    release_date: Option<String>,
    notes_zh: Option<String>,
    notes_en: Option<String>,
}

struct UpdateShared {
    current: UpdateStatus,
    feed: Option<UpdateFeed>,
    downloaded_path: Option<PathBuf>,
    manually_approved: Option<String>,
    auto_download_in_flight: bool,
    checking: bool,
    downloading: bool,
    install_pending: bool,
    notes_requested_for: Option<String>,
}

fn update_shared() -> &'static std::sync::Mutex<UpdateShared> {
    static SHARED: OnceLock<std::sync::Mutex<UpdateShared>> = OnceLock::new();
    SHARED.get_or_init(|| {
        std::sync::Mutex::new(UpdateShared {
            current: UpdateStatus::idle(),
            feed: None,
            downloaded_path: None,
            manually_approved: None,
            auto_download_in_flight: false,
            checking: false,
            downloading: false,
            install_pending: false,
            notes_requested_for: None,
        })
    })
}

fn update_lock() -> std::sync::MutexGuard<'static, UpdateShared> {
    update_shared()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn update_set_status(tx: &Sender<BackendMsg>, next: UpdateStatus, error_class: Option<&str>) {
    let status = {
        let mut shared = update_lock();
        let previous_state = shared.current.state;
        let mut next = next;
        if next.notes_zh.is_none()
            && next.notes_en.is_none()
            && next.version.is_some()
            && next.version == shared.current.version
        {
            next.notes_zh = shared.current.notes_zh.clone();
            next.notes_en = shared.current.notes_en.clone();
        }
        let changed = next.state != previous_state;
        shared.current = next.clone();
        if changed {
            let mut properties = json!({
                "state": update_state_name(next.state),
                "from_version": env!("CARGO_PKG_VERSION"),
                "to_version": next.version,
                "prev_state": update_state_name(previous_state),
            });
            if next.state == UpdateState::Error {
                properties["error_class"] = json!(error_class.unwrap_or("Error"));
            }
            track_desktop_event("update_status_changed", properties);
        }
        next
    };
    let _ = tx.send(BackendMsg::UpdateStatusChanged(status));
}

fn update_send_outcome(
    tx: &Sender<BackendMsg>,
    outcome: &str,
    version: Option<String>,
    message: Option<String>,
) {
    let _ = tx.send(BackendMsg::UpdateCheckOutcome(
        outcome.to_string(),
        version,
        message,
    ));
}

fn update_auto_download_enabled() -> bool {
    read_ui_state_value()
        .get("updateAutoDownload")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn update_write_ui_state_key(key: &str, value: Value) {
    let path = kimi_home().join("desktop-ui-state.json");
    let mut object = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default(),
        Err(_) => serde_json::Map::new(),
    };
    object.insert(key.to_string(), value);
    let _ = std::fs::write(&path, Value::Object(object).to_string());
}

fn update_skipped_version() -> Option<String> {
    read_ui_state_value()
        .get("updateSkippedVersion")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn update_parse_semver(version: &str) -> Option<(Vec<u64>, Vec<String>)> {
    let core = version.trim().trim_start_matches('v').split('+').next().unwrap_or("");
    let (core, prerelease) = match core.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (core, None),
    };
    if core.is_empty() {
        return None;
    }
    let mut numbers = Vec::new();
    for part in core.split('.') {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        numbers.push(part.parse::<u64>().ok()?);
    }
    let identifiers = match prerelease {
        Some(p) => {
            if p.is_empty() {
                return None;
            }
            p.split('.').map(|s| s.to_string()).collect()
        }
        None => Vec::new(),
    };
    Some((numbers, identifiers))
}

fn update_semver_cmp(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    let (a_nums, a_pre) = update_parse_semver(a)?;
    let (b_nums, b_pre) = update_parse_semver(b)?;
    let len = a_nums.len().max(b_nums.len());
    for i in 0..len {
        let x = a_nums.get(i).copied().unwrap_or(0);
        let y = b_nums.get(i).copied().unwrap_or(0);
        if x != y {
            return Some(x.cmp(&y));
        }
    }
    match (a_pre.is_empty(), b_pre.is_empty()) {
        (true, true) => Some(Ordering::Equal),
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        (false, false) => {
            let len = a_pre.len().max(b_pre.len());
            for i in 0..len {
                let (Some(x), Some(y)) = (a_pre.get(i), b_pre.get(i)) else {
                    return Some(if a_pre.len() < b_pre.len() {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    });
                };
                if x == y {
                    continue;
                }
                let x_num = x.parse::<u64>().ok().filter(|_| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()));
                let y_num = y.parse::<u64>().ok().filter(|_| !y.is_empty() && y.chars().all(|c| c.is_ascii_digit()));
                return Some(match (x_num, y_num) {
                    (Some(xn), Some(yn)) => xn.cmp(&yn),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => x.cmp(y),
                });
            }
            Some(Ordering::Equal)
        }
    }
}

fn update_is_newer(current: &str, candidate: &str) -> bool {
    update_channel_from_version(candidate) == update_channel_from_version(current)
        && update_semver_cmp(candidate, current) == Some(std::cmp::Ordering::Greater)
}

fn update_rollout_bucket(device_id: &str, version: &str) -> u32 {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(format!("{device_id}:{version}").as_bytes());
    u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 100
}

#[derive(Clone, Debug)]
struct UpdateRolloutBatch {
    percent: i64,
    delay_seconds: i64,
}

fn update_rollout_delay(batches: &[UpdateRolloutBatch], bucket: u32) -> i64 {
    let mut cumulative: i64 = 0;
    let mut longest: i64 = 0;
    for batch in batches {
        cumulative += batch.percent;
        longest = longest.max(batch.delay_seconds);
        if (bucket as i64) < cumulative {
            return batch.delay_seconds.max(0);
        }
    }
    if batches.is_empty() {
        0
    } else {
        longest.max(UNCOVERED_ROLLOUT_DELAY_SECONDS)
    }
}

fn update_parse_rollout(value: &Value) -> Option<Vec<UpdateRolloutBatch>> {
    let arr = value.as_array()?;
    let mut rollout = Vec::new();
    for batch in arr {
        let object = batch.as_object()?;
        let percent = object.get("percent").and_then(Value::as_i64)?;
        if !(0..=100).contains(&percent) {
            return None;
        }
        let delay_seconds = object.get("delaySeconds").and_then(Value::as_i64)?;
        if delay_seconds < 0 {
            return None;
        }
        rollout.push(UpdateRolloutBatch {
            percent,
            delay_seconds,
        });
    }
    Some(rollout)
}

fn update_iso_ms(iso: &str) -> Option<i64> {
    let secs = parse_iso_secs(iso)?;
    let mut ms = secs * 1000;
    if let Some(dot) = iso.find('.') {
        let frac: String = iso[dot + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if !frac.is_empty() {
            let mut value: i64 = frac.parse().ok()?;
            if frac.len() > 3 {
                value /= 10i64.pow((frac.len() - 3) as u32);
            } else {
                for _ in frac.len()..3 {
                    value *= 10;
                }
            }
            ms += value;
        }
    }
    Some(ms)
}

fn update_rollout_eligible(
    rollout: Option<&Value>,
    published_at: Option<&str>,
    version: &str,
    device_id: &str,
    now_ms: i64,
) -> bool {
    let batches = match rollout.and_then(update_parse_rollout) {
        Some(batches) if !batches.is_empty() => batches,
        _ => return true,
    };
    let Some(published_at) = published_at else {
        return true;
    };
    let Some(published_ms) = update_iso_ms(published_at) else {
        return true;
    };
    let delay_seconds =
        update_rollout_delay(&batches, update_rollout_bucket(device_id, version));
    now_ms >= published_ms + delay_seconds * 1000
}

#[derive(Clone, Debug)]
struct UpdateFeedFile {
    url: String,
    sha512: String,
    size: Option<u64>,
}

#[derive(Clone, Debug)]
struct UpdateFeed {
    version: String,
    files: Vec<UpdateFeedFile>,
    packages: Vec<(String, UpdateFeedFile)>,
    release_date: Option<String>,
    sha512_fallback: String,
    rollout: Option<Value>,
    published_at: Option<String>,
}

fn uy_indent(line: &str) -> usize {
    line.bytes().take_while(|b| *b == b' ').count()
}

fn uy_skip(lines: &[&str], pos: &mut usize) {
    while *pos < lines.len() {
        let trimmed = lines[*pos].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" {
            *pos += 1;
        } else {
            break;
        }
    }
}

fn uy_unquote(text: &str) -> Option<String> {
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        Some(
            serde_json::from_str::<String>(text)
                .unwrap_or_else(|_| text[1..text.len() - 1].replace("\\\"", "\"")),
        )
    } else if text.len() >= 2 && text.starts_with('\'') && text.ends_with('\'') {
        Some(text[1..text.len() - 1].replace("''", "'"))
    } else {
        None
    }
}

fn uy_split_key(text: &str) -> Option<(String, String)> {
    let bytes = text.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut depth: i32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if in_double && c == '\\' {
            escaped = true;
            i += 1;
            continue;
        }
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '[' | '{' if !in_single && !in_double => depth += 1,
            ']' | '}' if !in_single && !in_double => depth -= 1,
            ':' if !in_single && !in_double && depth == 0 => {
                if i + 1 >= bytes.len() || bytes[i + 1] == b' ' {
                    let key_raw = text[..i].trim();
                    if key_raw.is_empty() {
                        return None;
                    }
                    let key = uy_unquote(key_raw).unwrap_or_else(|| key_raw.to_string());
                    return Some((key, text[i + 1..].trim_start().to_string()));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn uy_flow_split(inner: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth: i32 = 0;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut start = 0;
    for (i, c) in inner.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double && c == '\\' {
            escaped = true;
            continue;
        }
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '[' | '{' if !in_single && !in_double => depth += 1,
            ']' | '}' if !in_single && !in_double => depth -= 1,
            ',' if !in_single && !in_double && depth == 0 => {
                parts.push(inner[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = inner[start..].trim().to_string();
    if !last.is_empty() || parts.is_empty() {
        parts.push(last);
    }
    parts
}

fn uy_scalar(text: &str) -> Option<Value> {
    let text = text.trim();
    if text.starts_with('[') || text.starts_with('{') {
        return uy_flow(text);
    }
    if let Some(unquoted) = uy_unquote(text) {
        return Some(Value::String(unquoted));
    }
    match text {
        "true" => return Some(Value::Bool(true)),
        "false" => return Some(Value::Bool(false)),
        "null" | "~" | "" => return Some(Value::Null),
        _ => {}
    }
    if let Ok(int) = text.parse::<i64>() {
        return Some(json!(int));
    }
    if let Ok(float) = text.parse::<f64>() {
        if float.is_finite() {
            return Some(json!(float));
        }
    }
    Some(Value::String(text.to_string()))
}

fn uy_flow(text: &str) -> Option<Value> {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
        if inner.trim().is_empty() {
            return Some(Value::Array(Vec::new()));
        }
        let mut out = Vec::new();
        for part in uy_flow_split(inner) {
            out.push(uy_scalar(&part)?);
        }
        return Some(Value::Array(out));
    }
    if let Some(inner) = text.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
        let mut object = serde_json::Map::new();
        if !inner.trim().is_empty() {
            for part in uy_flow_split(inner) {
                let (key, value) = uy_split_key(part.trim())?;
                object.insert(key, uy_scalar(&value)?);
            }
        }
        return Some(Value::Object(object));
    }
    None
}

fn uy_is_block_header(rest: &str) -> bool {
    matches!(rest, "|" | "|-" | "|+" | ">" | ">-" | ">+")
}

fn uy_block_scalar(lines: &[&str], pos: &mut usize, key_indent: usize, header: &str) -> Option<Value> {
    let folded = header.starts_with('>');
    let strip_final = header.ends_with('-');
    let mut collected: Vec<String> = Vec::new();
    let mut content_indent: Option<usize> = None;
    while *pos < lines.len() {
        let line = lines[*pos];
        if line.trim().is_empty() {
            collected.push(String::new());
            *pos += 1;
            continue;
        }
        let indent = uy_indent(line);
        match content_indent {
            None => {
                if indent <= key_indent {
                    break;
                }
                content_indent = Some(indent);
                collected.push(line[indent..].to_string());
            }
            Some(ci) => {
                if indent < ci {
                    break;
                }
                collected.push(line[ci..].to_string());
            }
        }
        *pos += 1;
    }
    while collected.last().map(|s| s.is_empty()).unwrap_or(false) {
        collected.pop();
    }
    let text = if folded {
        collected.join(" ")
    } else {
        collected.join("\n")
    };
    let text = if strip_final || text.is_empty() {
        text
    } else {
        format!("{text}\n")
    };
    Some(Value::String(text))
}

fn uy_value_after_key(lines: &[&str], pos: &mut usize, key_indent: usize, rest: &str) -> Option<Value> {
    let rest = rest.trim();
    if rest.is_empty() {
        let mut look = *pos;
        uy_skip(lines, &mut look);
        if look >= lines.len() {
            return Some(Value::Null);
        }
        let next_indent = uy_indent(lines[look]);
        if next_indent > key_indent {
            return uy_block(lines, pos, key_indent + 1);
        }
        if next_indent == key_indent {
            let content = &lines[look][next_indent..];
            if content == "-" || content.starts_with("- ") {
                return uy_list(lines, pos, key_indent);
            }
        }
        return Some(Value::Null);
    }
    if uy_is_block_header(rest) {
        return uy_block_scalar(lines, pos, key_indent, rest);
    }
    uy_scalar(rest)
}

fn uy_map(lines: &[&str], pos: &mut usize, indent: usize, first: Option<String>) -> Option<Value> {
    let mut object = serde_json::Map::new();
    let mut pending = first;
    loop {
        let line_text = if let Some(first) = pending.take() {
            first
        } else {
            uy_skip(lines, pos);
            if *pos >= lines.len() {
                break;
            }
            let line_indent = uy_indent(lines[*pos]);
            if line_indent != indent {
                break;
            }
            let content = lines[*pos][line_indent..].trim_end();
            if content == "-" || content.starts_with("- ") {
                break;
            }
            let text = content.to_string();
            *pos += 1;
            text
        };
        let (key, rest) = uy_split_key(&line_text)?;
        let value = uy_value_after_key(lines, pos, indent, &rest)?;
        object.insert(key, value);
    }
    Some(Value::Object(object))
}

fn uy_list(lines: &[&str], pos: &mut usize, indent: usize) -> Option<Value> {
    let mut arr = Vec::new();
    loop {
        uy_skip(lines, pos);
        if *pos >= lines.len() {
            break;
        }
        let line_indent = uy_indent(lines[*pos]);
        if line_indent != indent {
            break;
        }
        let content = lines[*pos][line_indent..].trim_end();
        if !(content == "-" || content.starts_with("- ")) {
            break;
        }
        let after = if content == "-" { "" } else { &content[2..] };
        let after_trimmed = after.trim_start();
        let item_col = line_indent + (content.len() - after_trimmed.len());
        if after_trimmed.is_empty() {
            *pos += 1;
            arr.push(uy_block(lines, pos, indent + 1)?);
        } else if uy_split_key(after_trimmed).is_some() {
            let first = after_trimmed.to_string();
            *pos += 1;
            arr.push(uy_map(lines, pos, item_col, Some(first))?);
        } else {
            let scalar = after_trimmed.to_string();
            *pos += 1;
            arr.push(uy_scalar(&scalar)?);
        }
    }
    Some(Value::Array(arr))
}

fn uy_block(lines: &[&str], pos: &mut usize, min_indent: usize) -> Option<Value> {
    uy_skip(lines, pos);
    if *pos >= lines.len() {
        return Some(Value::Null);
    }
    let indent = uy_indent(lines[*pos]);
    if indent < min_indent {
        return Some(Value::Null);
    }
    let content = lines[*pos][indent..].trim_end().to_string();
    if content == "-" || content.starts_with("- ") {
        return uy_list(lines, pos, indent);
    }
    if uy_split_key(&content).is_some() {
        return uy_map(lines, pos, indent, None);
    }
    *pos += 1;
    uy_scalar(&content)
}

fn update_yaml_parse(text: &str) -> Option<Value> {
    let lines: Vec<&str> = text.lines().collect();
    let mut pos = 0;
    uy_block(&lines, &mut pos, 0)
}

fn parse_update_feed(text: &str) -> Option<UpdateFeed> {
    let root = update_yaml_parse(text)?;
    let object = root.as_object()?;
    let version = object.get("version")?.as_str()?.to_string();
    let parse_file = |value: &Value| -> Option<UpdateFeedFile> {
        Some(UpdateFeedFile {
            url: value.get("url")?.as_str()?.to_string(),
            sha512: value
                .get("sha512")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            size: value.get("size").and_then(Value::as_u64),
        })
    };
    let mut files = Vec::new();
    if let Some(arr) = object.get("files").and_then(Value::as_array) {
        for entry in arr {
            if let Some(file) = parse_file(entry) {
                files.push(file);
            }
        }
    }
    let mut packages = Vec::new();
    if let Some(map) = object.get("packages").and_then(Value::as_object) {
        for (arch, entry) in map {
            if let Some(file) = parse_file(entry) {
                packages.push((arch.clone(), file));
            }
        }
    }
    Some(UpdateFeed {
        version,
        files,
        packages,
        release_date: object
            .get("releaseDate")
            .and_then(Value::as_str)
            .map(|s| s.to_string()),
        sha512_fallback: object
            .get("sha512")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        rollout: object.get("rollout").cloned(),
        published_at: object
            .get("publishedAt")
            .and_then(Value::as_str)
            .map(|s| s.to_string()),
    })
}

fn update_arch_token() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    }
}

fn update_file_matches_platform(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if cfg!(windows) {
        lower.contains("win") && lower.ends_with(".exe")
    } else if cfg!(target_os = "macos") {
        lower.contains("mac") && lower.ends_with(".dmg")
    } else if cfg!(target_os = "linux") {
        lower.contains("linux")
            && (lower.ends_with(".appimage") || lower.ends_with(".deb") || lower.ends_with(".rpm"))
    } else {
        true
    }
}

fn update_pick_file(feed: &UpdateFeed) -> Option<UpdateFeedFile> {
    let arch = update_arch_token();
    for (package_arch, file) in &feed.packages {
        if package_arch == arch {
            return Some(file.clone());
        }
    }
    let candidates: Vec<&UpdateFeedFile> = feed
        .files
        .iter()
        .filter(|f| update_file_matches_platform(&f.url))
        .collect();
    if candidates.len() > 1 {
        if let Some(file) = candidates.iter().find(|f| f.url.to_ascii_lowercase().contains(arch)) {
            return Some((*file).clone());
        }
    }
    if let Some(file) = candidates.into_iter().next() {
        return Some(file.clone());
    }
    feed.files.first().cloned()
}

fn update_fetch_text(url: &str, timeout: Duration) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(url)
        .header("User-Agent", "kimi-code-desktop-updater")
        .send()
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    response.text().map_err(|e| e.to_string())
}

fn update_percent(done: u64, total: u64) -> u32 {
    if total == 0 {
        return 0;
    }
    (((done as f64) / (total as f64)) * 100.0).round().clamp(0.0, 100.0) as u32
}

fn update_copy_with_progress<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    total: Option<u64>,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    let mut buffer = vec![0u8; UPDATE_DOWNLOAD_CHUNK];
    let mut done: u64 = 0;
    loop {
        let read = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        writer.write_all(&buffer[..read]).map_err(|e| e.to_string())?;
        done += read as u64;
        on_progress(done, total);
    }
    Ok(done)
}

fn update_base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

fn update_sha512_b64_file(path: &Path) -> Option<String> {
    use sha2::Digest as _;
    let mut hasher = sha2::Sha512::new();
    let mut file = std::fs::File::open(path).ok()?;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buffer[..n]),
            Err(_) => return None,
        }
    }
    Some(update_base64_encode(&hasher.finalize()))
}

fn update_verify_sha512(path: &Path, expected_b64: &str) -> bool {
    let expected = expected_b64.trim();
    if expected.is_empty() {
        return false;
    }
    update_sha512_b64_file(path).map(|actual| actual == expected).unwrap_or(false)
}

fn update_installer_path(version: &str, file_url: &str) -> PathBuf {
    let name = file_url.rsplit('/').next().unwrap_or("installer");
    let name = name.split('?').next().unwrap_or(name);
    std::env::temp_dir().join(format!("kimi-code-update-{version}-{name}"))
}

fn update_file_url(feed_url: &str, file_url: &str) -> String {
    if file_url.starts_with("http://") || file_url.starts_with("https://") {
        file_url.to_string()
    } else {
        format!("{feed_url}{file_url}")
    }
}

fn update_download_to_file(
    tx: &Sender<BackendMsg>,
    url: &str,
    dest: &Path,
    total_hint: Option<u64>,
    version: &str,
    release_date: &Option<String>,
) -> Result<(), String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client
        .get(url)
        .header("User-Agent", "kimi-code-desktop-updater")
        .send()
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let total = response.content_length().or(total_hint);
    let mut out = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let version = version.to_string();
    let release_date = release_date.clone();
    let tx_progress = tx.clone();
    let mut last_percent: Option<u32> = None;
    update_copy_with_progress(&mut response, &mut out, total, |done, total| {
        if let Some(total) = total.filter(|t| *t > 0) {
            let percent = update_percent(done, total);
            if last_percent != Some(percent) {
                last_percent = Some(percent);
                let mut status = UpdateStatus::new(
                    UpdateState::Downloading,
                    Some(version.clone()),
                    release_date.clone(),
                );
                status.percent = Some(percent);
                update_set_status(&tx_progress, status, None);
            }
        }
    })?;
    Ok(())
}

fn update_fetch_release_notes(version: &str) -> (Option<String>, Option<String>) {
    let base = format!("{}/desktop/binaries/{version}/", update_cdn_base());
    let fetch = |lang: &'static str| {
        let base = base.clone();
        std::thread::spawn(move || {
            update_fetch_text(&format!("{base}changelog.{lang}.md"), UPDATE_RELEASE_NOTES_TIMEOUT).ok()
        })
    };
    let zh_handle = fetch("zh");
    let en_handle = fetch("en");
    (
        zh_handle.join().ok().flatten(),
        en_handle.join().ok().flatten(),
    )
}

fn update_request_notes(tx: &Sender<BackendMsg>, version: &str) {
    {
        let mut shared = update_lock();
        if shared.notes_requested_for.as_deref() == Some(version) {
            return;
        }
        shared.notes_requested_for = Some(version.to_string());
    }
    let tx = tx.clone();
    let version = version.to_string();
    std::thread::spawn(move || {
        let (zh, en) = update_fetch_release_notes(&version);
        if zh.is_none() && en.is_none() {
            let mut shared = update_lock();
            if shared.notes_requested_for.as_deref() == Some(version.as_str()) {
                shared.notes_requested_for = None;
            }
            return;
        }
        let current_version = update_lock().current.version.clone();
        if current_version.as_deref() == Some(version.as_str()) {
            let mut status = update_lock().current.clone();
            status.notes_zh = zh;
            status.notes_en = en;
            update_set_status(&tx, status, None);
        }
    });
}

fn update_expected_sha512(feed: &UpdateFeed, file: &UpdateFeedFile) -> String {
    if !file.sha512.is_empty() {
        file.sha512.clone()
    } else {
        feed.sha512_fallback.clone()
    }
}

fn update_download_worker(tx: Sender<BackendMsg>) {
    let (feed, file, version, release_date) = {
        let mut shared = update_lock();
        if shared.downloading || shared.install_pending {
            return;
        }
        let current = shared.current.clone();
        if current.state != UpdateState::Available && current.state != UpdateState::Error {
            return;
        }
        let Some(feed) = shared.feed.clone() else {
            return;
        };
        let Some(file) = update_pick_file(&feed) else {
            return;
        };
        let version = current
            .version
            .clone()
            .unwrap_or_else(|| feed.version.clone());
        let release_date = current
            .release_date
            .clone()
            .or_else(|| feed.release_date.clone());
        shared.downloading = true;
        shared.auto_download_in_flight = false;
        (feed, file, version, release_date)
    };
    let mut downloading = UpdateStatus::new(UpdateState::Downloading, Some(version.clone()), release_date.clone());
    downloading.percent = Some(0);
    update_set_status(&tx, downloading, None);
    update_log(&format!("update download started: {version}"));
    let dest = update_installer_path(&version, &file.url);
    let url = update_file_url(&update_feed_url(), &file.url);
    let result = update_download_to_file(&tx, &url, &dest, file.size, &version, &release_date).and_then(|()| {
        let expected = update_expected_sha512(&feed, &file);
        if expected.trim().is_empty() {
            let _ = std::fs::remove_file(&dest);
            return Err("update feed missing sha512".to_string());
        }
        if update_verify_sha512(&dest, &expected) {
            Ok(())
        } else {
            let _ = std::fs::remove_file(&dest);
            Err("update sha512 mismatch".to_string())
        }
    });
    match result {
        Ok(()) => {
            {
                let mut shared = update_lock();
                shared.downloading = false;
                shared.downloaded_path = Some(dest);
                if shared.manually_approved.as_deref() == Some(version.as_str()) {
                    shared.manually_approved = None;
                }
            }
            update_set_status(
                &tx,
                UpdateStatus::new(UpdateState::Downloaded, Some(version.clone()), release_date),
                None,
            );
            update_log(&format!("update downloaded: {version}"));
            update_request_notes(&tx, &version);
        }
        Err(message) => {
            {
                let mut shared = update_lock();
                shared.downloading = false;
            }
            update_log(&format!("update download failed: {message}"));
            let mut status = UpdateStatus::new(UpdateState::Error, Some(version), release_date);
            status.message = Some(message);
            update_set_status(&tx, status, Some("Error"));
        }
    }
}

fn update_start_download(tx: Sender<BackendMsg>) {
    {
        let shared = update_lock();
        if shared.downloading {
            return;
        }
        if shared.current.state != UpdateState::Available && shared.current.state != UpdateState::Error {
            return;
        }
    }
    std::thread::spawn(move || update_download_worker(tx));
}

fn update_check_worker(tx: Sender<BackendMsg>, manual: bool) {
    if !update_supported() {
        if manual {
            update_send_outcome(&tx, "unsupported", None, None);
        }
        return;
    }
    {
        let mut shared = update_lock();
        if shared.checking {
            update_log("previous update check still running — skipping this round");
            if manual {
                update_send_outcome(
                    &tx,
                    "error",
                    None,
                    Some("previous update check still running".to_string()),
                );
            }
            return;
        }
        shared.checking = true;
    }
    update_do_check(&tx, manual);
    update_lock().checking = false;
}

fn update_do_check(tx: &Sender<BackendMsg>, manual: bool) {
    let channel = update_channel_from_version(env!("CARGO_PKG_VERSION"));
    let url = format!("{}{channel}.yml", update_feed_url());
    let timeout = if manual {
        UPDATE_MANUAL_CHECK_TIMEOUT
    } else {
        UPDATE_BACKGROUND_CHECK_TIMEOUT
    };
    let text = match update_fetch_text(&url, timeout) {
        Ok(text) => text,
        Err(error) => {
            if manual {
                let message = if timeout == UPDATE_MANUAL_CHECK_TIMEOUT && error.to_lowercase().contains("timed out") {
                    "update check timed out".to_string()
                } else {
                    error
                };
                update_send_outcome(tx, "error", None, Some(message));
            } else {
                update_log(&format!("background update check failed: {error}"));
            }
            return;
        }
    };
    let Some(feed) = parse_update_feed(&text) else {
        if manual {
            update_send_outcome(tx, "error", None, Some("malformed update feed".to_string()));
        } else {
            update_log("background update check failed: malformed update feed");
        }
        return;
    };
    if !update_is_newer(env!("CARGO_PKG_VERSION"), &feed.version) {
        {
            let mut shared = update_lock();
            shared.auto_download_in_flight = false;
        }
        let current_state = update_lock().current.state;
        if current_state == UpdateState::Available || current_state == UpdateState::Error {
            update_set_status(tx, UpdateStatus::idle(), None);
        }
        if manual {
            update_send_outcome(tx, "latest", None, None);
        }
        return;
    }
    let manually_approved = update_lock().manually_approved.clone();
    let bypass_rollout = manual || manually_approved.as_deref() == Some(feed.version.as_str());
    if !bypass_rollout
        && !update_rollout_eligible(
            feed.rollout.as_ref(),
            feed.published_at.as_deref(),
            &feed.version,
            &kimi_device_id(),
            telemetry_now_ms(),
        )
    {
        update_log(&format!("update held by rollout: {}", feed.version));
        return;
    }
    let version = feed.version.clone();
    let release_date = feed.release_date.clone();
    let auto_download = update_auto_download_enabled();
    {
        let mut shared = update_lock();
        shared.feed = Some(feed);
        if manual {
            shared.manually_approved = Some(version.clone());
        } else if shared.manually_approved.as_deref() != Some(version.as_str()) {
            shared.manually_approved = None;
        }
        shared.auto_download_in_flight = auto_download;
    }
    let existing = update_lock().current.clone();
    if (existing.state == UpdateState::Downloading
        || existing.state == UpdateState::Downloaded)
        && existing.version.as_deref() == Some(version.as_str())
    {
        if manual {
            update_send_outcome(tx, "available", Some(version.clone()), None);
        }
        return;
    }
    update_set_status(
        tx,
        UpdateStatus::new(UpdateState::Available, Some(version.clone()), release_date),
        None,
    );
    update_log(&format!("update available: {version}"));
    update_request_notes(tx, &version);
    if manual {
        update_send_outcome(tx, "available", Some(version.clone()), None);
    }
    if auto_download {
        update_download_worker(tx.clone());
    }
}

fn update_launch_installer(path: &Path) -> bool {
    if cfg!(windows) {
        Command::new(path).arg("/S").spawn().is_ok()
    } else {
        false
    }
}

fn start_update_checks(tx: Sender<BackendMsg>) {
    if !update_supported() {
        return;
    }
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(UPDATE_INITIAL_DELAY_MS));
        loop {
            update_check_worker(tx.clone(), false);
            std::thread::sleep(update_check_interval());
        }
    });
}
const UPDATE_INITIAL_DELAY_MS: u64 = 10_000;

const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(4 * 60 * 60);

const UPDATE_CANARY_CHECK_INTERVAL: Duration = Duration::from_secs(30 * 60);

const UPDATE_MANUAL_CHECK_TIMEOUT: Duration = Duration::from_secs(30);

const UPDATE_BACKGROUND_CHECK_TIMEOUT: Duration = Duration::from_secs(60);

const UPDATE_RELEASE_NOTES_TIMEOUT: Duration = Duration::from_secs(15);

const UPDATE_DOWNLOAD_CHUNK: usize = 64 * 1024;

const UNCOVERED_ROLLOUT_DELAY_SECONDS: i64 = 86_400;

fn update_is_preview_version(version: &str) -> bool {
    version.contains("-preview.")
}

fn update_is_canary_version(version: &str) -> bool {
    version.contains("-canary.")
}

fn update_channel_from_version(version: &str) -> &'static str {
    match version.split('-').nth(1).map(|s| s.split('.').next().unwrap_or("")) {
        Some("canary") => "canary",
        Some("preview") => "preview",
        _ => "latest",
    }
}

fn update_supported() -> bool {
    !update_is_preview_version(env!("CARGO_PKG_VERSION"))
}

fn update_check_interval() -> Duration {
    if update_channel_from_version(env!("CARGO_PKG_VERSION")) == "canary" {
        UPDATE_CANARY_CHECK_INTERVAL
    } else {
        UPDATE_CHECK_INTERVAL
    }
}

fn update_cdn_base() -> &'static str {
    let env_host = std::env::var("KIMI_CODE_OAUTH_HOST")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("KIMI_OAUTH_HOST").ok().filter(|v| !v.is_empty()));
    let global = match env_host {
        Some(host) => host.trim().trim_end_matches('/') == "https://auth.kimi.ai",
        None => std::fs::read_to_string(kimi_home().join("region"))
            .map(|v| v.trim() == "global")
            .unwrap_or(false),
    };
    if global {
        "https://code.kimi.ai/kimi-code"
    } else {
        "https://code.kimi.com/kimi-code"
    }
}

fn update_feed_url() -> String {
    format!("{}/desktop/", update_cdn_base())
}

fn update_log(message: &str) {
    let _ = std::fs::create_dir_all(telemetry_logs_dir());
    let path = telemetry_logs_dir().join("desktop-update.log");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "[{}] {}", telemetry_now_ms(), message);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum UpdateState {
    Idle,
    Available,
    Downloading,
    Downloaded,
    Error,
}

fn update_state_name(state: UpdateState) -> &'static str {
    match state {
        UpdateState::Idle => "idle",
        UpdateState::Available => "available",
        UpdateState::Downloading => "downloading",
        UpdateState::Downloaded => "downloaded",
        UpdateState::Error => "error",
    }
}

#[derive(Clone, Debug)]
struct UpdateStatus {
    state: UpdateState,
    version: Option<String>,
    percent: Option<u32>,
    message: Option<String>,
    release_date: Option<String>,
    notes_zh: Option<String>,
    notes_en: Option<String>,
}

struct UpdateShared {
    current: UpdateStatus,
    feed: Option<UpdateFeed>,
    downloaded_path: Option<PathBuf>,
    manually_approved: Option<String>,
    auto_download_in_flight: bool,
    checking: bool,
    downloading: bool,
    install_pending: bool,
    notes_requested_for: Option<String>,
}

fn update_shared() -> &'static std::sync::Mutex<UpdateShared> {
    static SHARED: OnceLock<std::sync::Mutex<UpdateShared>> = OnceLock::new();
    SHARED.get_or_init(|| {
        std::sync::Mutex::new(UpdateShared {
            current: UpdateStatus::idle(),
            feed: None,
            downloaded_path: None,
            manually_approved: None,
            auto_download_in_flight: false,
            checking: false,
            downloading: false,
            install_pending: false,
            notes_requested_for: None,
        })
    })
}

fn update_lock() -> std::sync::MutexGuard<'static, UpdateShared> {
    update_shared()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn update_set_status(tx: &Sender<BackendMsg>, next: UpdateStatus, error_class: Option<&str>) {
    let status = {
        let mut shared = update_lock();
        let previous_state = shared.current.state;
        let mut next = next;
        if next.notes_zh.is_none()
            && next.notes_en.is_none()
            && next.version.is_some()
            && next.version == shared.current.version
        {
            next.notes_zh = shared.current.notes_zh.clone();
            next.notes_en = shared.current.notes_en.clone();
        }
        let changed = next.state != previous_state;
        shared.current = next.clone();
        if changed {
            let mut properties = json!({
                "state": update_state_name(next.state),
                "from_version": env!("CARGO_PKG_VERSION"),
                "to_version": next.version,
                "prev_state": update_state_name(previous_state),
            });
            if next.state == UpdateState::Error {
                properties["error_class"] = json!(error_class.unwrap_or("Error"));
            }
            track_desktop_event("update_status_changed", properties);
        }
        next
    };
    let _ = tx.send(BackendMsg::UpdateStatusChanged(status));
}

fn update_send_outcome(
    tx: &Sender<BackendMsg>,
    outcome: &str,
    version: Option<String>,
    message: Option<String>,
) {
    let _ = tx.send(BackendMsg::UpdateCheckOutcome(
        outcome.to_string(),
        version,
        message,
    ));
}

fn update_auto_download_enabled() -> bool {
    read_ui_state_value()
        .get("updateAutoDownload")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn update_write_ui_state_key(key: &str, value: Value) {
    let path = kimi_home().join("desktop-ui-state.json");
    let mut object = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default(),
        Err(_) => serde_json::Map::new(),
    };
    object.insert(key.to_string(), value);
    let _ = std::fs::write(&path, Value::Object(object).to_string());
}

fn update_skipped_version() -> Option<String> {
    read_ui_state_value()
        .get("updateSkippedVersion")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn update_parse_semver(version: &str) -> Option<(Vec<u64>, Vec<String>)> {
    let core = version.trim().trim_start_matches('v').split('+').next().unwrap_or("");
    let (core, prerelease) = match core.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (core, None),
    };
    if core.is_empty() {
        return None;
    }
    let mut numbers = Vec::new();
    for part in core.split('.') {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        numbers.push(part.parse::<u64>().ok()?);
    }
    let identifiers = match prerelease {
        Some(p) => {
            if p.is_empty() {
                return None;
            }
            p.split('.').map(|s| s.to_string()).collect()
        }
        None => Vec::new(),
    };
    Some((numbers, identifiers))
}

fn update_semver_cmp(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    let (a_nums, a_pre) = update_parse_semver(a)?;
    let (b_nums, b_pre) = update_parse_semver(b)?;
    let len = a_nums.len().max(b_nums.len());
    for i in 0..len {
        let x = a_nums.get(i).copied().unwrap_or(0);
        let y = b_nums.get(i).copied().unwrap_or(0);
        if x != y {
            return Some(x.cmp(&y));
        }
    }
    match (a_pre.is_empty(), b_pre.is_empty()) {
        (true, true) => Some(Ordering::Equal),
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        (false, false) => {
            let len = a_pre.len().max(b_pre.len());
            for i in 0..len {
                let (Some(x), Some(y)) = (a_pre.get(i), b_pre.get(i)) else {
                    return Some(if a_pre.len() < b_pre.len() {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    });
                };
                if x == y {
                    continue;
                }
                let x_num = x.parse::<u64>().ok().filter(|_| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()));
                let y_num = y.parse::<u64>().ok().filter(|_| !y.is_empty() && y.chars().all(|c| c.is_ascii_digit()));
                return Some(match (x_num, y_num) {
                    (Some(xn), Some(yn)) => xn.cmp(&yn),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => x.cmp(y),
                });
            }
            Some(Ordering::Equal)
        }
    }
}

fn update_is_newer(current: &str, candidate: &str) -> bool {
    update_channel_from_version(candidate) == update_channel_from_version(current)
        && update_semver_cmp(candidate, current) == Some(std::cmp::Ordering::Greater)
}

fn update_rollout_bucket(device_id: &str, version: &str) -> u32 {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(format!("{device_id}:{version}").as_bytes());
    u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 100
}

#[derive(Clone, Debug)]
struct UpdateRolloutBatch {
    percent: i64,
    delay_seconds: i64,
}

fn update_rollout_delay(batches: &[UpdateRolloutBatch], bucket: u32) -> i64 {
    let mut cumulative: i64 = 0;
    let mut longest: i64 = 0;
    for batch in batches {
        cumulative += batch.percent;
        longest = longest.max(batch.delay_seconds);
        if (bucket as i64) < cumulative {
            return batch.delay_seconds.max(0);
        }
    }
    if batches.is_empty() {
        0
    } else {
        longest.max(UNCOVERED_ROLLOUT_DELAY_SECONDS)
    }
}

fn update_parse_rollout(value: &Value) -> Option<Vec<UpdateRolloutBatch>> {
    let arr = value.as_array()?;
    let mut rollout = Vec::new();
    for batch in arr {
        let object = batch.as_object()?;
        let percent = object.get("percent").and_then(Value::as_i64)?;
        if !(0..=100).contains(&percent) {
            return None;
        }
        let delay_seconds = object.get("delaySeconds").and_then(Value::as_i64)?;
        if delay_seconds < 0 {
            return None;
        }
        rollout.push(UpdateRolloutBatch {
            percent,
            delay_seconds,
        });
    }
    Some(rollout)
}

fn update_iso_ms(iso: &str) -> Option<i64> {
    let secs = parse_iso_secs(iso)?;
    let mut ms = secs * 1000;
    if let Some(dot) = iso.find('.') {
        let frac: String = iso[dot + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if !frac.is_empty() {
            let mut value: i64 = frac.parse().ok()?;
            if frac.len() > 3 {
                value /= 10i64.pow((frac.len() - 3) as u32);
            } else {
                for _ in frac.len()..3 {
                    value *= 10;
                }
            }
            ms += value;
        }
    }
    Some(ms)
}

fn update_rollout_eligible(
    rollout: Option<&Value>,
    published_at: Option<&str>,
    version: &str,
    device_id: &str,
    now_ms: i64,
) -> bool {
    let batches = match rollout.and_then(update_parse_rollout) {
        Some(batches) if !batches.is_empty() => batches,
        _ => return true,
    };
    let Some(published_at) = published_at else {
        return true;
    };
    let Some(published_ms) = update_iso_ms(published_at) else {
        return true;
    };
    let delay_seconds =
        update_rollout_delay(&batches, update_rollout_bucket(device_id, version));
    now_ms >= published_ms + delay_seconds * 1000
}

#[derive(Clone, Debug)]
struct UpdateFeedFile {
    url: String,
    sha512: String,
    size: Option<u64>,
}

#[derive(Clone, Debug)]
struct UpdateFeed {
    version: String,
    files: Vec<UpdateFeedFile>,
    packages: Vec<(String, UpdateFeedFile)>,
    release_date: Option<String>,
    sha512_fallback: String,
    rollout: Option<Value>,
    published_at: Option<String>,
}

fn uy_indent(line: &str) -> usize {
    line.bytes().take_while(|b| *b == b' ').count()
}

fn uy_skip(lines: &[&str], pos: &mut usize) {
    while *pos < lines.len() {
        let trimmed = lines[*pos].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" {
            *pos += 1;
        } else {
            break;
        }
    }
}

fn uy_unquote(text: &str) -> Option<String> {
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        Some(
            serde_json::from_str::<String>(text)
                .unwrap_or_else(|_| text[1..text.len() - 1].replace("\\\"", "\"")),
        )
    } else if text.len() >= 2 && text.starts_with('\'') && text.ends_with('\'') {
        Some(text[1..text.len() - 1].replace("''", "'"))
    } else {
        None
    }
}

fn uy_split_key(text: &str) -> Option<(String, String)> {
    let bytes = text.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut depth: i32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if in_double && c == '\\' {
            escaped = true;
            i += 1;
            continue;
        }
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '[' | '{' if !in_single && !in_double => depth += 1,
            ']' | '}' if !in_single && !in_double => depth -= 1,
            ':' if !in_single && !in_double && depth == 0 => {
                if i + 1 >= bytes.len() || bytes[i + 1] == b' ' {
                    let key_raw = text[..i].trim();
                    if key_raw.is_empty() {
                        return None;
                    }
                    let key = uy_unquote(key_raw).unwrap_or_else(|| key_raw.to_string());
                    return Some((key, text[i + 1..].trim_start().to_string()));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn uy_flow_split(inner: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth: i32 = 0;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut start = 0;
    for (i, c) in inner.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double && c == '\\' {
            escaped = true;
            continue;
        }
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '[' | '{' if !in_single && !in_double => depth += 1,
            ']' | '}' if !in_single && !in_double => depth -= 1,
            ',' if !in_single && !in_double && depth == 0 => {
                parts.push(inner[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = inner[start..].trim().to_string();
    if !last.is_empty() || parts.is_empty() {
        parts.push(last);
    }
    parts
}

fn uy_scalar(text: &str) -> Option<Value> {
    let text = text.trim();
    if text.starts_with('[') || text.starts_with('{') {
        return uy_flow(text);
    }
    if let Some(unquoted) = uy_unquote(text) {
        return Some(Value::String(unquoted));
    }
    match text {
        "true" => return Some(Value::Bool(true)),
        "false" => return Some(Value::Bool(false)),
        "null" | "~" | "" => return Some(Value::Null),
        _ => {}
    }
    if let Ok(int) = text.parse::<i64>() {
        return Some(json!(int));
    }
    if let Ok(float) = text.parse::<f64>() {
        if float.is_finite() {
            return Some(json!(float));
        }
    }
    Some(Value::String(text.to_string()))
}

fn uy_flow(text: &str) -> Option<Value> {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
        if inner.trim().is_empty() {
            return Some(Value::Array(Vec::new()));
        }
        let mut out = Vec::new();
        for part in uy_flow_split(inner) {
            out.push(uy_scalar(&part)?);
        }
        return Some(Value::Array(out));
    }
    if let Some(inner) = text.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
        let mut object = serde_json::Map::new();
        if !inner.trim().is_empty() {
            for part in uy_flow_split(inner) {
                let (key, value) = uy_split_key(part.trim())?;
                object.insert(key, uy_scalar(&value)?);
            }
        }
        return Some(Value::Object(object));
    }
    None
}

fn uy_is_block_header(rest: &str) -> bool {
    matches!(rest, "|" | "|-" | "|+" | ">" | ">-" | ">+")
}

fn uy_block_scalar(lines: &[&str], pos: &mut usize, key_indent: usize, header: &str) -> Option<Value> {
    let folded = header.starts_with('>');
    let strip_final = header.ends_with('-');
    let mut collected: Vec<String> = Vec::new();
    let mut content_indent: Option<usize> = None;
    while *pos < lines.len() {
        let line = lines[*pos];
        if line.trim().is_empty() {
            collected.push(String::new());
            *pos += 1;
            continue;
        }
        let indent = uy_indent(line);
        match content_indent {
            None => {
                if indent <= key_indent {
                    break;
                }
                content_indent = Some(indent);
                collected.push(line[indent..].to_string());
            }
            Some(ci) => {
                if indent < ci {
                    break;
                }
                collected.push(line[ci..].to_string());
            }
        }
        *pos += 1;
    }
    while collected.last().map(|s| s.is_empty()).unwrap_or(false) {
        collected.pop();
    }
    let text = if folded {
        collected.join(" ")
    } else {
        collected.join("\n")
    };
    let text = if strip_final || text.is_empty() {
        text
    } else {
        format!("{text}\n")
    };
    Some(Value::String(text))
}

fn uy_value_after_key(lines: &[&str], pos: &mut usize, key_indent: usize, rest: &str) -> Option<Value> {
    let rest = rest.trim();
    if rest.is_empty() {
        let mut look = *pos;
        uy_skip(lines, &mut look);
        if look >= lines.len() {
            return Some(Value::Null);
        }
        let next_indent = uy_indent(lines[look]);
        if next_indent > key_indent {
            return uy_block(lines, pos, key_indent + 1);
        }
        if next_indent == key_indent {
            let content = &lines[look][next_indent..];
            if content == "-" || content.starts_with("- ") {
                return uy_list(lines, pos, key_indent);
            }
        }
        return Some(Value::Null);
    }
    if uy_is_block_header(rest) {
        return uy_block_scalar(lines, pos, key_indent, rest);
    }
    uy_scalar(rest)
}

fn uy_map(lines: &[&str], pos: &mut usize, indent: usize, first: Option<String>) -> Option<Value> {
    let mut object = serde_json::Map::new();
    let mut pending = first;
    loop {
        let line_text = if let Some(first) = pending.take() {
            first
        } else {
            uy_skip(lines, pos);
            if *pos >= lines.len() {
                break;
            }
            let line_indent = uy_indent(lines[*pos]);
            if line_indent != indent {
                break;
            }
            let content = lines[*pos][line_indent..].trim_end();
            if content == "-" || content.starts_with("- ") {
                break;
            }
            let text = content.to_string();
            *pos += 1;
            text
        };
        let (key, rest) = uy_split_key(&line_text)?;
        let value = uy_value_after_key(lines, pos, indent, &rest)?;
        object.insert(key, value);
    }
    Some(Value::Object(object))
}

fn uy_list(lines: &[&str], pos: &mut usize, indent: usize) -> Option<Value> {
    let mut arr = Vec::new();
    loop {
        uy_skip(lines, pos);
        if *pos >= lines.len() {
            break;
        }
        let line_indent = uy_indent(lines[*pos]);
        if line_indent != indent {
            break;
        }
        let content = lines[*pos][line_indent..].trim_end();
        if !(content == "-" || content.starts_with("- ")) {
            break;
        }
        let after = if content == "-" { "" } else { &content[2..] };
        let after_trimmed = after.trim_start();
        let item_col = line_indent + (content.len() - after_trimmed.len());
        if after_trimmed.is_empty() {
            *pos += 1;
            arr.push(uy_block(lines, pos, indent + 1)?);
        } else if uy_split_key(after_trimmed).is_some() {
            let first = after_trimmed.to_string();
            *pos += 1;
            arr.push(uy_map(lines, pos, item_col, Some(first))?);
        } else {
            let scalar = after_trimmed.to_string();
            *pos += 1;
            arr.push(uy_scalar(&scalar)?);
        }
    }
    Some(Value::Array(arr))
}

fn uy_block(lines: &[&str], pos: &mut usize, min_indent: usize) -> Option<Value> {
    uy_skip(lines, pos);
    if *pos >= lines.len() {
        return Some(Value::Null);
    }
    let indent = uy_indent(lines[*pos]);
    if indent < min_indent {
        return Some(Value::Null);
    }
    let content = lines[*pos][indent..].trim_end().to_string();
    if content == "-" || content.starts_with("- ") {
        return uy_list(lines, pos, indent);
    }
    if uy_split_key(&content).is_some() {
        return uy_map(lines, pos, indent, None);
    }
    *pos += 1;
    uy_scalar(&content)
}

fn update_yaml_parse(text: &str) -> Option<Value> {
    let lines: Vec<&str> = text.lines().collect();
    let mut pos = 0;
    uy_block(&lines, &mut pos, 0)
}

fn parse_update_feed(text: &str) -> Option<UpdateFeed> {
    let root = update_yaml_parse(text)?;
    let object = root.as_object()?;
    let version = object.get("version")?.as_str()?.to_string();
    let parse_file = |value: &Value| -> Option<UpdateFeedFile> {
        Some(UpdateFeedFile {
            url: value.get("url")?.as_str()?.to_string(),
            sha512: value
                .get("sha512")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            size: value.get("size").and_then(Value::as_u64),
        })
    };
    let mut files = Vec::new();
    if let Some(arr) = object.get("files").and_then(Value::as_array) {
        for entry in arr {
            if let Some(file) = parse_file(entry) {
                files.push(file);
            }
        }
    }
    let mut packages = Vec::new();
    if let Some(map) = object.get("packages").and_then(Value::as_object) {
        for (arch, entry) in map {
            if let Some(file) = parse_file(entry) {
                packages.push((arch.clone(), file));
            }
        }
    }
    Some(UpdateFeed {
        version,
        files,
        packages,
        release_date: object
            .get("releaseDate")
            .and_then(Value::as_str)
            .map(|s| s.to_string()),
        sha512_fallback: object
            .get("sha512")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        rollout: object.get("rollout").cloned(),
        published_at: object
            .get("publishedAt")
            .and_then(Value::as_str)
            .map(|s| s.to_string()),
    })
}

fn update_arch_token() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    }
}

fn update_file_matches_platform(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if cfg!(windows) {
        lower.contains("win") && lower.ends_with(".exe")
    } else if cfg!(target_os = "macos") {
        lower.contains("mac") && lower.ends_with(".dmg")
    } else if cfg!(target_os = "linux") {
        lower.contains("linux")
            && (lower.ends_with(".appimage") || lower.ends_with(".deb") || lower.ends_with(".rpm"))
    } else {
        true
    }
}

fn update_pick_file(feed: &UpdateFeed) -> Option<UpdateFeedFile> {
    let arch = update_arch_token();
    for (package_arch, file) in &feed.packages {
        if package_arch == arch {
            return Some(file.clone());
        }
    }
    let candidates: Vec<&UpdateFeedFile> = feed
        .files
        .iter()
        .filter(|f| update_file_matches_platform(&f.url))
        .collect();
    if candidates.len() > 1 {
        if let Some(file) = candidates.iter().find(|f| f.url.to_ascii_lowercase().contains(arch)) {
            return Some((*file).clone());
        }
    }
    if let Some(file) = candidates.into_iter().next() {
        return Some(file.clone());
    }
    feed.files.first().cloned()
}

fn update_fetch_text(url: &str, timeout: Duration) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(url)
        .header("User-Agent", "kimi-code-desktop-updater")
        .send()
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    response.text().map_err(|e| e.to_string())
}

fn update_percent(done: u64, total: u64) -> u32 {
    if total == 0 {
        return 0;
    }
    (((done as f64) / (total as f64)) * 100.0).round().clamp(0.0, 100.0) as u32
}

fn update_copy_with_progress<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    total: Option<u64>,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    let mut buffer = vec![0u8; UPDATE_DOWNLOAD_CHUNK];
    let mut done: u64 = 0;
    loop {
        let read = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        writer.write_all(&buffer[..read]).map_err(|e| e.to_string())?;
        done += read as u64;
        on_progress(done, total);
    }
    Ok(done)
}

fn update_base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

fn update_sha512_b64_file(path: &Path) -> Option<String> {
    use sha2::Digest as _;
    let mut hasher = sha2::Sha512::new();
    let mut file = std::fs::File::open(path).ok()?;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buffer[..n]),
            Err(_) => return None,
        }
    }
    Some(update_base64_encode(&hasher.finalize()))
}

fn update_verify_sha512(path: &Path, expected_b64: &str) -> bool {
    let expected = expected_b64.trim();
    if expected.is_empty() {
        return false;
    }
    update_sha512_b64_file(path).map(|actual| actual == expected).unwrap_or(false)
}

fn update_installer_path(version: &str, file_url: &str) -> PathBuf {
    let name = file_url.rsplit('/').next().unwrap_or("installer");
    let name = name.split('?').next().unwrap_or(name);
    std::env::temp_dir().join(format!("kimi-code-update-{version}-{name}"))
}

fn update_file_url(feed_url: &str, file_url: &str) -> String {
    if file_url.starts_with("http://") || file_url.starts_with("https://") {
        file_url.to_string()
    } else {
        format!("{feed_url}{file_url}")
    }
}

fn update_download_to_file(
    tx: &Sender<BackendMsg>,
    url: &str,
    dest: &Path,
    total_hint: Option<u64>,
    version: &str,
    release_date: &Option<String>,
) -> Result<(), String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client
        .get(url)
        .header("User-Agent", "kimi-code-desktop-updater")
        .send()
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let total = response.content_length().or(total_hint);
    let mut out = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let version = version.to_string();
    let release_date = release_date.clone();
    let tx_progress = tx.clone();
    let mut last_percent: Option<u32> = None;
    update_copy_with_progress(&mut response, &mut out, total, |done, total| {
        if let Some(total) = total.filter(|t| *t > 0) {
            let percent = update_percent(done, total);
            if last_percent != Some(percent) {
                last_percent = Some(percent);
                let mut status = UpdateStatus::new(
                    UpdateState::Downloading,
                    Some(version.clone()),
                    release_date.clone(),
                );
                status.percent = Some(percent);
                update_set_status(&tx_progress, status, None);
            }
        }
    })?;
    Ok(())
}

fn update_fetch_release_notes(version: &str) -> (Option<String>, Option<String>) {
    let base = format!("{}/desktop/binaries/{version}/", update_cdn_base());
    let fetch = |lang: &'static str| {
        let base = base.clone();
        std::thread::spawn(move || {
            update_fetch_text(&format!("{base}changelog.{lang}.md"), UPDATE_RELEASE_NOTES_TIMEOUT).ok()
        })
    };
    let zh_handle = fetch("zh");
    let en_handle = fetch("en");
    (
        zh_handle.join().ok().flatten(),
        en_handle.join().ok().flatten(),
    )
}

fn update_request_notes(tx: &Sender<BackendMsg>, version: &str) {
    {
        let mut shared = update_lock();
        if shared.notes_requested_for.as_deref() == Some(version) {
            return;
        }
        shared.notes_requested_for = Some(version.to_string());
    }
    let tx = tx.clone();
    let version = version.to_string();
    std::thread::spawn(move || {
        let (zh, en) = update_fetch_release_notes(&version);
        if zh.is_none() && en.is_none() {
            let mut shared = update_lock();
            if shared.notes_requested_for.as_deref() == Some(version.as_str()) {
                shared.notes_requested_for = None;
            }
            return;
        }
        let current_version = update_lock().current.version.clone();
        if current_version.as_deref() == Some(version.as_str()) {
            let mut status = update_lock().current.clone();
            status.notes_zh = zh;
            status.notes_en = en;
            update_set_status(&tx, status, None);
        }
    });
}

fn update_expected_sha512(feed: &UpdateFeed, file: &UpdateFeedFile) -> String {
    if !file.sha512.is_empty() {
        file.sha512.clone()
    } else {
        feed.sha512_fallback.clone()
    }
}

fn update_download_worker(tx: Sender<BackendMsg>) {
    let (feed, file, version, release_date) = {
        let mut shared = update_lock();
        if shared.downloading || shared.install_pending {
            return;
        }
        let current = shared.current.clone();
        if current.state != UpdateState::Available && current.state != UpdateState::Error {
            return;
        }
        let Some(feed) = shared.feed.clone() else {
            return;
        };
        let Some(file) = update_pick_file(&feed) else {
            return;
        };
        let version = current
            .version
            .clone()
            .unwrap_or_else(|| feed.version.clone());
        let release_date = current
            .release_date
            .clone()
            .or_else(|| feed.release_date.clone());
        shared.downloading = true;
        shared.auto_download_in_flight = false;
        (feed, file, version, release_date)
    };
    let mut downloading = UpdateStatus::new(UpdateState::Downloading, Some(version.clone()), release_date.clone());
    downloading.percent = Some(0);
    update_set_status(&tx, downloading, None);
    update_log(&format!("update download started: {version}"));
    let dest = update_installer_path(&version, &file.url);
    let url = update_file_url(&update_feed_url(), &file.url);
    let result = update_download_to_file(&tx, &url, &dest, file.size, &version, &release_date).and_then(|()| {
        let expected = update_expected_sha512(&feed, &file);
        if expected.trim().is_empty() {
            let _ = std::fs::remove_file(&dest);
            return Err("update feed missing sha512".to_string());
        }
        if update_verify_sha512(&dest, &expected) {
            Ok(())
        } else {
            let _ = std::fs::remove_file(&dest);
            Err("update sha512 mismatch".to_string())
        }
    });
    match result {
        Ok(()) => {
            {
                let mut shared = update_lock();
                shared.downloading = false;
                shared.downloaded_path = Some(dest);
                if shared.manually_approved.as_deref() == Some(version.as_str()) {
                    shared.manually_approved = None;
                }
            }
            update_set_status(
                &tx,
                UpdateStatus::new(UpdateState::Downloaded, Some(version.clone()), release_date),
                None,
            );
            update_log(&format!("update downloaded: {version}"));
            update_request_notes(&tx, &version);
        }
        Err(message) => {
            {
                let mut shared = update_lock();
                shared.downloading = false;
            }
            update_log(&format!("update download failed: {message}"));
            let mut status = UpdateStatus::new(UpdateState::Error, Some(version), release_date);
            status.message = Some(message);
            update_set_status(&tx, status, Some("Error"));
        }
    }
}

fn update_start_download(tx: Sender<BackendMsg>) {
    {
        let shared = update_lock();
        if shared.downloading {
            return;
        }
        if shared.current.state != UpdateState::Available && shared.current.state != UpdateState::Error {
            return;
        }
    }
    std::thread::spawn(move || update_download_worker(tx));
}

fn update_check_worker(tx: Sender<BackendMsg>, manual: bool) {
    if !update_supported() {
        if manual {
            update_send_outcome(&tx, "unsupported", None, None);
        }
        return;
    }
    {
        let mut shared = update_lock();
        if shared.checking {
            update_log("previous update check still running — skipping this round");
            if manual {
                update_send_outcome(
                    &tx,
                    "error",
                    None,
                    Some("previous update check still running".to_string()),
                );
            }
            return;
        }
        shared.checking = true;
    }
    update_do_check(&tx, manual);
    update_lock().checking = false;
}

fn update_do_check(tx: &Sender<BackendMsg>, manual: bool) {
    let channel = update_channel_from_version(env!("CARGO_PKG_VERSION"));
    let url = format!("{}{channel}.yml", update_feed_url());
    let timeout = if manual {
        UPDATE_MANUAL_CHECK_TIMEOUT
    } else {
        UPDATE_BACKGROUND_CHECK_TIMEOUT
    };
    let text = match update_fetch_text(&url, timeout) {
        Ok(text) => text,
        Err(error) => {
            if manual {
                let message = if timeout == UPDATE_MANUAL_CHECK_TIMEOUT && error.to_lowercase().contains("timed out") {
                    "update check timed out".to_string()
                } else {
                    error
                };
                update_send_outcome(tx, "error", None, Some(message));
            } else {
                update_log(&format!("background update check failed: {error}"));
            }
            return;
        }
    };
    let Some(feed) = parse_update_feed(&text) else {
        if manual {
            update_send_outcome(tx, "error", None, Some("malformed update feed".to_string()));
        } else {
            update_log("background update check failed: malformed update feed");
        }
        return;
    };
    if !update_is_newer(env!("CARGO_PKG_VERSION"), &feed.version) {
        {
            let mut shared = update_lock();
            shared.auto_download_in_flight = false;
        }
        let current_state = update_lock().current.state;
        if current_state == UpdateState::Available || current_state == UpdateState::Error {
            update_set_status(tx, UpdateStatus::idle(), None);
        }
        if manual {
            update_send_outcome(tx, "latest", None, None);
        }
        return;
    }
    let manually_approved = update_lock().manually_approved.clone();
    let bypass_rollout = manual || manually_approved.as_deref() == Some(feed.version.as_str());
    if !bypass_rollout
        && !update_rollout_eligible(
            feed.rollout.as_ref(),
            feed.published_at.as_deref(),
            &feed.version,
            &kimi_device_id(),
            telemetry_now_ms(),
        )
    {
        update_log(&format!("update held by rollout: {}", feed.version));
        return;
    }
    let version = feed.version.clone();
    let release_date = feed.release_date.clone();
    let auto_download = update_auto_download_enabled();
    {
        let mut shared = update_lock();
        shared.feed = Some(feed);
        if manual {
            shared.manually_approved = Some(version.clone());
        } else if shared.manually_approved.as_deref() != Some(version.as_str()) {
            shared.manually_approved = None;
        }
        shared.auto_download_in_flight = auto_download;
    }
    let existing = update_lock().current.clone();
    if (existing.state == UpdateState::Downloading
        || existing.state == UpdateState::Downloaded)
        && existing.version.as_deref() == Some(version.as_str())
    {
        if manual {
            update_send_outcome(tx, "available", Some(version.clone()), None);
        }
        return;
    }
    update_set_status(
        tx,
        UpdateStatus::new(UpdateState::Available, Some(version.clone()), release_date),
        None,
    );
    update_log(&format!("update available: {version}"));
    update_request_notes(tx, &version);
    if manual {
        update_send_outcome(tx, "available", Some(version.clone()), None);
    }
    if auto_download {
        update_download_worker(tx.clone());
    }
}

fn update_launch_installer(path: &Path) -> bool {
    if cfg!(windows) {
        Command::new(path).arg("/S").spawn().is_ok()
    } else {
        false
    }
}

fn start_update_checks(tx: Sender<BackendMsg>) {
    if !update_supported() {
        return;
    }
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(UPDATE_INITIAL_DELAY_MS));
        loop {
            update_check_worker(tx.clone(), false);
            std::thread::sleep(update_check_interval());
        }
    });
}
