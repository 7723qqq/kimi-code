//! Ported from apps/desktop/src/main/browser/browser-file-read-guard.ts (31 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const NO_WORKERS: &str = "worker-src 'none'";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRequestDetails {
    pub resource_type: String,
    pub has_frame: bool,
}

/// browser-file-read-guard.ts: blocksFileRead
pub fn blocks_file_read(details: &FileRequestDetails) -> bool {
    if details.resource_type == "xhr" {
        return true;
    }
    details.resource_type == "script" && !details.has_frame
}

/// browser-file-read-guard.ts: withoutFileWorkers — only mainFrame/subFrame get
/// the extra `worker-src 'none'` CSP entry, and only when extra privileges are
/// in play.
pub fn without_file_workers(
    resource_type: &str,
    headers: &[(String, Vec<String>)],
    extra_privileges: bool,
) -> Option<Vec<(String, Vec<String>)>> {
    if !extra_privileges {
        return None;
    }
    if resource_type != "mainFrame" && resource_type != "subFrame" {
        return None;
    }
    let mut out: Vec<(String, Vec<String>)> = headers.to_vec();
    let key = out
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-security-policy"))
        .map(|(name, _)| name.clone())
        .unwrap_or_else(|| "Content-Security-Policy".to_string());
    match out.iter_mut().find(|(name, _)| *name == key) {
        Some((_, values)) => values.push(NO_WORKERS.to_string()),
        None => out.push((key, vec![NO_WORKERS.to_string()])),
    }
    Some(out)
}

/// The `webRequest` surface of an Electron `Session`.
pub trait FileReadGuardSession {
    /// `webRequest.onBeforeRequest({ urls }, (details, callback) => callback({ cancel }))`
    fn on_before_request(&mut self, urls: &[&str], handler: Box<dyn FnMut(&FileRequestDetails) -> bool>);
    /// `webRequest.onHeadersReceived({ urls }, (details, callback) => ...)`
    fn on_headers_received(
        &mut self,
        urls: &[&str],
        handler: Box<dyn FnMut(&str, &[(String, Vec<String>)]) -> Option<Vec<(String, Vec<String>)>>>,
    );
}

/// `installFileReadFallbackGuard(browserSession, extraPrivileges)`.
pub fn install_file_read_fallback_guard(
    session: &mut dyn FileReadGuardSession,
    extra_privileges: std::rc::Rc<dyn Fn() -> bool>,
) {
    session.on_before_request(
        &["file://*/*"],
        Box::new(|details| blocks_file_read(details)),
    );
    session.on_headers_received(
        &["file://*/*"],
        Box::new(move |resource_type, headers| {
            without_file_workers(resource_type, headers, extra_privileges())
        }),
    );
}

pub fn file_read_guard_self_checks() -> Result<(), String> {
    if !blocks_file_read(&FileRequestDetails { resource_type: "xhr".into(), has_frame: true }) {
        return Err("xhr".into());
    }
    if !blocks_file_read(&FileRequestDetails { resource_type: "script".into(), has_frame: false }) {
        return Err("top script".into());
    }
    if blocks_file_read(&FileRequestDetails { resource_type: "script".into(), has_frame: true }) {
        return Err("frame script".into());
    }
    if blocks_file_read(&FileRequestDetails { resource_type: "image".into(), has_frame: false }) {
        return Err("image".into());
    }
    if without_file_workers("mainFrame", &[], false).is_some() {
        return Err("no privileges".into());
    }
    if without_file_workers("image", &[], true).is_some() {
        return Err("non frame".into());
    }
    let headers = vec![("content-security-policy".to_string(), vec!["default-src 'self'".to_string()])];
    let out = without_file_workers("mainFrame", &headers, true).ok_or_else(|| "csp".to_string())?;
    if out.len() != 1 || out[0].1.len() != 2 || out[0].1[1] != NO_WORKERS {
        return Err(format!("csp append: {out:?}"));
    }
    let out = without_file_workers("subFrame", &[], true).ok_or_else(|| "csp new".to_string())?;
    if out.len() != 1 || out[0].0 != "Content-Security-Policy" || out[0].1 != vec![NO_WORKERS.to_string()] {
        return Err(format!("csp create: {out:?}"));
    }
    Ok(())
}
