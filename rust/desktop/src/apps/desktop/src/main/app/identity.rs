//! Ported from apps/desktop/src/main/app/identity.ts (22 lines).
//! Constants from apps/desktop/src/shared/identity.ts and
//! packages/oauth/src/identity.ts (createKimiDeviceId).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const DESKTOP_PRODUCT_NAME: &str = "kimi-code-desktop";
pub const DESKTOP_MSH_PLATFORM: &str = "kimi_code_desktop";
pub const DESKTOP_DISPLAY_NAME: &str = "Kimi Code";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KimiHostIdentity {
    pub product_name: String,
    pub version: String,
    pub platform: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopHostIdentity {
    pub identity: KimiHostIdentity,
    pub device_id: String,
}

/// identity.ts: resolveDesktopHostIdentity
pub fn resolve_desktop_host_identity(home_dir: &std::path::Path, version: &str) -> DesktopHostIdentity {
    DesktopHostIdentity {
        identity: KimiHostIdentity {
            product_name: DESKTOP_PRODUCT_NAME.to_string(),
            version: version.to_string(),
            platform: DESKTOP_MSH_PLATFORM.to_string(),
        },
        device_id: create_kimi_device_id(home_dir),
    }
}

/// packages/oauth/src/identity.ts:43-72 — trimmed non-empty `<home>/device_id`
/// wins; otherwise a random UUID is generated, the home dir created and the
/// bare id (no newline) written.
pub fn create_kimi_device_id(home_dir: &std::path::Path) -> String {
    let path = home_dir.join("device_id");
    if let Ok(text) = std::fs::read_to_string(&path) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let generated = uuid_v4_string();
    let _ = std::fs::create_dir_all(home_dir);
    let _ = std::fs::write(&path, generated.as_bytes());
    generated
}

pub fn identity_self_checks() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("kimi-identity-{}", uuid_v4_string()));
    let identity = resolve_desktop_host_identity(&dir, "1.2.3");
    if identity.identity.product_name != DESKTOP_PRODUCT_NAME
        || identity.identity.platform != DESKTOP_MSH_PLATFORM
        || identity.identity.version != "1.2.3"
    {
        return Err("identity fields".into());
    }
    let stored = std::fs::read_to_string(dir.join("device_id")).map_err(|e| e.to_string())?;
    if stored != identity.device_id || stored.contains('\n') {
        return Err("device_id file".into());
    }
    let again = resolve_desktop_host_identity(&dir, "1.2.3");
    if again.device_id != identity.device_id {
        return Err("device_id must be stable".into());
    }
    let _ = std::fs::write(dir.join("device_id"), "  padded-id  \n");
    if resolve_desktop_host_identity(&dir, "1.2.3").device_id != "padded-id" {
        return Err("trimmed device_id".into());
    }
    let _ = std::fs::write(dir.join("device_id"), "   \n");
    let regenerated = resolve_desktop_host_identity(&dir, "1.2.3").device_id;
    if regenerated.trim().is_empty() || regenerated == "padded-id" {
        return Err("blank device_id must regenerate".into());
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
