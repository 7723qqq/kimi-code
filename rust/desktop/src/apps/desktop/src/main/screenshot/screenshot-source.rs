//! Ported from apps/desktop/src/main/screenshot/screenshot-source.ts (11 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

/// screenshot-source.ts: findSingleDisplaySourceFallback — only when exactly
/// one display and one source exist and the source has the empty display id.
pub fn find_single_display_source_fallback<T>(
    sources: &[T],
    display_count: usize,
    display_id: impl Fn(&T) -> String,
) -> Option<&T> {
    if display_count != 1 || sources.len() != 1 {
        return None;
    }
    let only = &sources[0];
    if display_id(only) != "" {
        return None;
    }
    Some(only)
}

pub fn screenshot_source_self_checks() -> Result<(), String> {
    #[derive(Debug)]
    struct Source {
        display_id: String,
    }
    let sources = vec![Source { display_id: String::new() }];
    let id = |s: &Source| s.display_id.clone();
    if find_single_display_source_fallback(&sources, 1, id).is_none() {
        return Err("single fallback".into());
    }
    if find_single_display_source_fallback(&sources, 2, id).is_some() {
        return Err("display count".into());
    }
    if find_single_display_source_fallback(&[], 1, id).is_some() {
        return Err("empty sources".into());
    }
    let named = vec![Source { display_id: "d1".into() }];
    if find_single_display_source_fallback(&named, 1, id).is_some() {
        return Err("non-empty display id".into());
    }
    Ok(())
}
