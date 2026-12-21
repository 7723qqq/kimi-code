//! Port of packages/app-markdown/src/lib/listMarkerWidth.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub fn list_marker_width(start: i64, values: &[Option<i64>], reversed: bool) -> String {
    let mut current = start;
    let mut characters = 1usize;
    for value in values {
        if let Some(v) = value {
            current = *v;
        }
        characters = characters.max(current.to_string().len());
        current += if reversed { -1 } else { 1 };
    }
    format!("{}ch", characters + 2)
}

#[cfg(test)]
mod tests {
    use super::list_marker_width;

    #[core::prelude::v1::test]
    fn sizes_gutter_for_ordered_lists() {
        assert_eq!(list_marker_width(1, &[None, None], false), "3ch");
        assert_eq!(list_marker_width(9, &[None, Some(10), None], false), "4ch");
        assert_eq!(list_marker_width(100, &[None], true), "5ch");
        assert_eq!(list_marker_width(1, &[], false), "3ch");
    }
}