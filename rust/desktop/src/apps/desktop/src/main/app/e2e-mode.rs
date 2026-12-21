//! Ported from apps/desktop/src/main/app/e2e-mode.ts (7 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum E2eWindowMode {
    Visible,
    Quiet,
}

impl E2eWindowMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Visible => "visible",
            Self::Quiet => "quiet",
        }
    }
}

/// e2e-mode.ts: e2eWindowMode — null when packaged; `quiet` / `1` map to the
/// two modes, anything else is null.
pub fn e2e_window_mode(is_packaged: bool, env_value: Option<&str>) -> Option<E2eWindowMode> {
    if is_packaged {
        return None;
    }
    match env_value {
        Some("quiet") => Some(E2eWindowMode::Quiet),
        Some("1") => Some(E2eWindowMode::Visible),
        _ => None,
    }
}

pub fn e2e_mode_self_checks() -> Result<(), String> {
    if e2e_window_mode(true, Some("1")).is_some() {
        return Err("packaged must be null".into());
    }
    if e2e_window_mode(false, Some("quiet")) != Some(E2eWindowMode::Quiet) {
        return Err("quiet".into());
    }
    if e2e_window_mode(false, Some("1")) != Some(E2eWindowMode::Visible) {
        return Err("visible".into());
    }
    for other in [None, Some(""), Some("0"), Some("true"), Some("QUIET")] {
        if e2e_window_mode(false, other).is_some() {
            return Err(format!("unexpected mode for {other:?}"));
        }
    }
    Ok(())
}
