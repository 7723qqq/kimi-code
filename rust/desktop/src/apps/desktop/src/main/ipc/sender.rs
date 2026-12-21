//! Port of `apps/desktop/src/main/ipc/sender.ts`.
#![allow(dead_code, unused_imports)]
use crate::prelude::*;
pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/sender.ts";
pub const TS_LINES: usize = 7;
pub const TS_FUNCTIONS: &[&str] = &["isMainRendererSender"];
pub trait MainWindowLike {
    fn is_destroyed(&self) -> bool;
    fn matches_web_contents(&self, sender_id: &str) -> bool;
}
pub fn is_main_renderer_sender(
    sender_id: &str,
    main_window: Option<&dyn MainWindowLike>,
) -> bool {
    match main_window {
        Some(win) => !win.is_destroyed() && win.matches_web_contents(sender_id),
        None => false,
    }
}
#[cfg(test)]
mod tests {
    use super::{is_main_renderer_sender, MainWindowLike};
    struct Win { destroyed: bool }
    impl MainWindowLike for Win {
        fn is_destroyed(&self) -> bool { self.destroyed }
        fn matches_web_contents(&self, id: &str) -> bool { id == "main" }
    }
    #[test]
    fn checks_window_alive_and_identity() {
        let alive = Win { destroyed: false };
        assert!(is_main_renderer_sender("main", Some(&alive)));
        assert!(!is_main_renderer_sender("other", Some(&alive)));
        assert!(!is_main_renderer_sender("main", Some(&Win { destroyed: true })));
        assert!(!is_main_renderer_sender("main", None));
    }
}