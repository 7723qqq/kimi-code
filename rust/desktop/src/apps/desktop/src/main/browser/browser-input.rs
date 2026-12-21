//! Port of `apps/desktop/src/main/browser/browser-input.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

use serde_json::{json, Map, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-input.ts";
pub const TS_LINES: usize = 169;

pub const TS_FUNCTIONS: &[&str] = &["runBrowserInput", "dispatchBrowserKeys"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserInputGuard", "type"),
    ("BrowserInputSend", "type"),
    ("runBrowserInput", "function"),
    ("dispatchBrowserKeys", "function"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserInputError {
    pub message: String,
    pub code: &'static str,
}

impl BrowserInputError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), code: "INVALID_REQUEST" }
    }

    pub fn with_code(message: impl Into<String>, code: &'static str) -> Self {
        Self { message: message.into(), code }
    }
}

impl fmt::Display for BrowserInputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for BrowserInputError {}

pub type BrowserInputParams = Map<String, Value>;
pub type BrowserInputSend<'a> =
    dyn FnMut(&str, Option<&BrowserInputParams>) -> Result<Value, BrowserInputError> + 'a;
pub type BrowserInputGuard<'a> =
    dyn FnMut(&str, Option<&BrowserInputParams>) -> Result<(), BrowserInputError> + 'a;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyDescription {
    pub key: String,
    pub code: String,
    pub windows_virtual_key_code: i64,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct BrowserAbortSignal {
    aborted: Cell<bool>,
}

impl BrowserAbortSignal {
    pub fn new() -> Self {
        Self { aborted: Cell::new(false) }
    }
    pub fn abort(&self) {
        self.aborted.set(true);
    }
    pub fn is_aborted(&self) -> bool {
        self.aborted.get()
    }
}

/// Surface of a `WebContents` plus the browser-control helpers that
/// `runBrowserInput` touches in the main process.
pub trait BrowserInputContents {
    type Scope: Clone;

    fn browser_input_scope(&mut self) -> Self::Scope;
    fn assert_browser_input_allowed(&mut self, scope: &Self::Scope) -> Result<(), BrowserInputError>;
    fn is_browser_input_scope_current(&mut self, scope: &Self::Scope) -> bool;
    fn show_browser_input_feedback(
        &mut self,
        method: &str,
        params: Option<&BrowserInputParams>,
        active: bool,
    ) -> Result<(), BrowserInputError>;
    fn begin_browser_debugger(&mut self) -> Result<(), BrowserInputError>;
    fn end_browser_debugger(&mut self);
    fn set_browser_input_active(&mut self, active: bool) -> Result<(), BrowserInputError>;
    fn debugger_send_command(
        &mut self,
        method: &str,
        params: Option<&BrowserInputParams>,
    ) -> Result<Value, BrowserInputError>;
}

pub struct BrowserInputSession<'a, H: BrowserInputContents> {
    host: &'a mut H,
    scope: H::Scope,
    signal: Option<Rc<BrowserAbortSignal>>,
    validate: Option<&'a mut (dyn FnMut() -> Result<(), BrowserInputError> + 'a)>,
    before_send: Option<
        &'a mut (dyn FnMut(&str, Option<&BrowserInputParams>) -> Result<(), BrowserInputError> + 'a),
    >,
}

impl<'a, H: BrowserInputContents> BrowserInputSession<'a, H> {
    pub fn check_abort(&mut self) -> Result<(), BrowserInputError> {
        self.host.assert_browser_input_allowed(&self.scope)?;
        if self.signal.as_ref().map(|signal| signal.is_aborted()).unwrap_or(false) {
            return Err(BrowserInputError::with_code(
                "Browser operation was aborted.",
                "OPERATION_ABORTED",
            ));
        }
        Ok(())
    }

    pub fn check(&mut self) -> Result<(), BrowserInputError> {
        self.check_abort()?;
        if let Some(validate) = self.validate.as_deref_mut() {
            validate()?;
        }
        self.check_abort()
    }

    fn is_releasing(method: &str, params: Option<&BrowserInputParams>) -> bool {
        let event_type = params
            .and_then(|params| params.get("type"))
            .and_then(|value| value.as_str());
        (method == "Input.dispatchKeyEvent" && event_type == Some("keyUp"))
            || (method == "Input.dispatchMouseEvent" && event_type == Some("mouseReleased"))
    }

