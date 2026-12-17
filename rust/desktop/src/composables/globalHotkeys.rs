// Global hotkeys (apps/desktop/src/main/shell/shortcuts.ts + shared/global-shortcut.ts).

#[cfg(windows)]
fn hk_vk_for_key(key: &str) -> Option<u32> {
    match key {
        "space" => Some(0x20),
        "enter" => Some(0x0D),
        "escape" | "esc" => Some(0x1B),
        "tab" => Some(0x09),
        "backspace" => Some(0x08),
        "delete" | "del" => Some(0x2E),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        "up" => Some(0x26),
        "down" => Some(0x28),
        "left" => Some(0x25),
        "right" => Some(0x27),
        "," => Some(0xBC),
        "." => Some(0xBE),
        "/" => Some(0xBF),
        "\\" => Some(0xDC),
        ";" => Some(0xBA),
        "[" => Some(0xDB),
        "]" => Some(0xDD),
        "-" => Some(0xBD),
        "=" => Some(0xBB),
        "`" => Some(0xC0),
        _ => {
            if key.len() == 1 {
                let c = key.chars().next().unwrap();
                if c.is_ascii_alphanumeric() {
                    return Some(c.to_ascii_uppercase() as u32);
                }
                return None;
            }
            if key.starts_with('f') {
                if let Ok(n) = key[1..].parse::<u32>() {
                    if (1..=12).contains(&n) {
                        return Some(0x70 + n - 1);
                    }
                }
            }
            None
        }
    }
}

#[cfg(windows)]
fn hk_parse_binding(binding: &str) -> Option<(u32, u32)> {
    let mut mods: u32 = 0;
    let mut vk: Option<u32> = None;
    for part in binding.split('+') {
        let p = part.trim().to_ascii_lowercase();
        match p.as_str() {
            "ctrl" | "control" | "mod" => mods |= 0x0002,
            "shift" => mods |= 0x0004,
            "alt" => mods |= 0x0001,
            "meta" | "win" | "super" => mods |= 0x0008,
            "" => return None,
            _ => {
                vk = hk_vk_for_key(&p);
            }
        }
    }
    vk.map(|v| (mods, v))
}

#[cfg(windows)]
fn hk_find_main_window() -> hk_ffi::Hwnd {
    unsafe {
        hk_ffi::FOUND = std::ptr::null_mut();
        hk_ffi::EnumWindows(Some(hk_ffi::enum_cb), 0);
        hk_ffi::FOUND
    }
}

#[cfg(windows)]
fn hk_send_key_combo(mods: u32, vk: u32) {
    unsafe {
        let mut inputs: Vec<hk_ffi::Input> = Vec::new();
        let mut push_key = |code: u32, up: bool, inputs: &mut Vec<hk_ffi::Input>| {
            inputs.push(hk_ffi::Input {
                ty: 1,
                _pad: 0,
                u: hk_ffi::InputUnion {
                    ki: std::mem::ManuallyDrop::new(hk_ffi::KeybdInput {
                        w_vk: code as u16,
                        w_scan: hk_ffi::MapVirtualKeyW(code, 0) as u16,
                        flags: if up { 0x0002 } else { 0 },
                        time: 0,
                        extra: 0,
                    }),
                },
            });
        };
        let mod_keys: Vec<u32> = [
            (0x0002u32, 0x11u32),
            (0x0004, 0x10),
            (0x0001, 0x12),
            (0x0008, 0x5B),
        ]
        .iter()
        .filter(|(m, _)| mods & m != 0)
        .map(|(_, vk)| *vk)
        .collect();
        for mk in &mod_keys {
            push_key(*mk, false, &mut inputs);
        }
        push_key(vk, false, &mut inputs);
        push_key(vk, true, &mut inputs);
        for mk in mod_keys.iter().rev() {
            push_key(*mk, true, &mut inputs);
        }
        hk_ffi::SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<hk_ffi::Input>() as i32,
        );
    }
}

