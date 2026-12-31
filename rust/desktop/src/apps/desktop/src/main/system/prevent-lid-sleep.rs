//! Lid-sleep prevention, ported from
//! apps/desktop/src/main/system/prevent-lid-sleep.ts.
//!
//! Three platform strategies, matching the TS:
//! - Windows: query/rewrite the `sub_buttons lidaction` power setting through
//!   an elevated PowerShell, backing up the original AC/DC values per scheme.
//! - Linux: hold a `systemd-inhibit --what=handle-lid-switch` child.
//! - macOS: hold a `clamshell-tool` child (opt-in native helper).

use crate::prelude::*;

use std::process::{Command, Stdio};

pub const WINDOWS_LIDACTION_DO_NOTHING: u32 = 0;
const LID_SLEEP_HELPER_TIMEOUT_MS: u64 = 3_000;

// ---------- shared/prevent-sleep.ts ----------

pub fn is_sleep_prevention_mode(value: &str) -> bool {
    matches!(
        value,
        "allow-sleep" | "prevent-app-suspension" | "prevent-display-sleep"
    )
}

// ---------- parseWindowsLidActions ----------

/// `powercfg /qh … sub_buttons lidaction` prints two `0x…` values at end of
/// line; the TS requires exactly two and both <= 3.
pub fn parse_windows_lid_actions(output: &str) -> Option<(u32, u32)> {
    let mut values = Vec::new();
    for line in output.lines() {
        let Some((_, token)) = line.rsplit_once(':') else { continue; };
        let token = token.trim();
        let Some(hex) = token.strip_prefix("0x").or_else(|| token.strip_prefix("0X")) else {
            continue;
        };
        if hex.len() != 8 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        values.push(u32::from_str_radix(hex, 16).ok()?);
    }
    if values.len() != 2 {
        return None;
    }
    let (ac, dc) = (values[0], values[1]);
    if ac <= 3 && dc <= 3 {
        Some((ac, dc))
    } else {
        None
    }
}

