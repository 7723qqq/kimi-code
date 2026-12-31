//! Port of packages/app-core/src/lib/log.ts.

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

pub fn log_detail(rest: &[Value]) -> Option<Value> {
    match rest.len() {
        0 => None,
        1 => Some(rest[0].clone()),
        _ => Some(Value::Array(rest.to_vec())),
    }
}

pub trait LogSink {
    fn console(&mut self, level: LogLevel, message: &str, rest: &[Value]);
    fn bridge(
        &mut self,
        level: LogLevel,
        message: &str,
        detail: Option<&Value>,
    ) -> Result<(), ()>;
}

#[derive(Default)]
pub struct DesktopLogSink;

impl LogSink for DesktopLogSink {
    fn console(&mut self, level: LogLevel, message: &str, _rest: &[Value]) {
        match level {
            LogLevel::Warn | LogLevel::Error => {
                crate::apps::desktop::src::main::diagnostics::log::warn(message);
            }
            LogLevel::Info => {
                crate::apps::desktop::src::main::diagnostics::log::log_info(message);
            }
        }
    }
    fn bridge(
        &mut self,
        level: LogLevel,
        message: &str,
        _detail: Option<&Value>,
    ) -> Result<(), ()> {
        match level {
            LogLevel::Warn | LogLevel::Error => {
                crate::apps::desktop::src::main::diagnostics::log::warn(message);
            }
            LogLevel::Info => {
                crate::apps::desktop::src::main::diagnostics::log::log_info(message);
            }
        }
        Ok(())
    }
}

fn forward(
    sink: &mut dyn LogSink,
    level: LogLevel,
    message: &str,
    rest: &[Value],
) {
    let detail = log_detail(rest);
    let _ = sink.bridge(level, message, detail.as_ref());
}

pub fn log_info(sink: &mut dyn LogSink, message: &str, rest: &[Value]) {
    sink.console(LogLevel::Info, message, rest);
    forward(sink, LogLevel::Info, message, rest);
}

pub fn log_warn(sink: &mut dyn LogSink, message: &str, rest: &[Value]) {
    sink.console(LogLevel::Warn, message, rest);
    forward(sink, LogLevel::Warn, message, rest);
}

pub fn log_error(sink: &mut dyn LogSink, message: &str, rest: &[Value]) {
    sink.console(LogLevel::Error, message, rest);
    forward(sink, LogLevel::Error, message, rest);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[derive(Default)]
    struct Recorder {
        console: Vec<(LogLevel, String, Vec<Value>)>,
        bridge: Vec<(LogLevel, String, Option<Value>)>,
        fail_bridge: bool,
    }

    impl LogSink for Recorder {
        fn console(&mut self, level: LogLevel, message: &str, rest: &[Value]) {
            self.console.push((level, message.to_string(), rest.to_vec()));
        }
        fn bridge(
            &mut self,
            level: LogLevel,
            message: &str,
            detail: Option<&Value>,
        ) -> Result<(), ()> {
            if self.fail_bridge {
                return Err(());
            }
            self.bridge.push((level, message.to_string(), detail.cloned()));
            Ok(())
        }
    }

    #[core::prelude::v1::test]
    fn derives_detail_from_rest_arguments() {
        assert_eq!(log_detail(&[]), None);
        assert_eq!(log_detail(&[json!(1)]), Some(json!(1)));
        assert_eq!(log_detail(&[json!(1), json!("a")]), Some(json!([1, "a"])));
    }

    #[core::prelude::v1::test]
    fn forwards_console_and_bridge_with_levels() {
        let mut sink = Recorder::default();
        log_info(&mut sink, "hello", &[]);
        log_warn(&mut sink, "careful", &[json!("detail")]);
        log_error(&mut sink, "boom", &[json!(1), json!(2)]);
        assert_eq!(sink.console.len(), 3);
        assert_eq!(sink.bridge.len(), 3);
        assert_eq!(sink.bridge[0], (LogLevel::Info, "hello".to_string(), None));
        assert_eq!(
            sink.bridge[1],
            (LogLevel::Warn, "careful".to_string(), Some(json!("detail")))
        );
        assert_eq!(
            sink.bridge[2],
            (LogLevel::Error, "boom".to_string(), Some(json!([1, 2])))
        );
        let mut failing = Recorder { fail_bridge: true, ..Default::default() };
        log_info(&mut failing, "still logs", &[]);
        assert_eq!(failing.console.len(), 1);
        assert_eq!(LogLevel::Error.as_str(), "error");
    }
}