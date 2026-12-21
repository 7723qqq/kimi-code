//! Desktop methods ported from renderer/inspector/ContextPanel.rs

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

    pub fn context_filtering(&self) -> bool {
        !self.context_filter_roles.is_empty()
    }

    pub fn context_definition_only(&self) -> bool {
        self.context_filter_roles.len() == 1 && self.context_filter_roles[0] == "definition"
    }

    pub fn context_show_grouped(&self) -> bool {
        !self.context_filtering() && !self.context_tools.is_empty()
    }

    pub fn context_grouped_system(&self) -> Option<ContextItemRow> {
        if self.context_show_grouped() {
            self.context_items
                .first()
                .filter(|item| item.role == "system")
                .cloned()
        } else {
            None
        }
    }

    pub fn context_listed(&self) -> Vec<ContextItemRow> {
        if self.context_grouped_system().is_some() {
            self.context_items.iter().skip(1).cloned().collect()
        } else {
            self.context_items.clone()
        }
    }

    pub fn context_navigable(&self) -> Vec<ContextItemRow> {
        if self.context_definition_only() {
            return self.context_items.clone();
        }
        if self.context_show_grouped() && self.context_tools_open {
            let mut out: Vec<ContextItemRow> = Vec::new();
            if let Some(system) = self.context_grouped_system() {
                out.push(system);
            }
            out.extend(self.context_tools.iter().cloned());
            out.extend(self.context_listed());
            out
        } else {
            self.context_items.clone()
        }
    }

    pub fn context_navigable_total(&self) -> i64 {
        self.context_total
            + if self.context_show_grouped() && self.context_tools_open {
                self.context_tools.len() as i64
            } else {
                0
            }
    }

    pub fn context_send_fetch(&mut self, offset: i64, count: i64, append: bool) {
        if let Some(sid) = self.selected.clone() {
            let _ = self.cmd_tx.send(UiCmd::RefreshContext(
                sid,
                self.view_agent.clone(),
                self.context_filter_roles.clone(),
                offset,
                count,
                append,
            ));
        }
    }

    pub fn context_refresh(&mut self, cx: &mut Context<Self>) {
        let loaded = self.context_items.len() as i64
            + if self.context_loading_more { 100 } else { 0 };
        self.context_loading = true;
        self.context_send_fetch(0, 100.max(loaded), false);
        cx.notify();
    }

    pub fn context_fetch_more(&mut self, cx: &mut Context<Self>) {
        if !self.context_has_more || self.context_loading_more {
            return;
        }
        self.context_loading_more = true;
        let offset = self.context_items.len() as i64;
        self.context_send_fetch(offset, 100, true);
        cx.notify();
    }

    pub fn context_auto_refresh(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else {
            return;
        };
        if self.context_session.as_deref() != Some(sid.as_str()) {
            return;
        }
        if !self.panel_open || self.panel_page != PanelPage::Context {
            return;
        }
        if self.context_loading || self.context_loading_more {
            self.context_auto_dirty = true;
            return;
        }
        self.context_refresh(cx);
    }

    pub fn context_reset_filter_fetch(&mut self, cx: &mut Context<Self>) {
        self.context_detail_id.clear();
        self.context_detail = None;
        self.context_nav_pending = None;
        self.context_loading = true;
        self.context_send_fetch(0, 100, false);
        cx.notify();
    }

    pub fn context_toggle_role(&mut self, role: &str, cx: &mut Context<Self>) {
        match self.context_filter_roles.iter().position(|r| r == role) {
            Some(pos) => {
                self.context_filter_roles.remove(pos);
            }
            None => self.context_filter_roles.push(role.to_string()),
        }
        self.context_reset_filter_fetch(cx);
    }

    pub fn context_clear_filter(&mut self, cx: &mut Context<Self>) {
        self.context_filter_roles.clear();
        self.context_reset_filter_fetch(cx);
    }

    pub fn context_select(&mut self, item: &ContextItemRow, cx: &mut Context<Self>) {
        self.context_detail_id = item.id.clone();
        self.context_detail = None;
        self.context_json_open.clear();
        self.context_json_expand.clear();
        if let Some(sid) = self.selected.clone() {
            let _ = self.cmd_tx.send(UiCmd::FetchContextItem(
                sid,
                self.view_agent.clone(),
                item.id.clone(),
            ));
        }
        cx.notify();
    }

    pub fn context_navigate(&mut self, direction: i32, cx: &mut Context<Self>) {
        let nav = self.context_navigable();
        let current = nav
            .iter()
            .position(|item| item.id == self.context_detail_id)
            .map(|ix| ix as i32)
            .unwrap_or(-1);
        let target = current + direction;
        if direction > 0
            && target as usize >= nav.len()
            && self.context_has_more
            && !self.context_loading_more
        {
            self.context_nav_pending = Some(nav.len());
            self.context_fetch_more(cx);
            return;
        }
        if target >= 0 {
            if let Some(item) = nav.get(target as usize).cloned() {
                self.context_select(&item, cx);
            }
        }
    }

    pub fn context_item_row(
        &self,
        th: Theme,
        cx: &mut Context<Self>,
        item: &ContextItemRow,
        row_ix: usize,
    ) -> AnyElement {
        let locale = self.locale();
        let item_label = context_item_label(locale, item);
        let label = if !item.name.is_empty() && !item.preview.is_empty() {
            format!("{} · {}", item.name, item.preview)
        } else if !item.name.is_empty() {
            item.name.clone()
        } else {
            item.preview.clone()
        };
        let first_cell: AnyElement = match item.sequence {
            Some(seq) => div()
                .w(px(28.))
                .flex_none()
                .text_size(px(11.))
                .font_family(code_font_name())
                .text_color(th.muted)
                .child(format!("{seq:02}"))
                .into_any_element(),
            None => div()
                .w(px(8.))
                .h(px(8.))
                .ml(px(10.))
                .mr(px(10.))
                .flex_none()
                .rounded(px(2.))
                .bg(th.muted)
                .into_any_element(),
        };
        let item_id = item.id.clone();
        div()
            .id(("context-item-row", row_ix))
            .flex()
            .gap_2()
            .items_center()
            .px(px(6.))
            .py(px(4.))
            .cursor_pointer()
            .hover(|d| d.bg(th.hover))
            .child(first_cell)
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .child(item_label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(label),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .font_family(code_font_name())
                    .text_color(th.faint)
                    .child(formatTokens::formatTokenEstimate(item.tokens)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _w, cx| {
                    this.context_detail_id = item_id.clone();
                    this.context_detail = None;
                    this.context_json_open.clear();
                    this.context_json_expand.clear();
                    if let Some(sid) = this.selected.clone() {
                        let _ = this.cmd_tx.send(UiCmd::FetchContextItem(
                            sid,
                            this.view_agent.clone(),
                            item_id.clone(),
                        ));
                    }
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    pub fn context_json_el(
        &self,
        th: Theme,
        cx: &mut Context<Self>,
        value: &Value,
        name: Option<String>,
        depth: usize,
        root: bool,
        path: String,
    ) -> AnyElement {
        let entries: Vec<(String, &Value)> = match value {
            Value::Array(arr) => arr
                .iter()
                .enumerate()
                .map(|(ix, child)| (ix.to_string(), child))
                .collect(),
            Value::Object(obj) => obj.iter().map(|(k, child)| (k.clone(), child)).collect(),
            _ => Vec::new(),
        };
        let is_branch = (value.is_array() || value.is_object()) && !entries.is_empty();
        if root && is_branch {
            let mut col = div().flex().flex_col().min_w_0();
            for (key, child) in &entries {
                let child_path = format!("{path}/{key}");
                col = col.child(self.context_json_el(
                    th,
                    cx,
                    child,
                    Some(key.clone()),
                    depth + 1,
                    false,
                    child_path,
                ));
            }
            return col.into_any_element();
        }
        if is_branch {
            let default_open =
                root || (depth < 1 && entries.len() <= 8) || (depth < 2 && entries.len() <= 4);
            let open = self
                .context_json_open
                .get(&path)
                .copied()
                .unwrap_or(default_open);
            let summary = if value.is_array() {
                format!("[{}]", entries.len())
            } else {
                let keys: Vec<&str> = entries.iter().take(3).map(|(k, _)| k.as_str()).collect();
                format!(
                    "{{{}{}}}",
                    keys.join(", "),
                    if entries.len() > 3 { ", …" } else { "" }
                )
            };
            let mut head = div()
                .id(("ctx-json", context_path_hash(&path)))
                .flex()
                .items_center()
                .gap_2()
                .px(px(6.))
                .py(px(2.))
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(10.))
                        .text_color(th.faint)
                        .child(if open { "⌄" } else { "›" }),
                );
            if let Some(n) = &name {
                head = head.child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .font_family(code_font_name())
                        .text_color(th.muted)
                        .child(format!("{n}:")),
                );
            }
            head = head.child(
                div()
                    .min_w_0()
                    .text_size(px(11.))
                    .font_family(code_font_name())
                    .text_color(th.faint)
                    .child(summary),
            );
            let toggle_path = path.clone();
            head = head.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _w, cx| {
                    let cur = this
                        .context_json_open
                        .get(&toggle_path)
                        .copied()
                        .unwrap_or(default_open);
                    this.context_json_open.insert(toggle_path.clone(), !cur);
                    cx.notify();
                }),
            );
            let mut col = div().flex().flex_col().min_w_0();
            col = col.child(head);
            if open {
                let mut kids = div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .ml(px(12.))
                    .pl(px(8.));
                for (key, child) in &entries {
                    let child_path = format!("{path}/{key}");
                    kids = kids.child(self.context_json_el(
                        th,
                        cx,
                        child,
                        Some(key.clone()),
                        depth + 1,
                        false,
                        child_path,
                    ));
                }
                col = col.child(kids);
            }
            return col.into_any_element();
        }
        let leaf_color = match value {
            Value::String(_) => th.accent,
            Value::Number(_) => th.warning,
            _ => th.muted,
        };
        let mut row = div()
            .flex()
            .items_center()
            .gap_2()
            .px(px(6.))
            .py(px(2.))
            .min_w_0();
        if let Some(n) = &name {
            row = row.child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .font_family(code_font_name())
                    .text_color(th.muted)
                    .child(format!("{n}:")),
            );
        }
        let (display, toggle): (String, Option<String>) = match value {
            Value::String(s) => {
                let char_len = s.chars().count();
                let is_long = char_len > 280 || s.contains('\n');
                if is_long {
                    let expanded = self.context_json_expand.contains(&path);
                    if expanded {
                        (
                            s.clone(),
                            Some("−".to_string()),
                        )
                    } else {
                        let head: String = s.chars().take(240).collect();
                        let collapsed: String =
                            head.split_whitespace().collect::<Vec<_>>().join(" ");
                        (
                            serde_json::to_string(&format!("{collapsed}…"))
                                .unwrap_or_default(),
                            Some(format!("+{}", context_group_thousands(char_len))),
                        )
                    }
                } else {
                    (
                        serde_json::to_string(s).unwrap_or_default(),
                        None,
                    )
                }
            }
            other => (other.to_string(), None),
        };
        row = row.child(
            div()
                .min_w_0()
                .text_size(px(11.))
                .font_family(code_font_name())
                .text_color(leaf_color)
                .child(display),
        );
        if let Some(toggle_label) = toggle {
            let toggle_path = path.clone();
            row = row.child(
                div()
                    .id(("ctx-jsons", context_path_hash(&path)))
                    .flex_none()
                    .px(px(6.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(th.accent)
                    .child(toggle_label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if this.context_json_expand.contains(&toggle_path) {
                                this.context_json_expand.remove(&toggle_path);
                            } else {
                                this.context_json_expand.insert(toggle_path.clone());
                            }
                            cx.notify();
                        }),
                    ),
            );
        }
        row.into_any_element()
    }

    pub fn context_tool_el(
        &self,
        th: Theme,
        cx: &mut Context<Self>,
        description: &str,
        schema: &Value,
        base: &str,
    ) -> AnyElement {
        let locale = self.locale();
        let empty_obj = Value::Object(serde_json::Map::new());
        let properties = schema.get("properties").unwrap_or(&empty_obj);
        let required: Vec<String> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.to_string())
                    .collect()
            })
            .unwrap_or_default();
        let mut col = div()
            .flex()
            .flex_col()
            .rounded(px(6.))
            .border(px(0.5))
            .border_color(th.line)
            .overflow_hidden();
        if !description.is_empty() {
            col = col.child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(description.to_string()),
            );
        }
        let param_entries: Vec<(String, &Value)> = properties
            .as_object()
            .map(|obj| obj.iter().map(|(k, v)| (k.clone(), v)).collect())
            .unwrap_or_default();
        if !param_entries.is_empty() {
            let mut section = div().flex().flex_col();
            section = section.child(
                div()
                    .px(px(10.))
                    .py(px(4.))
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .child(format!(
                        "{} · {}",
                        t(locale, "inspector.toolParameters"),
                        param_entries.len()
                    )),
            );
            for (pname, pval) in &param_entries {
                let is_required = required.iter().any(|r| r == pname);
                let pdesc = pval
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let extra: Value = Value::Object(
                    pval.as_object()
                        .map(|obj| {
                            obj.iter()
                                .filter(|(k, _)| *k != "type" && *k != "description")
                                .map(|(k, v)| (k.clone(), v.clone()))
                                .collect()
                        })
                        .unwrap_or_default(),
                );
                let mut prow = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px(px(10.))
                    .py(px(6.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                div()
                                    .font_family(code_font_name())
                                    .text_size(px(12.))
                                    .text_color(th.text)
                                    .child(pname.clone()),
                            )
                            .child(
                                div()
                                    .font_family(code_font_name())
                                    .text_size(px(11.))
                                    .text_color(th.muted)
                                    .child(context_param_kind(pval)),
                            )
                            .child(
                                div()
                                    .rounded(px(8.))
                                    .px(px(6.))
                                    .py(px(1.))
                                    .bg(if is_required { th.accent_soft } else { th.sunken })
                                    .text_size(px(10.))
                                    .text_color(if is_required { th.accent } else { th.muted })
                                    .child(t(
                                        locale,
                                        if is_required {
                                            "inspector.requiredParameter"
                                        } else {
                                            "inspector.optionalParameter"
                                        },
                                    )),
                            ),
                    );
                if !pdesc.is_empty() {
                    prow = prow.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(pdesc.to_string()),
                    );
                }
                if extra.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
                    let extra_base = format!("{base}/param/{pname}/extra");
                    prow = prow.child(self.context_json_el(
                        th,
                        cx,
                        &extra,
                        None,
                        0,
                        true,
                        extra_base,
                    ));
                }
                section = section.child(prow);
            }
            col = col.child(section);
        }
        let extra_schema: Value = Value::Object(
            schema
                .as_object()
                .map(|obj| {
                    obj.iter()
                        .filter(|(k, _)| *k != "type" && *k != "properties" && *k != "required")
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect()
                })
                .unwrap_or_default(),
        );
        if extra_schema.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
            let mut section = div().flex().flex_col();
            section = section.child(
                div()
                    .px(px(10.))
                    .py(px(4.))
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .child(t(locale, "inspector.schemaConstraints")),
            );
            let extra_base = format!("{base}/schema-extra");
            section = section.child(
                div().px(px(6.)).child(self.context_json_el(
                    th,
                    cx,
                    &extra_schema,
                    None,
                    0,
                    true,
                    extra_base,
                )),
            );
            col = col.child(section);
        }
        col.into_any_element()
    }

    pub fn context_part_el(
        &self,
        th: Theme,
        cx: &mut Context<Self>,
        part: &Value,
        part_ix: usize,
        role: &str,
        base: &str,
    ) -> AnyElement {
        let locale = self.locale();
        let kind = part.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
        let pname = part.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let ptext = part.get("text").and_then(Value::as_str).unwrap_or("").to_string();
        let copy_text = context_part_text(part);
        let mut head = div()
            .flex()
            .items_center()
            .gap_2()
            .px(px(10.))
            .py(px(5.))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .child(match kind.as_str() {
                        "think" => t(locale, "inspector.thinking").to_string(),
                        "text" => {
                            if !pname.is_empty() {
                                pname.clone()
                            } else if role == "system" {
                                t(locale, "inspector.promptText").to_string()
                            } else {
                                t(locale, "inspector.messageText").to_string()
                            }
                        }
                        "definition" => t(locale, "inspector.role.definition").to_string(),
                        "function" => t(locale, "inspector.toolCall").to_string(),
                        "media" => t(locale, "inspector.attachmentData").to_string(),
                        _ => kind.clone(),
                    }),
            );
        if (kind == "definition" || kind == "function" || kind == "media") && !pname.is_empty() {
            head = head.child(
                div()
                    .font_family(code_font_name())
                    .text_size(px(11.))
                    .text_color(th.text)
                    .child(pname.clone()),
            );
        }
        if kind == "text" {
            if let Some(tokens) = part.get("tokens").and_then(Value::as_i64) {
                head = head.child(div().flex_1()).child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.faint)
                        .child(
                            t(locale, "inspector.tokens").replace(
                                "{n}",
                                &formatTokens::formatTokenEstimate(tokens)
                                    .trim_start_matches('~')
                                    .to_string(),
                            ),
                        ),
                );
            }
        }
        if kind == "media" {
            head = head.child(div().flex_1()).child(
                div()
                    .text_size(px(11.))
                    .text_color(th.faint)
                    .child(t(locale, "inspector.mediaHint")),
            );
        }
        if !copy_text.is_empty() {
            let copy_value = copy_text.clone();
            head = head.child(div().flex_1()).child(
                div()
                    .id(("ctx-part-copy", context_path_hash(&format!("{base}/part/{part_ix}"))))
                    .flex_none()
                    .px(px(6.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover))
                    .child(t(locale, "inspector.copyPart"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if copy_value.is_empty() {
                                this.status = t(this.locale(), "inspector.copyFailed").to_string();
                            } else {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_value.clone()));
                                this.status = t(this.locale(), "inspector.copied").to_string();
                            }
                            cx.notify();
                        }),
                    ),
            );
        }
        let mut box_col = div()
            .flex()
            .flex_col()
            .rounded(px(6.))
            .border(px(0.5))
            .border_color(th.line)
            .overflow_hidden()
            .child(head);
        match kind.as_str() {
            "think" | "text" => {
                box_col = box_col.child(
                    div()
                        .px(px(10.))
                        .py(px(8.))
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(ptext),
                );
            }
            "definition" => {
                let empty_obj = Value::Object(serde_json::Map::new());
                let data = part.get("data").unwrap_or(&empty_obj);
                let schema = data.get("parameters").unwrap_or(&empty_obj);
                let description = data
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let part_base = format!("{base}/part/{part_ix}");
                box_col = box_col.child(
                    div()
                        .px(px(4.))
                        .child(self.context_tool_el(th, cx, description, schema, &part_base)),
                );
            }
            "function" | "media" => {
                let empty_obj = Value::Object(serde_json::Map::new());
                let data = part.get("data").unwrap_or(&empty_obj);
                let part_base = format!("{base}/part/{part_ix}");
                box_col = box_col.child(
                    div()
                        .px(px(6.))
                        .py(px(4.))
                        .child(self.context_json_el(th, cx, data, None, 0, true, part_base)),
                );
            }
            _ => {
                let body = match part.get("data") {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) => serde_json::to_string_pretty(other).unwrap_or_default(),
                    None => ptext.clone(),
                };
                box_col = box_col.child(
                    div()
                        .px(px(10.))
                        .py(px(8.))
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(body),
                );
            }
        }
        box_col.into_any_element()
    }

    pub fn context_parsed_body(
        &self,
        th: Theme,
        cx: &mut Context<Self>,
        detail: &Value,
    ) -> AnyElement {
        let role = detail
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let detail_id = detail
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or(&self.context_detail_id)
            .to_string();
        let base = format!("ctx:{detail_id}");
        if role == "definition" {
            let empty_obj = Value::Object(serde_json::Map::new());
            let raw = detail.get("raw").unwrap_or(&empty_obj);
            let fn_obj: &Value = match raw.get("function") {
                Some(f) if f.as_object().map(|o| !o.is_empty()).unwrap_or(false) => f,
                _ => raw,
            };
            let schema: &Value = fn_obj
                .get("parameters")
                .or_else(|| fn_obj.get("input_schema"))
                .or_else(|| fn_obj.get("inputSchema"))
                .unwrap_or(&empty_obj);
            let description = fn_obj
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("");
            return self.context_tool_el(th, cx, description, schema, &base);
        }
        let parts = detail
            .get("parts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if parts.is_empty() {
            return div()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(t(self.locale(), "inspector.emptyMessage"))
                .into_any_element();
        }
        let mut col = div().flex().flex_col().gap_2();
        for (ix, part) in parts.iter().enumerate() {
            col = col.child(self.context_part_el(th, cx, part, ix, &role, &base));
        }
        col.into_any_element()
    }

    pub fn panel_context_page(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(sid) = self.selected.clone() else {
            return div()
                .px(px(16.))
                .py(px(16.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.select_context")),
                )
                .into_any_element();
        };
        if self.context_session.as_deref() != Some(sid.as_str()) && !self.context_loading {
            self.context_session = Some(sid.clone());
            self.context_loading = true;
            self.context_filter_roles.clear();
            self.context_tools_open = false;
            self.context_detail_id.clear();
            self.context_detail = None;
            self.context_detail_source = false;
            self.context_json_open.clear();
            self.context_json_expand.clear();
            self.context_nav_pending = None;
            self.context_tools.clear();
            self.context_total = 0;
            self.context_has_more = false;
            self.context_auto_dirty = false;
            let agent = self.view_agent.clone();
            let _ = self.cmd_tx.send(UiCmd::RefreshContext(sid.clone(), agent, Vec::new(), 0, 100, false));
            let _ = self.cmd_tx.send(UiCmd::GoalQueueRefresh(sid.clone()));
            if self.cron_session.as_deref() != Some(sid.as_str()) {
                self.cron_session = Some(sid.clone());
                let _ = self.cmd_tx.send(UiCmd::CronRefresh(sid.clone()));
            }
            let _ = self.cmd_tx.send(UiCmd::FetchSpec(sid.clone()));
            let _ = self.cmd_tx.send(UiCmd::FetchEnvironment(sid.clone()));
            let _ = self.cmd_tx.send(UiCmd::FetchChildren(sid.clone()));
            let _ = self.cmd_tx.send(UiCmd::FetchHelloWorld(sid.clone()));
            let _ = self.cmd_tx.send(UiCmd::FetchTower(sid.clone()));
            let _ = self.cmd_tx.send(UiCmd::SessionMcpRefresh(sid.clone()));
            let _ = self.cmd_tx.send(UiCmd::ImportCandidatesFetch);
        }
        let mut col = div()
            .id("context-scroll")
            .overflow_y_scroll()
            .track_scroll(&self.context_scroll)
            .flex()
            .flex_col()
            .gap_4()
            .px(px(12.))
            .py(px(12.));
        {
            if let Some(row) = self
                .sessions
                .iter()
                .find(|s| self.selected.as_deref() == Some(s.id.as_str()))
                .cloned()
            {
                let folder_path = row
                    .worktree
                    .as_ref()
                    .and_then(|w| w.get("path"))
                    .and_then(Value::as_str)
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        if !row.workspace_root.is_empty() {
                            row.workspace_root.clone()
                        } else {
                            row.cwd.clone()
                        }
                    });
                if !folder_path.is_empty() {
                    let fname = path_basename(&folder_path);
                    let mut fcol = div().flex().flex_col().gap_1();
                    fcol = fcol.child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.text)
                            .child(fname),
                    );
                    let has_git = !row.git_branch.is_empty()
                        || row.git_additions != 0
                        || row.git_deletions != 0
                        || row.pr_number != 0;
                    if has_git {
                        let mut meta = div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(div().child(if row.git_branch.is_empty() {
                                "未检出".to_string()
                            } else {
                                row.git_branch.clone()
                            }));
                        if row.git_ahead > 0 {
                            meta = meta.child(
                                div()
                                    .text_color(th.warning)
                                    .child(format!("↑{}", row.git_ahead)),
                            );
                        }
                        if row.git_behind > 0 {
                            meta = meta.child(
                                div()
                                    .text_color(th.accent)
                                    .child(format!("↓{}", row.git_behind)),
                            );
                        }
                        fcol = fcol.child(meta);
                        let changes_label = if row.git_additions == 0 && row.git_deletions == 0 {
                            "无更改".to_string()
                        } else {
                            format!("更改 +{} -{}", row.git_additions, row.git_deletions)
                        };
                        let btn_diff = self.settings_btn(
                            "ctx-folder-diff",
                            &changes_label,
                            th,
                            cx,
                            |this, cx| {
                                this.open_panel_page(PanelPage::Changes, cx);
                            },
                        );
                        fcol = fcol.child(btn_diff);
                        if row.pr_number != 0 && !row.pr_url.is_empty() {
                            let pr_url = row.pr_url.clone();
                            let pr_state_label = match row
                                .pr_state
                                .trim()
                                .to_lowercase()
                                .replace('_', "-")
                                .as_str()
                            {
                                "open" => "Open",
                                "closed" => "Closed",
                                "merged" => "Merged",
                                "draft" => "Draft",
                                _ => "Unknown",
                            };
                            let btn_pr = self.settings_btn(
                                "ctx-folder-pr",
                                &format!("PR #{} · {}", row.pr_number, pr_state_label),
                                th,
                                cx,
                                move |this, cx| {
                                    open_url(&pr_url);
                                    cx.notify();
                                },
                            );
                            fcol = fcol.child(btn_pr);
                        }
                    } else {
                        fcol = fcol.child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child("非 Git 目录"),
                        );
                    }
                    col = col.child(fcol);
                }
            }
        }
        let mut ctx = div().flex().flex_col().gap_2();
        {
            let locale = self.locale();
            let row_info = self.sessions.iter().find(|s| s.id == sid).cloned();
            let none_text = t(locale, "statuspanel.none").to_string();
            let make_row = |label: String, value: AnyElement| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .py(px(4.))
                    .child(
                        div()
                            .w(px(96.))
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(label),
                    )
                    .child(value)
            };
            let make_value = |text: String, color: Hsla| {
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color)
                    .child(text)
                    .into_any_element()
            };
            let mut status = div().flex().flex_col().gap_1();
            let model_text = row_info
                .as_ref()
                .map(|r| r.model.clone())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| none_text.clone());
            status = status.child(make_row(
                t(locale, "statuspanel.model").to_string(),
                make_value(model_text, th.text),
            ));
            let (efforts, default_effort_str) = row_info
                .as_ref()
                .and_then(|r| self.models.iter().find(|m| m.id == r.model))
                .map(|m| (m.efforts.clone(), m.default_effort.clone()))
                .unwrap_or_default();
            let segments = thinking_segments(&efforts, "toggle");
            let default_level = thinking_default_level(
                &efforts,
                if default_effort_str.is_empty() {
                    None
                } else {
                    Some(default_effort_str.as_str())
                },
                "toggle",
            );
            let current_level: String = match row_info.as_ref() {
                Some(r) if !r.thinking_enabled => "off".to_string(),
                Some(r) if !r.thinking_effort.is_empty() => r.thinking_effort.clone(),
                _ => default_level.clone(),
            };
            let thinking_value: AnyElement = if segments.len() > 1 {
                let mut seg_row = div().flex().items_center().gap_1();
                for (seg_ix, seg) in segments.iter().enumerate() {
                    let seg_sid = sid.clone();
                    let seg_value = seg.clone();
                    let committed = commit_thinking_level(&seg_value, &default_level);
                    let is_active = current_level == seg_value;
                    seg_row = seg_row.child(
                        div()
                            .id(("status-thinking-seg", seg_ix))
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .when(is_active, |d| d.bg(th.selected_soft).text_color(th.accent))
                            .when(!is_active, |d| d.text_color(th.muted))
                            .child(effort_label(&seg_value))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    let _ = this
                                        .cmd_tx
                                        .send(UiCmd::SetThinking(seg_sid.clone(), committed.clone()));
                                    cx.notify();
                                }),
                            ),
                    );
                }
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(seg_row)
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.faint)
                            .child(t(locale, "statuspanel.cacheNote")),
                    )
                    .into_any_element()
            } else {
                make_value(
                    effort_label(segments.first().map(|s| s.as_str()).unwrap_or("on")),
                    th.text,
                )
            };
            status = status.child(make_row(
                t(locale, "statuspanel.thinking").to_string(),
                thinking_value,
            ));
            let (perm_text, perm_color) = match row_info.as_ref().map(|r| r.perm_mode.as_str()) {
                Some("auto") => (t(locale, "statuspanel.permAuto").to_string(), th.danger),
                Some("yolo") => (t(locale, "statuspanel.permYolo").to_string(), th.warning),
                _ => (t(locale, "statuspanel.permManual").to_string(), th.text),
            };
            status = status.child(make_row(
                t(locale, "statuspanel.permission").to_string(),
                make_value(perm_text, perm_color),
            ));
            let mode_value = |on: bool| {
                make_value(
                    if on {
                        t(locale, "statuspanel.on").to_string()
                    } else {
                        t(locale, "statuspanel.off").to_string()
                    },
                    if on { th.accent } else { th.text },
                )
            };
            status = status.child(make_row(
                t(locale, "statuspanel.planMode").to_string(),
                mode_value(row_info.as_ref().map(|r| r.plan_mode).unwrap_or(false)),
            ));
            status = status.child(make_row(
                t(locale, "statuspanel.swarmMode").to_string(),
                mode_value(row_info.as_ref().map(|r| r.swarm_mode).unwrap_or(false)),
            ));
            status = status.child(make_row(
                t(locale, "statuspanel.towerMode").to_string(),
                mode_value(row_info.as_ref().map(|r| r.tower_mode).unwrap_or(false)),
            ));
            let (ctx_used, ctx_max) = self
                .context_summary
                .as_ref()
                .map(|s| {
                    (
                        s.get("tokens")
                            .and_then(|tk| tk.get("used"))
                            .and_then(Value::as_i64)
                            .unwrap_or(0),
                        s.get("tokens")
                            .and_then(|tk| tk.get("max"))
                            .and_then(Value::as_i64),
                    )
                })
                .unwrap_or((0, None));
            let ctx_value: AnyElement = match ctx_max {
                Some(mx) if mx > 0 => {
                    let pct = ((ctx_used as f64 / mx as f64) * 100.0)
                        .ceil()
                        .clamp(0.0, 100.0) as i64;
                    let text = t(locale, "statuspanel.contextValue")
                        .replace("{used}", &formatTokens::formatTokens(ctx_used))
                        .replace("{max}", &formatTokens::formatTokens(mx))
                        .replace("{pct}", &pct.to_string());
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(make_value(text, th.text))
                        .child(
                            div()
                                .w(px(80.))
                                .h(px(5.))
                                .rounded_full()
                                .overflow_hidden()
                                .bg(th.line)
                                .child(
                                    div()
                                        .h(px(5.))
                                        .w(px(80.0 * pct as f32 / 100.0))
                                        .bg(th.accent),
                                ),
                        )
                        .into_any_element()
                }
                _ => make_value(none_text.clone(), th.text),
            };
            status = status.child(make_row(
                t(locale, "statuspanel.context").to_string(),
                ctx_value,
            ));
            status = status.child(make_row(
                t(locale, "statuspanel.cost").to_string(),
                make_value(none_text.clone(), th.text),
            ));
            status = status.child(make_row(
                t(locale, "statuspanel.sessionId").to_string(),
                make_value(sid.clone(), th.text),
            ));
            ctx = ctx.child(status);
        }
        if !self.warning_notices.is_empty() {
            let mut warnings_col = div().flex().flex_col().gap_2();
            warnings_col = warnings_col.child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.text)
                    .child(t(self.locale(), "warnings.panelTitle")),
            );
            for (ix, notice) in self.warning_notices.clone().iter().enumerate() {
                let sev_color = match notice.severity.as_str() {
                    "error" => th.danger,
                    "warning" => th.warning,
                    "success" => th.accent,
                    _ => th.muted,
                };
                let sev_glyph = match notice.severity.as_str() {
                    "error" => "✕",
                    "warning" => "⚠",
                    "success" => "✓",
                    _ => "ℹ",
                };
                let mut copy_text = notice.title.clone();
                if !notice.message.is_empty() {
                    copy_text.push('\n');
                    copy_text.push_str(&notice.message);
                }
                for (label, value) in &notice.details {
                    copy_text.push_str(&format!("\n{label}: {value}"));
                }
                let mut card = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .rounded(px(6.))
                    .border(px(0.5))
                    .border_color(th.line)
                    .px(px(8.))
                    .py(px(6.));
                let dismiss_key = notice.key.clone();
                let head_row = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(sev_color)
                            .child(sev_glyph.to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(notice.title.clone()),
                    )
                    .child(
                        div()
                            .id(("warning-copy", ix))
                            .flex_none()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .hover(|d| d.bg(th.hover))
                            .child(t(self.locale(), "common.copy"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |_this, _ev, _w, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        copy_text.clone(),
                                    ));
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id(("warning-dismiss", ix))
                            .flex_none()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .hover(|d| d.bg(th.hover))
                            .child(t(self.locale(), "warnings.dismiss"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    this.dismiss_warning(&dismiss_key);
                                    cx.notify();
                                }),
                            ),
                    );
                card = card.child(head_row);
                if !notice.message.is_empty() {
                    card = card.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(notice.message.clone()),
                    );
                }
                for (label, value) in &notice.details {
                    card = card.child(
                        div()
                            .flex()
                            .gap_2()
                            .text_size(px(11.))
                            .child(
                                div()
                                    .text_color(th.faint)
                                    .child(format!("{label}:")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(th.muted)
                                    .child(value.clone()),
                            ),
                    );
                }
                warnings_col = warnings_col.child(card);
            }
            ctx = ctx.child(warnings_col);
        }
        ctx = ctx.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.context")))
                .child(div().flex_1())
                .child(
                    div()
                        .id("context-refresh")
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "common.refresh"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.context_refresh(cx);
                            }),
                        ),
                )
                .child(
                    div()
                        .id("context-compact")
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(t(self.locale(), "inspector.compactContext"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.compact_now(cx, false);
                            }),
                        ),
                ),
        );
        ctx = ctx.child(
            div()
                .rounded(px(6.))
                .border(px(0.5))
                .border_color(th.line_strong)
                .px(px(8.))
                .py(px(4.))
                .child(
                    Textarea::new(&self.compact_input)
                        .appearance(false)
                        .bordered(false)
                        .w_full(),
                ),
        );
        if let Some(err) = &self.context_error {
            let mut err_row = div()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(12.))
                .text_color(th.danger)
                .child(div().flex_1().min_w_0().child(err.clone()));
            if self.context_summary.is_none() {
                err_row = err_row.child(
                    div()
                        .id("context-retry")
                        .flex_none()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_color(th.accent)
                        .child(t(self.locale(), "inspector.retry"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.context_refresh(cx);
                            }),
                        ),
                );
            }
            ctx = ctx.child(err_row);
        }
        if self.context_loading && self.context_summary.is_none() {
            ctx = ctx.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(t(self.locale(), "common.loading")),
            );
        }
        if let Some(summary) = self.context_summary.clone() {
            let used = summary
                .get("tokens")
                .and_then(|t| t.get("used"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let max = summary
                .get("tokens")
                .and_then(|t| t.get("max"))
                .and_then(Value::as_i64);
            let model = summary.get("model").and_then(Value::as_str).unwrap_or("");
            ctx = ctx.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(tr_fmt_named(
                        self.locale(),
                        "已用 {used}{} tokens{}",
                        &[
                            ("used", used.to_string()),
                            (
                                "",
                                max.map(|m| format!(" / {m}")).unwrap_or_default(),
                            ),
                            (
                                "",
                                if model.is_empty() {
                                    String::new()
                                } else {
                                    format!(" · {model}")
                                },
                            ),
                        ],
                    )),
            );
            if let Some(captured_at) = summary.get("captured_at").and_then(Value::as_i64) {
                ctx = ctx.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .text_size(px(11.))
                        .text_color(th.faint)
                        .child(div().flex_none().child(context_time_label(captured_at)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(t(self.locale(), "inspector.currentContextHint")),
                        ),
                );
            }
            if let Some(groups) = summary.get("groups").and_then(Value::as_array) {
                let group_locale = self.locale();
                for g in groups {
                    let role_key = g
                        .get("role")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let count = g.get("count").and_then(Value::as_i64).unwrap_or(0);
                    let tokens = g.get("tokens").and_then(Value::as_i64).unwrap_or(0);
                    let selected = self.context_filter_roles.iter().any(|r| r == &role_key);
                    let toggle_role = role_key.clone();
                    ctx = ctx.child(
                        div()
                            .id(("context-group", context_path_hash(&role_key)))
                            .flex()
                            .gap_2()
                            .items_center()
                            .rounded(px(4.))
                            .px(px(4.))
                            .py(px(2.))
                            .cursor_pointer()
                            .hover(|d| d.bg(th.hover))
                            .when(selected, |d| d.bg(th.accent_soft))
                            .text_size(px(12.))
                            .child(
                                div()
                                    .w(px(90.))
                                    .flex_none()
                                    .text_color(if selected { th.accent } else { th.text })
                                    .child(inspector_role_label(group_locale, &role_key)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_color(th.muted)
                                    .child(tr_fmt_named(self.locale(), "{count} 条 · {tokens} tok", &[("count", (count).to_string()), ("tokens", (tokens).to_string())])),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    this.context_toggle_role(&toggle_role, cx);
                                }),
                            ),
                    );
                }
            }
        }
        if self.context_filtering() {
            ctx = ctx.child(
                div()
                    .id("context-clear-filter")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.accent)
                    .child(t(self.locale(), "inspector.clearFilter"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.context_clear_filter(cx);
                        }),
                    ),
            );
        }
        for warning in self.session_warnings.clone() {
            ctx = ctx.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.danger)
                    .child(format!("⚠ {warning}")),
            );
        }
        if self.context_summary.is_some() {
            ctx = ctx.child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(11.))
                    .text_color(th.faint)
                    .child(t(self.locale(), "inspector.messageOrder"))
                    .child(t(self.locale(), "inspector.tokenCount")),
            );
        }
        if self.context_show_grouped() {
            if let Some(system_item) = self.context_grouped_system() {
                ctx = ctx.child(self.context_item_row(th, cx, &system_item, 0));
            }
            let tools_snapshot = self.context_tools.clone();
            let tools_open = self.context_tools_open;
            let definition_size: i64 = tools_snapshot.iter().map(|tool| tool.tokens).sum();
            let tool_names = tools_snapshot
                .iter()
                .map(|tool| tool.name.clone())
                .collect::<Vec<_>>()
                .join(", ");
            let list_locale = self.locale();
            let mut tools_block = div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("context-tools-toggle")
                        .flex()
                        .items_center()
                        .gap_2()
                        .px(px(6.))
                        .py(px(4.))
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(10.))
                                .text_color(th.faint)
                                .child(if tools_open { "⌄" } else { "›" }),
                        )
                        .child(
                            div()
                                .w(px(8.))
                                .h(px(8.))
                                .ml(px(10.))
                                .mr(px(10.))
                                .flex_none()
                                .rounded(px(2.))
                                .bg(th.muted),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .child(format!(
                                    "{} · {}",
                                    t(list_locale, "inspector.role.definition"),
                                    tools_snapshot.len()
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(tool_names),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.))
                                .font_family(code_font_name())
                                .text_color(th.faint)
                                .child(formatTokens::formatTokenEstimate(definition_size)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.context_tools_open = !this.context_tools_open;
                                cx.notify();
                            }),
                        ),
                );
            if tools_open {
                for (tix, tool) in tools_snapshot.iter().enumerate() {
                    tools_block = tools_block.child(
                        div()
                            .ml(px(16.))
                            .child(self.context_item_row(th, cx, tool, 1000 + tix)),
                    );
                }
            }
            ctx = ctx.child(tools_block);
        }
        for (lix, item) in self.context_listed().iter().enumerate() {
            ctx = ctx.child(self.context_item_row(th, cx, item, 2000 + lix));
        }
        if self.context_has_more {
            let remaining = (self.context_total - self.context_items.len() as i64).max(0);
            let more_label = if self.context_loading_more {
                t(self.locale(), "common.loading").to_string()
            } else {
                t(self.locale(), "inspector.showMore")
                    .replace("{n}", &remaining.to_string())
            };
            ctx = ctx.child(
                div()
                    .id("context-show-more")
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.accent)
                    .child(more_label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.context_fetch_more(cx);
                        }),
                    ),
            );
        }
        if !self.context_detail_id.is_empty() {
            let detail_locale = self.locale();
            let nav_items = self.context_navigable();
            let detail_index = nav_items
                .iter()
                .position(|i| i.id == self.context_detail_id);
            let detail_total = self.context_navigable_total();
            let detail_tokens = nav_items
                .iter()
                .find(|i| i.id == self.context_detail_id)
                .map(|i| i.tokens)
                .unwrap_or(0);
            let detail_title = match nav_items
                .iter()
                .find(|i| i.id == self.context_detail_id)
            {
                Some(found) => {
                    let mut parts: Vec<String> = Vec::new();
                    if let Some(seq) = found.sequence {
                        parts.push(format!("#{seq}"));
                    }
                    parts.push(context_item_label(detail_locale, found));
                    if !found.name.is_empty() {
                        parts.push(found.name.clone());
                    }
                    parts.join(" · ")
                }
                None => self.context_detail_id.clone(),
            };
            let mut detail_head = div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.text)
                        .child(detail_title),
                );
            if detail_total > 0 {
                if let Some(idx) = detail_index {
                    detail_head = detail_head.child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(th.faint)
                            .child(format!("{} / {}", idx + 1, detail_total)),
                    );
                }
            }
            detail_head = detail_head.child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(th.faint)
                    .child(
                        t(detail_locale, "inspector.tokens").replace(
                            "{n}",
                            &formatTokens::formatTokenEstimate(detail_tokens)
                                .trim_start_matches('~')
                                .to_string(),
                        ),
                    ),
            );
            let source_mode = self.context_detail_source;
            detail_head = detail_head
                .child(
                    div()
                        .id("context-mode-parsed")
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .flex_none()
                        .cursor_pointer()
                        .text_size(px(11.))
                        .when(!source_mode, |d| d.bg(th.selected_soft).text_color(th.accent))
                        .when(source_mode, |d| d.text_color(th.muted))
                        .child(t(detail_locale, "inspector.parsedContent"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.context_detail_source = false;
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    div()
                        .id("context-mode-source")
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .flex_none()
                        .cursor_pointer()
                        .text_size(px(11.))
                        .when(source_mode, |d| d.bg(th.selected_soft).text_color(th.accent))
                        .when(!source_mode, |d| d.text_color(th.muted))
                        .child(t(detail_locale, "inspector.sourceCode"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.context_detail_source = true;
                                cx.notify();
                            }),
                        ),
                );
            let at_first = detail_index.map(|ix| ix == 0).unwrap_or(true);
            let at_last = detail_index
                .map(|ix| ix + 1 >= nav_items.len() && !self.context_has_more)
                .unwrap_or(true);
            let copy_label = if source_mode {
                match self
                    .context_detail
                    .as_ref()
                    .and_then(|detail| detail.get("raw"))
                {
                    Some(Value::String(_)) | None => t(detail_locale, "inspector.copyText"),
                    Some(_) => t(detail_locale, "inspector.copyJson"),
                }
            } else {
                t(detail_locale, "inspector.copyText")
            };
            detail_head = detail_head
                .child(
                    div()
                        .id("context-detail-prev")
                        .px(px(4.))
                        .flex_none()
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .when(at_first, |d| d.opacity(0.4))
                        .child("‹")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.context_navigate(-1, cx);
                            }),
                        ),
                )
                .child(
                    div()
                        .id("context-detail-next")
                        .px(px(4.))
                        .flex_none()
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .when(at_last, |d| d.opacity(0.4))
                        .child("›")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.context_navigate(1, cx);
                            }),
                        ),
                )
                .child(
                    div()
                        .id("context-detail-copy")
                        .px(px(4.))
                        .flex_none()
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(copy_label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                let text = match &this.context_detail {
                                    Some(detail) if this.context_detail_source => {
                                        context_source_text(detail)
                                    }
                                    Some(detail) => context_item_text(detail),
                                    None => String::new(),
                                };
                                if text.is_empty() {
                                    this.status =
                                        t(this.locale(), "inspector.copyFailed").to_string();
                                } else {
                                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                                    this.status =
                                        t(this.locale(), "inspector.copied").to_string();
                                }
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    div()
                        .id("context-detail-close")
                        .px(px(4.))
                        .flex_none()
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child("✕")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.context_detail_id.clear();
                                this.context_detail = None;
                                cx.notify();
                            }),
                        ),
                );
            ctx = ctx.child(detail_head);
            match self.context_detail.clone() {
                None => {
                    ctx = ctx.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(t(self.locale(), "common.loading")),
                    );
                }
                Some(detail_val) => {
                    if self.context_detail_source {
                        ctx = ctx.child(
                            div()
                                .px(px(8.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .bg(th.sunken)
                                .text_size(px(11.))
                                .font_family(code_font_name())
                                .text_color(th.text)
                                .child(context_source_text(&detail_val)),
                        );
                    } else {
                        ctx = ctx.child(self.context_parsed_body(th, cx, &detail_val));
                    }
                }
            }
        }
        col = col.child(ctx);
        let mut goals_col = div().flex().flex_col().gap_2();
        goals_col = goals_col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.goal_queue")))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(format!("{}", self.goals.len())),
                ),
        );
        if let Some(current) = &self.goal_text {
            goals_col = goals_col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.accent)
                    .child(tr_fmt_named(self.locale(), "当前目标: {current}", &[("current", (current).to_string())])),
            );
        }
        if let Some((judge_text, rejected)) = self.goal_judge_line() {
            goals_col = goals_col.child(
                div()
                    .text_size(px(12.))
                    .text_color(if rejected { th.danger } else { th.muted })
                    .child(judge_text),
            );
        }
        if self.goals.is_empty() {
            goals_col = goals_col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(self.tr_text("当前会话没有排队中的目标。")),
            );
        }
        let goals_total = self.goals.len();
        let bordered_input = |entity: &Entity<TextareaState>| {
            div()
                .rounded(px(6.))
                .border(px(0.5))
                .border_color(th.line_strong)
                .px(px(8.))
                .py(px(4.))
                .child(
                    Textarea::new(entity)
                        .appearance(false)
                        .bordered(false)
                        .w_full(),
                )
        };
        for (gix, goal) in self.goals.clone().iter().enumerate() {
            let gid = goal.id.clone();
            let gsid = sid.clone();
            if self.goal_queue_editing_id.as_deref() == Some(gid.as_str()) {
                let objective_empty =
                    self.goal_queue_objective_in.read(cx).value().trim().is_empty();
                let gid_save = gid.clone();
                let gsid_save = gsid.clone();
                let mut edit_col = div()
                    .id(("goal-row", gix))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p(px(8.))
                    .rounded(px(8.))
                    .border(px(0.5))
                    .border_color(th.line)
                    .child(bordered_input(&self.goal_queue_objective_in))
                    .child(bordered_input(&self.goal_queue_criterion_in))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(self.tr_text("可选。留空表示不设置单独的完成标准。")),
                    );
                let mut edit_actions = div().flex().flex_row().gap_2().justify_end();
                edit_actions = edit_actions.child(
                    div()
                        .id(("goal-edit-cancel", gix))
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .border(px(0.5))
                        .border_color(th.line)
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .hover(|d| d.bg(th.hover))
                        .child(self.tr_text("取消"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.goal_queue_editing_id = None;
                                let obj_in = this.goal_queue_objective_in.clone();
                                let crit_in = this.goal_queue_criterion_in.clone();
                                obj_in.update(cx, |state, cx| {
                                    state.set_value("", _w, cx);
                                });
                                crit_in.update(cx, |state, cx| {
                                    state.set_value("", _w, cx);
                                });
                                cx.notify();
                            }),
                        ),
                );
                edit_actions = edit_actions.child(
                    div()
                        .id(("goal-edit-save", gix))
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .bg(th.send_bg)
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.send_icon)
                        .when(objective_empty, |d| d.opacity(0.55))
                        .child(self.tr_text("保存"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                let objective = this
                                    .goal_queue_objective_in
                                    .read(cx)
                                    .value()
                                    .trim()
                                    .to_string();
                                if objective.is_empty() {
                                    return;
                                }
                                let criterion = this
                                    .goal_queue_criterion_in
                                    .read(cx)
                                    .value()
                                    .trim()
                                    .to_string();
                                this.goal_queue_editing_id = None;
                                let obj_in = this.goal_queue_objective_in.clone();
                                let crit_in = this.goal_queue_criterion_in.clone();
                                obj_in.update(cx, |state, cx| {
                                    state.set_value("", _w, cx);
                                });
                                crit_in.update(cx, |state, cx| {
                                    state.set_value("", _w, cx);
                                });
                                let _ = this.cmd_tx.send(UiCmd::GoalQueueEdit(
                                    gsid_save.clone(),
                                    gid_save.clone(),
                                    objective,
                                    criterion,
                                ));
                                cx.notify();
                            }),
                        ),
                );
                edit_col = edit_col.child(edit_actions);
                goals_col = goals_col.child(edit_col);
                continue;
            }
            let can_up = gix > 0 && self.goal_promoting_id.is_none();
            let can_down = gix + 1 < goals_total && self.goal_promoting_id.is_none();
            let gid_up = gid.clone();
            let gsid_up = gsid.clone();
            let gid_down = gid.clone();
            let gsid_down = gsid.clone();
            let gid_rm = gid.clone();
            let gsid_rm = gsid.clone();
            let gid_edit = gid.clone();
            let goal_obj = goal.objective.clone();
            let goal_crit = goal.completion_criterion.clone();
            let mut row_col = div()
                .id(("goal-row", gix))
                .flex()
                .flex_col()
                .gap_1()
                .p(px(8.))
                .rounded(px(8.))
                .border(px(0.5))
                .border_color(th.line)
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(goal.objective.clone()),
                );
            if !goal.completion_criterion.is_empty() {
                row_col = row_col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(goal.completion_criterion.clone()),
                );
            }
            row_col = row_col.child(
                div()
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .child(tr_fmt_named(
                        self.locale(),
                        "第 {index} 个，共 {total} 个",
                        &[
                            ("index", format!("{}", gix + 1)),
                            ("total", format!("{}", goals_total)),
                        ],
                    )),
            );
            let mut actions = div().flex().flex_row().flex_wrap().gap_1();
            actions = actions.child(
                div()
                    .id(("goal-up", gix))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .border(px(0.5))
                    .border_color(th.line)
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .when(can_up, |d| d.cursor_pointer().hover(|d| d.bg(th.hover)))
                    .when(!can_up, |d| d.opacity(0.45))
                    .child(self.tr_text("上移"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if !can_up {
                                return;
                            }
                            let _ = this.cmd_tx.send(UiCmd::GoalQueueMove(
                                gsid_up.clone(),
                                gid_up.clone(),
                                "up".to_string(),
                            ));
                            cx.notify();
                        }),
                    ),
            );
            actions = actions.child(
                div()
                    .id(("goal-down", gix))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .border(px(0.5))
                    .border_color(th.line)
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .when(can_down, |d| d.cursor_pointer().hover(|d| d.bg(th.hover)))
                    .when(!can_down, |d| d.opacity(0.45))
                    .child(self.tr_text("下移"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if !can_down {
                                return;
                            }
                            let _ = this.cmd_tx.send(UiCmd::GoalQueueMove(
                                gsid_down.clone(),
                                gid_down.clone(),
                                "down".to_string(),
                            ));
                            cx.notify();
                        }),
                    ),
            );
            actions = actions.child(
                div()
                    .id(("goal-edit", gix))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .border(px(0.5))
                    .border_color(th.line)
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover))
                    .child(self.tr_text("编辑"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if this.goal_promoting_id.is_some() {
                                return;
                            }
                            this.goal_queue_editing_id = Some(gid_edit.clone());
                            let obj_in = this.goal_queue_objective_in.clone();
                            let crit_in = this.goal_queue_criterion_in.clone();
                            obj_in.update(cx, |state, cx| {
                                state.set_value(&goal_obj, _w, cx);
                            });
                            crit_in.update(cx, |state, cx| {
                                state.set_value(&goal_crit, _w, cx);
                            });
                            cx.notify();
                        }),
                    ),
            );
            actions = actions.child(
                div()
                    .id(("goal-remove", gix))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .border(px(0.5))
                    .border_color(th.line)
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover))
                    .child(self.tr_text("移除"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if this.goal_promoting_id.is_some() {
                                return;
                            }
                            let _ = this.cmd_tx.send(UiCmd::GoalQueueRemove(
                                gsid_rm.clone(),
                                gid_rm.clone(),
                            ));
                            cx.notify();
                        }),
                    ),
            );
            if self.goal_promote_confirm_id.as_deref() == Some(goal.id.as_str()) {
                let confirm_col = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p(px(8.))
                    .rounded(px(6.))
                    .border(px(0.5))
                    .border_color(th.accent)
                    .bg(th.accent_soft)
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.text)
                            .child(t(self.locale(), "goalQueue.startTitle")),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(
                                t(self.locale(), "goalQueue.startConfirm")
                                    .replace("{objective}", &goal.objective),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .justify_end()
                            .child(
                                div()
                                    .id(("goal-promote-cancel", gix))
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded(px(6.))
                                    .border(px(0.5))
                                    .border_color(th.line)
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .hover(|d| d.bg(th.hover))
                                    .child(self.tr_text("取消"))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            this.goal_promote_cancel_confirm(cx);
                                        }),
                                    ),
                            )
                            .child(
                                div()
                                    .id(("goal-promote-confirm", gix))
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded(px(6.))
                                    .bg(th.send_bg)
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .text_color(th.send_icon)
                                    .child(t(self.locale(), "goalQueue.confirmStart"))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            this.goal_promote_confirmed(cx);
                                        }),
                                    ),
                            ),
                    );
                row_col = row_col.child(confirm_col);
            } else if self.goal_promoting_id.as_deref() == Some(goal.id.as_str()) {
                row_col = row_col.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "goalQueue.promoting")),
                );
            }
            row_col = row_col.child(actions);
            goals_col = goals_col.child(row_col);
        }
        goals_col = goals_col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .rounded(px(6.))
                        .border(px(0.5))
                        .border_color(th.line_strong)
                        .px(px(8.))
                        .py(px(4.))
                        .child(
                            Textarea::new(&self.goal_input)
                                .appearance(false)
                                .bordered(false)
                                .w_full(),
                        ),
                )
                .child(
                    div()
                        .id("goal-add")
                        .h(px(28.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(self.locale(), "hdr.add"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.goal_add(cx);
                            }),
                        ),
                ),
        );
        col = col.child(goals_col);
        let mut cron_col = div().flex().flex_col().gap_2();
        cron_col = cron_col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.cron")))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(format!("{}", self.cron_tasks.len())),
                ),
        );
        if self.cron_tasks.is_empty() {
            cron_col = cron_col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child("暂无定时任务"),
            );
        }
        for (cix, task) in self.cron_tasks.clone().iter().enumerate() {
            let tid = task.id.clone();
            let tsid = sid.clone();
            let when = if !task.human_schedule.is_empty() {
                task.human_schedule.clone()
            } else {
                task.cron.clone()
            };
            cron_col = cron_col.child(
                div()
                    .id(("cron-row", cix))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(12.)).text_color(th.text).child(task.prompt.clone()))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(th.muted)
                                    .child(format!(
                                        "{when}{}",
                                        if task.next_fire_at.is_empty() {
                                            String::new()
                                        } else {
                                            tr_fmt(self.locale(), " · 下次 {} ", &[(task.next_fire_at).to_string()])
                                        }
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id(("cron-delete", cix))
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child("删除")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    let _ = this.cmd_tx.send(UiCmd::CronRemove(tsid.clone(), tid.clone()));
                                    cx.notify();
                                }),
                            ),
                    ),
            );
        }
        cron_col = cron_col.child(self.settings_input_el(&self.cron_in, th));
        cron_col = cron_col.child(self.settings_input_el(&self.cron_prompt_in, th));
        let btn_cron_add = self.settings_btn("cron-add", "添加定时任务", th, cx, |this, cx| {
            this.cron_add(cx);
        });
        cron_col = cron_col.child(btn_cron_add);
        col = col.child(cron_col);
        // Spec status
        if let Some(spec) = self.spec_data.clone() {
            let mut spec_col = div().flex().flex_col().gap_2();
            spec_col = spec_col.child(div().text_size(px(13.)).text_color(th.text).child("Spec"));
            if let Some(inner) = spec.get("spec") {
                for (k, v) in Self::settings_scalar_rows(inner) {
                    spec_col = spec_col.child(
                        div()
                            .flex()
                            .gap_2()
                            .text_size(px(12.))
                            .child(div().w(px(120.)).flex_none().text_color(th.muted).child(k))
                            .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                    );
                }
            }
            let active = spec.get("active").and_then(Value::as_bool).unwrap_or(false);
            spec_col = spec_col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(if active { "运行中" } else { "未运行" }),
            );
            if !active {
                let btn = self.settings_btn("spec-resume", "恢复运行", th, cx, |this, cx| {
                    if let Some(s) = this.selected.clone() {
                        let _ = this.cmd_tx.send(UiCmd::SpecResume(s));
                    }
                    cx.notify();
                });
                spec_col = spec_col.child(btn);
            }
            col = col.child(spec_col);
        }
        if let Some(tower) = self.tower_data.clone() {
            let mut tower_col = div().flex().flex_col().gap_2();
            tower_col = tower_col.child(div().text_size(px(13.)).text_color(th.text).child("Tower"));
            for (k, v) in Self::settings_scalar_rows(&tower) {
                tower_col = tower_col.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(12.))
                        .child(div().w(px(120.)).flex_none().text_color(th.muted).child(k))
                        .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                );
            }
            col = col.child(tower_col);
        }
        if let Some(hello) = self.hello_data.clone() {
            let mut hello_col = div().flex().flex_col().gap_2();
            hello_col = hello_col.child(
                div()
                    .text_size(px(13.))
                    .text_color(th.text)
                    .child("Hello World"),
            );
            let active = hello.get("active").and_then(Value::as_bool).unwrap_or(false);
            hello_col = hello_col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(if active { "进行中" } else { "未激活" }),
            );
            if let Some(run) = hello.get("run") {
                if !run.is_null() {
                    let stage = run.get("stage").and_then(Value::as_str).unwrap_or("");
                    hello_col = hello_col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(tr_fmt_named(self.locale(), "当前阶段: {stage}", &[("stage", (stage).to_string())])),
                    );
                    if let Some(items) = run.get("items").and_then(Value::as_array) {
                        for item in items {
                            let iid = item.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                            let done = item.get("done").and_then(Value::as_bool).unwrap_or(false);
                            let mut row = div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(12.))
                                        .text_color(th.text)
                                        .child(format!("{} {iid}", if done { "✓" } else { "○" })),
                                );
                            if !done && !iid.is_empty() {
                                let waive_id = iid.clone();
                                let btn = self.settings_btn("hello-waive", "跳过", th, cx, move |this, cx| {
                                    if let Some(s) = this.selected.clone() {
                                        let _ = this.cmd_tx.send(UiCmd::HelloWorldWaive(s, waive_id.clone()));
                                    }
                                    cx.notify();
                                });
                                row = row.child(btn);
                            }
                            hello_col = hello_col.child(row);
                        }
                    }
                }
            }
            hello_col = hello_col.child(self.settings_input_el(&self.hello_in, th));
            let btn_next = self.settings_btn("hello-next", "推进阶段", th, cx, |this, cx| {
                if let Some(s) = this.selected.clone() {
                    let stage = {
                        let v = this.hello_in.read(cx).value().trim().to_string();
                        if v.is_empty() { "next".to_string() } else { v }
                    };
                    let _ = this.cmd_tx.send(UiCmd::HelloWorldStage(s, stage));
                }
                cx.notify();
            });
            hello_col = hello_col.child(btn_next);
            col = col.child(hello_col);
        }
        // Environment: read-only runtime binding (the environments
        // listing routes were removed upstream; TS shows no switcher).
        if let Some(env) = self.env_data.clone() {
            let runtime_id = env
                .get("runtime_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if !runtime_id.is_empty() {
                let mut env_col = div().flex().flex_col().gap_2();
                env_col = env_col.child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.runtime")));
                env_col = env_col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(tr_fmt_named(self.locale(), "当前运行时: {runtime_id}", &[("runtime_id", (runtime_id).to_string())])),
                );
                col = col.child(env_col);
            }
        }
        // Children sessions
        if !self.children.is_empty() {
            let mut child_col = div().flex().flex_col().gap_2();
            child_col = child_col.child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.children")));
            for child in self.children.clone() {
                let cid = child.id.clone();
                let btn = self.settings_btn("child-open", "打开", th, cx, move |this, cx| {
                    this.open_session(cid.clone(), cx);
                });
                child_col = child_col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(if child.title.is_empty() { child.id.clone() } else { child.title.clone() }),
                        )
                        .child(btn),
                );
            }
            col = col.child(child_col);
        }
        // Import candidates
        if !self.import_candidates.is_empty() {
            let mut imp_col = div().flex().flex_col().gap_2();
            let all_ids: Vec<String> = self.import_candidates.iter().map(|c| c.session_id.clone()).collect();
            let btn_all = self.settings_btn("import-all", "全部导入", th, cx, move |this, cx| {
                let _ = this.cmd_tx.send(UiCmd::ImportSessions(all_ids.clone()));
                cx.notify();
            });
            imp_col = imp_col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.importable")))
                    .child(div().flex_1())
                    .child(btn_all),
            );
            for cand in self.import_candidates.clone() {
                let csid = cand.session_id.clone();
                let btn = self.settings_btn("import-one", "导入", th, cx, move |this, cx| {
                    let _ = this.cmd_tx.send(UiCmd::ImportSessions(vec![csid.clone()]));
                    cx.notify();
                });
                imp_col = imp_col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(th.text)
                                        .child(format!("{} · {}", cand.source, cand.cwd)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(th.muted)
                                        .child(cand.path.clone()),
                                ),
                        )
                        .child(btn),
                );
            }
            col = col.child(imp_col);
        }
        // Session MCP servers
        {
            let mut mcp_col = div().flex().flex_col().gap_2();
            mcp_col = mcp_col.child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.session_mcp")));
            if self.session_mcp.is_empty() {
                mcp_col = mcp_col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child("暂无会话 MCP 服务器"),
                );
            }
            for srv in self.session_mcp.clone() {
                let sname = srv.name.clone();
                let ssid = sid.clone();
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(format!(
                                "{} · {} · {} · {} 工具{}",
                                srv.name,
                                srv.transport,
                                srv.status,
                                srv.tool_count,
                                if srv.error.is_empty() {
                                    String::new()
                                } else {
                                    format!(" · {}", srv.error)
                                }
                            )),
                    );
                let detail_name = sname.clone();
                let detail_sid = ssid.clone();
                let btn_detail = self.settings_btn("session-mcp-detail", "详情", th, cx, move |this, cx| {
                    let _ = this.cmd_tx.send(UiCmd::SessionMcpDetail(detail_sid.clone(), detail_name.clone()));
                    cx.notify();
                });
                row = row.child(btn_detail);
                let rec_name = sname.clone();
                let rec_sid = ssid.clone();
                let btn_rec = self.settings_btn("session-mcp-reconnect", "重连", th, cx, move |this, cx| {
                    let _ = this.cmd_tx.send(UiCmd::SessionMcpReconnect(rec_sid.clone(), rec_name.clone()));
                    cx.notify();
                });
                row = row.child(btn_rec);
                mcp_col = mcp_col.child(row);
            }
            if let Some(detail) = self.session_mcp_detail.clone() {
                if let Some(tools) = detail.get("tools").and_then(Value::as_array) {
                    for tool in tools {
                        let tname = tool.get("name").and_then(Value::as_str).unwrap_or("");
                        let tdesc = tool.get("description").and_then(Value::as_str).unwrap_or("");
                        mcp_col = mcp_col.child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(format!("· {tname} {tdesc}")),
                        );
                    }
                }
            }
            col = col.child(mcp_col);
        }
        // Feedback
        {
            let mut fb_col = div().flex().flex_col().gap_2();
            fb_col = fb_col.child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.feedback")));
            {
                let mut cat_row = div().flex().flex_row().gap_1();
                for (cat, key, btn_id) in [
                    ("bug", "gfb.cat_bug", "feedback-cat-bug"),
                    ("suggestion", "gfb.cat_suggestion", "feedback-cat-suggestion"),
                    ("other", "gfb.cat_other", "feedback-cat-other"),
                ] {
                    let label = format!(
                        "{}{}",
                        if self.feedback_category == cat { "● " } else { "" },
                        t(self.locale(), key)
                    );
                    let cat_owned = cat.to_string();
                    let btn = self.settings_btn(btn_id, &label, th, cx, move |this, cx| {
                        this.feedback_category = cat_owned.clone();
                        cx.notify();
                    });
                    cat_row = cat_row.child(btn);
                }
                fb_col = fb_col.child(cat_row);
            }
            fb_col = fb_col.child(self.settings_input_el(&self.feedback_in, th));
            let fb_len = self.feedback_in.read(cx).value().chars().count();
            fb_col = fb_col.child(
                div()
                    .text_size(px(11.))
                    .text_color(if fb_len > 2000 { th.danger } else { th.muted })
                    .child(format!("{fb_len} / 2000")),
            );
            let btn_guide = self.settings_btn("feedback-guide", &t(self.locale(), "fb.learn_more").to_string(), th, cx, |_this, _cx| {
                let url = if _this.locale() == i18n::Locale::Zh {
                    "https://www.kimi.com/code/docs/kimi-code/feedback.html"
                } else {
                    "https://www.kimi.com/code/docs/en/kimi-code/feedback.html"
                };
                open_url(url);
            });
            fb_col = fb_col.child(btn_guide);
            let btn_fb = self.settings_btn("feedback-submit", "提交反馈", th, cx, |this, cx| {
                let content = this.feedback_in.read(cx).value().trim().to_string();
                if content.is_empty() {
                    this.status = "反馈内容不能为空".into();
                    cx.notify();
                    return;
                }
                if content.chars().count() > 2000 {
                    this.status = t(this.locale(), "gfb.limit").to_string();
                    cx.notify();
                    return;
                }
                let _ = this.cmd_tx.send(UiCmd::SubmitFeedback(content, this.feedback_include_session, this.feedback_category.clone()));
                cx.notify();
            });
            fb_col = fb_col.child(btn_fb);
            let include_label = if self.feedback_include_session {
                "包含会话: 开"
            } else {
                "包含会话: 关"
            };
            let btn_include = self.settings_btn("feedback-include-session", include_label, th, cx, |this, cx| {
                this.feedback_include_session = !this.feedback_include_session;
                cx.notify();
            });
            fb_col = fb_col.child(btn_include);
            if let Some(fid) = self.last_feedback_id {
                fb_col = fb_col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(tr_fmt_named(self.locale(), "反馈 #{fid}", &[("fid", (fid).to_string())])),
                );
                let btn_upload_session =
                    self.settings_btn("feedback-upload-session", "附带会话", th, cx, move |this, cx| {
                        if let Some(s) = this.selected.clone() {
                            let _ = this.cmd_tx.send(UiCmd::FeedbackUploadSession(fid, s));
                        }
                        cx.notify();
                    });
                fb_col = fb_col.child(btn_upload_session);
                fb_col = fb_col.child(self.settings_input_el(&self.feedback_file_in, th));
                let btn_upload_file =
                    self.settings_btn("feedback-upload-file", "上传附件", th, cx, move |this, cx| {
                        let path = this.feedback_file_in.read(cx).value().trim().to_string();
                        if path.is_empty() {
                            this.status = "附件路径不能为空".into();
                            cx.notify();
                            return;
                        }
                        let lower = path.to_lowercase();
                        let kind = if lower.ends_with(".zip") {
                            "diagnostics"
                        } else {
                            "media"
                        };
                        let meta = std::fs::metadata(&path);
                        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                        if meta.is_err() || size == 0 {
                            this.status = if this.locale() == Locale::Zh {
                                "无法添加空文件，请重新选择".into()
                            } else {
                                "Empty files can't be attached".into()
                            };
                            cx.notify();
                            return;
                        }
                        if kind == "media" {
                            let ext = lower.rsplit('.').next().unwrap_or("");
                            let is_image = matches!(
                                ext,
                                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" | "svg"
                            );
                            let is_video = matches!(ext, "mp4" | "mov" | "webm" | "mkv" | "avi");
                            if !is_image && !is_video {
                                this.status = if this.locale() == Locale::Zh {
                                    "请选择图片或视频".into()
                                } else {
                                    "Choose an image or a video".into()
                                };
                                cx.notify();
                                return;
                            }
                            if is_image && size > 10 * 1024 * 1024 {
                                this.status = if this.locale() == Locale::Zh {
                                    "图片不能超过 10 MB".into()
                                } else {
                                    "Images must be 10 MB or smaller".into()
                                };
                                cx.notify();
                                return;
                            }
                            if is_video && size > 100 * 1024 * 1024 {
                                this.status = if this.locale() == Locale::Zh {
                                    "视频不能超过 100 MB".into()
                                } else {
                                    "Videos must be 100 MB or smaller".into()
                                };
                                cx.notify();
                                return;
                            }
                        }
                        let _ = this.cmd_tx.send(UiCmd::FeedbackUploadFile(fid, kind.to_string(), path));
                        cx.notify();
                    });
                fb_col = fb_col.child(btn_upload_file);
                let btn_cancel_fb =
                    self.settings_btn("feedback-cancel-latest", "取消反馈", th, cx, move |this, cx| {
                        let _ = this.cmd_tx.send(UiCmd::FeedbackUpdate(fid, json!({ "kind": "cancel" })));
                        this.last_feedback_id = None;
                        cx.notify();
                    });
                fb_col = fb_col.child(btn_cancel_fb);
            }
            col = col.child(fb_col);
        }
        col.into_any_element()
    }
}
