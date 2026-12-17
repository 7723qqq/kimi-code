// Tray icon + taskbar attention (apps/desktop/src/main/shell/tray.ts, taskbar.ts).

#[derive(Clone, Debug)]
enum TrayCmd {
    OpenSession(String),
    ExportDiagnostics,
    OpenLogsFolder,
    Quit,
}

#[derive(Clone, PartialEq, Default)]
struct TrayAttentionItemState {
    session_id: String,
    title: String,
    unread: bool,
    approvals: u32,
    questions: u32,
}

#[derive(Clone, PartialEq, Default)]
struct TrayAttentionState {
    unread: u32,
    approvals: u32,
    questions: u32,
    items: Vec<TrayAttentionItemState>,
}

fn tray_lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn tray_attention_cell() -> &'static std::sync::Mutex<TrayAttentionState> {
    static CELL: OnceLock<std::sync::Mutex<TrayAttentionState>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(TrayAttentionState::default()))
}

fn tray_locale_cell() -> &'static std::sync::Mutex<Locale> {
    static CELL: OnceLock<std::sync::Mutex<Locale>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(Locale::En))
}

fn tray_cmd_cell() -> &'static std::sync::Mutex<std::collections::VecDeque<TrayCmd>> {
    static CELL: OnceLock<std::sync::Mutex<std::collections::VecDeque<TrayCmd>>> =
        OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(std::collections::VecDeque::new()))
}

fn tray_push(cmd: TrayCmd) {
    tray_lock(tray_cmd_cell()).push_back(cmd);
}

fn tray_drain_commands() -> Vec<TrayCmd> {
    tray_lock(tray_cmd_cell()).drain(..).collect()
}

fn tray_current_locale() -> Locale {
    *tray_lock(tray_locale_cell())
}

fn tray_current_attention() -> TrayAttentionState {
    tray_lock(tray_attention_cell()).clone()
}

fn tray_fmt_count(template: &str, n: u32) -> String {
    template.replace("{}", &n.to_string())
}

fn tray_summary(locale: Locale, att: &TrayAttentionState) -> String {
    let mut parts: Vec<String> = Vec::new();
    if att.unread > 0 {
        parts.push(tray_fmt_count(t(locale, "tray.unreadPart"), att.unread));
    }
    if att.approvals > 0 {
        parts.push(tray_fmt_count(t(locale, "tray.approvalsPart"), att.approvals));
    }
    if att.questions > 0 {
        parts.push(tray_fmt_count(t(locale, "tray.questionsPart"), att.questions));
    }
    parts.join(" · ")
}

fn tray_tooltip_text(locale: Locale, att: &TrayAttentionState) -> String {
    let summary = tray_summary(locale, att);
    if summary.is_empty() {
        "Kimi Code".to_string()
    } else {
        format!("Kimi Code — {summary}")
    }
}

fn tray_item_label(locale: Locale, item: &TrayAttentionItemState) -> String {
    let collapsed = item.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped = if collapsed.is_empty() {
        t(locale, "tray.unnamedSession").to_string()
    } else if collapsed.chars().count() > 32 {
        let cut: String = collapsed.chars().take(32).collect();
        format!("{cut}…")
    } else {
        collapsed
    };
    let mut parts: Vec<String> = Vec::new();
    if item.approvals > 0 {
        parts.push(tray_fmt_count(
            t(locale, "tray.itemApprovalsSuffix"),
            item.approvals,
        ));
    }
    if item.questions > 0 {
        parts.push(tray_fmt_count(
            t(locale, "tray.itemQuestionsSuffix"),
            item.questions,
        ));
    }
    if parts.is_empty() {
        clipped
    } else {
        format!("{} · {}", clipped, parts.join(" · "))
    }
}

fn tray_set_attention(att: TrayAttentionState) {
    let _changed = {
        let mut cell = tray_lock(tray_attention_cell());
        if *cell == att {
            false
        } else {
            *cell = att;
            true
        }
    };
    #[cfg(windows)]
    {
        if _changed && TRAY_CREATED.load(Ordering::Relaxed) {
            tray_modify_tip();
        }
        tray_sync_taskbar_attention();
    }
}

fn tray_set_locale(locale: Locale) {
    let _changed = {
        let mut cell = tray_lock(tray_locale_cell());
        if *cell == locale {
            false
        } else {
            *cell = locale;
            true
        }
    };
    #[cfg(windows)]
    {
        if _changed && TRAY_CREATED.load(Ordering::Relaxed) {
            tray_modify_tip();
        }
        tray_sync_taskbar_attention();
    }
}

