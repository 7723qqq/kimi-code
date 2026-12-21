//! Port of packages/app-components/src/admin/pageItems.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageItem {
    Page(usize),
    Ellipsis,
}

pub fn page_items(cur: usize, total: usize) -> Vec<PageItem> {
    use PageItem::{Ellipsis, Page};
    if total <= 7 {
        return (1..=total).map(Page).collect();
    }
    if cur <= 4 {
        return vec![Page(1), Page(2), Page(3), Page(4), Page(5), Ellipsis, Page(total)];
    }
    if cur >= total - 3 {
        return vec![
            Page(1),
            Ellipsis,
            Page(total - 4),
            Page(total - 3),
            Page(total - 2),
            Page(total - 1),
            Page(total),
        ];
    }
    vec![Page(1), Ellipsis, Page(cur - 1), Page(cur), Page(cur + 1), Ellipsis, Page(total)]
}

#[cfg(test)]
mod tests {
    use super::PageItem::{Ellipsis, Page};
    use super::page_items;

    #[core::prelude::v1::test]
    fn computes_pagination_windows() {
        assert_eq!(page_items(2, 5), vec![Page(1), Page(2), Page(3), Page(4), Page(5)]);
        assert_eq!(page_items(2, 10), vec![Page(1), Page(2), Page(3), Page(4), Page(5), Ellipsis, Page(10)]);
        assert_eq!(page_items(5, 10), vec![Page(1), Ellipsis, Page(4), Page(5), Page(6), Ellipsis, Page(10)]);
        assert_eq!(
            page_items(9, 10),
            vec![Page(1), Ellipsis, Page(6), Page(7), Page(8), Page(9), Page(10)]
        );
    }
}