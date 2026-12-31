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

pub fn get_browser_receipt_bridge<'a>(
    bridge: Option<&'a dyn BrowserReceiptBridge>,
) -> Option<&'a dyn BrowserReceiptBridge> {
    bridge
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

pub struct DesktopBrowserReceiptBridge {
    pub user_data_dir: String,
}

impl Default for DesktopBrowserReceiptBridge {
    fn default() -> Self {
        Self {
            user_data_dir: crate::apps::desktop::src::main::home::kimi_home()
                .to_string_lossy()
                .to_string(),
        }
    }
}

impl BrowserReceiptBridge for DesktopBrowserReceiptBridge {
    fn browser_read_receipt(&self, session_id: &str, receipt_id: &str) -> Option<Value> {
        let dir = crate::apps::desktop::src::main::browser::browser_receipts::receipt_session_directory(
            &self.user_data_dir,
            session_id,
        )?;
        let meta_path = std::path::PathBuf::from(&dir).join(format!("{receipt_id}.json"));
        let raw = std::fs::read_to_string(meta_path).ok()?;
        serde_json::from_str::<Value>(&raw).ok()
    }

    fn browser_delete_receipts(&self, session_id: &str) -> Result<(), String> {
        let Some(dir) = crate::apps::desktop::src::main::browser::browser_receipts::receipt_session_directory(
            &self.user_data_dir,
            session_id,
        ) else {
            return Ok(());
        };
        let path = std::path::Path::new(&dir);
        if path.exists() {
            std::fs::remove_dir_all(path).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn browser_copy_receipts(&self, source_id: &str, target_id: &str) -> Result<(), String> {
        let (Some(src), Some(dst)) = (
            crate::apps::desktop::src::main::browser::browser_receipts::receipt_session_directory(
                &self.user_data_dir,
                source_id,
            ),
            crate::apps::desktop::src::main::browser::browser_receipts::receipt_session_directory(
                &self.user_data_dir,
                target_id,
            ),
        ) else {
            return Ok(());
        };
        let src_path = std::path::Path::new(&src);
        if !src_path.exists() {
            return Ok(());
        }
        std::fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
        for entry in std::fs::read_dir(src_path).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if crate::apps::desktop::src::main::browser::browser_receipts::is_receipt_file_name(&name_str) {
                std::fs::copy(entry.path(), std::path::Path::new(&dst).join(&name))
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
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