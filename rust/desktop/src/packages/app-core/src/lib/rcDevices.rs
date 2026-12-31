//! Port of packages/app-core/src/lib/rcDevices.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::session_route::{decode_uri_component, encode_uri_component};

const DEVICE_PATH_PREFIX: &str = "/devices/";

pub fn readStoredRcDeviceId(stored: Option<&str>) -> Option<String> {
    stored.filter(|id| !id.is_empty()).map(str::to_string)
}

pub fn storeRcDeviceId(device_id: &str) -> String {
    device_id.to_string()
}

pub fn readRcDeviceId(pathname: &str, stored: Option<&str>) -> Option<String> {
    if let Some(from_path) = readDeviceIdFromLocation(pathname) {
        return Some(storeRcDeviceId(&from_path));
    }
    readStoredRcDeviceId(stored)
}

pub fn isRcLocation(search: &str) -> bool {
    let search = search.strip_prefix('?').unwrap_or(search);
    search.split('&').any(|pair| {
        let mut it = pair.splitn(2, '=');
        let key = it.next().unwrap_or("");
        let val = it.next().unwrap_or("");
        key == "rc" && val == "1"
    })
}

pub fn readDeviceIdFromLocation(pathname: &str) -> Option<String> {
    let rest = pathname.strip_prefix(DEVICE_PATH_PREFIX)?;
    let segment = rest.split('/').next().unwrap_or("");
    if segment.is_empty() {
        return None;
    }
    let id = decode_uri_component(segment)?;
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

pub fn stripRcDevicePrefix(pathname: &str) -> String {
    if readDeviceIdFromLocation(pathname).is_none() {
        return pathname.to_string();
    }
    let rest = &pathname[DEVICE_PATH_PREFIX.len()..];
    match rest.find('/') {
        None => "/".to_string(),
        Some(slash) => rest[slash..].to_string(),
    }
}

pub fn deviceUrl(deviceId: &str) -> String {
    format!("{DEVICE_PATH_PREFIX}{}/", encode_uri_component(deviceId))
}

fn form_decode(s: &str) -> String {
    let replaced = s.replace('+', " ");
    decode_uri_component(&replaced).unwrap_or_else(|| replaced.clone())
}

fn form_encode_strict(s: &str) -> String {
    let enc = encode_uri_component(s);
    // encodeURIComponent-style output only needs space converted to '+'.
    enc.replace("%20", "+")
}

pub fn withRcQuery(path: &str, search: &str) -> String {
    let search = search.strip_prefix('?').unwrap_or(search);
    let mut rc: Option<String> = None;
    let mut from: Option<String> = None;
    for pair in search.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, val) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        if key == "rc" && rc.is_none() {
            rc = Some(form_decode(val));
        } else if key == "from" && from.is_none() {
            from = Some(form_decode(val));
        }
    }
    if rc.is_none() && from.is_none() {
        return path.to_string();
    }
    let mut out: Vec<String> = Vec::new();
    if let Some(rc) = rc {
        out.push(format!("rc={}", form_encode_strict(&rc)));
    }
    if let Some(from) = from {
        out.push(format!("from={}", form_encode_strict(&from)));
    }
    format!("{path}?{}", out.join("&"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn rc_device_routes() {
        assert!(isRcLocation("?rc=1"));
        assert!(!isRcLocation("?rc=0"));
        assert_eq!(readDeviceIdFromLocation("/devices/abc/foo"), Some("abc".into()));
        assert_eq!(stripRcDevicePrefix("/devices/abc/foo"), "/foo");
        assert_eq!(deviceUrl("a/b"), "/devices/a%2Fb/");
        assert_eq!(withRcQuery("/x", "?rc=1&from=abc"), "/x?rc=1&from=abc");
        assert_eq!(withRcQuery("/x", "?other=1"), "/x");
    }
}