use crate::adapter::registry::AdapterRegistry;
use crate::adapter::AdapterManifest;
use crate::backend::{EdgeBackend, EdgeCoProcessorBackend};
use crate::scheduler::Scheduler;
use crate::types::{
    DecideRequest, DecideResponse, DecisionQuestion, DistillRequest, EngineError, HealthResponse,
    LabelRequest, ReconcileRequest, ReviewRequest, ShortEditRequest, SidecarState, TaskSlot,
    ThoughtEditRequest,
};
use crate::vision::{
    elapsed_ms, extract_ocr_text, load_image_bytes, sha256_hex, VisionCache, VisionDigestBody,
    VisionDigestRequest, VisionDigestResponse,
};
use std::time::Instant;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Clone)]
pub struct AppState {
    pub backend: EdgeBackend,
    pub scheduler: Scheduler,
    pub registry: Arc<RwLock<AdapterRegistry>>,
    pub vision_cache: Arc<VisionCache>,
}

#[derive(Debug)]
struct ApiError(EngineError);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            EngineError::InvalidRequest(_) | EngineError::Ungrounded(_) => StatusCode::BAD_REQUEST,
            EngineError::Adapter(_) => StatusCode::CONFLICT,
            EngineError::QueueFull(_) => StatusCode::TOO_MANY_REQUESTS,
            _ => StatusCode::BAD_GATEWAY,
        };
        (status, Json(json!({ "error": self.0.to_string() }))).into_response()
    }
}

impl From<EngineError> for ApiError {
    fn from(value: EngineError) -> Self {
        Self(value)
    }
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/decide", post(decide))
        .route("/v1/edit/short", post(edit_short))
        .route("/v1/memory/label", post(memory_label))
        .route("/v1/memory/distill", post(memory_distill))
        .route("/v1/memory/reconcile", post(memory_reconcile))
        .route("/v1/review/check", post(review_check))
        .route("/v1/thought/edit", post(thought_edit))
        .route("/v1/vision/digest", post(vision_digest))
        .route("/v1/adapters", get(list_adapters).post(update_adapters))
        .route("/v1/unload", post(unload))
        .with_state(state)
}

async fn health(State(st): State<AppState>) -> Json<HealthResponse> {
    let reg = st.registry.read().await;
    let upstream_running = st.backend.upstream_running().await;
    Json(HealthResponse {
        status: "ok".to_string(),
        state: st.scheduler.effective_state(upstream_running).await,
        model: st.backend.model_name().to_string(),
        upstream_url: st.backend.upstream_url().to_string(),
        managed: st.backend.is_managed(),
        upstream_running,
        upstream_pid: st.backend.upstream_pid().await,
        dspark_enabled: st.backend.dspark_enabled(),
        queue_depth: st.scheduler.queue_depth(),
        queue_capacity: st.scheduler.queue_capacity(),
        active_adapters: reg.active_summary(),
        temperature_scale: st.backend.temperature_scale(),
    })
}

async fn decide(
    State(st): State<AppState>,
    Json(req): Json<DecideRequest>,
) -> Result<Json<DecideResponse>, ApiError> {
    tracing::info!(slot = ?req.slot, questions = req.questions.len(), "route /v1/decide");
    let _guard = st.scheduler.acquire_slot().await?;
    let _sess = st.scheduler.acquire_session(req.session_id.as_deref()).await;
    let _busy = st.scheduler.begin_busy().await;
    let res = st
        .backend
        .decide(&req.slot, &req.state, &req.questions)
        .await;
    match res {
        Ok(answers) => Ok(Json(DecideResponse {
            answers,
            model: st.backend.model_name().to_string(),
            temperature_scale: st.backend.temperature_scale(),
        })),
        Err(err) => {
            st.scheduler
                .append_dead_letter("decide", &err.to_string())
                .await;
            Err(err.into())
        }
    }
}

async fn edit_short(
    State(st): State<AppState>,
    Json(req): Json<ShortEditRequest>,
) -> Result<Json<Value>, ApiError> {
    tracing::info!(slot = ?req.slot, schema = ?req.schema_name, "route /v1/edit/short");
    let _guard = st.scheduler.acquire_slot().await?;
    let _sess = st.scheduler.acquire_session(req.session_id.as_deref()).await;
    let _busy = st.scheduler.begin_busy().await;
    let res = st.backend.edit_short(&req.slot, &req).await;
    match res {
        Ok(out) => Ok(Json(json!(out))),
        Err(err) => {
            st.scheduler
                .append_dead_letter("edit_short", &err.to_string())
                .await;
            Err(err.into())
        }
    }
}

