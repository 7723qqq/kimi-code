use crate::prelude::*;

#[derive(Clone)]
pub enum QueueSavedEntry {
    Local(LocalQueuedPrompt),
    Server(QueuedRow),
}

#[derive(Clone)]
pub struct QueueRecovery {
    pub session_id: String,
    pub index: usize,
    pub before_id: Option<String>,
    pub entry: QueueSavedEntry,
    pub restore_id: String,
    pub removed: bool,
    pub edited_text: Option<String>,
}

impl QueueRecovery {
    pub fn id(&self) -> &str {
        match &self.entry {
            QueueSavedEntry::Local(row) => &row.id,
            QueueSavedEntry::Server(row) => &row.id,
        }
    }

    pub fn text(&self) -> &str {
        self.edited_text.as_deref().unwrap_or_else(|| match &self.entry {
            QueueSavedEntry::Local(row) => &row.text,
            QueueSavedEntry::Server(row) => &row.text,
        })
    }

    pub fn failed_attempt(&self, edited: Option<&str>, reply: &QueueActionReply) -> Self {
        let mut recovery = self.clone();
        recovery.removed |= reply.removed;
        if let Some(text) = edited { recovery.edited_text = Some(text.to_string()); }
        if reply.failed_prompt { recovery.restore_id = promptId::newPromptId(); }
        recovery
    }

    pub fn holds_local_head(&self, session_id: &str, entry_id: &str) -> bool {
        self.session_id == session_id && self.id() == entry_id && matches!(self.entry, QueueSavedEntry::Local(_))
    }

    pub fn can_save(&self, selected: Option<&str>, in_flight: Option<&str>) -> bool {
        selected == Some(self.session_id.as_str())
            && !(matches!(self.entry, QueueSavedEntry::Local(_)) && in_flight == Some(self.id()))
    }
}

#[derive(Clone)]
pub enum QueueActionKind {
    Move(String, Option<String>),
    Remove(QueueRecovery),
    Restore(QueueRecovery, Option<String>),
    Replace(QueueRecovery, String),
    Steer(QueueRecovery),
}

#[derive(Clone)]
pub struct QueueActionRequest {
    pub seq: u64,
    pub session_id: String,
    pub kind: QueueActionKind,
}

pub struct QueueActionReply {
    pub seq: u64,
    pub session_id: String,
    pub removed: bool,
    pub submitted: bool,
    pub error: Option<String>,
    pub failed_prompt: bool,
    pub rows: Option<(SessionMessageOwner, Vec<QueuedRow>)>,
}

pub fn take_queue_action(pending: &mut Option<QueueActionRequest>, reply: &QueueActionReply) -> Option<QueueActionRequest> {
    if !pending.as_ref().is_some_and(|request| request.seq == reply.seq && request.session_id == reply.session_id) { return None; }
    pending.take()
}

pub struct QueueEditor {
    pub snapshot: QueueRecovery,
    pub input: Entity<TextareaState>,
    pub _subscription: Subscription,
}

pub fn visible_local_queue_rows(local: &[LocalQueuedPrompt], server: &[QueuedRow]) -> Vec<LocalQueuedPrompt> {
    local.iter().filter(|row| !server.iter().any(|queued| queued.id == row.id)).cloned().collect()
}

pub fn queue_attachment_labels(content: &Value) -> Vec<(String, &'static str)> {
    content.as_array().into_iter().flatten().filter_map(|part| {
        let kind = match part.get("type").and_then(Value::as_str)? {
            "image" => "▣", "video" => "▶", "file" => "▤", _ => return None,
        };
        let name = part.get("name").and_then(Value::as_str).filter(|name| !name.is_empty())
            .or_else(|| part.get("file_id").and_then(Value::as_str))
            .or_else(|| part.get("source").and_then(|source| source.get("file_id")).and_then(Value::as_str))
            .unwrap_or(kind).to_string();
        Some((name, kind))
    }).collect()
}

