//! Windows registry queries, ported from
//! apps/desktop/src/main/system/win-registry.ts.

use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::Mutex;

pub const QUERY_TIMEOUT_MS: u64 = 2_000;

fn is_unsafe_cmd_arg(arg: &str) -> bool {
    arg.chars()
        .any(|c| matches!(c, '\r' | '\n' | '\0' | '"' | '&' | '|' | '<' | '>' | '^' | '%' | '!'))
}

/// `buildRegQueryCommand`: reject unsafe cmd metacharacters, quote args
/// containing spaces, and prefix the UTF-8 code page switch the TS uses.
pub fn build_reg_query_command(args: &[String]) -> Result<String, String> {
    let mut quoted: Vec<String> = Vec::with_capacity(args.len());
    for arg in args {
        if is_unsafe_cmd_arg(arg) {
            return Err(format!("Unsafe registry query argument: {arg}"));
        }
        if arg.contains(' ') {
            quoted.push(format!("\"{arg}\""));
        } else {
            quoted.push(arg.clone());
        }
    }
    Ok(format!("chcp 65001>nul & reg.exe {}", quoted.join(" ")))
}

/// `parseRegOutput`: the first `REG_SZ` / `REG_EXPAND_SZ` value on any line.
pub fn parse_reg_output(output: &str) -> Option<String> {
    for line in output.lines() {
        let trimmed = line.trim_end();
        if let Some(index) = trimmed.find("REG_SZ") {
            let rest = &trimmed[index + "REG_SZ".len()..];
            let value = rest.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
        if let Some(index) = trimmed.find("REG_EXPAND_SZ") {
            let rest = &trimmed[index + "REG_EXPAND_SZ".len()..];
            let value = rest.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn run_reg_query(args: &[String]) -> Option<String> {
    let script = build_reg_query_command(args).ok()?;
    let mut out = Command::new("cmd.exe")
        .args(["/c", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // The TS caps the query at 2s; wait_timeout is not in std, so poll the
    // child with try_wait and a deadline.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(QUERY_TIMEOUT_MS);
    loop {
        match out.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                break;
            }
            Ok(None) => {
                if std::time::Instant::now() > deadline {
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    }
    // Re-run to capture stdout (the first pass already consumed the exit code).
    let output = Command::new("cmd.exe")
        .args(["/c", &script])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).to_string())
}

/// `createRegQuery`: memoizes by `key::valueName` and drops null results.
pub struct RegQuery {
    cache: Mutex<HashMap<String, Option<String>>>,
}

impl RegQuery {
    pub fn new() -> Self {
        Self { cache: Mutex::new(HashMap::new()) }
    }

    pub fn query(&self, key: &str, value_name: Option<&str>) -> Option<String> {
        let cache_key = format!("{key}::{}", value_name.unwrap_or(""));
        if let Ok(cache) = self.cache.lock() {
            if let Some(hit) = cache.get(&cache_key) {
                return hit.clone();
            }
        }
        let args: Vec<String> = match value_name {
            None => vec!["query".into(), key.into(), "/ve".into()],
            Some(name) => vec!["query".into(), key.into(), "/v".into(), name.into()],
        };
        let result = run_reg_query(&args).and_then(|output| parse_reg_output(&output));
        if let Ok(mut cache) = self.cache.lock() {
            if result.is_some() {
                cache.insert(cache_key, result.clone());
            }
        }
        result
    }
}

impl Default for RegQuery {
    fn default() -> Self {
        Self::new()
    }
}

pub fn reg_query_self_checks() -> Result<(), String> {
    let cmd = build_reg_query_command(&["query".into(), "HKCU\\Software".into(), "/v".into(), "x".into()])?;
    if !cmd.starts_with("chcp 65001>nul & reg.exe ") || !cmd.contains(r"HKCU\Software") {
        return Err(format!("build_reg_query_command wrong: {cmd}"));
    }
    if build_reg_query_command(&["query".into(), "HKCU\\Software&calc".into()]).is_ok() {
        return Err("build_reg_query_command must reject unsafe chars".into());
    }
    if parse_reg_output("    REG_SZ    hello").as_deref() != Some("hello") {
        return Err("parse_reg_output lost REG_SZ".into());
    }
    if parse_reg_output("    REG_EXPAND_SZ    %PATH%").as_deref() != Some("%PATH%") {
        return Err("parse_reg_output lost REG_EXPAND_SZ".into());
    }
    if parse_reg_output("    REG_DWORD    0x1").is_some() {
        return Err("parse_reg_output accepted REG_DWORD".into());
    }
    Ok(())
}
