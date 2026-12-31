//! Port of `packages/app-components/src/settings/GlobalAgentsMdSetting.vue` (314 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::useConfirmDialog::{
    ConfirmOptions, ConfirmVariant,
};
use crate::packages::app_core::src::lib::resolve_local_path::resolve_local_path;
use crate::packages::app_components::src::settings::useSettingsSubpage::{
    SettingsSubpage, SettingsSubpageScroller,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/GlobalAgentsMdSetting.vue";
pub const TS_LINES: usize = 314;

pub const TS_FUNCTIONS: &[&str] = &[
    "statusText",
    "errorMessage",
    "confirmDiscard",
    "reset",
    "load",
    "openPage",
    "onBack",
    "onDraftChange",
    "onSave",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn is_dirty(loading: bool, load_error: &str, draft: &str, saved: &str) -> bool {
    !loading && load_error.is_empty() && draft != saved
}

pub fn global_agents_md_setting_el(title: &str, path: &str, dirty: bool, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(if dirty { th.accent } else { th.line })
        .bg(th.surface)
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(title.to_string()))
        .child(div().text_size(px(11.)).text_color(th.faint).truncate().child(path.to_string()))
}

pub fn normalize_line_endings(content: &str) -> String {
    content.replace("\r\n", "\n").replace('\r', "\n")
}

fn detect_line_ending(content: &str) -> &'static str {
    if content.contains("\r\n") {
        "\r\n"
    } else if content.contains('\r') {
        "\r"
    } else {
        "\n"
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostTextFile {
    pub path: String,
    pub content: String,
    pub revision: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostTextWriteResult {
    pub revision: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GlobalAgentsMdEvent {
    OpenChange(bool),
    DirtyChange(bool),
    Toast {
        layout: String,
        mode: String,
        variant: String,
        title: String,
    },
}

pub trait GlobalAgentsMdHost {
    fn load_server_home(&mut self) -> Result<String, String>;
    fn read_host_text_file(&mut self, path: &str) -> Result<HostTextFile, String>;
    fn write_host_text_file(
        &mut self,
        path: &str,
        content: &str,
        revision: Option<&str>,
    ) -> Result<HostTextWriteResult, String>;
    fn confirm_discard(&mut self, options: &ConfirmOptions) -> bool;
}

#[derive(Default)]
pub struct DesktopGlobalAgentsMdHost;

impl GlobalAgentsMdHost for DesktopGlobalAgentsMdHost {
    fn load_server_home(&mut self) -> Result<String, String> {
        std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).map_err(|e| e.to_string())
    }
    fn read_host_text_file(&mut self, path: &str) -> Result<HostTextFile, String> {
        let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        Ok(HostTextFile { path: path.to_string(), content, revision: None })
    }
    fn write_host_text_file(&mut self, path: &str, content: &str, _revision: Option<&str>) -> Result<HostTextWriteResult, String> {
        std::fs::write(path, content).map_err(|e| e.to_string())?;
        Ok(HostTextWriteResult { revision: None })
    }
    fn confirm_discard(&mut self, _options: &ConfirmOptions) -> bool { false }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GlobalAgentsMdSettingState {
    pub page: SettingsSubpage<String>,
    pub draft: String,
    pub saved_content: String,
    pub file_path: String,
    pub revision: Option<String>,
    pub loading: bool,
    pub saving: bool,
    pub load_error: String,
    pub save_error: String,
    pub operation_generation: u64,
    pub line_ending: String,
    pub events: Vec<GlobalAgentsMdEvent>,
    pub last_open_emitted: bool,
    pub last_dirty_emitted: bool,
}

impl Default for GlobalAgentsMdSettingState {
    fn default() -> Self {
        Self {
            page: SettingsSubpage::new(),
            draft: String::new(),
            saved_content: String::new(),
            file_path: String::new(),
            revision: None,
            loading: false,
            saving: false,
            load_error: String::new(),
            save_error: String::new(),
            operation_generation: 0,
            line_ending: "\n".to_string(),
            events: vec![
                GlobalAgentsMdEvent::OpenChange(false),
                GlobalAgentsMdEvent::DirtyChange(false),
            ],
            last_open_emitted: false,
            last_dirty_emitted: false,
        }
    }
}

impl GlobalAgentsMdSettingState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open(&self) -> bool {
        self.page.page.is_some()
    }

    pub fn dirty(&self) -> bool {
        is_dirty(self.loading, &self.load_error, &self.draft, &self.saved_content)
    }

    pub fn status_text(&self, locale: Locale) -> String {
        if self.dirty() {
            return t(locale, "settings.globalAgentsMdUnsaved").to_string();
        }
        if self.revision.is_none() && !self.loading && self.load_error.is_empty() {
            return t(locale, "settings.globalAgentsMdCreateHint").to_string();
        }
        String::new()
    }

    fn emit_watch_changes(&mut self) {
        let open = self.open();
        if open != self.last_open_emitted {
            self.last_open_emitted = open;
            self.events.push(GlobalAgentsMdEvent::OpenChange(open));
        }
        let dirty = self.dirty();
        if dirty != self.last_dirty_emitted {
            self.last_dirty_emitted = dirty;
            self.events.push(GlobalAgentsMdEvent::DirtyChange(dirty));
        }
    }

    pub fn confirm_discard(
        &mut self,
        host: &mut dyn GlobalAgentsMdHost,
        locale: Locale,
    ) -> bool {
        if !self.dirty() {
            return true;
        }
        let options = ConfirmOptions {
            title: t(locale, "settings.globalAgentsMdDiscardTitle").to_string(),
            message: Some(t(locale, "settings.globalAgentsMdDiscardMessage").to_string()),
            confirm_label: Some(t(locale, "settings.globalAgentsMdDiscardConfirm").to_string()),
            cancel_label: Some(t(locale, "common.cancel").to_string()),
            variant: Some(ConfirmVariant::Danger),
            ..ConfirmOptions::default()
        };
        host.confirm_discard(&options)
    }

    pub fn reset(&mut self) {
        self.operation_generation += 1;
        self.page.reset();
        self.draft.clear();
        self.saved_content.clear();
        self.file_path.clear();
        self.revision = None;
        self.loading = false;
        self.saving = false;
        self.load_error.clear();
        self.save_error.clear();
        self.emit_watch_changes();
    }

    pub fn load(&mut self, host: &mut dyn GlobalAgentsMdHost) {
        self.operation_generation += 1;
        let generation = self.operation_generation;
        self.loading = true;
        self.saving = false;
        self.load_error.clear();
        self.save_error.clear();
        self.emit_watch_changes();
        let result = (|| -> Result<(), String> {
            let home = host.load_server_home()?;
            if generation != self.operation_generation {
                return Ok(());
            }
            let path = resolve_local_path(&home, "AGENTS.md");
            let result = host.read_host_text_file(&path)?;
            if generation != self.operation_generation {
                return Ok(());
            }
            self.line_ending = detect_line_ending(&result.content).to_string();
            self.draft = normalize_line_endings(&result.content);
            self.saved_content = self.draft.clone();
            self.file_path = result.path;
            self.revision = result.revision;
            Ok(())
        })();
        if let Err(error) = result {
            if generation == self.operation_generation {
                self.load_error = error;
            }
        }
        if generation == self.operation_generation {
            self.loading = false;
        }
        self.emit_watch_changes();
    }

    pub fn open_page(
        &mut self,
        host: &mut dyn GlobalAgentsMdHost,
        origin: Option<u64>,
    ) {
        self.page.open(
            "globalAgentsMd".to_string(),
            origin,
            None::<&mut dyn SettingsSubpageScroller>,
        );
        self.emit_watch_changes();
        self.load(host);
    }

    pub fn on_back(&mut self, host: &mut dyn GlobalAgentsMdHost, locale: Locale) -> bool {
        if self.saving || !self.confirm_discard(host, locale) {
            return false;
        }
        self.operation_generation += 1;
        self.page.back(None::<&mut dyn SettingsSubpageScroller>);
        self.draft.clear();
        self.saved_content.clear();
        self.emit_watch_changes();
        true
    }

    pub fn on_draft_change(&mut self, value: &str) {
        self.draft = value.to_string();
        self.save_error.clear();
        self.emit_watch_changes();
    }

    pub fn on_save(
        &mut self,
        host: &mut dyn GlobalAgentsMdHost,
        locale: Locale,
    ) -> bool {
        if !self.dirty() || self.saving {
            return false;
        }
        let generation = self.operation_generation;
        let content = self.draft.clone();
        self.saving = true;
        self.save_error.clear();
        self.emit_watch_changes();
        let file_content = if self.line_ending == "\n" {
            content.clone()
        } else {
            content.replace('\n', &self.line_ending)
        };
        let result = host.write_host_text_file(&self.file_path, &file_content, self.revision.as_deref());
        let success = match result {
            Ok(write) => {
                if generation == self.operation_generation {
                    self.saved_content = content.clone();
                    self.revision = write.revision;
                    if self.draft == content {
                        self.events.push(GlobalAgentsMdEvent::Toast {
                            layout: "bar".to_string(),
                            mode: "replace".to_string(),
                            variant: "success".to_string(),
                            title: t(locale, "settings.globalAgentsMdSaved").to_string(),
                        });
                    }
                }
                true
            }
            Err(error) => {
                if generation == self.operation_generation {
                    self.save_error = error;
                }
                false
            }
        };
        if generation == self.operation_generation {
            self.saving = false;
        }
        self.emit_watch_changes();
        success
    }

    pub fn on_unmounted(&mut self) {
        self.operation_generation += 1;
        self.events.push(GlobalAgentsMdEvent::OpenChange(false));
        self.events.push(GlobalAgentsMdEvent::DirtyChange(false));
        self.last_open_emitted = false;
        self.last_dirty_emitted = false;
    }

    pub fn error_message(&self, err: &str) -> String {
        err.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        home: Result<String, String>,
        file: Result<HostTextFile, String>,
        write: Result<HostTextWriteResult, String>,
        writes: Vec<(String, String, Option<String>)>,
        confirm_result: bool,
        confirm_calls: usize,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                home: Ok("/home/moon".into()),
                file: Ok(HostTextFile {
                    path: "/home/moon/AGENTS.md".into(),
                    content: "line1\r\nline2\r\n".into(),
                    revision: Some("rev1".into()),
                }),
                write: Ok(HostTextWriteResult { revision: Some("rev2".into()) }),
                writes: Vec::new(),
                confirm_result: true,
                confirm_calls: 0,
            }
        }
    }

    impl GlobalAgentsMdHost for Host {
        fn load_server_home(&mut self) -> Result<String, String> {
            self.home.clone()
        }
        fn read_host_text_file(&mut self, _path: &str) -> Result<HostTextFile, String> {
            self.file.clone()
        }
        fn write_host_text_file(
            &mut self,
            path: &str,
            content: &str,
            revision: Option<&str>,
        ) -> Result<HostTextWriteResult, String> {
            self.writes
                .push((path.to_string(), content.to_string(), revision.map(str::to_string)));
            self.write.clone()
        }
        fn confirm_discard(&mut self, _options: &ConfirmOptions) -> bool {
            self.confirm_calls += 1;
            self.confirm_result
        }
    }

    #[core::prelude::v1::test]
    fn detects_dirty_agents_md_and_normalizes_crlf() {
        assert!(is_dirty(false, "", "a", "b"));
        assert!(!is_dirty(true, "", "a", "b"));
        assert!(!is_dirty(false, "err", "a", "b"));
        assert_eq!(normalize_line_endings("a\r\nb\rc"), "a\nb\nc");
        assert_eq!(detect_line_ending("a\r\nb"), "\r\n");
        assert_eq!(detect_line_ending("a\rb"), "\r");
        assert_eq!(detect_line_ending("ab"), "\n");
    }

    #[core::prelude::v1::test]
    fn opens_loads_detects_dirty_and_preserves_line_endings_on_save() {
        let mut host = Host::default();
        let mut state = GlobalAgentsMdSettingState::new();
        assert!(!state.open());
        assert!(!state.dirty());
        state.open_page(&mut host, None);
        assert!(state.open());
        assert!(!state.loading);
        assert_eq!(state.file_path, "/home/moon/AGENTS.md");
        assert_eq!(state.draft, "line1\nline2\n");
        assert_eq!(state.saved_content, state.draft);
        assert_eq!(state.revision.as_deref(), Some("rev1"));
        assert_eq!(state.line_ending, "\r\n");
        assert_eq!(state.status_text(Locale::En), "");
        assert!(state.events.iter().any(|event| matches!(event, GlobalAgentsMdEvent::OpenChange(true))));

        state.on_draft_change("line1\nline2 changed\n");
        assert!(state.dirty());
        assert_eq!(state.status_text(Locale::En), t(Locale::En, "settings.globalAgentsMdUnsaved"));
        assert!(state.on_save(&mut host, Locale::En));
        assert_eq!(host.writes.len(), 1);
        assert_eq!(host.writes[0].0, "/home/moon/AGENTS.md");
        assert_eq!(host.writes[0].1, "line1\r\nline2 changed\r\n");
        assert_eq!(host.writes[0].2.as_deref(), Some("rev1"));
        assert_eq!(state.revision.as_deref(), Some("rev2"));
        assert!(!state.dirty());
        assert!(state.events.iter().any(|event| matches!(
            event,
            GlobalAgentsMdEvent::Toast { variant, title, .. }
                if variant == "success" && title == t(Locale::En, "settings.globalAgentsMdSaved")
        )));
    }

    #[core::prelude::v1::test]
    fn handles_discard_confirm_errors_reset_and_unmount() {
        let mut host = Host::default();
        host.file = Ok(HostTextFile {
            path: "/home/moon/AGENTS.md".into(),
            content: String::new(),
            revision: None,
        });
        let mut state = GlobalAgentsMdSettingState::new();
        state.open_page(&mut host, None);
        assert_eq!(
            state.status_text(Locale::En),
            t(Locale::En, "settings.globalAgentsMdCreateHint")
        );
        state.on_draft_change("new");
        host.confirm_result = false;
        assert!(!state.on_back(&mut host, Locale::En));
        assert!(state.open());
        host.confirm_result = true;
        assert!(state.on_back(&mut host, Locale::En));
        assert!(!state.open());
        assert_eq!(state.draft, "");
        assert_eq!(state.saved_content, "");

        host.file = Err("read failed".into());
        state.load(&mut host);
        assert_eq!(state.load_error, "read failed");
        assert!(!state.dirty());
        state.on_draft_change("x");
        assert!(!state.dirty());

        host.file = Ok(HostTextFile {
            path: "/home/moon/AGENTS.md".into(),
            content: "abc".into(),
            revision: Some("r".into()),
        });
        state.load(&mut host);
        state.on_draft_change("changed");
        host.write = Err("write failed".into());
        assert!(!state.on_save(&mut host, Locale::En));
        assert_eq!(state.save_error, "write failed");
        assert!(!state.saving);
        state.reset();
        assert!(!state.open());
        assert_eq!(state.operation_generation, 5);
        state.on_unmounted();
        assert!(state.events.iter().rev().take(2).any(|e| matches!(e, GlobalAgentsMdEvent::DirtyChange(false))));
    }
}