pub fn recovered_queue_body(snapshot: &QueueRecovery, edited: Option<&str>) -> Result<Value, String> {
    let edited = edited.or(snapshot.edited_text.as_deref());
    let mut body = match &snapshot.entry {
        QueueSavedEntry::Local(row) => {
            let prompt = super::usePromptPipeline::PipelinePromptEnvelope {
                text: expand_inline_pills(edited.unwrap_or(&row.text), &row.pills), snapshot: row.snapshot.clone(),
                attachments: row.attachments.iter().map(|file| json!({ "fileId": file.id.strip_prefix("s:").unwrap_or(&file.id), "clientId": file.id,
                    "sessionId": file.id.starts_with("s:").then(|| file.origin.session_id.clone()).flatten(), "name": file.name, "mediaType": file.media_type, "size": file.size,
                    "kind": if file.media_type.starts_with("image/") { "image" } else if file.media_type.starts_with("video/") { "video" } else { "file" } })).collect(),
                skills: row.skills.iter().map(|(name, path, args)| super::usePromptPipeline::PipelineSkillActivation { name: name.clone(), path: Some(path.clone()), args: Some(args.clone()) }).collect(),
            };
            let (content, metadata) = super::usePromptPipeline::prepare_pipeline_prompt(&prompt)?;
            let mut body = json!({ "content": content.iter().map(crate::packages::app_core::src::api::daemon::mappers::to_wire_message_content_value).collect::<Vec<_>>() });
            if let Some(metadata) = metadata { body["metadata"] = metadata; }
            if !row.skills.is_empty() { body["skills"] = skills_json(&row.skills); }
            if row.swarm { body["swarm_mode"] = json!(true); }
            if row.tower { body["tower_mode"] = json!(true); }
            body
        }
        QueueSavedEntry::Server(row) => {
            let raw = &row.raw;
            let mut body = json!({ "content": raw.get("content").cloned().unwrap_or_else(|| prompt_content_parts(&row.text, &[])) });
            for key in ["skills", "metadata", "swarm_mode", "tower_mode", "plan_mode"] {
                if let Some(value) = raw.get(key) {
                    if key == "skills" && value.as_array().is_some_and(Vec::is_empty) { continue; }
                    body[key] = value.clone();
                }
            }
            if let Some(text) = edited {
                if let Some(composer) = raw.get("metadata").and_then(|metadata| metadata.get("kimi_code_composer")) {
                    let snapshot_value = super::usePromptPipeline::pipeline_snapshot_for_text(Some(composer), text)?.map(|snapshot| snapshot.to_json());
                    let attachments = raw.get("content").and_then(Value::as_array).into_iter().flatten().filter_map(|part| {
                        let kind = part.get("type").and_then(Value::as_str)?;
                        if !matches!(kind, "image" | "video" | "file") { return None; }
                        let source = if kind == "file" { part } else { part.get("source")? };
                        let file_id = source.get("file_id").and_then(Value::as_str)?;
                        let session_id = (source.get("kind").and_then(Value::as_str) == Some("session_media")).then_some(snapshot.session_id.as_str());
                        let att_id = composer.get("attachments").and_then(Value::as_array).into_iter().flatten()
                            .find(|entry| entry.get("fileId").and_then(Value::as_str) == Some(file_id) && entry.get("sessionId").and_then(Value::as_str) == session_id)
                            .and_then(|entry| entry.get("attId")).and_then(Value::as_str);
                        Some(json!({ "kind": kind, "fileId": file_id, "clientId": att_id, "sessionId": session_id, "name": part.get("name"), "mediaType": part.get("media_type"), "size": part.get("size") }))
                    }).collect();
                    let prompt = super::usePromptPipeline::PipelinePromptEnvelope { text: text.into(), snapshot: snapshot_value, attachments, skills: vec![] };
                    let (content, metadata) = super::usePromptPipeline::prepare_pipeline_prompt(&prompt)?;
                    body["content"] = json!(content.iter().map(crate::packages::app_core::src::api::daemon::mappers::to_wire_message_content_value).collect::<Vec<_>>());
                    if let Some(metadata) = metadata { if let Some(object) = metadata.as_object() { for (key, value) in object { body["metadata"][key] = value.clone(); } } }
                    body["prompt_id"] = json!(snapshot.restore_id);
                    return Ok(body);
                }
                let mut replaced = false;
                let mut content: Vec<Value> = body["content"].as_array().into_iter().flatten().filter_map(|part| {
                    if part.get("type").and_then(Value::as_str) == Some("text") {
                        if replaced { return None; }
                        replaced = true;
                        Some(json!({ "type": "text", "text": text }))
                    } else { Some(part.clone()) }
                }).collect();
                if !replaced && !text.is_empty() { content.insert(0, json!({ "type": "text", "text": text })); }
                body["content"] = Value::Array(content);
            }
            body
        }
    };
    body["prompt_id"] = json!(snapshot.restore_id);
    Ok(body)
}

pub fn execute_queue_action(http: &Http, request: &QueueActionRequest) -> QueueActionReply {
    execute_queue_action_with_api(&crate::packages::app_core::src::api::daemon::client::DaemonKimiWebApi::new(http.clone()), request)
}