#[cfg(windows)]
fn spawn_tray_once() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // Mirrors the TS lifecycle tray skip in quiet e2e mode.
        let selftest_vars = [
            "KIMI_DESKTOP_SELFTEST_LOG",
            "KIMI_DESKTOP_SELFTEST_WS_LOG",
            "KIMI_DESKTOP_SELFTEST_SHOT_LOG",
        ];
        if selftest_vars.iter().any(|v| std::env::var(v).is_ok()) {
            return;
        }
        std::thread::spawn(tray_thread);
    });
}

#[cfg(not(windows))]
fn spawn_tray_once() {
    // 非 Windows 降级为空操作：无系统托盘。
}

#[cfg(windows)]
static TRAY_CREATED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
static TRAY_HWND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(windows)]
static TRAY_ICON: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(windows)]
static TRAY_ICON_OWNED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
static TRAY_CB_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(windows)]
static TRAY_TASKBAR_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(windows)]
fn tray_hide_on_close() -> bool {
    TRAY_CREATED.load(Ordering::Relaxed)
}

#[cfg(not(windows))]
fn tray_hide_on_close() -> bool {
    false
}

#[cfg(windows)]
fn tray_hide_main_window() {
    unsafe {
        let main = hk_find_main_window();
        if !main.is_null() {
            hk_ffi::ShowWindow(main, 0);
        }
    }
}

#[cfg(not(windows))]
fn tray_hide_main_window() {}

#[cfg(windows)]
fn tray_delete_icon() {
    if !TRAY_CREATED.swap(false, Ordering::Relaxed) {
        return;
    }
    unsafe {
        let mut data = tray_ffi::ni_data(tray_hwnd(), 0, 0, std::ptr::null_mut(), "");
        tray_ffi::Shell_NotifyIconW(2, &data);
        if TRAY_ICON_OWNED.load(Ordering::Relaxed) {
            let icon = TRAY_ICON.load(Ordering::Relaxed) as hk_ffi::Hwnd;
            if !icon.is_null() {
                tray_ffi::DestroyIcon(icon);
            }
        }
        data.cb_size = 0;
    }
}

#[cfg(not(windows))]
fn tray_delete_icon() {}

#[cfg(windows)]
fn tray_hwnd() -> hk_ffi::Hwnd {
    TRAY_HWND.load(Ordering::Relaxed) as hk_ffi::Hwnd
}

#[cfg(windows)]
fn tray_load_icon() -> (hk_ffi::Hwnd, bool) {
    unsafe {
        let exe = std::env::current_exe().unwrap_or_default();
        let dir = exe
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let mut candidates: Vec<PathBuf> = vec![
            dir.join("resources").join("build").join("tray.ico"),
            dir.join("build").join("tray.ico"),
            dir.join("..")
                .join("..")
                .join("..")
                .join("apps")
                .join("desktop")
                .join("build")
                .join("tray.ico"),
        ];
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(
                cwd.join("apps")
                    .join("desktop")
                    .join("build")
                    .join("tray.ico"),
            );
        }
        for path in &candidates {
            if !path.is_file() {
                continue;
            }
            let wide: Vec<u16> = path
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let icon = tray_ffi::LoadImageW(
                std::ptr::null_mut(),
                wide.as_ptr(),
                1,
                16,
                16,
                0x10,
            );
            if !icon.is_null() {
                return (icon, true);
            }
        }
        // No tray.ico found: fall back to the shared system application icon.
        let icon = tray_ffi::LoadIconW(std::ptr::null_mut(), 32512usize as *const u16);
        (icon, false)
    }
}

#[cfg(windows)]
fn tray_add_icon() -> bool {
    unsafe {
        let icon = TRAY_ICON.load(Ordering::Relaxed) as hk_ffi::Hwnd;
        let cb = TRAY_CB_MSG.load(Ordering::Relaxed);
        let att = tray_current_attention();
        let tip = tray_tooltip_text(tray_current_locale(), &att);
        let data = tray_ffi::ni_data(tray_hwnd(), 1 | 2 | 4, cb, icon, &tip);
        if tray_ffi::Shell_NotifyIconW(0, &data) == 0 {
            return false;
        }
        let mut ver = tray_ffi::ni_data(tray_hwnd(), 0, cb, icon, "");
        ver.version = 4;
        tray_ffi::Shell_NotifyIconW(4, &ver);
        true
    }
}

