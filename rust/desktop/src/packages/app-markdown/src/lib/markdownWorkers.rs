//! Port of `apps/desktop/src/markdown/src/lib/markdownWorkers.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::atomic::{AtomicBool, Ordering};

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/markdownWorkers.ts";
pub const TS_LINES: usize = 29;

static INITIALIZED: AtomicBool = AtomicBool::new(false);

pub fn ensure_markdown_workers(
    worker_available: bool,
    set_katex: &impl Fn(),
    set_mermaid: &impl Fn(),
) -> bool {
    if INITIALIZED.load(Ordering::SeqCst) {
        return false;
    }
    if !worker_available {
        return false;
    }
    INITIALIZED.store(true, Ordering::SeqCst);
    set_katex();
    set_mermaid();
    true
}

pub fn dispose_markdown_workers(clear_katex: &impl Fn(), clear_mermaid: &impl Fn()) {
    if !INITIALIZED.swap(false, Ordering::SeqCst) {
        return;
    }
    clear_katex();
    clear_mermaid();
}

pub fn markdown_workers_initialized() -> bool {
    INITIALIZED.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[core::prelude::v1::test]
    fn initializes_once_and_disposes() {
        let k = Cell::new(0);
        let m = Cell::new(0);
        assert!(!ensure_markdown_workers(false, &|| k.set(k.get() + 1), &|| m.set(m.get() + 1)));
        assert_eq!(k.get(), 0);
        assert!(ensure_markdown_workers(true, &|| k.set(k.get() + 1), &|| m.set(m.get() + 1)));
        assert_eq!(k.get(), 1);
        assert!(!ensure_markdown_workers(true, &|| k.set(k.get() + 1), &|| m.set(m.get() + 1)));
        dispose_markdown_workers(&|| k.set(k.get() + 10), &|| m.set(m.get() + 10));
        assert_eq!(k.get(), 11);
        assert_eq!(m.get(), 11);
        assert!(!markdown_workers_initialized());
    }
}