async fn memory_label(
    State(st): State<AppState>,
    Json(req): Json<LabelRequest>,
) -> Result<Json<Value>, ApiError> {
    tracing::info!("route /v1/memory/label");
    let _guard = st.scheduler.acquire_slot().await?;
    let _busy = st.scheduler.begin_busy().await;
    let schema = json!({
        "type": "object",
        "properties": { "label": { "type": "string" } },
        "required": ["label"],
        "additionalProperties": false
    });
    let edit_req = ShortEditRequest {
        slot: TaskSlot::Memory,
        system: "Produce a concise 2-5 word concept label in JSON.".into(),
        state: req.texts.join("\n"),
        prompt: "Return {\"label\": \"...\"}.".into(),
        schema,
        schema_name: Some("concept_label".into()),
        allowed_source_refs: None,
        max_tokens: Some(48),
        temperature: Some(0.0),
        session_id: None,
    };
    let out = st.backend.edit_short(&TaskSlot::Memory, &edit_req).await?;
    Ok(Json(json!(out)))
}

async fn memory_distill(
    State(st): State<AppState>,
    Json(req): Json<DistillRequest>,
) -> Result<Json<Value>, ApiError> {
    tracing::info!("route /v1/memory/distill");
    let _guard = st.scheduler.acquire_slot().await?;
    let _busy = st.scheduler.begin_busy().await;
    let schema = json!({
        "type": "object",
        "properties": {
            "verifiedChanges": { "type": "array", "items": { "type": "string" } },
            "eliminatedHypotheses": { "type": "array", "items": { "type": "string" } },
            "establishedConstraints": { "type": "array", "items": { "type": "string" } },
            "openFacts": { "type": "array", "items": { "type": "string" } },
            "sourceRefs": { "type": "array", "items": { "type": "string" } }
        },
        "required": ["verifiedChanges", "eliminatedHypotheses", "establishedConstraints", "openFacts", "sourceRefs"],
        "additionalProperties": false
    });
    let edit_req = ShortEditRequest {
        slot: TaskSlot::Memory,
        system: "Distill verified session receipts into a compact grounded FactCard JSON.".into(),
        state: req.state,
        prompt: format!(
            "Cite ONLY allowed sourceRefs: {}",
            serde_json::to_string(&req.allowed_source_refs).unwrap_or_default()
        ),
        schema,
        schema_name: Some("fact_card".into()),
        allowed_source_refs: Some(req.allowed_source_refs),
        max_tokens: Some(512),
        temperature: Some(0.0),
        session_id: None,
    };
    let out = st.backend.edit_short(&TaskSlot::Memory, &edit_req).await?;
    Ok(Json(json!(out)))
}

async fn memory_reconcile(
    State(st): State<AppState>,
    Json(req): Json<ReconcileRequest>,
) -> Result<Json<Value>, ApiError> {
    tracing::info!("route /v1/memory/reconcile");
    let _guard = st.scheduler.acquire_slot().await?;
    let _busy = st.scheduler.begin_busy().await;
    let state_text = format!(
        "Existing atom: {}\nCandidate atom: {}",
        req.existing_atom, req.candidate_atom
    );
    let answers = st
        .backend
        .decide(
            &TaskSlot::Memory,
            &state_text,
            &[DecisionQuestion::Choice {
                id: "reconcile".into(),
                prompt: "What lifecycle action applies to the existing atom?".into(),
                options: vec![
                    "keep both unchanged".into(),
                    "merge duplicate atoms".into(),
                    "evict obsolete atom".into(),
                    "supersede old atom with candidate".into(),
                ],
            }],
        )
        .await?;
    let action_idx = answers.first().and_then(|a| a.selected).unwrap_or(0);
    let action = ["keep", "merge", "evict", "supersede"]
        .get(action_idx)
        .copied()
        .unwrap_or("keep");
    let proposal = if action == "merge" || action == "supersede" {
        let schema = json!({
            "type": "object",
            "properties": {
                "action": { "type": "string", "enum": ["merge", "supersede"] },
                "mergedText": { "type": "string" },
                "sourceRefs": { "type": "array", "items": { "type": "string" } }
            },
            "required": ["action", "mergedText", "sourceRefs"],
            "additionalProperties": false
        });
        let edit_req = ShortEditRequest {
            slot: TaskSlot::Memory,
            system: "Emit a concise grounded memory merge/supersede proposal JSON.".into(),
            state: state_text,
            prompt: format!("Action: {action}."),
            schema,
            schema_name: Some("reconcile_proposal".into()),
            allowed_source_refs: req.allowed_source_refs,
            max_tokens: Some(160),
            temperature: Some(0.0),
            session_id: None,
        };
        Some(st.backend.edit_short(&TaskSlot::Memory, &edit_req).await?)
    } else {
        None
    };
    Ok(Json(json!({
        "action": action,
        "decision": answers.first(),
        "proposal": proposal
    })))
}

