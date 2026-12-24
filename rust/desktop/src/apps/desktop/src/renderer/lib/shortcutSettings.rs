//! Port of `apps/desktop/src/renderer/lib/shortcutSettings.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn normalize_binding(s: &str) -> String {
    let parts: Vec<&str> = s.split('+').collect();
    let Some((key, mods)) = parts.split_last() else {
        return s.to_lowercase();
    };
    let (mut ctrl, mut alt, mut shift, mut other) = (false, false, false, false);
    for m in mods {
        match m.to_lowercase().as_str() {
            "ctrl" | "control" | "mod" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            _ => other = true,
        }
    }
    let mut out: Vec<String> = Vec::new();
    if ctrl {
        out.push("mod".to_string());
    }
    if alt {
        out.push("alt".to_string());
    }
    if shift {
        out.push("shift".to_string());
    }
    if other {
        out.push("other".to_string());
    }
    out.push(key.to_lowercase());
    out.join("+")
}

pub fn is_reserved_binding(binding: &str, action_id: &str) -> bool {
    let norm = normalize_binding(binding);
    // Hard-coded reservations (keymap.ts): steer send and find.
    if norm == "mod+s" || norm == "mod+f" {
        return true;
    }
    if action_id == "closeSessionView" && norm == "mod+w" {
        return false;
    }
    // RESERVED_NATIVE_BINDINGS.windows (keymap.ts).
    const RESERVED_WINDOWS: [&str; 26] = [
        "mod+z",
        "shift+mod+z",
        "mod+x",
        "mod+c",
        "mod+v",
        "mod+a",
        "mod+r",
        "mod+t",
        "mod+l",
        "shift+mod+r",
        "mod+0",
        "mod+-",
        "mod+=",
        "shift+mod+=",
        "mod+plus",
        "shift+mod+plus",
        "mod+w",
        "shift+ctrl+i",
        "f11",
        "alt+f4",
        "shift+mod+v",
        "mod+y",
        "alt+f",
        "alt+e",
        "alt+v",
        "alt+h",
    ];
    RESERVED_WINDOWS
        .iter()
        .any(|r| normalize_binding(r) == norm)
}

pub fn is_valid_custom_ua(s: &str) -> bool {
    // browser-user-agent.ts BrowserCustomUserAgentSchema:
    // 1..=512 chars, no control chars, at least one non-whitespace char.
    if s.is_empty() || s.chars().count() > 512 {
        return false;
    }
    if s.chars().any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f) {
        return false;
    }
    s.chars().any(|c| (c as u32) >= 0x20 && c != ' ' && (c as u32) != 0x7f)
}

pub fn display_binding(binding: &str) -> String {
    let parts: Vec<&str> = binding.split('+').collect();
    let Some((key, mods)) = parts.split_last() else {
        return binding.to_string();
    };
    let (mut gui, mut ctrl, mut alt, mut shift) = (false, false, false, false);
    for m in mods.iter() {
        match m.to_lowercase().as_str() {
            "mod" => gui = true,
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            _ => {}
        }
    }
    let mut out: Vec<String> = Vec::new();
    #[cfg(target_os = "macos")]
    if gui {
        out.push("Cmd".to_string());
    }
    if gui {
        out.push("Ctrl".to_string());
    }
    if ctrl {
        out.push("Ctrl".to_string());
    }
    if alt {
        out.push("Alt".to_string());
    }
    if shift {
        out.push("Shift".to_string());
    }
    let key_disp = match *key {
        " " | "space" => "Space".to_string(),
        "tab" => "Tab".to_string(),
        "enter" => "Enter".to_string(),
        "escape" => "Esc".to_string(),
        other => {
            let mut cs = other.chars();
            match (cs.next(), cs.next()) {
                (Some(f), None) => f.to_ascii_uppercase().to_string(),
                _ => other.to_string(),
            }
        }
    };
    out.push(key_disp);
    out.join("+")
}

