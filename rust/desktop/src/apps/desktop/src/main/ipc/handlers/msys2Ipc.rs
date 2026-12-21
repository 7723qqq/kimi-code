//! Port of `apps/desktop/src/main/ipc/handlers/msys2Ipc.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::main::system::msys2::{
    get_msys2_status, install_msys2, set_user_shell_path, skip_msys2_prompt, Msys2Deps, Msys2InstallResult, Msys2Status,
};
use serde_json::{json, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/main/ipc/handlers/msys2Ipc.ts";
pub const TS_LINES: usize = 34;
pub const MSYS2_STATUS_CHANNEL: &str = "kimi:msys2:status";
pub const MSYS2_INSTALL_CHANNEL: &str = "kimi:msys2:install";
pub const MSYS2_SKIP_CHANNEL: &str = "kimi:msys2:skip";

pub trait IpcRegistry {
    fn handle(&mut self, channel: &str, handler: Box<dyn Fn(Value) -> Value>);
}

pub trait Msys2DepsFactory {
    fn create(&self) -> Msys2Deps;
}

fn local_skipped_result() -> Value {
    json!({"ok": false, "error": "winget-not-found"})
}

pub fn register_msys2_ipc(registry: &mut impl IpcRegistry, factory: &impl Msys2DepsFactory) {
    let status = factory.create();
    registry.handle(MSYS2_STATUS_CHANNEL, Box::new(move |sender_ok: Value| {
        if !sender_ok.as_bool().unwrap_or(false) {
            return json!({"shouldPrompt": false, "installed": false});
        }
        let status: Msys2Status = get_msys2_status(&status);
        json!({
            "shouldPrompt": status.should_prompt,
            "installed": status.installed,
            "bashPath": status.bash_path,
        })
    }));
    let install = factory.create();
    registry.handle(MSYS2_INSTALL_CHANNEL, Box::new(move |sender_ok: Value| {
        if !sender_ok.as_bool().unwrap_or(false) {
            return local_skipped_result();
        }
        let result: Msys2InstallResult = install_msys2(&install);
        if result.ok {
            if let Some(ref bash_path) = result.bash_path {
                set_user_shell_path(&install, bash_path);
            }
        }
        skip_msys2_prompt(&install);
        json!({"ok": result.ok, "bashPath": result.bash_path, "error": result.error})
    }));
    let skip = factory.create();
    registry.handle(MSYS2_SKIP_CHANNEL, Box::new(move |sender_ok: Value| {
        if !sender_ok.as_bool().unwrap_or(false) {
            return Value::Bool(false);
        }
        skip_msys2_prompt(&skip);
        Value::Bool(true)
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    struct Factory;
    impl Msys2DepsFactory for Factory {
        fn create(&self) -> Msys2Deps {
            Msys2Deps {
                platform: "linux".into(),
                env_shell_path: None,
                marker_path: "/tmp/marker".into(),
                is_file: Box::new(|_| false),
                write_marker: Box::new(|| true),
                run: Box::new(|_, _| Some(0)),
            }
        }
    }
    struct Registry {
        handlers: HashMap<String, Box<dyn Fn(Value) -> Value>>,
    }
    impl IpcRegistry for Registry {
        fn handle(&mut self, channel: &str, handler: Box<dyn Fn(Value) -> Value>) {
            self.handlers.insert(channel.to_string(), handler);
        }
    }

    #[core::prelude::v1::test]
    fn registers_three_handlers_with_sender_guards() {
        let mut reg = Registry { handlers: HashMap::new() };
        register_msys2_ipc(&mut reg, &Factory);
        assert_eq!(reg.handlers.len(), 3);
        let status = (reg.handlers.get(MSYS2_STATUS_CHANNEL).unwrap())(Value::Bool(false));
        assert_eq!(status, json!({"shouldPrompt": false, "installed": false}));
        let install = (reg.handlers.get(MSYS2_INSTALL_CHANNEL).unwrap())(Value::Bool(false));
        assert_eq!(install, json!({"ok": false, "error": "winget-not-found"}));
        let skip = (reg.handlers.get(MSYS2_SKIP_CHANNEL).unwrap())(Value::Bool(false));
        assert_eq!(skip, Value::Bool(false));
        let _shared: Arc<Mutex<()>> = Arc::new(Mutex::new(()));
    }
}