#[cfg(windows)]
fn tray_modify_tip() {
    unsafe {
        let att = tray_current_attention();
        let tip = tray_tooltip_text(tray_current_locale(), &att);
        let data = tray_ffi::ni_data(tray_hwnd(), 4, 0, std::ptr::null_mut(), &tip);
        tray_ffi::Shell_NotifyIconW(1, &data);
    }
}

#[cfg(windows)]
fn tray_sync_taskbar_attention() {
    let att = tray_current_attention();
    let total = att.unread + att.approvals + att.questions;
    let description = tray_summary(tray_current_locale(), &att);
    let text = badge_text(total);
    let mut hwnd = {
        let cached = tray_lock(taskbar_attention_cell()).hwnd;
        if cached != 0 {
            let cached_hwnd = cached as hk_ffi::Hwnd;
            if unsafe { taskbar_ffi::IsWindow(cached_hwnd) } != 0 {
                cached_hwnd
            } else {
                std::ptr::null_mut()
            }
        } else {
            std::ptr::null_mut()
        }
    };
    if hwnd.is_null() {
        hwnd = hk_find_main_window();
    }
    if hwnd.is_null() {
        return;
    }
    let focused = unsafe { taskbar_ffi::GetForegroundWindow() == hwnd };
    let (skip, prev_total) = {
        let mut state = tray_lock(taskbar_attention_cell());
        if state.hwnd != hwnd as usize {
            *state = TaskbarAttentionState {
                hwnd: hwnd as usize,
                ..Default::default()
            };
        }
        let same_sig = state.sig_text == text && state.sig_desc == description;
        let attempt_due = !same_sig
            || (!state.sig_ok
                && state
                    .last_attempt
                    .map(|t| t.elapsed() >= std::time::Duration::from_secs(1))
                    .unwrap_or(true));
        let skip = !attempt_due;
        if !skip {
            state.sig_text = text.clone();
            state.sig_desc = description.clone();
            state.last_attempt = Some(std::time::Instant::now());
            state.sig_ok = false;
        }
        (skip, state.last_total)
    };
    if !skip {
        let ok = taskbar_set_overlay(hwnd, total, &description);
        tray_lock(taskbar_attention_cell()).sig_ok = ok;
    }
    let mut state = tray_lock(taskbar_attention_cell());
    if total == 0 || focused {
        if state.flashing {
            taskbar_flash(hwnd, false);
            state.flashing = false;
        }
    } else if let Some(prev) = prev_total {
        if total > prev {
            taskbar_flash(hwnd, true);
            state.flashing = true;
        }
    }
    state.last_total = Some(total);
}

#[cfg(not(windows))]
fn tray_sync_taskbar_attention() {}

#[cfg(windows)]
fn tray_show_main_window() {
    unsafe {
        let main = hk_find_main_window();
        if main.is_null() {
            return;
        }
        if hk_ffi::IsIconic(main) != 0 {
            hk_ffi::ShowWindow(main, 9);
        }
        hk_ffi::ShowWindow(main, 5);
        hk_ffi::SetForegroundWindow(main);
    }
}

#[cfg(windows)]
fn tray_append_menu(menu: hk_ffi::Hwnd, flags: u32, id: usize, text: &str) {
    unsafe {
        if flags == 0x800 {
            tray_ffi::AppendMenuW(menu, flags, id, std::ptr::null());
        } else {
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            tray_ffi::AppendMenuW(menu, flags, id, wide.as_ptr());
        }
    }
}

