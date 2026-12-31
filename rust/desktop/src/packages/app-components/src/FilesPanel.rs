//! Desktop methods ported from FilesPanel.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use crate::packages::app_components::src::FileTreeSidebarFrame::{FileTreeSidebarFrameState, TREE_WIDTH_KEY};

#[derive(Clone, Debug)]
struct FilesPanelContext {
    owner: String,
    path: PathBuf,
    directory: bool,
    deleted: bool,
    position: Point<Pixels>,
}

#[derive(Clone, Copy)]
struct FileTreeResize {
    start_x: f32,
    start_width: f64,
    reverse: bool,
}

#[derive(Default)]
struct FilesPanelUi {
    owner: String,
    bounds: Bounds<Pixels>,
    context: Option<FilesPanelContext>,
    position_open: bool,
    initialized: bool,
    tree: FileTreeSidebarFrameState,
    tree_resize: Option<FileTreeResize>,
    tree_resize_focus: Option<FocusHandle>,
}

impl FilesPanelUi {
    fn sync_owner(&mut self, owner: &str) {
        if self.owner != owner {
            self.owner = owner.to_string();
            self.context = None;
            self.position_open = false;
            self.tree_resize = None;
        }
    }

    fn resize_tree(&mut self, x: f32) -> bool {
        let Some(drag) = self.tree_resize else { return false; };
        let delta = f64::from(x - drag.start_x) * if drag.reverse { -1. } else { 1. };
        self.tree.set_width(drag.start_width + delta);
        true
    }

    fn context_for(&self, owner: &str) -> Option<FilesPanelContext> {
        self.context.as_ref().filter(|target| target.owner == owner).cloned()
    }
}

thread_local! {
    static FILES_PANEL_UI: std::cell::RefCell<FilesPanelUi> = std::cell::RefCell::new(FilesPanelUi::default());
}

fn files_context_actions(directory: bool, deleted: bool) -> Vec<(&'static str, &'static str)> {
    let mut actions = Vec::new();
    if !deleted {
        if !directory { actions.push(("preview", "filePreview.preview")); }
        actions.push(("open", "filePreview.openInEditor"));
        actions.push(("reveal", "filePreview.reveal"));
        actions.push(("quote", "selection.addToChat"));
    }
    actions.push(("copy", "fileTree.copyPath"));
    actions
}

fn files_context_command(owner: &str, path: &str, action: &str) -> Option<UiCmd> {
    if owner.is_empty() { return None; }
    match action {
        "open" => Some(UiCmd::FsOpen(owner.to_string(), path.to_string())),
        "reveal" => Some(UiCmd::FsReveal(owner.to_string(), path.to_string())),
        _ => None,
    }
}

impl Desktop {
    pub(crate) fn files_tree_resize_move(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let resizing = FILES_PANEL_UI.with(|state| state.borrow_mut().resize_tree(f32::from(position.x)));
        if resizing { cx.notify(); }
        resizing
    }

    pub(crate) fn files_tree_resize_finish(&mut self, cx: &mut Context<Self>) {
        let width = FILES_PANEL_UI.with(|state| {
            let mut state = state.borrow_mut();
            state.tree_resize.take().map(|_| state.tree.width)
        });
        if let Some(width) = width {
            self.tm_write_pref(TREE_WIDTH_KEY, json!(width));
            cx.notify();
        }
    }

    fn files_context_action(&mut self, target: &FilesPanelContext, action: &str, cx: &mut Context<Self>) {
        FILES_PANEL_UI.with(|state| state.borrow_mut().context = None);
        if self.selected.clone().unwrap_or_default() != target.owner
            || !files_context_actions(target.directory, target.deleted).iter().any(|(id, _)| *id == action) { return; }
        let path = target.path.to_string_lossy().replace('\\', "/");
        match action {
            "preview" => self.select_preview(target.path.clone()),
            "open" | "reveal" => {
                if let Some(command) = files_context_command(&target.owner, &path, action) {
                    let _ = self.cmd_tx.send(command);
                } else {
                    let path = if action == "reveal" { target.path.parent().unwrap_or(&target.path) } else { &target.path };
                    open_local_path(&path.to_string_lossy());
                }
            }
            "quote" => {
                let current = self.input.read(cx).value().to_string();
                let separator = if current.is_empty() || current.ends_with(char::is_whitespace) { "" } else { " " };
                self.input_refill_pending = Some(format!("{current}{separator}{} ", serialize_path_mention(&path, target.directory)));
            }
            "copy" => {
                let absolute = crate::packages::app_components::src::chat::fileContextMenu::lexical_absolute(&path, &self.session_workspace_root());
                cx.write_to_clipboard(ClipboardItem::new_string(absolute));
            }
            _ => {}
        }
        cx.notify();
    }

