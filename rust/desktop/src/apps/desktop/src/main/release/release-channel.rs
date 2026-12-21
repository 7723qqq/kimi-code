//! Ported from apps/desktop/src/main/release/release-channel.ts (41 lines).
//! Constants from apps/desktop/src/shared/identity.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const DESKTOP_WINDOWS_APP_ID: &str = "com.kimi.code.desktop";
pub const DESKTOP_WINDOWS_DEV_APP_ID: &str = "com.kimi.code.desktop.dev";

/// release-channel.ts: isCanaryVersion
pub fn is_canary_version(version: &str) -> bool {
    version.contains("-canary.")
}

/// release-channel.ts: isPreviewVersion
pub fn is_preview_version(version: &str) -> bool {
    version.contains("-preview.")
}

/// release-channel.ts: windowsAppId
pub fn windows_app_id(is_packaged: bool, version: &str) -> String {
    if !is_packaged {
        return DESKTOP_WINDOWS_DEV_APP_ID.to_string();
    }
    if is_canary_version(version) {
        return format!("{DESKTOP_WINDOWS_APP_ID}.canary");
    }
    if is_preview_version(version) {
        return format!("{DESKTOP_WINDOWS_APP_ID}.preview");
    }
    DESKTOP_WINDOWS_APP_ID.to_string()
}

/// release-channel.ts: ReleaseChannelName / releaseChannelName
pub fn release_channel_name(version: &str, is_packaged: bool) -> &'static str {
    if !is_packaged {
        return "dev";
    }
    if is_canary_version(version) {
        return "canary";
    }
    if is_preview_version(version) {
        return "preview";
    }
    "stable"
}

/// release-channel.ts: isDevCanaryOverride (KIMI_DESKTOP_CANARY === 'true')
pub fn is_dev_canary_override(is_packaged: bool) -> bool {
    !is_packaged
        && std::env::var("KIMI_DESKTOP_CANARY")
            .map(|v| v == "true")
            .unwrap_or(false)
}

/// release-channel.ts: isCanaryDisplay
pub fn is_canary_display(version: &str, is_packaged: bool) -> bool {
    is_canary_version(version) || is_dev_canary_override(is_packaged)
}

/// release-channel.ts: isCanaryChannelEnabled
pub fn is_canary_channel_enabled(version: &str, is_packaged: bool) -> bool {
    !is_packaged || is_canary_version(version)
}

/// release-channel.ts: isScreenshotShortcutEnabled
pub fn is_screenshot_shortcut_enabled(version: &str) -> bool {
    !is_canary_version(version) && !is_preview_version(version)
}

pub fn release_channel_self_checks() -> Result<(), String> {
    let cases: &[(&str, bool, &str, &str, &str)] = &[
        ("1.2.3", true, "stable", "com.kimi.code.desktop", "stable"),
        ("1.2.3-canary.4", true, "canary", "com.kimi.code.desktop.canary", "canary"),
        ("1.2.3-preview.1", true, "preview", "com.kimi.code.desktop.preview", "preview"),
        ("1.2.3-canary.4", false, "dev", "com.kimi.code.desktop.dev", "dev"),
    ];
    for (version, packaged, channel, app_id, name) in cases {
        if release_channel_name(version, *packaged) != *channel {
            return Err(format!("release_channel_name({version},{packaged})"));
        }
        if windows_app_id(*packaged, version) != *app_id {
            return Err(format!("windows_app_id({version},{packaged})"));
        }
        if release_channel_name(version, *packaged) != *name {
            return Err(format!("channel name {version}"));
        }
    }
    if !is_screenshot_shortcut_enabled("1.2.3") {
        return Err("screenshot shortcut stable".into());
    }
    if is_screenshot_shortcut_enabled("1.2.3-canary.1") || is_screenshot_shortcut_enabled("1.2.3-preview.1") {
        return Err("screenshot shortcut pre-release".into());
    }
    if !is_canary_channel_enabled("1.2.3-canary.1", true) || is_canary_channel_enabled("1.2.3", true) {
        return Err("canary channel enabled".into());
    }
    if !is_canary_channel_enabled("1.2.3", false) {
        return Err("canary channel unpackaged".into());
    }
    Ok(())
}