#[cfg(windows)]
fn tray_popup_menu(hwnd: hk_ffi::Hwnd) {
    unsafe {
        let locale = tray_current_locale();
        let att = tray_current_attention();
        let menu = tray_ffi::CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let mut session_ids: Vec<String> = Vec::new();
        if !att.items.is_empty() {
            tray_append_menu(menu, 0x2, 0, t(locale, "tray.pending"));
            for (i, item) in att.items.iter().take(8).enumerate() {
                tray_append_menu(menu, 0, 1000 + i, &tray_item_label(locale, item));
                session_ids.push(item.session_id.clone());
            }
            let rest = att.items.len().saturating_sub(8);
            if rest > 0 {
                tray_append_menu(
                    menu,
                    0,
                    1999,
                    &tray_fmt_count(t(locale, "tray.moreOverflow"), rest as u32),
                );
            }
            tray_append_menu(menu, 0x800, 0, "");
        } else {
            let summary = tray_summary(locale, &att);
            if !summary.is_empty() {
                tray_append_menu(menu, 0x2, 0, &summary);
                tray_append_menu(menu, 0x800, 0, "");
            }
        }
        tray_append_menu(menu, 0, 2000, t(locale, "tray.openApp"));
        tray_append_menu(menu, 0x800, 0, "");
        tray_append_menu(menu, 0, 2001, t(locale, "tray.exportDiagnostics"));
        tray_append_menu(menu, 0, 2002, t(locale, "tray.openLogsFolder"));
        tray_append_menu(menu, 0x800, 0, "");
        tray_append_menu(menu, 0, 2003, t(locale, "tray.quit"));
        let mut pt: hk_ffi::Point = std::mem::zeroed();
        tray_ffi::GetCursorPos(&mut pt);
        hk_ffi::SetForegroundWindow(hwnd);
        let cmd = tray_ffi::TrackPopupMenuEx(
            menu,
            0x100 | 0x2 | 0x80,
            pt.x,
            pt.y,
            hwnd,
            std::ptr::null(),
        );
        tray_ffi::PostMessageW(hwnd, 0, 0, 0);
        tray_ffi::DestroyMenu(menu);
        match cmd {
            1000..=1998 => {
                if let Some(id) = session_ids.get((cmd - 1000) as usize) {
                    let id = id.clone();
                    tray_show_main_window();
                    tray_push(TrayCmd::OpenSession(id));
                }
            }
            1999 | 2000 => tray_show_main_window(),
            2001 => tray_push(TrayCmd::ExportDiagnostics),
            2002 => tray_push(TrayCmd::OpenLogsFolder),
            2003 => tray_push(TrayCmd::Quit),
            _ => {}
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn tray_wndproc(
    hwnd: hk_ffi::Hwnd,
    msg: u32,
    _wparam: usize,
    lparam: isize,
) -> isize {
    let cb_msg = TRAY_CB_MSG.load(Ordering::Relaxed);
    let taskbar_msg = TRAY_TASKBAR_MSG.load(Ordering::Relaxed);
    if cb_msg != 0 && msg == cb_msg {
        let ev = (lparam as u32) & 0xFFFF;
        match ev {
            0x0202 | 0x0203 | 0x0400 => tray_show_main_window(),
            0x0205 | 0x007B => tray_popup_menu(hwnd),
            _ => {}
        }
        return 0;
    }
    if taskbar_msg != 0 && msg == taskbar_msg {
        if tray_add_icon() {
            TRAY_CREATED.store(true, Ordering::Relaxed);
        }
        return 0;
    }
    hk_ffi::DefWindowProcW(hwnd, msg, _wparam, lparam)
}

#[cfg(windows)]
fn tray_thread() {
    unsafe {
        if tray_ffi::GetUserDefaultUILanguage() & 0x03FF == 0x04 {
            tray_set_locale(Locale::Zh);
        }
        let class_name: Vec<u16> = "KimiCodeTrayWnd\0".encode_utf16().collect();
        let wc = hk_ffi::WndClassW {
            style: 0,
            lpfn: Some(tray_wndproc),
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
        TRAY_HWND.store(hwnd as usize, Ordering::Relaxed);
        let cb_name: Vec<u16> = "KimiCodeTrayCallback\0".encode_utf16().collect();
        let mut cb_msg = tray_ffi::RegisterWindowMessageW(cb_name.as_ptr());
        if cb_msg == 0 {
            cb_msg = 0x8001;
        }
        TRAY_CB_MSG.store(cb_msg, Ordering::Relaxed);
        let tb_name: Vec<u16> = "TaskbarCreated\0".encode_utf16().collect();
        let tb_msg = tray_ffi::RegisterWindowMessageW(tb_name.as_ptr());
        TRAY_TASKBAR_MSG.store(tb_msg, Ordering::Relaxed);
        let (icon, owned) = tray_load_icon();
        TRAY_ICON.store(icon as usize, Ordering::Relaxed);
        TRAY_ICON_OWNED.store(owned, Ordering::Relaxed);
        if tray_add_icon() {
            TRAY_CREATED.store(true, Ordering::Relaxed);
        }
        let mut msg: hk_ffi::Msg = std::mem::zeroed();
        loop {
            let got = hk_ffi::GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if got <= 0 {
                break;
            }
            tray_ffi::TranslateMessage(&msg);
            tray_ffi::DispatchMessageW(&msg);
        }
    }
}
#[derive(Clone, Debug)]
enum TrayCmd {
    OpenSession(String),
    ExportDiagnostics,
    OpenLogsFolder,
    Quit,
}

#[derive(Clone, PartialEq, Default)]
struct TrayAttentionItemState {
    session_id: String,
    title: String,
    unread: bool,
    approvals: u32,
    questions: u32,
}

#[derive(Clone, PartialEq, Default)]
struct TrayAttentionState {
    unread: u32,
    approvals: u32,
    questions: u32,
    items: Vec<TrayAttentionItemState>,
}

fn tray_lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn tray_attention_cell() -> &'static std::sync::Mutex<TrayAttentionState> {
    static CELL: OnceLock<std::sync::Mutex<TrayAttentionState>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(TrayAttentionState::default()))
}

fn tray_locale_cell() -> &'static std::sync::Mutex<Locale> {
    static CELL: OnceLock<std::sync::Mutex<Locale>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(Locale::En))
}