pub fn execute_queue_action_with_api(api: &dyn super::deps::KimiWebApi, request: &QueueActionRequest) -> QueueActionReply {
    let mut reply = QueueActionReply { seq: request.seq, session_id: request.session_id.clone(), removed: false, submitted: false, error: None, failed_prompt: false, rows: None };
    let sid = &request.session_id;
    let move_entry = |id: &str, before: Option<&str>| api.call("moveQueuedPrompt", &json!([sid, "main", id, before])).map(|_| ());
    let abort_entry = |id: &str| -> Result<(), String> {
        let value = api.call("abortQueuedPrompt", &json!([sid, "main", id]))?;
        if value.get("aborted").and_then(Value::as_bool) == Some(true) { Ok(()) } else { Err("queued prompt was not cancelled".into()) }
    };
    let submit = |snapshot: &QueueRecovery, edited: Option<&str>, steer: bool| -> Result<Value, String> {
        if let QueueSavedEntry::Local(row) = &snapshot.entry {
            if !row.attachments.is_empty() {
                let session = api.call("getSession", &json!([sid]))?;
                let owner = session.get("hostId").and_then(Value::as_str).unwrap_or("");
                if row.attachments.iter().any(|file| file.origin.host_id.as_deref().unwrap_or("") != owner) { return Err("attachment owner does not match the prompt session".into()); }
            }
        }
        let body = recovered_queue_body(snapshot, edited)?;
        let mut input = json!({ "promptId": snapshot.restore_id, "content": body["content"].as_array().into_iter().flatten().map(crate::packages::app_core::src::api::daemon::mappers::to_app_prompt_content_value).collect::<Vec<_>>(),
            "delivery": if steer { "steer" } else { "queue" } });
        for (wire, app) in [("skills", "skills"), ("metadata", "metadata"), ("swarm_mode", "swarmMode"), ("tower_mode", "towerMode"), ("plan_mode", "planMode")] {
            if let Some(value) = body.get(wire) { input[app] = value.clone(); }
        }
        api.call(if steer { "steerPrompt" } else { "submitPrompt" }, &json!([sid, input]))
    };
    let outcome = (|| -> Result<(), String> {
        let snapshot = match &request.kind {
            QueueActionKind::Move(..) => None,
            QueueActionKind::Remove(snapshot) | QueueActionKind::Restore(snapshot, _) | QueueActionKind::Replace(snapshot, _) | QueueActionKind::Steer(snapshot) => Some(snapshot),
        };
        if snapshot.is_some_and(|snapshot| snapshot.session_id != *sid) { return Err("queue recovery session does not match its action".into()); }
        match &request.kind {
            QueueActionKind::Move(id, before) => move_entry(id, before.as_deref()),
            QueueActionKind::Remove(snapshot) => { abort_entry(snapshot.id())?; reply.removed = true; Ok(()) }
            QueueActionKind::Restore(snapshot, _) | QueueActionKind::Replace(snapshot, _) => {
                reply.removed = snapshot.removed;
                if matches!(request.kind, QueueActionKind::Replace(..)) && !snapshot.removed { abort_entry(snapshot.id())?; reply.removed = true; }
                let edited = match &request.kind { QueueActionKind::Restore(_, edited) => edited.as_deref(), QueueActionKind::Replace(_, edited) => Some(edited.as_str()), _ => None };
                let result = submit(snapshot, edited, false)?;
                if prompt_submit_failed(&result) { reply.failed_prompt = true; return Err("restored prompt failed before its turn started".into()); }
                reply.submitted = true;
                let queued = api.call("listQueuedPrompts", &json!([sid]))?;
                let rows = parse_queued_rows(queued.get("queued").unwrap_or(&Value::Null));
                if rows.iter().any(|row| row.id == snapshot.restore_id) { move_entry(&snapshot.restore_id, snapshot.before_id.as_deref().filter(|id| rows.iter().any(|row| row.id == *id)))?; }
                Ok(())
            }
            QueueActionKind::Steer(snapshot) => {
                match &snapshot.entry {
                    QueueSavedEntry::Server(row) => {
                        let result = api.call("steerPrompts", &json!([sid, [row.id]]))?;
                        if result.get("steered").and_then(Value::as_bool) != Some(true) || !result.get("promptIds").and_then(Value::as_array).is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(row.id.as_str()))) { return Err("queued prompt was not steered".into()); }
                    }
                    QueueSavedEntry::Local(_) => { let result = submit(snapshot, None, true)?;
                        if prompt_submit_failed(&result) { reply.failed_prompt = true; return Err("steered prompt failed before its turn started".into()); }
                    }
                }
                reply.submitted = true; Ok(())
            }
        }
    })();
    if let Err(error) = outcome { reply.error = Some(error); }
    let owner = session_snapshot_owner(sid, "main", "queue", true);
    match api.call("listQueuedPrompts", &json!([sid])) {
        Ok(value) => reply.rows = Some((owner, parse_queued_rows(value.get("queued").unwrap_or(&Value::Null)))),
        Err(error) if reply.error.is_none() => reply.error = Some(error),
        Err(error) => crate::packages::app_client::src::stores::warnings::push_shared_operation_failure("refreshQueue", &error, Some(sid)),
    }
    reply
}

impl Desktop {
    pub fn queue_snapshot(&self, session_id: &str, local: bool, id: &str) -> Option<QueueRecovery> {
        let sid = self.selected.as_ref().filter(|sid| sid.as_str() == session_id)?;
        let (index, before_id, entry) = if local {
            let rows = self.local_queue_by_session.get(sid)?;
            let index = rows.iter().position(|row| row.id == id)?;
            if self.local_queue_flush_in_flight.as_deref() == Some(id)
                || self.queued_prompts.iter().any(|row| row.id == id) { return None; }
            (index, rows.get(index + 1).map(|row| row.id.clone()), QueueSavedEntry::Local(rows[index].clone()))
        } else {
            let index = self.queued_prompts.iter().position(|row| row.id == id)?;
            (index, self.queued_prompts.get(index + 1).map(|row| row.id.clone()), QueueSavedEntry::Server(self.queued_prompts[index].clone()))
        };
        let restore_id = if local { id.to_string() } else { promptId::newPromptId() };
        Some(QueueRecovery { session_id: sid.clone(), index, before_id, entry, restore_id, removed: false, edited_text: None })
    }

    pub fn send_queue_action(&mut self, session_id: String, kind: QueueActionKind, cx: &mut Context<Self>) {
        if self.queue_action_pending.is_some() { return; }
        self.queue_action_seq = self.queue_action_seq.wrapping_add(1);
        let request = QueueActionRequest { seq: self.queue_action_seq, session_id, kind };
        self.queue_action_pending = Some(request.clone());
        if self.client_root.submit_queue_action(request).is_err() {
            self.queue_action_pending = None;
            self.status = t(self.locale(), "warnings.operationFailedTitle").to_string();
        }
        cx.notify();
    }

    pub fn move_native_queue(&mut self, session_id: &str, local: bool, id: &str, delta: i32, cx: &mut Context<Self>) {
        if self.queue_action_pending.is_some() { return; }
        let Some(snapshot) = self.queue_snapshot(session_id, local, id) else { return; };
        if local {
            let rows = self.local_queue_by_session.get_mut(&snapshot.session_id).unwrap();
            let target = snapshot.index as i64 + delta as i64;
            if target < 0 || target >= rows.len() as i64 { return; }
            if rows.get(target as usize).is_some_and(|row| self.local_queue_flush_in_flight.as_deref() == Some(row.id.as_str())) { return; }
            rows.swap(snapshot.index, target as usize);
            self.local_queue_retry_at = None;
            self.resume_local_queue_if_idle(cx);
        } else {
            let target = snapshot.index as i64 + delta as i64;
            if target < 0 || target >= self.queued_prompts.len() as i64 { return; }
            let before_index = if delta < 0 { target as usize } else { target as usize + 1 };
            let before = self.queued_prompts.get(before_index).map(|row| row.id.clone());
            self.send_queue_action(snapshot.session_id, QueueActionKind::Move(id.to_string(), before), cx);
        }
        cx.notify();
    }

