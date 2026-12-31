//! Open URL / reveal in app (renderer/lib/openIn.ts).

use crate::api::*;
use crate::prelude::*;
use crate::pathEncoding::*;



pub fn open_url(url: &str) {
    if let Err(error) = try_open_url(url) {
        crate::diagnostics::log::warn(&format!("Native external link open failed: {error}"));
        let locale = initial_locale();
        crate::app::native_dialog::warning(&t(locale, "app.externalLinkOpenFailedTitle"), &t(locale, "app.externalLinkOpenFailedMessage"));
    }
}

pub fn login_url_with_source(url: &str) -> String {
    if url.contains("from=kimi_code_desktop") {
        return url.to_string();
    }
    let (base, frag) = match url.find('#') {
        Some(i) => url.split_at(i),
        None => (url, ""),
    };
    let sep = if base.contains('?') { "&" } else { "?" };
    format!("{base}{sep}from=kimi_code_desktop{frag}")
}

pub fn try_open_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(tr_fmt(initial_locale(), "拒绝打开非 http(s) 地址: {}", &[url.chars().take(80).collect()]));
    }
    if url.starts_with('-') || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("地址包含空白/控制字符或以 - 开头".to_string());
    }
    spawn_url_handler(url)
}

pub fn open_local_path(path: &str) {
    if let Err(error) = spawn_url_handler(path) {
        crate::diagnostics::log::warn(&format!("Native file open failed: {error}"));
        crate::app::native_dialog::warning(&t(initial_locale(), "app.externalLinkOpenFailedTitle"), &error);
    }
}

pub fn open_in_app_local(app_id: &str, path: &str) {
    if let crate::system::open_in::OpenInResult::Err(error) = crate::system::open_in::open_in_app(app_id, path) {
        crate::apps::desktop::src::main::diagnostics::log::warn(&format!("Native open-in failed: {error}"));
        crate::app::native_dialog::warning(&t(initial_locale(), "app.externalLinkOpenFailedTitle"), &error);
    }
}

pub fn spawn_url_handler(target: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", target])
            .spawn()
            .map_err(|e| tr_fmt_named(initial_locale(), "打开失败: {e}", &[("e", (e).to_string())]))?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(target)
            .spawn()
            .map_err(|e| tr_fmt_named(initial_locale(), "打开失败: {e}", &[("e", (e).to_string())]))?;
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| tr_fmt_named(initial_locale(), "打开失败: {e}", &[("e", (e).to_string())]))?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenInAppOption {
    pub id: String,
    pub label: String,
    pub preferred: bool,
}

pub const TEXT_EDITOR_IDS: &[&str] = &[
    "vscode",
    "vscode-insiders",
    "cursor",
    "zed",
    "xcode",
    "typora",
];

pub fn open_in_app_icon(app_id: &str) -> &'static str {
    match app_id {
        "vscode" => "vscode",
        "vscode-insiders" => "vscode-insiders",
        "cursor" => "cursor",
        "zed" => "zed",
        "finder" => "finder",
        "terminal" => "terminal",
        "iterm" => "iterm2",
        "ghostty" => "ghostty",
        "warp" => "warp",
        "kitty" => "kitty",
        "xcode" => "xcode",
        "explorer" => "explorer",
        "windows-terminal" => "windows-terminal",
        "git-bash" => "git-bash",
        "safari" => "safari",
        "chrome" => "chrome",
        "arc" => "arc",
        "edge" => "edge",
        "firefox" => "firefox",
        "brave" => "brave",
        "preview" => "preview",
        _ => "",
    }
}

pub fn bridge(available: bool) -> bool {
    available
}

pub fn can_open_in_native() -> bool {
    cfg!(any(target_os = "windows", target_os = "macos", target_os = "linux"))
}

pub fn list_native_open_in_apps(file_path: Option<&str>) -> Vec<OpenInAppOption> {
    if !can_open_in_native() { return Vec::new(); }
    crate::system::open_in::list_available_open_in_apps(file_path).into_iter().map(|app| OpenInAppOption {
        id: app.id.as_str().to_string(),
        label: app.label.to_string(),
        preferred: app.preferred,
    }).collect()
}

pub fn open_in_native_app(app_id: &str, path: &str) -> bool {
    if !can_open_in_native() || app_id.is_empty() || path.is_empty() {
        return false;
    }
    match crate::system::open_in::open_in_app(app_id, path) {
        crate::system::open_in::OpenInResult::Ok => {
            crate::apps::desktop::src::renderer::lib::track::track_event(
                Some(&crate::apps::desktop::src::renderer::lib::track::DesktopTrackBridge),
                "native_feature_used", &serde_json::json!({ "feature": "open_in" }),
            );
            true
        }
        crate::system::open_in::OpenInResult::Err(error) => {
            crate::apps::desktop::src::main::diagnostics::log::warn(&format!("Native open-in failed: {error}"));
            crate::app::native_dialog::warning(&t(initial_locale(), "app.externalLinkOpenFailedTitle"), &error);
            false
        }
    }
}

pub fn current_directory_open_app_id() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("finder")
    } else if cfg!(windows) {
        Some("explorer")
    } else if cfg!(target_os = "linux") {
        Some("file-manager")
    } else {
        None
    }
}

pub fn can_open_directory_in_native() -> bool {
    current_directory_open_app_id().is_some() && can_open_in_native()
}

pub fn open_directory_in_native(path: &str) -> bool {
    match current_directory_open_app_id() {
        Some(app_id) => open_in_native_app(app_id, path),
        None => false,
    }
}

pub fn open_text_file_in_native(path: &str) -> bool {
    let installed = list_native_open_in_apps(None);
    let app_id = TEXT_EDITOR_IDS
        .iter()
        .find(|id| installed.iter().any(|app| app.id == **id));
    match app_id {
        Some(id) => open_in_native_app(id, path),
        None => false,
    }
}