fn tray_cmd_cell() -> &'static std::sync::Mutex<std::collections::VecDeque<TrayCmd>> {
    static CELL: OnceLock<std::sync::Mutex<std::collections::VecDeque<TrayCmd>>> =
        OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(std::collections::VecDeque::new()))
}

fn tray_push(cmd: TrayCmd) {
    tray_lock(tray_cmd_cell()).push_back(cmd);
}

fn tray_drain_commands() -> Vec<TrayCmd> {
    tray_lock(tray_cmd_cell()).drain(..).collect()
}

fn tray_current_locale() -> Locale {
    *tray_lock(tray_locale_cell())
}

fn tray_current_attention() -> TrayAttentionState {
    tray_lock(tray_attention_cell()).clone()
}

fn tray_fmt_count(template: &str, n: u32) -> String {
    template.replace("{}", &n.to_string())
}

fn tray_summary(locale: Locale, att: &TrayAttentionState) -> String {
    let mut parts: Vec<String> = Vec::new();
    if att.unread > 0 {
        parts.push(tray_fmt_count(t(locale, "tray.unreadPart"), att.unread));
    }
    if att.approvals > 0 {
        parts.push(tray_fmt_count(t(locale, "tray.approvalsPart"), att.approvals));
    }
    if att.questions > 0 {
        parts.push(tray_fmt_count(t(locale, "tray.questionsPart"), att.questions));
    }
    parts.join(" · ")
}

fn tray_tooltip_text(locale: Locale, att: &TrayAttentionState) -> String {
    let summary = tray_summary(locale, att);
    if summary.is_empty() {
        "Kimi Code".to_string()
    } else {
        format!("Kimi Code — {summary}")
    }
}

fn tray_item_label(locale: Locale, item: &TrayAttentionItemState) -> String {
    let collapsed = item.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped = if collapsed.is_empty() {
        t(locale, "tray.unnamedSession").to_string()
    } else if collapsed.chars().count() > 32 {
        let cut: String = collapsed.chars().take(32).collect();
        format!("{cut}…")
    } else {
        collapsed
    };
    let mut parts: Vec<String> = Vec::new();
    if item.approvals > 0 {
        parts.push(tray_fmt_count(
            t(locale, "tray.itemApprovalsSuffix"),
            item.approvals,
        ));
    }
    if item.questions > 0 {
        parts.push(tray_fmt_count(
            t(locale, "tray.itemQuestionsSuffix"),
            item.questions,
        ));
    }
    if parts.is_empty() {
        clipped
    } else {
        format!("{} · {}", clipped, parts.join(" · "))
    }
}

fn tray_set_attention(att: TrayAttentionState) {
    let _changed = {
        let mut cell = tray_lock(tray_attention_cell());
        if *cell == att {
            false
        } else {
            *cell = att;
            true
        }
    };
    #[cfg(windows)]
    {
        if _changed && TRAY_CREATED.load(Ordering::Relaxed) {
            tray_modify_tip();
        }
        tray_sync_taskbar_attention();
    }
}

fn tray_set_locale(locale: Locale) {
    let _changed = {
        let mut cell = tray_lock(tray_locale_cell());
        if *cell == locale {
            false
        } else {
            *cell = locale;
            true
        }
    };
    #[cfg(windows)]
    {
        if _changed && TRAY_CREATED.load(Ordering::Relaxed) {
            tray_modify_tip();
        }
        tray_sync_taskbar_attention();
    }
}

