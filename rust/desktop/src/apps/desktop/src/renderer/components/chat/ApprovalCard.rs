//! Desktop methods ported from renderer/components/chat/ApprovalCard.rs
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {
    pub fn approval_card_el(&mut self, th: Theme, base_text_style: &gpui_kit::TextStyle, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let approval_card: Option<AnyElement> = if let Some(info) = self.pending.clone() {
            if info.kind == "question" {
                Some(self.question_card_element(&info, window, cx))
            } else {
            let interaction_tx = self.cmd_tx.session(self.selected.as_deref().unwrap_or(""));
            let tx_session = interaction_tx.clone();
            let tx_approve = interaction_tx.clone();
            let tx_reject = interaction_tx.clone();
            let tx_feedback = interaction_tx.clone();
            let iid = info.iid.clone();
            let iid_s = iid.clone();
            let iid_a = iid.clone();
            let iid_r = iid.clone();
            let iid_f = iid.clone();
            let req = info.request.clone();
            let inner = req
                .get("input")
                .or_else(|| req.get("args"))
                .cloned()
                .unwrap_or(Value::Null);
            let pick = |fields: &[&str]| -> String {
                let first = pick_str(&req, fields);
                if !first.is_empty() {
                    first
                } else {
                    pick_str(&inner, fields)
                }
            };
            let mut cmd = pick(&["command", "cmd"]);
            let mut cwd = pick(&["cwd", "working_directory"]);
            let mut path = pick(&["path", "file_path"]);
            let mut url = pick(&["url"]);
            let mut query = pick(&["pattern", "query"]);
            let mut danger = pick(&["danger"]);
            let mut content = pick(&["content"]);
            let diff_text = pick(&["diff"]);
            // Real wire projection mirroring buildApprovalBlock
            // (packages/app-core/src/client/toolCalls.ts:323-449): the wire
            // request is {tool_name, action, tool_input_display} (kap-server
            // protocol/interaction.ts pendingApprovalInteractionSchema,
            // routes/interaction-wire.ts toWireInteraction).
            let td = req
                .get("tool_input_display")
                .cloned()
                .unwrap_or(Value::Null);
            let tool_name = pick_str(&req, &["tool_name", "toolName"]);
            let action_str = pick_str(&req, &["action"]);
            let dkind = td
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let browser_tool = tool_name == "mcp__desktop_browser__run";
            let browser_detail = td.get("detail").cloned().unwrap_or(Value::Null);
            let mut op_proj = String::new();
            let mut detail_proj = String::new();
            let mut method_proj = String::new();
            let mut scope_proj = String::new();
            let mut kind2_proj = String::new();
            let mut inv_name_proj = String::new();
            let mut inv_desc_proj = String::new();
            let mut plan_proj = String::new();
            let mut todo_items_proj: Vec<Value> = Vec::new();
            let mut options_proj: Vec<Value> = Vec::new();
            let mut generic_proj = String::new();
            let mut diff_rows_proj: Vec<(Option<i64>, Option<i64>, char, String)> = Vec::new();
            let mut kind_key: String = String::new();
            if browser_tool {
                kind_key = "browser".to_string();
            } else if !dkind.is_empty() {
                match dkind.as_str() {
                    "command" | "shell" => {
                        kind_key = "shell".to_string();
                        cmd = {
                            let c = pick_str(&td, &["command"]);
                            if c.is_empty() {
                                action_str.clone()
                            } else {
                                c
                            }
                        };
                        cwd = pick_str(&td, &["cwd"]);
                        danger = {
                            let d = pick_str(&td, &["danger"]);
                            if d.is_empty() {
                                detect_shell_danger(&cmd).unwrap_or_default().to_string()
                            } else {
                                d
                            }
                        };
                    }
                    "file_io" => {
                        path = pick_str(&td, &["path"]);
                        let operation = pick_str(&td, &["operation"]);
                        let write_content = pick_str(&td, &["content"]);
                        let before = pick_str(&td, &["before"]);
                        let after = pick_str(&td, &["after"]);
                        if operation == "write"
                            && td.get("content").map(|v| v.is_string()).unwrap_or(false)
                        {
                            kind_key = "file".to_string();
                            content = write_content;
                        } else if operation == "edit"
                            && td.get("before").map(|v| v.is_string()).unwrap_or(false)
                            && td.get("after").map(|v| v.is_string()).unwrap_or(false)
                        {
                            kind_key = "diff".to_string();
                            diff_rows_proj = approval_diff_rows(&before, &after, false);
                        } else {
                            kind_key = "fileop".to_string();
                            op_proj = if operation.is_empty() {
                                dkind.clone()
                            } else {
                                operation
                            };
                            detail_proj = pick_str(&td, &["detail"]);
                        }
                    }
                    "diff" => {
                        kind_key = "diff".to_string();
                        path = pick_str(&td, &["path"]);
                        if let Some(Value::Array(lines)) = td.get("diff") {
                            diff_rows_proj = lines
                                .iter()
                                .map(|l| {
                                    if let Some(s) = l.as_str() {
                                        if let Some(rest) = s.strip_prefix("+ ") {
                                            (None, None, '+', rest.to_string())
                                        } else if let Some(rest) = s.strip_prefix("- ") {
                                            (None, None, '-', rest.to_string())
                                        } else {
                                            (None, None, ' ', s.to_string())
                                        }
                                    } else {
                                        let sign = match l.get("type").and_then(Value::as_str).unwrap_or("") {
                                            "add" => '+',
                                            "del" => '-',
                                            _ => ' ',
                                        };
                                        (
                                            l.get("newNo").and_then(Value::as_i64),
                                            l.get("oldNo").and_then(Value::as_i64),
                                            sign,
                                            pick_str(l, &["text", "content", "line"]),
                                        )
                                    }
                                })
                                .collect();
                        } else {
                            let before_s = td
                                .get("old_text")
                                .and_then(Value::as_str)
                                .or_else(|| td.get("before").and_then(Value::as_str));
                            let after_s = td
                                .get("new_text")
                                .and_then(Value::as_str)
                                .or_else(|| td.get("after").and_then(Value::as_str));
                            if let (Some(b), Some(a)) = (before_s, after_s) {
                                diff_rows_proj = approval_diff_rows(b, a, true);
                            }
                        }
                    }
                    "file_content" | "file" => {
                        kind_key = "file".to_string();
                        path = pick_str(&td, &["path"]);
                        content = pick_str(&td, &["content"]);
                    }
                    "file_op" | "fileop" => {
                        kind_key = "fileop".to_string();
                        op_proj = {
                            let o = pick_str(&td, &["operation", "op"]);
                            if o.is_empty() {
                                dkind.clone()
                            } else {
                                o
                            }
                        };
                        path = pick_str(&td, &["path"]);
                        detail_proj = pick_str(&td, &["detail"]);
                    }
                    "url_fetch" | "url" => {
                        kind_key = "url".to_string();
                        url = {
                            let u = pick_str(&td, &["url"]);
                            if u.is_empty() {
                                action_str.clone()
                            } else {
                                u
                            }
                        };
                        method_proj = pick_str(&td, &["method"]);
                    }
                    "search" => {
                        kind_key = "search".to_string();
                        query = {
                            let q = pick_str(&td, &["query"]);
                            if q.is_empty() {
                                action_str.clone()
                            } else {
                                q
                            }
                        };
                        scope_proj = pick_str(&td, &["scope"]);
                    }
                    "invocation" | "agent_call" | "skill_call" => {
                        kind_key = "invocation".to_string();
                        kind2_proj = {
                            let k = pick_str(&td, &["kind"]);
                            if k.is_empty() {
                                dkind.clone()
                            } else {
                                k
                            }
                        };
                        inv_name_proj = {
                            let n = pick_str(&td, &["name"]);
                            if n.is_empty() {
                                tool_name.clone()
                            } else {
                                n
                            }
                        };
                        inv_desc_proj = pick_str(&td, &["description"]);
                    }
                    "todo" | "todo_list" => {
                        kind_key = "todo".to_string();
                        todo_items_proj = td
                            .get("items")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                    }
                    "plan_review" => {
                        kind_key = "plan_review".to_string();
                        plan_proj = pick_str(&td, &["plan"]);
                        path = pick_str(&td, &["path"]);
                        options_proj = td
                            .get("options")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                    }
                    _ => {
                        kind_key = "generic".to_string();
                        generic_proj = action_str.clone();
                    }
                }
            }
            if kind_key.is_empty() {
                kind_key = if [
                    "shell",
                    "diff",
                    "file",
                    "fileop",
                    "url",
                    "search",
                    "invocation",
                    "todo",
                    "plan_review",
                    "browser",
                ]
                .contains(&info.kind.as_str())
                {
                    info.kind.clone()
                } else if !cmd.is_empty() {
                    "shell".to_string()
                } else if !path.is_empty() && !diff_text.is_empty() {
                    "diff".to_string()
                } else if !path.is_empty() && !content.is_empty() {
                    "file".to_string()
                } else if !path.is_empty() {
                    "fileop".to_string()
                } else if !url.is_empty() {
                    "url".to_string()
                } else if !query.is_empty() {
                    "search".to_string()
                } else if !pick(&["name"]).is_empty() {
                    "invocation".to_string()
                } else if req.get("items").is_some() || inner.get("items").is_some() {
                    "todo".to_string()
                } else {
                    "generic".to_string()
                };
            }
            let op = if !op_proj.is_empty() {
                op_proj.clone()
            } else {
                pick(&["op", "operation"])
            };
            let op_verb = |value: &str| -> &'static str {
                match value {
                    "read" => "读取",
                    "grep" => "搜索",
                    "glob" => "查找",
                    "edit" => "编辑",
                    "write" => "写入",
                    "delete" => "删除",
                    _ => "",
                }
            };
            let appr_title: String = match kind_key.as_str() {
                "shell" => self.tr_text("运行命令?"),
                "diff" => self.tr_text("应用修改?"),
                "file" => self.tr_text("写入文件?"),
                "fileop" if !path.is_empty() && !op_verb(&op).is_empty() => {
                    let verb_zh = op_verb(&op);
                    let verb: &str = if self.locale() == Locale::En {
                        match op.as_str() {
                            "read" => "read",
                            "grep" => "search",
                            "glob" => "find",
                            "edit" => "edit",
                            "write" => "write",
                            "delete" => "delete",
                            _ => verb_zh,
                        }
                    } else {
                        verb_zh
                    };
                    tr_fmt(self.locale(), "允许 Kimi Code {} {}", &[verb.to_string(), (path_basename(&path)).to_string()])
                }
                "fileop" => self.tr_text("文件操作?"),
                "url" => self.tr_text("抓取 URL?"),
                "search" => self.tr_text("搜索?"),
                "invocation" => self.tr_text("调用?"),
                "todo" => self.tr_text("更新 todo?"),
                "plan_review" => self.tr_text("按这份 plan 开始实现?"),
                "browser" => self.tr_text("浏览器操作"),
                _ => self.tr_text("批准操作?"),
            };
            let badge = if info.agent_id.is_empty() || info.agent_id == "main" {
                String::new()
            } else {
                info.agent_id.clone()
            };
            let busy = self.approving;
            let field_row = |text: String| {
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(th.faint)
                    .child(text)
                    .into_any_element()
            };
            let chip = |text: String| {
                div()
                    .flex_none()
                    .rounded(px(4.))
                    .bg(th.surface)
                    .px(px(8.))
                    .py(px(2.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .font_family(code_font_name())
                    .text_color(th.muted)
                    .child(text)
                    .into_any_element()
            };
            let plan_options: Vec<(String, String)> = if kind_key == "plan_review" {
                let raw_options: Vec<Value> = if !options_proj.is_empty() {
                    options_proj.clone()
                } else {
                    req.get("options")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_else(|| {
                            inner
                                .get("options")
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default()
                        })
                };
                raw_options
                    .iter()
                    .filter_map(|o| {
                        let label = o.get("label").and_then(Value::as_str).unwrap_or("");
                        if label.is_empty() {
                            None
                        } else {
                            Some((
                                label.to_string(),
                                o.get("description")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                            ))
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let browser_pres = browser_approval_presentation(&browser_detail, self.locale());
            let appr_body: AnyElement = {
                let mut col = div().flex().flex_col().gap_2();
                match kind_key.as_str() {
                    "shell" => {
                        col = col.child(
                            div()
                                .id("approval-shell-cmd")
                                .w_full()
                                .max_h(px(160.))
                                .overflow_y_scroll()
                                .bg(th.bg)
                                .border(px(1.))
                                .border_color(th.line)
                                .rounded(px(8.))
                                .p(px(6.))
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .line_height(px(22.))
                                        .font_family(code_font_name())
                                        .text_color(th.muted)
                                        .child(format!("$ {cmd}")),
                                ),
                        );
                        if !cwd.is_empty() {
                            col = col.child(
                                div()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(th.faint)
                                    .child(tr_fmt_named(self.locale(), "工作目录：{cwd}", &[("cwd", (cwd).to_string())])),
                            );
                        }
                        if !danger.is_empty() {
                            col = col.child(
                                div()
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(8.))
                                    .bg(th.danger_soft)
                                    .text_size(px(13.))
                                    .line_height(px(19.))
                                    .text_color(th.danger)
                                    .child(tr_fmt_named(self.locale(), "危险: {danger}", &[("danger", (danger).to_string())])),
                            );
                        }
                    }
                    "file" | "diff" => {
                        if !path.is_empty() {
                            col = col.child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .font_family(code_font_name())
                                    .text_color(th.muted)
                                    .child(path.clone()),
                            );
                        }
                        if kind_key == "diff" && !diff_rows_proj.is_empty() {
                            let mut code_col = div().flex().flex_col();
                            for (_new_no, _old_no, sign, text) in &diff_rows_proj {
                                let (row_bg, sign_color) = match *sign {
                                    '+' => (th.accent_soft, th.accent),
                                    '-' => (th.danger_soft, th.danger),
                                    _ => (th.surface, th.muted),
                                };
                                code_col = code_col.child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap_2()
                                        .px(px(4.))
                                        .bg(row_bg)
                                        .child(
                                            div()
                                                .w(px(14.))
                                                .flex_none()
                                                .text_center()
                                                .text_size(px(12.))
                                                .font_family(code_font_name())
                                                .text_color(sign_color)
                                                .child(sign.to_string()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .whitespace_nowrap()
                                                .text_size(px(12.))
                                                .line_height(px(18.))
                                                .font_family(code_font_name())
                                                .text_color(th.text)
                                                .child(text.clone()),
                                        ),
                                );
                            }
                            let mut container = div()
                                .id("approval-code-diff")
                                .w_full()
                                .overflow_y_scroll()
                                .bg(th.surface)
                                .rounded(px(8.))
                                .px(px(12.))
                                .py(px(10.))
                                .child(code_col);
                            if !self.approval_expanded {
                                container = container.max_h(px(160.));
                            }
                            col = col.child(container);
                        } else if kind_key == "file" || !diff_text.is_empty() {
                            let code = if kind_key == "diff" {
                                diff_text.clone()
                            } else {
                                content.clone()
                            };
                            let mut container = div()
                                .id("approval-code-file")
                                .w_full()
                                .overflow_y_scroll()
                                .bg(th.surface)
                                .rounded(px(8.))
                                .px(px(12.))
                                .py(px(10.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .line_height(px(20.))
                                        .font_family(code_font_name())
                                        .text_color(th.text)
                                        .child(code),
                                );
                            if !self.approval_expanded {
                                container = container.max_h(px(160.));
                            }
                            col = col.child(container);
                        }
                    }
                    "fileop" => {
                        let tool = pick(&["tool", "tool_name"]);
                        if !tool.is_empty() {
                            col = col.child(field_row(tr_fmt_named(self.locale(), "工具：{tool}", &[("tool", (tool).to_string())])));
                        }
                        if !op.is_empty() && (path.is_empty() || op_verb(&op).is_empty()) {
                            col = col.child(field_row(tr_fmt_named(self.locale(), "操作：{op}", &[("op", (op).to_string())])));
                        }
                        col = col.child(field_row(tr_fmt_named(self.locale(), "路径：{path}", &[("path", (path).to_string())])));
                        let detail = if !detail_proj.is_empty() {
                            detail_proj.clone()
                        } else {
                            pick(&["detail"])
                        };
                        if !detail.is_empty() {
                            col = col.child(field_row(detail));
                        }
                    }
                    "url" => {
                        let method = if !method_proj.is_empty() {
                            method_proj.clone()
                        } else {
                            pick(&["method"])
                        };
                        let mut row = div().flex().flex_row().items_center().gap_2();
                        if !method.is_empty() {
                            row = row.child(chip(method));
                        }
                        row = row.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.))
                                .line_height(px(19.))
                                .font_family(code_font_name())
                                .text_color(th.text)
                                .child(url.clone()),
                        );
                        col = col.child(row);
                    }
                    "search" => {
                        let scope = if !scope_proj.is_empty() {
                            scope_proj.clone()
                        } else {
                            pick(&["scope"])
                        };
                        let mut row = div().flex().flex_row().items_center().gap_2();
                        row = row.child(chip(self.tr_text("查询")));
                        row = row.child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(19.))
                                .font_family(code_font_name())
                                .text_color(th.text)
                                .child(query.clone()),
                        );
                        if !scope.is_empty() {
                            row = row.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .child(tr_fmt_named(self.locale(), "范围：{scope}", &[("scope", (scope).to_string())])),
                            );
                        }
                        col = col.child(row);
                    }
                    "invocation" => {
                        let kind2 = if !kind2_proj.is_empty() {
                            kind2_proj.clone()
                        } else {
                            pick(&["kind2", "category"])
                        };
                        let name = if !inv_name_proj.is_empty() {
                            inv_name_proj.clone()
                        } else {
                            pick(&["name"])
                        };
                        let desc = if !inv_desc_proj.is_empty() {
                            inv_desc_proj.clone()
                        } else {
                            pick(&["description"])
                        };
                        let mut row = div().flex().flex_row().items_center().gap_2();
                        if !kind2.is_empty() {
                            row = row.child(chip(kind2));
                        }
                        row = row.child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(19.))
                                .font_family(code_font_name())
                                .text_color(th.text)
                                .child(name),
                        );
                        if !desc.is_empty() {
                            row = row.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .child(desc),
                            );
                        }
                        col = col.child(row);
                    }
                    "todo" => {
                        let items = if !todo_items_proj.is_empty() {
                            todo_items_proj.clone()
                        } else {
                            req.get("items")
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_else(|| {
                                    inner
                                        .get("items")
                                        .and_then(Value::as_array)
                                        .cloned()
                                        .unwrap_or_default()
                                })
                        };
                        for item in &items {
                            let done = matches!(
                                item.get("status").and_then(Value::as_str).unwrap_or(""),
                                "done" | "completed"
                            );
                            let title = item
                                .get("title")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            col = col.child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(14.))
                                            .flex_none()
                                            .text_center()
                                            .text_size(px(13.))
                                            .text_color(if done { th.accent } else { th.muted })
                                            .child(if done { "✓" } else { "○" }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .line_height(px(20.))
                                            .text_color(if done { th.muted } else { th.text })
                                            .child(title),
                                    ),
                            );
                        }
                    }
                    "plan_review" => {
                        let plan_text = if !plan_proj.is_empty() {
                            plan_proj.clone()
                        } else {
                            pick(&["plan"])
                        };
                        if !path.is_empty() {
                            let plan_path = path.clone();
                            col = col.child(
                                div()
                                    .id("approval-plan-path")
                                    .w_full()
                                    .truncate()
                                    .text_size(px(12.))
                                    .font_family(code_font_name())
                                    .text_color(th.accent)
                                    .cursor_pointer()
                                    .child(plan_path.clone())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev, _w, cx| {
                                            this.open_panel_file(std::path::PathBuf::from(
                                                plan_path.clone(),
                                            ), cx);
                                            this.panel_open = true;
                                            this.panel_page = PanelPage::File;
                                            cx.notify();
                                        }),
                                    ),
                            );
                        }
                        let mut plan_col = div()
                            .id("approval-plan-body")
                            .flex()
                            .flex_col()
                            .gap_2();
                        for block in markdown_blocks(&plan_text, th, &base_text_style) {
                            plan_col = plan_col.child(block);
                        }
                        if !self.approval_expanded {
                            plan_col = plan_col
                                .max_h(px(
                                    (f32::from(window.viewport_size().height) * 0.5).max(120.),
                                ))
                                .overflow_y_scroll();
                        }
                        col = col.child(plan_col);
                        if !plan_options.is_empty() {
                            let mut opts_col = div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .mt(px(12.))
                                .pt(px(12.))
                                .border_t(px(1.))
                                .border_color(th.line);
                            for (oi, (opt_label, opt_desc)) in plan_options.iter().enumerate() {
                                let opt_label_c = opt_label.clone();
                                let iid_opt = iid.clone();
                                let tx_opt = tx_approve.clone();
                                let is_pending_opt =
                                    self.approval_pending == format!("option:{opt_label}");
                                let mut text_col = div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .line_height(px(20.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(th.text)
                                            .child(opt_label.clone()),
                                    );
                                if !opt_desc.is_empty() {
                                    text_col = text_col.child(
                                        div()
                                            .text_size(px(12.))
                                            .line_height(px(18.))
                                            .text_color(th.muted)
                                            .child(opt_desc.clone()),
                                    );
                                }
                                let mut orow = div()
                                    .id(("approval-plan-option", oi))
                                    .w_full()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_3()
                                    .px(px(8.))
                                    .py(px(8.))
                                    .rounded(px(8.))
                                    .cursor_pointer()
                                    .when(busy, |d| d.opacity(0.6))
                                    .hover(|d| d.bg(th.hover))
                                    .child(
                                        div()
                                            .w(px(20.))
                                            .h(px(20.))
                                            .flex_none()
                                            .rounded(px(5.))
                                            .bg(th.bg)
                                            .border(px(1.))
                                            .border_color(th.line)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(th.muted)
                                            .child(format!("{}", oi + 1)),
                                    )
                                    .child(text_col);
                                if is_pending_opt {
                                    orow = orow.child(
                                        div()
                                            .flex_none()
                                            .text_size(px(14.))
                                            .text_color(th.muted)
                                            .child("◌"),
                                    );
                                }
                                orow = orow.on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        if this.approving {
                                            return;
                                        }
                                        this.approving = true;
                                        this.approval_pending =
                                            format!("option:{opt_label_c}");
                                        let _ = tx_opt.send(UiCmd::ApproveExt(
                                            iid_opt.clone(),
                                            true,
                                            None,
                                            Some(opt_label_c.clone()),
                                        ));
                                        if cfg!(debug_assertions)
                                            && iid_opt.starts_with("fixture-")
                                        {
                                            this.pending = None;
                                            this.approving = false;
                                            this.approval_pending = String::new();
                                            this.approval_feedback_open = false;
                                        }
                                        cx.notify();
                                    }),
                                );
                                opts_col = opts_col.child(orow);
                            }
                            col = col.child(opts_col);
                        }
                    }
                    "browser" => {
                        col = col.child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(13.))
                                        .text_color(th.muted)
                                        .child("🌐"),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(13.))
                                        .line_height(px(19.))
                                        .text_color(th.text)
                                        .child(browser_pres.0.clone()),
                                ),
                        );
                        if !browser_pres.1.is_empty() {
                            col = col.child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(18.))
                                    .text_color(th.muted)
                                    .child(browser_pres.1.clone()),
                            );
                        }
                        col = col.child(
                            div()
                                .id("approval-browser-details-btn")
                                .self_start()
                                .flex()
                                .items_center()
                                .px(px(4.))
                                .py(px(2.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .hover(|d| d.bg(th.hover))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(th.muted)
                                        .child(self.tr_text("操作参数")),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _w, cx| {
                                        this.approval_browser_details = !this.approval_browser_details;
                                        cx.notify();
                                    }),
                                ),
                        );
                        if self.approval_browser_details {
                            let json_text = if browser_detail.is_object() {
                                serde_json::to_string_pretty(&browser_detail)
                                    .unwrap_or_else(|_| "{}".to_string())
                            } else {
                                "{}".to_string()
                            };
                            col = col.child(
                                div()
                                    .id("approval-browser-json")
                                    .w_full()
                                    .max_h(px(240.))
                                    .overflow_y_scroll()
                                    .bg(th.surface)
                                    .border(px(1.))
                                    .border_color(th.line)
                                    .rounded(px(8.))
                                    .p(px(8.))
                                    .child(
                                        div()
                                            .whitespace_normal()
                                            .text_size(px(12.))
                                            .line_height(px(18.))
                                            .font_family(code_font_name())
                                            .text_color(th.text)
                                            .child(json_text),
                                    ),
                            );
                        }
                    }
                    _ => {
                        col = col.child(
                            div()
                                .text_size(px(14.))
                                .line_height(px(21.))
                                .text_color(th.muted)
                                .child(generic_proj.clone()),
                        );
                    }
                }
                div().px(px(16.)).pt(px(8.)).child(col).into_any_element()
            };
            let pending_now = self.approval_pending.clone();
            let secondary = |id: &'static str, label: String, busy: bool, pending_key: &str| {
                let mut row = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.text);
                if !pending_key.is_empty() && pending_now == pending_key {
                    row = row.child(div().text_size(px(14.)).child("◌"));
                }
                row = row.child(div().child(label));
                div()
                    .id(id)
                    .h(px(36.))
                    .px(px(16.))
                    .rounded(px(8.))
                    .bg(th.bg)
                    .border(px(1.))
                    .border_color(th.line_strong)
                    .shadow_sm()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(busy, |d| d.opacity(0.55))
                    .child(row)
            };
            let appr_footer: AnyElement = if kind_key == "plan_review" {
                let iid_p = iid.clone();
                let iid_pa = iid.clone();
                let revise_label = if self.locale() == Locale::En {
                    "Revise".to_string()
                } else {
                    "修改".to_string()
                };
                let mut plan_footer = div()
                    .mt(px(10.))
                    .px(px(16.))
                    .pb(px(16.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .justify_end();
                plan_footer = plan_footer.child(
                    secondary("plan-revise-btn", revise_label, busy, "").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, window, cx| {
                            if this.approving {
                                return;
                            }
                            this.approval_feedback_open = true;
                            let input = this.feedback_input.clone();
                            input.update(cx, |state, cx| {
                                state.set_value("", window, cx);
                                state.focus(window, cx);
                            });
                            cx.notify();
                        }),
                    ),
                );
                plan_footer = plan_footer.child(
                    secondary(
                        "plan-reject-exit-btn",
                        self.tr_text("拒绝并退出"),
                        busy,
                        "rejectAndExit",
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if this.approving {
                                return;
                            }
                            this.approving = true;
                            this.approval_pending = "rejectAndExit".to_string();
                            let _ = tx_reject.send(UiCmd::ApproveExt(
                                iid_p.clone(),
                                false,
                                None,
                                Some("Reject and Exit".to_string()),
                            ));
                            if cfg!(debug_assertions) && iid_p.starts_with("fixture-") {
                                this.pending = None;
                                this.approving = false;
                                this.approval_pending = String::new();
                                this.approval_feedback_open = false;
                            }
                            cx.notify();
                        }),
                    ),
                );
                if plan_options.is_empty() {
                    let show_plan_spin = self.approval_pending == "approvePlan";
                    plan_footer = plan_footer.child(
                        div()
                            .id("approve-plan-btn")
                            .h(px(36.))
                            .px(px(16.))
                            .rounded(px(8.))
                            .bg(th.send_bg)
                            .shadow_sm()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .cursor_pointer()
                            .when(busy, |d| d.opacity(0.55))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_1()
                                    .when(show_plan_spin, |row| {
                                        row.child(
                                            div()
                                                .text_size(px(14.))
                                                .text_color(th.send_icon)
                                                .child("◌"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(th.send_icon)
                                            .child(self.tr_text("批准 plan")),
                                    ),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    if this.approving {
                                        return;
                                    }
                                    this.approving = true;
                                    this.approval_pending = "approvePlan".to_string();
                                    let _ = tx_approve.send(UiCmd::Approve(iid_pa.clone(), true));
                                    if cfg!(debug_assertions) && iid_pa.starts_with("fixture-") {
                                        this.pending = None;
                                        this.approving = false;
                                        this.approval_pending = String::new();
                                        this.approval_feedback_open = false;
                                    }
                                    cx.notify();
                                }),
                            ),
                    );
                }
                plan_footer.into_any_element()
            } else {
                div()
                .mt(px(10.))
                .px(px(16.))
                .pb(px(16.))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    secondary("approve-session-btn", self.tr_text("本会话内批准"), busy, "approveSession").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if this.approving {
                                return;
                            }
                            this.approving = true;
                            this.approval_pending = "approveSession".to_string();
                            let _ = tx_session.send(UiCmd::ApproveSession(iid_s.clone()));
                            if cfg!(debug_assertions) && iid_s.starts_with("fixture-") {
                                this.pending = None;
                                this.approving = false;
                                this.approval_pending = String::new();
                                this.approval_feedback_open = false;
                            }
                            cx.notify();
                        }),
                    ),
                )
                .child(div().flex_1())
                .child(
                    secondary("feedback-btn", self.tr_text("反馈"), busy, "").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, window, cx| {
                            if this.approving {
                                return;
                            }
                            this.approval_feedback_open = true;
                            let input = this.feedback_input.clone();
                            input.update(cx, |state, cx| {
                                state.set_value("", window, cx);
                                state.focus(window, cx);
                            });
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    secondary("reject-btn", self.tr_text("拒绝"), busy, "reject").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if this.approving {
                                return;
                            }
                            this.approving = true;
                            this.approval_pending = "reject".to_string();
                            let _ = tx_reject.send(UiCmd::Approve(iid_r.clone(), false));
                            if cfg!(debug_assertions) && iid_r.starts_with("fixture-") {
                                this.pending = None;
                                this.approving = false;
                                this.approval_pending = String::new();
                                this.approval_feedback_open = false;
                            }
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    div()
                        .id("approve-btn")
                        .h(px(36.))
                        .px(px(16.))
                        .rounded(px(8.))
                        .bg(th.send_bg)
                        .shadow_sm()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .cursor_pointer()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .when(pending_now == "approve", |row| {
                                    row.child(
                                        div()
                                            .text_size(px(14.))
                                            .text_color(th.send_icon)
                                            .child("◌"),
                                    )
                                })
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(th.send_icon)
                                        .child(self.tr_text("批准")),
                                ),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                if this.approving {
                                    return;
                                }
                                this.approving = true;
                                this.approval_pending = "approve".to_string();
                                let _ = tx_approve.send(UiCmd::Approve(iid_a.clone(), true));
                                if cfg!(debug_assertions) && iid_a.starts_with("fixture-") {
                                    this.pending = None;
                                    this.approving = false;
                                    this.approval_pending = String::new();
                                    this.approval_feedback_open = false;
                                }
                                cx.notify();
                            }),
                        ),
                )
                .into_any_element()
            };
            let is_plan_feedback = kind_key == "plan_review";
            let appr_feedback: AnyElement = div()
                .px(px(16.))
                .pt(px(12.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .rounded(px(8.))
                        .border(px(1.))
                        .border_color(th.line_strong)
                        .px(px(8.))
                        .py(px(6.))
                        .child(
                            Textarea::new(&self.feedback_input)
                                .appearance(false)
                                .bordered(false)
                                .w_full(),
                        ),
                )
                .child(
                    div()
                        .mt(px(8.))
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .child(
                            secondary("feedback-cancel-btn", self.tr_text("取消"), busy, "").on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, window, cx| {
                                    if this.approving {
                                        return;
                                    }
                                    this.approval_feedback_open = false;
                                    let input = this.feedback_input.clone();
                                    input.update(cx, |state, cx| {
                                        state.set_value("", window, cx);
                                    });
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            div()
                                .id("feedback-submit-btn")
                                .h(px(36.))
                                .px(px(16.))
                                .rounded(px(8.))
                                .bg(th.send_bg)
                                .shadow_sm()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .when(busy, |d| d.opacity(0.55))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1()
                                        .when(pending_now == "feedback", |row| {
                                            row.child(
                                                div()
                                                    .text_size(px(14.))
                                                    .text_color(th.send_icon)
                                                    .child("◌"),
                                            )
                                        })
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(th.send_icon)
                                                .child(self.tr_text("提交并拒绝")),
                                        ),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        if this.approving {
                                            return;
                                        }
                                        let fb = this
                                            .feedback_input
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .to_string();
                                        this.approving = true;
                                        this.approval_pending = "feedback".to_string();
                                        this.approval_feedback_open = false;
                                        if is_plan_feedback {
                                            let _ = tx_feedback.send(UiCmd::ApproveExt(
                                                iid_f.clone(),
                                                false,
                                                Some(fb),
                                                Some("Revise".to_string()),
                                            ));
                                        } else {
                                            let _ = tx_feedback
                                                .send(UiCmd::ApproveFeedback(iid_f.clone(), fb));
                                        }
                                        if cfg!(debug_assertions) && iid_f.starts_with("fixture-") {
                                            this.pending = None;
                                            this.approving = false;
                                            this.approval_pending = String::new();
                                        }
                                        cx.notify();
                                    }),
                                ),
                        ),
                )
                .into_any_element();
            let peek_text: String = match kind_key.as_str() {
                "diff" | "file" | "fileop" => path.clone(),
                "shell" => cmd.clone(),
                "url" => url.clone(),
                "search" => query.clone(),
                "invocation" => {
                    if !inv_name_proj.is_empty() {
                        inv_name_proj.clone()
                    } else {
                        pick(&["name"])
                    }
                }
                "browser" => browser_pres.0.clone(),
                "generic" => {
                    if !generic_proj.is_empty() {
                        generic_proj.clone()
                    } else {
                        info.summary.clone()
                    }
                }
                _ => String::new(),
            };
            Some(
                div()
                    .w_full()
                    .my(px(8.))
                    .child(
                        div()
                            .w_full()
                            .max_h(px((f32::from(window.viewport_size().height) - 72.).max(120.)))
                            .rounded(px(16.))
                            .bg(th.bg)
                            .border(px(1.))
                            .border_color(th.line)
                            .shadow(vec![BoxShadow {
                                color: hsla(0.0, 0.0, 0.0, 0.07),
                                offset: point(px(0.0), px(5.0)),
                                blur_radius: px(16.0),
                                spread_radius: px(-4.0),
                                inset: false,
                            }])
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.))
                                    .px(px(16.))
                                    .pt(px(16.))
                                    .when(self.approval_minimized, |d| d.pb(px(12.)))
                                    .when(self.approval_minimized, |d| d.cursor_pointer())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            if this.approval_minimized {
                                                this.approval_minimized = false;
                                                cx.notify();
                                            }
                                        }),
                                    )
                                    .child(
                                        div()
                                            .w(px(14.))
                                            .h(px(14.))
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                div()
                                                    .w(px(6.))
                                                    .h(px(6.))
                                                    .flex_none()
                                                    .rounded_full()
                                                    .bg(th.attention),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(16.))
                                            .line_height(px(22.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(th.text)
                                            .child(appr_title.clone()),
                                    )
                                    .when(
                                        self.approval_minimized && !peek_text.is_empty(),
                                        |row| {
                                            row.child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_size(px(13.))
                                                    .font_family(code_font_name())
                                                    .text_color(th.muted)
                                                    .child(peek_text.clone()),
                                            )
                                        },
                                    )
                                    .when(!badge.is_empty() && !self.approval_minimized, |row| {
                                        row.child(
                                            div()
                                                .h(px(20.))
                                                .px(px(6.))
                                                .flex_none()
                                                .rounded_full()
                                                .bg(th.subtle)
                                                .border(px(1.))
                                                .border_color(th.line)
                                                .flex()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .text_size(px(12.))
                                                        .text_color(th.muted)
                                                        .child(tr_fmt_named(self.locale(), "子 agent · {badge}", &[("badge", (badge).to_string())])),
                                                ),
                                        )
                                    })
                                    .when(
                                        matches!(kind_key.as_str(), "plan_review" | "diff" | "file")
                                            && !self.approval_minimized,
                                        |row| {
                                            row.child(
                                                div()
                                                    .id("approval-expand-btn")
                                                    .w(px(26.))
                                                    .h(px(26.))
                                                    .flex_none()
                                                    .rounded_full()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(14.))
                                                    .text_color(th.muted)
                                                    .hover(|d| d.bg(th.hover).text_color(th.text))
                                                    .cursor_pointer()
                                                    .child(if self.approval_expanded { "⤡" } else { "⤢" })
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(|this, _ev, _w, cx| {
                                                            cx.stop_propagation();
                                                            this.approval_expanded = !this.approval_expanded;
                                                            cx.notify();
                                                        }),
                                                    ),
                                            )
                                        },
                                    )
                                    .child(
                                        div()
                                            .id("approval-min-btn")
                                            .w(px(26.))
                                            .h(px(26.))
                                            .flex_none()
                                            .rounded_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(14.))
                                            .text_color(th.muted)
                                            .hover(|d| d.bg(th.hover).text_color(th.text))
                                            .cursor_pointer()
                                            .child(if self.approval_minimized { "⌃" } else { "−" })
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _ev, _w, cx| {
                                                    cx.stop_propagation();
                                                    this.approval_minimized =
                                                        !this.approval_minimized;
                                                    cx.notify();
                                                }),
                                            ),
                                    ),
                            )
                            .when(!self.approval_minimized, |card| card.child(appr_body))
                            .when(
                                !self.approval_minimized && self.approval_feedback_open,
                                |card| card.child(appr_feedback),
                            )
                            .when(
                                !self.approval_minimized && !self.approval_feedback_open,
                                |card| card.child(appr_footer),
                            ),
                    )
                    .into_any_element(),
            )
            }
        } else {
            None
        };

        approval_card
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApprovalDecisionPayload {
    pub decision: String,
    pub scope: Option<String>,
    pub feedback: Option<String>,
    pub selected_label: Option<String>,
}