fn run_checked(command: &str, args: &[&str]) -> Result<String, String> {
    let mut process = Command::new(command);
    process.args(args);
    let out = super::command::capture(process, std::time::Duration::from_millis(LID_SLEEP_HELPER_TIMEOUT_MS), 4 * 1024 * 1024)
        .map_err(|error| format!("{command} failed: {error}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("{command} exited with {}", out.status)
        } else {
            stderr
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn scheme_id(output: &str) -> Option<String> {
    // first 8-4-4-4-12 GUID, lowercased
    let bytes = output.as_bytes();
    let mut i = 0;
    while i + 36 <= bytes.len() {
        let Some(candidate) = output.get(i..i + 36) else {
            i += 1;
            continue;
        };
        let parts: Vec<&str> = candidate.split('-').collect();
        if parts.len() == 5
            && parts[0].len() == 8
            && parts[1].len() == 4
            && parts[2].len() == 4
            && parts[3].len() == 4
            && parts[4].len() == 12
            && candidate
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == '-')
        {
            return Some(candidate.to_ascii_lowercase());
        }
        i += 1;
    }
    None
}

/// `queryWindowsLidActions` — returns the active scheme id plus its AC/DC.
pub fn query_windows_lid_actions(scheme: &str) -> Option<(String, u32, u32)> {
    let stdout = run_checked("powercfg", &["/qh", scheme, "sub_buttons", "lidaction"]).ok()?;
    let id = scheme_id(&stdout)?;
    let (ac, dc) = parse_windows_lid_actions(&stdout)?;
    Some((id, ac, dc))
}

/// `writeWindowsLidActions` — rewrites AC/DC through an elevated PowerShell.
/// The TS base64-encodes a UTF-16LE script and passes it as -EncodedCommand.
pub fn write_windows_lid_actions(actions: &[(String, Option<u32>, Option<u32>)]) -> Result<(), String> {
    let mut commands = Vec::new();
    for (scheme, ac, dc) in actions {
        if !is_guid(scheme) {
            return Err("Invalid lid backup".into());
        }
        for value in [ac, dc].into_iter().flatten() {
            if *value > 3 {
                return Err("Invalid lid backup".into());
            }
        }
        let mut parts = Vec::new();
        if let Some(ac) = ac {
            parts.push(format!(
                "powercfg /setacvalueindex {scheme} sub_buttons lidaction {ac}; if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}"
            ));
        }
        if let Some(dc) = dc {
            parts.push(format!(
                "powercfg /setdcvalueindex {scheme} sub_buttons lidaction {dc}; if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}"
            ));
        }
        commands.push(parts.join("; "));
    }
    let inner = format!(
        "{}; powercfg /setactive scheme_current; exit $LASTEXITCODE",
        commands.join("; ")
    );
    let encoded = base64_utf16le(&inner);
    let script = format!(
        "$ErrorActionPreference = 'Stop'; $child = Start-Process powershell -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ArgumentList '-NoProfile','-NonInteractive','-EncodedCommand','{encoded}'; exit $child.ExitCode"
    );
    let mut process = Command::new("powershell");
    process.args(["-NoProfile", "-Command", &script]);
    let out = super::command::capture(process, std::time::Duration::from_secs(120), 4 * 1024 * 1024)
        .map_err(|error| format!("powershell failed: {error}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "powercfg lid action write failed".into()
        } else {
            stderr
        });
    }
    // verify each write landed
    for (scheme, ac, dc) in actions {
        let applied = query_windows_lid_actions(scheme)
            .ok_or_else(|| "powercfg lid action was not applied".to_string())?;
        if ac.is_some_and(|v| applied.1 != v) || dc.is_some_and(|v| applied.2 != v) {
            return Err("powercfg lid action was not applied".into());
        }
    }
    Ok(())
}

fn is_guid(value: &str) -> bool {
    let parts: Vec<&str> = value.split('-').collect();
    parts.len() == 5
        && parts[0].len() == 8
        && parts[1].len() == 4
        && parts[2].len() == 4
        && parts[3].len() == 4
        && parts[4].len() == 12
        && value.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

fn base64_utf16le(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len() * 2);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        out.push(TABLE[(b[0] >> 2) as usize] as char);
        out.push(TABLE[(((b[0] & 0x03) << 4) | (b[1] >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b[1] & 0x0f) << 2) | (b[2] >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b[2] & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

// ---------- platform state ----------

#[cfg(windows)]
pub fn detect_lid_supported() -> bool {
    true
}

#[cfg(target_os = "macos")]
pub fn detect_lid_supported() -> bool { mac_lid_supported() }

#[cfg(target_os = "linux")]
pub fn detect_lid_supported() -> bool {
    static SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SUPPORTED.get_or_init(probe_linux_inhibit)
}

/// `enableWindowsLidSleepPrevention`: back up the current AC/DC, then set both
/// to DO_NOTHING. Returns the original values so the caller can persist them.
pub fn enable_windows_lid_sleep_prevention() -> Result<(String, u32, u32), String> {
    let (scheme, ac, dc) = query_windows_lid_actions("scheme_current").ok_or("powercfg lid action query failed")?;
    let backups = get_windows_lid_backups()?;
    reject_unscoped_legacy_backup(&backups)?;
    let mut shared = open_windows_lid_state()?;
    shared.migrate(&backups)?;
    shared.claim(&scheme, ac, dc)?;
    save_windows_lid_backups(&serde_json::Map::new())?;
    if ac != WINDOWS_LIDACTION_DO_NOTHING || dc != WINDOWS_LIDACTION_DO_NOTHING {
        write_windows_lid_actions(&[(scheme.clone(), Some(WINDOWS_LIDACTION_DO_NOTHING), Some(WINDOWS_LIDACTION_DO_NOTHING))])?;
    }
    let original = shared.owned().get(&scheme).cloned().ok_or("Original power scheme backup is missing")?;
    Ok((scheme, original["ac"].as_u64().ok_or("Invalid power scheme backup")? as u32, original["dc"].as_u64().ok_or("Invalid power scheme backup")? as u32))
}

fn reject_unscoped_legacy_backup(backups: &serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    if backups.is_empty() && (get_windows_lid_action_ac_original().is_some() || get_windows_lid_action_dc_original().is_some()) {
        return Err("Legacy lid backup has no power scheme; restore the original plan manually".into());
    }
    Ok(())
}

/// `disableWindowsLidSleepPrevention`: restore the backed-up AC/DC.
pub fn disable_windows_lid_sleep_prevention(scheme: &str, ac: u32, dc: u32) -> Result<(), String> {
    write_windows_lid_actions(&[(scheme.to_string(), Some(ac), Some(dc))])
}

/// Linux: hold `systemd-inhibit --what=handle-lid-switch` for the process
/// lifetime. Returns the child so the caller can kill it on disable.
#[cfg(target_os = "linux")]
pub fn start_linux_lid_inhibit() -> Result<std::process::Child, String> {
    let mut child = Command::new("systemd-inhibit")
        .args([
            "--what=handle-lid-switch",
            "--mode=block",
            "--who=Kimi Code",
            "--why=Kimi Code 合盖不休眠",
            "sh",
            "-c",
            "printf \"ready\\n\"; read -r lifetime",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("systemd-inhibit failed: {e}"))?;
    lid_helper::await_ready(&mut child, Some(b"ready\n"))?;
    Ok(child)
}

#[cfg(not(target_os = "linux"))]
pub fn start_linux_lid_inhibit() -> Result<std::process::Child, String> {
    Err("prevent-lid-sleep unsupported on this platform".into())
}

pub fn lid_helper_timeout_ms() -> u64 {
    LID_SLEEP_HELPER_TIMEOUT_MS
}


// ---------- ui-state accessors (main/app/ui-state.ts) ----------

fn ui_state_path() -> std::path::PathBuf {
    crate::app::ui_state::default_ui_state_file()
}

fn ui_state_read_strict() -> Result<serde_json::Value, String> {
    match std::fs::read_to_string(ui_state_path()) {
        Ok(text) => {
            let value: serde_json::Value = serde_json::from_str(&text).map_err(|error| format!("Invalid desktop UI state: {error}"))?;
            if !value.is_object() { return Err("Invalid desktop UI state".into()); }
            Ok(value)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::json!({})),
        Err(error) => Err(format!("Could not read desktop UI state: {error}")),
    }
}

fn ui_state_read() -> serde_json::Value { ui_state_read_strict().unwrap_or(serde_json::Value::Null) }

fn ui_state_write(patch: &serde_json::Value) -> Result<(), String> {
    let patch = patch.as_object().ok_or("Invalid desktop UI state patch for power management")?.iter()
        .map(|(key, value)| (key.clone(), Some(value.clone()))).collect::<Vec<_>>();
    crate::app::ui_state::write_ui_state_strict(&patch, &ui_state_path()).map_err(|error| error.to_string())
}

pub fn get_prevent_system_sleep() -> String {
    match ui_state_read().get("preventSystemSleep") {
        Some(serde_json::Value::String(m)) if is_sleep_prevention_mode(m) => m.clone(),
        Some(serde_json::Value::Bool(true)) => "prevent-app-suspension".into(),
        _ => "allow-sleep".into(),
    }
}

pub fn set_prevent_system_sleep(mode: &str) -> Result<(), String> {
    ui_state_write(&serde_json::json!({ "preventSystemSleep": mode }))
}

pub fn get_prevent_lid_sleep() -> bool {
    ui_state_read().get("preventLidSleep").and_then(|v| v.as_bool()) == Some(true)
}

pub fn save_prevent_lid_sleep(enabled: bool) -> Result<(), String> {
    ui_state_write(&serde_json::json!({ "preventLidSleep": enabled }))
}

pub fn get_windows_lid_action_ac_original() -> Option<u32> {
    ui_state_read()
        .get("windowsLidActionAcOriginal")
        .and_then(|v| v.as_u64()).filter(|value| *value <= 3)
        .map(|v| v as u32)
}

pub fn get_windows_lid_action_dc_original() -> Option<u32> {
    ui_state_read()
        .get("windowsLidActionDcOriginal")
        .and_then(|v| v.as_u64()).filter(|value| *value <= 3)
        .map(|v| v as u32)
}

/// `getWindowsLidBackups`: refuses to hand back backups while the state file
/// is marked as needing recovery, and rejects malformed entries.
pub fn get_windows_lid_backups() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let state = ui_state_read_strict()?;
    if state.get("windowsLidBackups").is_some_and(|value| !value.is_object()) { return Err("Invalid power scheme backups".into()); }
    if state
        .get("windowsLidBackupRecoveryRequired")
        .and_then(|v| v.as_bool())
        == Some(true)
    {
        return Err("Power scheme backups require recovery from the saved corrupt state file".into());
    }
    let backups = state
        .get("windowsLidBackups")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    for (scheme, value) in &backups {
        if !is_guid(scheme) {
            return Err("Invalid power scheme backups".into());
        }
        let ok = value.as_object().is_some_and(|o| {
            o.get("ac").and_then(|v| v.as_u64()).is_some_and(|v| v <= 3)
                && o.get("dc").and_then(|v| v.as_u64()).is_some_and(|v| v <= 3)
        });
        if !ok {
            return Err("Invalid power scheme backups".into());
        }
    }
    Ok(backups)
}

/// `writeUiStateRecovering`: when the existing state file is unreadable, keep
/// a `.corrupt-<uuid>` copy and record `windowsLidBackupRecoveryRequired`.
pub fn write_ui_state_recovering(patch: &serde_json::Value) -> Result<(), String> {
    let patch = patch.as_object().ok_or("Invalid desktop UI state patch for power management")?.iter()
        .map(|(key, value)| (key.clone(), Some(value.clone()))).collect::<Vec<_>>();
    crate::app::ui_state::write_ui_state_recovering(&patch, &ui_state_path()).map_err(|error| error.to_string())
}

pub fn save_windows_lid_backups(backups: &serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    // `saveWindowsLidBackups` validates through getWindowsLidBackups first
    let _ = get_windows_lid_backups()?;
    ui_state_write(&serde_json::json!({
        "windowsLidBackups": serde_json::Value::Object(backups.clone()),
        "windowsLidActionAcOriginal": serde_json::Value::Null,
        "windowsLidActionDcOriginal": serde_json::Value::Null,
    }))
}

// ---------- orchestration (main/system/prevent-lid-sleep.ts) ----------

#[derive(Clone, Debug)]
pub struct PreventSleepState {
    pub system: String,
    pub lid: bool,
    pub lid_supported: bool,
    pub lid_needs_repair: bool,
}

impl PreventSleepState {
    pub fn to_json(&self) -> serde_json::Value {
        let mut obj = serde_json::json!({
            "system": self.system,
            "lid": self.lid,
            "lidSupported": self.lid_supported,
        });
        if self.lid_needs_repair {
            obj["lidNeedsRepair"] = serde_json::Value::Bool(true);
        }
        obj
    }
}

pub fn get_prevent_sleep_state() -> PreventSleepState {
    PreventSleepState {
        system: super::power_save_blocker::active_power_save_mode().as_str().into(),
        lid: get_prevent_lid_sleep(),
        lid_supported: detect_lid_supported(),
        lid_needs_repair: WINDOWS_LID_NEEDS_REPAIR.load(std::sync::atomic::Ordering::Acquire),
    }
}

/// Enable or disable lid-sleep prevention, matching
/// `updateLidSleepPrevention` in the TS.
static LID_OPERATION: std::sync::Mutex<()> = std::sync::Mutex::new(());
static SYSTEM_OPERATION: std::sync::Mutex<()> = std::sync::Mutex::new(());
static POWER_STOPPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn prepare_prevent_sleep_startup() { POWER_STOPPING.store(false, std::sync::atomic::Ordering::Release); }
pub fn cancel_prevent_sleep_startup() { POWER_STOPPING.store(true, std::sync::atomic::Ordering::Release); }

pub fn set_lid_sleep_prevention_enabled(enabled: bool) -> Result<PreventSleepState, String> {
    let _operation = LID_OPERATION.lock().map_err(|_| "Lid sleep operation poisoned")?;
    update_lid_sleep_prevention_locked(enabled)
}

fn update_lid_sleep_prevention_locked(enabled: bool) -> Result<PreventSleepState, String> {
    let result = with_windows_lid_lock(|| {
        if enabled {
            if !detect_lid_supported() { return Err("prevent-lid-sleep unsupported on this platform".into()); }
            enable_lid_prevention()?;
            if let Err(error) = save_prevent_lid_sleep(true) {
                #[cfg(not(windows))]
                { let _ = disable_lid_prevention(&Default::default()); }
                return Err(error);
            }
            if super::power_save_blocker::active_power_save_mode() == super::power_save_blocker::SleepPreventionMode::AllowSleep {
                set_system_sleep_mode("prevent-app-suspension")?;
            }
        } else {
            disable_lid_prevention(&Default::default())?;
            save_prevent_lid_sleep(false)?;
        }
        Ok(())
    });
    WINDOWS_LID_NEEDS_REPAIR.store(cfg!(windows) && result.is_err(), std::sync::atomic::Ordering::Release);
    result?;
    Ok(get_prevent_sleep_state())
}

pub fn set_system_sleep_prevention_enabled(mode: &str) -> Result<PreventSleepState, String> {
    if !is_sleep_prevention_mode(mode) { return Err(format!("unknown sleep prevention mode: {mode}")); }
    let _operation = LID_OPERATION.lock().map_err(|_| "Lid sleep operation poisoned")?;
    if mode == "allow-sleep" && get_prevent_lid_sleep() { update_lid_sleep_prevention_locked(false)?; }
    set_system_sleep_mode(mode)?;
    Ok(get_prevent_sleep_state())
}

pub fn set_system_sleep_mode(mode: &str) -> Result<(), String> {
    let _operation = SYSTEM_OPERATION.lock().map_err(|_| "System sleep operation poisoned")?;
    let previous = super::power_save_blocker::active_power_save_mode();
    super::power_save_blocker::try_apply_prevent_sleep(mode)?;
    if let Err(error) = set_prevent_system_sleep(mode) {
        if let Err(rollback) = super::power_save_blocker::try_apply_prevent_sleep(previous.as_str()) { return Err(format!("{error}; power inhibition rollback failed: {rollback}")); }
        return Err(error);
    }
    Ok(())
}

static WINDOWS_LID_NEEDS_REPAIR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn apply_prevent_sleep_on_launch() {
    let _operation = LID_OPERATION.lock().unwrap_or_else(|error| error.into_inner());
    if POWER_STOPPING.load(std::sync::atomic::Ordering::Acquire) { return; }
    {
        let _system = SYSTEM_OPERATION.lock().unwrap_or_else(|error| error.into_inner());
        super::power_save_blocker::apply_prevent_sleep(&get_prevent_system_sleep());
    }
    if POWER_STOPPING.load(std::sync::atomic::Ordering::Acquire) { return; }
    #[cfg(windows)]
    {
        let repair = with_windows_lid_lock(|| {
            let backups = get_windows_lid_backups()?;
            if !backups.is_empty() { open_windows_lid_state()?.migrate(&backups)?; save_windows_lid_backups(&serde_json::Map::new())?; }
            Ok(compute_windows_lid_needs_repair())
        }).unwrap_or(true);
        WINDOWS_LID_NEEDS_REPAIR.store(repair, std::sync::atomic::Ordering::Release);
    }
    #[cfg(not(windows))]
    if get_prevent_lid_sleep() {
        if let Err(error) = enable_lid_prevention() {
            crate::diagnostics::log::warn(&format!("[power] Could not restore lid inhibition: {error}"));
            if let Err(error) = save_prevent_lid_sleep(false) { crate::diagnostics::log::warn(&error); }
        }
    }
}

pub fn try_restore_prevent_sleep_before_quit() -> Result<(), String> {
    #[cfg(not(windows))]
    let lid = disable_lid_prevention(&Default::default());
    #[cfg(windows)]
    let lid: Result<(), String> = Ok(());
    let system = super::power_save_blocker::shutdown_power_save_blocker();
    lid.and(system)
}

pub fn restore_prevent_sleep_before_quit() {
    if let Err(error) = try_restore_prevent_sleep_before_quit() { crate::diagnostics::log::warn(&error); }
}

// ---------- platform enable/disable ----------

#[cfg(windows)]
fn enable_lid_prevention() -> Result<(String, u32, u32), String> {
    enable_windows_lid_sleep_prevention()
}

#[cfg(windows)]
fn disable_lid_prevention(_backup: &(String, u32, u32)) -> Result<(), String> {
    let backups = get_windows_lid_backups()?;
    reject_unscoped_legacy_backup(&backups)?;
    let mut shared = open_windows_lid_state()?;
    shared.migrate(&backups)?;
    if shared.owned().is_empty() && get_prevent_lid_sleep() && !shared.was_released() { return Err("Original power scheme backup is missing".into()); }
    let mut actions = Vec::new();
    let mut existing = None;
    for (scheme, original) in shared.restorable() {
        let current = query_windows_lid_actions(&scheme);
        let Some((_, ac, dc)) = current else {
            if existing.is_none() {
                let list = run_checked("powercfg", &["/list"])?;
                let ids: std::collections::HashSet<_> = list.lines().filter_map(scheme_id).collect();
                if ids.is_empty() { return Err("powercfg scheme list could not be parsed".into()); }
                existing = Some(ids);
            }
            if existing.as_ref().is_some_and(|ids| ids.contains(&scheme.to_ascii_lowercase())) { return Err("powercfg lid action query failed".into()); }
            continue;
        };
        let original_ac = original["ac"].as_u64().filter(|value| *value <= 3).ok_or("Invalid power scheme backup")? as u32;
        let original_dc = original["dc"].as_u64().filter(|value| *value <= 3).ok_or("Invalid power scheme backup")? as u32;
        let ac = (ac == WINDOWS_LIDACTION_DO_NOTHING && ac != original_ac).then_some(original_ac);
        let dc = (dc == WINDOWS_LIDACTION_DO_NOTHING && dc != original_dc).then_some(original_dc);
        if ac.is_some() || dc.is_some() { actions.push((scheme, ac, dc)); }
    }
    if !actions.is_empty() { write_windows_lid_actions(&actions)?; }
    save_windows_lid_backups(&serde_json::Map::new())?;
    shared.release()
}

#[cfg(not(windows))]
fn enable_lid_prevention() -> Result<(String, u32, u32), String> {
    lid_helper::start()?;
    Ok(Default::default())
}

#[cfg(not(windows))]
fn disable_lid_prevention(_backup: &(String, u32, u32)) -> Result<(), String> { lid_helper::stop() }

#[cfg(not(windows))]
#[path = "lid-helper.rs"]
mod lid_helper;


// ---------- WindowsLidState (main/system/windows-lid-state.ts) ----------

#[derive(Clone, Debug)]
pub struct LidPlan {
    pub ac: u32,
    pub dc: u32,
    pub owners: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LidStateData {
    pub plans: serde_json::Map<String, serde_json::Value>,
    pub released: Vec<String>,
}

pub struct WindowsLidState {
    pub file: std::path::PathBuf,
    pub owner: String,
    pub data: LidStateData,
}

/// `%LOCALAPPDATA%/Kimi Code/power-management/lid.json`
pub fn lid_state_path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| kimi_home());
    base.join("Kimi Code").join("power-management").join("lid.json")
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// sha256 of the normalized user-data + app paths, matching the TS ownerId().
pub fn lid_owner_id() -> String {
    let session = crate::release::pr_preview_launcher::child_session();
    let user_data = session.and_then(|session| session["userDataDir"].as_str()).map(std::path::PathBuf::from).unwrap_or_else(kimi_home);
    let executable = session.and_then(|session| session["hostExecutable"].as_str()).map(std::path::PathBuf::from).or_else(|| std::env::current_exe().ok()).unwrap_or_default();
    let app_path = executable.parent().unwrap_or(&executable);
    let material = format!("{}\0{}", user_data.to_string_lossy().to_lowercase().replace('/', "\\"), app_path.to_string_lossy().to_lowercase().replace('/', "\\"));
    sha256_hex(material.as_bytes())
}

pub fn validate_plan(id: &str, plan: &serde_json::Value) -> bool {
    if !is_guid(id) {
        return false;
    }
    let Some(obj) = plan.as_object() else { return false };
    let ac = obj.get("ac").and_then(|v| v.as_u64());
    let dc = obj.get("dc").and_then(|v| v.as_u64());
    let owners = obj.get("owners").and_then(|v| v.as_array());
    matches!(ac, Some(v) if v <= 3)
        && matches!(dc, Some(v) if v <= 3)
        && owners.is_some_and(|o| !o.is_empty() && o.iter().all(|v| v.as_str().is_some_and(|s| !s.is_empty())))
}

pub fn open_windows_lid_state() -> Result<WindowsLidState, String> {
    if cfg!(windows) && std::env::var_os("LOCALAPPDATA").is_none_or(|value| value.is_empty()) { return Err("LOCALAPPDATA is unavailable".into()); }
    let file = lid_state_path();
    let owner = lid_owner_id();
    let mut data = LidStateData::default();
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("Could not read shared power scheme backups: {error}")),
    };
    if let Some(text) = text {
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("Invalid shared power scheme backups: {e}"))?;
        let version = value.get("version").and_then(|v| v.as_u64());
        let released = value.get("released").and_then(|v| v.as_array());
        let plans = value.get("plans").and_then(|v| v.as_object());
        let ok = version == Some(1)
            && released.is_some_and(|r| r.iter().all(|v| v.as_str().is_some()))
            && plans.is_some_and(|p| p.iter().all(|(id, plan)| validate_plan(id, plan)));
        if !ok {
            return Err("Invalid shared power scheme backups".into());
        }
        data.plans = plans.cloned().unwrap_or_default();
        data.released = released
            .map(|r| r.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
    }
    Ok(WindowsLidState { file, owner, data })
}

impl WindowsLidState {
    fn save(&self) -> Result<(), String> {
        if let Some(parent) = self.file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
        }
        let root = serde_json::json!({
            "version": 1,
            "plans": serde_json::Value::Object(self.data.plans.clone()),
            "released": self.data.released,
        });
        crate::prelude::write_json_atomic(&self.file, &root)
    }

    fn add_owner(&mut self, id: &str, ac: u32, dc: u32) {
        self.data.released.retain(|o| o != &self.owner);
        let entry = self
            .data
            .plans
            .entry(id.to_string())
            .or_insert_with(|| serde_json::json!({ "ac": ac, "dc": dc, "owners": [] }));
        if let Some(owners) = entry.get_mut("owners").and_then(|v| v.as_array_mut()) {
            if !owners.iter().any(|o| o.as_str() == Some(self.owner.as_str())) {
                owners.push(serde_json::Value::String(self.owner.clone()));
            }
        }
    }

    /// `migrate`: legacy backups must not conflict with the shared plans.
    pub fn migrate(&mut self, backups: &serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
        for (id, original) in backups {
            if !is_guid(id) || original["ac"].as_u64().is_none_or(|value| value > 3) || original["dc"].as_u64().is_none_or(|value| value > 3) { return Err("Invalid power scheme backups".into()); }
            if let Some(existing) = self.data.plans.get(id) {
                let ea = existing.get("ac").and_then(|v| v.as_u64());
                let ed = existing.get("dc").and_then(|v| v.as_u64());
                let oa = original.get("ac").and_then(|v| v.as_u64());
                let od = original.get("dc").and_then(|v| v.as_u64());
                if ea != oa || ed != od {
                    return Err("Conflicting legacy power scheme backups; manual recovery is required".into());
                }
            }
        }
        for (id, original) in backups {
            let ac = original.get("ac").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let dc = original.get("dc").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            self.add_owner(id, ac, dc);
        }
        if !backups.is_empty() {
            self.save()?;
        }
        Ok(())
    }

    pub fn claim(&mut self, id: &str, ac: u32, dc: u32) -> Result<(), String> {
        if !is_guid(id) || ac > 3 || dc > 3 || self.owner.is_empty() { return Err("Invalid power scheme backup claim".into()); }
        self.add_owner(id, ac, dc);
        self.save()
    }

    pub fn owned(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut out = serde_json::Map::new();
        for (id, plan) in &self.data.plans {
            let owns = plan
                .get("owners")
                .and_then(|v| v.as_array())
                .is_some_and(|o| o.iter().any(|v| v.as_str() == Some(self.owner.as_str())));
            if owns {
                out.insert(
                    id.clone(),
                    serde_json::json!({
                        "ac": plan.get("ac").cloned().unwrap_or(serde_json::json!(0)),
                        "dc": plan.get("dc").cloned().unwrap_or(serde_json::json!(0)),
                    }),
                );
            }
        }
        out
    }

    pub fn restorable(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut out = serde_json::Map::new();
        for (id, plan) in &self.data.plans {
            let owners = plan.get("owners").and_then(|v| v.as_array());
            let sole = owners.is_some_and(|o| o.len() == 1 && o[0].as_str() == Some(self.owner.as_str()));
            if sole {
                out.insert(
                    id.clone(),
                    serde_json::json!({
                        "ac": plan.get("ac").cloned().unwrap_or(serde_json::json!(0)),
                        "dc": plan.get("dc").cloned().unwrap_or(serde_json::json!(0)),
                    }),
                );
            }
        }
        out
    }

    pub fn release(&mut self) -> Result<(), String> {
        for plan in self.data.plans.values_mut() {
            if let Some(owners) = plan.get_mut("owners").and_then(|v| v.as_array_mut()) {
                owners.retain(|o| o.as_str() != Some(self.owner.as_str()));
            }
        }
        self.data
            .plans
            .retain(|_, plan| plan.get("owners").and_then(|v| v.as_array()).is_some_and(|o| !o.is_empty()));
        if !self.data.released.iter().any(|o| o == &self.owner) {
            self.data.released.push(self.owner.clone());
        }
        self.save()
    }

    pub fn was_released(&self) -> bool {
        self.data.released.iter().any(|o| o == &self.owner)
    }
}

pub fn with_windows_lid_lock<T>(operation: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    if cfg!(windows) && std::env::var_os("LOCALAPPDATA").is_none_or(|value| value.is_empty()) { return Err("LOCALAPPDATA is unavailable".into()); }
    with_windows_lid_lock_for_path(&lid_state_path(), operation)
}

pub fn with_windows_lid_lock_for_path<T>(path: &std::path::Path, operation: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        #[link(name = "kernel32")]
        extern "system" {
            fn CreateMutexW(attributes: *const c_void, initial_owner: i32, name: *const u16) -> *mut c_void;
            fn WaitForSingleObject(handle: *mut c_void, timeout: u32) -> u32;
            fn ReleaseMutex(handle: *mut c_void) -> i32;
            fn CloseHandle(handle: *mut c_void) -> i32;
        }
        struct Guard { handle: *mut c_void, held: bool }
        impl Drop for Guard {
            fn drop(&mut self) { unsafe { if self.held { ReleaseMutex(self.handle); } CloseHandle(self.handle); } }
        }
        let hash = sha256_hex(path.to_string_lossy().to_lowercase().as_bytes());
        let name: Vec<u16> = format!("Global\\KimiCodeLid-{hash}").encode_utf16().chain(Some(0)).collect();
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() { return Err(format!("Power settings lock failed: {}", std::io::Error::last_os_error())); }
        let mut guard = Guard { handle, held: false };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
        loop {
            if POWER_STOPPING.load(std::sync::atomic::Ordering::Acquire) { return Err("Power settings operation cancelled during shutdown".into()); }
            match unsafe { WaitForSingleObject(handle, 100) } {
                0 | 0x80 => { guard.held = true; break; },
                0x102 if std::time::Instant::now() < deadline => {},
                0x102 => return Err("Power settings lock timed out".into()),
                _ => return Err(format!("Power settings lock failed: {}", std::io::Error::last_os_error())),
            }
        }
        operation()
    }
    #[cfg(not(windows))]
    { operation() }
}

// ---------- macOS clamshell-tool (main/system/prevent-lid-sleep.ts) ----------

/// `clamshellToolPath`: PR-preview native resource, then packaged
/// `resources/clamshell-tool/clamshell-tool`, then the dev build path.
pub fn clamshell_tool_path() -> std::path::PathBuf {
    if let Ok(preview) = std::env::var("KIMI_PR_PREVIEW_CLAMSHELL_TOOL") {
        if !preview.is_empty() {
            return std::path::PathBuf::from(preview);
        }
    }
    if let Some(preview) = crate::release::pr_preview_runtime::resolve_pr_preview_native_resource(&["clamshell-tool", "clamshell-tool"]) { return preview.into(); }
    if let Ok(executable) = std::env::current_exe() {
        if let Some(parent) = executable.parent() {
            for base in [parent.join("native"), parent.join("../Resources/native"), parent.join("../Resources")] {
                let helper = base.join("clamshell-tool/clamshell-tool");
                if helper.is_file() { return helper; }
            }
        }
    }
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/native/clamshell-tool/dist/clamshell-tool")
}

/// `detectLidSupported` on darwin: the helper binary must exist.
#[cfg(target_os = "macos")]
pub fn mac_lid_supported() -> bool {
    clamshell_tool_path().exists()
}

#[cfg(not(target_os = "macos"))]
pub fn mac_lid_supported() -> bool {
    false
}

/// `startMacLidSleepPrevention`: spawn the helper and wait for its first
/// stdout byte (the "ready" signal) within the 3s timeout.
#[cfg(target_os = "macos")]
pub fn start_mac_lid_prevention() -> Result<std::process::Child, String> {
    use std::io::Read;
    let mut child = Command::new(clamshell_tool_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("clamshell-tool failed: {e}"))?;
    lid_helper::await_ready(&mut child, None)?;
    Ok(child)
}

#[cfg(not(target_os = "macos"))]
pub fn start_mac_lid_prevention() -> Result<std::process::Child, String> {
    Err("prevent-lid-sleep unsupported on this platform".into())
}

/// `disableMacLidSleepPrevention`: end stdin then kill.
pub fn stop_mac_lid_prevention(child: &mut std::process::Child) {
    if let Some(stdin) = child.stdin.as_mut() {
        use std::io::Write;
        let _ = stdin.flush();
    }
    let _ = child.kill();
    let _ = child.wait();
}

// ---------- self checks ----------


pub fn prevent_sleep_self_checks() -> Result<(), String> {
    let lines = [
        "Power Scheme: Balanced",
        "",
        "Subgroup: Buttons",
        "  Setting: Lid action",
        "    AC Power Setting Index: 0x00000000",
        "    DC Power Setting Index: 0x00000001",
    ];
    let sample = lines.join(&chr_nl().to_string());
    let dbg = parse_windows_lid_actions(&sample);
    if dbg.is_none() { return Err(format!("lid parse failed; sample={sample:?}")); }
    let parsed = dbg.unwrap();
    if parsed != (0, 1) {
        return Err(format!("lid parse mismatch: {parsed:?}"));
    }
    let one = ["only one: 0x00000000"].join(&chr_nl().to_string());
    if parse_windows_lid_actions(&one).is_some() {
        return Err("lid parse accepted one value".into());
    }
    let out_of_range = ["a: 0x00000000", "b: 0x00000004"].join(&chr_nl().to_string());
    if parse_windows_lid_actions(&out_of_range).is_some() {
        return Err("lid parse accepted out-of-range".into());
    }
    if base64_utf16le("ab") != "YQBiAA==" {
        return Err(format!("base64 utf16le mismatch: {}", base64_utf16le("ab")));
    }
    if !is_sleep_prevention_mode("prevent-app-suspension") || is_sleep_prevention_mode("nope") {
        return Err("sleep mode check failed".into());
    }
    // PreventSleepState::to_json omits lidNeedsRepair when false
    let st = PreventSleepState { system: "allow-sleep".into(), lid: false, lid_supported: true, lid_needs_repair: false };
    let json = st.to_json();
    if json.get("lidNeedsRepair").is_some() {
        return Err("to_json should omit lidNeedsRepair when false".into());
    }
    let st2 = PreventSleepState { system: "prevent-app-suspension".into(), lid: true, lid_supported: true, lid_needs_repair: true };
    let json2 = st2.to_json();
    if json2.get("lidNeedsRepair").and_then(|v| v.as_bool()) != Some(true) {
        return Err("to_json should include lidNeedsRepair when true".into());
    }
    // guid validation used by writeWindowsLidActions
    if !is_guid("386ac6a0-7e5b-4a4e-9f0e-1a2b3c4d5e6f") {
        return Err("is_guid rejected a valid guid".into());
    }
    if is_guid("not-a-guid") {
        return Err("is_guid accepted an invalid guid".into());
    }
    // lid_state_path shape
    let path = lid_state_path().to_string_lossy().replace("\\", "/");
    if !path.ends_with("Kimi Code/power-management/lid.json") {
        return Err(format!("lid_state_path unexpected: {path}"));
    }
    // validate_plan accept/reject
    let good = serde_json::json!({"ac": 0, "dc": 1, "owners": ["abc"]});
    if !validate_plan("386ac6a0-7e5b-4a4e-9f0e-1a2b3c4d5e6f", &good) {
        return Err("validate_plan rejected a valid plan".into());
    }
    let bad_ac = serde_json::json!({"ac": 9, "dc": 1, "owners": ["abc"]});
    if validate_plan("386ac6a0-7e5b-4a4e-9f0e-1a2b3c4d5e6f", &bad_ac) {
        return Err("validate_plan accepted ac>3".into());
    }
    let no_owners = serde_json::json!({"ac": 0, "dc": 1, "owners": []});
    if validate_plan("386ac6a0-7e5b-4a4e-9f0e-1a2b3c4d5e6f", &no_owners) {
        return Err("validate_plan accepted empty owners".into());
    }
    if validate_plan("not-a-guid", &good) {
        return Err("validate_plan accepted a bad scheme id".into());
    }
    // clamshell_tool_path shape
    let tool = clamshell_tool_path().to_string_lossy().replace("\\", "/");
    if !tool.ends_with("clamshell-tool/clamshell-tool") && !tool.ends_with("clamshell-tool/dist/clamshell-tool") {
        return Err(format!("clamshell_tool_path unexpected: {tool}"));
    }
    Ok(())
}

#[cfg(test)]
mod native_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn native_lid_parser_handles_localized_labels_and_exact_hex_width() {
        assert_eq!(parse_windows_lid_actions("交流电:0x00000001\n直流电:\t0X00000003"), Some((1, 3)));
        for invalid in ["0x00000000\n0x00000001", "a:0x0\nb:0x00000001", "a:0x00000000\nb:0x00000004", "a:0x00000000\nb:0x00000001\nc:0x00000002"] {
            assert!(parse_windows_lid_actions(invalid).is_none(), "{invalid}");
        }
    }
}

