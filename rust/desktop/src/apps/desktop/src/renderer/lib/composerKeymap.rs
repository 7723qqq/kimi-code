//! Port of `apps/desktop/src/renderer/lib/composerKeymap.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/composerKeymap.ts";
pub const TS_LINES: usize = 26;

pub trait ComposerKeymapEnv {
    fn resolved_binding(&self, action: &str) -> Option<String>;
    fn match_binding(&self, event: &str, binding: &str) -> bool;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerKeymapRule {
    Single(String),
    Send,
    ShiftEnter,
}

impl ComposerKeymapRule {
    pub fn matches(&self, env: &impl ComposerKeymapEnv, event: &str, expanded: bool) -> bool {
        match self {
            Self::Single(binding) => env.match_binding(event, binding),
            Self::Send => match env.resolved_binding("composer.send") {
                Some(binding) if binding == "enter" => {
                    env.match_binding(event, "mod+enter")
                        || env.match_binding(event, "ctrl+enter")
                        || (!expanded && env.match_binding(event, "enter"))
                }
                Some(binding) => env.match_binding(event, &binding),
                None => false,
            },
            Self::ShiftEnter => env.match_binding(event, "shift+enter"),
        }
    }
}

pub fn desktop_composer_keymap_resolver(
    env: &impl ComposerKeymapEnv,
    action: &str,
    expanded: bool,
) -> Option<ComposerKeymapRule> {
    if action == "newline" {
        let binding = env.resolved_binding("composer.newline")?;
        return Some(ComposerKeymapRule::Single(binding));
    }
    if action == "send" {
        env.resolved_binding("composer.send")?;
        return Some(ComposerKeymapRule::Send);
    }
    if env.resolved_binding("composer.newline").as_deref() == Some("shift+enter") {
        return None;
    }
    let _ = expanded;
    Some(ComposerKeymapRule::ShiftEnter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Env(HashMap<String, String>);
    impl ComposerKeymapEnv for Env {
        fn resolved_binding(&self, action: &str) -> Option<String> { self.0.get(action).cloned() }
        fn match_binding(&self, event: &str, binding: &str) -> bool { event == binding }
    }

    #[core::prelude::v1::test]
    fn resolves_newline_send_and_fallback_rules() {
        let env = Env(HashMap::from([
            ("composer.newline".into(), "shift+enter".into()),
            ("composer.send".into(), "enter".into()),
        ]));
        let newline = desktop_composer_keymap_resolver(&env, "newline", false).unwrap();
        assert!(newline.matches(&env, "shift+enter", false));
        let send = desktop_composer_keymap_resolver(&env, "send", false).unwrap();
        assert!(send.matches(&env, "mod+enter", false));
        assert!(send.matches(&env, "enter", false));
        assert!(!send.matches(&env, "enter", true));
        assert!(desktop_composer_keymap_resolver(&env, "other", false).is_none());
        let env2 = Env(HashMap::from([("composer.send".into(), "mod+enter".into())]));
        assert!(desktop_composer_keymap_resolver(&env2, "send", true).unwrap().matches(&env2, "mod+enter", true));
        assert!(desktop_composer_keymap_resolver(&env2, "other", false).unwrap().matches(&env2, "shift+enter", false));
    }
}