//! Port of `apps/desktop/src/renderer/lib/browserReceipts.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserReceipts.ts";
pub const TS_LINES: usize = 22;

pub const TS_FUNCTIONS: &[&str] = &[
    "getBrowserReceiptBridge",
    "deleteBrowserReceipts",
    "copyBrowserReceipts",
];

pub trait BrowserReceiptBridge {
    fn browser_read_receipt(&self, session_id: &str, receipt_id: &str) -> Option<Value>;
    fn browser_delete_receipts(&self, session_id: &str) -> Result<(), String>;
    fn browser_copy_receipts(&self, source_id: &str, target_id: &str) -> Result<(), String>;
}

pub fn delete_browser_receipts(bridge: Option<&dyn BrowserReceiptBridge>, session_id: &str) -> Result<(), String> {
    let Some(bridge) = bridge else {
        return Ok(());
    };
    match bridge.browser_delete_receipts(session_id) {
        Ok(()) => Ok(()),
        Err(err) => {
            eprintln!("Could not delete browser receipts {err}");
            Ok(())
        }
    }
}

pub fn copy_browser_receipts(
    bridge: Option<&dyn BrowserReceiptBridge>,
    source_id: &str,
    target_id: &str,
) -> Result<(), String> {
    let Some(bridge) = bridge else {
        return Ok(());
    };
    match bridge.browser_copy_receipts(source_id, target_id) {
        Ok(()) => Ok(()),
        Err(err) => {
            eprintln!("Could not copy browser receipts {err}");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{copy_browser_receipts, delete_browser_receipts, BrowserReceiptBridge};
    use std::cell::RefCell;

    #[derive(Default)]
    struct Bridge {
        deleted: RefCell<Vec<String>>,
        copied: RefCell<Vec<(String, String)>>,
        fail: RefCell<bool>,
    }
    impl BrowserReceiptBridge for Bridge {
        fn browser_read_receipt(&self, _s: &str, _r: &str) -> Option<crate::prelude::Value> { None }
        fn browser_delete_receipts(&self, s: &str) -> Result<(), String> {
            if *self.fail.borrow() { Err("boom".into()) } else { self.deleted.borrow_mut().push(s.into()); Ok(()) }
        }
        fn browser_copy_receipts(&self, s: &str, t: &str) -> Result<(), String> {
            if *self.fail.borrow() { Err("boom".into()) } else { self.copied.borrow_mut().push((s.into(), t.into())); Ok(()) }
        }
    }

    #[test]
    fn forwards_and_swallows_errors() {
        let b = Bridge::default();
        delete_browser_receipts(Some(&b), "s1").unwrap();
        copy_browser_receipts(Some(&b), "s1", "s2").unwrap();
        assert_eq!(*b.deleted.borrow(), vec!["s1"]);
        assert_eq!(*b.copied.borrow(), vec![("s1".to_string(), "s2".to_string())]);
        assert_eq!(delete_browser_receipts(None, "x"), Ok(()));
        *b.fail.borrow_mut() = true;
        assert_eq!(delete_browser_receipts(Some(&b), "x"), Ok(()));
    }
}