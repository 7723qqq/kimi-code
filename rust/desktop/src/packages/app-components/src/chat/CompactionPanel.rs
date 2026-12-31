//! Desktop methods ported from chat/CompactionPanel.rs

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

    pub fn check_pending_after_compact(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.pending_after_compact.take() else {
            return;
        };
        let mut settled: Option<bool> = None;
        if std::time::Instant::now() >= p.deadline {
            settled = Some(false);
        } else if self.selected.as_deref() == Some(p.session_id.as_str()) && !self.is_running {
            if let Some(line) = self
                .lines
                .iter()
                .filter(|l| {
                    l.system_kind == "compaction" && !p.pre_compact_ids.contains(&l.turn_id)
                })
                .last()
            {
                settled = Some(!line.is_compaction_error);
            }
        }
        let Some(completed) = settled else {
            self.pending_after_compact = Some(p);
            return;
        };
        match p.kind.as_str() {
            "model-switch" => {
                if completed {
                    let unchanged = self
                        .sessions
                        .iter()
                        .find(|s| s.id == p.session_id)
                        .map(|s| s.model == p.from_model)
                        .unwrap_or(false);
                    if unchanged {
                        self.apply_model_switch(&p.session_id, &p.to_model, cx);
                    }
                } else {
                    self.status = t(self.locale(), "ms.compact_aborted").to_string();
                }
            }
            "cache-send" => {
                if completed {
                    self.ch_bypass_once = true;
                    self.ch_payload = None;
                    self.do_send_inner(None, cx);
                    return;
                }
                self.status = t(self.locale(), "ch.compact_failed").to_string();
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn compact_now(&mut self, cx: &mut Context<Self>, _via_enter: bool) {
        let Some(sid) = self.selected.clone() else {
            return;
        };
        let instruction = self.compact_input.read(cx).value().trim().to_string();
        if self.is_running {
            if self.pending_compact.is_some() {
                self.status = t(self.locale(), "commands.compactQueue.alreadyQueued").to_string();
            } else {
                self.pending_compact = Some(PendingCompact {
                    instruction,
                    enqueued_at: std::time::Instant::now(),
                    retries: 0,
                    retry_at: None,
                });
                self.status = t(self.locale(), "slash.compact_queued").to_string();
            }
            cx.notify();
            return;
        }
        if let Some(last) = self.compact_sent_at {
            if last.elapsed() < Duration::from_secs(3) {
                return;
            }
        }
        if self
            .cmd_tx
            .send(UiCmd::CompactSession(sid, instruction))
            .is_err()
        {
            self.status = "发送失败：后端未连接".into();
            cx.notify();
            return;
        }
        self.compact_sent_at = Some(std::time::Instant::now());
        cx.notify();
    }

    pub fn note_auto_compacted_check(&mut self) {
        let Some(line) = self.lines.iter().rev().find(|l| l.system_kind == "compaction") else {
            return;
        };
        let key = format!("{}\0{}", line.turn_id, line.id);
        if self.last_compaction_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.last_compaction_key = Some(key);
        if !line.is_compaction_error && line.trigger != "manual" {
            self.auto_compacted_at = Some(std::time::Instant::now());
        }
    }

    pub fn flush_pending_compact(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.pending_compact.take() else {
            return;
        };
        if self.compacting {
            self.pending_compact = Some(PendingCompact {
                retry_at: Some(std::time::Instant::now()),
                ..p
            });
            return;
        }
        if self.auto_compacted_at.is_some_and(|at| at >= p.enqueued_at) {
            let skipped_title = t(self.locale(), "commands.compactQueue.skippedAuto").to_string();
            self.status = skipped_title.clone();
            let skipped_key = warning_key_for("info", &skipped_title, "", &[], &None);
            self.push_warning_notice(WarningNotice {
                severity: "info".to_string(),
                title: skipped_title,
                message: String::new(),
                details: Vec::new(),
                copy_link: None,
                position: "bottom-right".to_string(),
                persistent: false,
                key: skipped_key,
            });
            cx.notify();
            return;
        }
        let Some(cid) = self.selected.clone() else {
            return;
        };
        let _ = self.cmd_tx.send(UiCmd::CompactQueued(
            cid,
            p.instruction.clone(),
            p.retries,
            p.enqueued_at,
        ));
    }

    pub fn panel_compaction_page(&mut self, th: Theme, base: &TextStyle, cx: &mut Context<Self>) -> AnyElement {
        let _ = cx;
        let Some((_turn_id, text)) = self.compaction_panel.clone() else {
            return div()
                .px(px(16.))
                .py(px(16.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.select_compaction")),
                )
                .into_any_element();
        };
        let mut col = div()
            .id("compaction-scroll")
            .overflow_y_scroll()
            .track_scroll(&self.preview_scroll)
            .flex()
            .flex_col()
            .gap_3()
            .px(px(12.))
            .py(px(10.));
        col = col.child(
            div()
                .text_size(px(13.))
                .text_color(th.text)
                .child(t(self.locale(), "hdr.compaction")),
        );
        let cleaned = {
            let mut s = text.as_str();
            if let Some(rest) =
                s.strip_prefix("The conversation so far has been compacted to free up context.")
            {
                s = match rest.find('\n') {
                    Some(i) => rest[i..].trim_start_matches('\n'),
                    None => "",
                };
            }
            let trimmed = s.trim_end();
            let body = if trimmed.ends_with("</system-reminder>") {
                match trimmed.find("<system-reminder>") {
                    Some(i) => trimmed[..i].trim_end(),
                    None => trimmed,
                }
            } else {
                trimmed
            };
            body.trim().to_string()
        };
        if cleaned.is_empty() {
            col = col.child(
                div()
                    .px(px(16.))
                    .py(px(16.))
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(self.tr_text("摘要内容尚未加载，请在对话中加载相应的历史记录。")),
            );
        } else {
            for block in markdown_blocks(&cleaned, th, base) {
                col = col.child(block);
            }
        }
        col.into_any_element()
    }
}

fn clean_compaction_summary(raw: Option<&str>) -> String {
    let Some(raw) = raw else {
        return String::new();
    };
    raw.trim().to_string()
}
