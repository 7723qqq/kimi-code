//! Open URL / reveal in app (renderer/lib/openIn.ts).

use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;



pub fn open_url(url: &str) {
    let _ = try_open_url(url);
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
        return Err(tr_fmt(initial_locale(), "拒绝打开非 http(s) 地址: {}", &[(&url[..url.len().min(80)]).to_string()]));
    }
    if url.starts_with('-') || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("地址包含空白/控制字符或以 - 开头".to_string());
    }
    spawn_url_handler(url)
}

pub fn open_local_path(path: &str) {
    let _ = spawn_url_handler(path);
}

pub fn open_in_app_local(app_id: &str, path: &str) {
    let spawn = |program: &str, args: &[&str]| {
        let _ = std::process::Command::new(program).args(args).spawn();
    };
    match app_id {
        "vscode" | "cursor" => {
            let binary = if app_id == "vscode" { "code" } else { "cursor" };
            #[cfg(windows)]
            {
                let mut resolved: Option<std::path::PathBuf> = None;
                'outer: for dir in std::env::var_os("PATH")
                    .unwrap_or_default()
                    .to_string_lossy()
                    .split(';')
                {
                    if dir.is_empty() {
                        continue;
                    }
                    for ext in std::env::var("PATHEXT")
                        .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string())
                        .split(';')
                    {
                        if ext.is_empty() {
                            continue;
                        }
                        let cand = std::path::Path::new(dir).join(format!("{binary}{ext}"));
                        if cand.exists() {
                            resolved = Some(cand);
                            break 'outer;
                        }
                    }
                    let bare = std::path::Path::new(dir).join(binary);
                    if bare.exists() {
                        resolved = Some(bare);
                        break;
                    }
                }
                match resolved {
                    Some(p) => {
                        let _ = std::process::Command::new(&p).arg(path).spawn();
                    }
                    None => spawn("cmd", &["/C", binary, path]),
                }
            }
            #[cfg(not(windows))]
            {
                spawn(binary, &[path]);
            }
        }
        "finder" => {
            #[cfg(target_os = "macos")]
            {
                spawn("open", &[path]);
            }
            #[cfg(windows)]
            {
                spawn("explorer.exe", &[path]);
            }
            #[cfg(all(not(windows), not(target_os = "macos")))]
            {
                spawn("xdg-open", &[path]);
            }
        }
        "iterm" | "terminal" => {
            #[cfg(target_os = "macos")]
            {
                let app = if app_id == "iterm" { "iTerm" } else { "Terminal" };
                spawn("open", &["-a", app, path]);
            }
            #[cfg(not(target_os = "macos"))]
            {
                open_local_path(path);
            }
        }
        _ => open_local_path(path),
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
