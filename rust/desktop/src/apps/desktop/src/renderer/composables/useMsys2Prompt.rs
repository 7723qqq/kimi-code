//! Port of `apps/desktop/src/renderer/composables/useMsys2Prompt.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useMsys2Prompt.ts";
pub const TS_LINES: usize = 67;

pub trait Msys2PromptBridge {
    fn get_msys2_status(&mut self) -> Option<Result<Value, String>>;
    fn install_msys2(&mut self) -> Option<Result<Value, String>>;
    fn skip_msys2_prompt(&mut self) -> Option<Result<bool, String>>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Msys2PromptState {
    pub open: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub installed: bool,
}

pub struct Msys2Prompt {
    pub state: Msys2PromptState,
    mounted: bool,
}

impl Msys2Prompt {
    pub fn new() -> Self { Self { state: Msys2PromptState::default(), mounted: false } }

    pub fn on_mounted(&mut self, bridge: Option<&mut dyn Msys2PromptBridge>) {
        self.mounted = true;
        let Some(bridge) = bridge else { return; };
        if let Some(Ok(status)) = bridge.get_msys2_status() {
            if status.get("shouldPrompt").and_then(Value::as_bool).unwrap_or(false) {
                self.state.open = true;
            }
        }
    }

    pub fn install(&mut self, bridge: Option<&mut dyn Msys2PromptBridge>) {
        let Some(bridge) = bridge else { return; };
        let Some(result) = bridge.install_msys2() else { return; };
        self.state.busy = true;
        self.state.error = None;
        let outcome = result;
        match outcome {
            Ok(value) => {
                if value.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                    self.state.installed = true;
                    self.state.open = false;
                } else {
                    self.state.error = Some(
                        value.get("error").and_then(Value::as_str).unwrap_or("winget-failed").to_string(),
                    );
                }
            }
            Err(_) => self.state.error = Some("winget-failed".to_string()),
        }
        self.state.busy = false;
    }

    pub fn skip(&mut self, bridge: Option<&mut dyn Msys2PromptBridge>) {
        self.state.busy = true;
        if let Some(result) = bridge.and_then(|b| b.skip_msys2_prompt()) {
            match result {
                Ok(_) => self.state.open = false,
                Err(_) => {
                    self.state.busy = false;
                    return;
                }
            }
        } else {
            self.state.open = false;
        }
        self.state.busy = false;
    }

    pub fn close(&mut self) { self.state.open = false; }
}

impl Default for Msys2Prompt {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Bridge { status: Option<Result<Value, String>>, install: Option<Result<Value, String>>, skip: Option<Result<bool, String>> }
    impl Msys2PromptBridge for Bridge {
        fn get_msys2_status(&mut self) -> Option<Result<Value, String>> { self.status.take() }
        fn install_msys2(&mut self) -> Option<Result<Value, String>> { self.install.take() }
        fn skip_msys2_prompt(&mut self) -> Option<Result<bool, String>> { self.skip.take() }
    }

    #[core::prelude::v1::test]
    fn opens_on_status_installs_and_skips() {
        let mut prompt = Msys2Prompt::new();
        let mut bridge = Bridge { status: Some(Ok(json!({"shouldPrompt": true}))), install: Some(Ok(json!({"ok": false, "error": "denied"}))), skip: None };
        prompt.on_mounted(Some(&mut bridge));
        assert!(prompt.state.open);
        prompt.install(Some(&mut bridge));
        assert_eq!(prompt.state.error.as_deref(), Some("denied"));
        assert!(!prompt.state.busy);
        let mut bridge2 = Bridge { status: None, install: Some(Ok(json!({"ok": true}))), skip: Some(Err("x".into())) };
        prompt.install(Some(&mut bridge2));
        assert!(prompt.state.installed);
        assert!(!prompt.state.open);
        assert!(!prompt.state.busy);
        let mut bridge3 = Bridge { status: None, install: None, skip: Some(Ok(true)) };
        prompt.state.open = true;
        prompt.skip(Some(&mut bridge3));
        assert!(!prompt.state.open);
        assert!(!prompt.state.busy);
        let mut bridge4 = Bridge { status: None, install: None, skip: Some(Err("no".into())) };
        prompt.state.open = true;
        prompt.skip(Some(&mut bridge4));
        assert!(prompt.state.open);
        assert!(!prompt.state.busy);
        prompt.close();
        assert!(!prompt.state.open);
    }
}