pub trait ApprovalCardHost {
    fn busy(&self) -> bool;
    fn request_id(&self) -> Option<String>;
    fn is_plan_review(&self) -> bool;
    fn plan_option_labels(&self) -> Vec<String>;
    fn emit_decide(&mut self, payload: &ApprovalDecisionPayload);
    fn track_decision(&mut self, action: &str, via: &str, request_id: Option<&str>);
    fn focus_feedback(&mut self);
}

#[derive(Default)]
pub struct DesktopApprovalCardHost {
    pub busy: bool,
    pub request_id: Option<String>,
    pub is_plan_review: bool,
    pub plan_option_labels: Vec<String>,
    pub decisions: Vec<ApprovalDecisionPayload>,
    pub feedback_focused: bool,
}

impl ApprovalCardHost for DesktopApprovalCardHost {
    fn busy(&self) -> bool { self.busy }
    fn request_id(&self) -> Option<String> { self.request_id.clone() }
    fn is_plan_review(&self) -> bool { self.is_plan_review }
    fn plan_option_labels(&self) -> Vec<String> { self.plan_option_labels.clone() }
    fn emit_decide(&mut self, payload: &ApprovalDecisionPayload) {
        self.decisions.push(payload.clone());
    }
    fn track_decision(&mut self, action: &str, via: &str, request_id: Option<&str>) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(
            "approval_decision",
            serde_json::json!({ "action": action, "via": via, "request_id": request_id }),
        );
    }
    fn focus_feedback(&mut self) { self.feedback_focused = true; }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalCardController {
    pub minimized: bool,
    pub pane_mounted: bool,
    pub expanded: bool,
    pub plan_scrolled: bool,
    pub card_scrolled: bool,
    pub feedback_open: bool,
    pub feedback_text: String,
    pub feedback_height: f64,
    pub feedback_overflow_auto: bool,
    pub pending_action: Option<String>,
    pub feedback_focus_timer_active: bool,
}

