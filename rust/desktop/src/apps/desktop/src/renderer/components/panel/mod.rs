#[path = "PanelTabs.rs"]
pub mod panel_tabs;
#[path = "panelAdapters.rs"]
pub mod panel_adapters;

pub use panel_adapters::*;
pub mod panelComponents;
pub mod PanelLauncher;
pub mod PanelTabBar;
pub mod tabCloseFocus;
