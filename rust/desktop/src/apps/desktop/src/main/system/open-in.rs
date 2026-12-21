//! Open-in app detection and launching, ported from
//! apps/desktop/src/main/system/open-in.ts.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::system::win_registry::RegQuery;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenInAppId {
    Typora,
    Vscode,
    VscodeInsiders,
    Cursor,
    Zed,
    Finder,
    Terminal,
    Iterm,
    Ghostty,
    Warp,
    Kitty,
    Xcode,
    Explorer,
    FileManager,
    WindowsTerminal,
    GitBash,
    Safari,
    Chrome,
    Arc,
    Edge,
    Firefox,
    Brave,
    Preview,
}

impl OpenInAppId {
    pub fn as_str(&self) -> &'static str {
        match self {
            OpenInAppId::Typora => "typora",
            OpenInAppId::Vscode => "vscode",
            OpenInAppId::VscodeInsiders => "vscode-insiders",
            OpenInAppId::Cursor => "cursor",
            OpenInAppId::Zed => "zed",
            OpenInAppId::Finder => "finder",
            OpenInAppId::Terminal => "terminal",
            OpenInAppId::Iterm => "iterm",
            OpenInAppId::Ghostty => "ghostty",
            OpenInAppId::Warp => "warp",
            OpenInAppId::Kitty => "kitty",
            OpenInAppId::Xcode => "xcode",
            OpenInAppId::Explorer => "explorer",
            OpenInAppId::FileManager => "file-manager",
            OpenInAppId::WindowsTerminal => "windows-terminal",
            OpenInAppId::GitBash => "git-bash",
            OpenInAppId::Safari => "safari",
            OpenInAppId::Chrome => "chrome",
            OpenInAppId::Arc => "arc",
            OpenInAppId::Edge => "edge",
            OpenInAppId::Firefox => "firefox",
            OpenInAppId::Brave => "brave",
            OpenInAppId::Preview => "preview",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "typora" => OpenInAppId::Typora,
            "vscode" => OpenInAppId::Vscode,
            "vscode-insiders" => OpenInAppId::VscodeInsiders,
            "cursor" => OpenInAppId::Cursor,
            "zed" => OpenInAppId::Zed,
            "finder" => OpenInAppId::Finder,
            "terminal" => OpenInAppId::Terminal,
            "iterm" => OpenInAppId::Iterm,
            "ghostty" => OpenInAppId::Ghostty,
            "warp" => OpenInAppId::Warp,
            "kitty" => OpenInAppId::Kitty,
            "xcode" => OpenInAppId::Xcode,
            "explorer" => OpenInAppId::Explorer,
            "file-manager" => OpenInAppId::FileManager,
            "windows-terminal" => OpenInAppId::WindowsTerminal,
            "git-bash" => OpenInAppId::GitBash,
            "safari" => OpenInAppId::Safari,
            "chrome" => OpenInAppId::Chrome,
            "arc" => OpenInAppId::Arc,
            "edge" => OpenInAppId::Edge,
            "firefox" => OpenInAppId::Firefox,
            "brave" => OpenInAppId::Brave,
            "preview" => OpenInAppId::Preview,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct OpenInAppInfo {
    pub id: OpenInAppId,
    pub label: &'static str,
    pub preferred: bool,
}

impl OpenInAppInfo {
    pub fn to_json(&self) -> serde_json::Value {
        let mut obj = serde_json::json!({ "id": self.id.as_str(), "label": self.label });
        if self.preferred {
            obj["preferred"] = serde_json::Value::Bool(true);
        }
        obj
    }
}

const BROWSER_FILE_EXTS: [&str; 3] = [".html", ".htm", ".svg"];
const PREVIEW_FILE_EXTS: [&str; 13] = [
    ".pdf", ".png", ".jpg", ".jpeg", ".jfif", ".gif", ".webp", ".bmp", ".tiff", ".tif", ".ico", ".heic", ".avif",
];
const WIN_IMAGE_FILE_EXTS: [&str; 9] = [".png", ".jpg", ".jpeg", ".jfif", ".gif", ".webp", ".bmp", ".ico", ".avif"];
const MARKDOWN_FILE_EXTS: [&str; 3] = [".md", ".markdown", ".mdx"];
const EDITOR_IDS: [OpenInAppId; 6] = [
    OpenInAppId::Typora,
    OpenInAppId::Vscode,
    OpenInAppId::VscodeInsiders,
    OpenInAppId::Cursor,
    OpenInAppId::Zed,
    OpenInAppId::Xcode,
];

const MAC_APPS: [(&str, OpenInAppId, Option<&str>); 12] = [
    ("Typora", OpenInAppId::Typora, Some("Typora.app")),
    ("VS Code", OpenInAppId::Vscode, Some("Visual Studio Code.app")),
    ("VS Code Insiders", OpenInAppId::VscodeInsiders, Some("Visual Studio Code - Insiders.app")),
    ("Cursor", OpenInAppId::Cursor, Some("Cursor.app")),
    ("Zed", OpenInAppId::Zed, Some("Zed.app")),
    ("Finder", OpenInAppId::Finder, None),
    ("Terminal", OpenInAppId::Terminal, None),
    ("iTerm2", OpenInAppId::Iterm, Some("iTerm.app")),
    ("Ghostty", OpenInAppId::Ghostty, Some("Ghostty.app")),
    ("Warp", OpenInAppId::Warp, Some("Warp.app")),
    ("kitty", OpenInAppId::Kitty, Some("kitty.app")),
    ("Xcode", OpenInAppId::Xcode, Some("Xcode.app")),
];

const MAC_BROWSERS: [(&str, OpenInAppId, &str); 6] = [
    ("Chrome", OpenInAppId::Chrome, "Google Chrome.app"),
    ("Safari", OpenInAppId::Safari, "Safari.app"),
    ("Arc", OpenInAppId::Arc, "Arc.app"),
    ("Edge", OpenInAppId::Edge, "Microsoft Edge.app"),
    ("Firefox", OpenInAppId::Firefox, "Firefox.app"),
    ("Brave", OpenInAppId::Brave, "Brave Browser.app"),
];

fn ext_of(file_path: Option<&str>) -> String {
    file_path
        .and_then(|p| Path::new(p).extension())
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default()
}

fn is_system_provided(id: OpenInAppId) -> bool {
    matches!(id, OpenInAppId::Finder | OpenInAppId::Terminal)
}

fn resolve_bundle_path(bundle_name: &str, home: &str) -> Option<PathBuf> {
    for dir in ["/Applications", "/System/Applications"] {
        let candidate = Path::new(dir).join(bundle_name);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    let candidate = Path::new(home).join("Applications").join(bundle_name);
    if candidate.exists() {
        return Some(candidate);
    }
    None
}

fn mac_browsers(home: &str) -> Vec<OpenInAppInfo> {
    MAC_BROWSERS
        .iter()
        .filter(|(_, _, bundle)| resolve_bundle_path(bundle, home).is_some())
        .map(|(label, id, _)| OpenInAppInfo { id: *id, label, preferred: true })
        .collect()
}

fn mac_file_extras(ext: &str, home: &str) -> Vec<OpenInAppInfo> {
    if BROWSER_FILE_EXTS.contains(&ext) {
        return mac_browsers(home);
    }
    if PREVIEW_FILE_EXTS.contains(&ext) {
        let preview = if resolve_bundle_path("Preview.app", home).is_some() {
            vec![OpenInAppInfo { id: OpenInAppId::Preview, label: "Preview", preferred: true }]
        } else {
            Vec::new()
        };
        if ext == ".pdf" {
            let mut out = preview;
            out.extend(mac_browsers(home));
            return out;
        }
        return preview;
    }
    Vec::new()
}

fn drop_editors_for_pdf(ext: &str, apps: Vec<OpenInAppInfo>) -> Vec<OpenInAppInfo> {
    if ext != ".pdf" {
        return apps;
    }
    apps.into_iter().filter(|app| !EDITOR_IDS.contains(&app.id)).collect()
}

fn editor_exe_candidates(env: &std::collections::HashMap<String, String>, suffixes: &[&str]) -> Vec<PathBuf> {
    let roots: Vec<PathBuf> = [
        env.get("LOCALAPPDATA").map(|v| Path::new(v).join("Programs")),
        env.get("ProgramFiles").map(PathBuf::from),
        env.get("ProgramFiles(x86)").map(PathBuf::from),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut candidates = Vec::new();
    for suffix in suffixes {
        for root in &roots {
            candidates.push(root.join(suffix));
        }
    }
    candidates
}

fn path_exe_candidates(env: &std::collections::HashMap<String, String>, executable: &str) -> Vec<PathBuf> {
    let path = env.get("Path").or_else(|| env.get("PATH")).cloned().unwrap_or_default();
    path.split(';')
        .filter(|entry| !entry.is_empty())
        .map(|entry| Path::new(entry).join(executable))
        .collect()
}

fn first_existing(paths: Vec<PathBuf>) -> Option<PathBuf> {
    paths.into_iter().find(|p| p.exists())
}

fn expand_windows_env_vars(value: &str, env: &std::collections::HashMap<String, String>) -> String {
    if !value.contains('%') {
        return value.to_string();
    }
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after[..end];
        let replacement = env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone());
        match replacement {
            Some(v) => out.push_str(&v),
            None => {
                out.push('%');
                out.push_str(name);
                out.push('%');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn terminal_command(env: &std::collections::HashMap<String, String>) -> PathBuf {
    let mut candidates = Vec::new();
    if let Some(local) = env.get("LOCALAPPDATA") {
        candidates.push(Path::new(local).join("Microsoft").join("WindowsApps").join("wt.exe"));
    }
    candidates.extend(path_exe_candidates(env, "wt.exe"));
    if let Some(found) = first_existing(candidates) {
        return found;
    }
    Path::new(env.get("SystemRoot").map(String::as_str).unwrap_or(r"C:\Windows"))
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

fn env_map() -> std::collections::HashMap<String, String> {
    std::env::vars().collect()
}

/// `listAvailableOpenInApps` — macOS bundles + Windows install/registry probes.
pub fn list_available_open_in_apps(file_path: Option<&str>) -> Vec<OpenInAppInfo> {
    if cfg!(windows) {
        return windows_open_in_apps(file_path);
    }
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let mut available: Vec<OpenInAppInfo> = MAC_APPS
        .iter()
        .filter(|(_, id, bundle)| {
            is_system_provided(*id) || bundle.is_some_and(|b| resolve_bundle_path(b, &home).is_some())
        })
        .map(|(label, id, _)| OpenInAppInfo { id: *id, label, preferred: false })
        .collect();
    let ext = ext_of(file_path);
    if MARKDOWN_FILE_EXTS.contains(&ext.as_str()) && resolve_bundle_path("Typora.app", &home).is_some() {
        available.insert(0, OpenInAppInfo { id: OpenInAppId::Typora, label: "Typora", preferred: false });
    }
    let mut extras = mac_file_extras(&ext, &home);
    available.append(&mut extras);
    drop_editors_for_pdf(&ext, available)
}

fn windows_open_in_apps(file_path: Option<&str>) -> Vec<OpenInAppInfo> {
    let env = env_map();
    let query = RegQuery::new();
    let ext = ext_of(file_path);
    let mut base = Vec::new();
    for (id, label, exe) in [
        (OpenInAppId::Vscode, "VS Code", r"Microsoft VS Code\Code.exe"),
        (OpenInAppId::VscodeInsiders, "VS Code Insiders", r"Microsoft VS Code Insiders\Code - Insiders.exe"),
        (OpenInAppId::Cursor, "Cursor", r"cursor\Cursor.exe"),
        (OpenInAppId::Zed, "Zed", r"Zed\Zed.exe"),
    ] {
        if first_existing(editor_exe_candidates(&env, &[exe])).is_some()
            || query
                .query(&format!(r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}", exe.rsplit('\\').next().unwrap_or("")), None)
                .is_some()
        {
            base.push(OpenInAppInfo { id, label, preferred: false });
        }
    }
    if env.get("SystemRoot").is_some() {
        base.push(OpenInAppInfo { id: OpenInAppId::Explorer, label: "File Explorer", preferred: false });
    }
    let mut markdown_apps = Vec::new();
    if MARKDOWN_FILE_EXTS.contains(&ext.as_str())
        && first_existing(editor_exe_candidates(&env, &[r"Typora\Typora.exe"])).is_some()
    {
        markdown_apps.push(OpenInAppInfo { id: OpenInAppId::Typora, label: "Typora", preferred: false });
    }
    let is_browser_ext = BROWSER_FILE_EXTS.contains(&ext.as_str())
        || ext == ".pdf"
        || WIN_IMAGE_FILE_EXTS.contains(&ext.as_str());
    if !is_browser_ext {
        let mut out = markdown_apps;
        out.extend(base);
        return out;
    }
    let mut browsers = Vec::new();
    for (id, label, exe) in [
        (OpenInAppId::Chrome, "Chrome", r"Google\Chrome\Application\chrome.exe"),
        (OpenInAppId::Edge, "Edge", r"Microsoft\Edge\Application\msedge.exe"),
        (OpenInAppId::Firefox, "Firefox", r"Mozilla Firefox\firefox.exe"),
        (OpenInAppId::Brave, "Brave", r"BraveSoftware\Brave-Browser\Application\brave.exe"),
    ] {
        let mut candidates = Vec::new();
        if let Some(local) = env.get("LOCALAPPDATA") {
            candidates.push(Path::new(local).join(exe));
        }
        candidates.extend(editor_exe_candidates(&env, &[exe]));
        if first_existing(candidates).is_some() {
            browsers.push(OpenInAppInfo { id, label, preferred: true });
        }
    }
    let mut out = browsers;
    out.extend(markdown_apps);
    out.extend(drop_editors_for_pdf(&ext, base));
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenInResult {
    Ok,
    Err(String),
}

impl OpenInResult {
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            OpenInResult::Ok => serde_json::json!({ "ok": true }),
            OpenInResult::Err(error) => serde_json::json!({ "ok": false, "error": error }),
        }
    }
}

fn run_detached(command: &Path, args: &[String]) -> Result<(), String> {
    Command::new(command)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// `openInApp` — macOS `open -a`, Windows direct exe launch.
pub fn open_in_app(app_id: &str, target_path: &str) -> OpenInResult {
    let Some(id) = OpenInAppId::parse(app_id) else {
        return OpenInResult::Err(format!("unknown open-in app: {app_id}"));
    };
    if id == OpenInAppId::FileManager {
        if !cfg!(target_os = "linux") {
            return OpenInResult::Err("file-manager is only supported on Linux".into());
        }
        if !Path::new(target_path).is_dir() {
            return OpenInResult::Err("file-manager only supports directories".into());
        }
        return match Command::new("xdg-open").arg(target_path).status() {
            Ok(status) if status.success() => OpenInResult::Ok,
            Ok(status) => OpenInResult::Err(format!("xdg-open exited with {status}")),
            Err(e) => OpenInResult::Err(e.to_string()),
        };
    }
    if cfg!(windows) {
        let env = env_map();
        let exe = match id {
            OpenInAppId::Explorer => Some(PathBuf::from("explorer.exe")),
            OpenInAppId::WindowsTerminal => Some(terminal_command(&env)),
            OpenInAppId::Vscode => first_existing(editor_exe_candidates(&env, &[r"Microsoft VS Code\Code.exe"])),
            OpenInAppId::VscodeInsiders => {
                first_existing(editor_exe_candidates(&env, &[r"Microsoft VS Code Insiders\Code - Insiders.exe"]))
            }
            OpenInAppId::Cursor => first_existing(editor_exe_candidates(&env, &[r"cursor\Cursor.exe"])),
            OpenInAppId::Zed => first_existing(editor_exe_candidates(&env, &[r"Zed\Zed.exe"])),
            OpenInAppId::GitBash => first_existing(editor_exe_candidates(&env, &[r"Git\git-bash.exe"])),
            OpenInAppId::Typora => first_existing(editor_exe_candidates(&env, &[r"Typora\Typora.exe"])),
            OpenInAppId::Chrome => first_existing(editor_exe_candidates(&env, &[r"Google\Chrome\Application\chrome.exe"])),
            OpenInAppId::Edge => first_existing(editor_exe_candidates(&env, &[r"Microsoft\Edge\Application\msedge.exe"])),
            OpenInAppId::Firefox => first_existing(editor_exe_candidates(&env, &[r"Mozilla Firefox\firefox.exe"])),
            OpenInAppId::Brave => first_existing(editor_exe_candidates(&env, &[r"BraveSoftware\Brave-Browser\Application\brave.exe"])),
            _ => None,
        };
        let Some(exe) = exe else {
            return OpenInResult::Err("app is not installed".into());
        };
        let args: Vec<String> = match id {
            OpenInAppId::GitBash => vec![format!("--cd={target_path}")],
            OpenInAppId::WindowsTerminal => vec!["-d".into(), target_path.to_string()],
            _ => vec![target_path.to_string()],
        };
        return match run_detached(&exe, &args) {
            Ok(()) => OpenInResult::Ok,
            Err(e) => OpenInResult::Err(e),
        };
    }
    if !cfg!(target_os = "macos") {
        return OpenInResult::Err("open-in is only supported on macOS and Windows".into());
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let bundle = match id {
        OpenInAppId::Typora => Some("Typora.app"),
        OpenInAppId::Vscode => Some("Visual Studio Code.app"),
        OpenInAppId::VscodeInsiders => Some("Visual Studio Code - Insiders.app"),
        OpenInAppId::Cursor => Some("Cursor.app"),
        OpenInAppId::Zed => Some("Zed.app"),
        OpenInAppId::Iterm => Some("iTerm.app"),
        OpenInAppId::Ghostty => Some("Ghostty.app"),
        OpenInAppId::Warp => Some("Warp.app"),
        OpenInAppId::Kitty => Some("kitty.app"),
        OpenInAppId::Xcode => Some("Xcode.app"),
        OpenInAppId::Chrome => Some("Google Chrome.app"),
        OpenInAppId::Safari => Some("Safari.app"),
        OpenInAppId::Arc => Some("Arc.app"),
        OpenInAppId::Edge => Some("Microsoft Edge.app"),
        OpenInAppId::Firefox => Some("Firefox.app"),
        OpenInAppId::Brave => Some("Brave Browser.app"),
        OpenInAppId::Preview => Some("Preview.app"),
        _ => None,
    };
    let args: Vec<String> = if id == OpenInAppId::Finder {
        if Path::new(target_path).is_dir() {
            vec![target_path.to_string()]
        } else {
            vec!["-R".into(), target_path.to_string()]
        }
    } else if id == OpenInAppId::Terminal {
        vec!["-b".into(), "com.apple.Terminal".into(), target_path.to_string()]
    } else {
        let Some(bundle) = bundle else {
            return OpenInResult::Err(format!("unknown open-in app: {app_id}"));
        };
        let Some(path) = resolve_bundle_path(bundle, &home) else {
            return OpenInResult::Err(format!("{app_id} is not installed"));
        };
        vec!["-a".into(), path.to_string_lossy().to_string(), target_path.to_string()]
    };
    match Command::new("open").args(&args).status() {
        Ok(status) if status.success() => OpenInResult::Ok,
        Ok(status) => OpenInResult::Err(format!("open exited with code {status}")),
        Err(e) => OpenInResult::Err(e.to_string()),
    }
}

pub fn open_in_self_checks() -> Result<(), String> {
    // every id round-trips through as_str/parse
    for id in [
        OpenInAppId::Typora,
        OpenInAppId::Vscode,
        OpenInAppId::Finder,
        OpenInAppId::FileManager,
        OpenInAppId::GitBash,
        OpenInAppId::Preview,
    ] {
        if OpenInAppId::parse(id.as_str()) != Some(id) {
            return Err(format!("id round-trip failed: {}", id.as_str()));
        }
    }
    if OpenInAppId::parse("nope").is_some() {
        return Err("parse accepted an unknown id".into());
    }
    // extension sets
    if ext_of(Some("/tmp/a.PDF")) != ".pdf" {
        return Err("ext_of did not lowercase".into());
    }
    if ext_of(None) != "" {
        return Err("ext_of of None should be empty".into());
    }
    // env var expansion
    let mut env = std::collections::HashMap::new();
    env.insert("LOCALAPPDATA".to_string(), "C:/Users/me/AppData/Local".to_string());
    if expand_windows_env_vars("%LOCALAPPDATA%/x", &env) != "C:/Users/me/AppData/Local/x" {
        return Err("expand_windows_env_vars failed".into());
    }
    if expand_windows_env_vars("%NOPE%/x", &env) != "%NOPE%/x" {
        return Err("expand_windows_env_vars should keep unknown vars".into());
    }
    // pdf drops editors
    let apps = vec![
        OpenInAppInfo { id: OpenInAppId::Vscode, label: "VS Code", preferred: false },
        OpenInAppInfo { id: OpenInAppId::Preview, label: "Preview", preferred: true },
    ];
    let kept = drop_editors_for_pdf(".pdf", apps);
    if kept.len() != 1 || kept[0].id != OpenInAppId::Preview {
        return Err("drop_editors_for_pdf kept an editor".into());
    }
    Ok(())
}
