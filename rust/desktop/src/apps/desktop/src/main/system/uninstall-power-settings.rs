//! Uninstall-time power-settings restore, ported from
//! apps/desktop/src/main/system/uninstall-power-settings.ts.

/// `restorePowerSettingsForUninstall`: turn lid-sleep prevention off before
/// the uninstaller removes the app. Returns the exit code the TS passes to
/// `app.exit` (0 on success, 1 on any failure).
pub fn restore_power_settings_for_uninstall() -> i32 {
    if !cfg!(windows) {
        return 1;
    }
    match crate::system::set_lid_sleep_prevention_enabled(false) {
        Ok(_) => 0,
        Err(_) => 1,
    }
}

pub fn uninstall_power_settings_self_checks() -> Result<(), String> {
    // off Windows the restore always reports failure (the TS exits 1)
    if cfg!(not(windows)) && restore_power_settings_for_uninstall() != 1 {
        return Err("restore should exit 1 off Windows".into());
    }
    Ok(())
}
