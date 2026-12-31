//! Windows registry queries, ported from
//! apps/desktop/src/main/system/win-registry.ts.

use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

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

/// `parseRegOutput`: the first `REG_SZ` / `REG_EXPAND_SZ` value on any line,
/// requiring whitespace immediately after the value type token.
pub fn parse_reg_output(output: &str) -> Option<String> {
    for line in output.lines() {
        let trimmed = line.trim_end();
        for token in ["REG_EXPAND_SZ", "REG_SZ"] {
            if let Some(index) = trimmed.find(token) {
                let after_index = index + token.len();
                let before_ok = index == 0
                    || trimmed[..index]
                        .chars()
                        .next_back()
                        .is_some_and(char::is_whitespace);
                let rest = &trimmed[after_index..];
                let after_ok = rest.chars().next().is_some_and(char::is_whitespace);
                if before_ok && after_ok {
                    let value = rest.trim();
                    if !value.is_empty() {
                        return Some(value.to_string());
                    }
                }
            }
        }
    }
    None
}

fn run_reg_query(args: &[String]) -> Option<String> {
    let script = build_reg_query_command(args).ok()?;
    let mut command = Command::new("cmd.exe");
    command.args(["/d", "/c", &script]);
    let output = super::command::capture(command, std::time::Duration::from_millis(QUERY_TIMEOUT_MS), 1024 * 1024).ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `createRegQuery`: memoizes by `key::valueName` and drops null results.
pub struct RegQuery {
    cache: Mutex<HashMap<String, Arc<OnceLock<Option<String>>>>>,
}

impl RegQuery {
    pub fn new() -> Self {
        Self { cache: Mutex::new(HashMap::new()) }
    }

    pub fn query(&self, key: &str, value_name: Option<&str>) -> Option<String> {
        self.query_with(key, value_name, run_reg_query)
    }

    fn query_with(&self, key: &str, value_name: Option<&str>, run: impl FnOnce(&[String]) -> Option<String>) -> Option<String> {
        let cache_key = format!("{key}::{}", value_name.unwrap_or(""));
        let entry = self.cache.lock().unwrap_or_else(|error| error.into_inner()).entry(cache_key.clone()).or_insert_with(|| Arc::new(OnceLock::new())).clone();
        let result = entry.get_or_init(|| {
            let args: Vec<String> = match value_name {
                None => vec!["query".into(), key.into(), "/ve".into()],
                Some(name) => vec!["query".into(), key.into(), "/v".into(), name.into()],
            };
            run(&args).and_then(|output| parse_reg_output(&output))
        }).clone();
        if result.is_none() {
            let mut cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
            if cache.get(&cache_key).is_some_and(|cached| Arc::ptr_eq(cached, &entry)) { cache.remove(&cache_key); }
        }
        result
    }
}

impl Default for RegQuery {
    fn default() -> Self {
        Self::new()
    }
}

pub fn query_reg_value(key: &str, value_name: Option<&str>) -> Option<String> {
    static QUERY: OnceLock<RegQuery> = OnceLock::new();
    QUERY.get_or_init(RegQuery::new).query(key, value_name)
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
    if parse_reg_output("    REG_SZ_FAKE    bad").is_some() {
        return Err("parse_reg_output must require whitespace after type".into());
    }
    Ok(())
}

/// `createRegQuery(run)`: creates a memoized registry query closure that
/// caches non-null results and drops null entries so transient misses retry.
pub fn create_reg_query<F>(mut run: F) -> impl FnMut(&str, Option<&str>) -> Option<String>
where
    F: FnMut(&[String]) -> Option<String>,
{
    let mut cache: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    move |key: &str, value_name: Option<&str>| {
        let cache_key = format!("{}::{}", key, value_name.unwrap_or(""));
        if let Some(cached) = cache.get(&cache_key) {
            return Some(cached.clone());
        }
        let args = match value_name {
            None => vec!["query".to_string(), key.to_string(), "/ve".to_string()],
            Some(name) => vec!["query".to_string(), key.to_string(), "/v".to_string(), name.to_string()],
        };
        let value = run(&args).and_then(|output| parse_reg_output(&output));
        if let Some(ref resolved) = value {
            cache.insert(cache_key, resolved.clone());
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reg_query_checks_pass() {
        reg_query_self_checks().unwrap();
    }

    #[core::prelude::v1::test]
    fn native_registry_queries_retry_missing_values_and_cache_success() {
        let query = RegQuery::new();
        assert_eq!(query.query_with("key", None, |_| None), None);
        assert_eq!(query.query_with("key", None, |args| {
            assert_eq!(args, &["query", "key", "/ve"]);
            Some("    REG_SZ    installed".into())
        }), Some("installed".into()));
        assert_eq!(query.query_with("key", None, |_| panic!("Cached values must avoid a second process")), Some("installed".into()));
    }

    #[core::prelude::v1::test]
    fn native_registry_queries_coalesce_concurrent_requests() {
        let query = Arc::new(RegQuery::new());
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let barrier = Arc::new(std::sync::Barrier::new(8));
        let workers = (0..8).map(|_| {
            let (query, calls, barrier) = (query.clone(), calls.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                assert_eq!(query.query_with("key", Some("InstallLocation"), |_| {
                    calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    Some("    InstallLocation    REG_SZ    installed".into())
                }), Some("installed".into()));
            })
        }).collect::<Vec<_>>();
        for worker in workers { worker.join().unwrap(); }
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}
