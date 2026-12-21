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

impl Desktop {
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

    pub fn panel_files_page(&self, th: Theme, base: &TextStyle, cx: &mut Context<Self>) -> AnyElement {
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
                    .px(px(6.))
                    .py(px(4.))
                    .child(
                        div()
                            .id("files-search-mode")
                            .flex_none()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(th.muted)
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
                            .rounded(px(6.))
                            .border(px(0.5))
                            .border_color(th.line_strong)
                            .px(px(6.))
                            .py(px(2.))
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
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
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
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(th.muted)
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
                        .px(px(6.))
                        .py(px(2.))
                        .child(
                            div()
                                .flex_1()
                                .rounded(px(6.))
                                .border(px(0.5))
                                .border_color(th.line_strong)
                                .px(px(6.))
                                .py(px(2.))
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
                                .rounded(px(6.))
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
                        .px(px(12.))
                        .py(px(3.))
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
            for (gpath, gline, gtext) in self.files_grep_hits.clone() {
                let hit_path = gpath.clone();
                let hit_sid = self.selected.clone();
                tree_col = tree_col.child(
                    div()
                        .id("files-grep-hit")
                        .px(px(12.))
                        .py(px(3.))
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
            let is_sel = self.preview_path.as_ref() == Some(&entry.path);
            let glyph = if entry.is_dir {
                if self.files_expanded.contains(&entry.path) {
                    "▾"
                } else {
                    "▸"
                }
            } else {
                "·"
            };
            let path_c = entry.path.clone();
            let is_dir = entry.is_dir;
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
                .h(px(24.))
                .flex()
                .items_center()
                .gap(px(4.))
                .pl(px(indent))
                .pr(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .when(is_sel, |d| d.bg(th.selected_soft))
                .child(
                    div()
                        .w(px(14.))
                        .flex_none()
                        .text_center()
                        .text_size(px(12.))
                        .text_color(th.muted)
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
                                .text_color(th.text)
                                .child(entry.name.clone()),
                        ),
                );
            row = row.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _w, cx| {
                    if is_dir {
                        this.toggle_file_dir(path_c.clone());
                    } else {
                        this.select_preview(path_c.clone());
                    }
                    cx.notify();
                }),
            );
            tree_col = tree_col.child(row);
        }
        let tree = div()
            .h(relative(0.45))
            .flex_none()
            .border_b(px(0.5))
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
        let mut prev_col = div().flex().flex_col().gap(px(8.)).px(px(12.)).py(px(10.));
        if let Some(path) = &self.preview_path {
            prev_col = prev_col.child(
                div().flex().flex_col().gap(px(2.)).child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(path_basename(&path.to_string_lossy())),
                ).child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.faint)
                        .child(path.to_string_lossy().into_owned()),
                ),
            );
        }
        if let Some((shown, total)) = self.preview_truncated {
            prev_col = prev_col.child(
                div()
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .child(tr_fmt_named(self.locale(), "已显示 {shown} / 共 {total} 字节", &[("shown", (shown).to_string()), ("total", (total).to_string())])),
            );
        }
        match &self.preview_kind {
            None => {
                prev_col = prev_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(if self.files_root.is_some() {
                            "点击文件查看预览"
                        } else {
                            "选择会话后查看文件"
                        }),
                );
            }
            Some(PreviewKind::Markdown(text)) => {
                for block in markdown_blocks(text, th, base) {
                    prev_col = prev_col.child(block);
                }
            }
            Some(PreviewKind::Text(text)) => {
                prev_col = prev_col.child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .font_family(code_font_name())
                        .text_color(th.text)
                        .child(text.clone()),
                );
            }
            Some(PreviewKind::Binary) => {
                prev_col = prev_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.binary")),
                );
            }
            Some(PreviewKind::Image(size)) => {
                match &self.preview_path {
                    Some(pp) => {
                        prev_col = prev_col.child(
                            div()
                                .child(
                                    img(pp.clone())
                                        .max_w(px(600.))
                                        .max_h(px(600.))
                                        .rounded(px(8.)),
                                ),
                        );
                    }
                    None => {
                        prev_col = prev_col.child(
                            div()
                                .text_size(px(13.))
                                .text_color(th.muted)
                                .child(tr_fmt_named(self.locale(), "图片文件 · {size} 字节", &[("size", (size).to_string())])),
                        );
                    }
                }
            }
            Some(PreviewKind::Json(text)) => {
                prev_col = prev_col.child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .font_family(code_font_name())
                        .text_color(th.text)
                        .child(text.clone()),
                );
            }
            Some(PreviewKind::Csv(text)) => {
                for (rix, cline) in text.lines().take(200).enumerate() {
                    let mut crow = div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .text_size(px(12.))
                        .font_family(code_font_name())
                        .when(rix == 0, |d| d.font_weight(FontWeight::BOLD));
                    for cell in cline.split(',') {
                        crow = crow.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(th.text)
                                .child(cell.to_string()),
                        );
                    }
                    prev_col = prev_col.child(crow);
                }
            }
            Some(PreviewKind::Html(text)) => {
                prev_col = prev_col
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child("HTML 源码（用「打开」在外部浏览器预览渲染）"),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .font_family(code_font_name())
                            .text_color(th.text)
                            .child(text.clone()),
                    );
            }
            Some(PreviewKind::Pdf) => {
                prev_col = prev_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.pdf")),
                );
            }
            Some(PreviewKind::ImageFile(p)) => {
                prev_col = prev_col.child(
                    div()
                        .child(img(p.clone()).max_w(px(600.)).max_h(px(600.)).rounded(px(8.))),
                );
            }
            Some(PreviewKind::Error(e)) => {
                prev_col = prev_col.child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.danger)
                        .child(e.clone()),
                );
            }
        }
        if let Some(preview_p) = self.preview_path.clone() {
            let sid_b = self.selected.clone().unwrap_or_default();
            let path_b = preview_p.to_string_lossy().replace('\\', "/");
            let mut btn_row = div().flex().items_center().gap_1().px(px(10.)).pt(px(6.));
            let p1 = path_b.clone();
            let s1 = sid_b.clone();
            btn_row = btn_row.child(
                div()
                    .id("file-fullscreen-btn")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child("全屏打开")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let _ = (s1.clone(), p1.clone());
                            this.open_panel_file(std::path::PathBuf::from(p1.clone()), cx);
                            cx.notify();
                        }),
                    ),
            );
            if !sid_b.is_empty() {
                let p2 = path_b.clone();
                let s2 = sid_b.clone();
                btn_row = btn_row.child(
                    div()
                        .id("file-open-btn")
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child("打开")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                let _ = this.cmd_tx.send(UiCmd::FsOpen(s2.clone(), p2.clone()));
                                cx.notify();
                            }),
                        ),
                );
                let p3 = path_b.clone();
                let s3 = sid_b.clone();
                btn_row = btn_row.child(
                    div()
                        .id("file-reveal-btn")
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child("定位")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                let _ = this.cmd_tx.send(UiCmd::FsReveal(s3.clone(), p3.clone()));
                                cx.notify();
                            }),
                        ),
                );
            }
            {
                let quote_path = path_b.clone();
                btn_row = btn_row.child(
                    div()
                        .id("file-quote-btn")
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child("引用")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                let cur = this.input.read(cx).value().to_string();
                                let sep = if cur.is_empty() || cur.ends_with(|c: char| c.is_whitespace()) {
                                    ""
                                } else {
                                    " "
                                };
                                this.input_refill_pending = Some(format!(
                                    "{cur}{sep}{} ",
                                    serialize_path_mention(&quote_path, false)
                                ));
                                cx.notify();
                            }),
                        ),
                );
            }
            prev_col = prev_col.child(btn_row);
        }
        let preview = div()
            .id("files-preview-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .scrollbar_width(px(SCROLLBAR_W))
            .track_scroll(&self.preview_scroll)
            .child(prev_col);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(tree)
            .child(preview)
            .into_any_element()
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