#[cfg(windows)]
fn spawn_tray_once() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // Mirrors the TS lifecycle tray skip in quiet e2e mode.
        let selftest_vars = [
            "KIMI_DESKTOP_SELFTEST_LOG",
            "KIMI_DESKTOP_SELFTEST_WS_LOG",
            "KIMI_DESKTOP_SELFTEST_SHOT_LOG",
        ];
        if selftest_vars.iter().any(|v| std::env::var(v).is_ok()) {
            return;
        }
        std::thread::spawn(tray_thread);
    });
}

#[cfg(not(windows))]
fn spawn_tray_once() {
    // 非 Windows 降级为空操作：无系统托盘。
}

#[cfg(windows)]
static TRAY_CREATED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
static TRAY_HWND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(windows)]
static TRAY_ICON: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(windows)]
static TRAY_ICON_OWNED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
static TRAY_CB_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(windows)]
static TRAY_TASKBAR_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(windows)]
fn tray_hide_on_close() -> bool {
    TRAY_CREATED.load(Ordering::Relaxed)
}

#[cfg(not(windows))]
fn tray_hide_on_close() -> bool {
    false
}

#[cfg(windows)]
fn tray_hide_main_window() {
    unsafe {
        let main = hk_find_main_window();
        if !main.is_null() {
            hk_ffi::ShowWindow(main, 0);
        }
    }
}

#[cfg(not(windows))]
fn tray_hide_main_window() {}

#[cfg(windows)]
fn tray_delete_icon() {
    if !TRAY_CREATED.swap(false, Ordering::Relaxed) {
        return;
    }
    unsafe {
        let mut data = tray_ffi::ni_data(tray_hwnd(), 0, 0, std::ptr::null_mut(), "");
        tray_ffi::Shell_NotifyIconW(2, &data);
        if TRAY_ICON_OWNED.load(Ordering::Relaxed) {
            let icon = TRAY_ICON.load(Ordering::Relaxed) as hk_ffi::Hwnd;
            if !icon.is_null() {
                tray_ffi::DestroyIcon(icon);
            }
        }
        data.cb_size = 0;
    }
}

#[cfg(not(windows))]
fn tray_delete_icon() {}

#[cfg(windows)]
fn tray_hwnd() -> hk_ffi::Hwnd {
    TRAY_HWND.load(Ordering::Relaxed) as hk_ffi::Hwnd
}

#[cfg(windows)]
fn tray_load_icon() -> (hk_ffi::Hwnd, bool) {
    unsafe {
        let exe = std::env::current_exe().unwrap_or_default();
        let dir = exe
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let mut candidates: Vec<PathBuf> = vec![
            dir.join("resources").join("build").join("tray.ico"),
            dir.join("build").join("tray.ico"),
            dir.join("..")
                .join("..")
                .join("..")
                .join("apps")
                .join("desktop")
                .join("build")
                .join("tray.ico"),
        ];
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(
                cwd.join("apps")
                    .join("desktop")
                    .join("build")
                    .join("tray.ico"),
            );
        }
        for path in &candidates {
            if !path.is_file() {
                continue;
            }
            let wide: Vec<u16> = path
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let icon = tray_ffi::LoadImageW(
                std::ptr::null_mut(),
                wide.as_ptr(),
                1,
                16,
                16,
                0x10,
            );
            if !icon.is_null() {
                return (icon, true);
            }
        }
        // No tray.ico found: fall back to the shared system application icon.
        let icon = tray_ffi::LoadIconW(std::ptr::null_mut(), 32512usize as *const u16);
        (icon, false)
    }
}

#[cfg(windows)]
fn tray_add_icon() -> bool {
    unsafe {
        let icon = TRAY_ICON.load(Ordering::Relaxed) as hk_ffi::Hwnd;
        let cb = TRAY_CB_MSG.load(Ordering::Relaxed);
        let att = tray_current_attention();
        let tip = tray_tooltip_text(tray_current_locale(), &att);
        let data = tray_ffi::ni_data(tray_hwnd(), 1 | 2 | 4, cb, icon, &tip);
        if tray_ffi::Shell_NotifyIconW(0, &data) == 0 {
            return false;
        }
        let mut ver = tray_ffi::ni_data(tray_hwnd(), 0, cb, icon, "");
        ver.version = 4;
        tray_ffi::Shell_NotifyIconW(4, &ver);
        true
    }
}

