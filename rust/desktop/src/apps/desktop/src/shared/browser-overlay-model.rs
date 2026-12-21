//! Browser overlay menu model (shared/browser-overlay-model.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::prelude::*;

#[derive(Clone, Default)]
pub struct BrowserOverlayMenuData {
    pub menu_id: String,
    pub anchor: (f32, f32, f32, f32),
    pub placement: String,
    pub offset: f32,
    pub width: f32,
    pub max_height: Option<f32>,
    pub auto_width: bool,
    pub preserve_focus: bool,
    pub initial_focus_first: bool,
    pub items: Vec<BrowserOverlayEntryData>,
    pub footer_start: Option<usize>,
    pub query: String,
}



pub fn browser_overlay_cfg_menu(m: BrowserOverlayMenuData) -> BrowserOverlayConfigData {
    BrowserOverlayConfigData::Menu {
        menu_id: m.menu_id,
        anchor: m.anchor,
        placement: m.placement,
        offset: m.offset,
        width: m.width,
        max_height: m.max_height,
        auto_width: m.auto_width,
        preserve_focus: m.preserve_focus,
        initial_focus_first: m.initial_focus_first,
        items: m.items,
        footer_start: m.footer_start,
        query: m.query,
    }
}

pub fn browser_overlay_menu_of(cfg: &BrowserOverlayConfigData) -> Option<BrowserOverlayMenuData> {
    match cfg {
        BrowserOverlayConfigData::Menu {
            menu_id,
            anchor,
            placement,
            offset,
            width,
            max_height,
            auto_width,
            preserve_focus,
            initial_focus_first,
            items,
            footer_start,
            query,
        } => Some(BrowserOverlayMenuData {
            menu_id: menu_id.clone(),
            anchor: *anchor,
            placement: placement.clone(),
            offset: *offset,
            width: *width,
            max_height: *max_height,
            auto_width: *auto_width,
            preserve_focus: *preserve_focus,
            initial_focus_first: *initial_focus_first,
            items: items.clone(),
            footer_start: *footer_start,
            query: query.clone(),
        }),
        _ => None,
    }
}

pub fn browser_next_dialog_id() -> String {
    format!(
        "dialog-{}",
        BROWSER_DIALOG_SEQ.fetch_add(1, Ordering::Relaxed) + 1
    )
}

pub fn browser_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