    fn files_context_menu_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (target, bounds) = FILES_PANEL_UI.with(|state| {
            let state = state.borrow();
            (state.context_for(self.selected.as_deref().unwrap_or("")), state.bounds)
        });
        let target = target?;
        let actions = files_context_actions(target.directory, target.deleted);
        let height = actions.len() as f32 * 30. + 12.;
        let left = f32::from(target.position.x - bounds.left()).clamp(4., (f32::from(bounds.size.width) - 232.).max(4.));
        let top = f32::from(target.position.y - bounds.top()).clamp(4., (f32::from(bounds.size.height) - height).max(4.));
        let mut menu = div().id("files-context-menu").role(Role::Menu).absolute().left(px(left)).top(px(top))
            .w(px(228.)).rounded(px(8.)).bg(th.bg).border(px(1.)).border_color(th.line).shadow_lg()
            .p(px(4.)).flex().flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up_out(MouseButton::Left, cx.listener(|_this, _, _, cx| {
                FILES_PANEL_UI.with(|state| state.borrow_mut().context = None);
                cx.notify();
            }));
        for (action, key) in actions {
            let target = target.clone();
            menu = menu.child(div().id(SharedString::from(format!("files-context-{action}"))).role(Role::MenuItem)
                .h(px(30.)).px(px(8.)).rounded(px(5.)).cursor_pointer().hover(|row| row.bg(th.hover))
                .text_size(px(12.)).text_color(th.text).child(t(self.locale(), key))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.files_context_action(&target, action, cx);
                })));
        }
        Some(gpui_kit::deferred(menu).into_any_element())
    }

    pub fn pick_tree_root(&mut self, root: PathBuf) {
        self.files_root = Some(root);
    }

    pub fn restore_preview(&mut self, key: Option<&str>) {
        let Some(key) = key else { return };
        if let Some((path, kind)) = self.preview_memory.get(key).cloned() {
            self.preview_path = Some(path);
            self.preview_kind = Some(kind);
        }
    }

    pub fn on_select_file(&mut self, path: PathBuf) {
        self.select_preview(path);
    }

    pub fn on_open_file(&mut self, target: PathBuf) {
        self.select_preview(target);
    }

    pub fn session_files_root(&self) -> Option<PathBuf> {
        let sel = self.selected.as_ref()?;
        let row = self.sessions.iter().find(|s| &s.id == sel);
        let raw = row
            .map(|r| {
                if !r.workspace_root.is_empty() {
                    r.workspace_root.clone()
                } else if !r.cwd.is_empty() {
                    r.cwd.clone()
                } else {
                    workspace_root()
                }
            })
            .unwrap_or_else(workspace_root);
        Some(PathBuf::from(raw))
    }

    pub fn files_init_for_selected(&mut self) {
        let owner = self.selected.clone().unwrap_or_default();
        if self.files_root_owner.as_deref() == Some(owner.as_str()) && self.files_root.is_some() {
            return;
        }
        self.files_children.clear();
        self.files_expanded.clear();
        self.preview_path = None;
        self.preview_kind = None;
        self.files_root_owner = Some(owner.clone());
        if let Some((pp, pk)) = self.preview_memory.get(&owner).cloned() {
            self.preview_path = Some(pp);
            self.preview_kind = Some(pk);
        }
        if let Some(sid) = self.selected.clone() {
            if !sid.is_empty() {
                let _ = self.cmd_tx.send(UiCmd::FsList(sid, ".".to_string()));
                self.files_root = Some(PathBuf::from("."));
                return;
            }
        }
        if let Some(root) = self.session_files_root() {
            let kids = load_dir_entries(&root);
            self.files_children.insert(root.clone(), kids);
            self.files_root = Some(root);
        } else {
            self.files_root = None;
        }
    }

    pub fn files_fixture_select(&mut self) {
        let Some(root) = self.files_root.clone() else { return };
        let Some(kids) = self.files_children.get(&root).cloned() else { return };
        let pick = kids
            .iter()
            .find(|e| !e.is_dir && e.name.eq_ignore_ascii_case("README.md"))
            .or_else(|| kids.iter().find(|e| !e.is_dir));
        if let Some(entry) = pick {
            let path = entry.path.clone();
            self.select_preview(path);
        }
    }

    pub fn files_visible_rows(&self) -> Vec<(usize, FileEntry)> {
        let mut out: Vec<(usize, FileEntry)> = Vec::new();
        if let Some(root) = &self.files_root {
            if let Some(kids) = self.files_children.get(root).cloned() {
                for kid in &kids {
                    collect_file_rows(&self.files_children, &self.files_expanded, kid, 0, &mut out);
                }
            }
        }
        out
    }

    pub fn select_preview(&mut self, path: PathBuf) {
        self.preview_truncated = None;
        if let (Some(prev_path), Some(prev_kind)) =
            (self.preview_path.clone(), self.preview_kind.clone())
        {
            self.preview_memory.insert(
                self.selected.clone().unwrap_or_default(),
                (prev_path, prev_kind),
            );
        }
        let server_mode = self.files_root.as_deref() == Some(Path::new("."));
        if server_mode {
            if let Some(sid) = self.selected.clone() {
                if !sid.is_empty() {
                    self.preview_path = Some(path.clone());
                    let rel = path.to_string_lossy().replace('\\', "/");
                    let _ = self.cmd_tx.send(UiCmd::FsRead(sid, rel));
                    return;
                }
            }
        }
        self.preview_kind = Some(load_preview(&path));
        self.preview_path = Some(path);
    }

    pub fn toggle_file_dir(&mut self, path: PathBuf) {
        if self.files_expanded.remove(&path) {
            return;
        }
        if !self.files_children.contains_key(&path) {
            let server_mode = self.files_root.as_deref() == Some(Path::new("."));
            if server_mode {
                if let Some(sid) = self.selected.clone() {
                    let rel = path.to_string_lossy().replace('\\', "/");
                    let _ = self.cmd_tx.send(UiCmd::FsList(sid, rel));
                }
            } else {
                let kids = load_dir_entries(&path);
                self.files_children.insert(path.clone(), kids);
            }
        }
        self.files_expanded.insert(path);
    }

    pub fn panel_files_page(&mut self, th: Theme, base: &TextStyle, cx: &mut Context<Self>) -> AnyElement {
        let owner = self.selected.clone().unwrap_or_default();
        FILES_PANEL_UI.with(|state| {
            let mut state = state.borrow_mut();
            if !state.initialized {
                let prefs = read_local_json_for_init();
                crate::packages::app_components::src::composables::useFileTreePosition::init_file_tree_position(prefs.get("fileTreePosition").and_then(Value::as_str));
                let width = prefs.get(TREE_WIDTH_KEY).and_then(|value| value.as_f64().or_else(|| value.as_str().and_then(|value| value.parse().ok())));
                if let Some(width) = width.filter(|width| width.is_finite()) { state.tree.set_width(width); }
                state.initialized = true;
            }
            if state.tree_resize_focus.is_none() { state.tree_resize_focus = Some(cx.focus_handle()); }
            state.sync_owner(&owner);
        });
        let rows = if self.files_search_hits.is_empty() && self.files_grep_hits.is_empty() {
            self.files_visible_rows()
        } else {
            Vec::new()
        };
        let mut tree_col = div().flex().flex_col().gap(px(1.)).px(px(6.)).py(px(6.));
        {
            let mode_label = if self.files_grep_mode { "内容" } else { "文件名" };
            let sid_for_search = self.selected.clone();
            let root_for_search = self.session_workspace_root();
            let grep_mode_now = self.files_grep_mode;
            tree_col = tree_col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .bg(th.sidebar_bg)
                    .border(px(1.))
                    .border_color(th.line)
                    .child(
                        div()
                            .id("files-search-mode")
                            .flex_none()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(7.))
                            .border(px(1.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .when(grep_mode_now, |d| {
                                d.bg(th.accent_soft)
                                    .border_color(th.accent)
                                    .text_color(th.accent)
                            })
                            .when(!grep_mode_now, |d| {
                                d.bg(th.bg)
                                    .border_color(th.line)
                                    .text_color(th.muted)
                                    .hover(|d| d.bg(th.hover))
                            })
                            .child(mode_label)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.files_grep_mode = !this.files_grep_mode;
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .rounded(px(8.))
                            .bg(th.bg)
                            .border(px(1.))
                            .border_color(th.line)
                            .px(px(8.))
                            .py(px(3.))
                            .child(
                                Textarea::new(&self.files_search_in)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            ),
                    )
                    .child(
                        div()
                            .id("files-refresh")
                            .flex_none()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(7.))
                            .bg(th.bg)
                            .border(px(1.))
                            .border_color(th.line)
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .hover(|d| d.bg(th.hover))
                            .child("刷新")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    if let Some(sid) = this.selected.clone() {
                                        let expanded_keys: Vec<String> = this
                                            .files_expanded
                                            .iter()
                                            .map(|p| p.to_string_lossy().replace('\\', "/"))
                                            .collect();
                                        let _ = this
                                            .cmd_tx
                                            .send(UiCmd::FsList(sid.clone(), ".".to_string()));
                                        for rel in expanded_keys {
                                            let _ = this.cmd_tx.send(UiCmd::FsList(sid.clone(), rel));
                                        }
                                    }
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("files-mkdir-toggle")
                            .flex_none()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(7.))
                            .border(px(1.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .when(self.files_mkdir_open, |d| {
                                d.bg(th.accent_soft)
                                    .border_color(th.accent)
                                    .text_color(th.accent)
                            })
                            .when(!self.files_mkdir_open, |d| {
                                d.bg(th.bg)
                                    .border_color(th.line)
                                    .text_color(th.muted)
                                    .hover(|d| d.bg(th.hover))
                            })
                            .child("新建目录")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.files_mkdir_open = !this.files_mkdir_open;
                                    cx.notify();
                                }),
                            ),
                    ),
            );
            let _ = (sid_for_search, root_for_search, grep_mode_now);
            if self.files_mkdir_open {
                tree_col = tree_col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .bg(th.sidebar_bg)
                        .border(px(1.))
                        .border_color(th.line)
                        .child(
                            div()
                                .flex_1()
                                .rounded(px(8.))
                                .bg(th.bg)
                                .border(px(1.))
                                .border_color(th.line)
                                .px(px(8.))
                                .py(px(3.))
                                .child(
                                    Textarea::new(&self.files_mkdir_in)
                                        .appearance(false)
                                        .bordered(false)
                                        .w_full(),
                                ),
                        )
                        .child(
                            div()
                                .id("files-mkdir-create")
                                .flex_none()
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(7.))
                                .bg(th.bg)
                                .border(px(1.))
                                .border_color(th.line)
                                .hover(|d| d.bg(th.hover))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child("创建")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _w, cx| {
                                        let path = this.files_mkdir_in.read(cx).value().trim().to_string();
                                        if path.is_empty() {
                                            return;
                                        }
                                        if let Some(sid) = this.selected.clone() {
                                            let _ = this.cmd_tx.send(UiCmd::FsMkdir(sid.clone(), path));
                                            let _ = this.cmd_tx.send(UiCmd::FsList(sid, ".".to_string()));
                                        }
                                        this.files_mkdir_open = false;
                                        cx.notify();
                                    }),
                                ),
                        ),
                );
            }
            for hit in self.files_search_hits.clone() {
                let hit_path = hit.0.clone();
                let hit_sid = self.selected.clone();
                tree_col = tree_col.child(
                    div()
                        .id("files-search-hit")
                        .mx(px(4.))
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(7.))
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(format!("{} · {}", hit.1, hit.0)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, window, cx| {
                                this.open_file_or_native_local_html(PathBuf::from(hit_path.clone()), window, cx);
                                cx.notify();
                            }),
                        ),
                );
            }
            for (gpath, gline, gtext) in self.files_grep_hits.clone() {
                let hit_path = gpath.clone();
                let hit_sid = self.selected.clone();
                tree_col = tree_col.child(
                    div()
                        .id("files-grep-hit")
                        .mx(px(4.))
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(7.))
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(format!("{gpath}:{gline} {gtext}")),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                if let Some(sid) = hit_sid.clone() {
                                    let _ = this.cmd_tx.send(UiCmd::FsRead(sid, hit_path.clone()));
                                }
                                this.preview_path = Some(PathBuf::from(hit_path.clone()));
                                cx.notify();
                            }),
                        ),
                );
            }
        }
        for (ix, (depth, entry)) in rows.iter().enumerate() {
            let entry_path_str = entry.path.to_string_lossy();
            let preview_str = self.preview_path.as_ref().map(|p| p.to_string_lossy());
            let is_sel = crate::packages::app_components::src::FileTree::is_selected_path(
                &entry_path_str,
                preview_str.as_deref(),
                cfg!(target_os = "windows"),
            );
            let is_dir = crate::packages::app_components::src::FileTree::is_directory_entry(
                if entry.is_dir { "directory" } else { "file" },
                entry.is_dir,
            );
            let glyph = if is_dir {
                if self.files_expanded.contains(&entry.path) {
                    "▾"
                } else {
                    "▸"
                }
            } else {
                "·"
            };
            let path_c = entry.path.clone();
            let context_path = entry.path.clone();
            let context_deleted = entry.git_status.as_deref() == Some("deleted");
            let indent = 6.0 + (*depth as f32) * 16.0;
            let git_dot: Option<&str> = entry.git_status.as_deref().map(|st| match st {
                "modified" => "●",
                "added" => "●",
                "deleted" => "●",
                "renamed" => "●",
                "untracked" => "●",
                "conflicted" => "●",
                _ => "·",
            });
            let mut row = div()
                .id(("file-row", ix))
                .mx(px(4.))
                .h(px(28.))
                .flex()
                .items_center()
                .gap(px(4.))
                .pl(px(indent))
                .pr(px(8.))
                .rounded(px(7.))
                .cursor_pointer()
                .when(is_sel, |d| d.bg(th.accent_soft))
                .when(!is_sel, |d| d.hover(|d| d.bg(th.hover)))
                .child(
                    div()
                        .w(px(14.))
                        .flex_none()
                        .text_center()
                        .text_size(px(12.))
                        .text_color(if is_sel { th.accent } else { th.muted })
                        .child(glyph),
                )
                .when(git_dot.is_some(), |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_size(px(10.))
                            .text_color(th.warning)
                            .child("●"),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(
                            div()
                                .whitespace_nowrap()
                                .text_size(px(13.))
                                .text_color(if is_sel { th.accent } else { th.text })
                                .child(entry.name.clone()),
                        ),
                );
            row = row.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _w, cx| {
                    if is_dir {
                        this.toggle_file_dir(path_c.clone());
                    } else {
                        this.open_file_or_native_local_html(path_c.clone(), _w, cx);
                    }
                    cx.notify();
                }),
            ).on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                FILES_PANEL_UI.with(|state| {
                    let mut state = state.borrow_mut();
                    state.position_open = false;
                    state.context = Some(FilesPanelContext {
                        owner: this.selected.clone().unwrap_or_default(), path: context_path.clone(),
                        directory: is_dir, deleted: context_deleted, position: ev.position,
                    });
                });
                window.focus(&this.root_focus, cx);
                cx.notify();
            }));
            tree_col = tree_col.child(row);
        }
        let tree = div()
            .flex_1()
            .min_h_0()
            .border_b(px(1.))
            .border_color(th.line)
            .child(
                div()
                    .id("files-tree-scroll")
                    .h_full()
                    .overflow_y_scroll()
                    .scrollbar_width(px(SCROLLBAR_W))
                    .track_scroll(&self.files_scroll)
                    .child(tree_col),
            );
        let preview = div()
            .id("files-preview")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .child(self.panel_file_page(th, base, cx));
        let tree_root = self.session_workspace_root();
        let position = crate::packages::app_components::src::composables::useFileTreePosition::current_file_tree_position();
        let position_open = FILES_PANEL_UI.with(|state| state.borrow().position_open);
        let mut position_control = div().id("files-position-control").relative().child(div().id("files-position-trigger")
            .px(px(6.)).py(px(3.)).rounded(px(5.)).cursor_pointer().text_size(px(12.)).text_color(th.muted)
            .child(t(self.locale(), "fileTree.positionTitle"))
            .on_mouse_down(MouseButton::Left, cx.listener(|_this, _, _, cx| {
                cx.stop_propagation();
                FILES_PANEL_UI.with(|state| {
                    let mut state = state.borrow_mut();
                    state.position_open = !state.position_open;
                    state.context = None;
                });
                cx.notify();
            })));
        if position_open {
            let mut menu = div().id("files-position-menu").absolute().top(px(28.)).right_0().w(px(140.))
                .p(px(4.)).rounded(px(7.)).bg(th.bg).border(px(1.)).border_color(th.line).shadow_lg()
                .flex().flex_col();
            for next in ["left", "right"] {
                menu = menu.child(div().id(SharedString::from(format!("files-position-{next}")))
                    .px(px(8.)).py(px(4.)).rounded(px(5.)).cursor_pointer().hover(|row| row.bg(th.hover))
                    .text_size(px(12.)).text_color(if next == position { th.accent } else { th.text })
                    .child(t(self.locale(), if next == "left" { "fileTree.positionLeft" } else { "fileTree.positionRight" }))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let result = crate::packages::app_components::src::composables::useFileTreePosition::set_file_tree_position(next, &mut |_, value| {
                            let mut prefs = read_local_json_for_init();
                            if !prefs.is_object() { prefs = json!({}); }
                            prefs["fileTreePosition"] = json!(value);
                            if let Err(error) = write_json_atomic(&kimi_home().join("desktop-prefs.json"), &prefs) { this.status = error; }
                        });
                        if let Err(error) = result { this.status = error; }
                        FILES_PANEL_UI.with(|state| state.borrow_mut().position_open = false);
                        cx.notify();
                    })));
            }
            position_control = position_control.child(gpui_kit::deferred(menu));
        }
        let position_control = position_control.on_mouse_up_out(MouseButton::Left, cx.listener(|_this, _, _, cx| {
            FILES_PANEL_UI.with(|state| state.borrow_mut().position_open = false);
            cx.notify();
        }));
        let tree_header = div().flex().items_center().justify_between().gap_1().px(px(6.)).py(px(4.))
            .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.text).child(path_basename(&tree_root)))
            .child(position_control);
        let sidebar_body = div().h_full().min_h_0().flex().flex_col().bg(th.sidebar_bg).child(tree_header).child(tree);
        let (tree_width, tree_dragging, tree_focus) = FILES_PANEL_UI.with(|state| {
            let state = state.borrow();
            (state.tree.width, state.tree_resize.is_some(), state.tree_resize_focus.clone().unwrap())
        });
        let mut framed = crate::packages::app_components::src::FileTreeSidebarFrame::file_tree_sidebar_frame_el(
            tree_width, sidebar_body.into_any_element(), th,
        );
        if self.preview_path.is_some() {
            let reverse = crate::packages::app_components::src::FileTreeSidebarFrame::is_reversed_resize(&position);
            let resize = div().id("file-tree-resize").role(Role::Splitter)
                .aria_label(t(self.locale(), "fileTree.resize"))
                .aria_orientation(Orientation::Vertical)
                .aria_numeric_value(tree_width)
                .aria_min_numeric_value(crate::packages::app_components::src::FileTreeSidebarFrame::MIN_WIDTH)
                .aria_max_numeric_value(crate::packages::app_components::src::FileTreeSidebarFrame::MAX_WIDTH)
                .track_focus(&tree_focus).tab_stop(true).absolute().top_0().bottom_0().w(px(5.))
                .when(reverse, |handle| handle.left(px(-2.)))
                .when(!reverse, |handle| handle.right(px(-2.)))
                .cursor_col_resize().bg(if tree_dragging { th.accent } else { hsla(0., 0., 0., 0.) })
                .hover(|handle| handle.bg(th.selected))
                .on_mouse_down(MouseButton::Left, cx.listener(move |_this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let focus = FILES_PANEL_UI.with(|state| {
                        let mut state = state.borrow_mut();
                        state.tree_resize = Some(FileTreeResize { start_x: f32::from(event.position.x), start_width: state.tree.width, reverse });
                        state.tree_resize_focus.clone()
                    });
                    if let Some(focus) = focus { window.focus(&focus, cx); }
                    cx.notify();
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    let key = match event.keystroke.key.to_ascii_lowercase().as_str() {
                        "left" | "arrowleft" => "ArrowLeft",
                        "right" | "arrowright" => "ArrowRight",
                        _ => return,
                    };
                    let width = FILES_PANEL_UI.with(|state| {
                        let mut state = state.borrow_mut();
                        let next = crate::packages::app_components::src::ResizeHandle::next_width_for_key(
                            state.tree.width, state.tree.min_width, state.tree.max_width, reverse, key, event.keystroke.modifiers.shift,
                        )?;
                        state.tree.set_width(next);
                        Some(state.tree.width)
                    });
                    if let Some(width) = width {
                        this.tm_write_pref(TREE_WIDTH_KEY, json!(width));
                        cx.stop_propagation();
                        window.prevent_default();
                        cx.notify();
                    }
                }));
            framed = framed.child(gpui_kit::deferred(resize));
        }
        let preview = preview.on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
            let Some(path) = this.preview_path.clone() else { return; };
            cx.stop_propagation();
            FILES_PANEL_UI.with(|state| state.borrow_mut().context = Some(FilesPanelContext {
                owner: this.selected.clone().unwrap_or_default(), path, directory: false, deleted: false, position: ev.position,
            }));
            window.focus(&this.root_focus, cx);
            cx.notify();
        }));
        let mut panel = div().id("files-panel").relative().flex().flex_1().min_h_0().w_full()
            .on_key_down(cx.listener(|_this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key.eq_ignore_ascii_case("escape") {
                    FILES_PANEL_UI.with(|state| { let mut state = state.borrow_mut(); state.context = None; state.position_open = false; });
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(canvas(|bounds, _, _| { FILES_PANEL_UI.with(|state| state.borrow_mut().bounds = bounds); }, |_, (), _, _| {}).absolute().inset_0());
        if self.preview_path.is_none() {
            panel = panel.flex_col().child(framed.w_full().flex_1());
        } else if position == "left" {
            panel = panel.flex_row().child(framed).child(preview);
        } else {
            panel = panel.flex_row().child(preview).child(framed);
        }
        if let Some(menu) = self.files_context_menu_el(th, cx) { panel = panel.child(menu); }
        panel.into_any_element()
    }
}

pub fn load_dir_entries(path: &Path) -> Vec<FileEntry> {
    let mut out: Vec<FileEntry> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(path) {
        for entry in rd.flatten() {
            let p = entry.path();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            out.push(FileEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                path: p,
                is_dir,
                size: entry.metadata().ok().map(|m| m.len()),
                git_status: None,
                child_count: None,
            });
        }
    }
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

pub fn collect_file_rows(
    children: &std::collections::HashMap<PathBuf, Vec<FileEntry>>,
    expanded: &std::collections::HashSet<PathBuf>,
    entry: &FileEntry,
    depth: usize,
    out: &mut Vec<(usize, FileEntry)>,
) {
    out.push((depth, entry.clone()));
    if entry.is_dir && expanded.contains(&entry.path) {
        if let Some(kids) = children.get(&entry.path) {
            for kid in kids.clone() {
                collect_file_rows(children, expanded, &kid, depth + 1, out);
            }
        }
    }
}

pub fn load_preview(path: &Path) -> PreviewKind {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "avif" | "svg"
    ) {
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        return PreviewKind::Image(size);
    }
    if ext == "pdf" {
        return PreviewKind::Pdf;
    }
    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) => return PreviewKind::Error(tr_fmt_named(initial_locale(), "读取失败: {e}", &[("e", (e).to_string())])),
    };
    let mut buf: Vec<u8> = Vec::new();
    let mut limited = std::io::Read::take(&mut file, 256 * 1024 + 1);
    if limited.read_to_end(&mut buf).is_err() {
        return PreviewKind::Error("读取失败".into());
    }
    let truncated = buf.len() > 256 * 1024;
    if truncated {
        buf.truncate(256 * 1024);
    }
    if buf.contains(&0) {
        return PreviewKind::Binary;
    }
    let mut text = String::from_utf8_lossy(&buf).into_owned();
    if truncated {
        text.push_str("\n…（已截断，仅显示前 256KB）");
    }
    if ext == "md" || ext == "markdown" {
        PreviewKind::Markdown(text)
    } else if ext == "json" {
        PreviewKind::Json(pretty_json(&text))
    } else if ext == "csv" {
        PreviewKind::Csv(text)
    } else if ext == "html" || ext == "htm" {
        PreviewKind::Html(text)
    } else {
        PreviewKind::Text(text)
    }
}