    pub fn send(
        &mut self,
        method: &str,
        params: Option<&BrowserInputParams>,
    ) -> Result<Value, BrowserInputError> {
        if !Self::is_releasing(method, params) {
            self.check_abort()?;
            self.host.show_browser_input_feedback(method, params, true)?;
            self.check()?;
            if let Some(before_send) = self.before_send.as_deref_mut() {
                before_send(method, params)?;
            }
            self.check_abort()?;
        }
        let result = self.host.debugger_send_command(method, params);
        if self.host.is_browser_input_scope_current(&self.scope) {
            self.host.show_browser_input_feedback(method, params, false)?;
        }
        result
    }
}

pub fn run_browser_input<'a, H: BrowserInputContents, T>(
    host: &'a mut H,
    signal: Option<Rc<BrowserAbortSignal>>,
    validate: Option<&'a mut (dyn FnMut() -> Result<(), BrowserInputError> + 'a)>,
    before_send: Option<
        &'a mut (dyn FnMut(&str, Option<&BrowserInputParams>) -> Result<(), BrowserInputError> + 'a),
    >,
    work: impl FnOnce(&mut BrowserInputSession<'a, H>) -> Result<T, BrowserInputError>,
) -> Result<T, BrowserInputError> {
    let scope = host.browser_input_scope();
    let mut session = BrowserInputSession { host, scope, signal, validate, before_send };
    session.check()?;
    session.host.begin_browser_debugger()?;
    let result = (|| -> Result<T, BrowserInputError> {
        let activation = (|| -> Result<T, BrowserInputError> {
            session.host.set_browser_input_active(true)?;
            session.check()?;
            work(&mut session)
        })();
        let deactivation = session.host.set_browser_input_active(false);
        match deactivation {
            Err(error) => Err(error),
            Ok(()) => activation,
        }
    })();
    session.host.end_browser_debugger();
    result
}

const NAMED_KEYS: &[(&str, &str, i64, &str)] = &[
    ("Enter", "Enter", 13, "\r"),
    ("Tab", "Tab", 9, ""),
    ("Backspace", "Backspace", 8, ""),
    ("Escape", "Escape", 27, ""),
    ("Delete", "Delete", 46, ""),
    ("Insert", "Insert", 45, ""),
    ("Home", "Home", 36, ""),
    ("End", "End", 35, ""),
    ("PageUp", "PageUp", 33, ""),
    ("PageDown", "PageDown", 34, ""),
    ("ArrowLeft", "ArrowLeft", 37, ""),
    ("ArrowUp", "ArrowUp", 38, ""),
    ("ArrowRight", "ArrowRight", 39, ""),
    ("ArrowDown", "ArrowDown", 40, ""),
    (" ", "Space", 32, " "),
];

fn alias(key: &str) -> Option<&'static str> {
    match key {
        "Esc" => Some("Escape"),
        "Space" => Some(" "),
        "Spacebar" => Some(" "),
        "Return" => Some("Enter"),
        "Left" => Some("ArrowLeft"),
        "Up" => Some("ArrowUp"),
        "Right" => Some("ArrowRight"),
        "Down" => Some("ArrowDown"),
        _ => None,
    }
}

const PUNCTUATION: &[(&str, &str, &str, i64)] = &[
    (";", ":", "Semicolon", 186),
    ("=", "+", "Equal", 187),
    (",", "<", "Comma", 188),
    ("-", "_", "Minus", 189),
    (".", ">", "Period", 190),
    ("/", "?", "Slash", 191),
    ("`", "~", "Backquote", 192),
    ("[", "{", "BracketLeft", 219),
    ("\\", "|", "Backslash", 220),
    ("]", "}", "BracketRight", 221),
    ("'", "\"", "Quote", 222),
];

const SHIFTED_DIGITS: &str = ")!@#$%^&*(";

