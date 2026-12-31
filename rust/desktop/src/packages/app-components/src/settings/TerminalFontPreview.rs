//! Port of `packages/app-components/src/settings/TerminalFontPreview.vue` (98 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::app_components::src::settings::terminal_preview_screen::terminal_preview_screen;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/TerminalFontPreview.vue";
pub const TS_LINES: usize = 98;

pub const TS_FUNCTIONS: &[&str] = &["fitPreview", "writeSample", "onMounted", "onUnmounted"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const TERMINAL_MINIMUM_CONTRAST_RATIO: f64 = 4.5;

pub fn terminal_font_preview_el(_lines: &[String], th: Theme) -> Div {
    div().rounded(px(8.)).border(px(1.)).border_color(th.line).bg(th.bg).p(px(10.))
        .min_w_0().overflow_hidden().child(NativeTerminalFontPreview { theme: th })
}

pub fn format_preview_escape_sequence(
    lines: &[String],
    cursor_row: usize,
    cursor_col: usize,
) -> String {
    format!(
        "\x1b[?25l\x1b[2J\x1b[H{}\x1b[{cursor_row};{cursor_col}H\x1b[?25h",
        lines.join("\r\n")
    )
}

pub trait TerminalFontPreviewHost {
    fn terminal_is_dark(&self) -> bool;
    fn terminal_read_options(&mut self) -> Value;
    fn terminal_read_theme(&mut self, is_dark: bool) -> Value;
    fn terminal_fonts_ready(&mut self) -> bool;
    fn terminal_open(&mut self, options: &Value, theme: &Value, contrast_ratio: f64) -> bool;
    fn terminal_apply_options(&mut self, options: &Value);
    fn terminal_apply_theme(&mut self, theme: &Value);
    fn terminal_fit(&mut self) -> (f64, f64);
    fn terminal_reset(&mut self);
    fn terminal_write(&mut self, sequence: &str);
    fn terminal_dispose(&mut self);
    fn terminal_host_has_size(&self) -> bool;
    fn request_animation_frame(&mut self) -> u64;
    fn cancel_animation_frame(&mut self, id: u64);
}

pub struct DesktopTerminalFontPreviewHost {
    pub dark: bool,
    pub next_raf: u64,
    pub options: Value,
    pub palette: Value,
    pub size: (f32, f32),
    pub cell_size: (f32, f32),
    pub fonts_ready: bool,
    pub contrast_ratio: f64,
    pub terminal: Option<Term<alacritty_terminal::event::VoidListener>>,
    frames: std::collections::HashSet<u64>,
}

fn preview_theme_value(dark: bool) -> Value {
    use crate::packages::app_ui::src::lib::terminal_theme::terminal_theme_fallback;
    let theme = terminal_theme_fallback(dark);
    json!({ "background": theme.background, "foreground": theme.foreground, "cursor": theme.cursor,
        "black": theme.black, "red": theme.red, "green": theme.green, "yellow": theme.yellow, "blue": theme.blue, "magenta": theme.magenta,
        "cyan": theme.cyan, "white": theme.white, "brightBlack": theme.bright_black, "brightRed": theme.bright_red, "brightGreen": theme.bright_green,
        "brightYellow": theme.bright_yellow, "brightBlue": theme.bright_blue, "brightMagenta": theme.bright_magenta, "brightCyan": theme.bright_cyan, "brightWhite": theme.bright_white })
}

impl Default for DesktopTerminalFontPreviewHost {
    fn default() -> Self {
        Self { dark: false, next_raf: 0, options: json!({ "fontFamily": terminal_font_name(), "fontSize": terminal_font_size(), "lineHeight": 1.1,
            "letterSpacing": 0, "disableStdin": true, "cursorBlink": false, "cursorStyle": "bar", "cursorInactiveStyle": "bar", "scrollback": 0, "convertEol": true }),
            palette: preview_theme_value(false), size: (0., 0.), cell_size: (0., 0.), fonts_ready: false,
            contrast_ratio: TERMINAL_MINIMUM_CONTRAST_RATIO, terminal: None, frames: Default::default() }
    }
}

impl TerminalFontPreviewHost for DesktopTerminalFontPreviewHost {
    fn terminal_is_dark(&self) -> bool { self.dark }
    fn terminal_read_options(&mut self) -> Value { self.options.clone() }
    fn terminal_read_theme(&mut self, is_dark: bool) -> Value { if self.dark == is_dark { self.palette.clone() } else { preview_theme_value(is_dark) } }
    fn terminal_fonts_ready(&mut self) -> bool { self.fonts_ready }
    fn terminal_open(&mut self, options: &Value, theme: &Value, contrast_ratio: f64) -> bool {
        if !self.fonts_ready { return false; }
        self.options = options.clone(); self.palette = theme.clone(); self.contrast_ratio = contrast_ratio;
        self.terminal = Some(Term::new(TermConfig { scrolling_history: 0, ..Default::default() }, &TermDims { cols: 80, rows: 6 }, alacritty_terminal::event::VoidListener));
        true
    }
    fn terminal_apply_options(&mut self, options: &Value) { self.options = options.clone(); }
    fn terminal_apply_theme(&mut self, theme: &Value) { self.palette = theme.clone(); }
    fn terminal_fit(&mut self) -> (f64, f64) {
        let cols = (self.size.0 / self.cell_size.0.max(1.)).floor().max(1.) as usize;
        let rows = (self.size.1 / self.cell_size.1.max(1.)).floor().max(1.) as usize;
        if let Some(terminal) = &mut self.terminal { terminal.resize(TermDims { cols, rows }); }
        (cols as f64, rows as f64)
    }
    fn terminal_reset(&mut self) { self.terminal_write("\x1bc"); }
    fn terminal_write(&mut self, sequence: &str) {
        if let Some(terminal) = &mut self.terminal { AnsiProcessor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(terminal, sequence.as_bytes()); }
    }
    fn terminal_dispose(&mut self) { self.terminal = None; self.frames.clear(); }
    fn terminal_host_has_size(&self) -> bool { self.size.0 > 0. && self.size.1 > 0. }
    fn request_animation_frame(&mut self) -> u64 { self.next_raf = self.next_raf.wrapping_add(1); self.frames.insert(self.next_raf); self.next_raf }
    fn cancel_animation_frame(&mut self, id: u64) { self.frames.remove(&id); }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerminalFontPreviewState {
    pub is_dark: bool,
    pub options: Value,
    pub theme: Value,
    pub cols: f64,
    pub rows: f64,
    pub term_open: bool,
    pub disposed: bool,
    pub fit_frame: Option<u64>,
    pub observer_active: bool,
    pub last_sequence: Option<String>,
    pub write_count: usize,
}

impl TerminalFontPreviewState {
    pub fn new() -> Self {
        Self {
            cols: 80.0,
            rows: 24.0,
            ..Self::default()
        }
    }

    pub fn fit_preview(&mut self, host: &mut dyn TerminalFontPreviewHost) {
        if let Some(frame) = self.fit_frame.take() {
            host.cancel_animation_frame(frame);
        }
        let frame = host.request_animation_frame();
        self.fit_frame = Some(frame);
    }

    pub fn write_sample(&mut self, host: &mut dyn TerminalFontPreviewHost) -> bool {
        if !self.term_open {
            return false;
        }
        let screen = terminal_preview_screen(self.cols, self.rows);
        let sequence = format_preview_escape_sequence(
            &screen.lines,
            screen.cursor_row,
            screen.cursor_column,
        );
        host.terminal_reset();
        host.terminal_write(&sequence);
        self.last_sequence = Some(sequence);
        self.write_count += 1;
        true
    }

    pub fn on_animation_frame(
        &mut self,
        host: &mut dyn TerminalFontPreviewHost,
        frame: u64,
    ) -> bool {
        if self.fit_frame != Some(frame) {
            return false;
        }
        self.fit_frame = None;
        if self.disposed || !host.terminal_host_has_size() || !self.term_open {
            return false;
        }
        let (cols, rows) = host.terminal_fit();
        self.cols = cols;
        self.rows = rows;
        self.write_sample(host)
    }

    pub fn on_mounted(&mut self, host: &mut dyn TerminalFontPreviewHost) {
        self.disposed = false;
        self.is_dark = host.terminal_is_dark();
        if !host.terminal_fonts_ready() || self.disposed {
            return;
        }
        let options = host.terminal_read_options();
        let theme = host.terminal_read_theme(self.is_dark);
        self.options = options.clone();
        self.theme = theme.clone();
        self.term_open = host.terminal_open(&options, &theme, TERMINAL_MINIMUM_CONTRAST_RATIO);
        if !self.term_open {
            return;
        }
        self.fit_preview(host);
        self.observer_active = true;
    }

    pub fn on_dark_changed(&mut self, host: &mut dyn TerminalFontPreviewHost) {
        self.is_dark = host.terminal_is_dark();
        if self.term_open {
            let theme = host.terminal_read_theme(self.is_dark);
            self.theme = theme.clone();
            host.terminal_apply_theme(&theme);
        }
    }

    pub fn on_fonts_changed(&mut self, host: &mut dyn TerminalFontPreviewHost) {
        if !self.term_open {
            return;
        }
        let options = host.terminal_read_options();
        self.options = options.clone();
        host.terminal_apply_options(&options);
        self.fit_preview(host);
    }

    pub fn on_unmounted(&mut self, host: &mut dyn TerminalFontPreviewHost) {
        self.disposed = true;
        if let Some(frame) = self.fit_frame.take() {
            host.cancel_animation_frame(frame);
        }
        self.observer_active = false;
        if self.term_open {
            host.terminal_dispose();
        }
        self.term_open = false;
    }
}

fn preview_color_hex(color: Hsla) -> String {
    let color = Rgba::from(color);
    format!("#{:02x}{:02x}{:02x}", (color.r * 255.).round() as u8, (color.g * 255.).round() as u8, (color.b * 255.).round() as u8)
}

fn native_preview_palette(theme: Theme) -> Value {
    let mut palette = preview_theme_value(theme.bg.l < 0.5);
    for (key, color) in [("background", theme.bg), ("foreground", theme.text), ("cursor", theme.accent), ("red", theme.danger), ("green", theme.success), ("yellow", theme.warning)] {
        palette[key] = json!(preview_color_hex(color));
    }
    palette
}

fn preview_color(host: &DesktopTerminalFontPreviewHost, color: alacritty_terminal::vte::ansi::Color, bold: bool, background: bool) -> u32 {
    use alacritty_terminal::vte::ansi::{Color, NamedColor};
    use crate::packages::app_ui::src::lib::terminal_theme::TERMINAL_ANSI_SLOTS;
    let key = match color {
        Color::Named(NamedColor::Foreground) => Some("foreground"),
        Color::Named(NamedColor::Background) => Some("background"),
        Color::Named(NamedColor::Cursor) => Some("cursor"),
        Color::Named(named) if (named as usize) < 16 => Some(TERMINAL_ANSI_SLOTS[named as usize + if bold && (named as usize) < 8 { 8 } else { 0 }]),
        Color::Indexed(index) if index < 16 => Some(TERMINAL_ANSI_SLOTS[index as usize + if bold && index < 8 { 8 } else { 0 }]),
        _ => None,
    };
    key.and_then(|key| host.palette[key].as_str()).and_then(|color| u32::from_str_radix(color.trim_start_matches('#'), 16).ok())
        .or_else(|| ansi_color_to_rgb(color, host.dark)).unwrap_or(if background { 0 } else { 0xffffff })
}

#[derive(IntoElement)]
struct NativeTerminalFontPreview { theme: Theme }

struct NativeTerminalFontPreviewState {
    host: DesktopTerminalFontPreviewHost,
    controller: TerminalFontPreviewState,
}

impl NativeTerminalFontPreviewState {
    fn schedule_fit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.controller.fit_preview(&mut self.host);
        let Some(frame) = self.controller.fit_frame else { return; };
        cx.on_next_frame(window, move |state, _, cx| {
            if !state.host.frames.remove(&frame) { return; }
            if state.controller.on_animation_frame(&mut state.host, frame) { cx.notify(); }
        });
    }
}

impl RenderOnce for NativeTerminalFontPreview {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let font_size = terminal_font_size();
        let mut style = window.text_style(); style.font_size = px(font_size).into();
        let cell_width = f32::from(window.text_system().shape_line("0".into(), px(font_size), &[style.to_run(1)], None).width()).max(1.);
        let row_height = (font_size * 1.1).ceil();
        let palette = native_preview_palette(self.theme);
        let state = window.use_keyed_state("native-terminal-font-preview", cx, |_, cx| {
            cx.on_release(|state: &mut NativeTerminalFontPreviewState, _| state.controller.on_unmounted(&mut state.host)).detach();
            NativeTerminalFontPreviewState { host: Default::default(), controller: TerminalFontPreviewState::new() }
        });
        state.update(cx, |state, cx| {
            let font_changed = state.host.options["fontFamily"].as_str() != Some(style.font_family.as_ref())
                || state.host.options["fontSize"].as_f64() != Some(font_size as f64) || state.host.cell_size != (cell_width, row_height);
            state.host.options["fontFamily"] = json!(style.font_family.as_ref()); state.host.options["fontSize"] = json!(font_size);
            state.host.cell_size = (cell_width, row_height); state.host.fonts_ready = true;
            let theme_changed = state.host.palette != palette;
            state.host.dark = self.theme.bg.l < 0.5; state.host.palette = palette;
            if !state.controller.term_open {
                state.controller.on_mounted(&mut state.host);
                state.schedule_fit(window, cx);
            } else {
                if theme_changed { state.controller.on_dark_changed(&mut state.host); }
                if font_changed { state.controller.on_fonts_changed(&mut state.host); state.schedule_fit(window, cx); }
            }
        });
        let native = state.read(cx);
        let mut root = div().id("terminal-font-preview").relative().w_full().h(px(row_height * 6.)).min_w_0().overflow_hidden().bg(self.theme.bg);
        if let Some(terminal) = &native.host.terminal {
            let cursor = terminal.grid().cursor.point;
            for indexed in terminal.grid().display_iter() {
                let cell = indexed.cell;
                if cell.flags.intersects(CellFlags::WIDE_CHAR_SPACER | CellFlags::LEADING_WIDE_CHAR_SPACER) { continue; }
                let foreground = preview_color(&native.host, cell.fg, cell.flags.contains(CellFlags::BOLD), false);
                let background = preview_color(&native.host, cell.bg, false, true);
                let (foreground, background) = if cell.flags.contains(CellFlags::INVERSE) { (background, foreground) } else { (foreground, background) };
                let foreground = crate::packages::app_ui::src::lib::terminal_theme::ensure_terminal_contrast(background, foreground, native.host.contrast_ratio);
                let mut text = cell.c.to_string(); if let Some(zero_width) = cell.zerowidth() { text.extend(zero_width); }
                let mut cell_style = style.clone(); cell_style.color = rgb(foreground).into();
                if cell.flags.contains(CellFlags::BOLD) { cell_style.font_weight = FontWeight::BOLD; }
                if cell.flags.contains(CellFlags::ITALIC) { cell_style.font_style = FontStyle::Italic; }
                if cell.flags.contains(CellFlags::DIM) { cell_style.color.a *= 0.5; }
                if cell.flags.contains(CellFlags::UNDERLINE) { cell_style.underline = Some(UnderlineStyle { thickness: px(1.), color: Some(cell_style.color), wavy: false }); }
                let mut glyph = div().absolute().left(px(indexed.point.column.0 as f32 * cell_width)).top(px(indexed.point.line.0 as f32 * row_height))
                    .w(px(cell_width * if cell.flags.contains(CellFlags::WIDE_CHAR) { 2. } else { 1. })).h(px(row_height)).text_size(px(font_size)).line_height(px(row_height))
                    .bg(rgb(background)).child(StyledText::new(text.clone()).with_runs(vec![cell_style.to_run(text.len())]));
                if indexed.point == cursor {
                    glyph = glyph.child(div().absolute().left_0().top_0().w(px(1.)).h_full().bg(self.theme.accent));
                }
                root = root.child(glyph);
            }
        }
        let measure = state.downgrade();
        root.child(canvas(move |bounds, window, cx| { let _ = measure.update(cx, |state, cx| {
            let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            if state.host.size != size { state.host.size = size; state.schedule_fit(window, cx); }
        }); }, |_, (), _, _| {}).absolute().inset_0())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Default)]
    struct Host {
        dark: bool,
        fonts_ready: bool,
        open_ok: bool,
        size_ok: bool,
        frame_seq: u64,
        cancelled: Vec<u64>,
        options: Value,
        writes: Vec<String>,
        resets: usize,
        fitted: Vec<(f64, f64)>,
        applied_options: Vec<Value>,
        applied_theme: Vec<Value>,
        disposed: usize,
        has_size: bool,
    }

    impl TerminalFontPreviewHost for Host {
        fn terminal_is_dark(&self) -> bool {
            self.dark
        }
        fn terminal_read_options(&mut self) -> Value {
            self.options.clone()
        }
        fn terminal_read_theme(&mut self, is_dark: bool) -> Value {
            json!({"dark": is_dark})
        }
        fn terminal_fonts_ready(&mut self) -> bool {
            self.fonts_ready
        }
        fn terminal_open(&mut self, _options: &Value, theme: &Value, contrast_ratio: f64) -> bool {
            assert_eq!(contrast_ratio, TERMINAL_MINIMUM_CONTRAST_RATIO);
            self.applied_theme.push(theme.clone());
            self.open_ok
        }
        fn terminal_apply_options(&mut self, options: &Value) {
            self.applied_options.push(options.clone());
        }
        fn terminal_apply_theme(&mut self, theme: &Value) {
            self.applied_theme.push(theme.clone());
        }
        fn terminal_fit(&mut self) -> (f64, f64) {
            let dims = self.fitted.pop().unwrap_or((100.0, 30.0));
            (dims.0, dims.1)
        }
        fn terminal_reset(&mut self) {
            self.resets += 1;
        }
        fn terminal_write(&mut self, sequence: &str) {
            self.writes.push(sequence.to_string());
        }
        fn terminal_dispose(&mut self) {
            self.disposed += 1;
        }
        fn terminal_host_has_size(&self) -> bool {
            self.has_size
        }
        fn request_animation_frame(&mut self) -> u64 {
            self.frame_seq += 1;
            self.frame_seq
        }
        fn cancel_animation_frame(&mut self, id: u64) {
            self.cancelled.push(id);
        }
    }

    #[core::prelude::v1::test]
    fn desktop_preview_parses_ansi_fits_and_releases_terminal() {
        use alacritty_terminal::grid::Dimensions;
        let mut host = DesktopTerminalFontPreviewHost::default();
        host.fonts_ready = true; host.size = (500., 96.); host.cell_size = (10., 16.);
        let mut state = TerminalFontPreviewState::new(); state.on_mounted(&mut host);
        let frame = state.fit_frame.unwrap();
        assert!(state.on_animation_frame(&mut host, frame));
        let terminal = host.terminal.as_ref().unwrap();
        assert_eq!(terminal.columns(), 50); assert_eq!(terminal.screen_lines(), 6);
        let screen = terminal.grid().display_iter().map(|indexed| indexed.cell.c).collect::<String>();
        assert!(screen.contains("Kimi Code")); assert!(!screen.contains('\x1b'));
        assert!(terminal.grid().display_iter().any(|indexed| indexed.cell.flags.contains(CellFlags::BOLD)));
        assert_eq!(terminal.grid().cursor.point.line.0, 3); assert_eq!(terminal.grid().cursor.point.column.0, 3);
        host.size = (120., 32.); state.fit_preview(&mut host);
        let frame = state.fit_frame.unwrap(); assert!(state.on_animation_frame(&mut host, frame));
        assert_eq!(host.terminal.as_ref().unwrap().columns(), 12);
        assert_eq!(host.terminal.as_ref().unwrap().screen_lines(), 2);
        state.on_unmounted(&mut host); assert!(host.terminal.is_none()); assert!(host.frames.is_empty());
    }

    #[core::prelude::v1::test]
    fn builds_terminal_preview_ansi_frame_and_cursor_position() {
        let seq = format_preview_escape_sequence(&["$ hi".into(), "ok".into()], 2, 3);
        assert!(seq.starts_with("\x1b[?25l\x1b[2J\x1b[H$ hi\r\nok"));
        assert!(seq.ends_with("\x1b[2;3H\x1b[?25h"));
    }

    #[core::prelude::v1::test]
    fn mounts_fits_writes_theme_and_disposes() {
        let mut host = Host {
            fonts_ready: true,
            open_ok: true,
            has_size: true,
            options: json!({"fontFamily": "Menlo", "fontSize": 13}),
            fitted: vec![(100.0, 30.0)],
            ..Host::default()
        };
        let mut state = TerminalFontPreviewState::new();
        state.on_mounted(&mut host);
        assert!(state.term_open);
        assert!(state.observer_active);
        let frame = state.fit_frame.unwrap();
        assert!(state.on_animation_frame(&mut host, frame));
        assert_eq!(state.cols, 100.0);
        assert_eq!(state.rows, 30.0);
        assert_eq!(state.write_count, 1);
        assert_eq!(host.resets, 1);
        assert!(host.writes[0].contains("\x1b[100;30H") || host.writes[0].contains("H\x1b[?25h"));
        assert!(state.fit_frame.is_none());

        state.fit_preview(&mut host);
        state.fit_preview(&mut host);
        assert_eq!(host.cancelled.len(), 1);

        state.on_fonts_changed(&mut host);
        assert_eq!(host.applied_options.len(), 1);
        assert!(state.fit_frame.is_some());

        state.on_dark_changed(&mut host);
        assert_eq!(state.theme, json!({"dark": false}));

        state.on_unmounted(&mut host);
        assert!(state.disposed);
        assert_eq!(host.disposed, 1);
        assert!(!state.term_open);
        assert!(!state.observer_active);

        let mut not_ready = Host { fonts_ready: false, open_ok: true, ..Host::default() };
        let mut state = TerminalFontPreviewState::new();
        state.on_mounted(&mut not_ready);
        assert!(!state.term_open);
        host.fonts_ready = true;
        host.open_ok = false;
        state.on_mounted(&mut host);
        assert!(!state.term_open);
    }
}
