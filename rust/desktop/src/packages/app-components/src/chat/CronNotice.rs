//! Desktop methods ported from chat/CronNotice.rs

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

    pub fn cron_add(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else {
            return;
        };
        let cron = self.cron_in.read(cx).value().trim().to_string();
        let prompt = self.cron_prompt_in.read(cx).value().trim().to_string();
        if cron.is_empty() || prompt.is_empty() {
            self.status = "Cron 表达式与提示词不能为空".into();
            cx.notify();
            return;
        }
        if humanize_cron_schedule(&cron, true).is_none() {
            self.status = tr_fmt_named(self.locale(), "Cron 表达式无效: {cron}", &[("cron", (cron).to_string())]);
            cx.notify();
            return;
        }
        self.cron_draft_backup = Some((cron.clone(), prompt.clone()));
        if self.cmd_tx.send(UiCmd::CronAdd(sid, cron, prompt)).is_err() {
            self.cron_draft_backup = None;
            self.status = "发送失败：后端未连接".into();
            cx.notify();
            return;
        }
        self.cron_clear_pending = true;
        cx.notify();
    }
}

pub fn cron_notice_el(label: &str, schedule: &str, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .px(px(10.))
        .py(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .text_size(px(12.))
        .child(div().text_color(th.text).child(label.to_string()))
        .child(div().text_size(px(11.)).text_color(th.faint).child(schedule.to_string()))
}
