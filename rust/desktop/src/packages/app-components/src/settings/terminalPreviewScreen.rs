//! Port of packages/app-components/src/settings/terminalPreviewScreen.ts.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalPreviewScreen {
    pub lines: Vec<String>,
    pub cursor_row: usize,
    pub cursor_column: usize,
}

fn utf16_units(value: &str) -> Vec<u16> {
    value.encode_utf16().collect()
}

fn js_length(value: &str) -> usize {
    value.encode_utf16().count()
}

fn js_slice_units(units: &[u16], start: usize, end: usize) -> String {
    let len = units.len();
    String::from_utf16_lossy(&units[start.min(len)..end.min(len)])
}

fn fit(text: &str, width: usize) -> String {
    let units = utf16_units(text);
    if units.len() <= width {
        return text.to_string();
    }
    let prefix = js_slice_units(&units, 0, width.saturating_sub(1));
    format!("{prefix}…")
}

fn pad_end(text: &str, target_width: usize) -> String {
    let length = js_length(text);
    if length >= target_width {
        return text.to_string();
    }
    format!("{text}{}", " ".repeat(target_width - length))
}

fn paint(text: &str, style: &str) -> String {
    format!("\x1b[{style}m{text}\x1b[0m")
}

fn pair(left: &str, right: &str, width: usize) -> String {
    if js_length(left) + js_length(right) + 1 <= width {
        let padded = pad_end(left, width.saturating_sub(js_length(right)));
        format!("{padded}{right}")
    } else {
        fit(left, width)
    }
}

pub fn terminal_preview_screen(columns: f64, rows: f64) -> TerminalPreviewScreen {
    let width = columns.floor().max(1.0) as usize;
    let height = rows.floor().max(1.0) as usize;
    let heading = paint(&pair("Kimi Code", "/help", width), "1;34");
    let directory = paint(
        &fit(
            if width >= 36 {
                "Directory: /Users/moon/moon-landing"
            } else {
                "~/moon-landing"
            },
            width,
        ),
        "90",
    );
    let status = paint(
        &if width >= 46 {
            pair("Kimi K3.1 Pro thinking: max", "context: 0% (0/1M)", width)
        } else {
            pair("Kimi K3.1 Pro · max", "0%", width)
        },
        "90",
    );
    let prompt = fit("> ", width);
    if height == 1 {
        return TerminalPreviewScreen {
            lines: vec![heading],
            cursor_row: 1,
            cursor_column: width,
        };
    }
    if height == 2 {
        return TerminalPreviewScreen {
            lines: vec![heading, prompt],
            cursor_row: 2,
            cursor_column: width.min(3),
        };
    }
    if height <= 4 || width < 6 {
        let lines = if height >= 4 {
            vec![heading, directory, prompt, status]
        } else {
            vec![heading, prompt, status]
        };
        let cursor_row = lines.len() - 1;
        return TerminalPreviewScreen {
            lines,
            cursor_row,
            cursor_column: width.min(3),
        };
    }
    let top = paint(&format!("╭{}╮", "─".repeat(width - 2)), "90");
    let input = format!(
        "{} >{}",
        paint("│", "90"),
        " ".repeat(width.saturating_sub(4))
    ) + &paint("│", "90");
    let bottom = paint(&format!("╰{}╯", "─".repeat(width - 2)), "90");
    let lines = if height >= 6 {
        vec![heading, directory, top, input, bottom, status]
    } else {
        vec![heading, top, input, bottom, status]
    };
    let cursor_row = lines.len() - 2;
    TerminalPreviewScreen {
        lines,
        cursor_row,
        cursor_column: 4,
    }
}

#[cfg(test)]
mod tests {
    use super::terminal_preview_screen;

    #[core::prelude::v1::test]
    fn handles_tiny_heights_and_widths() {
        let one = terminal_preview_screen(20.0, 1.0);
        assert_eq!(one.lines.len(), 1);
        assert_eq!(one.cursor_row, 1);
        assert_eq!(one.cursor_column, 20);

        let two = terminal_preview_screen(2.0, 2.0);
        assert_eq!(two.lines.len(), 2);
        assert_eq!(two.cursor_row, 2);
        assert_eq!(two.cursor_column, 2);
        assert!(two.lines[0].contains('…'));

        let three = terminal_preview_screen(3.0, 3.0);
        assert_eq!(three.lines.len(), 3);
        assert_eq!(three.cursor_row, 2);
        assert_eq!(three.cursor_column, 3);
    }

    #[core::prelude::v1::test]
    fn lays_out_four_rows_and_framed_screen() {
        let four = terminal_preview_screen(50.0, 4.0);
        assert_eq!(four.lines.len(), 4);
        assert_eq!(four.cursor_row, 3);
        assert!(four.lines[1].contains("Directory:"));

        let framed_five = terminal_preview_screen(40.0, 5.0);
        assert_eq!(framed_five.lines.len(), 5);
        assert_eq!(framed_five.cursor_row, 3);
        assert_eq!(framed_five.cursor_column, 4);
        assert!(!framed_five.lines[1].contains("Directory:"));
        assert!(framed_five.lines[1].contains('╭'));
        assert!(framed_five.lines[2].contains('│'));

        let framed_six = terminal_preview_screen(50.0, 6.0);
        assert_eq!(framed_six.lines.len(), 6);
        assert_eq!(framed_six.cursor_row, 4);
        assert!(framed_six.lines[1].contains("Directory:"));
        let visible: Vec<String> = framed_six
            .lines
            .iter()
            .map(|line| {
                let mut out = String::new();
                let mut chars = line.chars().peekable();
                while let Some(ch) = chars.next() {
                    if ch == '\x1b' {
                        for next in chars.by_ref() {
                            if next == 'm' {
                                break;
                            }
                        }
                    } else {
                        out.push(ch);
                    }
                }
                out
            })
            .collect();
        assert_eq!(visible[2].encode_utf16().count(), 50);
        assert_eq!(visible[3].encode_utf16().count(), 50);
        assert!(visible[3].contains(">  "));
    }
}