//! Port of `apps/desktop/src/main/shell/terminal-menu-focus.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/main/shell/terminal-menu-focus.ts";
pub const TS_LINES: usize = 18;

pub const TS_FUNCTIONS: &[&str] = &[
    "onTerminalMenuFocus",
    "setTerminalMenuFocus",
    "getTerminalMenuFocus",
];

static FOCUSED: AtomicBool = AtomicBool::new(false);
static NEXT_LISTENER: AtomicU64 = AtomicU64::new(1);

fn listeners_slot() -> &'static Mutex<BTreeMap<u64, Arc<dyn Fn(bool) + Send + Sync>>> {
    static LISTENERS: OnceLock<Mutex<BTreeMap<u64, Arc<dyn Fn(bool) + Send + Sync>>>> =
        OnceLock::new();
    LISTENERS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

pub fn on_terminal_menu_focus(listener: impl Fn(bool) + Send + Sync + 'static) -> u64 {
    let id = NEXT_LISTENER.fetch_add(1, Ordering::SeqCst);
    listeners_slot().lock().unwrap().insert(id, Arc::new(listener));
    id
}

pub fn set_terminal_menu_focus(focused: bool) {
    if focused == FOCUSED.load(Ordering::SeqCst) {
        return;
    }
    FOCUSED.store(focused, Ordering::SeqCst);
    let snapshot: Vec<Arc<dyn Fn(bool) + Send + Sync>> =
        listeners_slot().lock().unwrap().values().cloned().collect();
    for listener in snapshot {
        listener(focused);
    }
}

pub fn get_terminal_menu_focus() -> bool {
    FOCUSED.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn notifies_listeners_only_when_focus_changes() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_cb = seen.clone();
        let listener_id = on_terminal_menu_focus(move |focused| {
            seen_cb.lock().unwrap().push(focused);
        });
        let initial = get_terminal_menu_focus();
        set_terminal_menu_focus(initial);
        assert!(seen.lock().unwrap().is_empty());
        set_terminal_menu_focus(!initial);
        assert_eq!(*seen.lock().unwrap(), vec![!initial]);
        set_terminal_menu_focus(!initial);
        assert_eq!(seen.lock().unwrap().len(), 1);
        set_terminal_menu_focus(initial);
        assert_eq!(*seen.lock().unwrap(), vec![!initial, initial]);
        listeners_slot().lock().unwrap().remove(&listener_id);
    }
}