#[cfg(windows)]
fn tray_modify_tip() {
    unsafe {
        let att = tray_current_attention();
        let tip = tray_tooltip_text(tray_current_locale(), &att);
        let data = tray_ffi::ni_data(tray_hwnd(), 4, 0, std::ptr::null_mut(), &tip);
        tray_ffi::Shell_NotifyIconW(1, &data);
    }
}

#[cfg(windows)]
fn tray_sync_taskbar_attention() {
    let att = tray_current_attention();
    let total = att.unread + att.approvals + att.questions;
    let description = tray_summary(tray_current_locale(), &att);
    let text = badge_text(total);
    let mut hwnd = {
        let cached = tray_lock(taskbar_attention_cell()).hwnd;
        if cached != 0 {
            let cached_hwnd = cached as hk_ffi::Hwnd;
            if unsafe { taskbar_ffi::IsWindow(cached_hwnd) } != 0 {
                cached_hwnd
            } else {
                std::ptr::null_mut()
            }
        } else {
            std::ptr::null_mut()
        }
    };
    if hwnd.is_null() {
        hwnd = hk_find_main_window();
    }
    if hwnd.is_null() {
        return;
    }
    let focused = unsafe { taskbar_ffi::GetForegroundWindow() == hwnd };
    let (skip, prev_total) = {
        let mut state = tray_lock(taskbar_attention_cell());
        if state.hwnd != hwnd as usize {
            *state = TaskbarAttentionState {
                hwnd: hwnd as usize,
                ..Default::default()
            };
        }
        let same_sig = state.sig_text == text && state.sig_desc == description;
        let attempt_due = !same_sig
            || (!state.sig_ok
                && state
                    .last_attempt
                    .map(|t| t.elapsed() >= std::time::Duration::from_secs(1))
                    .unwrap_or(true));
        let skip = !attempt_due;
        if !skip {
            state.sig_text = text.clone();
            state.sig_desc = description.clone();
            state.last_attempt = Some(std::time::Instant::now());
            state.sig_ok = false;
        }
        (skip, state.last_total)
    };
    if !skip {
        let ok = taskbar_set_overlay(hwnd, total, &description);
        tray_lock(taskbar_attention_cell()).sig_ok = ok;
    }
    let mut state = tray_lock(taskbar_attention_cell());
    if total == 0 || focused {
        if state.flashing {
            taskbar_flash(hwnd, false);
            state.flashing = false;
        }
    } else if let Some(prev) = prev_total {
        if total > prev {
            taskbar_flash(hwnd, true);
            state.flashing = true;
        }
    }
    state.last_total = Some(total);
}

#[cfg(not(windows))]
fn tray_sync_taskbar_attention() {}

#[cfg(windows)]
fn tray_show_main_window() {
    unsafe {
        let main = hk_find_main_window();
        if main.is_null() {
            return;
        }
        if hk_ffi::IsIconic(main) != 0 {
            hk_ffi::ShowWindow(main, 9);
        }
        hk_ffi::ShowWindow(main, 5);
        hk_ffi::SetForegroundWindow(main);
    }
}

#[cfg(windows)]
fn tray_append_menu(menu: hk_ffi::Hwnd, flags: u32, id: usize, text: &str) {
    unsafe {
        if flags == 0x800 {
            tray_ffi::AppendMenuW(menu, flags, id, std::ptr::null());
        } else {
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            tray_ffi::AppendMenuW(menu, flags, id, wide.as_ptr());
        }
    }
}

