//! Desktop methods ported from settings/SuperAgentPanel.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::HashMap;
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

    pub fn settings_superagent(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        if self.super_unavailable {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .border(px(1.))
                    .border_color(th.danger)
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.danger)
                            .child("超级智能体不可用（40423）"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child("请在实验室开启 superagent 开关后重启后端"),
                    ),
            );
            let btn_lab = self.settings_btn("superagent-open-lab", "打开实验室", th, cx, |this, cx| {
                this.open_settings_section("lab", cx);
            });
            col = col.child(btn_lab);
        }
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.superagent")));
        if let Some(snap) = self.super_snapshot.clone() {
            col = col.child(
                div()
                    .text_size(px(11.))
                    .text_color(th.accent)
                    .child(t(self.locale(), "hdr.live_connected")),
            );
            for (k, v) in Self::settings_scalar_rows(&snap) {
                col = col.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(12.))
                        .child(div().w(px(140.)).flex_none().text_color(th.muted).child(k))
                        .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                );
            }
        }
        for note in self.super_attentions.clone() {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.danger)
                    .child(format!("⚠ {note}")),
            );
        }
        let status = data.get("status").cloned().unwrap_or(Value::Null);
        for (k, v) in Self::settings_scalar_rows(&status) {
            col = col.child(
                div()
                    .flex()
                    .gap_2()
                    .text_size(px(12.))
                    .child(div().w(px(140.)).flex_none().text_color(th.muted).child(k))
                    .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
            );
        }
        if let Some(issues) = status
            .get("setup")
            .and_then(|st| st.get("problems").or_else(|| st.get("issues")))
            .and_then(Value::as_array)
        {
            for issue in issues {
                let setting = Self::settings_pick(issue, &["setting", "key", "name"]);
                let detail = Self::settings_pick(issue, &["detail", "message", "description"]);
                col = col.child(
                    div()
                        .px(px(10.))
                        .text_size(px(12.))
                        .text_color(th.danger)
                        .child(tr_fmt_named(self.locale(), "设置问题 {setting}: {detail}", &[("setting", (setting).to_string()), ("detail", (detail).to_string())])),
                );
            }
        }
        if let Some(health) = data.get("health") {
            if let Some(entries) = health.get("entries").and_then(Value::as_array) {
                for entry in entries {
                    let ekey = Self::settings_pick(entry, &["key", "name"]);
                    let estate = Self::settings_pick(entry, &["state", "status"]);
                    let edetail = Self::settings_pick(entry, &["detail", "message"]);
                    col = col.child(
                        div()
                            .flex()
                            .gap_2()
                            .px(px(10.))
                            .text_size(px(12.))
                            .child(div().flex_1().min_w_0().text_color(th.text).child(format!("{ekey} · {estate}")))
                            .child(div().flex_none().text_color(th.muted).child(edetail)),
                    );
                }
            }
        }
        if let Some(tickets) = status.get("tickets") {
            for (k, v) in Self::settings_scalar_rows(tickets) {
                col = col.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(12.))
                        .child(div().w(px(140.)).flex_none().text_color(th.muted).child(format!("tickets.{k}")))
                        .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                );
            }
        }
        {
            let btn_refresh_sa = self.settings_btn("superagent-refresh", "刷新", th, cx, |this, cx| {
                let _ = this.cmd_tx.send(UiCmd::SettingsFetch("superagent".to_string()));
                cx.notify();
            });
            col = col.child(btn_refresh_sa);
        }
        let super_paused = status.get("paused").and_then(Value::as_bool).unwrap_or(false)
            || Self::settings_pick(&status, &["state", "status"]) == "paused";
        if super_paused {
            let btn_resume = self.settings_btn("superagent-resume", "恢复", th, cx, |this, cx| {
                this.settings_act("superagent", "POST", "/api/v1/superagent/resume".into(), Some(json!({})), cx);
            });
            col = col.child(btn_resume);
        } else {
            let btn_pause = self.settings_btn("superagent-pause", "暂停", th, cx, |this, cx| {
                this.settings_act("superagent", "POST", "/api/v1/superagent/pause".into(), Some(json!({})), cx);
            });
            col = col.child(btn_pause);
        }
        // Policy
        if let Some(policy) = data.get("policy") {
            let accept_mode = Self::settings_pick(policy, &["accept_mode"]);
            col = col.child(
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
                            .child(tr_fmt(self.locale(), "自动接受策略: {}", &[(if accept_mode.is_empty() { "未知" } else { &accept_mode }).to_string()])),
                    )
                    .child({
                        let next_mode = match accept_mode.as_str() {
                            "off" => "observe",
                            "observe" => "auto",
                            _ => "off",
                        }
                        .to_string();
                        self.settings_btn("superagent-policy-cycle", "切换", th, cx, move |this, cx| {
                            this.settings_act(
                                "superagent",
                                "PATCH",
                                "/api/v1/superagent/policy".into(),
                                Some(json!({ "accept_mode": next_mode })),
                                cx,
                            );
                        })
                    })
                    .child({
                        self.settings_btn("superagent-policy-reset", "重置策略", th, cx, |this, cx| {
                            this.settings_act(
                                "superagent",
                                "POST",
                                "/api/v1/superagent/policy:reset".into(),
                                Some(json!({})),
                                cx,
                            );
                        })
                    }),
            );
        }
        // Tickets
        col = col.child(self.settings_input_el(&self.ticket_answer_in, th));
        if let Some(tickets_data) = data.get("tickets") {
            col = col.child(div().text_size(px(12.)).text_color(th.muted).child("工单"));
            for entry in Self::settings_array(tickets_data, &["tickets", "items"]) {
                let tid = Self::settings_pick(&entry, &["id"]);
                let title = Self::settings_pick(&entry, &["title", "name", "id", "goal"]);
                let tstatus = Self::settings_pick(&entry, &["status", "state"]);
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
                                "{}{}",
                                title,
                                if tstatus.is_empty() {
                                    String::new()
                                } else {
                                    format!(" · {tstatus}")
                                }
                            )),
                    );
                if !tid.is_empty() {
                    let tstage = Self::settings_pick(&entry, &["stage"]);
                    let taction = Self::settings_pick(&entry, &["action"]);
                    let mut ticket_actions: Vec<&str> = Vec::new();
                    if tstage != "ended" {
                        ticket_actions.push("stop");
                    }
                    if tstage == "person"
                        && ["failed", "blocked", "delivery"].contains(&taction.as_str())
                    {
                        ticket_actions.push("retry");
                    }
                    if tstage == "ended" {
                        ticket_actions.push("resume");
                    }
                    for action in ticket_actions {
                        let act = action.to_string();
                        let act_id = tid.clone();
                        let btn = self.settings_btn(
                            "ticket-action",
                            match action {
                                "stop" => "停止",
                                "retry" => "重试",
                                _ => "恢复",
                            },
                            th,
                            cx,
                            move |this, cx| {
                                this.settings_act(
                                    "superagent",
                                    "POST",
                                    format!("/api/v1/superagent/tickets/{}:{act}", url_escape_segment(&act_id)),
                                    Some(json!({})),
                                    cx,
                                );
                            },
                        );
                        row = row.child(btn);
                    }
                }
                let attention_id_owned = entry
                    .get("attention")
                    .and_then(|a| a.get("id"))
                    .and_then(Value::as_str)
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        entry
                            .get("attention_id")
                            .and_then(Value::as_str)
                            .map(|s| s.to_string())
                            .filter(|s| !s.is_empty())
                    });
                let attention_pending = entry
                    .get("attention")
                    .and_then(|a| a.get("status"))
                    .and_then(Value::as_str)
                    .map(|s| s == "pending")
                    .unwrap_or(false);
                if let Some(attention_id) = &attention_id_owned {
                    if attention_pending
                        || entry.get("attention").and_then(|a| a.get("status")).is_none()
                    {
                        let att_id = attention_id.to_string();
                        let detail_tid = tid.clone();
                let btn_detail = self.settings_btn("ticket-detail", "详情", th, cx, move |this, cx| {
                    this.settings_act(
                        "superagent",
                        "GET",
                        format!("/api/v1/superagent/tickets/{}", url_escape_segment(&detail_tid)),
                        None,
                        cx,
                    );
                });
                row = row.child(btn_detail);
                let btn = self.settings_btn("ticket-answer", "回答", th, cx, move |this, cx| {
                            let answer = this.ticket_answer_in.read(cx).value().trim().to_string();
                            if answer.is_empty() {
                                this.settings_error = Some("回答内容不能为空（先在下方输入框填写）".into());
                                cx.notify();
                                return;
                            }
                            this.settings_act(
                                "superagent",
                                "POST",
                                format!("/api/v1/superagent/tickets/{}:answer", url_escape_segment(&tid)),
                                Some(json!({ "attention_id": att_id, "answer": answer })),
                                cx,
                            );
                            this.agent_prefill_pending
                                .push((this.ticket_answer_in.clone(), String::new()));
                        });
                        row = row.child(btn);
                    }
                }
                col = col.child(row);
                let report_summary = entry
                    .get("latest_report")
                    .and_then(|r| r.get("summary"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !report_summary.is_empty() {
                    col = col.child(
                        div()
                            .px(px(10.))
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(report_summary.to_string()),
                    );
                }
                let ended_reason = entry
                    .get("ended")
                    .and_then(|e| e.get("reason"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !ended_reason.is_empty() {
                    let ended_outcome = entry
                        .get("ended")
                        .and_then(|e| e.get("outcome"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    col = col.child(
                        div()
                            .px(px(10.))
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(tr_fmt_named(
                                self.locale(),
                                "已结束 ({ended_outcome}): {ended_reason}",
                                &[
                                    ("ended_outcome", ended_outcome.to_string()),
                                    ("ended_reason", ended_reason.to_string()),
                                ],
                            )),
                    );
                }
                let delivery_err = Self::settings_pick(&entry, &["delivery_error"]);
                if !delivery_err.is_empty() {
                    col = col.child(
                        div()
                            .px(px(10.))
                            .text_size(px(11.))
                            .text_color(th.danger)
                            .child(tr_fmt_named(self.locale(), "投递失败: {delivery_err}", &[("delivery_err", (delivery_err).to_string())])),
                    );
                }
            }
        }
        if let Some(detail) = self.super_ticket_detail.clone() {
            let mut pv = div()
                .flex()
                .flex_col()
                .gap_1()
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.accent)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_size(px(12.)).text_color(th.text).child("工单详情"))
                        .child(div().flex_1())
                        .child({
                            self.settings_btn("ticket-detail-close", "关闭", th, cx, |this, cx| {
                                this.super_ticket_detail = None;
                                cx.notify();
                            })
                        }),
                );
            for (k, v) in Self::settings_scalar_rows(&detail) {
                pv = pv.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(12.))
                        .child(div().w(px(120.)).flex_none().text_color(th.muted).child(k))
                        .child(div().flex_1().min_w_0().text_color(th.text).child(v)),
                );
            }
            if let Some(att) = detail.get("attention") {
                if let Some(q) = att.get("question").and_then(Value::as_str) {
                    pv = pv.child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.danger)
                            .child(tr_fmt_named(self.locale(), "待答: {q}", &[("q", (q).to_string())])),
                    );
                }
            }
            col = col.child(pv);
        }
        // Spaces
        if let Some(spaces_data) = data.get("spaces") {
            col = col.child(div().text_size(px(12.)).text_color(th.muted).child("空间"));
            for entry in Self::settings_array(spaces_data, &["spaces", "items"]) {
                let space_obj = entry.get("space").cloned().unwrap_or_else(|| entry.clone());
                let sid_space = Self::settings_pick(&space_obj, &["id"]);
                let name = Self::settings_pick(&space_obj, &["name", "id"]);
                let goal = Self::settings_pick(&space_obj, &["goal"]);
                let revision = Self::settings_pick(&space_obj, &["context_revision"]);
                let counts_text = entry
                    .get("counts")
                    .map(|c| {
                        let open = c.get("open").and_then(Value::as_i64).unwrap_or(0);
                        let ended = c.get("ended").and_then(Value::as_i64).unwrap_or(0);
                        tr_fmt_named(self.locale(), " · 工单 {open} 开/{ended} 终", &[("open", (open).to_string()), ("ended", (ended).to_string())])
                    })
                    .unwrap_or_default();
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
                            .child(format!("{name}{counts_text}")),
                    );
                if !sid_space.is_empty() {
                    let edit_sid = sid_space.clone();
                    let edit_name = name.clone();
                    let edit_goal = goal.clone();
                    let edit_revision = revision.clone();
                    let btn = self.settings_btn("space-edit", "编辑", th, cx, move |this, cx| {
                        this.space_editing = Some(edit_sid.clone());
                        this.space_context_revision = edit_revision.clone();
                        this.agent_prefill_pending.push((this.space_name_in.clone(), edit_name.clone()));
                        this.agent_prefill_pending.push((this.space_goal_in.clone(), edit_goal.clone()));
                        cx.notify();
                    });
                    row = row.child(btn);
                }
                col = col.child(row);
            }
            if self.space_editing.is_some() {
                col = col.child(self.settings_input_el(&self.space_name_in, th));
                col = col.child(self.settings_input_el(&self.space_goal_in, th));
                col = col.child(self.settings_input_el(&self.space_projects_in, th));
                col = col.child(self.settings_input_el(&self.space_context_in, th));
                let btn_save_space = self.settings_btn("space-save", "保存空间", th, cx, |this, cx| {
                    let Some(edit_id) = this.space_editing.clone() else {
                        return;
                    };
                    let mut body = serde_json::Map::new();
                    let name_v = this.space_name_in.read(cx).value().trim().to_string();
                    if !name_v.is_empty() {
                        body.insert("name".to_string(), Value::String(name_v));
                    }
                    let goal_v = this.space_goal_in.read(cx).value().trim().to_string();
                    if !goal_v.is_empty() {
                        body.insert("goal".to_string(), Value::String(goal_v));
                    }
                    let projects_v: Vec<String> = this
                        .space_projects_in
                        .read(cx)
                        .value()
                        .split(',')
                        .map(|x| x.trim().to_string())
                        .filter(|x| !x.is_empty())
                        .collect();
                    if !projects_v.is_empty() {
                        body.insert(
                            "projects".to_string(),
                            Value::Array(projects_v.into_iter().map(Value::String).collect()),
                        );
                    }
                    let ctx_v = this.space_context_in.read(cx).value().trim().to_string();
                    if !ctx_v.is_empty() {
                        body.insert("context".to_string(), Value::String(ctx_v));
                    }
                    if body.is_empty() {
                        this.settings_error = Some("没有要保存的字段".into());
                        cx.notify();
                        return;
                    }
                    this.settings_act(
                        "superagent",
                        "PATCH",
                        format!("/api/v1/superagent/spaces/{edit_id}"),
                        Some(Value::Object(body)),
                        cx,
                    );
                });
                col = col.child(btn_save_space);
                let btn_save_ctx = self.settings_btn("space-context-save", "保存上下文", th, cx, |this, cx| {
                    let Some(edit_id) = this.space_editing.clone() else {
                        return;
                    };
                    let ctx_v = this.space_context_in.read(cx).value().to_string();
                    let revision = this.space_context_revision.clone();
                    if revision.is_empty() {
                        this.settings_error = Some("缺少 context_revision，请先编辑该空间".into());
                        cx.notify();
                        return;
                    }
                    this.settings_act(
                        "superagent",
                        "POST",
                        format!("/api/v1/superagent/spaces/{edit_id}/context"),
                        Some(json!({ "context": ctx_v, "revision": revision })),
                        cx,
                    );
                });
                col = col.child(btn_save_ctx);
            }
            col = col.child(self.settings_input_el(&self.space_name_in, th));
            let btn_create = self.settings_btn("space-create", "创建空间", th, cx, |this, cx| {
                let name = this.space_name_in.read(cx).value().trim().to_string();
                if name.is_empty() {
                    this.settings_error = Some("空间名称不能为空".into());
                    cx.notify();
                    return;
                }
                this.settings_act(
                    "superagent",
                    "POST",
                    "/api/v1/superagent/spaces".into(),
                    Some(json!({ "name": name })),
                    cx,
                );
            });
            col = col.child(btn_create);
        }
        // Sources
        if let Some(sources_data) = data.get("sources") {
            col = col.child(div().text_size(px(12.)).text_color(th.muted).child("来源"));
            for entry in Self::settings_array(sources_data, &["sources", "items"]) {
                let sid = Self::settings_pick(&entry, &["id"]);
                let kind = Self::settings_pick(&entry, &["kind", "type"]);
                let enabled = entry.get("enabled").and_then(Value::as_bool).unwrap_or(false);
                let last_error = Self::settings_pick(&entry, &["last_error", "error"]);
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
                                "{}{} · {}",
                                sid,
                                if kind.is_empty() {
                                    String::new()
                                } else {
                                    format!(" ({kind})")
                                },
                                if last_error.is_empty() {
                                    if enabled { "启用" } else { "停用" }.to_string()
                                } else {
                                    tr_fmt_named(self.locale(), "错误: {last_error}", &[("last_error", (last_error).to_string())])
                                }
                            )),
                    );
                if !sid.is_empty() {
                    let poll_id = sid.clone();
                    let btn = self.settings_btn("source-poll", "轮询", th, cx, move |this, cx| {
                        this.settings_act(
                            "superagent",
                            "POST",
                            format!("/api/v1/superagent/sources/{}:poll", url_escape_segment(&poll_id)),
                            Some(json!({})),
                            cx,
                        );
                    });
                    row = row.child(btn);
                }
                col = col.child(row);
            }
        }
        // Evaluations (filterable; dedicated fetch overrides the combined copy)
        {
            let cur_decision = self.super_eval_decision.clone();
            let btn_all = self.settings_btn(
                "super-eval-all",
                if self.super_eval_decision == "all" {
                    "● 全部评估"
                } else {
                    "全部评估"
                },
                th,
                cx,
                move |this, cx| {
                this.super_eval_decision = "all".to_string();
                let _ = this.cmd_tx.send(UiCmd::SuperEvalsFetch("all".to_string()));
                cx.notify();
            });
            let btn_would = self.settings_btn(
                "super-eval-would",
                if self.super_eval_decision == "would_accept" {
                    "● 仅会接受"
                } else {
                    "仅会接受"
                },
                th,
                cx,
                move |this, cx| {
                this.super_eval_decision = "would_accept".to_string();
                let _ = this.cmd_tx.send(UiCmd::SuperEvalsFetch("would_accept".to_string()));
                cx.notify();
            });
            let _ = cur_decision;
            col = col.child(div().flex().gap_1().child(btn_all).child(btn_would));
            let evals_src = self
                .super_evals
                .clone()
                .unwrap_or_else(|| data.get("evaluations").cloned().unwrap_or(Value::Null));
            if !evals_src.is_null() {
                let list = Self::settings_array(&evals_src, &["evaluations", "items"]);
                for entry in list.iter().take(10) {
                    let decision = entry.get("decision").cloned().unwrap_or(Value::Null);
                    let title_pick = Self::settings_pick(&decision, &["title"]);
                    let title = if title_pick.is_empty() {
                        Self::settings_pick(entry, &["thread_key", "id"])
                    } else {
                        title_pick
                    };
                    let kind = Self::settings_pick(&decision, &["kind"]);
                    let reason = Self::settings_pick(&decision, &["reason"]);
                    let would = decision.get("would_accept").and_then(Value::as_bool).unwrap_or(false);
                    col = col.child(
                        div()
                            .flex()
                            .gap_2()
                            .text_size(px(12.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(th.text)
                                    .child(format!(
                                        "{}{} {kind}",
                                        title,
                                        if would { " · 会接受" } else { "" }
                                    )),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(th.muted)
                                    .child(reason),
                            ),
                    );
                }
            }
        }
        content.child(col)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SuperAgentTicketItem {
    pub id: String,
    pub title: String,
    pub stage: String,
    pub action: Option<String>,
    pub attention_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SuperAgentEvaluationItem {
    pub id: String,
    pub state: String,
    pub decision_kind: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SuperAgentStatusSnapshot {
    pub paused: bool,
    pub accept_mode: String,
    pub last_event_seq: u64,
    pub open: usize,
    pub attention: usize,
    pub working: usize,
}

pub trait SuperAgentPanelHost {
    fn translate(&self, key: &str) -> String {
        key.to_string()
    }
    fn fetch_status(&mut self) -> Result<SuperAgentStatusSnapshot, (u32, String)> {
        Ok(SuperAgentStatusSnapshot::default())
    }
    fn fetch_tickets(&mut self) -> Result<Vec<SuperAgentTicketItem>, String> {
        Ok(Vec::new())
    }
    fn fetch_evaluations(&mut self, _filter: &str) -> Result<Vec<SuperAgentEvaluationItem>, String> {
        Ok(Vec::new())
    }
    fn set_experimental_flag(&mut self, _id: &str, _enabled: bool) -> Result<bool, String> {
        Ok(true)
    }
    fn get_mode(&mut self, _session_id: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn set_mode(&mut self, _session_id: &str, _enabled: bool) -> Result<(bool, Option<String>), String> {
        Ok((_enabled, None))
    }
    fn create_space(&mut self, _name: &str, _goal: Option<&str>) -> Result<(), String> {
        Ok(())
    }
    fn pause(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn resume(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn update_policy_accept_mode(&mut self, _mode: &str) -> Result<(), String> {
        Ok(())
    }
    fn reset_policy(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn poll_source(&mut self, _id: &str) -> Result<(), String> {
        Ok(())
    }
    fn run_ticket_action(&mut self, _ticket_id: &str, _action: &str, _answer: Option<&str>, _attention_id: Option<&str>) -> Result<bool, String> {
        Ok(true)
    }
    fn connect_events(&mut self) -> bool {
        true
    }
    fn disconnect_events(&mut self) {}
}

#[derive(Default)]
pub struct DesktopSuperAgentPanelHost {
    pub events_connected: bool,
}

impl SuperAgentPanelHost for DesktopSuperAgentPanelHost {
    fn translate(&self, key: &str) -> String {
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let app_locale = match locale.as_str() {
            "zh-CN" | "zh" => crate::packages::app_i18n::src::i18n::Locale::Zh,
            _ => crate::packages::app_i18n::src::i18n::Locale::En,
        };
        crate::packages::app_i18n::src::i18n::t(app_locale, key).to_string()
    }
    fn connect_events(&mut self) -> bool { self.events_connected = true; true }
    fn disconnect_events(&mut self) { self.events_connected = false; }
}

#[derive(Clone, Debug, Default)]
pub struct SuperAgentPanelController {
    pub active_session_id: Option<String>,
    pub loading: bool,
    pub unavailable: bool,
    pub just_enabled_flag: bool,
    pub error_text: Option<String>,
    pub status: Option<SuperAgentStatusSnapshot>,
    pub tickets: Vec<SuperAgentTicketItem>,
    pub evaluations: Vec<SuperAgentEvaluationItem>,
    pub space_name: String,
    pub space_goal: String,
    pub space_busy: bool,
    pub super_agent_mode: Option<bool>,
    pub mode_busy: bool,
    pub eval_filter: String,
    pub answers: HashMap<String, String>,
    pub busy_id: Option<String>,
    pub live_socket_connected: bool,
    pub refresh_in_flight: bool,
}

impl SuperAgentPanelController {
    pub fn new(active_session_id: Option<String>) -> Self {
        Self {
            active_session_id,
            eval_filter: "all".to_string(),
            ..Default::default()
        }
    }

    pub fn protocol_label(host: &dyn SuperAgentPanelHost, keys: &[(&str, &str)], value: Option<&str>) -> String {
        let Some(v) = value else {
            return String::new();
        };
        for (k, i18n_key) in keys {
            if *k == v {
                return host.translate(i18n_key);
            }
        }
        v.to_string()
    }

    pub fn evaluation_badge_label(host: &dyn SuperAgentPanelHost, ev: &SuperAgentEvaluationItem) -> String {
        const DECISION_KEYS: &[(&str, &str)] = &[
            ("accept", "settings.superagent.decisionKinds.accept"),
            ("attach", "settings.superagent.decisionKinds.attach"),
            ("ignore", "settings.superagent.decisionKinds.ignore"),
            ("stop", "settings.superagent.decisionKinds.stop"),
            ("unavailable", "settings.superagent.decisionKinds.unavailable"),
        ];
        const STATE_KEYS: &[(&str, &str)] = &[
            ("queued", "settings.superagent.evaluationStates.queued"),
            ("running", "settings.superagent.evaluationStates.running"),
            ("decided", "settings.superagent.evaluationStates.decided"),
        ];
        if ev.decision_kind.is_some() {
            Self::protocol_label(host, DECISION_KEYS, ev.decision_kind.as_deref())
        } else {
            Self::protocol_label(host, STATE_KEYS, Some(&ev.state))
        }
    }

    pub fn can_stop_ticket(ticket: &SuperAgentTicketItem) -> bool {
        ticket.stage != "ended"
    }

    pub fn can_retry_ticket(ticket: &SuperAgentTicketItem) -> bool {
        ticket.stage == "person"
            && matches!(
                ticket.action.as_deref(),
                Some("failed" | "blocked" | "delivery")
            )
    }

    pub fn can_resume_ticket(ticket: &SuperAgentTicketItem) -> bool {
        ticket.stage == "ended"
    }

    pub fn can_answer_ticket(&self, ticket: &SuperAgentTicketItem) -> bool {
        self.answers
            .get(&ticket.id)
            .map(|a| !a.trim().is_empty())
            .unwrap_or(false)
    }

    pub fn disconnect_live_socket(&mut self, host: &mut dyn SuperAgentPanelHost) {
        if self.live_socket_connected {
            host.disconnect_events();
            self.live_socket_connected = false;
        }
    }

    pub fn ensure_live_socket(&mut self, host: &mut dyn SuperAgentPanelHost) {
        if self.live_socket_connected || self.unavailable {
            return;
        }
        self.live_socket_connected = host.connect_events();
    }

    pub fn refresh(&mut self, host: &mut dyn SuperAgentPanelHost, quiet: bool) {
        if self.refresh_in_flight {
            return;
        }
        self.refresh_in_flight = true;
        if !quiet {
            self.loading = true;
            self.error_text = None;
        }
        self.unavailable = false;
        match host.fetch_status() {
            Ok(st) => {
                self.status = Some(st);
                self.tickets = host.fetch_tickets().unwrap_or_default();
                self.evaluations = host.fetch_evaluations(&self.eval_filter).unwrap_or_default();
                self.just_enabled_flag = false;
                self.refresh_mode(host);
                self.ensure_live_socket(host);
            }
            Err((40423, _)) => {
                self.unavailable = true;
                self.disconnect_live_socket(host);
            }
            Err((_, msg)) => {
                self.error_text = Some(msg);
            }
        }
        self.loading = false;
        self.refresh_in_flight = false;
    }

    pub fn enable_super_agent_flag(&mut self, host: &mut dyn SuperAgentPanelHost) {
        self.error_text = None;
        match host.set_experimental_flag("superagent", true) {
            Ok(saved) => {
                if saved {
                    self.just_enabled_flag = true;
                }
                self.refresh(host, false);
            }
            Err(err) => self.error_text = Some(err),
        }
    }

    pub fn refresh_mode(&mut self, host: &mut dyn SuperAgentPanelHost) {
        let Some(sid) = self.active_session_id.clone() else {
            self.super_agent_mode = None;
            return;
        };
        match host.get_mode(&sid) {
            Ok(enabled) => self.super_agent_mode = Some(enabled),
            Err(_) => self.super_agent_mode = None,
        }
    }

    pub fn toggle_super_agent_mode(&mut self, host: &mut dyn SuperAgentPanelHost) {
        let Some(sid) = self.active_session_id.clone() else {
            return;
        };
        if self.mode_busy {
            return;
        }
        self.error_text = None;
        self.mode_busy = true;
        let target = self.super_agent_mode != Some(true);
        match host.set_mode(&sid, target) {
            Ok((enabled, reason)) => {
                self.super_agent_mode = Some(enabled);
                if enabled != target {
                    self.error_text = Some(reason.unwrap_or_else(|| host.translate("settings.superagent.unknownReason")));
                }
            }
            Err(err) => self.error_text = Some(err),
        }
        self.mode_busy = false;
    }

    pub fn create_space(&mut self, host: &mut dyn SuperAgentPanelHost) {
        let name = self.space_name.trim().to_string();
        if name.is_empty() || self.space_busy {
            return;
        }
        self.error_text = None;
        self.space_busy = true;
        let goal = self.space_goal.trim().to_string();
        let goal_opt = if goal.is_empty() { None } else { Some(goal.as_str()) };
        match host.create_space(&name, goal_opt) {
            Ok(()) => {
                self.space_name.clear();
                self.space_goal.clear();
                self.refresh(host, true);
            }
            Err(err) => self.error_text = Some(err),
        }
        self.space_busy = false;
    }

    pub fn toggle_pause(&mut self, host: &mut dyn SuperAgentPanelHost) {
        self.error_text = None;
        let paused = self.status.as_ref().map(|s| s.paused).unwrap_or(false);
        let res = if paused { host.resume() } else { host.pause() };
        match res {
            Ok(()) => self.refresh(host, false),
            Err(err) => self.error_text = Some(err),
        }
    }

    pub fn change_accept_mode(&mut self, host: &mut dyn SuperAgentPanelHost, mode: &str) {
        self.error_text = None;
        match host.update_policy_accept_mode(mode) {
            Ok(()) => self.refresh(host, false),
            Err(err) => self.error_text = Some(err),
        }
    }

    pub fn reset_policy(&mut self, host: &mut dyn SuperAgentPanelHost) {
        self.error_text = None;
        match host.reset_policy() {
            Ok(()) => self.refresh(host, false),
            Err(err) => self.error_text = Some(err),
        }
    }

    pub fn change_eval_filter(&mut self, host: &mut dyn SuperAgentPanelHost, next: &str) {
        if self.eval_filter == next {
            return;
        }
        self.eval_filter = next.to_string();
        self.refresh(host, false);
    }

    pub fn poll_source(&mut self, host: &mut dyn SuperAgentPanelHost, id: &str) {
        self.error_text = None;
        self.busy_id = Some(id.to_string());
        match host.poll_source(id) {
            Ok(()) => self.refresh(host, false),
            Err(err) => self.error_text = Some(err),
        }
        self.busy_id = None;
    }

    pub fn run_ticket(&mut self, host: &mut dyn SuperAgentPanelHost, ticket: &SuperAgentTicketItem, action: &str) {
        let answer = self.answers.get(&ticket.id).map(|a| a.trim().to_string());
        if action == "answer" && answer.as_deref().map(|a| a.is_empty()).unwrap_or(true) {
            return;
        }
        self.error_text = None;
        self.busy_id = Some(ticket.id.clone());
        let res = host.run_ticket_action(
            &ticket.id,
            action,
            if action == "answer" { answer.as_deref() } else { None },
            if action == "answer" { ticket.attention_id.as_deref() } else { None },
        );
        match res {
            Ok(applied) => {
                if !applied {
                    self.error_text = Some(host.translate("settings.superagent.actionNotApplied"));
                } else if action == "answer" {
                    self.answers.insert(ticket.id.clone(), String::new());
                }
                self.refresh(host, false);
            }
            Err(err) => self.error_text = Some(err),
        }
        self.busy_id = None;
    }
}
