//! Port of `apps/desktop/src/renderer/lib/browserMenuNavigation.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserMenuNavigation.ts";
pub const TS_LINES: usize = 9;

pub const TS_FUNCTIONS: &[&str] = &["nextBrowserMenuIndex", "revealBrowserMenuSelection"];

pub fn next_browser_menu_index(current: i64, count: i64, direction: i64) -> i64 {
    if count == 0 {
        return -1;
    }
    let dir = if direction >= 0 { 1 } else { -1 };
    if current < 0 || current >= count {
        return if dir == 1 { 0 } else { count - 1 };
    }
    (current + dir + count) % count
}

pub fn reveal_browser_menu_selection(menu: Option<&mut dyn FnMut(&str)>) -> bool {
    match menu {
        Some(scroll_into_view) => {
            scroll_into_view("nearest");
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::next_browser_menu_index;

    #[test]
    fn wraps_forward_and_backward() {
        assert_eq!(next_browser_menu_index(2, 3, 1), 0);
        assert_eq!(next_browser_menu_index(0, 3, -1), 2);
        assert_eq!(next_browser_menu_index(-1, 4, 1), 0);
        assert_eq!(next_browser_menu_index(9, 4, -1), 3);
        assert_eq!(next_browser_menu_index(0, 0, 1), -1);
    }
}