impl ApprovalCardController {
    pub fn is_todo_done(status: &str) -> bool {
        matches!(status, "done" | "completed")
    }

    pub fn todo_glyph_status(status: &str) -> &'static str {
        if Self::is_todo_done(status) {
            "done"
        } else if status == "in_progress" {
            "run"
        } else {
            "pending"
        }
    }

    pub fn settle_pane(&mut self, open: bool) {
        self.pane_mounted = open;
    }

    pub fn run_pane(&mut self, open: bool) {
        self.settle_pane(open);
    }

    pub fn update_scroll_seams(&mut self, plan_scroll_top: f64, card_scroll_top: f64) {
        self.plan_scrolled = plan_scroll_top > 0.0;
        self.card_scrolled = card_scroll_top > 0.0;
    }

    pub fn on_plan_scroll(&mut self, plan_scroll_top: f64, card_scroll_top: f64) {
        self.update_scroll_seams(plan_scroll_top, card_scroll_top);
    }

    pub fn expand_from_bar(&mut self) {
        if self.minimized {
            self.minimized = false;
            self.pane_mounted = true;
        }
    }

    pub fn safe_kind(kind: &str) -> &str {
        match kind {
            "shell" | "diff" | "file" | "fileop" | "url" | "search" | "invocation" | "goal"
            | "todo" | "plan_review" | "browser" | "generic" => kind,
            _ => "generic",
        }
    }

    pub fn shell_title(action: &str, target: Option<&str>, privileged: bool, command_count: usize) -> String {
        let base = match target.filter(|t| !t.is_empty()) {
            Some(t) => format!("{action}: {t}"),
            None => action.to_string(),
        };
        let priv_label = if privileged && action != "privilege_escalate" {
            format!("sudo {base}")
        } else {
            base
        };
        if command_count > 1 {
            format!("{priv_label} ({command_count})")
        } else {
            priv_label
        }
    }

    pub fn shell_reason_text(kind: &str, detail: Option<&str>) -> Option<String> {
        match (kind, detail.filter(|d| !d.is_empty())) {
            ("dangerous_command", Some(d)) => Some(format!("dangerous: {d}")),
            ("dangerous_command", None) => Some("dangerous".to_string()),
            ("unanalyzable_command", _) => Some("unanalyzable".to_string()),
            ("sensitive_file", Some(d)) => Some(format!("sensitive: {d}")),
            ("git_control_path", Some(d)) => Some(format!("git control: {d}")),
            ("guardian", Some(d)) => Some(format!("guardian: {d}")),
            ("user_rule", _) => Some("user rule".to_string()),
            _ => None,
        }
    }

    pub fn title(kind: &str, shell_action: Option<&str>, target: Option<&str>) -> String {
        if kind == "shell" {
            if let Some(action) = shell_action {
                return Self::shell_title(action, target, false, 1);
            }
        }
        format!("approval.title.{}", Self::safe_kind(kind))
    }

    pub fn fit_feedback(&mut self, scroll_height: f64, viewport_height: f64) {
        let max_h = viewport_height * 0.4;
        self.feedback_height = scroll_height.min(max_h);
        self.feedback_overflow_auto = scroll_height > max_h;
    }

    pub fn clear_feedback_focus_timer(&mut self) {
        self.feedback_focus_timer_active = false;
    }

    pub fn open_feedback(&mut self, host: &mut dyn ApprovalCardHost) {
        if host.busy() {
            return;
        }
        self.feedback_open = true;
        self.clear_feedback_focus_timer();
        host.focus_feedback();
    }

    pub fn act(
        &mut self,
        host: &mut dyn ApprovalCardHost,
        action: &str,
        payload: ApprovalDecisionPayload,
        via: &str,
    ) {
        if host.busy() {
            return;
        }
        self.pending_action = Some(action.to_string());
        let rid = host.request_id();
        host.track_decision(action, via, rid.as_deref());
        host.emit_decide(&payload);
    }

    pub fn submit_feedback(&mut self, host: &mut dyn ApprovalCardHost) {
        if host.busy() {
            return;
        }
        let fb = self.feedback_text.trim();
        let feedback = (!fb.is_empty()).then(|| fb.to_string());
        let payload = if host.is_plan_review() {
            ApprovalDecisionPayload {
                decision: "rejected".to_string(),
                scope: None,
                feedback,
                selected_label: Some("Revise".to_string()),
            }
        } else {
            ApprovalDecisionPayload {
                decision: "rejected".to_string(),
                scope: None,
                feedback,
                selected_label: None,
            }
        };
        self.act(host, "feedback", payload, "button");
    }

    pub fn cancel_feedback(&mut self, host: &dyn ApprovalCardHost) {
        if host.busy() {
            return;
        }
        self.clear_feedback_focus_timer();
        self.feedback_open = false;
        self.feedback_text.clear();
    }

    pub fn on_feedback_keydown(&mut self, host: &mut dyn ApprovalCardHost, key: &str, shift: bool) -> bool {
        if key == "Enter" && !shift {
            self.submit_feedback(host);
            true
        } else if key == "Escape" {
            self.cancel_feedback(host);
            true
        } else {
            false
        }
    }

    pub fn approve(&mut self, host: &mut dyn ApprovalCardHost, via: &str) {
        self.act(
            host,
            "approve",
            ApprovalDecisionPayload {
                decision: "approved".to_string(),
                ..ApprovalDecisionPayload::default()
            },
            via,
        );
    }

    pub fn approve_session(&mut self, host: &mut dyn ApprovalCardHost, via: &str) {
        self.act(
            host,
            "approveSession",
            ApprovalDecisionPayload {
                decision: "approved".to_string(),
                scope: Some("session".to_string()),
                ..ApprovalDecisionPayload::default()
            },
            via,
        );
    }

    pub fn reject(&mut self, host: &mut dyn ApprovalCardHost, via: &str) {
        self.act(
            host,
            "reject",
            ApprovalDecisionPayload {
                decision: "rejected".to_string(),
                ..ApprovalDecisionPayload::default()
            },
            via,
        );
    }

    pub fn approve_plan(&mut self, host: &mut dyn ApprovalCardHost, via: &str) {
        self.act(
            host,
            "approvePlan",
            ApprovalDecisionPayload {
                decision: "approved".to_string(),
                ..ApprovalDecisionPayload::default()
            },
            via,
        );
    }

    pub fn approve_option(&mut self, host: &mut dyn ApprovalCardHost, label: &str, via: &str) {
        self.act(
            host,
            &format!("option:{label}"),
            ApprovalDecisionPayload {
                decision: "approved".to_string(),
                selected_label: Some(label.to_string()),
                ..ApprovalDecisionPayload::default()
            },
            via,
        );
    }

    pub fn revise_plan(&mut self, host: &mut dyn ApprovalCardHost) {
        if host.busy() {
            return;
        }
        self.open_feedback(host);
    }

    pub fn reject_and_exit_plan(&mut self, host: &mut dyn ApprovalCardHost, via: &str) {
        self.act(
            host,
            "rejectAndExit",
            ApprovalDecisionPayload {
                decision: "rejected".to_string(),
                selected_label: Some("Reject and Exit".to_string()),
                ..ApprovalDecisionPayload::default()
            },
            via,
        );
    }

    pub fn handle_keydown(
        &mut self,
        host: &mut dyn ApprovalCardHost,
        key: &str,
        mod_enter: bool,
        plain: bool,
        is_interactive_focus: bool,
    ) -> bool {
        if self.feedback_open {
            if key == "Escape" && plain {
                self.cancel_feedback(host);
                return true;
            }
            return false;
        }
        if host.busy() || self.minimized {
            return false;
        }
        let enter = key == "Enter" && plain && !is_interactive_focus;
        let escape = key == "Escape" && plain;
        if host.is_plan_review() {
            if escape {
                self.reject_and_exit_plan(host, "shortcut-key");
                return true;
            }
            let opts = host.plan_option_labels();
            if opts.is_empty() {
                if enter { self.approve_plan(host, "shortcut-key"); return true; }
                if plain && key == "1" { self.approve_plan(host, "number-key"); return true; }
                if plain && key == "2" { self.revise_plan(host); return true; }
                if plain && key == "3" { self.reject_and_exit_plan(host, "number-key"); return true; }
                return false;
            }
            if plain && key.len() == 1 {
                if let Ok(idx) = key.parse::<usize>() {
                    if let Some(label) = idx.checked_sub(1).and_then(|i| opts.get(i)) {
                        self.approve_option(host, label, "number-key");
                        return true;
                    }
                }
            }
            return false;
        }
        if mod_enter { self.approve_session(host, "shortcut-key"); return true; }
        if enter { self.approve(host, "shortcut-key"); return true; }
        if escape { self.reject(host, "shortcut-key"); return true; }
        if plain && key == "1" { self.approve(host, "number-key"); return true; }
        if plain && key == "2" { self.approve_session(host, "number-key"); return true; }
        if plain && key == "3" { self.reject(host, "number-key"); return true; }
        if plain && key == "4" { self.open_feedback(host); return true; }
        false
    }
}
