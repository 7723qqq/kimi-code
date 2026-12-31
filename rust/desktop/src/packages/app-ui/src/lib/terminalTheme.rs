pub const TERMINAL_MINIMUM_CONTRAST_RATIO: f64 = 4.5;

pub const TERMINAL_ANSI_SLOTS: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "brightBlack",
    "brightRed",
    "brightGreen",
    "brightYellow",
    "brightBlue",
    "brightMagenta",
    "brightCyan",
    "brightWhite",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalTheme {
    pub background: String,
    pub foreground: String,
    pub cursor: String,
    pub selection_background: String,
    pub black: String,
    pub red: String,
    pub green: String,
    pub yellow: String,
    pub blue: String,
    pub magenta: String,
    pub cyan: String,
    pub white: String,
    pub bright_black: String,
    pub bright_red: String,
    pub bright_green: String,
    pub bright_yellow: String,
    pub bright_blue: String,
    pub bright_magenta: String,
    pub bright_cyan: String,
    pub bright_white: String,
}

pub const TERMINAL_THEME_TOKENS: [(&str, &str); 20] = [
    ("background", "--color-bg"),
    ("foreground", "--color-text"),
    ("cursor", "--color-accent"),
    ("selectionBackground", "--color-accent-soft"),
    ("black", "--color-term-black"),
    ("red", "--color-danger"),
    ("green", "--color-success"),
    ("yellow", "--color-warning"),
    ("blue", "--color-term-blue"),
    ("magenta", "--color-term-magenta"),
    ("cyan", "--color-term-cyan"),
    ("white", "--color-term-white"),
    ("brightBlack", "--color-term-bright-black"),
    ("brightRed", "--color-term-bright-red"),
    ("brightGreen", "--color-term-bright-green"),
    ("brightYellow", "--color-term-bright-yellow"),
    ("brightBlue", "--color-term-bright-blue"),
    ("brightMagenta", "--color-term-bright-magenta"),
    ("brightCyan", "--color-term-bright-cyan"),
    ("brightWhite", "--color-term-bright-white"),
];

fn theme(
    background: &str, foreground: &str, cursor: &str, selection_background: &str,
    black: &str, red: &str, green: &str, yellow: &str, blue: &str, magenta: &str,
    cyan: &str, white: &str, bright_black: &str, bright_red: &str, bright_green: &str,
    bright_yellow: &str, bright_blue: &str, bright_magenta: &str, bright_cyan: &str,
    bright_white: &str,
) -> TerminalTheme {
    TerminalTheme {
        background: background.to_string(),
        foreground: foreground.to_string(),
        cursor: cursor.to_string(),
        selection_background: selection_background.to_string(),
        black: black.to_string(),
        red: red.to_string(),
        green: green.to_string(),
        yellow: yellow.to_string(),
        blue: blue.to_string(),
        magenta: magenta.to_string(),
        cyan: cyan.to_string(),
        white: white.to_string(),
        bright_black: bright_black.to_string(),
        bright_red: bright_red.to_string(),
        bright_green: bright_green.to_string(),
        bright_yellow: bright_yellow.to_string(),
        bright_blue: bright_blue.to_string(),
        bright_magenta: bright_magenta.to_string(),
        bright_cyan: bright_cyan.to_string(),
        bright_white: bright_white.to_string(),
    }
}

pub fn terminal_theme_fallback(dark: bool) -> TerminalTheme {
    if dark {
        theme(
            "#121212", "#d9d9d9", "#1a88ff", "rgba(26, 136, 255, 0.1)",
            "#484f58", "#f85149", "#3fb950", "#d29922", "#1a88ff", "#d2a8ff",
            "#76e3ea", "#d9d9d9", "#8b949e", "#ff7b72", "#56d364", "#f2cc60",
            "#79c0ff", "#e2c5ff", "#a5f3fc", "#f0f6fc",
        )
    } else {
        theme(
            "#ffffff", "#1a1a1a", "#1783ff", "#e8f3ff",
            "#24292f", "#c0392b", "#0e7a38", "#a9610a", "#0969da", "#8250df",
            "#1b7c83", "#57606a", "#656d76", "#a40e26", "#116329", "#7d4e00",
            "#0550ae", "#6639ba", "#13646c", "#424a53",
        )
    }
}

pub fn resolve_terminal_theme<F>(dark: bool, mut read_token: F) -> TerminalTheme
where
    F: FnMut(&str) -> Option<String>,
{
    let fallback = terminal_theme_fallback(dark);
    let mut read = |field: &str, fallback_value: &str| -> String {
        let token = TERMINAL_THEME_TOKENS
            .iter()
            .find(|(name, _)| *name == field)
            .map(|(_, token)| *token)
            .unwrap_or("");
        read_token(token)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| fallback_value.to_string())
    };
    terminal_theme_from_reader(&fallback, &mut read)
}

