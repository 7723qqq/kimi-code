//! Theme palette and system-light detection
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::formatTokens::*;
use crate::prelude::*;
use crate::i18n;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::promptId;
use crate::promptId::*;
use crate::prelude::*;
use crate::runtime_environment::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct Theme {
    pub bg: Hsla,
    pub sidebar_bg: Hsla,
    pub surface: Hsla,
    pub raised: Hsla,
    pub text: Hsla,
    pub text_strong: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub line: Hsla,
    pub subtle: Hsla,
    pub line_strong: Hsla,
    pub sunken: Hsla,
    pub well: Hsla,
    pub selected: Hsla,
    pub selected_soft: Hsla,
    pub hover: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub success: Hsla,
    pub success_soft: Hsla,
    pub success_bd: Hsla,
    pub warning: Hsla,
    pub warning_soft: Hsla,
    pub warning_bd: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub danger_bd: Hsla,
    pub user_bubble: Hsla,
    pub composer_bg: Hsla,
    pub composer_line: Hsla,
    pub send_bg: Hsla,
    pub send_disabled: Hsla,
    pub send_icon: Hsla,
    pub send_icon_disabled: Hsla,
    pub scrim: Hsla,
    pub selected_hover: Hsla,
    pub panel_tab_selected: Hsla,
    pub link: Hsla,
    pub chat_scrollbar: Hsla,
    pub attention: Hsla,
    pub send_bg_hover: Hsla,
    pub focus_line: Hsla,
}

static SYSTEM_LIGHT: OnceLock<bool> = OnceLock::new();

static SYSTEM_LIGHT_CACHE: std::sync::Mutex<Option<(bool, std::time::Instant)>> =
    std::sync::Mutex::new(None);

pub fn clear_system_light_cache() {
    if let Ok(mut cache) = SYSTEM_LIGHT_CACHE.lock() {
        let stale = match &*cache {
            Some((_, at)) => at.elapsed() >= Duration::from_secs(5),
            None => false,
        };
        if stale {
            *cache = None;
        }
    }
}

pub fn read_system_light() -> bool {
    if let Ok(cache) = SYSTEM_LIGHT_CACHE.lock() {
        if let Some((v, at)) = *cache {
            if at.elapsed() < Duration::from_secs(5) {
                return v;
            }
        }
    }
    let value = read_system_light_uncached();
    if let Ok(mut cache) = SYSTEM_LIGHT_CACHE.lock() {
        *cache = Some((value, std::time::Instant::now()));
    }
    value
}

pub fn read_system_light_uncached() -> bool {
    {
        #[cfg(windows)]
        {
            if let Ok(out) = Command::new("reg")
                .args([
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                    "/v",
                    "AppsUseLightTheme",
                ])
                .output()
            {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if line.contains("AppsUseLightTheme") {
                        if let Some(last) = line.split_whitespace().last() {
                            let v = last.strip_prefix("0x").unwrap_or(last);
                            if let Ok(n) = u32::from_str_radix(v, 16) {
                                return n == 1;
                            }
                            if last == "1" {
                                return true;
                            }
                        }
                    }
                }
            }
            true
        }
        #[cfg(target_os = "macos")]
        {
            match Command::new("/usr/bin/defaults")
                .args(["read", "-g", "AppleInterfaceStyle"])
                .output()
            {
                Ok(out) => {
                    let text = String::from_utf8_lossy(&out.stdout);
                    !text.contains("Dark")
                }
                Err(_) => true,
            }
        }
        #[cfg(all(not(windows), not(target_os = "macos")))]
        {
            true
        }
    }
}

pub fn system_light_theme() -> bool {
    *SYSTEM_LIGHT.get_or_init(|| read_system_light())
}

pub fn theme_is_dark(scheme: &str) -> bool {
    match scheme {
        "dark" => true,
        "light" => false,
        _ => !read_system_light(),
    }
}

pub fn theme_for_scheme(scheme: &str) -> Theme {
    let dark = match scheme {
        "light" => false,
        "dark" => true,
        _ => !read_system_light(),
    };
    theme_palette(dark)
}

static ACTIVE_THEME_OVERRIDE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_active_theme_scheme(scheme: &str) {
    let val = match scheme {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    };
    ACTIVE_THEME_OVERRIDE.store(val, std::sync::atomic::Ordering::Relaxed);
}

pub fn theme() -> Theme {
    let dark = match ACTIVE_THEME_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => match std::env::var("KIMI_DESKTOP_THEME") {
            Ok(v) if v.trim().eq_ignore_ascii_case("dark") => true,
            Ok(v) if v.trim().eq_ignore_ascii_case("light") => false,
            _ => !system_light_theme(),
        },
    };
    theme_palette(dark)
}

