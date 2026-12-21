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
        let trimmed = line.trim_end();
        let token = trimmed.rsplit(' ').next().unwrap_or("");
        let Some(hex) = token.strip_prefix("0x").or_else(|| token.strip_prefix("0X")) else {
            continue;
        };
        if hex.len() != 8 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        // the TS regex anchors on `:\s*0x…` at end of line
        let before = &trimmed[..trimmed.len() - token.len() - 1];
        if !before.trim_end().ends_with(':') {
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
    let out = Command::new(command)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{command} failed: {e}"))?;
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
        let candidate = &output[i..i + 36];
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
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("powershell failed: {e}"))?;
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

#[cfg(not(windows))]
pub fn detect_lid_supported() -> bool {
    false
}

/// `enableWindowsLidSleepPrevention`: back up the current AC/DC, then set both
/// to DO_NOTHING. Returns the original values so the caller can persist them.
pub fn enable_windows_lid_sleep_prevention() -> Result<(String, u32, u32), String> {
    let (scheme, ac, dc) = query_windows_lid_actions("scheme_current")
        .ok_or_else(|| "powercfg lid action query failed".to_string())?;
    if ac != WINDOWS_LIDACTION_DO_NOTHING || dc != WINDOWS_LIDACTION_DO_NOTHING {
        write_windows_lid_actions(&[(
            scheme.clone(),
            Some(WINDOWS_LIDACTION_DO_NOTHING),
            Some(WINDOWS_LIDACTION_DO_NOTHING),
        )])?;
    }
    Ok((scheme, ac, dc))
}

/// `disableWindowsLidSleepPrevention`: restore the backed-up AC/DC.
pub fn disable_windows_lid_sleep_prevention(scheme: &str, ac: u32, dc: u32) -> Result<(), String> {
    write_windows_lid_actions(&[(scheme.to_string(), Some(ac), Some(dc))])
}

/// Linux: hold `systemd-inhibit --what=handle-lid-switch` for the process
/// lifetime. Returns the child so the caller can kill it on disable.
#[cfg(target_os = "linux")]
pub fn start_linux_lid_inhibit() -> Result<std::process::Child, String> {
    Command::new("systemd-inhibit")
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
        .map_err(|e| format!("systemd-inhibit failed: {e}"))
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
    kimi_home().join("desktop-ui-state.json")
}

fn ui_state_read() -> serde_json::Value {
    std::fs::read_to_string(ui_state_path())
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .unwrap_or(serde_json::Value::Null)
}

fn ui_state_write(patch: &serde_json::Value) -> Result<(), String> {
    let mut state = ui_state_read();
    if !state.is_object() {
        state = serde_json::json!({});
    }
    if let (Some(dst), Some(src)) = (state.as_object_mut(), patch.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    crate::prelude::write_json_atomic(&ui_state_path(), &state)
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
        .and_then(|v| v.as_u64())
        .map(|v| v as u32)
}

pub fn get_windows_lid_action_dc_original() -> Option<u32> {
    ui_state_read()
        .get("windowsLidActionDcOriginal")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32)
}

/// `getWindowsLidBackups`: refuses to hand back backups while the state file
/// is marked as needing recovery, and rejects malformed entries.
pub fn get_windows_lid_backups() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let state = ui_state_read();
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
    let path = ui_state_path();
    let existing = std::fs::read_to_string(&path).ok();
    let parsed = existing
        .as_deref()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok());
    if existing.is_some() && parsed.is_none() {
        let stamp = format!("{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        let corrupt = std::path::PathBuf::from(format!("{}.corrupt-{}", path.display(), stamp));
        let _ = std::fs::copy(&path, &corrupt);
        let mut recovered = patch.clone();
        if let Some(obj) = recovered.as_object_mut() {
            obj.insert("windowsLidBackupRecoveryRequired".into(), serde_json::Value::Bool(true));
        }
        return crate::prelude::write_json_atomic(&path, &recovered);
    }
    ui_state_write(patch)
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
        system: get_prevent_system_sleep(),
        lid: get_prevent_lid_sleep(),
        lid_supported: detect_lid_supported(),
        lid_needs_repair: false,
    }
}

/// Enable or disable lid-sleep prevention, matching
/// `updateLidSleepPrevention` in the TS.
pub fn set_lid_sleep_prevention_enabled(enabled: bool) -> Result<PreventSleepState, String> {
    if enabled {
        if !detect_lid_supported() {
            return Err("prevent-lid-sleep unsupported on this platform".into());
        }
        let backup = enable_lid_prevention()?;
        if let Err(e) = save_prevent_lid_sleep(true) {
            let _ = disable_lid_prevention(&backup);
            return Err(e);
        }
        if get_prevent_system_sleep() == "allow-sleep" {
            set_system_sleep_mode("prevent-app-suspension")?;
        }
    } else {
        let backup = current_lid_backup()?;
        disable_lid_prevention(&backup)?;
        save_prevent_lid_sleep(false)?;
    }
    Ok(get_prevent_sleep_state())
}

pub fn set_system_sleep_prevention_enabled(mode: &str) -> Result<PreventSleepState, String> {
    if !is_sleep_prevention_mode(mode) {
        return Err(format!("unknown sleep prevention mode: {mode}"));
    }
    if mode == "allow-sleep" && get_prevent_lid_sleep() {
        let _ = set_lid_sleep_prevention_enabled(false);
    }
    set_system_sleep_mode(mode)?;
    Ok(get_prevent_sleep_state())
}