async fn review_check(
    State(st): State<AppState>,
    Json(req): Json<ReviewRequest>,
) -> Result<Json<Value>, ApiError> {
    tracing::info!("route /v1/review/check");
    let _guard = st.scheduler.acquire_slot().await?;
    let _busy = st.scheduler.begin_busy().await;
    let gate = st
        .backend
        .decide(
            &TaskSlot::MicroReview,
            &req.diff,
            &[DecisionQuestion::Noul {
                id: "risk_gate".into(),
                prompt: "Does this diff contain a defect, rule violation, or failing check?".into(),
                false_label: None,
                true_label: None,
            }],
        )
        .await?;
    if let Some(first) = gate.first() {
        if first.selected == Some(0) && first.confidence >= 0.85 {
            return Ok(Json(json!({
                "gate": first,
                "review": {
                    "value": {
                        "severity": "ok",
                        "summary": "No defect detected by risk gate.",
                        "fix": "",
                        "sourceRefs": req.allowed_source_refs
                    },
                    "verifiedSourceRefs": req.allowed_source_refs,
                    "rejectedSourceRefs": []
                },
                "skippedModeB": true
            })));
        }
    }
    let schema = json!({
        "type": "object",
        "properties": {
            "severity": { "type": "string", "enum": ["ok", "warn", "error"] },
            "summary": { "type": "string" },
            "fix": { "type": "string" },
            "sourceRefs": { "type": "array", "items": { "type": "string" } }
        },
        "required": ["severity", "summary", "fix", "sourceRefs"],
        "additionalProperties": false
    });
    let edit_req = ShortEditRequest {
        slot: TaskSlot::MicroReview,
        system: "Concise code reviewer. Return JSON only. If receipt exit=0 and no defect exists, severity='ok'. If receipt exit=1 or a real defect/rule violation exists, severity='error'.".into(),
        state: req.diff,
        prompt: format!(
            "Allowed sourceRefs: {}",
            serde_json::to_string(&req.allowed_source_refs).unwrap_or_default()
        ),
        schema,
        schema_name: Some("micro_review".into()),
        allowed_source_refs: Some(req.allowed_source_refs),
        max_tokens: Some(160),
        temperature: Some(0.0),
        session_id: None,
    };
    let review = st
        .backend
        .edit_short(&TaskSlot::MicroReview, &edit_req)
        .await?;
    Ok(Json(json!({
        "gate": gate.first(),
        "review": review
    })))
}

async fn thought_edit(
    State(st): State<AppState>,
    Json(req): Json<ThoughtEditRequest>,
) -> Result<Json<Value>, ApiError> {
    tracing::info!("route /v1/thought/edit");
    let _guard = st.scheduler.acquire_slot().await?;
    let _busy = st.scheduler.begin_busy().await;
    let schema = json!({
        "type": "object",
        "properties": {
            "loop_or_drift": { "type": "boolean" },
            "redirect": { "type": "string" }
        },
        "required": ["loop_or_drift", "redirect"],
        "additionalProperties": false
    });
    let edit_req = ShortEditRequest {
        slot: TaskSlot::ThoughtEdit,
        system: "Detect looping, repeated failures, rule violations, or drift vs healthy progress. Return JSON only.".into(),
        state: req.trace,
        prompt: "Provide a concise 1-sentence redirect.".into(),
        schema,
        schema_name: Some("thought_edit".into()),
        allowed_source_refs: None,
        max_tokens: Some(100),
        temperature: Some(0.0),
        session_id: None,
    };
    let out = st
        .backend
        .edit_short(&TaskSlot::ThoughtEdit, &edit_req)
        .await?;
    Ok(Json(json!(out)))
}

