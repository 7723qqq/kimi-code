//! Port of packages/app-client/src/lib/helloWorldCommand.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelloWorldRunSubcommand {
    Status,
    Stage(String),
    Waive(String),
}

pub fn hello_world_run_subcommand(input: &str) -> Option<HelloWorldRunSubcommand> {
    let command = input.to_ascii_lowercase();
    if command == "status" {
        return Some(HelloWorldRunSubcommand::Status);
    }
    if command == "next" {
        return Some(HelloWorldRunSubcommand::Stage("next".to_string()));
    }
    if let Some(rest) = strip_keyword_prefix(input, &["stage", "phase"]) {
        return Some(HelloWorldRunSubcommand::Stage(rest.trim().to_string()));
    }
    if let Some(rest) = strip_keyword_prefix(input, &["waive", "skip"]) {
        return Some(HelloWorldRunSubcommand::Waive(rest.trim().to_string()));
    }
    None
}

fn strip_keyword_prefix<'a>(input: &'a str, keywords: &[&str]) -> Option<&'a str> {
    let lower = input.to_ascii_lowercase();
    for keyword in keywords {
        if lower == *keyword {
            return Some("");
        }
        if lower.starts_with(keyword) {
            let rest = &input[keyword.len()..];
            if rest.starts_with(char::is_whitespace) {
                return Some(rest);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn recognizes_web_and_tui_spellings() {
        assert_eq!(hello_world_run_subcommand("STATUS"), Some(HelloWorldRunSubcommand::Status));
        assert_eq!(hello_world_run_subcommand("next"), Some(HelloWorldRunSubcommand::Stage("next".to_string())));
        assert_eq!(
            hello_world_run_subcommand("phase 2"),
            Some(HelloWorldRunSubcommand::Stage("2".to_string()))
        );
        assert_eq!(
            hello_world_run_subcommand("skip the intro"),
            Some(HelloWorldRunSubcommand::Waive("the intro".to_string()))
        );
        assert_eq!(hello_world_run_subcommand("waive"), Some(HelloWorldRunSubcommand::Waive(String::new())));
        assert_eq!(hello_world_run_subcommand("start a task"), None);
    }
}