pub fn key_description(raw: &str, shift: bool) -> Result<KeyDescription, BrowserInputError> {
    let mut key = alias(raw).unwrap_or(raw).to_string();
    let mut code = String::new();
    let mut key_code: i64 = 0;
    let mut text = String::new();

    if let Some((_, named_code, named_key_code, named_text)) =
        NAMED_KEYS.iter().find(|(name, _, _, _)| *name == key)
    {
        code = named_code.to_string();
        key_code = *named_key_code;
        text = named_text.to_string();
    } else if key.chars().count() == 1 && key.chars().next().unwrap().is_ascii_alphabetic() {
        let upper = key.to_ascii_uppercase();
        code = format!("Key{}", upper);
        key_code = upper.chars().next().unwrap() as i64;
        if shift {
            key = upper;
        }
        text = key.clone();
    } else if key.chars().count() == 1 && key.chars().next().unwrap().is_ascii_digit() {
        let digit = key.chars().next().unwrap();
        code = format!("Digit{}", digit);
        key_code = digit as i64;
        if shift {
            let index = digit.to_digit(10).unwrap() as usize;
            key = SHIFTED_DIGITS.chars().nth(index).unwrap().to_string();
        }
        text = key.clone();
    } else if is_function_key(&key) {
        let number: i64 = key[1..].parse().unwrap();
        code = key.clone();
        key_code = 111 + number;
    } else {
        let symbol = PUNCTUATION
            .iter()
            .find(|(plain, shifted, _, _)| key == *plain || key == *shifted);
        let digit = if key.chars().count() == 1 {
            SHIFTED_DIGITS.find(&key).map(|byte_index| SHIFTED_DIGITS[..byte_index].chars().count() as i64)
        } else {
            None
        };
        if let Some((_, shifted, symbol_code, symbol_key_code)) = symbol {
            code = symbol_code.to_string();
            key_code = *symbol_key_code;
            if shift {
                key = shifted.to_string();
            }
        } else if let Some(digit_index) = digit {
            code = format!("Digit{}", digit_index);
            key_code = 48 + digit_index;
        } else if key.chars().count() != 1 {
            return Err(BrowserInputError::new(format!("Unsupported browser key: {}", raw)));
        }
        text = key.clone();
    }

    Ok(KeyDescription { key, code, windows_virtual_key_code: key_code, text })
}

fn is_function_key(key: &str) -> bool {
    let Some(rest) = key.strip_prefix('F') else {
        return false;
    };
    if rest.is_empty() || rest.len() > 2 || rest.starts_with('0') {
        return false;
    }
    if !rest.chars().all(|character| character.is_ascii_digit()) {
        return false;
    }
    match rest.parse::<u32>() {
        Ok(number) => (1..=24).contains(&number) && number.to_string() == rest,
        Err(_) => false,
    }
}

fn modifier_bit(key: &str, is_darwin: bool) -> Option<i64> {
    match key {
        "Alt" => Some(1),
        "Control" => Some(2),
        "Meta" => Some(4),
        "Shift" => Some(8),
        "ControlOrMeta" => Some(if is_darwin { 4 } else { 2 }),
        _ => None,
    }
}

fn mac_editing_command(key: &str) -> Option<&'static str> {
    match key {
        "a" => Some("selectAll"),
        "c" => Some("copy"),
        "x" => Some("cut"),
        "v" => Some("paste"),
        "z" => Some("undo"),
        _ => None,
    }
}

fn key_params(description: &KeyDescription) -> Map<String, Value> {
    let mut params = Map::new();
    params.insert("key".into(), Value::String(description.key.clone()));
    params.insert("code".into(), Value::String(description.code.clone()));
    params.insert("windowsVirtualKeyCode".into(), json!(description.windows_virtual_key_code));
    params
}

