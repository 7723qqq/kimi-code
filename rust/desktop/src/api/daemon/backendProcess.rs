//! Backend child process (apps/desktop/src/main/server/backend-process.ts, connect.ts).

fn host_target_normalize(target: &str) -> String {
    // TS draftDefinition: /^[^\s:/]+:\d+$/ → ssh:// 前缀
    let valid = {
        let mut parts = target.splitn(2, ':');
        let first = parts.next().unwrap_or("");
        let port = parts.next();
        !first.is_empty()
            && !first.chars().any(|c| c.is_whitespace() || c == '/' || c == ':')
            && port
                .map(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
                .unwrap_or(false)
            && target.matches(':').count() == 1
    };
    if valid {
        format!("ssh://{target}")
    } else {
        target.to_string()
    }
}

fn backend_exe() -> PathBuf {
    if let Ok(exe) = std::env::var("KIMI_DESKTOP_BACKEND_EXE") {
        if !exe.is_empty() {
            return PathBuf::from(exe);
        }
    }
    let rel = "apps/desktop/build/backend/kimi-desktop-backend.exe";
    let mut fallback: Option<PathBuf> = None;
    if let Ok(current) = std::env::current_exe() {
        for anc in current.ancestors() {
            let cand = anc.join(rel);
            if fallback.is_none() {
                fallback = Some(cand.clone());
            }
            if cand.exists() {
                return cand;
            }
        }
    }
    fallback.unwrap_or_else(|| PathBuf::from(rel))
}

fn workspace_root() -> String {
    if let Ok(ws) = std::env::var("KIMI_DESKTOP_WORKSPACE") {
        if !ws.is_empty() {
            return ws;
        }
    }
    std::env::current_dir()
        .map(|d| d.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| ".".into())
}

fn desktop_server_secret() -> String {
    let mut bytes = [0u8; 32];
    if getrandom::fill(&mut bytes).is_ok() {
        const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::with_capacity(43);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHABET[(n >> 18) as usize & 63] as char);
            out.push(ALPHABET[(n >> 12) as usize & 63] as char);
            if chunk.len() > 1 {
                out.push(ALPHABET[(n >> 6) as usize & 63] as char);
            }
            if chunk.len() > 2 {
                out.push(ALPHABET[n as usize & 63] as char);
            }
        }
        out
    } else {
        format!("{}{}", random_hex16(), random_hex16())
    }
}

fn rotate_backend_stderr_log(path: &std::path::Path) {
    let oversized = std::fs::metadata(path).map(|m| m.len() > 5 * 1024 * 1024).unwrap_or(false);
    if !oversized {
        return;
    }
    for index in (1..5).rev() {
        let from = std::path::PathBuf::from(format!("{}.{index}", path.display()));
        if from.exists() {
            let _ = std::fs::rename(&from, std::path::PathBuf::from(format!("{}.{}", path.display(), index + 1)));
        }
    }
    let _ = std::fs::rename(path, std::path::PathBuf::from(format!("{}.1", path.display())));
}

fn backend_web_assets_dir(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    for anc in exe.ancestors() {
        let cand = anc.join("apps/desktop/desktop-dist");
        if cand.join("index.html").is_file() {
            return Some(cand);
        }
    }
    None
}

fn spawn_backend() -> Result<(Http, Child), String> {
    let exe = backend_exe();
    if !exe.exists() {
        return Err(format!("backend exe not found: {}", exe.display()));
    }
    let token = desktop_server_secret();
    let mut cmd = Command::new(&exe);
    cmd.env("KIMI_DESKTOP_TOKEN", &token);
    cmd.env("KIMI_DESKTOP_VERSION", env!("CARGO_PKG_VERSION"));
    cmd.env(
        "KIMI_DESKTOP_DEBUG_ENDPOINTS",
        if cfg!(debug_assertions) { "1" } else { "0" },
    );
    if let Some(assets) = backend_web_assets_dir(&exe) {
        cmd.env("KIMI_DESKTOP_WEB_ASSETS", assets);
    }
    if let Some((bridge_url, bridge_token)) = BRIDGE_URL_TOKEN.get() {
        cmd.env("KIMI_DESKTOP_BROWSER_HOST_URL", bridge_url);
        cmd.env("KIMI_DESKTOP_BROWSER_HOST_TOKEN", bridge_token);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped());
    let log_path = kimi_home().join("desktop-backend-stderr.log");
    rotate_backend_stderr_log(&log_path);
    match std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(f) => {
            cmd.stderr(f);
        }
        Err(_) => {
            cmd.stderr(Stdio::null());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn backend: {e}"))?;
    match spawn_backend_finish(&mut child, token) {
        Ok(http) => Ok((http, child)),
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(e)
        }
    }
}

