//! Ported from apps/desktop/src/main/browser/browser-system-permissions.ts (31 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserSitePermission {
    Camera,
    Microphone,
}

impl BrowserSitePermission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Microphone => "microphone",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAccessStatus {
    Granted,
    Denied,
    Restricted,
    Unknown,
}

impl MediaAccessStatus {
    pub fn parse(value: &str) -> Self {
        match value {
            "denied" => Self::Denied,
            "restricted" => Self::Restricted,
            "unknown" => Self::Unknown,
            _ => Self::Granted,
        }
    }
}

pub fn get_browser_system_permission_denials(
    platform: &str,
    camera: MediaAccessStatus,
    microphone: MediaAccessStatus,
) -> Vec<BrowserSitePermission> {
    browser_system_permission_denials(platform, camera, microphone)
}

pub fn open_browser_system_permission_settings(
    platform: &str,
    permission: BrowserSitePermission,
) -> Option<&'static str> {
    system_permission_settings_url(platform, permission)
}

/// browser-system-permissions.ts: SETTINGS_URLS
pub fn system_permission_settings_url(platform: &str, permission: BrowserSitePermission) -> Option<&'static str> {
    match (platform, permission) {
        ("darwin", BrowserSitePermission::Camera) => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Camera")
        }
        ("darwin", BrowserSitePermission::Microphone) => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
        }
        ("win32", BrowserSitePermission::Camera) => Some("ms-settings:privacy-webcam"),
        ("win32", BrowserSitePermission::Microphone) => Some("ms-settings:privacy-microphone"),
        _ => None,
    }
}

/// browser-system-permissions.ts: getBrowserSystemPermissionDenials
pub fn browser_system_permission_denials(
    platform: &str,
    camera: MediaAccessStatus,
    microphone: MediaAccessStatus,
) -> Vec<BrowserSitePermission> {
    if platform != "darwin" && platform != "win32" {
        return Vec::new();
    }
    let mut denials = Vec::new();
    if matches!(camera, MediaAccessStatus::Denied | MediaAccessStatus::Restricted) {
        denials.push(BrowserSitePermission::Camera);
    }
    if matches!(microphone, MediaAccessStatus::Denied | MediaAccessStatus::Restricted) {
        denials.push(BrowserSitePermission::Microphone);
    }
    denials
}

pub fn system_permissions_self_checks() -> Result<(), String> {
    if system_permission_settings_url("win32", BrowserSitePermission::Camera) != Some("ms-settings:privacy-webcam") {
        return Err("win camera".into());
    }
    if system_permission_settings_url("win32", BrowserSitePermission::Microphone) != Some("ms-settings:privacy-microphone") {
        return Err("win mic".into());
    }
    if system_permission_settings_url("darwin", BrowserSitePermission::Camera)
        != Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Camera")
    {
        return Err("mac camera".into());
    }
    if system_permission_settings_url("linux", BrowserSitePermission::Camera).is_some() {
        return Err("linux has no page".into());
    }
    if browser_system_permission_denials("linux", MediaAccessStatus::Denied, MediaAccessStatus::Denied).len() != 0 {
        return Err("linux denials".into());
    }
    let denials = browser_system_permission_denials("win32", MediaAccessStatus::Denied, MediaAccessStatus::Restricted);
    if denials != vec![BrowserSitePermission::Camera, BrowserSitePermission::Microphone] {
        return Err(format!("denials: {denials:?}"));
    }
    if !browser_system_permission_denials("darwin", MediaAccessStatus::Granted, MediaAccessStatus::Unknown).is_empty() {
        return Err("granted".into());
    }
    if MediaAccessStatus::parse("restricted") != MediaAccessStatus::Restricted
        || MediaAccessStatus::parse("granted") != MediaAccessStatus::Granted
        || MediaAccessStatus::parse("other") != MediaAccessStatus::Granted
    {
        return Err("status parse".into());
    }
    Ok(())
}