async fn vision_digest(
    State(st): State<AppState>,
    Json(req): Json<VisionDigestRequest>,
) -> Result<Json<VisionDigestResponse>, ApiError> {
    tracing::info!("route /v1/vision/digest");
    let t0 = Instant::now();
    let _guard = st.scheduler.acquire_slot().await?;
    let _busy = st.scheduler.begin_busy().await;
    let bytes = load_image_bytes(&req).await?;
    let sha = sha256_hex(&bytes);
    if let Some((ocr_text, digest)) = st.vision_cache.get(&sha).await {
        return Ok(Json(VisionDigestResponse {
            sha256: sha,
            cache_hit: true,
            ocr_text,
            digest,
            elapsed_ms: elapsed_ms(t0),
        }));
    }
    let ocr_text = extract_ocr_text(bytes).await?;
    let schema = json!({
        "type": "object",
        "properties": {
            "errorText": { "type": "string" },
            "uiElements": { "type": "array", "items": { "type": "string" } },
            "status": { "type": "string", "enum": ["ok", "warn", "error", "unknown"] },
            "paths": { "type": "array", "items": { "type": "string" } },
            "summary": { "type": "string" }
        },
        "required": ["errorText", "uiElements", "status", "paths", "summary"],
        "additionalProperties": false
    });
    let edit_req = ShortEditRequest {
        slot: TaskSlot::Memory,
        system: "Fix minor OCR spacing/punctuation noise from a UI/terminal screenshot and extract a grounded JSON digest. Never invent text or paths not implied by the OCR.".into(),
        state: ocr_text.clone(),
        prompt: "Return JSON with errorText, uiElements, status, paths, and summary.".into(),
        schema,
        schema_name: Some("vision_digest".into()),
        allowed_source_refs: None,
        max_tokens: Some(256),
        temperature: Some(0.0),
        session_id: None,
    };
    let out = st.backend.edit_short(&TaskSlot::Memory, &edit_req).await?;
    let digest: VisionDigestBody = serde_json::from_value(out.value).map_err(EngineError::Serde)?;
    let _ = st.vision_cache.put(&sha, &ocr_text, &digest).await;
    Ok(Json(VisionDigestResponse {
        sha256: sha,
        cache_hit: false,
        ocr_text,
        digest,
        elapsed_ms: elapsed_ms(t0),
    }))
}