fn spawn_backend_finish(child: &mut Child, token: String) -> Result<Http, String> {
    let stdout = child.stdout.take().ok_or("backend stdout missing")?;
    let (line_tx, line_rx) = std::sync::mpsc::channel::<Result<String, String>>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let _ = line_tx.send(Err("backend exited before ready".to_string()));
                    break;
                }
                Ok(_) => {
                    if line_tx.send(Ok(line.clone())).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = line_tx.send(Err(format!("read ready line: {e}")));
                    break;
                }
            }
        }
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let origin = loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Err("backend did not report ready within 60000ms".to_string());
        }
        let line = line_rx
            .recv_timeout(remaining)
            .map_err(|_| "backend did not report ready within 60000ms".to_string())??;
        if line.len() > 64 * 1024 {
            continue;
        }
        let Ok(ready) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if ready.get("type").and_then(Value::as_str) != Some("ready") {
            continue;
        }
        let port_ok = ready
            .get("port")
            .and_then(Value::as_i64)
            .map(|p| p > 0)
            .unwrap_or(false);
        if !port_ok {
            continue;
        }
        if let Some(origin) = ready.get("origin").and_then(Value::as_str) {
            break origin.to_string();
        }
    };
    let addr = origin
        .strip_prefix("http://")
        .ok_or("origin not http")?
        .to_string();
    Ok(Http {
        addr,
        token: Arc::new(std::sync::Mutex::new(token)),
        token_from_file: false,
        host_router: hostRouting::HostRouter::default(),
    })
}

fn run_command_capped(
    mut cmd: Command,
    timeout: Duration,
    max_stdout: usize,
) -> Result<(bool, String, String), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("spawn: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("stdout missing")?;
    let mut stderr = child.stderr.take().ok_or("stderr missing")?;
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = stderr.by_ref().take(64 * 1024 + 1);
        let _ = limited.read_to_end(&mut buf);
        buf
    });
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = stdout.by_ref().take((max_stdout as u64).saturating_add(1));
        let _ = limited.read_to_end(&mut buf);
        buf
    });
    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return Err(format!("command timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("wait: {e}")),
        }
    };
    let out = out_handle.join().unwrap_or_default();
    let err_out = err_handle.join().unwrap_or_default();
    if out.len() > max_stdout {
        return Err(format!("command output exceeds {max_stdout} bytes"));
    }
    Ok((
        status.success(),
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err_out).into_owned(),
    ))
}
fn host_target_normalize(target: &str) -> String {
    // TS draftDefinition: /^[^\s:/]+:\d+$/ → ssh:// 前缀
    let valid = {
        let mut parts = target.splitn(2, ':');
        let first = parts.next().unwrap_or("");
        let port = parts.next();
        !first.is_empty()
            && !first.chars().any(|c| c.is_whitespace() || c == '/' || c == ':')
            && port
                .map(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
                .unwrap_or(false)
            && target.matches(':').count() == 1
    };
    if valid {
        format!("ssh://{target}")
    } else {
        target.to_string()
    }
}

fn backend_exe() -> PathBuf {
    if let Ok(exe) = std::env::var("KIMI_DESKTOP_BACKEND_EXE") {
        if !exe.is_empty() {
            return PathBuf::from(exe);
        }
    }
    let rel = "apps/desktop/build/backend/kimi-desktop-backend.exe";
    let mut fallback: Option<PathBuf> = None;
    if let Ok(current) = std::env::current_exe() {
        for anc in current.ancestors() {
            let cand = anc.join(rel);
            if fallback.is_none() {
                fallback = Some(cand.clone());
            }
            if cand.exists() {
                return cand;
            }
        }
    }
    fallback.unwrap_or_else(|| PathBuf::from(rel))
}

fn workspace_root() -> String {
    if let Ok(ws) = std::env::var("KIMI_DESKTOP_WORKSPACE") {
        if !ws.is_empty() {
            return ws;
        }
    }
    std::env::current_dir()
        .map(|d| d.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| ".".into())
}

fn desktop_server_secret() -> String {
    let mut bytes = [0u8; 32];
    if getrandom::fill(&mut bytes).is_ok() {
        const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::with_capacity(43);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHABET[(n >> 18) as usize & 63] as char);
            out.push(ALPHABET[(n >> 12) as usize & 63] as char);
            if chunk.len() > 1 {
                out.push(ALPHABET[(n >> 6) as usize & 63] as char);
            }
            if chunk.len() > 2 {
                out.push(ALPHABET[n as usize & 63] as char);
            }
        }
        out
    } else {
        format!("{}{}", random_hex16(), random_hex16())
    }
}