#[cfg(windows)]
fn tray_popup_menu(hwnd: hk_ffi::Hwnd) {
    unsafe {
        let locale = tray_current_locale();
        let att = tray_current_attention();
        let menu = tray_ffi::CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let mut session_ids: Vec<String> = Vec::new();
        if !att.items.is_empty() {
            tray_append_menu(menu, 0x2, 0, t(locale, "tray.pending"));
            for (i, item) in att.items.iter().take(8).enumerate() {
                tray_append_menu(menu, 0, 1000 + i, &tray_item_label(locale, item));
                session_ids.push(item.session_id.clone());
            }
            let rest = att.items.len().saturating_sub(8);
            if rest > 0 {
                tray_append_menu(
                    menu,
                    0,
                    1999,
                    &tray_fmt_count(t(locale, "tray.moreOverflow"), rest as u32),
                );
            }
            tray_append_menu(menu, 0x800, 0, "");
        } else {
            let summary = tray_summary(locale, &att);
            if !summary.is_empty() {
                tray_append_menu(menu, 0x2, 0, &summary);
                tray_append_menu(menu, 0x800, 0, "");
            }
        }
        tray_append_menu(menu, 0, 2000, t(locale, "tray.openApp"));
        tray_append_menu(menu, 0x800, 0, "");
        tray_append_menu(menu, 0, 2001, t(locale, "tray.exportDiagnostics"));
        tray_append_menu(menu, 0, 2002, t(locale, "tray.openLogsFolder"));
        tray_append_menu(menu, 0x800, 0, "");
        tray_append_menu(menu, 0, 2003, t(locale, "tray.quit"));
        let mut pt: hk_ffi::Point = std::mem::zeroed();
        tray_ffi::GetCursorPos(&mut pt);
        hk_ffi::SetForegroundWindow(hwnd);
        let cmd = tray_ffi::TrackPopupMenuEx(
            menu,
            0x100 | 0x2 | 0x80,
            pt.x,
            pt.y,
            hwnd,
            std::ptr::null(),
        );
        tray_ffi::PostMessageW(hwnd, 0, 0, 0);
        tray_ffi::DestroyMenu(menu);
        match cmd {
            1000..=1998 => {
                if let Some(id) = session_ids.get((cmd - 1000) as usize) {
                    let id = id.clone();
                    tray_show_main_window();
                    tray_push(TrayCmd::OpenSession(id));
                }
            }
            1999 | 2000 => tray_show_main_window(),
            2001 => tray_push(TrayCmd::ExportDiagnostics),
            2002 => tray_push(TrayCmd::OpenLogsFolder),
            2003 => tray_push(TrayCmd::Quit),
            _ => {}
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn tray_wndproc(
    hwnd: hk_ffi::Hwnd,
    msg: u32,
    _wparam: usize,
    lparam: isize,
) -> isize {
    let cb_msg = TRAY_CB_MSG.load(Ordering::Relaxed);
    let taskbar_msg = TRAY_TASKBAR_MSG.load(Ordering::Relaxed);
    if cb_msg != 0 && msg == cb_msg {
        let ev = (lparam as u32) & 0xFFFF;
        match ev {
            0x0202 | 0x0203 | 0x0400 => tray_show_main_window(),
            0x0205 | 0x007B => tray_popup_menu(hwnd),
            _ => {}
        }
        return 0;
    }
    if taskbar_msg != 0 && msg == taskbar_msg {
        if tray_add_icon() {
            TRAY_CREATED.store(true, Ordering::Relaxed);
        }
        return 0;
    }
    hk_ffi::DefWindowProcW(hwnd, msg, _wparam, lparam)
}

#[cfg(windows)]
fn tray_thread() {
    unsafe {
        if tray_ffi::GetUserDefaultUILanguage() & 0x03FF == 0x04 {
            tray_set_locale(Locale::Zh);
        }
        let class_name: Vec<u16> = "KimiCodeTrayWnd\0".encode_utf16().collect();
        let wc = hk_ffi::WndClassW {
            style: 0,
            lpfn: Some(tray_wndproc),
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
        TRAY_HWND.store(hwnd as usize, Ordering::Relaxed);
        let cb_name: Vec<u16> = "KimiCodeTrayCallback\0".encode_utf16().collect();
        let mut cb_msg = tray_ffi::RegisterWindowMessageW(cb_name.as_ptr());
        if cb_msg == 0 {
            cb_msg = 0x8001;
        }
        TRAY_CB_MSG.store(cb_msg, Ordering::Relaxed);
        let tb_name: Vec<u16> = "TaskbarCreated\0".encode_utf16().collect();
        let tb_msg = tray_ffi::RegisterWindowMessageW(tb_name.as_ptr());
        TRAY_TASKBAR_MSG.store(tb_msg, Ordering::Relaxed);
        let (icon, owned) = tray_load_icon();
        TRAY_ICON.store(icon as usize, Ordering::Relaxed);
        TRAY_ICON_OWNED.store(owned, Ordering::Relaxed);
        if tray_add_icon() {
            TRAY_CREATED.store(true, Ordering::Relaxed);
        }
        let mut msg: hk_ffi::Msg = std::mem::zeroed();
        loop {
            let got = hk_ffi::GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if got <= 0 {
                break;
            }
            tray_ffi::TranslateMessage(&msg);
            tray_ffi::DispatchMessageW(&msg);
        }
    }
}
