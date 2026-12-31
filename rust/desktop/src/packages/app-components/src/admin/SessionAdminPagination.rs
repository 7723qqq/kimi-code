//! Port of `packages/app-components/src/admin/SessionAdminPagination.vue` (138 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::admin::page_items::{page_items, PageItem};
use crate::packages::app_components::src::admin::FilterSelect::FilterSelectOption;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/admin/SessionAdminPagination.vue";
pub const TS_LINES: usize = 138;

pub const TS_FUNCTIONS: &[&str] = &["totalPages", "items"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const PAGE_SIZE_OPTIONS: &[usize] = &[10, 20, 50, 100];

pub fn total_pages(total: usize, page_size: usize) -> usize {
    if page_size == 0 {
        return 1;
    }
    ((total + page_size - 1) / page_size).max(1)
}

pub fn items(page: usize, total: usize, page_size: usize) -> Vec<PageItem> {
    page_items(page, total_pages(total, page_size))
}

pub fn session_admin_pagination_el(page: usize, total: usize, page_size: usize, th: Theme) -> Div {
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.));
    for item in items(page, total, page_size) {
        let (label, active) = match item {
            PageItem::Page(n) => (n.to_string(), n == page),
            PageItem::Ellipsis => ("…".to_string(), false),
        };
        row = row.child(
            div()
                .rounded(px(6.))
                .bg(if active { th.accent_soft } else { th.hover })
                .px(px(8.))
                .py(px(3.))
                .text_color(if active { th.accent } else { th.text })
                .child(label),
        );
    }
    row
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionAdminPaginationEvent {
    UpdatePage(usize),
    UpdatePageSize(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionAdminPaginationState {
    pub page: usize,
    pub page_size: usize,
    pub total: usize,
    pub locale: Locale,
    pub events: Vec<SessionAdminPaginationEvent>,
}

impl Default for SessionAdminPaginationState {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 20,
            total: 0,
            locale: Locale::En,
            events: Vec::new(),
        }
    }
}

impl SessionAdminPaginationState {
    pub fn new(page: usize, page_size: usize, total: usize, locale: Locale) -> Self {
        Self {
            page,
            page_size,
            total,
            locale,
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, page: usize, page_size: usize, total: usize) {
        self.page = page;
        self.page_size = page_size;
        self.total = total;
    }

    pub fn total_pages(&self) -> usize {
        total_pages(self.total, self.page_size)
    }

    pub fn items(&self) -> Vec<PageItem> {
        items(self.page, self.total, self.page_size)
    }

    pub fn size_options(&self) -> Vec<FilterSelectOption> {
        PAGE_SIZE_OPTIONS
            .iter()
            .map(|n| FilterSelectOption {
                value: n.to_string(),
                label: t(self.locale, "admin.pageSize").replace("{n}", &n.to_string()),
                dot: None,
            })
            .collect()
    }

    pub fn size_value(&self) -> String {
        self.page_size.to_string()
    }

    pub fn set_size_value(&mut self, value: &str) -> bool {
        let Ok(size) = value.parse::<usize>() else {
            return false;
        };
        if size == 0 {
            return false;
        }
        if size != self.page_size {
            self.page_size = size;
            self.events
                .push(SessionAdminPaginationEvent::UpdatePageSize(size));
        }
        true
    }

    pub fn set_page(&mut self, page: usize) -> bool {
        let clamped = page.clamp(1, self.total_pages());
        if clamped != self.page {
            self.page = clamped;
            self.events
                .push(SessionAdminPaginationEvent::UpdatePage(clamped));
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_total_pages_and_delegates_page_items() {
        assert_eq!(total_pages(0, 20), 1);
        assert_eq!(total_pages(41, 20), 3);
        let list = items(1, 41, 20);
        assert_eq!(list.len(), 3);
    }
}