pub fn dispatch_browser_keys_with_platform(
    send: &mut dyn FnMut(&str, Option<&BrowserInputParams>) -> Result<Value, BrowserInputError>,
    keys: &[&str],
    is_darwin: bool,
) -> Result<(), BrowserInputError> {
    let mut modifiers: i64 = 0;
    let mut ordinary: Vec<String> = Vec::new();
    for key in keys {
        if let Some(bit) = modifier_bit(key, is_darwin) {
            modifiers |= bit;
        } else {
            ordinary.push((*key).to_string());
        }
    }
    if ordinary.is_empty() {
        return Err(BrowserInputError::new("A non-modifier key is required."));
    }
    let mut descriptions = Vec::new();
    for key in &ordinary {
        descriptions.push(key_description(key, (modifiers & 8) != 0)?);
    }

    let mut pressed: Vec<Map<String, Value>> = Vec::new();
    let mut failure: Option<BrowserInputError> = None;
    for description in &descriptions {
        let params_key = key_params(description);
        let printable = if (modifiers & 7) == 0 { description.text.as_str() } else { "" };
        let edited = description.key.to_lowercase();
        let editing = if !is_darwin {
            None
        } else if modifiers == 4 {
            mac_editing_command(&edited)
        } else if modifiers == 12 && edited == "z" {
            Some("redo")
        } else {
            None
        };
        pressed.push(params_key.clone());
        let mut params = params_key;
        params.insert("modifiers".into(), json!(modifiers));
        params.insert(
            "type".into(),
            Value::String(if !printable.is_empty() { "keyDown" } else { "rawKeyDown" }.into()),
        );
        if !printable.is_empty() {
            params.insert("text".into(), Value::String(printable.to_string()));
            params.insert("unmodifiedText".into(), Value::String(description.text.clone()));
        }
        if let Some(editing) = editing {
            params.insert("commands".into(), json!([editing]));
        }
        if let Err(error) = send("Input.dispatchKeyEvent", Some(&params)) {
            failure = Some(error);
            break;
        }
    }
    for key in pressed.iter().rev() {
        let mut params = key.clone();
        params.insert("modifiers".into(), json!(modifiers));
        params.insert("type".into(), Value::String("keyUp".into()));
        if let Err(error) = send("Input.dispatchKeyEvent", Some(&params)) {
            if failure.is_none() {
                failure = Some(error);
            }
        }
    }
    match failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

pub fn dispatch_browser_keys(
    send: &mut dyn FnMut(&str, Option<&BrowserInputParams>) -> Result<Value, BrowserInputError>,
    keys: &[&str],
) -> Result<(), BrowserInputError> {
    dispatch_browser_keys_with_platform(send, keys, cfg!(target_os = "macos"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn key_description_matches_named_aliases_letters_digits_fkeys_and_punctuation() {
        let enter = key_description("Return", false).unwrap();
        assert_eq!(enter.code, "Enter");
        assert_eq!(enter.windows_virtual_key_code, 13);
        assert_eq!(enter.key, "Enter");
        assert_eq!(enter.text, "\r");

        let space = key_description("Spacebar", false).unwrap();
        assert_eq!(space.key, " ");
        assert_eq!(space.code, "Space");
        assert_eq!(space.text, " ");

        let a = key_description("a", true).unwrap();
        assert_eq!(a.key, "A");
        assert_eq!(a.code, "KeyA");
        assert_eq!(a.windows_virtual_key_code, 65);
        assert_eq!(a.text, "A");

        let seven = key_description("7", true).unwrap();
        assert_eq!(seven.key, "&");
        assert_eq!(seven.code, "Digit7");
        assert_eq!(seven.windows_virtual_key_code, 55);
        let bang = key_description("!", false).unwrap();
        assert_eq!(bang.key, "!");
        assert_eq!(bang.code, "Digit1");
        assert_eq!(bang.windows_virtual_key_code, 49);

        let f24 = key_description("F24", false).unwrap();
        assert_eq!(f24.code, "F24");
        assert_eq!(f24.windows_virtual_key_code, 135);
        assert!(key_description("F25", false).is_err());
        assert!(key_description("F01", false).is_err());

        let semi = key_description(":", false).unwrap();
        assert_eq!(semi.code, "Semicolon");
        assert_eq!(semi.windows_virtual_key_code, 186);
        assert_eq!(semi.text, ":");
        let semi_shifted = key_description(";", true).unwrap();
        assert_eq!(semi_shifted.key, ":");
        let quote = key_description("'", false).unwrap();
        assert_eq!(quote.code, "Quote");
        assert_eq!(quote.windows_virtual_key_code, 222);

        assert!(key_description("Bogus", false).is_err());
        let emoji = key_description("😀", false).unwrap();
        assert_eq!(emoji.key, "😀");
        assert_eq!(emoji.code, "");
    }

    #[core::prelude::v1::test]
    fn dispatch_keys_sends_down_and_reverse_keyup_with_modifiers_and_redo() {
        let mut seen: Vec<Value> = Vec::new();
        let result = dispatch_browser_keys_with_platform(
            &mut |method, params| {
                assert_eq!(method, "Input.dispatchKeyEvent");
                seen.push(Value::Object(params.unwrap().clone()));
                Ok(json!(null))
            },
            &["ControlOrMeta", "Shift", "z"],
            true,
        );
        assert!(result.is_ok());
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0]["type"], "rawKeyDown");
        assert_eq!(seen[0]["modifiers"], 12);
        assert_eq!(seen[0]["commands"], json!(["redo"]));
        assert_eq!(seen[1]["type"], "keyUp");
        assert_eq!(seen[1]["key"], "Z");
        assert_eq!(seen[1]["modifiers"], 12);

        seen.clear();
        let result = dispatch_browser_keys_with_platform(
            &mut |_method, params| {
                seen.push(Value::Object(params.unwrap().clone()));
                Ok(json!(null))
            },
            &["Shift", "a", "b"],
            true,
        );
        assert!(result.is_ok());
        assert_eq!(seen.len(), 4);
        assert_eq!(seen[0]["key"], "A");
        assert_eq!(seen[0]["type"], "keyDown");
        assert_eq!(seen[0]["text"], "A");
        assert_eq!(seen[1]["key"], "B");
        assert_eq!(seen[2]["key"], "B");
        assert_eq!(seen[2]["type"], "keyUp");
        assert_eq!(seen[3]["key"], "A");
        assert_eq!(seen[3]["type"], "keyUp");
        assert!(seen[3].get("text").is_none());

        seen.clear();
        let result = dispatch_browser_keys_with_platform(
            &mut |_method, params| {
                seen.push(Value::Object(params.unwrap().clone()));
                Ok(json!(null))
            },
            &["a"],
            false,
        );
        assert!(result.is_ok());
        assert_eq!(seen[0]["type"], "keyDown");
        assert_eq!(seen[0]["text"], "a");
        assert_eq!(seen[0]["unmodifiedText"], "a");
        assert_eq!(seen[1]["type"], "keyUp");
        assert!(seen[1].get("text").is_none());

        let error = dispatch_browser_keys_with_platform(&mut |_, _| Ok(json!(null)), &["Shift"], false);
        assert_eq!(error.unwrap_err().message, "A non-modifier key is required.");
    }

    struct MockContents {
        scope: u64,
        active: bool,
        events: Vec<String>,
        fail_on: Option<&'static str>,
        sent: Vec<String>,
    }

    impl BrowserInputContents for MockContents {
        type Scope = u64;
        fn browser_input_scope(&mut self) -> u64 {
            self.scope
        }
        fn assert_browser_input_allowed(&mut self, _scope: &u64) -> Result<(), BrowserInputError> {
            Ok(())
        }
        fn is_browser_input_scope_current(&mut self, scope: &u64) -> bool {
            *scope == self.scope
        }
        fn show_browser_input_feedback(
            &mut self,
            method: &str,
            _params: Option<&BrowserInputParams>,
            active: bool,
        ) -> Result<(), BrowserInputError> {
            self.events.push(format!("feedback:{}:{}", method, active));
            Ok(())
        }
        fn begin_browser_debugger(&mut self) -> Result<(), BrowserInputError> {
            self.events.push("debugger:begin".into());
            Ok(())
        }
        fn end_browser_debugger(&mut self) {
            self.events.push("debugger:end".into());
        }
        fn set_browser_input_active(&mut self, active: bool) -> Result<(), BrowserInputError> {
            self.active = active;
            self.events.push(format!("active:{}", active));
            Ok(())
        }
        fn debugger_send_command(
            &mut self,
            method: &str,
            _params: Option<&BrowserInputParams>,
        ) -> Result<Value, BrowserInputError> {
            if self.fail_on == Some(method) {
                return Err(BrowserInputError::new("send failed"));
            }
            self.sent.push(method.to_string());
            Ok(json!(null))
        }
    }

    #[core::prelude::v1::test]
    fn run_wraps_work_with_debugger_activation_validation_and_feedback() {
        let mut host = MockContents {
            scope: 7,
            active: false,
            events: Vec::new(),
            fail_on: None,
            sent: Vec::new(),
        };
        let signal = Rc::new(BrowserAbortSignal::new());
        let mut validated = 0;
        let mut guarded = 0;
        let active_during = std::rc::Rc::new(Cell::new(false));
        let active_flag = active_during.clone();
        let result = run_browser_input(
            &mut host,
            Some(signal.clone()),
            Some(&mut || {
                validated += 1;
                Ok(())
            }),
            Some(&mut |_, _| {
                guarded += 1;
                Ok(())
            }),
            |session| {
                active_flag.set(session.host.active);
                let mut params = Map::new();
                params.insert("type".into(), json!("keyDown"));
                session.send("Input.dispatchKeyEvent", Some(&params))?;
                let mut release = Map::new();
                release.insert("type".into(), json!("keyUp"));
                session.send("Input.dispatchKeyEvent", Some(&release))?;
                Ok(())
            },
        );
        assert!(result.is_ok());
        assert_eq!(validated, 3);
        assert_eq!(guarded, 1);
        assert!(active_during.get());
        assert!(!host.active);
        assert_eq!(host.sent.len(), 2);
        assert_eq!(host.events.first().unwrap(), "debugger:begin");
        assert_eq!(host.events.last().unwrap(), "debugger:end");
        assert!(host.events.contains(&"active:true".to_string()));
        assert!(host.events.contains(&"active:false".to_string()));
        assert_eq!(
            host.events.iter().filter(|event| event.starts_with("feedback:")).count(),
            3
        );

        let aborted = Rc::new(BrowserAbortSignal::new());
        aborted.abort();
        let error = run_browser_input(&mut host, Some(aborted), None, None, |_| Ok(()));
        assert_eq!(error.unwrap_err().code, "OPERATION_ABORTED");
    }
}