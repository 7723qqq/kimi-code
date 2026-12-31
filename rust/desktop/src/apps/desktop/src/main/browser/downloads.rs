//! Port of `apps/desktop/src/main/browser/downloads.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/downloads.ts";
pub const TS_LINES: usize = 64;

pub trait DownloadDeps {
    fn show_save_dialog(&mut self, default_path: &str) -> Option<String>;
    fn downloads_dir(&self) -> &str;
}

pub struct DesktopDownloadDeps {
    pub downloads_dir: String,
    pub selected_path: Option<String>,
}

impl Default for DesktopDownloadDeps {
    fn default() -> Self {
        Self {
            downloads_dir: crate::apps::desktop::src::main::home::kimi_home()
                .join("downloads")
                .to_string_lossy()
                .to_string(),
            selected_path: None,
        }
    }
}

impl DownloadDeps for DesktopDownloadDeps {
    fn show_save_dialog(&mut self, default_path: &str) -> Option<String> {
        self.selected_path.clone().or_else(|| Some(default_path.to_string()))
    }
    fn downloads_dir(&self) -> &str { &self.downloads_dir }
}

pub trait DownloadItem {
    fn filename(&self) -> String;
    fn cancel(&mut self);
    fn set_save_path(&mut self, path: &str);
    fn once_done(&mut self, callback: Box<dyn FnOnce(&str)>);
}

pub trait DownloadSession {
    fn session_identity(&self) -> usize;
    fn on_will_download(&mut self, handler: Box<dyn FnMut(&mut dyn DownloadItem)>);
}

fn installed_sessions() -> &'static Mutex<HashSet<usize>> {
    static INSTALLED: OnceLock<Mutex<HashSet<usize>>> = OnceLock::new();
    INSTALLED.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn install_download_handler(session: &mut impl DownloadSession, deps: &mut (impl DownloadDeps + 'static)) {
    let id = session.session_identity();
    if !installed_sessions().lock().unwrap().insert(id) {
        return;
    }
    let mut last_dir = deps.downloads_dir().to_string();
    let save_dialog_deps = deps as *mut dyn DownloadDeps;
    session.on_will_download(Box::new(move |item| {
        let filename = item.filename();
        let default_path = join_path(&last_dir, &filename);
        let target: Option<String> = unsafe { (&mut *save_dialog_deps).show_save_dialog(&default_path) };
        match target {
            None => item.cancel(),
            Some(target) => {
                item.set_save_path(&target);
                last_dir = dirname(&target);
            }
        }
    }));
}

fn join_path(dir: &str, name: &str) -> String {
    let sep = if dir.contains('\\') { '\\' } else { '/' };
    if dir.ends_with(['/', '\\']) {
        format!("{dir}{name}")
    } else {
        format!("{dir}{sep}{name}")
    }
}

fn dirname(path: &str) -> String {
    match path.rfind(['/', '\\']) {
        Some(0) => path[..1].to_string(),
        Some(index) => path[..index].to_string(),
        None => ".".to_string(),
    }
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn extname(filename: &str) -> &str {
    let Some(dot) = filename.rfind('.') else { return ""; };
    if dot == 0 { "" } else { &filename[dot..] }
}

pub fn reserve_automatic_download_path(raw_filename: &str, directory: &str) -> std::io::Result<(PathBuf, fs::Metadata)> {
    let basename_value = basename(raw_filename);
    let filename = if basename_value.is_empty() { "download".to_string() } else { basename_value.to_string() };
    let extension = extname(&filename).to_string();
    let stem = filename[..filename.len() - extension.len()].to_string();
    fs::create_dir_all(directory)?;
    let mut index = 0u64;
    let (destination, reservation) = loop {
        let candidate = if index == 0 { PathBuf::from(join_path(directory, &filename)) } else { PathBuf::from(join_path(directory, &format!("{stem} ({index}){extension}"))) };
        match OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(file) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
                }
                let meta = file.metadata()?;
                break (candidate, meta);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => index += 1,
            Err(error) => return Err(error),
        }
    };
    Ok((destination, reservation))
}

