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

pub fn native_composer_enter_bindings() -> Vec<gpui_kit::KeyBinding> {
    ["enter", "shift-enter", "ctrl-enter", "cmd-enter", "ctrl-cmd-enter"]
        .into_iter()
        .map(|key| gpui_kit::KeyBinding::new(key, gpui_kit::NoAction, Some("KimiComposer > Input")))
        .collect()
}

#[derive(Default)]
struct NativeComposerBindings(std::collections::HashSet<String>);

impl gpui_kit::Global for NativeComposerBindings {}

fn native_binding_variants(binding: &str) -> Vec<String> {
    let Some(key) = binding.split('+').last() else { return Vec::new(); };
    (0..16).filter_map(|mask| {
        let (control, shift, alt, platform) = (mask & 1 != 0, mask & 2 != 0, mask & 4 != 0, mask & 8 != 0);
        if !super::shortcutSettings::binding_matches(binding, key, control, shift, alt, platform) { return None; }
        let key = match key { "arrowup" => "up", "arrowdown" => "down", "arrowleft" => "left", "arrowright" => "right", _ => key };
        Some(format!("{}{}{}{}{key}", if control { "ctrl-" } else { "" }, if shift { "shift-" } else { "" }, if alt { "alt-" } else { "" }, if platform { "cmd-" } else { "" }))
    }).collect()
}

