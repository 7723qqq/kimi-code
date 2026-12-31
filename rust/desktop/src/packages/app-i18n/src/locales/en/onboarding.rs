//! Mirror of `packages/app-i18n/src/locales/en/onboarding.ts` (locale data, 21 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/onboarding.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "continue": "Continue",
  "back": "Back",
  "skip": "Skip",
  "welcome": {
    "title": "Welcome to Kimi Code",
    "subtitle": "The AI coding workbench for professional developers",
    "languageLabel": "Language",
    "themeLabel": "Appearance"
  },
  "login": {
    "title": "Configure Model",
    "subtitle": "Choose the model service that powers Kimi Code. You can change it later in Settings",
    "kimiTitle": "Sign in with Kimi",
    "kimiHint": "Ready out of the box with Kimi membership benefits",
    "kimiCnTitle": "Kimi Code",
    "kimiCnHint": "Sign in with your kimi.com account",
    "kimiOverseasTitle": "Kimi Code",
    "kimiOverseasHint": "Sign in with your kimi.ai account",
    "customProviderTitle": "Add a custom provider",
    "customProviderHint": "Bring your own API key for OpenAI-compatible and other services",
    "loggedInTitle": "Logged in with Kimi",
    "loggedInHint": "Your model service is ready to use",
    "finish": "Finish",
    "skip": "Skip for now"
  }
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("continue", "Continue"),
        ("back", "Back"),
        ("skip", "Skip"),
        ("welcome.title", "Welcome to Kimi Code"),
        ("welcome.subtitle", "The AI coding workbench for professional developers"),
        ("welcome.languageLabel", "Language"),
        ("welcome.themeLabel", "Appearance"),
        ("login.title", "Configure Model"),
        ("login.subtitle", "Choose the model service that powers Kimi Code. You can change it later in Settings"),
        ("login.kimiTitle", "Sign in with Kimi"),
        ("login.kimiHint", "Ready out of the box with Kimi membership benefits"),
        ("login.kimiCnTitle", "Kimi Code"),
        ("login.kimiCnHint", "Sign in with your kimi.com account"),
        ("login.kimiOverseasTitle", "Kimi Code"),
        ("login.kimiOverseasHint", "Sign in with your kimi.ai account"),
        ("login.customProviderTitle", "Add a custom provider"),
        ("login.customProviderHint", "Bring your own API key for OpenAI-compatible and other services"),
        ("login.loggedInTitle", "Logged in with Kimi"),
        ("login.loggedInHint", "Your model service is ready to use"),
        ("login.finish", "Finish"),
        ("login.skip", "Skip for now"),
    ]
}