pub fn set_automatic_download_path(item: &mut dyn DownloadItem, directory: &str) -> std::io::Result<()> {
    let (destination, reservation) = reserve_automatic_download_path(&item.filename(), directory)?;
    let destination_string = destination.to_string_lossy().to_string();
    let destination_for_release = destination.clone();
    let release = move || -> std::io::Result<()> {
        match fs::symlink_metadata(&destination_for_release) {
            Ok(current) => {
                #[cfg(unix)]
                let same = {
                    use std::os::unix::fs::MetadataExt;
                    current.ino() == reservation.ino() && current.dev() == reservation.dev() && current.len() == 0
                };
                #[cfg(not(unix))]
                let same = current.len() == 0;
                if same { let _ = fs::remove_file(&destination_for_release); }
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    };
    item.once_done(Box::new(move |state| {
        if state != "completed" {
            let _ = release();
        }
    }));
    item.set_save_path(&destination_string);
    let _ = Path::new(&destination_string);
    Ok(())
}

pub fn release_reserved_if_failed(destination: &str, completed: bool) {
    if completed { return; }
    if let Ok(meta) = fs::symlink_metadata(destination) {
        if meta.len() == 0 {
            let _ = fs::remove_file(destination);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Item { name: String, cancelled: bool, path: Option<String>, done: Option<Box<dyn FnOnce(&str)>> }
    impl DownloadItem for Item {
        fn filename(&self) -> String { self.name.clone() }
        fn cancel(&mut self) { self.cancelled = true; }
        fn set_save_path(&mut self, path: &str) { self.path = Some(path.to_string()); }
        fn once_done(&mut self, callback: Box<dyn FnOnce(&str)>) { self.done = Some(callback); }
    }
    struct Deps { dir: String, picks: Vec<Option<String>> }
    impl DownloadDeps for Deps {
        fn show_save_dialog(&mut self, _: &str) -> Option<String> { if self.picks.is_empty() { None } else { self.picks.remove(0) } }
        fn downloads_dir(&self) -> &str { &self.dir }
    }
    #[derive(Default)]
    struct Session { handlers: Vec<Box<dyn FnMut(&mut dyn DownloadItem)>>, id: usize }
    impl DownloadSession for Session {
        fn session_identity(&self) -> usize { self.id }
        fn on_will_download(&mut self, handler: Box<dyn FnMut(&mut dyn DownloadItem)>) { self.handlers.push(handler); }
    }

    #[core::prelude::v1::test]
    fn installs_handler_and_reserves_unique_download_paths() {
        let mut session = Session { handlers: vec![], id: 424242 };
        let mut deps = Deps { dir: "/tmp/down".into(), picks: vec![Some("/tmp/out/a.txt".into())] };
        install_download_handler(&mut session, &mut deps);
        install_download_handler(&mut session, &mut deps);
        assert_eq!(session.handlers.len(), 1);
        let mut item = Box::new(Item { name: "x.bin".into(), cancelled: false, path: None, done: None });
        (session.handlers[0])(&mut *item);
        assert_eq!(item.path.as_deref(), Some("/tmp/out/a.txt"));
        let mut deps2 = Deps { dir: "/tmp/down".into(), picks: vec![None] };
        let mut session2 = Session { handlers: vec![], id: 424243 };
        install_download_handler(&mut session2, &mut deps2);
        let mut item2 = Box::new(Item { name: "x.bin".into(), cancelled: false, path: None, done: None });
        (session2.handlers[0])(&mut *item2);
        assert!(item2.cancelled);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let root = std::env::temp_dir().join(format!("kimi-dl-test-{}-{nanos}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut first = Box::new(Item { name: "../report.tar.gz".into(), cancelled: false, path: None, done: None });
        set_automatic_download_path(&mut *first, root.to_str().unwrap()).unwrap();
        let mut second = Box::new(Item { name: "report.tar.gz".into(), cancelled: false, path: None, done: None });
        set_automatic_download_path(&mut *second, root.to_str().unwrap()).unwrap();
        assert!(second.path.as_deref().unwrap().ends_with("report.tar (1).gz"), "{:?}", second.path);
        assert!(first.path.as_deref().unwrap().ends_with("report.tar.gz"));
        let _ = fs::remove_dir_all(&root);
    }
}