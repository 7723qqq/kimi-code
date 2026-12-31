//! Port of `packages/app-markdown/src/lib/tableSelection.ts` (459 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/tableSelection.ts";
pub const TS_LINES: usize = 459;

pub const TS_FUNCTIONS: &[&str] = &["serializeTableSelection", "selectEntireTable", "clearTableSelection", "tableSelectionText", "tableSelectionContextText", "ensureTableSelection", "pruneTableSelections", "destroyTableSelections"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("TableSelectionLabels", "interface"),
    ("TableCopyFormat", "type"),
    ("SelectionKind", "type"),
    ("TABLE_CELL_SELECTED_CLASS", "const"),
    ("serializeTableSelection", "function"),
    ("selectEntireTable", "function"),
    ("clearTableSelection", "function"),
    ("tableSelectionText", "function"),
    ("tableSelectionContextText", "function"),
    ("ensureTableSelection", "function"),
    ("pruneTableSelections", "function"),
    ("destroyTableSelections", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableSelectionLabels {
    pub selectColumn: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Point {
    pub row: f64,
    pub column: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PointerSelection {
    pub kind: Value,
    pub anchor: Point,
    pub x: f64,
    pub y: f64,
    pub moved: bool,
    pub textSelection: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableSelectionState {
    pub wrapper: Value,
    pub home: Value,
    pub labels: TableSelectionLabels,
    pub selected: Value,
    pub anchor: Point,
    pub active: Point,
    pub pointer: Value,
    pub cleanups: Value,
}
pub type TableCopyFormat = String;
pub const TABLE_COPY_FORMAT_VALUES: &[&str] = &["tsv", "markdown", "csv", "json"];
pub type SelectionKind = String;
pub const SELECTION_KIND_VALUES: &[&str] = &["all", "cell", "column"];
pub const TABLE_CELL_SELECTED_CLASS: &str = "md-table-cell-selected";

/// Pure table-copy serialization pieces (the DOM matrix extraction stays in
/// the webview layer).
pub mod table_selection_logic {
    pub const TABLE_COPY_FORMAT_VALUES: &[&str] = &["tsv", "csv", "markdown", "json"];

    /// `uniqueJsonKeys`: empty headers become `Column N`; duplicates get ` (2)`,
    /// ` (3)`, ... suffixes.
    pub fn unique_json_keys(headers: &[String]) -> Vec<String> {
        let mut used: Vec<String> = Vec::new();
        headers
            .iter()
            .enumerate()
            .map(|(index, header)| {
                let base = if header.is_empty() { format!("Column {}", index + 1) } else { header.clone() };
                let mut key = base.clone();
                let mut suffix = 2;
                while used.contains(&key) {
                    key = format!("{base} ({suffix})");
                    suffix += 1;
                }
                used.push(key.clone());
                key
            })
            .collect()
    }

    /// `csvCell`: quote cells containing a comma, quote or line break.
    pub fn csv_cell(value: &str) -> String {
        if value.contains(['"', ',', '\r', '\n']) {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value.to_string()
        }
    }

    /// `markdownCell`: escape HTML-significant characters, backslashes, pipes,
    /// emphasis markers, and turn newlines into `<br>`.
    pub fn markdown_cell(value: &str) -> String {
        let mut out = String::with_capacity(value.len());
        let mut chars = value.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '\\' => out.push_str("\\\\"),
                '|' => out.push_str("\\|"),
                '*' => out.push_str("\\*"),
                '_' => out.push_str("\\_"),
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    out.push_str("<br>");
                }
                '\n' => out.push_str("<br>"),
                other => out.push(other),
            }
        }
        out
    }

    /// The `tsv` / `csv` body joined per row.
    pub fn serialize_matrix(rows: &[Vec<String>], format: &str) -> String {
        match format {
            "csv" => rows.iter().map(|row| row.iter().map(|cell| csv_cell(cell)).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\n"),
            _ => rows.iter().map(|row| row.join("\t")).collect::<Vec<_>>().join("\n"),
        }
    }

    /// `markdown` serialization: the header is the first matrix row when a
    /// header cell was selected, else the original headers; the body follows a
    /// `---` separator row.
    pub fn serialize_markdown(matrix: &[Vec<String>], header_selected: bool, original_headers: &[String]) -> String {
        let (header, body): (Vec<String>, &[Vec<String>]) = if header_selected {
            (matrix.first().cloned().unwrap_or_default(), matrix.get(1..).unwrap_or(&[]))
        } else {
            (original_headers.to_vec(), matrix)
        };
        let mut lines = vec![
            format!("| {} |", header.iter().map(|cell| markdown_cell(cell)).collect::<Vec<_>>().join(" | ")),
            format!("| {} |", header.iter().map(|_| "---").collect::<Vec<_>>().join(" | ")),
        ];
        for row in body {
            lines.push(format!("| {} |", row.iter().map(|cell| markdown_cell(cell)).collect::<Vec<_>>().join(" | ")));
        }
        lines.join("\n")
    }

    /// Empty selection copies nothing.
    pub fn serialize_selection(selected_count: usize, format: &str, matrix: &[Vec<String>], header_selected: bool, original_headers: &[String]) -> String {
        if selected_count == 0 {
            return String::new();
        }
        match format {
            "markdown" => serialize_markdown(matrix, header_selected, original_headers),
            other => serialize_matrix(matrix, other),
        }
    }

    pub fn point_key(row: usize, column: usize) -> String {
        format!("{row}:{column}")
    }

    pub fn parse_point(key: &str) -> Option<(usize, usize)> {
        let (r, c) = key.split_once(':')?;
        Some((r.parse().ok()?, c.parse().ok()?))
    }

    pub fn dimensions(cells: &[Vec<String>]) -> (usize, usize) {
        let rows = cells.len();
        let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
        (rows, columns)
    }

    pub fn selected_columns(selected: &std::collections::BTreeSet<String>) -> Vec<usize> {
        let mut cols: Vec<usize> = selected
            .iter()
            .filter_map(|k| parse_point(k).map(|(_, c)| c))
            .collect();
        cols.sort_unstable();
        cols.dedup();
        cols
    }

    pub fn selected_matrix(
        cells: &[Vec<String>],
        selected: &std::collections::BTreeSet<String>,
    ) -> Vec<Vec<String>> {
        let cols = selected_columns(selected);
        let mut rows: Vec<usize> = selected
            .iter()
            .filter_map(|k| parse_point(k).map(|(r, _)| r))
            .collect();
        rows.sort_unstable();
        rows.dedup();
        rows.into_iter()
            .map(|r| {
                cols.iter()
                    .map(|&c| {
                        if selected.contains(&point_key(r, c)) {
                            cells.get(r).and_then(|row| row.get(c)).cloned().unwrap_or_default()
                        } else {
                            String::new()
                        }
                    })
                    .collect()
            })
            .collect()
    }

    pub fn selection_html(
        cells: &[Vec<String>],
        selected: &std::collections::BTreeSet<String>,
    ) -> String {
        let matrix = selected_matrix(cells, selected);
        let includes_header = selected.iter().any(|k| parse_point(k).map(|(r, _)| r) == Some(0));
        let mut body = String::new();
        for (row_index, row) in matrix.iter().enumerate() {
            body.push_str("<tr>");
            let tag = if includes_header && row_index == 0 { "th" } else { "td" };
            for value in row {
                let escaped = value
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
                    .replace("\r\n", "<br>")
                    .replace('\n', "<br>");
                body.push_str(&format!("<{tag}>{escaped}</{tag}>"));
            }
            body.push_str("</tr>");
        }
        format!("<table><tbody>{body}</tbody></table>")
    }

    pub fn full_selection(
        rows: usize,
        columns: usize,
        kind: &str,
        start: (usize, usize),
        end: (usize, usize),
    ) -> std::collections::BTreeSet<String> {
        let mut selected = std::collections::BTreeSet::new();
        match kind {
            "all" => {
                for r in 0..rows {
                    for c in 0..columns {
                        selected.insert(point_key(r, c));
                    }
                }
            }
            "column" => {
                let from = start.1.min(end.1);
                let to = start.1.max(end.1).min(columns.saturating_sub(1));
                for r in 0..rows {
                    for c in from..=to {
                        selected.insert(point_key(r, c));
                    }
                }
            }
            _ => {
                let r_from = start.0.min(end.0);
                let r_to = start.0.max(end.0).min(rows.saturating_sub(1));
                let c_from = start.1.min(end.1);
                let c_to = start.1.max(end.1).min(columns.saturating_sub(1));
                for r in r_from..=r_to {
                    for c in c_from..=c_to {
                        selected.insert(point_key(r, c));
                    }
                }
            }
        }
        selected
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct TableSelectionState {
        pub selected: std::collections::BTreeSet<String>,
        pub anchor: Option<(usize, usize)>,
        pub active: Option<(usize, usize)>,
        pub has_selection: bool,
    }

    impl TableSelectionState {
        pub fn sync_visual_state(&mut self) {
            self.has_selection = !self.selected.is_empty();
        }

        pub fn set_selection(
            &mut self,
            next: std::collections::BTreeSet<String>,
            anchor: (usize, usize),
            active: (usize, usize),
        ) {
            self.selected = next;
            self.anchor = Some(anchor);
            self.active = Some(active);
            self.sync_visual_state();
        }

        pub fn select_entire_table(&mut self, rows: usize, columns: usize) -> bool {
            if rows == 0 || columns == 0 {
                return false;
            }
            let next = full_selection(rows, columns, "all", (0, 0), (0, 0));
            self.set_selection(next, (0, 0), (0, 0));
            true
        }

        pub fn clear_table_selection(&mut self) -> bool {
            if self.selected.is_empty() {
                return false;
            }
            self.selected.clear();
            self.anchor = None;
            self.active = None;
            self.sync_visual_state();
            true
        }

        pub fn clear_selection(&mut self) {
            self.selected.clear();
            self.anchor = None;
            self.active = None;
            self.sync_visual_state();
        }

        pub fn apply_pointer_selection(
            &mut self,
            kind: &str,
            anchor: (usize, usize),
            end: (usize, usize),
            rows: usize,
            columns: usize,
        ) {
            if rows == 0 || columns == 0 {
                return;
            }
            let clamped = (
                end.0.min(rows - 1),
                end.1.min(columns - 1),
            );
            let next = full_selection(rows, columns, kind, anchor, clamped);
            self.set_selection(next, anchor, clamped);
        }

        pub fn on_pointer_down(
            &mut self,
            pointer: &mut Option<ActivePointerSelection>,
            button: i32,
            interactive_target: bool,
            point: Option<(usize, usize)>,
            shift_key: bool,
            client_x: f64,
            client_y: f64,
        ) -> bool {
            if button != 0 || interactive_target {
                return false;
            }
            let Some(pt) = point else { return false };
            let kind = if pt.0 == 0 { "column" } else { "cell" };
            if !shift_key && !self.selected.is_empty() {
                self.clear_selection();
            }
            let anchor = if shift_key { self.anchor.unwrap_or(pt) } else { pt };
            self.anchor = Some(anchor);
            *pointer = Some(ActivePointerSelection {
                kind,
                anchor,
                x: client_x,
                y: client_y,
                moved: false,
                text_selection: false,
            });
            shift_key
        }

        pub fn on_pointer_move(
            &mut self,
            pointer: &mut Option<ActivePointerSelection>,
            point: Option<(usize, usize)>,
            client_x: f64,
            client_y: f64,
            rows: usize,
            columns: usize,
        ) -> bool {
            let Some(ptr) = pointer.as_mut() else { return false };
            let dist = ((client_x - ptr.x).powi(2) + (client_y - ptr.y).powi(2)).sqrt();
            if !ptr.moved && dist < 5.0 {
                return false;
            }
            let Some(pt) = point else { return false };
            if !ptr.moved && pt == ptr.anchor {
                ptr.text_selection = true;
                return false;
            }
            ptr.moved = true;
            let (kind, anchor) = (ptr.kind, ptr.anchor);
            self.apply_pointer_selection(kind, anchor, pt, rows, columns);
            true
        }

        pub fn on_pointer_up(
            &mut self,
            pointer: &mut Option<ActivePointerSelection>,
            point: Option<(usize, usize)>,
            shift_key: bool,
            rows: usize,
            columns: usize,
        ) -> bool {
            let Some(ptr) = pointer.take() else { return false };
            if ptr.text_selection && !ptr.moved {
                return false;
            }
            if !ptr.moved && ptr.kind == "cell" && !shift_key {
                return false;
            }
            let end = point.unwrap_or_else(|| {
                if ptr.moved {
                    self.active.unwrap_or(ptr.anchor)
                } else {
                    ptr.anchor
                }
            });
            self.apply_pointer_selection(ptr.kind, ptr.anchor, end, rows, columns);
            true
        }

        pub fn on_key_down(
            &mut self,
            key: &str,
            meta_or_ctrl: bool,
            shift_key: bool,
            has_text_selection: bool,
            rows: usize,
            columns: usize,
        ) -> bool {
            if key == "Escape" {
                self.clear_selection();
                return true;
            }
            if meta_or_ctrl && key.eq_ignore_ascii_case("a") {
                return self.select_entire_table(rows, columns);
            }
            let delta = match key {
                "ArrowUp" => (-1isize, 0isize),
                "ArrowDown" => (1, 0),
                "ArrowLeft" => (0, -1),
                "ArrowRight" => (0, 1),
                _ => return false,
            };
            if self.selected.is_empty() && has_text_selection {
                return false;
            }
            if rows == 0 || columns == 0 {
                return false;
            }
            let active = if self.selected.is_empty() {
                (0, 0)
            } else {
                let cur = self.active.unwrap_or((0, 0));
                let r = (cur.0 as isize + delta.0).clamp(0, rows as isize - 1) as usize;
                let c = (cur.1 as isize + delta.1).clamp(0, columns as isize - 1) as usize;
                (r, c)
            };
            let anchor = if shift_key && !self.selected.is_empty() {
                self.anchor.unwrap_or(active)
            } else {
                active
            };
            let next = full_selection(rows, columns, "cell", anchor, active);
            self.set_selection(next, anchor, active);
            true
        }

        pub fn on_copy(&self, cells: &[Vec<String>]) -> Option<(String, String)> {
            if self.selected.is_empty() {
                return None;
            }
            let tsv = serialize_table_selection(cells, &self.selected, "tsv");
            let html = selection_html(cells, &self.selected);
            Some((tsv, html))
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct ActivePointerSelection {
        pub kind: &'static str,
        pub anchor: (usize, usize),
        pub x: f64,
        pub y: f64,
        pub moved: bool,
        pub text_selection: bool,
    }

    pub fn table_for<'a>(cells: &'a [Vec<String>]) -> Option<&'a [Vec<String>]> {
        if cells.is_empty() { None } else { Some(cells) }
    }

    pub fn rows_for<'a>(cells: &'a [Vec<String>]) -> &'a [Vec<String>] {
        cells
    }

    pub fn cells_for(cells: &[Vec<String>]) -> Vec<Vec<String>> {
        cells.to_vec()
    }

    pub fn text_for(raw: &str) -> String {
        raw.replace("\r\n", "\n")
            .split('\n')
            .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string()
    }

    pub fn original_headers(cells: &[Vec<String>], columns: &[usize]) -> Vec<String> {
        columns
            .iter()
            .map(|&col| {
                cells
                    .first()
                    .and_then(|row| row.get(col))
                    .map(|text| text_for(text))
                    .unwrap_or_else(|| format!("Column {}", col + 1))
            })
            .collect()
    }

    pub fn serialize_table_selection(
        cells: &[Vec<String>],
        selected: &std::collections::BTreeSet<String>,
        format: &str,
    ) -> String {
        if selected.is_empty() {
            return String::new();
        }
        let matrix = selected_matrix(cells, selected);
        let columns = selected_columns(selected);
        let header_selected = selected.iter().any(|k| parse_point(k).map(|(r, _)| r) == Some(0));
        if format == "json" {
            let headers = unique_json_keys(&original_headers(cells, &columns));
            let mut rows: Vec<usize> = selected
                .iter()
                .filter_map(|k| parse_point(k).map(|(r, _)| r))
                .filter(|&r| r > 0)
                .collect();
            rows.sort_unstable();
            rows.dedup();
            let objects: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|r| {
                    let mut map = serde_json::Map::new();
                    for (idx, &col) in columns.iter().enumerate() {
                        let key = headers
                            .get(idx)
                            .cloned()
                            .unwrap_or_else(|| format!("Column {}", col + 1));
                        let value = if selected.contains(&point_key(r, col)) {
                            cells
                                .get(r)
                                .and_then(|row| row.get(col))
                                .map(|s| text_for(s))
                                .unwrap_or_default()
                        } else {
                            String::new()
                        };
                        map.insert(key, serde_json::Value::String(value));
                    }
                    serde_json::Value::Object(map)
                })
                .collect();
            return serde_json::to_string_pretty(&objects).unwrap_or_else(|_| "[]".to_string());
        }
        let orig = original_headers(cells, &columns);
        serialize_selection(selected.len(), format, &matrix, header_selected, &orig)
    }

    pub fn table_selection_text(
        state: &TableSelectionState,
        cells: &[Vec<String>],
        format: &str,
    ) -> Option<String> {
        if state.selected.is_empty() || cells.is_empty() {
            return None;
        }
        Some(serialize_table_selection(cells, &state.selected, format))
    }

    pub fn table_selection_context_text(
        state: Option<&TableSelectionState>,
        cells: Option<&[Vec<String>]>,
    ) -> Option<String> {
        table_selection_text(state?, cells?, "tsv")
    }

    pub fn sync_structure(cells: &[Vec<String>], select_column_label: &str) -> Vec<Vec<(usize, usize, Option<String>)>> {
        cells
            .iter()
            .enumerate()
            .map(|(r, row)| {
                row.iter()
                    .enumerate()
                    .map(|(c, text)| {
                        let aria = if r == 0 {
                            Some(format!("{}, {select_column_label}", text_for(text)))
                        } else {
                            None
                        };
                        (r, c, aria)
                    })
                    .collect()
            })
            .collect()
    }

    pub fn point_from_cell(wrapper_matches: bool, row: Option<usize>, column: Option<usize>) -> Option<(usize, usize)> {
        if !wrapper_matches {
            return None;
        }
        Some((row?, column?))
    }

    pub fn event_cell(cell_id: Option<&str>) -> Option<&str> {
        cell_id.filter(|id| !id.is_empty())
    }

    pub fn event_point(
        direct: Option<(usize, usize)>,
        fallback: Option<(usize, usize)>,
    ) -> Option<(usize, usize)> {
        direct.or(fallback)
    }

    pub fn ensure_table_selection<'a>(
        registry: &'a mut std::collections::BTreeMap<String, TableSelectionState>,
        wrapper_id: &str,
    ) -> &'a mut TableSelectionState {
        let state = registry.entry(wrapper_id.to_string()).or_default();
        state.sync_visual_state();
        state
    }

    pub fn destroy_state(
        registry: &mut std::collections::BTreeMap<String, TableSelectionState>,
        wrapper_id: &str,
    ) -> bool {
        registry.remove(wrapper_id).is_some()
    }

    pub fn prune_table_selections(
        registry: &mut std::collections::BTreeMap<String, TableSelectionState>,
        connected_ids: &std::collections::BTreeSet<String>,
    ) -> usize {
        let before = registry.len();
        registry.retain(|id, _| connected_ids.contains(id));
        before - registry.len()
    }

    pub fn destroy_table_selections(
        registry: &mut std::collections::BTreeMap<String, TableSelectionState>,
        prefix: &str,
    ) -> usize {
        let before = registry.len();
        registry.retain(|id, _| !id.starts_with(prefix));
        before - registry.len()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[core::prelude::v1::test]
        fn makes_unique_json_keys() {
            assert_eq!(
                unique_json_keys(&["name".into(), "".into(), "name".into(), "name".into()]),
                vec!["name".to_string(), "Column 2".to_string(), "name (2)".to_string(), "name (3)".to_string()]
            );
            assert_eq!(unique_json_keys(&[]), Vec::<String>::new());
        }

        #[core::prelude::v1::test]
        fn escapes_csv_cells() {
            assert_eq!(csv_cell("plain"), "plain");
            assert_eq!(csv_cell("a,b"), "\"a,b\"");
            assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
            assert_eq!(csv_cell("line\nbreak"), "\"line\nbreak\"");
            assert_eq!(csv_cell("cr\rhere"), "\"cr\rhere\"");
        }

        #[core::prelude::v1::test]
        fn escapes_markdown_cells() {
            assert_eq!(markdown_cell("<b>&</b>"), "&lt;b&gt;&amp;&lt;/b&gt;");
            assert_eq!(markdown_cell("a|b"), "a\\|b");
            assert_eq!(markdown_cell("*x* _y_"), "\\*x\\* \\_y\\_");
            assert_eq!(markdown_cell("back\\slash"), "back\\\\slash");
            assert_eq!(markdown_cell("a\nb"), "a<br>b");
            assert_eq!(markdown_cell("a\r\nb"), "a<br>b");
            assert_eq!(markdown_cell("a\rb"), "a<br>b");
        }

        #[core::prelude::v1::test]
        fn serializes_matrix_formats() {
            let rows = vec![vec!["a".to_string(), "b,c".to_string()], vec!["d".to_string(), "e".to_string()]];
            assert_eq!(serialize_matrix(&rows, "tsv"), "a\tb,c\nd\te");
            assert_eq!(serialize_matrix(&rows, "csv"), "a,\"b,c\"\nd,e");
            assert_eq!(serialize_matrix(&[], "tsv"), "");
        }

        #[core::prelude::v1::test]
        fn serializes_markdown_with_or_without_header() {
            let matrix = vec![vec!["h1".to_string(), "h2".to_string()], vec!["a".to_string(), "b|c".to_string()]];
            let with_header = serialize_markdown(&matrix, true, &[]);
            assert_eq!(with_header, "| h1 | h2 |\n| --- | --- |\n| a | b\\|c |");
            let without_header = serialize_markdown(&matrix, false, &["x".to_string(), "y".to_string()]);
            assert_eq!(without_header, "| x | y |\n| --- | --- |\n| h1 | h2 |\n| a | b\\|c |");
            assert_eq!(serialize_selection(0, "markdown", &matrix, true, &[]), "");
            assert_eq!(serialize_selection(2, "csv", &matrix, true, &[]), "h1,h2\na,b|c");
        }
    }
}
