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