pub fn native_composer_input_context(
    overrides: &std::collections::HashMap<String, Option<String>>,
    cx: &mut gpui_kit::App,
) -> gpui_kit::KeyContext {
    if !cx.has_global::<NativeComposerBindings>() {
        cx.bind_keys(native_composer_enter_bindings());
        cx.set_global(NativeComposerBindings::default());
    }
    let mut context = gpui_kit::KeyContext::default();
    context.add("KimiComposer");
    let bindings = ["ctrl+s", "mod+s", "ctrl+g", "mod+g"].into_iter()
        .chain(["composer.send", "composer.newline"].into_iter()
            .filter_map(|action| overrides.get(action).and_then(|value| value.as_deref())));
    for binding in bindings {
        let tag = format!("KimiComposerBinding{}", binding.bytes().map(|byte| format!("{byte:02x}")).collect::<String>());
        context.add(tag.clone());
        if cx.global_mut::<NativeComposerBindings>().0.insert(binding.to_string()) {
            let predicate = std::rc::Rc::new(
                gpui_kit::KeyBindingContextPredicate::parse(&format!("{tag} > Input"))
                    .expect("composer binding context"),
            );
            for key in native_binding_variants(binding) {
                match gpui_kit::KeyBinding::load(&key, Box::new(gpui_kit::NoAction), Some(predicate.clone()), false, None, cx) {
                    Ok(binding) => cx.bind_keys([binding]),
                    Err(error) => eprintln!("composer key binding {key}: {error}"),
                }
            }
        }
    }
    context
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComposerSendIntent {
    #[default]
    Current,
    Queue,
    Steer,
}

impl ComposerSendIntent {
    pub fn wants_steer(self, running: bool, running_send_steer: bool) -> bool {
        match self {
            Self::Current => running && running_send_steer,
            Self::Queue => false,
            Self::Steer => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NativeComposerKeyContext {
    pub focused: bool,
    pub composing: bool,
    pub expanded: bool,
    pub running_steer: Option<bool>,
    pub side_chat: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeComposerKeyAction {
    Submit(ComposerSendIntent),
    Newline,
    Steer,
    Optimize,
    Swallow,
}

struct NativeComposerKeymap<'a> {
    event: &'a gpui_kit::KeyDownEvent,
    overrides: &'a std::collections::HashMap<String, Option<String>>,
}

impl ComposerKeymapEnv for NativeComposerKeymap<'_> {
    fn resolved_binding(&self, action: &str) -> Option<String> {
        self.overrides.get(action).cloned().unwrap_or_else(|| match action {
            "composer.send" => Some("enter".into()),
            "composer.newline" => Some("shift+enter".into()),
            _ => None,
        })
    }

    fn match_binding(&self, _event: &str, binding: &str) -> bool {
        let key = &self.event.keystroke;
        super::shortcutSettings::binding_matches(
            binding,
            &key.key,
            key.modifiers.control,
            key.modifiers.shift,
            key.modifiers.alt,
            key.modifiers.platform,
        )
    }
}

pub fn native_composer_key_action(
    event: &gpui_kit::KeyDownEvent,
    context: NativeComposerKeyContext,
    overrides: &std::collections::HashMap<String, Option<String>>,
) -> Option<NativeComposerKeyAction> {
    if !context.focused || context.composing || event.prefer_character_input {
        return None;
    }
    let key = &event.keystroke;
    let modifier = key.modifiers.control || key.modifiers.platform;
    if modifier && !key.modifiers.shift && !key.modifiers.alt {
        let action = if key.key.eq_ignore_ascii_case("s") {
            Some(if context.running_steer.is_some() && !context.side_chat {
                NativeComposerKeyAction::Steer
            } else {
                NativeComposerKeyAction::Swallow
            })
        } else if key.key.eq_ignore_ascii_case("g") {
            Some(if context.side_chat {
                NativeComposerKeyAction::Swallow
            } else {
                NativeComposerKeyAction::Optimize
            })
        } else if key.key.eq_ignore_ascii_case("enter") && !context.side_chat {
            context.running_steer.map(|steer| NativeComposerKeyAction::Submit(
                if steer { ComposerSendIntent::Queue } else { ComposerSendIntent::Steer },
            ))
        } else {
            None
        };
        if let Some(action) = action {
            return Some(if event.is_held { NativeComposerKeyAction::Swallow } else { action });
        }
    }
    let env = NativeComposerKeymap { event, overrides };
    for (name, action) in [
        ("newline", NativeComposerKeyAction::Newline),
        ("send", NativeComposerKeyAction::Submit(ComposerSendIntent::Current)),
        ("swallow", NativeComposerKeyAction::Swallow),
    ] {
        if desktop_composer_keymap_resolver(&env, name, context.expanded)
            .is_some_and(|rule| rule.matches(&env, "", context.expanded))
        {
            return Some(if event.is_held && matches!(action, NativeComposerKeyAction::Submit(_)) {
                NativeComposerKeyAction::Swallow
            } else {
                action
            });
        }
    }
    key.key.eq_ignore_ascii_case("enter").then_some(
        if !modifier && !key.modifiers.alt {
            NativeComposerKeyAction::Newline
        } else {
            NativeComposerKeyAction::Swallow
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn key_event(key: &str, control: bool, platform: bool, shift: bool, alt: bool) -> gpui_kit::KeyDownEvent {
        gpui_kit::KeyDownEvent {
            keystroke: gpui_kit::Keystroke {
                key: key.to_string(),
                modifiers: gpui_kit::Modifiers { control, platform, shift, alt, ..Default::default() },
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        }
    }

    fn composer_context(running_steer: Option<bool>) -> NativeComposerKeyContext {
        NativeComposerKeyContext { focused: true, running_steer, ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn native_composer_keymap_has_one_enter_dispatch_owner() {
        use gpui_kit::{component::input::Enter, KeyBinding, KeyContext, Keymap};
        let mut keymap = Keymap::new(vec![
            KeyBinding::new("enter", Enter { secondary: false, shift: false }, Some("Input")),
            KeyBinding::new("shift-enter", Enter { secondary: false, shift: true }, Some("Input")),
            KeyBinding::new("ctrl-enter", Enter { secondary: true, shift: false }, Some("Input")),
            KeyBinding::new("cmd-enter", Enter { secondary: true, shift: false }, Some("Input")),
        ]);
        keymap.add_bindings(native_composer_enter_bindings());
        let contexts = [KeyContext::parse("KimiComposer").unwrap(), KeyContext::parse("Input").unwrap()];
        for side_chat in [false, true] {
            for (control, platform) in [(false, false), (true, false), (false, true), (true, true)] {
                let event = key_event("enter", control, platform, false, false);
                let (input_actions, pending) = keymap.bindings_for_input(&[event.keystroke.clone()], &contexts);
                assert!(input_actions.is_empty());
                assert!(!pending);
                let context = NativeComposerKeyContext { side_chat, ..composer_context(Some(true)) };
                let actions: Vec<_> = native_composer_key_action(&event, context, &HashMap::new()).into_iter().collect();
                let intent = if !side_chat && (control || platform) { ComposerSendIntent::Queue } else { ComposerSendIntent::Current };
                assert_eq!(actions, vec![NativeComposerKeyAction::Submit(intent)]);
            }
        }
        let event = key_event("enter", false, false, true, false);
        assert!(keymap.bindings_for_input(&[event.keystroke.clone()], &contexts).0.is_empty());
        assert_eq!(native_composer_key_action(&event, composer_context(Some(true)), &HashMap::new()), Some(NativeComposerKeyAction::Newline));
        assert_eq!(keymap.bindings_for_input(&[event.keystroke], &contexts[1..]).0.len(), 1);
    }

    #[core::prelude::v1::test]
    fn native_composer_dispatch_keeps_current_and_alternate_modes_per_submission() {
        for running_steer in [false, true] {
            let context = composer_context(Some(running_steer));
            let plain = native_composer_key_action(&key_event("enter", false, false, false, false), context, &HashMap::new());
            assert_eq!(plain, Some(NativeComposerKeyAction::Submit(ComposerSendIntent::Current)));
            assert_eq!(ComposerSendIntent::Current.wants_steer(true, running_steer), running_steer);
            for (control, platform) in [(true, false), (false, true)] {
                let action = native_composer_key_action(&key_event("enter", control, platform, false, false), context, &HashMap::new());
                let intent = if running_steer { ComposerSendIntent::Queue } else { ComposerSendIntent::Steer };
                assert_eq!(action, Some(NativeComposerKeyAction::Submit(intent)));
                assert_eq!(intent.wants_steer(true, running_steer), !running_steer);
            }
        }
        for running in [false, true] {
            for preference in [false, true] {
                assert!(!ComposerSendIntent::Queue.wants_steer(running, preference));
            }
        }
        assert!(!ComposerSendIntent::Current.wants_steer(false, true));
        assert!(ComposerSendIntent::Steer.wants_steer(false, false));
    }

    #[core::prelude::v1::test]
    fn native_composer_dispatch_preserves_expanded_newline_and_custom_keymaps() {
        let context = NativeComposerKeyContext { expanded: true, ..composer_context(None) };
        for shift in [false, true] {
            assert_eq!(native_composer_key_action(&key_event("enter", false, false, shift, false), context, &HashMap::new()), Some(NativeComposerKeyAction::Newline));
        }
        assert_eq!(native_composer_key_action(&key_event("enter", true, false, false, false), context, &HashMap::new()), Some(NativeComposerKeyAction::Submit(ComposerSendIntent::Current)));
        let overrides = HashMap::from([
            ("composer.send".into(), Some("shift+enter".into())),
            ("composer.newline".into(), Some("ctrl+enter".into())),
        ]);
        assert_eq!(native_composer_key_action(&key_event("enter", false, false, true, false), context, &overrides), Some(NativeComposerKeyAction::Submit(ComposerSendIntent::Current)));
        assert_eq!(native_composer_key_action(&key_event("enter", true, false, false, false), context, &overrides), Some(NativeComposerKeyAction::Newline));
        let overrides = HashMap::from([("composer.send".into(), Some("ctrl+a".into()))]);
        assert_eq!(native_composer_key_action(&key_event("a", true, false, false, false), context, &overrides), Some(NativeComposerKeyAction::Submit(ComposerSendIntent::Current)));
        assert_eq!(native_binding_variants("mod+a"), ["ctrl-a", "cmd-a", "ctrl-cmd-a"]);
        assert_eq!(native_binding_variants("ctrl+shift+enter"), ["ctrl-shift-enter"]);
        let overrides = HashMap::from([("composer.send".into(), None)]);
        assert_eq!(native_composer_key_action(&key_event("enter", false, false, false, false), composer_context(None), &overrides), Some(NativeComposerKeyAction::Newline));
    }

    #[core::prelude::v1::test]
    fn native_composer_dispatch_ignores_repeats_composition_and_unfocused_editors() {
        let mut event = key_event("enter", true, false, false, false);
        for running_steer in [Some(true), Some(false), None] {
            let context = composer_context(running_steer);
            assert_eq!(native_composer_key_action(&event, NativeComposerKeyContext { focused: false, ..context }, &HashMap::new()), None);
            assert_eq!(native_composer_key_action(&event, NativeComposerKeyContext { composing: true, ..context }, &HashMap::new()), None);
            for mut repeat in [event.clone(), key_event("enter", false, false, false, false)] {
                repeat.is_held = true;
                assert_eq!(native_composer_key_action(&repeat, context, &HashMap::new()), Some(NativeComposerKeyAction::Swallow));
            }
        }
        let mut newline = key_event("enter", false, false, true, false);
        newline.is_held = true;
        assert_eq!(native_composer_key_action(&newline, composer_context(Some(true)), &HashMap::new()), Some(NativeComposerKeyAction::Newline));
        event.prefer_character_input = true;
        assert_eq!(native_composer_key_action(&event, composer_context(Some(true)), &HashMap::new()), None);
        for key in ["s", "g"] {
            let mut event = key_event(key, false, true, false, false);
            event.is_held = true;
            assert_eq!(native_composer_key_action(&event, composer_context(Some(true)), &HashMap::new()), Some(NativeComposerKeyAction::Swallow));
            assert_eq!(native_composer_key_action(&event, NativeComposerKeyContext { side_chat: true, ..composer_context(Some(true)) }, &HashMap::new()), Some(NativeComposerKeyAction::Swallow));
        }
        for (control, platform) in [(true, false), (false, true)] {
            assert_eq!(native_composer_key_action(&key_event("s", control, platform, false, false), composer_context(Some(true)), &HashMap::new()), Some(NativeComposerKeyAction::Steer));
            assert_eq!(native_composer_key_action(&key_event("g", control, platform, false, false), composer_context(Some(true)), &HashMap::new()), Some(NativeComposerKeyAction::Optimize));
            for (shift, alt) in [(true, false), (false, true)] {
                assert_eq!(native_composer_key_action(&key_event("enter", control, platform, shift, alt), composer_context(Some(true)), &HashMap::new()), Some(NativeComposerKeyAction::Swallow));
            }
        }
    }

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