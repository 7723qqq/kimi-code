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

pub fn theme() -> Theme {
    let dark = match std::env::var("KIMI_DESKTOP_THEME") {
        Ok(v) if v.trim().eq_ignore_ascii_case("dark") => true,
        Ok(v) if v.trim().eq_ignore_ascii_case("light") => false,
        _ => !system_light_theme(),
    };
    theme_palette(dark)
}

pub fn theme_palette(dark: bool) -> Theme {
    if dark {
        Theme {
            bg: Hsla::from(rgb(0x121212)),
            sidebar_bg: Hsla::from(rgb(0x0d0d0d)),
            surface: Hsla::from(rgb(0x1f1f1f)),
            raised: Hsla::from(rgb(0x292929)),
            text: hsla(0.0, 0.0, 1.0, 0.84),
            text_strong: Hsla::from(rgb(0xffffff)),
            muted: hsla(0.0, 0.0, 1.0, 0.56),
            faint: hsla(0.0, 0.0, 1.0, 0.42),
            line: hsla(0.0, 0.0, 1.0, 0.18),
            subtle: hsla(0.0, 0.0, 1.0, 0.05),
            line_strong: hsla(0.0, 0.0, 1.0, 0.26),
            sunken: Hsla::from(rgb(0x121212)),
            well: Hsla::from(rgb(0x1f1f1f)),
            selected: hsla(0.0, 0.0, 1.0, 0.10),
            selected_soft: hsla(0.0, 0.0, 1.0, 0.075),
            hover: hsla(0.0, 0.0, 1.0, 0.05),
            accent: Hsla::from(rgb(0x1a88ff)),
            accent_soft: Rgba { r: 26.0 / 255.0, g: 136.0 / 255.0, b: 1.0, a: 0.10 }.into(),
            success: Hsla::from(rgb(0x3fb950)),
            success_soft: Rgba { r: 63.0 / 255.0, g: 185.0 / 255.0, b: 80.0 / 255.0, a: 0.14 }.into(),
            success_bd: Rgba { r: 63.0 / 255.0, g: 185.0 / 255.0, b: 80.0 / 255.0, a: 0.28 }.into(),
            warning: Hsla::from(rgb(0xd29922)),
            warning_soft: Rgba { r: 210.0 / 255.0, g: 153.0 / 255.0, b: 34.0 / 255.0, a: 0.14 }.into(),
            warning_bd: Rgba { r: 210.0 / 255.0, g: 153.0 / 255.0, b: 34.0 / 255.0, a: 0.28 }.into(),
            danger: Hsla::from(rgb(0xf85149)),
            danger_soft: Rgba { r: 248.0 / 255.0, g: 81.0 / 255.0, b: 73.0 / 255.0, a: 0.14 }.into(),
            danger_bd: Rgba { r: 248.0 / 255.0, g: 81.0 / 255.0, b: 73.0 / 255.0, a: 0.28 }.into(),
            user_bubble: Hsla::from(rgb(0x292929)),
            composer_bg: Hsla::from(rgb(0x1f1f1f)),
            composer_line: hsla(0.0, 0.0, 1.0, 0.12),
            send_bg: hsla(0.0, 0.0, 1.0, 0.84),
            send_disabled: hsla(0.0, 0.0, 1.0, 0.10),
            send_icon: Hsla::from(rgb(0x1f1f1f)),
            send_icon_disabled: hsla(0.0, 0.0, 1.0, 0.28),
            scrim: hsla(0.0, 0.0, 0.0, 0.6),
            selected_hover: hsla(0.0, 0.0, 1.0, 0.14),
            panel_tab_selected: hsla(0.0, 0.0, 1.0, 0.18),
            link: Hsla::from(rgb(0x3393ff)),
            chat_scrollbar: hsla(0.0, 0.0, 1.0, 0.10),
            attention: Hsla::from(rgb(0xff9f0a)),
            send_bg_hover: hsla(0.0, 0.0, 1.0, 0.848),
            focus_line: hsla(0.0, 0.0, 1.0, 0.25),
        }
    } else {
        Theme {
            bg: Hsla::from(rgb(0xffffff)),
            sidebar_bg: Hsla::from(rgb(0xf9fbfc)),
            surface: Hsla::from(rgb(0xf5f5f5)),
            raised: Hsla::from(rgb(0xffffff)),
            text: hsla(0.0, 0.0, 0.0, 0.9),
            text_strong: Hsla::from(rgb(0x000000)),
            muted: hsla(0.0, 0.0, 0.0, 0.6),
            faint: hsla(0.0, 0.0, 0.0, 0.45),
            line: hsla(0.0, 0.0, 0.0, 0.20),
            subtle: hsla(0.0, 0.0, 0.0, 0.05),
            line_strong: hsla(0.0, 0.0, 0.0, 0.24),
            sunken: Hsla::from(rgb(0xf5f5f5)),
            well: Hsla::from(rgb(0xf5f5f5)),
            selected: hsla(0.0, 0.0, 0.0, 0.05),
            selected_soft: hsla(0.0, 0.0, 0.0, 0.0375),
            hover: hsla(0.0, 0.0, 0.0, 0.03),
            accent: Hsla::from(rgb(0x1783ff)),
            accent_soft: Hsla::from(rgb(0xe8f3ff)),
            success: Hsla::from(rgb(0x0e7a38)),
            success_soft: Hsla::from(rgb(0xe7f6ee)),
            success_bd: Hsla::from(rgb(0xbfe3cc)),
            warning: Hsla::from(rgb(0xa9610a)),
            warning_soft: Hsla::from(rgb(0xfbf1e0)),
            warning_bd: Hsla::from(rgb(0xf0d9b8)),
            danger: Hsla::from(rgb(0xc0392b)),
            danger_soft: Hsla::from(rgb(0xfbeaea)),
            danger_bd: Hsla::from(rgb(0xf0cccc)),
            user_bubble: Hsla::from(rgb(0xf5f5f5)),
            composer_bg: Hsla::from(rgb(0xffffff)),
            composer_line: hsla(0.0, 0.0, 0.0, 0.13),
            send_bg: hsla(0.0, 0.0, 0.0, 0.9),
            send_disabled: hsla(0.0, 0.0, 0.0, 0.05),
            send_icon: Hsla::from(rgb(0xffffff)),
            send_icon_disabled: hsla(0.0, 0.0, 0.0, 0.27),
            scrim: hsla(0.0, 0.0, 0.0, 0.4),
            selected_hover: hsla(0.0, 0.0, 0.0, 0.08),
            panel_tab_selected: hsla(0.0, 0.0, 0.0, 0.12),
            link: Hsla::from(rgb(0x0a5ad0)),
            chat_scrollbar: hsla(0.0, 0.0, 0.0, 0.108),
            attention: Hsla::from(rgb(0xff9f0a)),
            send_bg_hover: Hsla::from(rgb(0x252525)),
            focus_line: hsla(0.0, 0.0, 0.0, 0.25),
        }
    }
}