pub fn set_system_sleep_mode(mode: &str) -> Result<(), String> {
    set_prevent_system_sleep(mode)?;
    super::apply_prevent_sleep(mode);
    Ok(())
}

/// `applyPreventSleepOnLaunch`: restore the persisted system mode and re-arm
/// lid prevention when it was on.
pub fn apply_prevent_sleep_on_launch() {
    let mode = get_prevent_system_sleep();
    super::apply_prevent_sleep(&mode);
    if !get_prevent_lid_sleep() {
        return;
    }
    let _ = enable_lid_prevention();
}

/// `restorePreventSleepBeforeQuit`: release lid prevention on quit.
pub fn restore_prevent_sleep_before_quit() {
    let _ = disable_lid_prevention(&current_lid_backup().unwrap_or_default());
}

// ---------- platform enable/disable ----------

#[cfg(windows)]
fn enable_lid_prevention() -> Result<(String, u32, u32), String> {
    enable_windows_lid_sleep_prevention()
}

#[cfg(windows)]
fn disable_lid_prevention(backup: &(String, u32, u32)) -> Result<(), String> {
    if backup.0.is_empty() {
        return Ok(());
    }
    disable_windows_lid_sleep_prevention(&backup.0, backup.1, backup.2)
}

#[cfg(windows)]
fn current_lid_backup() -> Result<(String, u32, u32), String> {
    query_windows_lid_actions("scheme_current").ok_or_else(|| "powercfg lid action query failed".to_string())
}

#[cfg(not(windows))]
fn enable_lid_prevention() -> Result<(String, u32, u32), String> {
    Err("prevent-lid-sleep unsupported on this platform".into())
}

#[cfg(not(windows))]
fn disable_lid_prevention(_backup: &(String, u32, u32)) -> Result<(), String> {
    Ok(())
}

#[cfg(not(windows))]
fn current_lid_backup() -> Result<(String, u32, u32), String> {
    Err("prevent-lid-sleep unsupported on this platform".into())
}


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
    let mut material = String::new();
    if let Ok(dir) = std::env::current_exe() {
        material.push_str(&dir.to_string_lossy().to_lowercase().replace('\\', "/"));
    }
    material.push('\0');
    material.push_str(&kimi_home().to_string_lossy().to_lowercase().replace('\\', "/"));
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
    let file = lid_state_path();
    let owner = lid_owner_id();
    let mut data = LidStateData::default();
    if let Ok(text) = std::fs::read_to_string(&file) {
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

/// `withWindowsLidLock`: a named Global mutex held by a PowerShell child for
/// the duration of the operation.
pub fn with_windows_lid_lock<T>(operation: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    #[cfg(windows)]
    {
        let hash = sha256_hex(lid_state_path().to_string_lossy().to_lowercase().as_bytes());
        let script = format!(
            "$ErrorActionPreference='Stop'; $m=[Threading.Mutex]::new($false,'Global\\KimiCodeLid-{hash}'); $held=$false; try {{ try {{ $held=$m.WaitOne(180000) }} catch [Threading.AbandonedMutexException] {{ $held=$true }}; if (!$held) {{ exit 2 }}; [Console]::Out.WriteLine('ready'); [Console]::Out.Flush(); [Console]::In.ReadLine() | Out-Null }} finally {{ if ($held) {{ $m.ReleaseMutex() }}; $m.Dispose() }}"
        );
        let encoded = base64_utf16le(&script);
        let mut child = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Power settings lock failed: {e}"))?;
        use std::io::Read;
        let mut out = Vec::new();
        let mut buf = [0u8; 256];
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(185);
        loop {
            if std::time::Instant::now() > deadline {
                let _ = child.kill();
                return Err("Power settings lock timed out".into());
            }
            match child.stdout.as_mut().and_then(|s| s.read(&mut buf).ok()) {
                Some(0) | None => {
                    let _ = child.kill();
                    return Err("Power settings lock exited".into());
                }
                Some(n) => {
                    out.extend_from_slice(&buf[..n]);
                    if String::from_utf8_lossy(&out).contains("ready") {
                        break;
                    }
                }
            }
        }
        let result = operation();
        if let Some(stdin) = child.stdin.as_mut() {
            use std::io::Write;
            let _ = stdin.write_all(b"\n");
        }
        let _ = child.wait();
        result
    }
    #[cfg(not(windows))]
    {
        operation()
    }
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
    let home = kimi_home();
    let packaged = home
        .join("resources")
        .join("clamshell-tool")
        .join("clamshell-tool");
    if packaged.exists() {
        return packaged;
    }
    home.join("native")
        .join("clamshell-tool")
        .join("dist")
        .join("clamshell-tool")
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
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(LID_SLEEP_HELPER_TIMEOUT_MS);
    let mut buf = [0u8; 64];
    loop {
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            return Err("clamshell-tool timed out".into());
        }
        match child.stdout.as_mut().and_then(|s| s.read(&mut buf).ok()) {
            Some(0) | None => {
                let _ = child.kill();
                return Err("clamshell-tool exited before activation".into());
            }
            Some(_) => return Ok(child),
        }
    }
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

fn chr_nl() -> char {
    10 as char
}
