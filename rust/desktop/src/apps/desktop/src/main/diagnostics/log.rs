//! Port of `apps/desktop/src/main/diagnostics/log.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/diagnostics/log.ts";
pub const TS_LINES: usize = 379;

pub const TS_FUNCTIONS: &[&str] = &["launchId", "launchChannel", "recentLogLines", "logsDir", "defaultMainLogPath", "addDiagnosticRoot", "diagnosticRoots", "tildify", "uptimeMs", "redactUrlForLog", "rotateLogFiles", "initMainLogging", "writeLog", "onStartupStep", "startupTimeline", "logStartup", "systemVersion", "logLaunchBanner", "isUndiciStreamCloseRace", "setUncaughtErrorNotice", "installCrashGuards"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("StartupStep", "interface"),
    ("UncaughtErrorReport", "interface"),
    ("LogLevel", "type"),
    ("StartupListener", "type"),
    ("UncaughtErrorNotice", "type"),
    ("MAX_ROTATED_LOGS", "const"),
    ("MAIN_LOG_FILE", "const"),
    ("INCIDENTS_DIR", "const"),
    ("CRASH_DUMPS_DIR", "const"),
    ("launchId", "function"),
    ("launchChannel", "function"),
    ("recentLogLines", "function"),
    ("logsDir", "function"),
    ("defaultMainLogPath", "function"),
    ("addDiagnosticRoot", "function"),
    ("diagnosticRoots", "function"),
    ("tildify", "function"),
    ("uptimeMs", "function"),
    ("redactUrlForLog", "function"),
    ("rotateLogFiles", "function"),
    ("initMainLogging", "function"),
    ("writeLog", "function"),
    ("onStartupStep", "function"),
    ("startupTimeline", "function"),
    ("logStartup", "function"),
    ("systemVersion", "function"),
    ("logLaunchBanner", "function"),
    ("isUndiciStreamCloseRace", "function"),
    ("setUncaughtErrorNotice", "function"),
    ("installCrashGuards", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RepeatState {
    pub key: String,
    pub level: LogLevel,
    pub source: String,
    pub firstAt: f64,
    pub count: f64,
    pub timer: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartupStep {
    pub step: String,
    pub atMs: f64,
    pub details: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UncaughtErrorReport {
    pub title: String,
    pub detail: String,
}
pub type LogLevel = String;
pub const LOG_LEVEL_VALUES: &[&str] = &["info", "warn", "error"];
pub type StartupListener = Value;
pub type UncaughtErrorNotice = Value;
pub const MAX_ROTATED_LOGS: i64 = 5;
pub const MAIN_LOG_FILE: &str = "kimi-code-desktop.log";
pub const INCIDENTS_DIR: &str = "desktop-incidents";
pub const CRASH_DUMPS_DIR: &str = "desktop-crashes";


pub fn write_log(level: &str, message: &str, _source: &str) {
    eprintln!("[{level}] {message}");
}

pub fn warn(message: &str) {
    write_log("warn", message, MAIN_LOG_FILE);
}

pub fn error(message: &str, error: Option<&str>) {
    match error {
        Some(error) => write_log("error", &format!("{message}  {error}"), MAIN_LOG_FILE),
        None => write_log("error", message, MAIN_LOG_FILE),
    }
}