fn chr_nl() -> char {
    10 as char
}

pub fn run_process(command: &str, args: &[&str]) -> Result<String, String> {
    run_checked(command, args)
}

pub fn probe_linux_inhibit() -> bool {
    if cfg!(target_os = "linux") {
        run_checked("systemd-inhibit", &["--list", "--no-pager"]).is_ok()
    } else {
        false
    }
}

pub fn start_linux_lid_sleep_prevention() -> Result<std::process::Child, String> {
    start_linux_lid_inhibit()
}

pub fn enable_linux_lid_sleep_prevention() -> Result<std::process::Child, String> {
    start_linux_lid_inhibit()
}

pub fn disable_linux_lid_sleep_prevention(child: &mut std::process::Child) {
    let _ = child.kill();
}

pub fn start_mac_lid_sleep_prevention() -> Result<std::process::Child, String> {
    start_mac_lid_prevention()
}

pub fn enable_mac_lid_sleep_prevention() -> Result<std::process::Child, String> {
    start_mac_lid_prevention()
}

pub fn disable_mac_lid_sleep_prevention(child: &mut std::process::Child) {
    stop_mac_lid_prevention(child);
}

pub fn compute_windows_lid_needs_repair() -> bool {
    let persisted = get_prevent_lid_sleep();
    let (Ok(mut backups), Ok(shared)) = (get_windows_lid_backups(), open_windows_lid_state()) else { return true; };
    let owned = shared.owned();
    backups.extend(owned.clone());
    match query_windows_lid_actions("scheme_current") {
        None => {
            persisted
                || !backups.is_empty()
                || get_windows_lid_action_ac_original().is_some()
                || get_windows_lid_action_dc_original().is_some()
        }
        Some((scheme, ac, dc)) => {
            if persisted {
                return !backups.contains_key(&scheme) || ac != 0 || dc != 0;
            }
            if !owned.is_empty() || backups.iter().any(|(id, original)| id != &scheme || original["ac"].as_u64() != Some(ac as u64) || original["dc"].as_u64() != Some(dc as u64)) { return true; }
            let orig_ac = get_windows_lid_action_ac_original();
            let orig_dc = get_windows_lid_action_dc_original();
            orig_ac.map(|v| ac != v).unwrap_or(false) || orig_dc.map(|v| dc != v).unwrap_or(false)
        }
    }
}

pub fn enable_lid_sleep_prevention() -> Result<(String, u32, u32), String> {
    enable_lid_prevention()
}

pub fn disable_lid_sleep_prevention(backup: &(String, u32, u32)) -> Result<(), String> {
    disable_lid_prevention(backup)
}

pub fn update_lid_sleep_prevention(enabled: bool) -> Result<PreventSleepState, String> {
    set_lid_sleep_prevention_enabled(enabled)
}