fn terminal_theme_from_reader<F>(fallback: &TerminalTheme, read: &mut F) -> TerminalTheme
where
    F: FnMut(&str, &str) -> String,
{
    TerminalTheme {
        background: read("background", &fallback.background),
        foreground: read("foreground", &fallback.foreground),
        cursor: read("cursor", &fallback.cursor),
        selection_background: read("selectionBackground", &fallback.selection_background),
        black: read("black", &fallback.black),
        red: read("red", &fallback.red),
        green: read("green", &fallback.green),
        yellow: read("yellow", &fallback.yellow),
        blue: read("blue", &fallback.blue),
        magenta: read("magenta", &fallback.magenta),
        cyan: read("cyan", &fallback.cyan),
        white: read("white", &fallback.white),
        bright_black: read("brightBlack", &fallback.bright_black),
        bright_red: read("brightRed", &fallback.bright_red),
        bright_green: read("brightGreen", &fallback.bright_green),
        bright_yellow: read("brightYellow", &fallback.bright_yellow),
        bright_blue: read("brightBlue", &fallback.bright_blue),
        bright_magenta: read("brightMagenta", &fallback.bright_magenta),
        bright_cyan: read("brightCyan", &fallback.bright_cyan),
        bright_white: read("brightWhite", &fallback.bright_white),
    }
}

pub fn read_terminal_theme(dark: bool, css_vars: &std::collections::HashMap<String, String>) -> TerminalTheme {
    resolve_terminal_theme(dark, |token| css_vars.get(token).cloned())
}

fn relative_luminance(color: u32) -> f64 {
    let channel = |shift: u32| {
        let value = ((color >> shift) & 0xffu32) as f64 / 255.;
        if value <= 0.03928 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    channel(16) * 0.2126 + channel(8) * 0.7152 + channel(0) * 0.0722
}

pub fn terminal_contrast_ratio(background: u32, foreground: u32) -> f64 {
    let (background, foreground) = (relative_luminance(background), relative_luminance(foreground));
    (background.max(foreground) + 0.05) / (background.min(foreground) + 0.05)
}

pub fn ensure_terminal_contrast(background: u32, foreground: u32, ratio: f64) -> u32 {
    if terminal_contrast_ratio(background, foreground) >= ratio { return foreground; }
    let adjust = |increase: bool| {
        let mut channels = [(foreground >> 16) & 0xff, (foreground >> 8) & 0xff, foreground & 0xff];
        let mut color = foreground;
        while terminal_contrast_ratio(background, color) < ratio && channels.iter().any(|channel| *channel != if increase { 255 } else { 0 }) {
            for channel in &mut channels {
                if increase { *channel = (*channel + ((255 - *channel) as f64 * 0.1).ceil() as u32).min(255); }
                else { *channel -= (*channel as f64 * 0.1).ceil() as u32; }
            }
            color = channels[0] << 16 | channels[1] << 8 | channels[2];
        }
        color
    };
    let increase = relative_luminance(foreground) >= relative_luminance(background);
    let first = adjust(increase);
    if terminal_contrast_ratio(background, first) >= ratio { return first; }
    let second = adjust(!increase);
    if terminal_contrast_ratio(background, first) > terminal_contrast_ratio(background, second) { first } else { second }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn raises_low_contrast_in_both_directions() {
        for (background, foreground) in [(0x121212, 0x484f58), (0xffffff, 0xd9d9d9), (0x777777, 0x777777)] {
            let adjusted = ensure_terminal_contrast(background, foreground, 4.5);
            assert!(terminal_contrast_ratio(background, adjusted) >= 4.5);
            assert_eq!(ensure_terminal_contrast(background, adjusted, 4.5), adjusted);
        }
        assert_eq!(ensure_terminal_contrast(0, 0xffffff, 4.5), 0xffffff);
        assert_eq!(terminal_contrast_ratio(0, 0xffffff), 21.);
    }

    #[core::prelude::v1::test]
    fn exposes_ansi_slots_and_tokens() {
        assert_eq!(TERMINAL_ANSI_SLOTS.len(), 16);
        assert_eq!(TERMINAL_ANSI_SLOTS[0], "black");
        assert_eq!(TERMINAL_THEME_TOKENS.len(), 20);
        assert_eq!(TERMINAL_MINIMUM_CONTRAST_RATIO, 4.5);
    }

    #[core::prelude::v1::test]
    fn resolves_tokens_with_fallback_on_empty_values() {
        let theme = resolve_terminal_theme(true, |token| match token {
            "--color-bg" => Some("  #000000  ".to_string()),
            "--color-text" => Some("   ".to_string()),
            _ => None,
        });
        assert_eq!(theme.background, "#000000");
        assert_eq!(theme.foreground, "#d9d9d9");
        assert_eq!(theme, {
            let mut fallback = terminal_theme_fallback(true);
            fallback.background = "#000000".to_string();
            fallback
        });
        assert_eq!(terminal_theme_fallback(false).background, "#ffffff");
    }
}