async fn list_adapters(State(st): State<AppState>) -> Json<Value> {
    let reg = st.registry.read().await;
    Json(json!({
        "slots": reg.list(),
        "active": reg.active_summary()
    }))
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AdapterUpdate {
    Activate {
        slot: String,
        manifest: AdapterManifest,
        #[serde(default)]
        upstream_id: Option<usize>,
        #[serde(default = "default_scale")]
        scale: f32,
    },
    Rollback {
        slot: String,
    },
    Clear {
        slot: String,
    },
    ResetUpstream,
}

fn default_scale() -> f32 {
    1.0
}

async fn update_adapters(
    State(st): State<AppState>,
    Json(update): Json<AdapterUpdate>,
) -> Result<Json<Value>, ApiError> {
    st.scheduler.set_state(SidecarState::HotSwapping).await;
    let res = match update {
        AdapterUpdate::Activate {
            slot,
            mut manifest,
            upstream_id,
            scale,
        } => {
            let resolved_id = upstream_id.or(manifest.upstream_id);
            manifest.upstream_id = resolved_id;
            manifest.scale = scale.to_string();
            let mut reg = st.registry.write().await;
            reg.activate(&slot, manifest)?;
            let stack = reg.active_stack();
            drop(reg);
            if st.backend.uses_manifest_stack() {
                st.backend.apply_adapter_stack(&stack).await?;
            } else if let Some(id) = resolved_id {
                st.backend.apply_lora_adapter(id, scale).await?;
            }
            let reg = st.registry.read().await;
            Ok(json!({ "active": reg.active_summary() }))
        }
        AdapterUpdate::Rollback { slot } => {
            let mut reg = st.registry.write().await;
            let prev = reg.rollback(&slot)?;
            let stack = reg.active_stack();
            drop(reg);
            let mut upstream_reapplied = false;
            if st.backend.uses_manifest_stack() {
                st.backend.apply_adapter_stack(&stack).await?;
                upstream_reapplied = !stack.is_empty();
            } else {
                st.backend.reset_lora_adapters().await?;
                if let Some(ref m) = prev {
                    if let Some(id) = m.upstream_id {
                        if let Ok(scale) = m.scale.parse::<f32>() {
                            if scale.is_finite() && scale >= 0.0 {
                                st.backend.apply_lora_adapter(id, scale).await?;
                                upstream_reapplied = true;
                            }
                        }
                    }
                }
            }
            Ok(json!({
                "slot": slot,
                "active": prev,
                "upstreamReset": true,
                "upstreamReapplied": upstream_reapplied
            }))
        }
        AdapterUpdate::Clear { slot } => {
            let mut reg = st.registry.write().await;
            reg.clear(&slot);
            let stack = reg.active_stack();
            drop(reg);
            if st.backend.uses_manifest_stack() {
                st.backend.apply_adapter_stack(&stack).await?;
            } else {
                let _ = st.backend.reset_lora_adapters().await;
            }
            Ok(json!({ "slot": slot, "cleared": true, "upstreamReset": true }))
        }
        AdapterUpdate::ResetUpstream => {
            st.backend.reset_lora_adapters().await?;
            Ok(json!({ "reset": true }))
        }
    };
    let next_state = if st.backend.upstream_running().await {
        SidecarState::Idle
    } else {
        SidecarState::Unloaded
    };
    st.scheduler.set_state(next_state).await;
    res.map(Json)
}

async fn unload(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let managed = st.backend.is_managed();
    st.backend.unload().await?;
    st.scheduler.set_state(SidecarState::Unloaded).await;
    Ok(Json(json!({
        "state": "Unloaded",
        "managedProcessStopped": managed
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{LlamaServerBackend, LlamaServerConfig};
    use crate::scheduler::{Scheduler, DEFAULT_QUEUE_CAPACITY};
    use crate::vision::{VisionCache, DEFAULT_VISION_CACHE_MAX_BYTES};
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::Duration;

    #[tokio::test]
    async fn rollback_resets_and_reapplies_previous_upstream_adapter() {
        let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let log_get = log.clone();
        let log_post = log.clone();
        let upstream = Router::new().route(
            "/lora-adapters",
            get(move || {
                let lg = log_get.clone();
                async move {
                    lg.lock().unwrap().push("GET".into());
                    Json(json!([{ "id": 1, "scale": 0.0 }, { "id": 2, "scale": 1.0 }]))
                }
            })
            .post(move |Json(body): Json<Value>| {
                let lg = log_post.clone();
                async move {
                    lg.lock().unwrap().push(format!("POST:{body}"));
                    Json(json!({ "ok": true }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, upstream).await;
        });

        let backend = LlamaServerBackend::new(
            LlamaServerConfig {
                upstream_url: format!("http://{addr}"),
                model_name: "spark-test".into(),
                dspark_enabled: false,
                decide_timeout: Duration::from_secs(2),
                edit_timeout: Duration::from_secs(2),
                temperature_scale: 1.0,
                debias_noul: true,
            },
            None,
        )
        .unwrap();
        let state = AppState {
            backend: backend.into(),
            scheduler: Scheduler::new(DEFAULT_QUEUE_CAPACITY, PathBuf::from("unused-dl.jsonl")),
            registry: Arc::new(RwLock::new(AdapterRegistry::new("base".into(), "tok".into(), 1))),
            vision_cache: Arc::new(VisionCache::new(
                std::env::temp_dir().join("unused-vcache"),
                DEFAULT_VISION_CACHE_MAX_BYTES,
            )),
        };

        let mk_manifest = |ver: &str| AdapterManifest {
            slot: "memory".into(),
            version: ver.into(),
            path: format!("{ver}.gguf"),
            base_model_sha256: "base".into(),
            tokenizer_sha256: "tok".into(),
            schema_version: 1,
            tier: crate::adapter::AdapterTier::Task,
            language: None,
            active_vocab: None,
            temperature_scale: "1.0".into(),
            upstream_id: None,
            scale: "1.0".into(),
        };
        let _ = update_adapters(
            State(state.clone()),
            Json(AdapterUpdate::Activate {
                slot: "memory".into(),
                manifest: mk_manifest("v1"),
                upstream_id: Some(1),
                scale: 0.75,
            }),
        )
        .await
        .unwrap();
        let _ = update_adapters(
            State(state.clone()),
            Json(AdapterUpdate::Activate {
                slot: "memory".into(),
                manifest: mk_manifest("v2"),
                upstream_id: Some(2),
                scale: 1.0,
            }),
        )
        .await
        .unwrap();
        let Json(rb) = update_adapters(
            State(state.clone()),
            Json(AdapterUpdate::Rollback {
                slot: "memory".into(),
            }),
        )
        .await
        .unwrap();

        srv.abort();
        assert_eq!(rb["upstreamReset"], json!(true));
        assert_eq!(rb["upstreamReapplied"], json!(true));
        assert_eq!(rb["active"]["version"], json!("v1"));
        let calls = log.lock().unwrap().clone();
        assert_eq!(calls.len(), 5);
        assert!(calls[0].contains("\"id\":1") && calls[0].contains("0.75"));
        assert!(calls[1].contains("\"id\":2") && calls[1].contains("1.0"));
        assert_eq!(calls[2], "GET");
        assert!(calls[3].contains("\"scale\":0.0"));
        assert!(calls[4].contains("\"id\":1") && calls[4].contains("0.75"));
    }
}