pub fn sheet_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: hsla(0.60, 0.55, 0.18, 0.13),
            offset: point(px(0.), px(18.)),
            blur_radius: px(55.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: hsla(0.60, 0.55, 0.18, 0.05),
            offset: point(px(0.), px(2.)),
            blur_radius: px(8.),
            spread_radius: px(0.),
            inset: false,
        },
    ]
}

pub fn transparent_surface(mut color: Hsla) -> Hsla {
    color.a = 0.0;
    color
}

#[cfg(test)]
mod surface_fade_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn transparent_surface_preserves_light_and_dark_surface_channels() {
        for dark in [false, true] {
            let palette = theme_palette(dark);
            for color in [palette.bg, palette.user_bubble] {
                let transparent = transparent_surface(color);
                assert_eq!((transparent.h, transparent.s, transparent.l), (color.h, color.s, color.l));
                assert_eq!(transparent.a, 0.0);
                assert_eq!(color.a, 1.0);
            }
        }
    }
}

pub fn theme_palette(dark: bool) -> Theme {
    // Palette aligned to the Kimi Code workbench reference (OKLCH -> sRGB):
    // Light: paper #fefeff, side #f4f7fb, tint #f0f5fa, edge #dce2e9, ink #192230,
    //        slate #4e5968, blue #0059cb (primary #1261dc/#074eb5), sea #006344,
    //        sand #8f3c00, red #b31124.
    // Dark:  paper #151a21, side #11151c, tint #1f242d, edge #30363f, ink #e6ecf3,
    //        slate #a8b2c0, blue #6db5ff, sea #60d8a7, sand #edba6f, red #ff908a.
    if dark {
        Theme {
            bg: Hsla::from(rgb(0x151a21)),
            sidebar_bg: Hsla::from(rgb(0x11151c)),
            surface: Hsla::from(rgb(0x1f242d)),
            raised: Hsla::from(rgb(0x232934)),
            text: Hsla::from(rgb(0xe6ecf3)),
            text_strong: Hsla::from(rgb(0xf4f7fb)),
            muted: Hsla::from(rgb(0xa8b2c0)),
            faint: Hsla::from(rgb(0x7e8a9c)),
            line: Hsla::from(rgb(0x30363f)),
            subtle: Rgba { r: 230.0 / 255.0, g: 236.0 / 255.0, b: 243.0 / 255.0, a: 0.05 }.into(),
            line_strong: Hsla::from(rgb(0x454f5d)),
            sunken: Hsla::from(rgb(0x1c212a)),
            well: Hsla::from(rgb(0x1f242d)),
            selected: Rgba { r: 109.0 / 255.0, g: 181.0 / 255.0, b: 1.0, a: 0.18 }.into(),
            selected_soft: Rgba { r: 109.0 / 255.0, g: 181.0 / 255.0, b: 1.0, a: 0.14 }.into(),
            hover: Rgba { r: 230.0 / 255.0, g: 236.0 / 255.0, b: 243.0 / 255.0, a: 0.07 }.into(),
            accent: Hsla::from(rgb(0x6db5ff)),
            accent_soft: Hsla::from(rgb(0x253549)),
            success: Hsla::from(rgb(0x60d8a7)),
            success_soft: Rgba { r: 96.0 / 255.0, g: 216.0 / 255.0, b: 167.0 / 255.0, a: 0.14 }.into(),
            success_bd: Rgba { r: 96.0 / 255.0, g: 216.0 / 255.0, b: 167.0 / 255.0, a: 0.32 }.into(),
            warning: Hsla::from(rgb(0xedba6f)),
            warning_soft: Rgba { r: 237.0 / 255.0, g: 186.0 / 255.0, b: 111.0 / 255.0, a: 0.14 }.into(),
            warning_bd: Rgba { r: 237.0 / 255.0, g: 186.0 / 255.0, b: 111.0 / 255.0, a: 0.34 }.into(),
            danger: Hsla::from(rgb(0xff908a)),
            danger_soft: Rgba { r: 255.0 / 255.0, g: 144.0 / 255.0, b: 138.0 / 255.0, a: 0.14 }.into(),
            danger_bd: Rgba { r: 255.0 / 255.0, g: 144.0 / 255.0, b: 138.0 / 255.0, a: 0.34 }.into(),
            user_bubble: Hsla::from(rgb(0x1f242d)),
            composer_bg: Hsla::from(rgb(0x1a2029)),
            composer_line: Hsla::from(rgb(0x414b59)),
            send_bg: Hsla::from(rgb(0x1261dc)),
            send_disabled: Rgba { r: 168.0 / 255.0, g: 178.0 / 255.0, b: 192.0 / 255.0, a: 0.22 }.into(),
            send_icon: Hsla::from(rgb(0xf8fbff)),
            send_icon_disabled: Rgba { r: 230.0 / 255.0, g: 236.0 / 255.0, b: 243.0 / 255.0, a: 0.42 }.into(),
            scrim: Rgba { r: 6.0 / 255.0, g: 9.0 / 255.0, b: 23.0 / 255.0, a: 0.56 }.into(),
            selected_hover: Rgba { r: 109.0 / 255.0, g: 181.0 / 255.0, b: 1.0, a: 0.22 }.into(),
            panel_tab_selected: Hsla::from(rgb(0x253549)),
            link: Hsla::from(rgb(0x6db5ff)),
            chat_scrollbar: Rgba { r: 230.0 / 255.0, g: 236.0 / 255.0, b: 243.0 / 255.0, a: 0.16 }.into(),
            attention: Hsla::from(rgb(0xedba6f)),
            send_bg_hover: Hsla::from(rgb(0x2370ea)),
            focus_line: Hsla::from(rgb(0x6db5ff)),
        }
    } else {
        Theme {
            bg: Hsla::from(rgb(0xfefeff)),
            sidebar_bg: Hsla::from(rgb(0xf4f7fb)),
            surface: Hsla::from(rgb(0xf0f5fa)),
            raised: Hsla::from(rgb(0xfefeff)),
            text: Hsla::from(rgb(0x192230)),
            text_strong: Hsla::from(rgb(0x101824)),
            muted: Hsla::from(rgb(0x4e5968)),
            faint: Hsla::from(rgb(0x6d7888)),
            line: Hsla::from(rgb(0xdce2e9)),
            subtle: Rgba { r: 25.0 / 255.0, g: 34.0 / 255.0, b: 48.0 / 255.0, a: 0.04 }.into(),
            line_strong: Hsla::from(rgb(0xbcc6d3)),
            sunken: Hsla::from(rgb(0xf0f5fa)),
            well: Hsla::from(rgb(0xf0f5fa)),
            selected: Rgba { r: 0.0, g: 89.0 / 255.0, b: 203.0 / 255.0, a: 0.10 }.into(),
            selected_soft: Hsla::from(rgb(0xe5eef9)),
            hover: Rgba { r: 25.0 / 255.0, g: 34.0 / 255.0, b: 48.0 / 255.0, a: 0.07 }.into(),
            accent: Hsla::from(rgb(0x0059cb)),
            accent_soft: Hsla::from(rgb(0xe5eef9)),
            success: Hsla::from(rgb(0x006344)),
            success_soft: Hsla::from(rgb(0xe6f3ee)),
            success_bd: Hsla::from(rgb(0xb8dfd0)),
            warning: Hsla::from(rgb(0x8f3c00)),
            warning_soft: Hsla::from(rgb(0xfbf0e6)),
            warning_bd: Hsla::from(rgb(0xedd0b5)),
            danger: Hsla::from(rgb(0xb31124)),
            danger_soft: Hsla::from(rgb(0xfbe8ea)),
            danger_bd: Hsla::from(rgb(0xefc2c8)),
            user_bubble: Hsla::from(rgb(0xf0f5fa)),
            composer_bg: Hsla::from(rgb(0xfefeff)),
            composer_line: Hsla::from(rgb(0xb2becb)),
            send_bg: Hsla::from(rgb(0x1261dc)),
            send_disabled: Rgba { r: 78.0 / 255.0, g: 89.0 / 255.0, b: 104.0 / 255.0, a: 0.40 }.into(),
            send_icon: Hsla::from(rgb(0xf8fbff)),
            send_icon_disabled: Hsla::from(rgb(0xfefeff)),
            scrim: Rgba { r: 10.0 / 255.0, g: 22.0 / 255.0, b: 41.0 / 255.0, a: 0.36 }.into(),
            selected_hover: Rgba { r: 0.0, g: 89.0 / 255.0, b: 203.0 / 255.0, a: 0.14 }.into(),
            panel_tab_selected: Hsla::from(rgb(0xe5eef9)),
            link: Hsla::from(rgb(0x0059cb)),
            chat_scrollbar: Rgba { r: 25.0 / 255.0, g: 34.0 / 255.0, b: 48.0 / 255.0, a: 0.18 }.into(),
            attention: Hsla::from(rgb(0x8f3c00)),
            send_bg_hover: Hsla::from(rgb(0x074eb5)),
            focus_line: Hsla::from(rgb(0x0059cb)),
        }
    }
}