pub fn shortcut_binding_validation(binding: &str, action_id: &str) -> Option<&'static str> {
    let parts: Vec<&str> = binding.split('+').collect();
    let (key_part, mods) = parts.split_last()?;
    let key = key_part.to_lowercase();
    let (mut md, mut ctrl, mut alt) = (false, false, false);
    for m in mods.iter() {
        match m.to_lowercase().as_str() {
            "mod" => md = true,
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => {}
            _ => return Some("invalid"),
        }
    }
    let is_fkey = key.len() >= 2
        && key.starts_with('f')
        && key[1..].chars().all(|c| c.is_ascii_digit())
        && (1..=12).contains(&key[1..].parse::<i64>().unwrap_or(0));
    let composer_scope = action_id.starts_with("composer.");
    let valid = if md || ctrl {
        true
    } else if alt {
        true
    } else if composer_scope {
        key == "enter"
    } else {
        is_fkey
    };
    if !valid {
        return Some("invalid");
    }
    let menu_valid = (md || ctrl || alt) && !(alt && (md || ctrl));
    let menu_synced = matches!(
        action_id,
        "openSettings" | "newSession" | "closeSessionView" | "openFolder" | "toggleTerminal"
    );
    if menu_synced && !menu_valid {
        return Some("invalid");
    }
    let os_global = matches!(action_id, "summonApp" | "captureScreenshot");
    if os_global {
        if !menu_valid {
            return Some("notGlobal");
        }
        let expressible = if key.chars().count() != 1 {
            true
        } else {
            key.chars().next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
                || matches!(
                    key.as_str(),
                    "," | "." | "/" | "\\" | ";" | "[" | "]" | "-" | "=" | "`"
                )
        };
        if !expressible {
            return Some("notGlobal");
        }
    }
    None
}

pub static HK_SUMMON_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub static HK_SHOT_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn binding_matches(
    binding: &str,
    key: &str,
    control: bool,
    shift: bool,
    alt: bool,
    platform: bool,
) -> bool {
    let parts: Vec<&str> = binding.split('+').collect();
    let Some((want_key, mods)) = parts.split_last() else {
        return false;
    };
    let (mut want_control, mut want_shift, mut want_alt) = (false, false, false);
    let (mut want_mod, mut want_platform) = (false, false);
    for m in mods {
        match m.to_lowercase().as_str() {
            "ctrl" | "control" => want_control = true,
            "mod" => want_mod = true,
            "cmd" | "meta" | "super" | "platform" => want_platform = true,
            "shift" => want_shift = true,
            "alt" => want_alt = true,
            _ => return false,
        }
    }
    let norm_key = if key == " " { "space" } else { key };
    let control_ok = if want_mod {
        control || platform
    } else if want_platform {
        platform
    } else {
        control == want_control
    };
    let platform_ok = if want_platform {
        platform
    } else if want_mod {
        true
    } else {
        !platform
    };
    control_ok
        && platform_ok
        && want_shift == shift
        && want_alt == alt
        && want_key.eq_ignore_ascii_case(norm_key)
}

pub fn shortcut_defaults() -> Value {
    let rows: [(&str, &str, &str); 24] = [
        ("summonApp", "唤起应用", "shift+mod+space"),
        ("captureScreenshot", "区域截屏", "shift+mod+s"),
        ("newSession", "新建会话", "mod+n"),
        ("closeSessionView", "关闭会话视图", "mod+w"),
        ("searchSessions", "搜索会话", "mod+k"),
        ("archiveSession", "归档会话", "alt+mod+a"),
        ("toggleSideChat", "侧边聊天", "alt+mod+b"),
        ("toggleSidebar", "侧边栏", "mod+b"),
        ("toggleRightPanel", "右侧面板", "shift+mod+b"),
        ("openFolder", "打开文件夹", "mod+o"),
        ("openInDefaultApp", "默认应用打开", "alt+mod+o"),
        ("openSettings", "打开设置", "mod+,"),
        ("toggleTerminal", "终端", "ctrl+`"),
        ("nextPanelTab", "下一个面板", "ctrl+tab"),
        ("previousPanelTab", "上一个面板", "ctrl+shift+tab"),
        ("openDiffTab", "改动面板", "ctrl+shift+g"),
        ("toggleFilesPanel", "文件面板", "shift+mod+e"),
        ("sidebarTabOpen", "侧栏:进行中", "shift+mod+o"),
        ("sidebarTabDone", "侧栏:已完成", "shift+mod+d"),
        ("sidebarTabWorkspaces", "侧栏:项目", "shift+mod+w"),
        ("selectPrevSibling", "上一个会话", "shift+mod+["),
        ("selectNextSibling", "下一个会话", "shift+mod+]"),
        ("composer.send", "发送", "enter"),
        ("composer.newline", "换行", "shift+enter"),
    ];
    let mut obj = serde_json::Map::new();
    for (id, label, binding) in rows {
        obj.insert(
            id.to_string(),
            json!({ "label": label, "binding": binding }),
        );
    }
    Value::Object(obj)
}
