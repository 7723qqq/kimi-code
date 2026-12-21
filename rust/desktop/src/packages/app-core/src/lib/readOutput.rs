#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadOutput {
    pub contents: Vec<String>,
    pub line_numbers: Vec<i64>,
}

fn parse_line(line: &str) -> Option<(i64, String)> {
    let tab = line.find('\t')?;
    let prefix = &line[..tab];
    if prefix.is_empty() || !prefix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let line_number = prefix.parse::<i64>().ok()?;
    Some((line_number, line[tab + 1..].to_string()))
}

pub fn parse_read_output(lines: &[String]) -> Option<ReadOutput> {
    let rows = if lines.last().map(|line| line.is_empty()).unwrap_or(false) {
        &lines[..lines.len() - 1]
    } else {
        lines
    };
    if rows.is_empty() {
        return None;
    }
    let mut contents = Vec::with_capacity(rows.len());
    let mut line_numbers = Vec::with_capacity(rows.len());
    for line in rows {
        let (number, content) = parse_line(line)?;
        line_numbers.push(number);
        contents.push(content);
    }
    Some(ReadOutput { contents, line_numbers })
}

#[cfg(test)]
mod tests {
    use super::parse_read_output;

    fn lines(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[core::prelude::v1::test]
    fn parses_numbered_lines_and_ignores_trailing_blank() {
        let parsed = parse_read_output(&lines(&["1\thello", "22\t", ""])).unwrap();
        assert_eq!(parsed.line_numbers, vec![1, 22]);
        assert_eq!(parsed.contents, vec!["hello", ""]);
    }

    #[core::prelude::v1::test]
    fn rejects_empty_or_malformed_output() {
        assert!(parse_read_output(&[]).is_none());
        assert!(parse_read_output(&lines(&[""] )).is_none());
        assert!(parse_read_output(&lines(&["hello"])).is_none());
        assert!(parse_read_output(&lines(&["-1\ta"])).is_none());
    }
}