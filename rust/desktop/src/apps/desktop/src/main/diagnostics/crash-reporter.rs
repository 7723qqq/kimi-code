//! Port of `apps/desktop/src/main/diagnostics/crash-reporter.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/main/diagnostics/crash-reporter.ts";
pub const TS_LINES: usize = 22;
pub const CRASH_DUMPS_DIR: &str = "desktop-crashes";
#[path = "native-crash.rs"]
mod native;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashReporterStatus {
    pub started: bool,
    pub dir: Option<String>,
    pub channel: Option<String>,
    pub warning: Option<String>,
}

pub trait CrashReporterHost {
    fn version(&self) -> String;
    fn is_packaged(&self) -> bool;
    fn logs_dir(&self) -> String;
    fn ensure_dir(&self, path: &str) -> Result<(), String>;
    fn set_crash_dumps_dir(&self, path: &str) -> Result<(), String>;
    fn start_local(&self, channel: &str) -> Result<(), String>;
    fn add_diagnostic_root(&self, root: &str);
    fn log_info(&self, message: &str);
    fn log_warn(&self, message: &str);
    fn tildify(&self, path: &str) -> String;
}

#[derive(Clone, Debug)]
pub struct DesktopCrashReporterHost {
    pub version: String,
    pub is_packaged: bool,
    pub crash_dumps_dir: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    pub started_channel: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

impl Default for DesktopCrashReporterHost {
    fn default() -> Self {
        Self {
            version: crate::release::pr_preview_launcher::host_identity().0,
            is_packaged: crate::release::pr_preview_launcher::host_identity().1,
            crash_dumps_dir: std::sync::Arc::new(std::sync::Mutex::new(None)),
            started_channel: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }
}

impl CrashReporterHost for DesktopCrashReporterHost {
    fn version(&self) -> String { self.version.clone() }
    fn is_packaged(&self) -> bool { self.is_packaged }
    fn logs_dir(&self) -> String {
        crate::apps::desktop::src::main::diagnostics::log::logs_dir()
    }
    fn ensure_dir(&self, path: &str) -> Result<(), String> {
        std::fs::create_dir_all(path).map_err(|e| e.to_string())
    }
    fn set_crash_dumps_dir(&self, path: &str) -> Result<(), String> {
        *self.crash_dumps_dir.lock().map_err(|_| "Native crash directory state poisoned")? = Some(path.to_string());
        Ok(())
    }
    fn start_local(&self, channel: &str) -> Result<(), String> {
        let directory = self.crash_dumps_dir.lock().map_err(|_| "Native crash directory state poisoned")?.clone().ok_or("Native crash directory is not configured")?;
        native::start(std::path::Path::new(&directory))?;
        *self.started_channel.lock().map_err(|_| "Native crash reporter state poisoned")? = Some(channel.to_string());
        Ok(())
    }
    fn add_diagnostic_root(&self, root: &str) {
        crate::apps::desktop::src::main::diagnostics::log::add_diagnostic_root(root);
    }
    fn log_info(&self, message: &str) {
        crate::apps::desktop::src::main::diagnostics::log::log_info(message);
    }
    fn log_warn(&self, message: &str) {
        crate::apps::desktop::src::main::diagnostics::log::warn(message);
    }
    fn tildify(&self, path: &str) -> String {
        crate::apps::desktop::src::main::diagnostics::log::tildify(path)
    }
}

pub fn join_path(root: &str, dir: &str, channel: &str) -> String {
    let sep = if root.contains('\\') { '\\' } else { '/' };
    format!("{}{sep}{dir}{sep}{channel}", root.trim_end_matches(['/', '\\']))
}

pub fn release_channel_name(version: &str, is_packaged: bool) -> String {
    crate::release::release_channel::release_channel_name(version, is_packaged).to_string()
}

pub fn start_crash_reporter(host: &impl CrashReporterHost) -> CrashReporterStatus {
    try_start(host).unwrap_or_else(|error| {
        host.log_warn(&format!("[crash] reporter unavailable: {error}"));
        CrashReporterStatus { started: false, dir: None, channel: None, warning: Some(error) }
    })
}

fn try_start(host: &impl CrashReporterHost) -> Result<CrashReporterStatus, String> {
    let root = host.logs_dir();
    let channel = release_channel_name(&host.version(), host.is_packaged());
    let dir = join_path(&root, CRASH_DUMPS_DIR, &channel);
    host.ensure_dir(&dir)?;
    host.set_crash_dumps_dir(&dir)?;
    host.start_local(&channel)?;
    host.add_diagnostic_root(&root);
    host.log_info(&format!("[crash] reporter started (local only) dir={}", host.tildify(&dir)));
    Ok(CrashReporterStatus { started: true, dir: Some(dir), channel: Some(channel), warning: None })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Host {
        fail: bool,
        logs: RefCell<Vec<String>>,
    }
    impl CrashReporterHost for Host {
        fn version(&self) -> String { "1.2.3".into() }
        fn is_packaged(&self) -> bool { true }
        fn logs_dir(&self) -> String { "/home/u/logs".into() }
        fn ensure_dir(&self, _: &str) -> Result<(), String> { if self.fail { Err("denied".into()) } else { Ok(()) } }
        fn set_crash_dumps_dir(&self, _: &str) -> Result<(), String> { Ok(()) }
        fn start_local(&self, _: &str) -> Result<(), String> { Ok(()) }
        fn add_diagnostic_root(&self, _: &str) {}
        fn log_info(&self, m: &str) { self.logs.borrow_mut().push(format!("I:{m}")); }
        fn log_warn(&self, m: &str) { self.logs.borrow_mut().push(format!("W:{m}")); }
        fn tildify(&self, p: &str) -> String { p.replacen("/home/u", "~", 1) }
    }

    #[core::prelude::v1::test]
    fn starts_and_logs_errors() {
        assert_eq!(join_path("/a", "desktop-crashes", "stable"), "/a/desktop-crashes/stable");
        assert_eq!(release_channel_name("1.0.0", true), "stable");
        assert_eq!(release_channel_name("1.0.0-canary.2", false), "dev");
        assert_eq!(release_channel_name("1.0.0-preview.2", true), "preview");
        assert_eq!(release_channel_name("1.0.0-beta.2", true), "stable");
        let host = Host { fail: false, logs: RefCell::new(Vec::new()) };
        let status = start_crash_reporter(&host);
        assert!(status.started);
        assert_eq!(status.dir.as_deref(), Some("/home/u/logs/desktop-crashes/stable"));
        assert!(host.logs.borrow()[0].starts_with("I:[crash] reporter started (local only) dir=~/logs"));
        let failing = Host { fail: true, logs: RefCell::new(Vec::new()) };
        let status = start_crash_reporter(&failing);
        assert!(!status.started);
        assert_eq!(failing.logs.borrow()[0], "W:[crash] reporter unavailable: denied");
    }
}