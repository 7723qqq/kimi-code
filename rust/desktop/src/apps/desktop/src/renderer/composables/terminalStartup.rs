//! Port of `apps/desktop/src/renderer/composables/terminalStartup.ts`.
//!
//! The xterm.js/DOM construction (`loadTerminal`/`prepareTerminal`) is modeled
//! through traits and pure helpers; font selection and the terminal area
//! registry mirror the TS behaviour.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

use crate::packages::app_core::src::composables::default_font_families::quote_font_family;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/terminalStartup.ts";
pub const TS_LINES: usize = 155;

pub const TS_FUNCTIONS: &[&str] = &[
    "terminalFonts",
    "loadTerminal",
    "useTerminalArea",
    "prepareTerminal",
];

pub const TERMINAL_FONT: &str = "ui-monospace, \"SF Mono\", SFMono-Regular, Menlo, \"Cascadia Mono\", Consolas, \"Symbols Nerd Font Mono\", \"MesloLGS NF\", \"MesloLGS Nerd Font Mono\", \"JetBrainsMono Nerd Font Mono\", \"Hack Nerd Font Mono\", \"FiraCode Nerd Font Mono\", monospace";
pub const DEFAULT_TERMINAL_FONT_SIZE: f64 = 13.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TerminalAreaTarget {
    Tabs,
    PanelTabs,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalArea {
    pub reserved: f64,
}

pub fn terminal_font_family(families: &[String]) -> String {
    if families.is_empty() {
        return TERMINAL_FONT.to_string();
    }
    let quoted: Vec<String> = families.iter().map(|family| quote_font_family(family)).collect();
    format!("{}, {TERMINAL_FONT}", quoted.join(", "))
}

pub fn token_px(read_token: &mut dyn FnMut(&str) -> Option<f64>, name: &str, fallback: f64) -> f64 {
    match read_token(name) {
        Some(px) if px.is_finite() && px > 0.0 => px,
        _ => fallback,
    }
}

pub fn terminal_font_size(
    preferred: Option<f64>,
    read_token: &mut dyn FnMut(&str) -> Option<f64>,
) -> f64 {
    match preferred {
        Some(size) => size,
        None => token_px(read_token, "--md-b2", DEFAULT_TERMINAL_FONT_SIZE),
    }
}

pub fn terminal_grid_from_dimensions(
    cols: Option<f64>,
    rows: Option<f64>,
) -> Result<(usize, usize), String> {
    let (Some(cols), Some(rows)) = (cols, rows) else {
        return Err("Cannot measure terminal cells".to_string());
    };
    let valid = |value: f64| value.is_finite() && value.fract() == 0.0 && value >= 1.0;
    if !valid(cols) || !valid(rows) {
        return Err("Cannot measure terminal cells".to_string());
    }
    Ok((cols as usize, rows as usize))
}

/// Loyal model of the `areas` reactive map + `useTerminalArea` watchEffect.
#[derive(Default)]
pub struct TerminalAreaRegistry {
    areas: BTreeMap<TerminalAreaTarget, TerminalArea>,
}

impl TerminalAreaRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(
        &mut self,
        target: TerminalAreaTarget,
        host_present: bool,
        unavailable: bool,
        inset: Option<f64>,
    ) {
        if !host_present || unavailable {
            return;
        }
        self.areas.insert(target, TerminalArea { reserved: inset.unwrap_or(0.0) });
    }

    pub fn clear(&mut self, target: TerminalAreaTarget) {
        self.areas.remove(&target);
    }

    pub fn get(&self, target: TerminalAreaTarget) -> Option<TerminalArea> {
        self.areas.get(&target).copied()
    }

    pub fn area_ready(width: f64, height: f64, area: &TerminalArea) -> bool {
        width > 0.0 && height > area.reserved
    }

    /// Resolves the visible grid host size for `prepareTerminal` once the area
    /// has positive width and height beyond its reserved inset.
    pub fn measure_host(
        &self,
        target: TerminalAreaTarget,
        width: f64,
        height: f64,
        valid: bool,
    ) -> Option<(f64, f64)> {
        if !valid {
            return None;
        }
        let area = self.areas.get(&target)?;
        if !Self::area_ready(width, height, area) {
            return None;
        }
        Some((width, height - area.reserved))
    }
}

/// `TerminalGrid`: `{ cols, rows }` with the opened instance owned by the
/// caller in this synchronous model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalGrid {
    pub cols: usize,
    pub rows: usize,
}

pub trait TerminalInstanceOpener {
    fn propose_dimensions(&mut self) -> Option<(f64, f64)>;
    fn resize(&mut self, cols: usize, rows: usize);
    fn dispose(&mut self);
}

pub fn use_terminal_area(
    registry: &mut TerminalAreaRegistry,
    target: TerminalAreaTarget,
    host_present: bool,
    unavailable: bool,
    inset: Option<f64>,
) {
    registry.set(target, host_present, unavailable, inset);
}

pub fn wait_for_area(
    registry: &TerminalAreaRegistry,
    target: TerminalAreaTarget,
    width: f64,
    height: f64,
    valid: bool,
) -> Option<(f64, f64)> {
    registry.measure_host(target, width, height, valid)
}

pub fn prepare_terminal(
    opener: &mut dyn TerminalInstanceOpener,
) -> Result<TerminalGrid, String> {
    prepare_terminal_grid(opener)
}

