//! Ported from apps/desktop/src/main/browser/local-pages-policy.ts (97 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const SENTINEL: &[u8] = b"dL7pKGdnNz796PbbjQWNKmHXBZaB9tsX";
pub const FUSE_WIRE_VERSION: u8 = 1;
pub const GRANT_FILE_PROTOCOL_EXTRA_PRIVILEGES: u8 = 7;
pub const FUSE_DISABLED: u8 = 0x30;
pub const WIRE_BYTES: usize = 32 + 2 + 7 + 1;
pub const UNSAFE_LOCAL_PAGES_ENV: &str = "KIMI_DESKTOP_UNSAFE_LOCAL_PAGES";
pub const FUSE_READ_TIMEOUT_MS: u64 = 10_000;

/// local-pages-policy.ts: electronFuseBinary — the macOS framework path.
pub fn electron_fuse_binary(exec_path: &str, platform: &str) -> String {
    if platform != "darwin" {
        return exec_path.to_string();
    }
    let dir = std::path::Path::new(exec_path)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    dir.join("..")
        .join("Frameworks")
        .join("Electron Framework.framework")
        .join("Electron Framework")
        .to_string_lossy()
        .to_string()
}

/// local-pages-policy.ts: fileProtocolPrivilegesDisabled — scan the binary for
/// the fuse sentinel; the wire version must be 1, the granted flag must be
/// greater than 7, and the disabled byte must be 0x30.
pub fn file_protocol_privileges_disabled(binary: &[u8]) -> bool {
    let mut found = false;
    let mut index = 0usize;
    while let Some(offset) = find_subslice(&binary[index..], SENTINEL) {
        let start = index + offset;
        let wire = start + SENTINEL.len();
        if wire + 2 + GRANT_FILE_PROTOCOL_EXTRA_PRIVILEGES as usize >= binary.len() {
            break;
        }
        if binary[wire] != FUSE_WIRE_VERSION || binary[wire + 1] <= GRANT_FILE_PROTOCOL_EXTRA_PRIVILEGES {
            index = start + 1;
            continue;
        }
        if binary[wire + 2 + GRANT_FILE_PROTOCOL_EXTRA_PRIVILEGES as usize] != FUSE_DISABLED {
            index = start + 1;
            continue;
        }
        found = true;
        index = start + 1;
    }
    found
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|window| window == needle)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalPagesDecision {
    /// The packaged binary has the fuse disabled, so local pages are allowed.
    FuseDisabled,
    /// `KIMI_DESKTOP_UNSAFE_LOCAL_PAGES=1` in an unpackaged build.
    UnsafeEnv,
    /// Local HTML pages stay off.
    Denied,
}

/// local-pages-policy.ts: decide — packaged builds only allow local pages when
/// the fuse is disabled; unpackaged builds need the explicit env flag.
pub fn decide_local_pages(
    is_packaged: bool,
    fuse_disabled: bool,
    unsafe_env: Option<&str>,
) -> LocalPagesDecision {
    if is_packaged && fuse_disabled {
        return LocalPagesDecision::FuseDisabled;
    }
    if unsafe_env == Some("1") {
        return LocalPagesDecision::UnsafeEnv;
    }
    LocalPagesDecision::Denied
}

pub fn local_pages_policy_self_checks() -> Result<(), String> {
    let mut binary = vec![0u8; 64];
    let start = 8;
    binary[start..start + SENTINEL.len()].copy_from_slice(SENTINEL);
    let wire = start + SENTINEL.len();
    binary[wire] = FUSE_WIRE_VERSION;
    binary[wire + 1] = 8;
    binary[wire + 2 + GRANT_FILE_PROTOCOL_EXTRA_PRIVILEGES as usize] = FUSE_DISABLED;
    if !file_protocol_privileges_disabled(&binary) {
        return Err("fuse found".into());
    }
    let mut wrong_version = binary.clone();
    wrong_version[wire] = 2;
    if file_protocol_privileges_disabled(&wrong_version) {
        return Err("wire version".into());
    }
    let mut wrong_flag = binary.clone();
    wrong_flag[wire + 1] = GRANT_FILE_PROTOCOL_EXTRA_PRIVILEGES;
    if file_protocol_privileges_disabled(&wrong_flag) {
        return Err("granted flag".into());
    }
    let mut wrong_byte = binary.clone();
    wrong_byte[wire + 2 + GRANT_FILE_PROTOCOL_EXTRA_PRIVILEGES as usize] = 0x00;
    if file_protocol_privileges_disabled(&wrong_byte) {
        return Err("disabled byte".into());
    }
    if file_protocol_privileges_disabled(b"no fuse here") {
        return Err("absent fuse".into());
    }
    let mut split = vec![0u8; 8];
    split.extend_from_slice(SENTINEL);
    split.truncate(8 + 10);
    if file_protocol_privileges_disabled(&split) {
        return Err("truncated fuse".into());
    }
    if electron_fuse_binary("/app/Electron.exe", "win32") != "/app/Electron.exe" {
        return Err("non darwin path".into());
    }
    let mac = electron_fuse_binary("/Applications/Kimi.app/Contents/MacOS/Kimi", "darwin");
    if !mac.contains("Frameworks") || !mac.ends_with("Electron Framework") {
        return Err(format!("darwin path: {mac}"));
    }
    if decide_local_pages(true, true, None) != LocalPagesDecision::FuseDisabled {
        return Err("fuse decision".into());
    }
    if decide_local_pages(true, false, Some("1")) != LocalPagesDecision::UnsafeEnv {
        return Err("unsafe env".into());
    }
    if decide_local_pages(false, false, Some("1")) != LocalPagesDecision::UnsafeEnv {
        return Err("unpackaged env".into());
    }
    if decide_local_pages(true, false, None) != LocalPagesDecision::Denied {
        return Err("denied".into());
    }
    if decide_local_pages(true, false, Some("0")) != LocalPagesDecision::Denied {
        return Err("env zero".into());
    }
    Ok(())
}