pub fn snapshot_term_rows(term: &Term<TermEventProxy>, dark: bool) -> Vec<TerminalRow> {
    let grid = term.grid();
    let cursor = grid.cursor.point;
    let cursor_line = cursor.line.0;
    let spacer = CellFlags::WIDE_CHAR_SPACER | CellFlags::LEADING_WIDE_CHAR_SPACER;
    let mut rows: Vec<TerminalRow> = Vec::new();
    let mut cur_line: Option<i32> = None;
    for indexed in grid.display_iter() {
        let line = indexed.point.line.0;
        if cur_line != Some(line) {
            rows.push(TerminalRow {
                runs: Vec::new(),
                cursor_col: None,
            });
            cur_line = Some(line);
        }
        let col = indexed.point.column.0;
        let cell = indexed.cell;
        if cell.flags.intersects(spacer) {
            continue;
        }
        let mut ch = String::new();
        ch.push(cell.c);
        if let Some(zw) = cell.zerowidth() {
            for c in zw {
                ch.push(*c);
            }
        }
        let is_cursor = line == cursor_line && col == cursor.column.0;
        let fg = ansi_color_to_rgb(cell.fg, dark);
        let bg = ansi_color_to_rgb(cell.bg, dark);
        let bold = cell.flags.contains(CellFlags::BOLD);
        let inverse = cell.flags.contains(CellFlags::INVERSE);
        let dim = cell.flags.contains(CellFlags::DIM);
        let row = rows.last_mut().expect("row present");
        if is_cursor {
            row.cursor_col = Some(col);
        }
        let need_new = match row.runs.last() {
            Some(last) => {
                last.fg != fg
                    || last.bg != bg
                    || last.bold != bold
                    || last.cursor != is_cursor
                    || last.inverse != inverse
                    || last.dim != dim
            }
            None => true,
        };
        if need_new {
            row.runs.push(TermRun {
                text: String::new(),
                fg,
                bg,
                bold,
                cursor: is_cursor,
                inverse,
                dim,
            });
        }
        row.runs.last_mut().expect("run present").text.push_str(&ch);
    }
    for row in rows.iter_mut() {
        while let Some(last) = row.runs.last_mut() {
            let trimmed_len = last.text.trim_end().len();
            if trimmed_len == 0 && !last.cursor {
                row.runs.pop();
            } else {
                last.text.truncate(trimmed_len);
                break;
            }
        }
        if row.runs.is_empty() {
            row.runs.push(TermRun {
                text: " ".to_string(),
                fg: None,
                bg: None,
                bold: false,
                cursor: false,
                inverse: false,
                dim: false,
            });
        }
    }
    rows
}