    pub fn remove_native_queue(&mut self, session_id: &str, local: bool, id: &str, cx: &mut Context<Self>) {
        if self.queue_action_pending.is_some() { return; }
        let Some(snapshot) = self.queue_snapshot(session_id, local, id) else { return; };
        if local {
            if self.remove_local_queue_entry(&snapshot.session_id, id) {
                self.removed_queue_backup = Some(snapshot);
                self.resume_local_queue_if_idle(cx);
            }
        } else {
            self.send_queue_action(snapshot.session_id.clone(), QueueActionKind::Remove(snapshot), cx);
        }
        cx.notify();
    }

    pub fn edit_native_queue(&mut self, session_id: &str, local: bool, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.queue_action_pending.is_some() || self.queue_editor.is_some() { return; }
        let Some(snapshot) = self.queue_snapshot(session_id, local, id) else { return; };
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8));
        input.update(cx, |state, cx| state.set_value(snapshot.text(), window, cx));
        let subscription = cx.subscribe(&input, |_, _, event, cx| { if matches!(event, InputEvent::Change) { cx.notify(); } });
        self.queue_editor = Some(QueueEditor { snapshot, input, _subscription: subscription });
        cx.notify();
    }

    pub fn save_native_queue_edit(&mut self, cx: &mut Context<Self>) {
        if self.queue_action_pending.is_some() { return; }
        let Some(editor) = &self.queue_editor else { return; };
        let snapshot = editor.snapshot.clone();
        if !snapshot.can_save(self.selected.as_deref(), self.local_queue_flush_in_flight.as_deref()) { return; }
        let text = editor.input.read(cx).value().to_string();
        if text.trim().is_empty() && matches!(&snapshot.entry, QueueSavedEntry::Local(row) if row.attachments.is_empty()) { return; }
        match &snapshot.entry {
            QueueSavedEntry::Local(saved) => {
                let wire = expand_inline_pills(&text, &saved.pills);
                let edited_snapshot = match super::usePromptPipeline::pipeline_snapshot_for_text(saved.snapshot.as_ref(), &wire) {
                    Ok(snapshot) => snapshot.map(|snapshot| snapshot.to_json()),
                    Err(error) => { self.status = error; cx.notify(); return; }
                };
                if let Some(row) = self.local_queue_by_session.get_mut(&snapshot.session_id).and_then(|rows| rows.iter_mut().find(|row| row.id == snapshot.id())) {
                    if row.text != text { row.id = promptId::newPromptId(); }
                    row.text = text;
                    row.snapshot = edited_snapshot;
                    row.flush_failures = 0;
                    self.queue_editor = None;
                    self.resume_local_queue_if_idle(cx);
                }
            }
            QueueSavedEntry::Server(_) => self.send_queue_action(snapshot.session_id.clone(), QueueActionKind::Replace(snapshot, text), cx),
        }
        cx.notify();
    }

    pub fn cancel_native_queue_edit(&mut self, cx: &mut Context<Self>) {
        if self.queue_action_pending.is_some() { return; }
        self.queue_editor = None;
        self.resume_local_queue_if_idle(cx);
        cx.notify();
    }

    pub fn native_queue_controls(&self, session_id: &str, local: bool, id: &str, index: usize, count: usize, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("queue:{session_id}:{local}:{id}");
        let mut controls = div().flex().gap_1().flex_none();
        for (delta, enabled, icon) in [(-1, index > 0, "kimi/chevron-up.svg"), (1, index + 1 < count, "kimi/chevron-down.svg")] {
            if !enabled { continue; }
            let sid = session_id.to_string();
            let id = id.to_string();
            controls = controls.child(div().id(SharedString::from(format!("{key}:move:{delta}"))).cursor_pointer().p_1()
                .child(svg().path(icon).size(px(12.)).text_color(th.muted))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.move_native_queue(&sid, local, &id, delta, cx);
                })));
        }
        let sid = session_id.to_string();
        let edit_id = id.to_string();
        controls = controls.child(div().id(SharedString::from(format!("{key}:edit"))).cursor_pointer().px_1().text_size(px(12.)).text_color(th.muted).child(t(self.locale(), "composer.queueEdit"))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| { cx.stop_propagation(); this.edit_native_queue(&sid, local, &edit_id, window, cx); })));
        if local || index == 0 {
            let sid = session_id.to_string();
            let steer_id = id.to_string();
            controls = controls.child(div().id(SharedString::from(format!("{key}:steer"))).cursor_pointer().px_1().text_size(px(12.)).text_color(th.muted).child(t(self.locale(), "composer.queueSteerMobile"))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(snapshot) = this.queue_snapshot(&sid, local, &steer_id) { this.send_queue_action(snapshot.session_id.clone(), QueueActionKind::Steer(snapshot), cx); }
                })));
        }
        let sid = session_id.to_string();
        let remove_id = id.to_string();
        controls.child(div().id(SharedString::from(format!("{key}:remove"))).cursor_pointer().px_1().text_size(px(12.)).text_color(th.muted).child(t(self.locale(), "composer.queueWithdraw"))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| { cx.stop_propagation(); this.remove_native_queue(&sid, local, &remove_id, cx); })))
            .into_any_element()
    }

    pub fn native_queue_content_el(&self, text: &str, content: &Value, th: Theme) -> AnyElement {
        let mut body = div().min_w_0().flex().flex_col().gap_1().text_color(th.text);
        if !text.is_empty() { body = body.child(div().text_size(px(14. * ui_font_scale_factor())).line_height(px(21.)).child(text.to_string())); }
        let attachments = queue_attachment_labels(content);
        if !attachments.is_empty() {
            body = body.child(div().flex().flex_wrap().gap_1().children(attachments.into_iter().map(|(name, kind)| {
                div().px_2().py_1().rounded(px(6.)).border_1().border_color(th.line).text_size(px(12.)).child(format!("{kind} {name}"))
            })));
        }
        body.into_any_element()
    }

    pub fn native_queue_editor_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.queue_editor.as_ref().filter(|editor| self.selected.as_deref() == Some(editor.snapshot.session_id.as_str()))?;
        Some(div().w_full().p_2().rounded(px(8.)).border_1().border_color(th.line).bg(th.bg).flex().flex_col().gap_2()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(Textarea::new(&editor.input).w_full())
            .child(match recovered_queue_body(&editor.snapshot, None) {
                Ok(body) => self.native_queue_content_el("", &body["content"], th),
                Err(error) => div().text_color(th.muted).child(error).into_any_element(),
            })
            .child(div().flex().gap_2()
                .child(div().id("queue-save-edit").px_2().py_1().rounded(px(6.)).text_size(px(12.)).text_color(th.accent).cursor_pointer().child(t(self.locale(), "commands.goal.queue.save"))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { cx.stop_propagation(); this.save_native_queue_edit(cx); })))
                .child(div().id("queue-cancel-edit").px_2().py_1().rounded(px(6.)).text_size(px(12.)).text_color(th.muted).cursor_pointer().child(t(self.locale(), "common.cancel"))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { cx.stop_propagation(); this.cancel_native_queue_edit(cx); }))))
            .into_any_element())
    }

    pub fn restore_native_queue(&mut self, session_id: &str, restore_id: &str, cx: &mut Context<Self>) {
        if self.queue_action_pending.is_some() { return; }
        let Some(snapshot) = self.removed_queue_backup.clone().filter(|snapshot| snapshot.session_id == session_id && snapshot.restore_id == restore_id) else { return; };
        if self.selected.as_deref() != Some(snapshot.session_id.as_str()) { return; }
        match &snapshot.entry {
            QueueSavedEntry::Local(row) => {
                let rows = self.local_queue_by_session.entry(snapshot.session_id.clone()).or_default();
                if !rows.iter().any(|entry| entry.id == row.id) {
                    let mut restored = row.clone();
                    restored.text = snapshot.text().to_string();
                    restored.flush_failures = 0;
                    rows.insert(snapshot.index.min(rows.len()), restored);
                }
                self.removed_queue_backup = None;
                self.resume_local_queue_if_idle(cx);
            }
            QueueSavedEntry::Server(_) => self.send_queue_action(snapshot.session_id.clone(), QueueActionKind::Restore(snapshot, None), cx),
        }
        cx.notify();
    }

    pub fn settle_queue_action(&mut self, reply: QueueActionReply, cx: &mut Context<Self>) {
        let Some(request) = take_queue_action(&mut self.queue_action_pending, &reply) else { return; };
        match &request.kind {
            QueueActionKind::Remove(snapshot) if reply.removed => {
                let mut recovery = snapshot.clone();
                recovery.removed = true;
                self.removed_queue_backup = Some(recovery);
                self.queue_editor = None;
            }
            QueueActionKind::Replace(snapshot, text) if !reply.submitted && reply.removed => {
                let recovery = snapshot.failed_attempt(Some(text), &reply);
                self.removed_queue_backup = Some(recovery.clone());
                if let Some(editor) = self.queue_editor.as_mut() { editor.snapshot = recovery; }
            }
            QueueActionKind::Restore(snapshot, edited) if !reply.submitted => {
                let recovery = snapshot.failed_attempt(edited.as_deref(), &reply);
                self.removed_queue_backup = Some(recovery.clone());
                if let Some(editor) = self.queue_editor.as_mut().filter(|editor| editor.snapshot.session_id == recovery.session_id && editor.snapshot.id() == recovery.id()) {
                    editor.snapshot = recovery;
                }
            }
            QueueActionKind::Restore(..) | QueueActionKind::Replace(..) if reply.submitted => {
                self.removed_queue_backup = None;
                self.queue_editor = None;
            }
            QueueActionKind::Steer(snapshot) if reply.submitted => {
                if matches!(snapshot.entry, QueueSavedEntry::Local(_)) { self.remove_local_queue_entry(&snapshot.session_id, snapshot.id()); }
            }
            QueueActionKind::Steer(snapshot) if reply.failed_prompt => {
                if let Some(row) = self.local_queue_by_session.get_mut(&snapshot.session_id).and_then(|rows| rows.iter_mut().find(|row| row.id == snapshot.id())) {
                    row.id = promptId::newPromptId();
                    if let Some(editor) = self.queue_editor.as_mut().filter(|editor| editor.snapshot.holds_local_head(&snapshot.session_id, snapshot.id())) {
                        editor.snapshot.entry = QueueSavedEntry::Local(row.clone());
                        editor.snapshot.restore_id = row.id.clone();
                    }
                }
            }
            _ => {}
        }
        if let Some((owner, rows)) = reply.rows {
            if self.session_events.accept(&owner, &BackendMsg::Queued(rows), self.selected.as_deref(), &self.view_agent) {
                self.queued_prompts = self.session_events.sessions.get(&reply.session_id)
                    .and_then(|state| state.queues.get("main")).cloned().unwrap_or_default();
            }
        }
        if let Some(error) = reply.error { self.push_operation_failure("queueAction", &error, Some(reply.session_id), None, Some(error.clone())); }
        self.resume_local_queue_if_idle(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod queue_action_tests {
    use super::*;
    use std::net::TcpListener;

    fn snapshot() -> QueueRecovery {
        let raw = json!({ "prompt_id": "old", "content": [
            {"type": "text", "text": "original 中文"},
            {"type": "image", "source": {"kind": "file", "file_id": "image-id"}, "name": "image.png"},
            {"type": "file", "file_id": "pdf-id", "name": "document.pdf", "media_type": "application/pdf", "size": 42}
        ], "skills": [{"name": "review", "args": "--strict"}], "metadata": {"composer": {"keep": true}}, "swarm_mode": true });
        let row = parse_queued_rows(&json!([raw])).remove(0);
        QueueRecovery { session_id: "session".into(), index: 1, before_id: Some("next".into()), entry: QueueSavedEntry::Server(row), restore_id: "restored".into(), removed: false, edited_text: None }
    }

    fn fixture(responses: Vec<Value>) -> (Http, std::thread::JoinHandle<Vec<(String, Value)>>) {
        fixture_with_hook(responses, |_| {})
    }

    fn fixture_with_hook(responses: Vec<Value>, mut before_response: impl FnMut(usize) + Send + 'static) -> (Http, std::thread::JoinHandle<Vec<(String, Value)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let http = Http { addr: listener.local_addr().unwrap().to_string(), token: Arc::new(std::sync::Mutex::new("fixture".into())), token_from_file: false, host_router: Default::default(), session_hosts: Default::default(), ws_hosts: Default::default() };
        let server = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for (index, response) in responses.into_iter().enumerate() {
                let start = std::time::Instant::now();
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(start.elapsed() < Duration::from_secs(5), "queue HTTP request missing");
                            std::thread::yield_now();
                        }
                        Err(error) => panic!("{error}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new(); reader.read_line(&mut first).unwrap();
                let mut length = 0;
                loop {
                    let mut line = String::new(); reader.read_line(&mut line).unwrap();
                    if line == "\r\n" { break; }
                    if let Some((key, value)) = line.split_once(':') {
                        if key.eq_ignore_ascii_case("content-length") { length = value.trim().parse().unwrap(); }
                    }
                }
                let mut body = vec![0; length]; reader.read_exact(&mut body).unwrap();
                requests.push((first.trim().to_string(), if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap() }));
                before_response(index);
                let bytes = if response.get("code").is_some() { response } else { json!({ "code": 0, "msg": "", "data": response }) }.to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", bytes.len(), bytes).unwrap();
            }
            requests
        });
        (http, server)
    }

    #[core::prelude::v1::test]
    fn queue_restore_and_edit_keep_files_skills_and_metadata() {
        let saved = snapshot();
        let body = recovered_queue_body(&saved, None).unwrap();
        let QueueSavedEntry::Server(row) = &saved.entry else { unreachable!() };
        assert_eq!(body["content"], row.raw["content"]);
        assert_eq!(body["metadata"], row.raw["metadata"]);
        assert_eq!(body["skills"], row.raw["skills"]);
        assert_eq!(body["prompt_id"], "restored");
        let changed = recovered_queue_body(&saved, Some("edited")).unwrap();
        assert_eq!(changed["content"][0]["text"], "edited");
        assert_eq!(changed["content"][1], body["content"][1]);
        assert_eq!(changed["content"][2], body["content"][2]);
    }

    #[core::prelude::v1::test]
    fn queue_move_and_abort_use_real_queue_endpoints() {
        let (http, server) = fixture(vec![json!({}), json!({"queued": []}), json!({"aborted": true}), json!({"queued": []})]);
        let moved = execute_queue_action(&http, &QueueActionRequest { seq: 1, session_id: "session".into(), kind: QueueActionKind::Move("old".into(), Some("next".into())) });
        assert!(moved.error.is_none());
        let removed = execute_queue_action(&http, &QueueActionRequest { seq: 2, session_id: "session".into(), kind: QueueActionKind::Remove(snapshot()) });
        assert!(removed.removed);
        assert!(!removed.submitted);
        let requests = server.join().unwrap();
        assert_eq!(requests[0].0, "POST /api/v1/sessions/session/agents/main/queue/old:move HTTP/1.1");
        assert_eq!(requests[0].1["before_prompt_id"], "next");
        assert_eq!(requests[2].0, "POST /api/v1/sessions/session/agents/main/queue/old:abort HTTP/1.1");
    }

    #[core::prelude::v1::test]
    fn queue_restore_resubmits_content_then_restores_server_position() {
        let saved = snapshot();
        let queue = json!({"queued": [{"prompt_id": "next", "content": [{"type": "text", "text": "next"}]}, {"prompt_id": "restored", "content": [{"type": "text", "text": "original"}]}]});
        let (http, server) = fixture(vec![json!({"status": "queued"}), queue.clone(), json!({}), queue]);
        let restored = execute_queue_action(&http, &QueueActionRequest { seq: 3, session_id: "session".into(), kind: QueueActionKind::Restore(saved.clone(), None) });
        assert!(restored.submitted);
        assert!(restored.error.is_none(), "{:?}", restored.error);
        let requests = server.join().unwrap();
        assert_eq!(requests[0].0, "PUT /api/v1/sessions/session/prompts/restored HTTP/1.1");
        let mut expected = recovered_queue_body(&saved, None).unwrap();
        expected.as_object_mut().unwrap().remove("prompt_id"); expected["delivery"] = json!("queue");
        assert_eq!(requests[0].1, expected);
        assert_eq!(requests[2].0, "POST /api/v1/sessions/session/agents/main/queue/restored:move HTTP/1.1");
        assert_eq!(requests[2].1["before_prompt_id"], "next");
    }

    #[core::prelude::v1::test]
    fn queue_replace_preserves_recovery_if_submit_is_rejected() {
        let (http, server) = fixture(vec![json!({"aborted": true}), json!({"status": "failed"}), json!({"queued": []})]);
        let result = execute_queue_action(&http, &QueueActionRequest { seq: 4, session_id: "session".into(), kind: QueueActionKind::Replace(snapshot(), "edited".into()) });
        assert!(result.removed);
        assert!(!result.submitted);
        assert!(result.error.is_some());
        assert_eq!(server.join().unwrap().len(), 3);
    }

    #[core::prelude::v1::test]
    fn queue_abort_failure_cannot_create_a_recovery_or_submit() {
        let (http, server) = fixture(vec![json!({"aborted": false}), json!({"queued": []})]);
        let result = execute_queue_action(&http, &QueueActionRequest { seq: 5, session_id: "session".into(), kind: QueueActionKind::Replace(snapshot(), "edited".into()) });
        assert!(!result.removed);
        assert!(!result.submitted);
        assert!(result.error.is_some());
        assert_eq!(server.join().unwrap().len(), 2);
    }

    #[core::prelude::v1::test]
    fn queue_replace_retry_keeps_edit_and_skips_a_second_abort() {
        let saved = snapshot();
        let (http, server) = fixture(vec![
            json!({"aborted": true}), json!({"status": "failed"}), json!({"queued": []}),
            json!({"status": "queued"}), json!({"queued": []}), json!({"queued": []}),
        ]);
        let rejected = execute_queue_action(&http, &QueueActionRequest { seq: 10, session_id: "session".into(), kind: QueueActionKind::Replace(saved.clone(), "edited 中文".into()) });
        let recovery = saved.failed_attempt(Some("edited 中文"), &rejected);
        assert!(recovery.removed);
        assert!(rejected.failed_prompt);
        assert_ne!(recovery.restore_id, saved.restore_id);
        assert_eq!(recovery.text(), "edited 中文");
        let result = execute_queue_action(&http, &QueueActionRequest { seq: 11, session_id: "session".into(), kind: QueueActionKind::Replace(recovery.clone(), recovery.text().into()) });
        assert!(result.submitted, "{:?}", result.error);
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 6);
        assert_eq!(requests[3].0, format!("PUT /api/v1/sessions/session/prompts/{} HTTP/1.1", recovery.restore_id));
        let mut expected = recovered_queue_body(&recovery, None).unwrap();
        expected.as_object_mut().unwrap().remove("prompt_id"); expected["delivery"] = json!("queue");
        assert_eq!(requests[3].1, expected);
        assert_eq!(requests[3].1["content"][0]["text"], "edited 中文");
        assert_eq!(requests[3].1["content"][2]["file_id"], "pdf-id");
        assert_eq!(requests.iter().filter(|(path, _)| path.contains(":abort")).count(), 1);
    }

    #[core::prelude::v1::test]
    fn queue_restore_after_request_error_keeps_identity_and_edited_text() {
        let saved = snapshot();
        let (http, server) = fixture(vec![
            json!({"aborted": true}), json!({"code": 40001, "msg": "request rejected", "data": null}), json!({"queued": []}),
            json!({"status": "queued"}), json!({"queued": []}), json!({"queued": []}),
        ]);
        let rejected = execute_queue_action(&http, &QueueActionRequest { seq: 20, session_id: "session".into(), kind: QueueActionKind::Replace(saved.clone(), "retained edit".into()) });
        assert!(rejected.removed);
        assert!(!rejected.failed_prompt);
        let recovery = saved.failed_attempt(Some("retained edit"), &rejected);
        assert_eq!(recovery.restore_id, saved.restore_id);
        let restored = execute_queue_action(&http, &QueueActionRequest { seq: 21, session_id: "session".into(), kind: QueueActionKind::Restore(recovery, None) });
        assert!(restored.submitted, "{:?}", restored.error);
        let requests = server.join().unwrap();
        assert_eq!(requests[1].1, requests[3].1);
        assert_eq!(requests[3].1["content"][0]["text"], "retained edit");
        assert_eq!(requests.iter().filter(|(path, _)| path.contains(":abort")).count(), 1);
    }

    #[core::prelude::v1::test]
    fn queue_action_settles_even_when_a_live_frame_invalidates_its_final_read() {
        let sid = "queue-action-read-race";
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (http, server) = fixture_with_hook(vec![json!({}), json!({"queued": [{"prompt_id": "old", "content": [{"type": "text", "text": "old"}]}]})], move |index| {
            if index == 1 {
                started_tx.send(()).unwrap();
                release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            }
        });
        let request = QueueActionRequest { seq: 30, session_id: sid.into(), kind: QueueActionKind::Move("old".into(), None) };
        let mut pending = Some(request.clone());
        let action = std::thread::spawn(move || execute_queue_action(&http, &request));
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let live = json!({"type": "queue", "session_id": sid, "agent_id": "main", "inputs": [{"prompt_id": "new", "content": [{"type": "text", "text": "new"}], "client_metadata": {"source": "live"}}]});
        fanout_pending_apply(&live, sid);
        let mut store = SessionEventStore::default();
        let owner = SessionMessageOwner::new(sid, "main");
        assert!(store.accept(&owner, &BackendMsg::WsFrame(live), Some(sid), "main"));
        release_tx.send(()).unwrap();
        let reply = action.join().unwrap();
        assert!(reply.error.is_none());
        assert!(take_queue_action(&mut pending, &reply).is_some());
        assert!(pending.is_none());
        let (stale, rows) = reply.rows.unwrap();
        assert!(!store.accept(&stale, &BackendMsg::Queued(rows), Some(sid), "main"));
        assert_eq!(store.sessions[sid].queues["main"][0].id, "new");
        assert_eq!(store.sessions[sid].queues["main"][0].raw["metadata"]["source"], "live");
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn queue_merge_preserves_wire_skills_and_metadata_only_for_the_same_prompt() {
        let sid = "queue-merge-fields";
        let owner = SessionMessageOwner::new(sid, "main");
        let mut store = SessionEventStore::default();
        let live = json!({"type": "queue", "agent_id": "main", "inputs": [{"prompt_id": "old", "content": [{"type": "text", "text": "wire"}], "client_metadata": {"composer": {"version": 1}}, "skills": [{"name": "review", "path": "/skills/review", "args": "--strict"}]}]});
        store.accept(&owner, &BackendMsg::WsFrame(live), Some(sid), "main");
        let rest = parse_queued_rows(&json!([{"prompt_id": "old", "content": [{"type": "file", "file_id": "pdf-id", "name": "document.pdf"}]}]));
        store.accept(&owner, &BackendMsg::Queued(rest), Some(sid), "main");
        let merged = &store.sessions[sid].queues["main"][0];
        assert_eq!(merged.raw["metadata"]["composer"]["version"], 1);
        assert_eq!(merged.raw["skills"][0]["args"], "--strict");
        assert!(merged.text.is_empty());
        let cleared = parse_queued_rows(&json!([{"prompt_id": "old", "content": [{"type": "text", "text": "updated"}], "skills": [], "metadata": {}}]));
        let cleared = merge_queued_rows(std::slice::from_ref(merged), &cleared);
        assert_eq!(cleared[0].raw["skills"], json!([]));
        assert_eq!(cleared[0].raw["metadata"], json!({}));
        let other = parse_queued_rows(&json!([{"prompt_id": "other", "content": [{"type": "text", "text": "wire"}]}]));
        let replaced = merge_queued_rows(std::slice::from_ref(merged), &other);
        assert_eq!(replaced.len(), 1);
        assert!(replaced[0].raw.get("skills").is_none());
        assert!(replaced[0].raw.get("metadata").is_none());
    }

    fn local_entry(id: &str) -> LocalQueuedPrompt {
        LocalQueuedPrompt {
            id: id.into(), text: String::new(),
            attachments: vec![UploadedFile { id: "pdf-id".into(), name: "document.pdf".into(), media_type: "application/pdf".into(), size: 42,
                origin: AttachmentOrigin { session_id: Some("session".into()), workspace_root: String::new(), host_id: None, channel: "main".into(), generation: 0 } }],
            skills: vec![("review".into(), "/skills/review".into(), "--strict".into())], pills: vec![], snapshot: None, swarm: false, tower: false,
            enqueued_at: std::time::Instant::now(), optimistic_line: None, flush_failures: 0,
        }
    }

    #[core::prelude::v1::test]
    fn local_queue_editor_holds_only_its_head_and_attachments_remain_visible() {
        let row = local_entry("local-first");
        let mut editor = snapshot();
        editor.entry = QueueSavedEntry::Local(row.clone());
        assert!(!local_queue_head_can_flush(&row, "session", Some(&editor)));
        assert!(!editor.can_save(Some("session"), Some("local-first")));
        assert!(!editor.can_save(Some("other"), None));
        assert!(editor.can_save(Some("session"), Some("local-second")));
        assert!(editor.can_save(Some("session"), None));
        assert!(local_queue_head_can_flush(&row, "other", Some(&editor)));
        assert!(local_queue_head_can_flush(&local_entry("local-second"), "session", Some(&editor)));
        assert!(local_queue_head_can_flush(&row, "session", None));
        let mut exhausted = row.clone();
        exhausted.flush_failures = MAX_LOCAL_QUEUE_FLUSH_FAILURES;
        assert!(!local_queue_head_can_flush(&exhausted, "session", None));
        let body = recovered_queue_body(&editor, None).unwrap();
        assert_eq!(body["content"][0]["type"], "file");
        assert_eq!(body["skills"][0]["args"], "--strict");
        assert_eq!(queue_attachment_labels(&body["content"]), vec![("document.pdf".into(), "▤")]);
        let mut server = parse_queued_rows(&json!([{"prompt_id": "local-first", "content": body["content"]}]));
        assert_eq!(visible_local_queue_rows(&[row.clone(), local_entry("same-content-different-id")], &server).len(), 1);
        server.clear();
        assert_eq!(visible_local_queue_rows(&[row], &server).len(), 1);
    }

    #[core::prelude::v1::test]
    fn local_queue_flush_uses_the_entry_identity_and_reports_definitive_failure() {
        let (http, server) = fixture(vec![json!({"status": "failed"})]);
        let (tx, rx) = std::sync::mpsc::channel();
        submit_prompt_for_queue_flush(&http, "session", "queued text", &[], &[], false, false, &tx, "stable-entry");
        let requests = server.join().unwrap();
        assert_eq!(requests[0].1["prompt_id"], "stable-entry");
        let messages: Vec<_> = rx.try_iter().collect();
        assert!(messages.iter().any(|message| matches!(message, BackendMsg::LocalQueueFlushSettled(entry, sid, false, _, true) if entry == "stable-entry" && sid == "session")));
    }

    #[core::prelude::v1::test]
    fn queue_ui_locale_keys_resolve_in_both_languages() {
        for locale in [Locale::En, Locale::Zh] {
            for key in ["commands.goal.queue.save", "common.cancel", "composer.queueEdit", "composer.queueWithdraw", "composer.queueRestore", "composer.queueSteerMobile", "warnings.operationFailedTitle"] { assert_ne!(t(locale, key), key); }
        }
    }
}