#[cfg(windows)]
fn hk_thread() {
    unsafe {
        let class_name: Vec<u16> = "KimiCodeHotkeyWnd\0"
            .encode_utf16()
            .collect();
        let wc = hk_ffi::WndClassW {
            style: 0,
            lpfn: Some(hk_ffi::DefWindowProcW),
            cb_clsextra: 0,
            cb_wnd_extra: 0,
            hinstance: std::ptr::null_mut(),
            hicon: std::ptr::null_mut(),
            hcursor: std::ptr::null_mut(),
            hbrbackground: std::ptr::null_mut(),
            lpsz_menu_name: std::ptr::null(),
            lpsz_class_name: class_name.as_ptr(),
        };
        if hk_ffi::RegisterClassW(&wc) == 0 {
            return;
        }
        let hwnd_message = (-3isize) as hk_ffi::Hwnd;
        let hwnd = hk_ffi::CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            hwnd_message,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let overrides = read_local_json("shortcut-overrides.json");
        let binding_for = |action: &str, def: &str| -> Option<(u32, u32)> {
            match overrides.get(action) {
                Some(Value::String(s)) => hk_parse_binding(s),
                Some(Value::Null) => None,
                _ => hk_parse_binding(def),
            }
        };
        let mut bound: Vec<(i32, u32, u32, i32)> = Vec::new();
        if let Some((m, v)) = binding_for("summonApp", "shift+mod+space") {
            bound.push((1, m, v, 1));
        }
        if let Some((m, v)) = binding_for("captureScreenshot", "shift+mod+s") {
            bound.push((2, m, v, 2));
        }
        for (id, mods, vk, kind) in &bound {
            let ok = hk_ffi::RegisterHotKey(hwnd, *id, *mods, *vk) != 0;
            match kind {
                1 => HK_SUMMON_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                2 => HK_SHOT_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                _ => {}
            }
        }
        let mut msg: hk_ffi::Msg = std::mem::zeroed();
        let mut last_check = std::time::Instant::now();
        loop {
            let got = hk_ffi::PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, 1);
            if got == 0 {
                std::thread::sleep(std::time::Duration::from_millis(50));
            } else if msg.message == 0x0312 {
                let kind = bound
                    .iter()
                    .find(|(id, _, _, _)| *id as usize == msg.wparam)
                    .map(|b| b.3);
                let main = hk_find_main_window();
                if !main.is_null() {
                    match kind {
                        Some(1) => {
                            if hk_ffi::IsIconic(main) != 0 {
                                hk_ffi::ShowWindow(main, 9);
                            }
                            hk_ffi::ShowWindow(main, 5);
                            hk_ffi::SetForegroundWindow(main);
                        }
                        Some(2) => {
                            hk_ffi::SetForegroundWindow(main);
                            std::thread::sleep(std::time::Duration::from_millis(120));
                            if let Some((_, m, v, _)) =
                                bound.iter().find(|b| b.3 == 2)
                            {
                                let (m, v) = (*m, *v);
                                hk_send_key_combo(m, v);
                            }
                        }
                        _ => {}
                    }
                }
            }
            if last_check.elapsed() >= std::time::Duration::from_secs(1) {
                last_check = std::time::Instant::now();
                let cur = read_local_json("shortcut-overrides.json");
                let bf = |action: &str, def: &str| -> Option<(u32, u32)> {
                    match cur.get(action) {
                        Some(Value::String(s)) => hk_parse_binding(s),
                        Some(Value::Null) => None,
                        _ => hk_parse_binding(def),
                    }
                };
                let mut new_bound: Vec<(i32, u32, u32, i32)> = Vec::new();
                if let Some((m, v)) = bf("summonApp", "shift+mod+space") {
                    new_bound.push((1, m, v, 1));
                }
                if let Some((m, v)) = bf("captureScreenshot", "shift+mod+s") {
                    new_bound.push((2, m, v, 2));
                }
                if new_bound != bound {
                    for (id, _, _, _) in &bound {
                        hk_ffi::UnregisterHotKey(hwnd, *id);
                    }
                    bound = new_bound;
                    for (id, mods, vk, kind) in &bound {
                        let ok = hk_ffi::RegisterHotKey(hwnd, *id, *mods, *vk) != 0;
                        match kind {
                            1 => HK_SUMMON_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                            2 => HK_SHOT_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
fn spawn_global_hotkeys_once() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(hk_thread);
    });
}

fn normalize_binding(s: &str) -> String {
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

fn is_reserved_binding(binding: &str, action_id: &str) -> bool {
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

fn display_binding(binding: &str) -> String {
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
    #[allow(unused_mut)]
    let mut out: Vec<String> = Vec::new();
    #[cfg(target_os = "macos")]
    if gui {
        out.push("Cmd".to_string());
    }
    #[cfg(not(target_os = "macos"))]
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

fn shortcut_binding_validation(binding: &str, action_id: &str) -> Option<&'static str> {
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

static HK_SUMMON_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

static HK_SHOT_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn binding_matches(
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

fn shortcut_defaults() -> Value {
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

fn fetch_settings_section(
    http: &Http,
    section: &str,
    current_session: &Option<String>,
) -> Result<Value, String> {
    if let Some(pid) = section.strip_prefix("provider_detail:") {
        return http.request(
            "GET",
            &format!("/api/v1/providers/{}", url_escape_segment(pid)),
            None,
        );
    }
    Ok(match section {
        "account" => json!({
            "userinfo": req_or_error(http, "GET", "/api/v1/oauth/userinfo"),
            "usage": req_or_error(http, "GET", "/api/v1/oauth/usage"),
            "workspaces": req_or_error(http, "GET", "/api/v1/oauth/workspaces"),
            "login": req_or_error(http, "GET", "/api/v1/oauth/login"),
            "auth": req_or_error(http, "GET", "/api/v1/auth"),
            "region": req_or_error(http, "GET", "/api/v1/oauth/region"),
        }),
        "providers" => json!({
            "providers": req_or_error(http, "GET", "/api/v1/providers"),
            "catalog": req_or_error(http, "GET", "/api/v1/catalog/providers"),
            "config": req_or_error(http, "GET", "/api/v1/config"),
            "models": req_or_error(http, "GET", "/api/v1/models"),
        }),
        "mcp" => json!({
            "servers": req_or_error(http, "GET", "/api/v1/mcp/servers"),
            "auth_statuses": req_or_error(http, "GET", "/api/v1/mcp/auth-statuses?verify=false"),
        }),
        "plugins" => json!({
            "plugins": req_or_error(http, "GET", "/api/v1/plugins"),
            "marketplace": req_or_error(http, "GET", "/api/v1/plugins/marketplace"),
            "commands": req_or_error(http, "GET", "/api/v1/plugins/commands"),
        }),
        "worktrees" => json!({
            "list": req_or_error(http, "GET", "/api/v1/worktrees"),
        }),
        "general" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h3 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/locale"));
            json!({
                "config": h1.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "meta": h2.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "locale": h3.join().unwrap_or_else(|_| json!({ "error": "locale fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
                "endpoint": http.addr.clone(),
            })
        }),
        "agent" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/models"));
            let h3 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/tools/catalog"));
            let h4 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/fs:home"));
            let h5 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/hosts"));
            json!({
                "config": h1.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "models": h2.join().unwrap_or_else(|_| json!({ "error": "models fetch panicked" })),
                "tools": h3.join().unwrap_or_else(|_| json!({ "error": "tools fetch panicked" })),
                "home": h4.join().unwrap_or_else(|_| json!({ "error": "home fetch panicked" })),
                "hosts": h5.join().unwrap_or_else(|_| json!({ "error": "hosts fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
            })
        }),
        "advanced" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            json!({
                "meta": h1.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "config": h2.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
                "endpoint": http.addr.clone(),
            })
        }),
        "lab" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            json!({
                "meta": h1.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "config": h2.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
            })
        }),
        "archived" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| {
                let mut all_items: Vec<Value> = Vec::new();
                let mut page_token: Option<String> = None;
                for _ in 0..10 {
                    let path = match &page_token {
                        Some(t) => format!(
                            "/api/v1/sessions?archived=true&page_size=100&hosts=include&page_token={}",
                            url_escape_segment(t)
                        ),
                        None => "/api/v1/sessions?archived=true&page_size=100&hosts=include".to_string(),
                    };
                    let page = req_or_error(http, "GET", &path);
                    let Some(items) = page.get("items").and_then(Value::as_array) else {
                        break;
                    };
                    all_items.extend(items.iter().cloned());
                    page_token = page
                        .get("next_page_token")
                        .and_then(Value::as_str)
                        .filter(|x| !x.is_empty())
                        .map(|x| x.to_string());
                    if page_token.is_none() {
                        break;
                    }
                }
                Value::Array(all_items)
            });
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/workspaces"));
            json!({
                "items": h1.join().unwrap_or_else(|_| json!({ "error": "archived fetch panicked" })),
                "workspaces": h2.join().unwrap_or_else(|_| json!({ "items": [] })),
            })
        }),
        "sessionAdmin" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| {
                let mut all_items: Vec<Value> = Vec::new();
                let mut page_token: Option<String> = None;
                for _ in 0..10 {
                    let path = match &page_token {
                        Some(t) => format!(
                            "/api/v1/sessions?archived=all&page_size=100&hosts=include&page_token={}",
                            url_escape_segment(t)
                        ),
                        None => "/api/v1/sessions?archived=all&page_size=100&hosts=include".to_string(),
                    };
                    let page = req_or_error(http, "GET", &path);
                    let Some(items) = page.get("items").and_then(Value::as_array) else {
                        break;
                    };
                    all_items.extend(items.iter().cloned());
                    page_token = page
                        .get("next_page_token")
                        .and_then(Value::as_str)
                        .filter(|x| !x.is_empty())
                        .map(|x| x.to_string());
                    if page_token.is_none() {
                        break;
                    }
                }
                Value::Array(all_items)
            });
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/workspaces"));
            json!({
                "items": h1.join().unwrap_or_else(|_| json!({ "error": "sessionAdmin fetch panicked" })),
                "workspaces": h2.join().unwrap_or_else(|_| json!({ "items": [] })),
            })
        }),
        "browser" => {
            let electron_state = electron_ui_state_path()
                .and_then(|path| std::fs::read_to_string(path).ok())
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .unwrap_or_else(|| json!({}));
            let history_raw = electron_state
                .get("browserHistory")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let downloads_raw = electron_state
                .get("browserDownloads")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let records = json!({
                "history": bounded_browser_records(&history_raw, true),
                "downloads": bounded_browser_records(&downloads_raw, false),
            });
            let mut local = read_local_json("browser-prefs.json");
            if let Some(obj) = local.as_object_mut() {
                let mut put = |lk: &str, value: Value, obj: &mut serde_json::Map<String, Value>| {
                    if !obj.contains_key(lk) {
                        obj.insert(lk.to_string(), value);
                    }
                };
                if let Some(v) = electron_state.get("browserAgentControl") {
                    let value = Value::Bool(v.as_bool() != Some(false));
                    put("agentControl", value, obj);
                }
                if let Some(v) = electron_state.get("browserSubagentControl") {
                    let value = Value::Bool(v.as_bool() == Some(true));
                    put("subagentControl", value, obj);
                }
                if let Some(v) = electron_state.get("browserAgentLocalFiles") {
                    let value = Value::Bool(v.as_bool() == Some(true));
                    put("agentLocalFiles", value, obj);
                }
                if let Some(v) = electron_state.get("browserSearchEngine") {
                    let engine = match v.as_str() {
                        Some(s) if ["google", "bing", "duckduckgo", "baidu"].contains(&s) => s,
                        _ => "google",
                    };
                    put("searchEngine", Value::String(engine.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserAutoplay") {
                    let value = if v.as_str() == Some("allow") { "allow" } else { "block" };
                    put("autoplay", Value::String(value.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserSound") {
                    let value = if v.as_str() == Some("on") { "on" } else { "muted" };
                    put("sound", Value::String(value.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserAskWhereToSave") {
                    let value = Value::Bool(v.as_bool() != Some(false));
                    put("askWhereToSave", value, obj);
                }
                if let Some(v) = electron_state.get("browserDefaultZoomFactor") {
                    let zoom = match v.as_f64() {
                        Some(z) if z.is_finite() && (0.5..=2.0).contains(&z) => z,
                        _ => 1.0,
                    };
                    put("defaultZoomFactor", json!(zoom), obj);
                }
                if let Some(v) = electron_state.get("browserCustomUserAgent") {
                    let value = match v.as_str() {
                        Some(s) if is_valid_custom_ua(s) => Value::String(s.to_string()),
                        _ => Value::Null,
                    };
                    put("customUserAgent", value, obj);
                }
                if let Some(v) = electron_state.get("browserUserAgentPresets") {
                    let mut presets: Vec<Value> = Vec::new();
                    let mut seen: Vec<String> = Vec::new();
                    if let Some(arr) = v.as_array() {
                        for entry in arr {
                            if presets.len() >= 20 {
                                break;
                            }
                            let Some(entry_obj) = entry.as_object() else {
                                continue;
                            };
                            let valid_name = entry_obj
                                .get("name")
                                .and_then(Value::as_str)
                                .filter(|name| {
                                    let count = name.chars().count();
                                    count >= 1
                                        && count <= 60
                                        && !name.chars().any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f)
                                        && name.chars().next().map(|c| c > ' ').unwrap_or(false)
                                        && name.chars().last().map(|c| c > ' ').unwrap_or(false)
                                });
                            let (Some(name), Some(ua)) = (
                                valid_name,
                                entry_obj
                                    .get("value")
                                    .and_then(Value::as_str)
                                    .filter(|s| is_valid_custom_ua(s)),
                            ) else {
                                continue;
                            };
                            let key = name.trim().to_lowercase();
                            if seen.contains(&key) {
                                continue;
                            }
                            seen.push(key);
                            presets.push(json!({ "name": name, "value": ua }));
                        }
                    }
                    put("userAgentPresets", Value::Array(presets), obj);
                }
                if let Some(v) = electron_state.get("browserAgentDownloadDirectory") {
                    if let Some(dir) = v
                        .as_str()
                        .filter(|s| !s.is_empty() && s.chars().count() <= 4096)
                    {
                        put("agentDownloadDirectory", Value::String(dir.to_string()), obj);
                    }
                }
                if let Some(v) = electron_state.get("browserAgentDownloadLimitBytes") {
                    if v.is_null() {
                        put("agentDownloadLimitBytes", Value::Null, obj);
                    } else if let Some(n) = v.as_u64().filter(|n| *n >= 1 && *n <= 9_007_199_254_740_991) {
                        put("agentDownloadLimitBytes", json!(n), obj);
                    }
                }
            }
            json!({ "local": local, "records": records })
        }
        "shortcuts" => json!({
            "defaults": shortcut_defaults(),
            "overrides": read_local_json("shortcut-overrides.json"),
        }),
        "skills" => match current_session {
            Some(sid) => req_or_error(http, "GET", &format!("/api/v1/sessions/{sid}/skills")),
            None => json!({ "error": "未选择会话" }),
        },
        "workspaces" => req_or_error(http, "GET", "/api/v1/workspaces"),
        "hosts" => json!({
            "hosts": req_or_error(http, "GET", "/api/v1/hosts"),
            "ssh_hosts": req_or_error(http, "GET", "/api/v1/hosts:ssh-hosts"),
        }),
        "remote" => json!({
            "status": req_or_error(http, "GET", "/api/v1/remote-control"),
            "devices": req_or_error(http, "GET", "/api/v1/remote-control/devices"),
        }),
        "capabilities" => req_or_error(http, "GET", "/api/v1/capabilities"),
        "tools" => req_or_error(http, "GET", "/api/v1/tools/catalog"),
        "config" => req_or_error(http, "GET", "/api/v1/config"),
        "locale" => req_or_error(http, "GET", "/api/v1/locale"),
        "superagent" => std::thread::scope(|scope| {
            let handles: Vec<(&'static str, std::thread::ScopedJoinHandle<'_, Value>)> = [
                ("status", "/api/v1/superagent/status"),
                ("policy", "/api/v1/superagent/policy"),
                ("tickets", "/api/v1/superagent/tickets"),
                ("spaces", "/api/v1/superagent/spaces"),
                ("sources", "/api/v1/superagent/sources"),
                ("evaluations", "/api/v1/superagent/evaluations?limit=20"),
                ("health", "/api/v1/superagent/health"),
            ]
            .iter()
            .map(|(key, path)| {
                let http_ref = http;
                (
                    *key,
                    scope.spawn(move || req_or_error(http_ref, "GET", path)),
                )
            })
            .collect();
            let mut obj = serde_json::Map::new();
            for (key, handle) in handles {
                let value = handle.join().unwrap_or_else(|_| json!({ "error": "fetch thread panicked" }));
                obj.insert(key.to_string(), value);
            }
            Value::Object(obj)
        }),
        "health" => match http.request("GET", "/api/v1/healthz", None) {
            Ok(_) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e }),
        },
        other => return Err(tr_fmt_named(initial_locale(), "未知设置分区: {other}", &[("other", (other).to_string())])),
    })
}
#[cfg(windows)]
fn hk_vk_for_key(key: &str) -> Option<u32> {
    match key {
        "space" => Some(0x20),
        "enter" => Some(0x0D),
        "escape" | "esc" => Some(0x1B),
        "tab" => Some(0x09),
        "backspace" => Some(0x08),
        "delete" | "del" => Some(0x2E),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        "up" => Some(0x26),
        "down" => Some(0x28),
        "left" => Some(0x25),
        "right" => Some(0x27),
        "," => Some(0xBC),
        "." => Some(0xBE),
        "/" => Some(0xBF),
        "\\" => Some(0xDC),
        ";" => Some(0xBA),
        "[" => Some(0xDB),
        "]" => Some(0xDD),
        "-" => Some(0xBD),
        "=" => Some(0xBB),
        "`" => Some(0xC0),
        _ => {
            if key.len() == 1 {
                let c = key.chars().next().unwrap();
                if c.is_ascii_alphanumeric() {
                    return Some(c.to_ascii_uppercase() as u32);
                }
                return None;
            }
            if key.starts_with('f') {
                if let Ok(n) = key[1..].parse::<u32>() {
                    if (1..=12).contains(&n) {
                        return Some(0x70 + n - 1);
                    }
                }
            }
            None
        }
    }
}

#[cfg(windows)]
fn hk_parse_binding(binding: &str) -> Option<(u32, u32)> {
    let mut mods: u32 = 0;
    let mut vk: Option<u32> = None;
    for part in binding.split('+') {
        let p = part.trim().to_ascii_lowercase();
        match p.as_str() {
            "ctrl" | "control" | "mod" => mods |= 0x0002,
            "shift" => mods |= 0x0004,
            "alt" => mods |= 0x0001,
            "meta" | "win" | "super" => mods |= 0x0008,
            "" => return None,
            _ => {
                vk = hk_vk_for_key(&p);
            }
        }
    }
    vk.map(|v| (mods, v))
}

#[cfg(windows)]
fn hk_find_main_window() -> hk_ffi::Hwnd {
    unsafe {
        hk_ffi::FOUND = std::ptr::null_mut();
        hk_ffi::EnumWindows(Some(hk_ffi::enum_cb), 0);
        hk_ffi::FOUND
    }
}

#[cfg(windows)]
fn hk_send_key_combo(mods: u32, vk: u32) {
    unsafe {
        let mut inputs: Vec<hk_ffi::Input> = Vec::new();
        let mut push_key = |code: u32, up: bool, inputs: &mut Vec<hk_ffi::Input>| {
            inputs.push(hk_ffi::Input {
                ty: 1,
                _pad: 0,
                u: hk_ffi::InputUnion {
                    ki: std::mem::ManuallyDrop::new(hk_ffi::KeybdInput {
                        w_vk: code as u16,
                        w_scan: hk_ffi::MapVirtualKeyW(code, 0) as u16,
                        flags: if up { 0x0002 } else { 0 },
                        time: 0,
                        extra: 0,
                    }),
                },
            });
        };
        let mod_keys: Vec<u32> = [
            (0x0002u32, 0x11u32),
            (0x0004, 0x10),
            (0x0001, 0x12),
            (0x0008, 0x5B),
        ]
        .iter()
        .filter(|(m, _)| mods & m != 0)
        .map(|(_, vk)| *vk)
        .collect();
        for mk in &mod_keys {
            push_key(*mk, false, &mut inputs);
        }
        push_key(vk, false, &mut inputs);
        push_key(vk, true, &mut inputs);
        for mk in mod_keys.iter().rev() {
            push_key(*mk, true, &mut inputs);
        }
        hk_ffi::SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<hk_ffi::Input>() as i32,
        );
    }
}

#[cfg(windows)]
fn hk_thread() {
    unsafe {
        let class_name: Vec<u16> = "KimiCodeHotkeyWnd\0"
            .encode_utf16()
            .collect();
        let wc = hk_ffi::WndClassW {
            style: 0,
            lpfn: Some(hk_ffi::DefWindowProcW),
            cb_clsextra: 0,
            cb_wnd_extra: 0,
            hinstance: std::ptr::null_mut(),
            hicon: std::ptr::null_mut(),
            hcursor: std::ptr::null_mut(),
            hbrbackground: std::ptr::null_mut(),
            lpsz_menu_name: std::ptr::null(),
            lpsz_class_name: class_name.as_ptr(),
        };
        if hk_ffi::RegisterClassW(&wc) == 0 {
            return;
        }
        let hwnd_message = (-3isize) as hk_ffi::Hwnd;
        let hwnd = hk_ffi::CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            hwnd_message,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let overrides = read_local_json("shortcut-overrides.json");
        let binding_for = |action: &str, def: &str| -> Option<(u32, u32)> {
            match overrides.get(action) {
                Some(Value::String(s)) => hk_parse_binding(s),
                Some(Value::Null) => None,
                _ => hk_parse_binding(def),
            }
        };
        let mut bound: Vec<(i32, u32, u32, i32)> = Vec::new();
        if let Some((m, v)) = binding_for("summonApp", "shift+mod+space") {
            bound.push((1, m, v, 1));
        }
        if let Some((m, v)) = binding_for("captureScreenshot", "shift+mod+s") {
            bound.push((2, m, v, 2));
        }
        for (id, mods, vk, kind) in &bound {
            let ok = hk_ffi::RegisterHotKey(hwnd, *id, *mods, *vk) != 0;
            match kind {
                1 => HK_SUMMON_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                2 => HK_SHOT_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                _ => {}
            }
        }
        let mut msg: hk_ffi::Msg = std::mem::zeroed();
        let mut last_check = std::time::Instant::now();
        loop {
            let got = hk_ffi::PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, 1);
            if got == 0 {
                std::thread::sleep(std::time::Duration::from_millis(50));
            } else if msg.message == 0x0312 {
                let kind = bound
                    .iter()
                    .find(|(id, _, _, _)| *id as usize == msg.wparam)
                    .map(|b| b.3);
                let main = hk_find_main_window();
                if !main.is_null() {
                    match kind {
                        Some(1) => {
                            if hk_ffi::IsIconic(main) != 0 {
                                hk_ffi::ShowWindow(main, 9);
                            }
                            hk_ffi::ShowWindow(main, 5);
                            hk_ffi::SetForegroundWindow(main);
                        }
                        Some(2) => {
                            hk_ffi::SetForegroundWindow(main);
                            std::thread::sleep(std::time::Duration::from_millis(120));
                            if let Some((_, m, v, _)) =
                                bound.iter().find(|b| b.3 == 2)
                            {
                                let (m, v) = (*m, *v);
                                hk_send_key_combo(m, v);
                            }
                        }
                        _ => {}
                    }
                }
            }
            if last_check.elapsed() >= std::time::Duration::from_secs(1) {
                last_check = std::time::Instant::now();
                let cur = read_local_json("shortcut-overrides.json");
                let bf = |action: &str, def: &str| -> Option<(u32, u32)> {
                    match cur.get(action) {
                        Some(Value::String(s)) => hk_parse_binding(s),
                        Some(Value::Null) => None,
                        _ => hk_parse_binding(def),
                    }
                };
                let mut new_bound: Vec<(i32, u32, u32, i32)> = Vec::new();
                if let Some((m, v)) = bf("summonApp", "shift+mod+space") {
                    new_bound.push((1, m, v, 1));
                }
                if let Some((m, v)) = bf("captureScreenshot", "shift+mod+s") {
                    new_bound.push((2, m, v, 2));
                }
                if new_bound != bound {
                    for (id, _, _, _) in &bound {
                        hk_ffi::UnregisterHotKey(hwnd, *id);
                    }
                    bound = new_bound;
                    for (id, mods, vk, kind) in &bound {
                        let ok = hk_ffi::RegisterHotKey(hwnd, *id, *mods, *vk) != 0;
                        match kind {
                            1 => HK_SUMMON_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                            2 => HK_SHOT_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
fn spawn_global_hotkeys_once() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(hk_thread);
    });
}

fn normalize_binding(s: &str) -> String {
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

fn is_reserved_binding(binding: &str, action_id: &str) -> bool {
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

fn display_binding(binding: &str) -> String {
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
    #[allow(unused_mut)]
    let mut out: Vec<String> = Vec::new();
    #[cfg(target_os = "macos")]
    if gui {
        out.push("Cmd".to_string());
    }
    #[cfg(not(target_os = "macos"))]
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

fn shortcut_binding_validation(binding: &str, action_id: &str) -> Option<&'static str> {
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

static HK_SUMMON_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

static HK_SHOT_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn binding_matches(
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

fn shortcut_defaults() -> Value {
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

fn fetch_settings_section(
    http: &Http,
    section: &str,
    current_session: &Option<String>,
) -> Result<Value, String> {
    if let Some(pid) = section.strip_prefix("provider_detail:") {
        return http.request(
            "GET",
            &format!("/api/v1/providers/{}", url_escape_segment(pid)),
            None,
        );
    }
    Ok(match section {
        "account" => json!({
            "userinfo": req_or_error(http, "GET", "/api/v1/oauth/userinfo"),
            "usage": req_or_error(http, "GET", "/api/v1/oauth/usage"),
            "workspaces": req_or_error(http, "GET", "/api/v1/oauth/workspaces"),
            "login": req_or_error(http, "GET", "/api/v1/oauth/login"),
            "auth": req_or_error(http, "GET", "/api/v1/auth"),
            "region": req_or_error(http, "GET", "/api/v1/oauth/region"),
        }),
        "providers" => json!({
            "providers": req_or_error(http, "GET", "/api/v1/providers"),
            "catalog": req_or_error(http, "GET", "/api/v1/catalog/providers"),
            "config": req_or_error(http, "GET", "/api/v1/config"),
            "models": req_or_error(http, "GET", "/api/v1/models"),
        }),
        "mcp" => json!({
            "servers": req_or_error(http, "GET", "/api/v1/mcp/servers"),
            "auth_statuses": req_or_error(http, "GET", "/api/v1/mcp/auth-statuses?verify=false"),
        }),
        "plugins" => json!({
            "plugins": req_or_error(http, "GET", "/api/v1/plugins"),
            "marketplace": req_or_error(http, "GET", "/api/v1/plugins/marketplace"),
            "commands": req_or_error(http, "GET", "/api/v1/plugins/commands"),
        }),
        "worktrees" => json!({
            "list": req_or_error(http, "GET", "/api/v1/worktrees"),
        }),
        "general" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h3 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/locale"));
            json!({
                "config": h1.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "meta": h2.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "locale": h3.join().unwrap_or_else(|_| json!({ "error": "locale fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
                "endpoint": http.addr.clone(),
            })
        }),
        "agent" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/models"));
            let h3 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/tools/catalog"));
            let h4 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/fs:home"));
            let h5 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/hosts"));
            json!({
                "config": h1.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "models": h2.join().unwrap_or_else(|_| json!({ "error": "models fetch panicked" })),
                "tools": h3.join().unwrap_or_else(|_| json!({ "error": "tools fetch panicked" })),
                "home": h4.join().unwrap_or_else(|_| json!({ "error": "home fetch panicked" })),
                "hosts": h5.join().unwrap_or_else(|_| json!({ "error": "hosts fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
            })
        }),
        "advanced" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            json!({
                "meta": h1.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "config": h2.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
                "endpoint": http.addr.clone(),
            })
        }),
        "lab" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            json!({
                "meta": h1.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "config": h2.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
            })
        }),
        "archived" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| {
                let mut all_items: Vec<Value> = Vec::new();
                let mut page_token: Option<String> = None;
                for _ in 0..10 {
                    let path = match &page_token {
                        Some(t) => format!(
                            "/api/v1/sessions?archived=true&page_size=100&hosts=include&page_token={}",
                            url_escape_segment(t)
                        ),
                        None => "/api/v1/sessions?archived=true&page_size=100&hosts=include".to_string(),
                    };
                    let page = req_or_error(http, "GET", &path);
                    let Some(items) = page.get("items").and_then(Value::as_array) else {
                        break;
                    };
                    all_items.extend(items.iter().cloned());
                    page_token = page
                        .get("next_page_token")
                        .and_then(Value::as_str)
                        .filter(|x| !x.is_empty())
                        .map(|x| x.to_string());
                    if page_token.is_none() {
                        break;
                    }
                }
                Value::Array(all_items)
            });
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/workspaces"));
            json!({
                "items": h1.join().unwrap_or_else(|_| json!({ "error": "archived fetch panicked" })),
                "workspaces": h2.join().unwrap_or_else(|_| json!({ "items": [] })),
            })
        }),
        "sessionAdmin" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| {
                let mut all_items: Vec<Value> = Vec::new();
                let mut page_token: Option<String> = None;
                for _ in 0..10 {
                    let path = match &page_token {
                        Some(t) => format!(
                            "/api/v1/sessions?archived=all&page_size=100&hosts=include&page_token={}",
                            url_escape_segment(t)
                        ),
                        None => "/api/v1/sessions?archived=all&page_size=100&hosts=include".to_string(),
                    };
                    let page = req_or_error(http, "GET", &path);
                    let Some(items) = page.get("items").and_then(Value::as_array) else {
                        break;
                    };
                    all_items.extend(items.iter().cloned());
                    page_token = page
                        .get("next_page_token")
                        .and_then(Value::as_str)
                        .filter(|x| !x.is_empty())
                        .map(|x| x.to_string());
                    if page_token.is_none() {
                        break;
                    }
                }
                Value::Array(all_items)
            });
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/workspaces"));
            json!({
                "items": h1.join().unwrap_or_else(|_| json!({ "error": "sessionAdmin fetch panicked" })),
                "workspaces": h2.join().unwrap_or_else(|_| json!({ "items": [] })),
            })
        }),
        "browser" => {
            let electron_state = electron_ui_state_path()
                .and_then(|path| std::fs::read_to_string(path).ok())
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .unwrap_or_else(|| json!({}));
            let history_raw = electron_state
                .get("browserHistory")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let downloads_raw = electron_state
                .get("browserDownloads")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let records = json!({
                "history": bounded_browser_records(&history_raw, true),
                "downloads": bounded_browser_records(&downloads_raw, false),
            });
            let mut local = read_local_json("browser-prefs.json");
            if let Some(obj) = local.as_object_mut() {
                let mut put = |lk: &str, value: Value, obj: &mut serde_json::Map<String, Value>| {
                    if !obj.contains_key(lk) {
                        obj.insert(lk.to_string(), value);
                    }
                };
                if let Some(v) = electron_state.get("browserAgentControl") {
                    let value = Value::Bool(v.as_bool() != Some(false));
                    put("agentControl", value, obj);
                }
                if let Some(v) = electron_state.get("browserSubagentControl") {
                    let value = Value::Bool(v.as_bool() == Some(true));
                    put("subagentControl", value, obj);
                }
                if let Some(v) = electron_state.get("browserAgentLocalFiles") {
                    let value = Value::Bool(v.as_bool() == Some(true));
                    put("agentLocalFiles", value, obj);
                }
                if let Some(v) = electron_state.get("browserSearchEngine") {
                    let engine = match v.as_str() {
                        Some(s) if ["google", "bing", "duckduckgo", "baidu"].contains(&s) => s,
                        _ => "google",
                    };
                    put("searchEngine", Value::String(engine.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserAutoplay") {
                    let value = if v.as_str() == Some("allow") { "allow" } else { "block" };
                    put("autoplay", Value::String(value.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserSound") {
                    let value = if v.as_str() == Some("on") { "on" } else { "muted" };
                    put("sound", Value::String(value.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserAskWhereToSave") {
                    let value = Value::Bool(v.as_bool() != Some(false));
                    put("askWhereToSave", value, obj);
                }
                if let Some(v) = electron_state.get("browserDefaultZoomFactor") {
                    let zoom = match v.as_f64() {
                        Some(z) if z.is_finite() && (0.5..=2.0).contains(&z) => z,
                        _ => 1.0,
                    };
                    put("defaultZoomFactor", json!(zoom), obj);
                }
                if let Some(v) = electron_state.get("browserCustomUserAgent") {
                    let value = match v.as_str() {
                        Some(s) if is_valid_custom_ua(s) => Value::String(s.to_string()),
                        _ => Value::Null,
                    };
                    put("customUserAgent", value, obj);
                }
                if let Some(v) = electron_state.get("browserUserAgentPresets") {
                    let mut presets: Vec<Value> = Vec::new();
                    let mut seen: Vec<String> = Vec::new();
                    if let Some(arr) = v.as_array() {
                        for entry in arr {
                            if presets.len() >= 20 {
                                break;
                            }
                            let Some(entry_obj) = entry.as_object() else {
                                continue;
                            };
                            let valid_name = entry_obj
                                .get("name")
                                .and_then(Value::as_str)
                                .filter(|name| {
                                    let count = name.chars().count();
                                    count >= 1
                                        && count <= 60
                                        && !name.chars().any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f)
                                        && name.chars().next().map(|c| c > ' ').unwrap_or(false)
                                        && name.chars().last().map(|c| c > ' ').unwrap_or(false)
                                });
                            let (Some(name), Some(ua)) = (
                                valid_name,
                                entry_obj
                                    .get("value")
                                    .and_then(Value::as_str)
                                    .filter(|s| is_valid_custom_ua(s)),
                            ) else {
                                continue;
                            };
                            let key = name.trim().to_lowercase();
                            if seen.contains(&key) {
                                continue;
                            }
                            seen.push(key);
                            presets.push(json!({ "name": name, "value": ua }));
                        }
                    }
                    put("userAgentPresets", Value::Array(presets), obj);
                }
                if let Some(v) = electron_state.get("browserAgentDownloadDirectory") {
                    if let Some(dir) = v
                        .as_str()
                        .filter(|s| !s.is_empty() && s.chars().count() <= 4096)
                    {
                        put("agentDownloadDirectory", Value::String(dir.to_string()), obj);
                    }
                }
                if let Some(v) = electron_state.get("browserAgentDownloadLimitBytes") {
                    if v.is_null() {
                        put("agentDownloadLimitBytes", Value::Null, obj);
                    } else if let Some(n) = v.as_u64().filter(|n| *n >= 1 && *n <= 9_007_199_254_740_991) {
                        put("agentDownloadLimitBytes", json!(n), obj);
                    }
                }
            }
            json!({ "local": local, "records": records })
        }
        "shortcuts" => json!({
            "defaults": shortcut_defaults(),
            "overrides": read_local_json("shortcut-overrides.json"),
        }),
        "skills" => match current_session {
            Some(sid) => req_or_error(http, "GET", &format!("/api/v1/sessions/{sid}/skills")),
            None => json!({ "error": "未选择会话" }),
        },
        "workspaces" => req_or_error(http, "GET", "/api/v1/workspaces"),
        "hosts" => json!({
            "hosts": req_or_error(http, "GET", "/api/v1/hosts"),
            "ssh_hosts": req_or_error(http, "GET", "/api/v1/hosts:ssh-hosts"),
        }),
        "remote" => json!({
            "status": req_or_error(http, "GET", "/api/v1/remote-control"),
            "devices": req_or_error(http, "GET", "/api/v1/remote-control/devices"),
        }),
        "capabilities" => req_or_error(http, "GET", "/api/v1/capabilities"),
        "tools" => req_or_error(http, "GET", "/api/v1/tools/catalog"),
        "config" => req_or_error(http, "GET", "/api/v1/config"),
        "locale" => req_or_error(http, "GET", "/api/v1/locale"),
        "superagent" => std::thread::scope(|scope| {
            let handles: Vec<(&'static str, std::thread::ScopedJoinHandle<'_, Value>)> = [
                ("status", "/api/v1/superagent/status"),
                ("policy", "/api/v1/superagent/policy"),
                ("tickets", "/api/v1/superagent/tickets"),
                ("spaces", "/api/v1/superagent/spaces"),
                ("sources", "/api/v1/superagent/sources"),
                ("evaluations", "/api/v1/superagent/evaluations?limit=20"),
                ("health", "/api/v1/superagent/health"),
            ]
            .iter()
            .map(|(key, path)| {
                let http_ref = http;
                (
                    *key,
                    scope.spawn(move || req_or_error(http_ref, "GET", path)),
                )
            })
            .collect();
            let mut obj = serde_json::Map::new();
            for (key, handle) in handles {
                let value = handle.join().unwrap_or_else(|_| json!({ "error": "fetch thread panicked" }));
                obj.insert(key.to_string(), value);
            }
            Value::Object(obj)
        }),
        "health" => match http.request("GET", "/api/v1/healthz", None) {
            Ok(_) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e }),
        },
        other => return Err(tr_fmt_named(initial_locale(), "未知设置分区: {other}", &[("other", (other).to_string())])),
    })
}
#[cfg(windows)]
fn hk_vk_for_key(key: &str) -> Option<u32> {
    match key {
        "space" => Some(0x20),
        "enter" => Some(0x0D),
        "escape" | "esc" => Some(0x1B),
        "tab" => Some(0x09),
        "backspace" => Some(0x08),
        "delete" | "del" => Some(0x2E),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        "up" => Some(0x26),
        "down" => Some(0x28),
        "left" => Some(0x25),
        "right" => Some(0x27),
        "," => Some(0xBC),
        "." => Some(0xBE),
        "/" => Some(0xBF),
        "\\" => Some(0xDC),
        ";" => Some(0xBA),
        "[" => Some(0xDB),
        "]" => Some(0xDD),
        "-" => Some(0xBD),
        "=" => Some(0xBB),
        "`" => Some(0xC0),
        _ => {
            if key.len() == 1 {
                let c = key.chars().next().unwrap();
                if c.is_ascii_alphanumeric() {
                    return Some(c.to_ascii_uppercase() as u32);
                }
                return None;
            }
            if key.starts_with('f') {
                if let Ok(n) = key[1..].parse::<u32>() {
                    if (1..=12).contains(&n) {
                        return Some(0x70 + n - 1);
                    }
                }
            }
            None
        }
    }
}

#[cfg(windows)]
fn hk_parse_binding(binding: &str) -> Option<(u32, u32)> {
    let mut mods: u32 = 0;
    let mut vk: Option<u32> = None;
    for part in binding.split('+') {
        let p = part.trim().to_ascii_lowercase();
        match p.as_str() {
            "ctrl" | "control" | "mod" => mods |= 0x0002,
            "shift" => mods |= 0x0004,
            "alt" => mods |= 0x0001,
            "meta" | "win" | "super" => mods |= 0x0008,
            "" => return None,
            _ => {
                vk = hk_vk_for_key(&p);
            }
        }
    }
    vk.map(|v| (mods, v))
}

#[cfg(windows)]
fn hk_find_main_window() -> hk_ffi::Hwnd {
    unsafe {
        hk_ffi::FOUND = std::ptr::null_mut();
        hk_ffi::EnumWindows(Some(hk_ffi::enum_cb), 0);
        hk_ffi::FOUND
    }
}

#[cfg(windows)]
fn hk_send_key_combo(mods: u32, vk: u32) {
    unsafe {
        let mut inputs: Vec<hk_ffi::Input> = Vec::new();
        let mut push_key = |code: u32, up: bool, inputs: &mut Vec<hk_ffi::Input>| {
            inputs.push(hk_ffi::Input {
                ty: 1,
                _pad: 0,
                u: hk_ffi::InputUnion {
                    ki: std::mem::ManuallyDrop::new(hk_ffi::KeybdInput {
                        w_vk: code as u16,
                        w_scan: hk_ffi::MapVirtualKeyW(code, 0) as u16,
                        flags: if up { 0x0002 } else { 0 },
                        time: 0,
                        extra: 0,
                    }),
                },
            });
        };
        let mod_keys: Vec<u32> = [
            (0x0002u32, 0x11u32),
            (0x0004, 0x10),
            (0x0001, 0x12),
            (0x0008, 0x5B),
        ]
        .iter()
        .filter(|(m, _)| mods & m != 0)
        .map(|(_, vk)| *vk)
        .collect();
        for mk in &mod_keys {
            push_key(*mk, false, &mut inputs);
        }
        push_key(vk, false, &mut inputs);
        push_key(vk, true, &mut inputs);
        for mk in mod_keys.iter().rev() {
            push_key(*mk, true, &mut inputs);
        }
        hk_ffi::SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<hk_ffi::Input>() as i32,
        );
    }
}

#[cfg(windows)]
fn hk_thread() {
    unsafe {
        let class_name: Vec<u16> = "KimiCodeHotkeyWnd\0"
            .encode_utf16()
            .collect();
        let wc = hk_ffi::WndClassW {
            style: 0,
            lpfn: Some(hk_ffi::DefWindowProcW),
            cb_clsextra: 0,
            cb_wnd_extra: 0,
            hinstance: std::ptr::null_mut(),
            hicon: std::ptr::null_mut(),
            hcursor: std::ptr::null_mut(),
            hbrbackground: std::ptr::null_mut(),
            lpsz_menu_name: std::ptr::null(),
            lpsz_class_name: class_name.as_ptr(),
        };
        if hk_ffi::RegisterClassW(&wc) == 0 {
            return;
        }
        let hwnd_message = (-3isize) as hk_ffi::Hwnd;
        let hwnd = hk_ffi::CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            hwnd_message,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let overrides = read_local_json("shortcut-overrides.json");
        let binding_for = |action: &str, def: &str| -> Option<(u32, u32)> {
            match overrides.get(action) {
                Some(Value::String(s)) => hk_parse_binding(s),
                Some(Value::Null) => None,
                _ => hk_parse_binding(def),
            }
        };
        let mut bound: Vec<(i32, u32, u32, i32)> = Vec::new();
        if let Some((m, v)) = binding_for("summonApp", "shift+mod+space") {
            bound.push((1, m, v, 1));
        }
        if let Some((m, v)) = binding_for("captureScreenshot", "shift+mod+s") {
            bound.push((2, m, v, 2));
        }
        for (id, mods, vk, kind) in &bound {
            let ok = hk_ffi::RegisterHotKey(hwnd, *id, *mods, *vk) != 0;
            match kind {
                1 => HK_SUMMON_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                2 => HK_SHOT_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                _ => {}
            }
        }
        let mut msg: hk_ffi::Msg = std::mem::zeroed();
        let mut last_check = std::time::Instant::now();
        loop {
            let got = hk_ffi::PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, 1);
            if got == 0 {
                std::thread::sleep(std::time::Duration::from_millis(50));
            } else if msg.message == 0x0312 {
                let kind = bound
                    .iter()
                    .find(|(id, _, _, _)| *id as usize == msg.wparam)
                    .map(|b| b.3);
                let main = hk_find_main_window();
                if !main.is_null() {
                    match kind {
                        Some(1) => {
                            if hk_ffi::IsIconic(main) != 0 {
                                hk_ffi::ShowWindow(main, 9);
                            }
                            hk_ffi::ShowWindow(main, 5);
                            hk_ffi::SetForegroundWindow(main);
                        }
                        Some(2) => {
                            hk_ffi::SetForegroundWindow(main);
                            std::thread::sleep(std::time::Duration::from_millis(120));
                            if let Some((_, m, v, _)) =
                                bound.iter().find(|b| b.3 == 2)
                            {
                                let (m, v) = (*m, *v);
                                hk_send_key_combo(m, v);
                            }
                        }
                        _ => {}
                    }
                }
            }
            if last_check.elapsed() >= std::time::Duration::from_secs(1) {
                last_check = std::time::Instant::now();
                let cur = read_local_json("shortcut-overrides.json");
                let bf = |action: &str, def: &str| -> Option<(u32, u32)> {
                    match cur.get(action) {
                        Some(Value::String(s)) => hk_parse_binding(s),
                        Some(Value::Null) => None,
                        _ => hk_parse_binding(def),
                    }
                };
                let mut new_bound: Vec<(i32, u32, u32, i32)> = Vec::new();
                if let Some((m, v)) = bf("summonApp", "shift+mod+space") {
                    new_bound.push((1, m, v, 1));
                }
                if let Some((m, v)) = bf("captureScreenshot", "shift+mod+s") {
                    new_bound.push((2, m, v, 2));
                }
                if new_bound != bound {
                    for (id, _, _, _) in &bound {
                        hk_ffi::UnregisterHotKey(hwnd, *id);
                    }
                    bound = new_bound;
                    for (id, mods, vk, kind) in &bound {
                        let ok = hk_ffi::RegisterHotKey(hwnd, *id, *mods, *vk) != 0;
                        match kind {
                            1 => HK_SUMMON_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                            2 => HK_SHOT_FAILED.store(!ok, std::sync::atomic::Ordering::Relaxed),
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
fn spawn_global_hotkeys_once() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(hk_thread);
    });
}

fn normalize_binding(s: &str) -> String {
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

fn is_reserved_binding(binding: &str, action_id: &str) -> bool {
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

fn display_binding(binding: &str) -> String {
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
    #[allow(unused_mut)]
    let mut out: Vec<String> = Vec::new();
    #[cfg(target_os = "macos")]
    if gui {
        out.push("Cmd".to_string());
    }
    #[cfg(not(target_os = "macos"))]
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

fn shortcut_binding_validation(binding: &str, action_id: &str) -> Option<&'static str> {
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

static HK_SUMMON_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

static HK_SHOT_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn binding_matches(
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

fn shortcut_defaults() -> Value {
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

fn fetch_settings_section(
    http: &Http,
    section: &str,
    current_session: &Option<String>,
) -> Result<Value, String> {
    if let Some(pid) = section.strip_prefix("provider_detail:") {
        return http.request(
            "GET",
            &format!("/api/v1/providers/{}", url_escape_segment(pid)),
            None,
        );
    }
    Ok(match section {
        "account" => json!({
            "userinfo": req_or_error(http, "GET", "/api/v1/oauth/userinfo"),
            "usage": req_or_error(http, "GET", "/api/v1/oauth/usage"),
            "workspaces": req_or_error(http, "GET", "/api/v1/oauth/workspaces"),
            "login": req_or_error(http, "GET", "/api/v1/oauth/login"),
            "auth": req_or_error(http, "GET", "/api/v1/auth"),
            "region": req_or_error(http, "GET", "/api/v1/oauth/region"),
        }),
        "providers" => json!({
            "providers": req_or_error(http, "GET", "/api/v1/providers"),
            "catalog": req_or_error(http, "GET", "/api/v1/catalog/providers"),
            "config": req_or_error(http, "GET", "/api/v1/config"),
            "models": req_or_error(http, "GET", "/api/v1/models"),
        }),
        "mcp" => json!({
            "servers": req_or_error(http, "GET", "/api/v1/mcp/servers"),
            "auth_statuses": req_or_error(http, "GET", "/api/v1/mcp/auth-statuses?verify=false"),
        }),
        "plugins" => json!({
            "plugins": req_or_error(http, "GET", "/api/v1/plugins"),
            "marketplace": req_or_error(http, "GET", "/api/v1/plugins/marketplace"),
            "commands": req_or_error(http, "GET", "/api/v1/plugins/commands"),
        }),
        "worktrees" => json!({
            "list": req_or_error(http, "GET", "/api/v1/worktrees"),
        }),
        "general" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h3 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/locale"));
            json!({
                "config": h1.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "meta": h2.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "locale": h3.join().unwrap_or_else(|_| json!({ "error": "locale fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
                "endpoint": http.addr.clone(),
            })
        }),
        "agent" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/models"));
            let h3 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/tools/catalog"));
            let h4 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/fs:home"));
            let h5 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/hosts"));
            json!({
                "config": h1.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "models": h2.join().unwrap_or_else(|_| json!({ "error": "models fetch panicked" })),
                "tools": h3.join().unwrap_or_else(|_| json!({ "error": "tools fetch panicked" })),
                "home": h4.join().unwrap_or_else(|_| json!({ "error": "home fetch panicked" })),
                "hosts": h5.join().unwrap_or_else(|_| json!({ "error": "hosts fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
            })
        }),
        "advanced" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            json!({
                "meta": h1.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "config": h2.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
                "local": read_local_json("desktop-prefs.json"),
                "endpoint": http.addr.clone(),
            })
        }),
        "lab" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/meta"));
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/config"));
            json!({
                "meta": h1.join().unwrap_or_else(|_| json!({ "error": "meta fetch panicked" })),
                "config": h2.join().unwrap_or_else(|_| json!({ "error": "config fetch panicked" })),
            })
        }),
        "archived" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| {
                let mut all_items: Vec<Value> = Vec::new();
                let mut page_token: Option<String> = None;
                for _ in 0..10 {
                    let path = match &page_token {
                        Some(t) => format!(
                            "/api/v1/sessions?archived=true&page_size=100&hosts=include&page_token={}",
                            url_escape_segment(t)
                        ),
                        None => "/api/v1/sessions?archived=true&page_size=100&hosts=include".to_string(),
                    };
                    let page = req_or_error(http, "GET", &path);
                    let Some(items) = page.get("items").and_then(Value::as_array) else {
                        break;
                    };
                    all_items.extend(items.iter().cloned());
                    page_token = page
                        .get("next_page_token")
                        .and_then(Value::as_str)
                        .filter(|x| !x.is_empty())
                        .map(|x| x.to_string());
                    if page_token.is_none() {
                        break;
                    }
                }
                Value::Array(all_items)
            });
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/workspaces"));
            json!({
                "items": h1.join().unwrap_or_else(|_| json!({ "error": "archived fetch panicked" })),
                "workspaces": h2.join().unwrap_or_else(|_| json!({ "items": [] })),
            })
        }),
        "sessionAdmin" => std::thread::scope(|scope| {
            let h1 = scope.spawn(|| {
                let mut all_items: Vec<Value> = Vec::new();
                let mut page_token: Option<String> = None;
                for _ in 0..10 {
                    let path = match &page_token {
                        Some(t) => format!(
                            "/api/v1/sessions?archived=all&page_size=100&hosts=include&page_token={}",
                            url_escape_segment(t)
                        ),
                        None => "/api/v1/sessions?archived=all&page_size=100&hosts=include".to_string(),
                    };
                    let page = req_or_error(http, "GET", &path);
                    let Some(items) = page.get("items").and_then(Value::as_array) else {
                        break;
                    };
                    all_items.extend(items.iter().cloned());
                    page_token = page
                        .get("next_page_token")
                        .and_then(Value::as_str)
                        .filter(|x| !x.is_empty())
                        .map(|x| x.to_string());
                    if page_token.is_none() {
                        break;
                    }
                }
                Value::Array(all_items)
            });
            let h2 = scope.spawn(|| req_or_error(http, "GET", "/api/v1/workspaces"));
            json!({
                "items": h1.join().unwrap_or_else(|_| json!({ "error": "sessionAdmin fetch panicked" })),
                "workspaces": h2.join().unwrap_or_else(|_| json!({ "items": [] })),
            })
        }),
        "browser" => {
            let electron_state = electron_ui_state_path()
                .and_then(|path| std::fs::read_to_string(path).ok())
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .unwrap_or_else(|| json!({}));
            let history_raw = electron_state
                .get("browserHistory")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let downloads_raw = electron_state
                .get("browserDownloads")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let records = json!({
                "history": bounded_browser_records(&history_raw, true),
                "downloads": bounded_browser_records(&downloads_raw, false),
            });
            let mut local = read_local_json("browser-prefs.json");
            if let Some(obj) = local.as_object_mut() {
                let mut put = |lk: &str, value: Value, obj: &mut serde_json::Map<String, Value>| {
                    if !obj.contains_key(lk) {
                        obj.insert(lk.to_string(), value);
                    }
                };
                if let Some(v) = electron_state.get("browserAgentControl") {
                    let value = Value::Bool(v.as_bool() != Some(false));
                    put("agentControl", value, obj);
                }
                if let Some(v) = electron_state.get("browserSubagentControl") {
                    let value = Value::Bool(v.as_bool() == Some(true));
                    put("subagentControl", value, obj);
                }
                if let Some(v) = electron_state.get("browserAgentLocalFiles") {
                    let value = Value::Bool(v.as_bool() == Some(true));
                    put("agentLocalFiles", value, obj);
                }
                if let Some(v) = electron_state.get("browserSearchEngine") {
                    let engine = match v.as_str() {
                        Some(s) if ["google", "bing", "duckduckgo", "baidu"].contains(&s) => s,
                        _ => "google",
                    };
                    put("searchEngine", Value::String(engine.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserAutoplay") {
                    let value = if v.as_str() == Some("allow") { "allow" } else { "block" };
                    put("autoplay", Value::String(value.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserSound") {
                    let value = if v.as_str() == Some("on") { "on" } else { "muted" };
                    put("sound", Value::String(value.to_string()), obj);
                }
                if let Some(v) = electron_state.get("browserAskWhereToSave") {
                    let value = Value::Bool(v.as_bool() != Some(false));
                    put("askWhereToSave", value, obj);
                }
                if let Some(v) = electron_state.get("browserDefaultZoomFactor") {
                    let zoom = match v.as_f64() {
                        Some(z) if z.is_finite() && (0.5..=2.0).contains(&z) => z,
                        _ => 1.0,
                    };
                    put("defaultZoomFactor", json!(zoom), obj);
                }
                if let Some(v) = electron_state.get("browserCustomUserAgent") {
                    let value = match v.as_str() {
                        Some(s) if is_valid_custom_ua(s) => Value::String(s.to_string()),
                        _ => Value::Null,
                    };
                    put("customUserAgent", value, obj);
                }
                if let Some(v) = electron_state.get("browserUserAgentPresets") {
                    let mut presets: Vec<Value> = Vec::new();
                    let mut seen: Vec<String> = Vec::new();
                    if let Some(arr) = v.as_array() {
                        for entry in arr {
                            if presets.len() >= 20 {
                                break;
                            }
                            let Some(entry_obj) = entry.as_object() else {
                                continue;
                            };
                            let valid_name = entry_obj
                                .get("name")
                                .and_then(Value::as_str)
                                .filter(|name| {
                                    let count = name.chars().count();
                                    count >= 1
                                        && count <= 60
                                        && !name.chars().any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f)
                                        && name.chars().next().map(|c| c > ' ').unwrap_or(false)
                                        && name.chars().last().map(|c| c > ' ').unwrap_or(false)
                                });
                            let (Some(name), Some(ua)) = (
                                valid_name,
                                entry_obj
                                    .get("value")
                                    .and_then(Value::as_str)
                                    .filter(|s| is_valid_custom_ua(s)),
                            ) else {
                                continue;
                            };
                            let key = name.trim().to_lowercase();
                            if seen.contains(&key) {
                                continue;
                            }
                            seen.push(key);
                            presets.push(json!({ "name": name, "value": ua }));
                        }
                    }
                    put("userAgentPresets", Value::Array(presets), obj);
                }
                if let Some(v) = electron_state.get("browserAgentDownloadDirectory") {
                    if let Some(dir) = v
                        .as_str()
                        .filter(|s| !s.is_empty() && s.chars().count() <= 4096)
                    {
                        put("agentDownloadDirectory", Value::String(dir.to_string()), obj);
                    }
                }
                if let Some(v) = electron_state.get("browserAgentDownloadLimitBytes") {
                    if v.is_null() {
                        put("agentDownloadLimitBytes", Value::Null, obj);
                    } else if let Some(n) = v.as_u64().filter(|n| *n >= 1 && *n <= 9_007_199_254_740_991) {
                        put("agentDownloadLimitBytes", json!(n), obj);
                    }
                }
            }
            json!({ "local": local, "records": records })
        }
        "shortcuts" => json!({
            "defaults": shortcut_defaults(),
            "overrides": read_local_json("shortcut-overrides.json"),
        }),
        "skills" => match current_session {
            Some(sid) => req_or_error(http, "GET", &format!("/api/v1/sessions/{sid}/skills")),
            None => json!({ "error": "未选择会话" }),
        },
        "workspaces" => req_or_error(http, "GET", "/api/v1/workspaces"),
        "hosts" => json!({
            "hosts": req_or_error(http, "GET", "/api/v1/hosts"),
            "ssh_hosts": req_or_error(http, "GET", "/api/v1/hosts:ssh-hosts"),
        }),
        "remote" => json!({
            "status": req_or_error(http, "GET", "/api/v1/remote-control"),
            "devices": req_or_error(http, "GET", "/api/v1/remote-control/devices"),
        }),
        "capabilities" => req_or_error(http, "GET", "/api/v1/capabilities"),
        "tools" => req_or_error(http, "GET", "/api/v1/tools/catalog"),
        "config" => req_or_error(http, "GET", "/api/v1/config"),
        "locale" => req_or_error(http, "GET", "/api/v1/locale"),
        "superagent" => std::thread::scope(|scope| {
            let handles: Vec<(&'static str, std::thread::ScopedJoinHandle<'_, Value>)> = [
                ("status", "/api/v1/superagent/status"),
                ("policy", "/api/v1/superagent/policy"),
                ("tickets", "/api/v1/superagent/tickets"),
                ("spaces", "/api/v1/superagent/spaces"),
                ("sources", "/api/v1/superagent/sources"),
                ("evaluations", "/api/v1/superagent/evaluations?limit=20"),
                ("health", "/api/v1/superagent/health"),
            ]
            .iter()
            .map(|(key, path)| {
                let http_ref = http;
                (
                    *key,
                    scope.spawn(move || req_or_error(http_ref, "GET", path)),
                )
            })
            .collect();
            let mut obj = serde_json::Map::new();
            for (key, handle) in handles {
                let value = handle.join().unwrap_or_else(|_| json!({ "error": "fetch thread panicked" }));
                obj.insert(key.to_string(), value);
            }
            Value::Object(obj)
        }),
        "health" => match http.request("GET", "/api/v1/healthz", None) {
            Ok(_) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e }),
        },
        other => return Err(tr_fmt_named(initial_locale(), "未知设置分区: {other}", &[("other", (other).to_string())])),
    })
}
