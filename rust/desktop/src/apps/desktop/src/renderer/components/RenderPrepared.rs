#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub struct ChatPrepared {
    pub is_mobile: bool,
    pub agent_tabs_el: Option<AnyElement>,
    pub turn_rows: Vec<AnyElement>,
    pub toc_el: AnyElement,
}

pub struct MainPrepared {
    pub vw: f32,
    pub vh: f32,
    pub side_w: f32,
    pub panel_w: f32,
    pub narrow_header: bool,
    pub show_empty_state: bool,
    pub show_loading: bool,
    pub content_main: AnyElement,
    pub is_maximized: bool,
    pub titlebar_menus: Vec<AnyElement>,
    pub session_menu_card: AnyElement,
    pub openin_menu_card: AnyElement,
    pub find_bar: AnyElement,
    pub search_overlay: AnyElement,
    pub help_overlay: AnyElement,
    pub panel_activity_el: Option<AnyElement>,
    pub panel_files_el: Option<AnyElement>,
    pub bottom_terminal_el: Option<AnyElement>,
    pub right_terminal_el: Option<AnyElement>,
    pub panel_browser_el: Option<AnyElement>,
    pub panel_changes_el: Option<AnyElement>,
    pub panel_sidechat_el: Option<AnyElement>,
    pub panel_context_el: Option<AnyElement>,
    pub panel_settings_el: Option<AnyElement>,
    pub panel_file_el: Option<AnyElement>,
    pub panel_turndiff_el: Option<AnyElement>,
    pub panel_compaction_el: Option<AnyElement>,
    pub panel_agent_el: Option<AnyElement>,
    pub media_viewer_el: Option<AnyElement>,
    pub screenshot_overlay_el: Option<AnyElement>,
    pub mobile_topbar_el: Option<AnyElement>,
    pub mobile_switcher_el: Option<AnyElement>,
    pub mobile_settings_el: Option<AnyElement>,
}