fn rotate_backend_stderr_log(path: &std::path::Path) {
    let oversized = std::fs::metadata(path).map(|m| m.len() > 5 * 1024 * 1024).unwrap_or(false);
    if !oversized {
        return;
    }
    for index in (1..5).rev() {
        let from = std::path::PathBuf::from(format!("{}.{index}", path.display()));
        if from.exists() {
            let _ = std::fs::rename(&from, std::path::PathBuf::from(format!("{}.{}", path.display(), index + 1)));
        }
    }
    let _ = std::fs::rename(path, std::path::PathBuf::from(format!("{}.1", path.display())));
}

fn backend_web_assets_dir(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    for anc in exe.ancestors() {
        let cand = anc.join("apps/desktop/desktop-dist");
        if cand.join("index.html").is_file() {
            return Some(cand);
        }
    }
    None
}

fn spawn_backend() -> Result<(Http, Child), String> {
    let exe = backend_exe();
    if !exe.exists() {
        return Err(format!("backend exe not found: {}", exe.display()));
    }
    let token = desktop_server_secret();
    let mut cmd = Command::new(&exe);
    cmd.env("KIMI_DESKTOP_TOKEN", &token);
    cmd.env("KIMI_DESKTOP_VERSION", env!("CARGO_PKG_VERSION"));
    cmd.env(
        "KIMI_DESKTOP_DEBUG_ENDPOINTS",
        if cfg!(debug_assertions) { "1" } else { "0" },
    );
    if let Some(assets) = backend_web_assets_dir(&exe) {
        cmd.env("KIMI_DESKTOP_WEB_ASSETS", assets);
    }
    if let Some((bridge_url, bridge_token)) = BRIDGE_URL_TOKEN.get() {
        cmd.env("KIMI_DESKTOP_BROWSER_HOST_URL", bridge_url);
        cmd.env("KIMI_DESKTOP_BROWSER_HOST_TOKEN", bridge_token);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped());
    let log_path = kimi_home().join("desktop-backend-stderr.log");
    rotate_backend_stderr_log(&log_path);
    match std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(f) => {
            cmd.stderr(f);
        }
        Err(_) => {
            cmd.stderr(Stdio::null());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn backend: {e}"))?;
    match spawn_backend_finish(&mut child, token) {
        Ok(http) => Ok((http, child)),
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(e)
        }
    }
}

fn spawn_backend_finish(child: &mut Child, token: String) -> Result<Http, String> {
    let stdout = child.stdout.take().ok_or("backend stdout missing")?;
    let (line_tx, line_rx) = std::sync::mpsc::channel::<Result<String, String>>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let _ = line_tx.send(Err("backend exited before ready".to_string()));
                    break;
                }
                Ok(_) => {
                    if line_tx.send(Ok(line.clone())).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = line_tx.send(Err(format!("read ready line: {e}")));
                    break;
                }
            }
        }
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let origin = loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Err("backend did not report ready within 60000ms".to_string());
        }
        let line = line_rx
            .recv_timeout(remaining)
            .map_err(|_| "backend did not report ready within 60000ms".to_string())??;
        if line.len() > 64 * 1024 {
            continue;
        }
        let Ok(ready) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if ready.get("type").and_then(Value::as_str) != Some("ready") {
            continue;
        }
        let port_ok = ready
            .get("port")
            .and_then(Value::as_i64)
            .map(|p| p > 0)
            .unwrap_or(false);
        if !port_ok {
            continue;
        }
        if let Some(origin) = ready.get("origin").and_then(Value::as_str) {
            break origin.to_string();
        }
    };
    let addr = origin
        .strip_prefix("http://")
        .ok_or("origin not http")?
        .to_string();
    Ok(Http {
        addr,
        token: Arc::new(std::sync::Mutex::new(token)),
        token_from_file: false,
        host_router: hostRouting::HostRouter::default(),
    })
}

fn run_command_capped(
    mut cmd: Command,
    timeout: Duration,
    max_stdout: usize,
) -> Result<(bool, String, String), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("spawn: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("stdout missing")?;
    let mut stderr = child.stderr.take().ok_or("stderr missing")?;
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = stderr.by_ref().take(64 * 1024 + 1);
        let _ = limited.read_to_end(&mut buf);
        buf
    });
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = stdout.by_ref().take((max_stdout as u64).saturating_add(1));
        let _ = limited.read_to_end(&mut buf);
        buf
    });
    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return Err(format!("command timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("wait: {e}")),
        }
    };
    let out = out_handle.join().unwrap_or_default();
    let err_out = err_handle.join().unwrap_or_default();
    if out.len() > max_stdout {
        return Err(format!("command output exceeds {max_stdout} bytes"));
    }
    Ok((
        status.success(),
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err_out).into_owned(),
    ))
}