#[cfg(test)]
mod files_panel_ui_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn files_panel_context_is_closed_until_requested_and_clears_with_owner() {
        let mut state = FilesPanelUi::default();
        state.sync_owner("first");
        assert!(state.context_for("first").is_none());
        state.context = Some(FilesPanelContext {
            owner: "first".into(), path: PathBuf::from("src/main.rs"), directory: false,
            deleted: false, position: point(px(20.), px(30.)),
        });
        assert!(state.context_for("first").is_some());
        assert!(state.context_for("other").is_none());
        state.position_open = true;
        state.sync_owner("other");
        assert!(state.context.is_none());
        assert!(!state.position_open);
    }

    #[core::prelude::v1::test]
    fn files_panel_context_actions_follow_file_directory_and_deleted_state() {
        let ids = |directory, deleted| files_context_actions(directory, deleted).into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(false, false), vec!["preview", "open", "reveal", "quote", "copy"]);
        assert_eq!(ids(true, false), vec!["open", "reveal", "quote", "copy"]);
        assert_eq!(ids(false, true), vec!["copy"]);
        assert_eq!(ids(true, true), vec!["copy"]);
    }

    #[core::prelude::v1::test]
    fn files_panel_context_routes_open_and_reveal_to_captured_session() {
        assert!(matches!(files_context_command("remote-session", "src/main.rs", "open"), Some(UiCmd::FsOpen(owner, path)) if owner == "remote-session" && path == "src/main.rs"));
        assert!(matches!(files_context_command("remote-session", "src/main.rs", "reveal"), Some(UiCmd::FsReveal(owner, path)) if owner == "remote-session" && path == "src/main.rs"));
        assert!(files_context_command("", "src/main.rs", "open").is_none());
        assert!(files_context_command("session", "src/main.rs", "delete").is_none());
    }
}