/// Mirrors the measurement/validation half of `prepareTerminal`: open the
/// hidden host, propose dimensions, resize the terminal, dispose on error.
pub fn prepare_terminal_grid(
    opener: &mut dyn TerminalInstanceOpener,
) -> Result<TerminalGrid, String> {
    let proposed = opener.propose_dimensions();
    let (cols, rows) = match proposed {
        None => {
            opener.dispose();
            return Err("Cannot measure terminal cells".to_string());
        }
        Some((cols, rows)) => match terminal_grid_from_dimensions(Some(cols), Some(rows)) {
            Ok(size) => size,
            Err(error) => {
                opener.dispose();
                return Err(error);
            }
        },
    };
    opener.resize(cols, rows);
    Ok(TerminalGrid { cols, rows })
}

/// `terminalFonts()`: resolves the effective font family and size pair for a terminal instance.
pub fn terminal_fonts(
    families: &[String],
    preferred_size: Option<f64>,
    read_token: &mut dyn FnMut(&str) -> Option<f64>,
) -> (String, f64) {
    (
        terminal_font_family(families),
        terminal_font_size(preferred_size, read_token),
    )
}

/// `loadTerminal()`: prepares the terminal grid using the opener and resolved fonts.
pub fn load_terminal(
    opener: &mut dyn TerminalInstanceOpener,
    families: &[String],
    preferred_size: Option<f64>,
    read_token: &mut dyn FnMut(&str) -> Option<f64>,
) -> Result<(TerminalGrid, String, f64), String> {
    let (family, size) = terminal_fonts(families, preferred_size, read_token);
    let grid = prepare_terminal_grid(opener)?;
    Ok((grid, family, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn chooses_terminal_font_family_and_size() {
        assert_eq!(terminal_font_family(&[]), TERMINAL_FONT);
        let custom = terminal_font_family(&["JetBrains Mono".to_string(), "Menlo".to_string()]);
        assert!(custom.starts_with("\"JetBrains Mono\", \"Menlo\", ui-monospace"));
        assert_eq!(terminal_font_size(Some(15.0), &mut |_| Some(99.0)), 15.0);
        assert_eq!(terminal_font_size(None, &mut |name| (name == "--md-b2").then_some(14.0)), 14.0);
        assert_eq!(terminal_font_size(None, &mut |_| Some(0.0)), DEFAULT_TERMINAL_FONT_SIZE);
        assert_eq!(token_px(&mut |_| Some(f64::NAN), "--md-b2", 13.0), 13.0);
    }

    #[core::prelude::v1::test]
    fn validates_terminal_dimensions() {
        assert_eq!(terminal_grid_from_dimensions(Some(80.0), Some(24.0)), Ok((80, 24)));
        assert!(terminal_grid_from_dimensions(None, Some(24.0)).is_err());
        assert!(terminal_grid_from_dimensions(Some(80.5), Some(24.0)).is_err());
        assert!(terminal_grid_from_dimensions(Some(0.0), Some(24.0)).is_err());
        assert!(terminal_grid_from_dimensions(Some(80.0), Some(-1.0)).is_err());
    }

    #[core::prelude::v1::test]
    fn tracks_areas_and_measures_visible_host() {
        let mut registry = TerminalAreaRegistry::new();
        assert!(registry.measure_host(TerminalAreaTarget::Tabs, 100.0, 50.0, true).is_none());
        registry.set(TerminalAreaTarget::Tabs, true, false, None);
        assert_eq!(registry.measure_host(TerminalAreaTarget::Tabs, 100.0, 50.0, true), Some((100.0, 50.0)));
        assert!(registry.measure_host(TerminalAreaTarget::Tabs, 0.0, 50.0, true).is_none());
        assert!(registry.measure_host(TerminalAreaTarget::Tabs, 100.0, 50.0, false).is_none());
        registry.set(TerminalAreaTarget::PanelTabs, true, true, Some(48.0));
        assert!(registry.get(TerminalAreaTarget::PanelTabs).is_none());
        registry.set(TerminalAreaTarget::PanelTabs, true, false, Some(48.0));
        assert_eq!(registry.get(TerminalAreaTarget::PanelTabs).unwrap().reserved, 48.0);
        assert!(registry.measure_host(TerminalAreaTarget::PanelTabs, 100.0, 48.0, true).is_none());
        assert_eq!(registry.measure_host(TerminalAreaTarget::PanelTabs, 100.0, 80.0, true), Some((100.0, 32.0)));
        registry.clear(TerminalAreaTarget::Tabs);
        assert!(registry.measure_host(TerminalAreaTarget::Tabs, 100.0, 50.0, true).is_none());
    }

    struct Opener {
        dims: Option<(f64, f64)>,
        resized: Option<(usize, usize)>,
        disposed: bool,
    }
    impl TerminalInstanceOpener for Opener {
        fn propose_dimensions(&mut self) -> Option<(f64, f64)> {
            self.dims
        }
        fn resize(&mut self, cols: usize, rows: usize) {
            self.resized = Some((cols, rows));
        }
        fn dispose(&mut self) {
            self.disposed = true;
        }
    }

    #[core::prelude::v1::test]
    fn prepares_grid_or_disposes_on_failure() {
        let mut ok = Opener { dims: Some((120.0, 40.0)), resized: None, disposed: false };
        assert_eq!(prepare_terminal_grid(&mut ok), Ok(TerminalGrid { cols: 120, rows: 40 }));
        assert_eq!(ok.resized, Some((120, 40)));
        assert!(!ok.disposed);
        let mut bad = Opener { dims: Some((120.5, 40.0)), resized: None, disposed: false };
        assert_eq!(prepare_terminal_grid(&mut bad).unwrap_err(), "Cannot measure terminal cells");
        assert!(bad.disposed);
        let mut missing = Opener { dims: None, resized: None, disposed: false };
        assert!(prepare_terminal_grid(&mut missing).is_err());
        assert!(missing.disposed);
    }
}
