pub const TASK_OUTPUT_STREAM_MAX_CHARS: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskOutputBuffer {
    pub text: String,
    pub end_offset: usize,
}

pub fn utf8_byte_length(text: &str) -> usize {
    text.len()
}

fn trim_task_output(text: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= TASK_OUTPUT_STREAM_MAX_CHARS {
        return text.to_string();
    }
    let cut = units.len() - TASK_OUTPUT_STREAM_MAX_CHARS;
    if let Some(relative) = units[cut..].iter().position(|unit| *unit == b'\n' as u16) {
        let line_start = cut + relative + 1;
        return String::from_utf16_lossy(&units[line_start..]);
    }
    let is_low_surrogate = |code: u16| (0xdc00..=0xdfff).contains(&code);
    let start = if is_low_surrogate(units[cut]) { cut + 1 } else { cut };
    String::from_utf16_lossy(&units[start..])
}

pub fn apply_task_output_chunk(
    buffer: Option<&TaskOutputBuffer>,
    offset: usize,
    text: &str,
) -> TaskOutputBuffer {
    let end_offset = offset + utf8_byte_length(text);
    let merged = match buffer {
        Some(buffer) if buffer.end_offset == offset => format!("{}{}", buffer.text, text),
        _ => text.to_string(),
    };
    TaskOutputBuffer { text: trim_task_output(&merged), end_offset }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn appends_contiguous_chunks_and_resets_on_gap() {
        let first = apply_task_output_chunk(None, 0, "hello ");
        assert_eq!(first.end_offset, 6);
        let second = apply_task_output_chunk(Some(&first), 6, "world");
        assert_eq!(second.text, "hello world");
        assert_eq!(second.end_offset, 11);
        let gap = apply_task_output_chunk(Some(&second), 20, "fresh");
        assert_eq!(gap.text, "fresh");
        assert_eq!(gap.end_offset, 25);
    }

    #[core::prelude::v1::test]
    fn trims_from_next_newline_and_handles_surrogates() {
        let limit = TASK_OUTPUT_STREAM_MAX_CHARS;
        let with_newline = format!("{}\n{}", "a".repeat(limit + 5), "tail");
        let trimmed = trim_task_output(&with_newline);
        assert_eq!(trimmed, "tail");
        let long_line = format!("{}{}", "a".repeat(5), "b".repeat(limit + 5));
        let trimmed_line = trim_task_output(&long_line);
        assert_eq!(trimmed_line.len(), limit);
        assert!(trimmed_line.starts_with('b'));
        let no_newline = "b".repeat(limit + 10);
        assert_eq!(trim_task_output(&no_newline).len(), limit);
        let emoji = "😀";
        let mut mixed = "c".repeat(limit - 1);
        mixed.push_str(emoji);
        mixed.push('d');
        let out = trim_task_output(&mixed);
        assert!(!out.starts_with('\u{fffd}'));
        assert!(out.ends_with('d'));
    }
}