//! Port of packages/app-core/src/lib/stripSurroundingQuotes.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub fn strip_surrounding_quotes(input: &str) -> String {
    let trimmed = input.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() < 2 {
        return trimmed.to_string();
    }
    let first = chars[0];
    if (first == '"' || first == '\'') && *chars.last().unwrap_or(&'\0') == first {
        let inner: String = chars[1..chars.len() - 1].iter().collect();
        return inner.trim().to_string();
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::strip_surrounding_quotes;

    #[core::prelude::v1::test]
    fn strips_matching_quotes_only() {
        assert_eq!(strip_surrounding_quotes("  \"hello\"  "), "hello");
        assert_eq!(strip_surrounding_quotes("'a b'"), "a b");
        assert_eq!(strip_surrounding_quotes("\"mismatch'"), "\"mismatch'");
        assert_eq!(strip_surrounding_quotes(" x "), "x");
        assert_eq!(strip_surrounding_quotes("\""), "\"");
    }
}