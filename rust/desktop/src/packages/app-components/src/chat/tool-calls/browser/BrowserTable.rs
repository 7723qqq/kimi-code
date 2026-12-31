//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserTable.vue` (92 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserTable.vue";
pub const TS_LINES: usize = 92;

pub const TS_FUNCTIONS: &[&str] = &["isBlank", "shownColumns"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("BrowserTableCell", "type")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserTableCell {
    Empty,
    Text(String),
    Code(String),
    States(Vec<String>),
    Other(String),
}

pub fn blank(cell: Option<&BrowserTableCell>) -> bool {
    is_blank(cell)
}

pub fn state_label(state: &str) -> &str {
    state
}

pub fn is_blank(cell: Option<&BrowserTableCell>) -> bool {
    match cell {
        None | Some(BrowserTableCell::Empty) => true,
        Some(BrowserTableCell::States(items)) => items.is_empty(),
        Some(BrowserTableCell::Text(t)) | Some(BrowserTableCell::Code(t)) => t.is_empty(),
        Some(BrowserTableCell::Other(_)) => false,
    }
}

pub fn shown_columns<'a>(
    columns: &'a [String],
    rows: &[Vec<BrowserTableCell>],
) -> Vec<(&'a str, usize)> {
    columns
        .iter()
        .enumerate()
        .filter(|(idx, _)| rows.is_empty() || rows.iter().any(|r| !is_blank(r.get(*idx))))
        .map(|(idx, name)| (name.as_str(), idx))
        .collect()
}

pub fn browser_table_el(columns: &[String], rows: &[Vec<BrowserTableCell>], th: Theme) -> Div {
    let shown = shown_columns(columns, rows);
    if shown.is_empty() {
        return div();
    }
    let mut header = div()
        .flex()
        .flex_row()
        .gap(px(8.))
        .border_b(px(1.))
        .border_color(th.line)
        .pb(px(4.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(th.faint);
    for (name, _) in &shown {
        header = header.child(div().flex_1().min_w_0().truncate().child((*name).to_string()));
    }
    let mut table = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .p(px(8.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(header);
    for row in rows {
        let mut r = div().flex().flex_row().gap(px(8.)).text_size(px(11.)).text_color(th.text);
        for (_, idx) in &shown {
            let text = match row.get(*idx) {
                Some(BrowserTableCell::Text(s))
                | Some(BrowserTableCell::Code(s))
                | Some(BrowserTableCell::Other(s)) => s.clone(),
                Some(BrowserTableCell::States(items)) => items.join(", "),
                Some(BrowserTableCell::Empty) | None => String::new(),
            };
            r = r.child(div().flex_1().min_w_0().truncate().child(text));
        }
        table = table.child(r);
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn hides_columns_where_every_row_is_blank() {
        let cols = vec!["ref".into(), "empty".into(), "states".into()];
        let rows = vec![vec![
            BrowserTableCell::Code("e1".into()),
            BrowserTableCell::Text(String::new()),
            BrowserTableCell::States(vec![]),
        ]];
        let shown = shown_columns(&cols, &rows);
        assert_eq!(shown, vec![("ref", 0)]);
    }
}
