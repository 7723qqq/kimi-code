//! Port of `apps/desktop/src/shared/browser-automation.ts` (544 lines).
//!
//! The TS module builds one TypeBox schema per `kimi.browser/1.0.0` operation,
//! validates requests with `Value.Check` and turns `Value.Errors` into the
//! model-facing messages. The schema table is kept as JSON values here, and the
//! TypeBox check/error engine is re-implemented for the keywords the table uses
//! so paths, ordering and messages match the TS output.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use serde_json::Map;
use std::rc::Rc;

pub const TS_SOURCE: &str = "apps/desktop/src/shared/browser-automation.ts";
pub const TS_LINES: usize = 544;

pub const TS_FUNCTIONS: &[&str] = &["browserOperationParameters", "asBrowserRunRequest", "describeInvalidBrowserRunRequest"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserRunRequestOptions", "interface"),
    ("BrowserTabSnapshot", "interface"),
    ("BrowserSnapshot", "interface"),
    ("BrowserVisualCrop", "interface"),
    ("BrowserVisualSnapshot", "interface"),
    ("BrowserElementBounds", "interface"),
    ("BrowserElementSnapshotItem", "interface"),
    ("BrowserElementsSnapshot", "interface"),
    ("BrowserTextSnapshot", "interface"),
    ("BrowserWaitEvidence", "interface"),
    ("BrowserWaitResult", "interface"),
    ("BrowserRunResult", "interface"),
    ("BrowserTextScope", "type"),
    ("BrowserWaitCondition", "type"),
    ("BrowserRunRequest", "type"),
    ("BrowserOperation", "type"),
    ("SchemaNode", "type"),
    ("SchemaError", "type"),
    ("BrowserErrorCode", "type"),
    ("BrowserClickFeedback", "type"),
    ("BROWSER_AUTOMATION_PROTOCOL", "const"),
    ("BROWSER_DRAG_PATH_MAX_POINTS", "const"),
    ("BROWSER_LOCAL_FILE_REFUSAL", "const"),
    ("BROWSER_RUN_INPUT_SCHEMA", "const"),
    ("BROWSER_OPERATIONS", "const"),
    ("BROWSER_OPERATION_PARAMETERS", "const"),
    ("browserOperationParameters", "function"),
    ("asBrowserRunRequest", "function"),
    ("describeInvalidBrowserRunRequest", "function"),
];

#[derive(Clone, Default)]
pub struct BrowserRunRequestOptions {
    pub isLocalFileAddress: Option<Rc<dyn Fn(&str) -> bool>>,
}

impl BrowserRunRequestOptions {
    pub fn is_local_file_address(&self, value: &str) -> bool {
        self.isLocalFileAddress.as_ref().map(|check| check(value)).unwrap_or(false)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTabSnapshot {
    pub tabId: String,
    pub browserId: String,
    pub active: bool,
    pub visible: bool,
    pub generation: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserSnapshot {
    pub available: bool,
    pub panelVisible: bool,
    pub activeTabId: Value,
    pub visibleTabId: Value,
    pub tabs: Vec<BrowserTabSnapshot>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserVisualCrop {
    pub sourceSnapshotId: String,
    pub capturedAt: f64,
    pub region: BrowserElementBounds,
    pub mimeType: Value,
    pub data: String,
    pub width: f64,
    pub height: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserVisualSnapshot {
    pub cropAvailable: bool,
    pub snapshotId: String,
    pub mimeType: Value,
    pub data: String,
    pub width: f64,
    pub height: f64,
    pub deviceScaleFactor: f64,
    pub viewport: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserElementBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserElementSnapshotItem {
    pub r#ref: String,
    pub role: String,
    pub name: String,
    pub text: String,
    pub value: String,
    pub disabled: bool,
    pub checked: bool,
    pub selected: bool,
    pub expanded: bool,
    pub inViewport: bool,
    pub bounds: BrowserElementBounds,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserElementsSnapshot {
    pub snapshotId: String,
    pub elements: Vec<BrowserElementSnapshotItem>,
    pub truncated: bool,
    pub scanTruncated: bool,
    pub scope: String,
    pub total: f64,
    pub nextCursor: Value,
    pub maxChars: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTextSnapshot {
    pub snapshotId: String,
    pub source: Value,
    pub scope: Value,
    pub capturedAt: f64,
    pub blocks: Vec<Value>,
    pub scanTruncated: bool,
    pub truncated: bool,
    pub nextCursor: Value,
    pub maxChars: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserWaitEvidence {
    pub kind: Value,
    pub value: String,
    /// Optional like the TS type: absent is distinct from zero.
    pub count: Option<f64>,
    pub scanTruncated: Option<bool>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserWaitResult {
    pub matched: Value,
    pub elapsedMs: f64,
    pub evidence: BrowserWaitEvidence,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserRunResult {
    pub ok: bool,
    pub operation: BrowserOperation,
    pub click: BrowserClickFeedback,
    pub history: Vec<Value>,
    pub downloads: Vec<Value>,
    pub deviceProfiles: Value,
    pub browser: BrowserSnapshot,
    pub tab: BrowserTabSnapshot,
    pub visual: BrowserVisualSnapshot,
    pub crop: BrowserVisualCrop,
    pub elements: BrowserElementsSnapshot,
    pub text: BrowserTextSnapshot,
    pub wait: BrowserWaitResult,
    pub search: Value,
    pub pendingDialogs: Vec<Value>,
    pub handledDialogs: Vec<Value>,
    pub dialog: Value,
    pub notices: Vec<String>,
    pub error: Value,
    pub code: BrowserErrorCode,
    pub message: String,
    pub lastObserved: BrowserWaitEvidence,
    pub receipt: String,
}
pub type BrowserTextScope = Value;
pub type BrowserWaitCondition = Value;
pub type BrowserRunRequest = Value;
pub type BrowserOperation = Value;
pub type SchemaNode = Value;

/// One entry of the error list produced by the TypeBox error engine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SchemaError {
    pub keyword: String,
    pub schema_path: String,
    pub instance_path: String,
    pub message: String,
}

pub type BrowserErrorCode = Value;
pub type BrowserClickFeedback = Value;

pub const BROWSER_AUTOMATION_PROTOCOL: &str = "kimi.browser/1.0.0";
pub const BROWSER_DRAG_PATH_MAX_POINTS: i64 = 500;
pub const BROWSER_LOCAL_FILE_REFUSAL: &str = "This tab shows a local file the user opened. Browser tools cannot read, capture or control local file pages; ask the user to describe what they see instead.";

const BROWSER_ID_PATTERN: &str = "^[A-Za-z0-9:_-]+$";
const MAX_SCHEMA_ERRORS: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserOperationParameters {
    pub required: Vec<String>,
    pub optional: Vec<String>,
    pub alternatives: Vec<Vec<String>>,
}

// ---------------------------------------------------------------------------
// Schema table
// ---------------------------------------------------------------------------

fn props(entries: Vec<(&str, Value)>) -> Map<String, Value> {
    let mut properties = Map::new();
    for (key, value) in entries {
        properties.insert(key.to_string(), value);
    }
    properties
}

fn merge_props(groups: Vec<Map<String, Value>>) -> Map<String, Value> {
    let mut merged = Map::new();
    for group in groups {
        for (key, value) in group {
            merged.insert(key, value);
        }
    }
    merged
}

fn literal(value: Value) -> Value {
    let type_name = match &value {
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        _ => "string",
    };
    let mut node = Map::new();
    node.insert("type".to_string(), json!(type_name));
    node.insert("const".to_string(), value);
    Value::Object(node)
}

fn enum_schema(values: Vec<Value>) -> Value {
    let mut node = Map::new();
    node.insert("enum".to_string(), Value::Array(values));
    Value::Object(node)
}

fn optional(schema: Value) -> Value {
    match schema {
        Value::Object(mut object) => {
            object.insert("~optional".to_string(), Value::Bool(true));
            Value::Object(object)
        }
        other => other,
    }
}

fn never() -> Value {
    json!({ "not": {} })
}

fn id_schema() -> Value {
    json!({ "type": "string", "minLength": 1, "maxLength": 128, "pattern": BROWSER_ID_PATTERN })
}

fn id_with_description(description: &str) -> Value {
    let mut node = id_schema().as_object().cloned().unwrap_or_default();
    node.insert("description".to_string(), json!(description));
    Value::Object(node)
}

fn object_schema(properties: Map<String, Value>, additional_properties: Option<bool>, description: Option<&str>) -> Value {
    let required: Vec<String> = properties
        .iter()
        .filter(|(_, property)| property.get("~optional") != Some(&Value::Bool(true)))
        .map(|(key, _)| key.clone())
        .collect();
    let properties: Map<String, Value> = properties
        .into_iter()
        .map(|(key, mut property)| {
            if let Value::Object(object) = &mut property {
                object.remove("~optional");
            }
            (key, property)
        })
        .collect();
    let mut node = Map::new();
    node.insert("type".to_string(), json!("object"));
    if !required.is_empty() {
        node.insert("required".to_string(), json!(required));
    }
    node.insert("properties".to_string(), Value::Object(properties));
    if let Some(additional) = additional_properties {
        node.insert("additionalProperties".to_string(), Value::Bool(additional));
    }
    if let Some(description) = description {
        node.insert("description".to_string(), json!(description));
    }
    Value::Object(node)
}

fn union_schema(variants: Vec<Value>, description: Option<&str>) -> Value {
    let mut node = Map::new();
    node.insert("anyOf".to_string(), Value::Array(variants));
    if let Some(description) = description {
        node.insert("description".to_string(), json!(description));
    }
    Value::Object(node)
}

fn array_schema(items: Value, options: Vec<(&str, Value)>) -> Value {
    let mut node = Map::new();
    node.insert("type".to_string(), json!("array"));
    node.insert("items".to_string(), items);
    for (key, value) in options {
        node.insert(key.to_string(), value);
    }
    Value::Object(node)
}

fn request(operation: &str, properties: Map<String, Value>) -> Value {
    let mut all = Map::new();
    all.insert("protocol".to_string(), literal(json!(BROWSER_AUTOMATION_PROTOCOL)));
    all.insert("operation".to_string(), literal(json!(operation)));
    for (key, value) in properties {
        all.insert(key, value);
    }
    object_schema(all, Some(false), None)
}

fn tab_props() -> Map<String, Value> {
    props(vec![(
        "tabId",
        id_with_description("Required on every call targeting a tab. Copy tabId from browser.get_state or browser.create_tab; there is no implicit current tab."),
    )])
}

fn visual_props() -> Map<String, Value> {
    merge_props(vec![
        tab_props(),
        props(vec![(
            "snapshotId",
            id_with_description("Snapshot id from the same tab. Visual actions require page.visual.snapshot; element actions require page.elements.snapshot."),
        )]),
    ])
}

fn element_props() -> Map<String, Value> {
    merge_props(vec![
        visual_props(),
        props(vec![(
            "ref",
            id_with_description("Element ref returned by page.elements.snapshot, never a label or selector."),
        )]),
    ])
}

fn point_schema() -> Value {
    object_schema(props(vec![("x", json!({ "type": "number" })), ("y", json!({ "type": "number" }))]), Some(false), None)
}

fn point_properties() -> Map<String, Value> {
    props(vec![("x", json!({ "type": "number" })), ("y", json!({ "type": "number" }))])
}

fn path_points_schema() -> Value {
    array_schema(
        point_schema(),
        vec![
            ("minItems", json!(2)),
            ("maxItems", json!(BROWSER_DRAG_PATH_MAX_POINTS)),
            ("description", json!("For page.visual.drag_path: ordered [{x,y}] points in returned screenshot pixels. The button is pressed at the first point, held while moving through every point, and released at the last point. Repeat the first point at the end to close a shape.")),
        ],
    )
}

fn modifiers_schema() -> Value {
    array_schema(
        enum_schema(vec![json!("Alt"), json!("Control"), json!("Meta"), json!("Shift")]),
        vec![
            ("minItems", json!(1)),
            ("maxItems", json!(4)),
            ("uniqueItems", json!(true)),
            ("description", json!("Modifier keys held during the drag, such as [\"Shift\"].")),
        ],
    )
}

fn load_state_schema() -> Value {
    union_schema(vec![literal(json!("committed")), literal(json!("dom_ready")), literal(json!("complete"))], None)
}

fn mouse_button_schema() -> Value {
    union_schema(vec![literal(json!("left")), literal(json!("right")), literal(json!("middle"))], None)
}

fn text_schema() -> Value {
    json!({ "type": "string", "description": "Text to enter. Use text, not value." })
}

fn keys_schema() -> Value {
    array_schema(
        json!({ "type": "string", "minLength": 1, "maxLength": 32 }),
        vec![
            ("minItems", json!(1)),
            ("maxItems", json!(8)),
            ("description", json!("A key chord such as [\"ControlOrMeta\", \"A\"] or [\"Enter\"].")),
        ],
    )
}

fn url_schema() -> Value {
    json!({ "type": "string", "minLength": 1, "maxLength": BROWSER_STATE_URL_MAX, "description": "HTTP(S) URL for create_tab or navigate." })
}

fn dialog_id_schema() -> Value {
    id_with_description("dialogId of a pending dialog, from pendingDialogs in any browser result or from page.dialog.get.")
}

fn dialog_files_schema() -> Value {
    array_schema(
        json!({ "type": "string", "minLength": 1, "maxLength": 4096 }),
        vec![
            ("minItems", json!(1)),
            ("maxItems", json!(32)),
            ("description", json!("For a file dialog: absolute paths of local files to upload. Files outside the workspace and Downloads may need the user's approval.")),
        ],
    )
}

fn query_schema() -> Value {
    json!({ "type": "string", "minLength": 1, "maxLength": 1024, "description": "Search text, searched with the user's configured search engine." })
}

fn page_scope_schema() -> Value {
    object_schema(props(vec![("kind", enum_schema(vec![json!("viewport"), json!("document")]))]), Some(false), None)
}

fn text_scope_schema() -> Value {
    union_schema(
        vec![
            page_scope_schema(),
            object_schema(
                props(vec![("kind", literal(json!("element"))), ("snapshotId", id_schema()), ("ref", id_schema())]),
                Some(false),
                None,
            ),
        ],
        Some("For page.text.snapshot: {kind:\"viewport\"} (default), {kind:\"document\"}, or {kind:\"element\",snapshotId,ref}."),
    )
}

fn elements_scope_schema() -> Value {
    let properties = page_scope_schema().get("properties").and_then(Value::as_object).cloned().unwrap_or_default();
    object_schema(properties, Some(false), Some("For page.elements.snapshot: {kind:\"viewport\"} (default) or {kind:\"document\"}."))
}

fn wait_condition_schema() -> Value {
    union_schema(
        vec![
            object_schema(
                props(vec![
                    ("kind", literal(json!("element"))),
                    (
                        "locator",
                        object_schema(
                            props(vec![
                                ("role", json!({ "type": "string", "minLength": 1, "maxLength": 128 })),
                                ("name", optional(json!({ "type": "string", "maxLength": 512 }))),
                                ("exact", optional(json!({ "type": "boolean" }))),
                            ]),
                            Some(false),
                            None,
                        ),
                    ),
                    ("state", enum_schema(vec![json!("visible"), json!("hidden"), json!("enabled")])),
                ]),
                Some(false),
                None,
            ),
            object_schema(
                props(vec![
                    ("kind", literal(json!("text"))),
                    ("text", json!({ "type": "string", "minLength": 1, "maxLength": 512 })),
                    ("match", optional(enum_schema(vec![json!("exact"), json!("contains")]))),
                    ("state", enum_schema(vec![json!("present"), json!("absent")])),
                ]),
                Some(false),
                None,
            ),
            object_schema(
                props(vec![
                    ("kind", literal(json!("url"))),
                    ("value", json!({ "type": "string", "minLength": 1, "maxLength": 4096 })),
                    ("match", enum_schema(vec![json!("exact"), json!("prefix")])),
                ]),
                Some(false),
                None,
            ),
        ],
        Some("Exactly one of {kind:\"element\",locator:{role,name?,exact?},state:\"visible\"|\"hidden\"|\"enabled\"}, {kind:\"text\",text,match?:\"exact\"|\"contains\",state:\"present\"|\"absent\"}, or {kind:\"url\",value,match:\"exact\"|\"prefix\"}."),
    )
}

fn device_mode_request_schema() -> Value {
    let dimension = json!({ "type": "integer", "minimum": BROWSER_DEVICE_DIMENSION_MIN, "maximum": BROWSER_DEVICE_DIMENSION_MAX });
    let scale = json!({ "type": "number", "minimum": 0.01, "maximum": 1 });
    let orientation = || enum_schema(vec![json!("portrait"), json!("landscape")]);
    let base = || props(vec![("enabled", literal(json!(true))), ("orientation", orientation())]);
    let preset = || {
        let profiles = BROWSER_DEVICE_PROFILES
            .iter()
            .filter(|profile| profile.id != "responsive")
            .map(|profile| json!(profile.id))
            .collect();
        props(vec![
            ("profileId", enum_schema(profiles)),
            ("width", optional(never())),
            ("height", optional(never())),
        ])
    };
    let responsive = || props(vec![("profileId", literal(json!("responsive"))), ("width", dimension.clone()), ("height", dimension.clone())]);
    let fit = || props(vec![("scaleMode", literal(json!("fit"))), ("scale", optional(never()))]);
    let fixed = || props(vec![("scaleMode", literal(json!("fixed"))), ("scale", scale.clone())]);
    let variants = vec![
        object_schema(props(vec![("enabled", literal(json!(false)))]), Some(false), None),
        object_schema(merge_props(vec![base(), preset(), fit()]), Some(false), None),
        object_schema(merge_props(vec![base(), preset(), fixed()]), Some(false), None),
        object_schema(merge_props(vec![base(), responsive(), fit()]), Some(false), None),
        object_schema(merge_props(vec![base(), responsive(), fixed()]), Some(false), None),
    ];
    union_schema(variants, Some("Disable with {enabled:false}. Enabling requires profileId, orientation and scaleMode. Responsive requires width and height; presets forbid them. Fixed requires scale (0.01–1); fit forbids scale."))
}

fn build_requests() -> Vec<Value> {
    let mut requests = Vec::new();
    requests.push(request("browser.get_history", Map::new()));
    requests.push(request("browser.get_downloads", Map::new()));
    requests.push(request("browser.get_device_profiles", Map::new()));
    requests.push(request(
        "tab.set_device_mode",
        merge_props(vec![tab_props(), props(vec![("device", device_mode_request_schema())])]),
    ));
    requests.push(request("browser.get_state", Map::new()));
    requests.push(request("browser.activate_panel", Map::new()));
    requests.push(request(
        "browser.create_tab",
        props(vec![("url", optional(url_schema())), ("query", optional(query_schema()))]),
    ));
    requests.push(request("browser.release_tab", tab_props()));
    requests.push(request("browser.activate_tab", tab_props()));
    requests.push(request("browser.switch_tab", tab_props()));
    requests.push(request("browser.close_tab", tab_props()));
    requests.push(request("tab.get_state", tab_props()));
    requests.push(request("tab.navigate", merge_props(vec![tab_props(), props(vec![("url", url_schema())])])));
    requests.push(request("tab.search", merge_props(vec![tab_props(), props(vec![("query", query_schema())])])));
    requests.push(request("tab.go_back", tab_props()));
    requests.push(request("tab.go_forward", tab_props()));
    requests.push(request("tab.reload", tab_props()));
    requests.push(request("tab.stop_loading", tab_props()));
    requests.push(request(
        "tab.wait_for_load",
        merge_props(vec![
            tab_props(),
            props(vec![
                ("state", load_state_schema()),
                ("timeoutMs", optional(json!({ "type": "integer", "minimum": 1, "maximum": 120000 }))),
            ]),
        ]),
    ));
    requests.push(request(
        "page.wait_for",
        merge_props(vec![
            tab_props(),
            props(vec![
                ("condition", wait_condition_schema()),
                ("timeoutMs", optional(json!({ "type": "integer", "minimum": 1, "maximum": 30000 }))),
                ("stableForMs", optional(json!({ "type": "integer", "minimum": 0, "maximum": 5000 }))),
            ]),
        ]),
    ));
    requests.push(request(
        "page.text.snapshot",
        merge_props(vec![
            tab_props(),
            props(vec![
                ("scope", optional(text_scope_schema())),
                ("maxChars", optional(json!({ "type": "integer", "minimum": 2048, "maximum": 24000 }))),
            ]),
        ]),
    ));
    requests.push(request(
        "page.text.snapshot",
        merge_props(vec![tab_props(), props(vec![("cursor", json!({ "type": "string", "minLength": 1, "maxLength": 128 }))])]),
    ));
    requests.push(request("page.visual.snapshot", tab_props()));
    requests.push(request(
        "page.visual.crop",
        merge_props(vec![
            visual_props(),
            props(vec![(
                "region",
                object_schema(
                    props(vec![
                        ("x", json!({ "type": "number", "minimum": 0 })),
                        ("y", json!({ "type": "number", "minimum": 0 })),
                        ("width", json!({ "type": "number", "exclusiveMinimum": 0 })),
                        ("height", json!({ "type": "number", "exclusiveMinimum": 0 })),
                    ]),
                    Some(false),
                    None,
                ),
            )]),
        ]),
    ));
    requests.push(request(
        "page.visual.click",
        merge_props(vec![
            visual_props(),
            point_properties(),
            props(vec![
                ("button", optional(mouse_button_schema())),
                ("clickCount", optional(union_schema(vec![literal(json!(1)), literal(json!(2))], None))),
            ]),
        ]),
    ));
    requests.push(request(
        "page.visual.click_if_interactive",
        merge_props(vec![
            visual_props(),
            point_properties(),
            props(vec![(
                "radius",
                optional(json!({ "type": "integer", "minimum": 8, "maximum": 128, "description": "Nearby search radius in returned screenshot pixels; defaults to 48. Nearby candidates are never clicked automatically." })),
            )]),
        ]),
    ));
    requests.push(request("page.visual.hover", merge_props(vec![visual_props(), point_properties()])));
    requests.push(request(
        "page.visual.scroll",
        merge_props(vec![
            visual_props(),
            point_properties(),
            props(vec![("deltaX", json!({ "type": "number" })), ("deltaY", json!({ "type": "number" }))]),
        ]),
    ));
    requests.push(request(
        "page.visual.drag",
        merge_props(vec![visual_props(), props(vec![("from", point_schema()), ("to", point_schema())])]),
    ));
    requests.push(request(
        "page.visual.drag_path",
        merge_props(vec![
            visual_props(),
            props(vec![
                ("points", path_points_schema()),
                ("button", optional(mouse_button_schema())),
                ("durationMs", optional(json!({ "type": "integer", "minimum": 0, "maximum": 20000, "description": "Total movement time for page.visual.drag_path; defaults to about 8 ms per interpolated move, capped at 5000." }))),
                ("modifiers", optional(modifiers_schema())),
            ]),
        ]),
    ));
    requests.push(request(
        "page.visual.type_text",
        merge_props(vec![tab_props(), props(vec![("text", text_schema()), ("replace", optional(json!({ "type": "boolean" })))])]),
    ));
    requests.push(request("page.visual.press_key", merge_props(vec![tab_props(), props(vec![("keys", keys_schema())])])));
    requests.push(request(
        "page.elements.snapshot",
        merge_props(vec![
            tab_props(),
            props(vec![
                ("scope", optional(elements_scope_schema())),
                (
                    "filter",
                    optional(object_schema(
                        props(vec![
                            ("role", optional(json!({ "type": "string", "minLength": 1, "maxLength": 128 }))),
                            ("text", optional(json!({ "type": "string", "minLength": 1, "maxLength": 256 }))),
                        ]),
                        Some(false),
                        None,
                    )),
                ),
                ("limit", optional(json!({ "type": "integer", "minimum": 1, "maximum": 500 }))),
                ("maxChars", optional(json!({ "type": "integer", "minimum": 2048, "maximum": 24000 }))),
            ]),
        ]),
    ));
    requests.push(request(
        "page.elements.snapshot",
        merge_props(vec![tab_props(), props(vec![("cursor", json!({ "type": "string", "minLength": 1, "maxLength": 128 }))])]),
    ));
    requests.push(request("page.element.click", element_props()));
    requests.push(request("page.element.hover", element_props()));
    requests.push(request("page.element.fill", merge_props(vec![element_props(), props(vec![("text", text_schema())])])));
    requests.push(request("page.element.type_text", merge_props(vec![element_props(), props(vec![("text", text_schema())])])));
    requests.push(request("page.element.press_key", merge_props(vec![element_props(), props(vec![("keys", keys_schema())])])));
    requests.push(request(
        "page.element.select_option",
        merge_props(vec![
            element_props(),
            props(vec![
                ("value", json!({ "type": "string" })),
                ("label", optional(never())),
                ("index", optional(never())),
            ]),
        ]),
    ));
    requests.push(request(
        "page.element.select_option",
        merge_props(vec![
            element_props(),
            props(vec![
                ("value", optional(never())),
                ("label", json!({ "type": "string" })),
                ("index", optional(never())),
            ]),
        ]),
    ));
    requests.push(request(
        "page.element.select_option",
        merge_props(vec![
            element_props(),
            props(vec![
                ("value", optional(never())),
                ("label", optional(never())),
                ("index", json!({ "type": "integer", "minimum": 0 })),
            ]),
        ]),
    ));
    requests.push(request(
        "page.element.set_checked",
        merge_props(vec![element_props(), props(vec![("checked", json!({ "type": "boolean" }))])]),
    ));
    requests.push(request("page.element.scroll_into_view", element_props()));
    requests.push(request("page.dialog.get", tab_props()));
    requests.push(request(
        "page.dialog.respond",
        merge_props(vec![
            tab_props(),
            props(vec![
                ("dialogId", dialog_id_schema()),
                ("accept", json!({ "type": "boolean", "description": "true to accept (OK, Leave, upload the files), false to dismiss (Cancel, Stay, no upload)." })),
                ("files", optional(dialog_files_schema())),
                ("text", optional(json!({ "type": "string", "maxLength": BROWSER_PAGE_DIALOG_TEXT_MAX, "description": "For a prompt dialog with accept=true: the text the page receives. Omit it to keep the defaultValue." }))),
            ]),
        ]),
    ));
    requests
}

fn requests() -> &'static [Value] {
    static REQUESTS: OnceLock<Vec<Value>> = OnceLock::new();
    REQUESTS.get_or_init(build_requests)
}

fn operation_of(schema: &Value) -> Option<&str> {
    schema.get("properties")?.get("operation")?.get("const")?.as_str()
}

fn required_keys(schema: &Value) -> Vec<String> {
    schema
        .get("required")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

fn operation_branch_indices(operation: &str) -> Vec<usize> {
    requests()
        .iter()
        .enumerate()
        .filter(|(_, schema)| operation_of(schema) == Some(operation))
        .map(|(index, _)| index)
        .collect()
}

/// `browser.get_history`, … in schema-table order.
pub fn browser_operations() -> &'static [String] {
    static OPERATIONS: OnceLock<Vec<String>> = OnceLock::new();
    OPERATIONS.get_or_init(|| {
        let mut operations: Vec<String> = Vec::new();
        for schema in requests() {
            if let Some(operation) = operation_of(schema) {
                if !operations.iter().any(|existing| existing.as_str() == operation) {
                    operations.push(operation.to_string());
                }
            }
        }
        operations
    })
}

/// The `Type.Union` of every request branch (BROWSER_RUN_INPUT_SCHEMA).
pub fn browser_run_input_schema() -> &'static Value {
    static SCHEMA: OnceLock<Value> = OnceLock::new();
    SCHEMA.get_or_init(|| {
        let mut node = Map::new();
        node.insert("anyOf".to_string(), Value::Array(requests().to_vec()));
        node.insert("type".to_string(), json!("object"));
        node.insert("required".to_string(), json!(["protocol", "operation"]));
        Value::Object(node)
    })
}

pub fn browser_operation_parameters_entry(operation: &str) -> Option<&'static BrowserOperationParameters> {
    static TABLE: OnceLock<Vec<(String, BrowserOperationParameters)>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            let mut table = Vec::new();
            for name in browser_operations() {
                let branches = operation_branch_indices(name);
                let mut fields: Vec<String> = Vec::new();
                for index in &branches {
                    if let Some(properties) = requests()[*index].get("properties").and_then(Value::as_object) {
                        for key in properties.keys() {
                            if !fields.iter().any(|existing| existing == key) {
                                fields.push(key.clone());
                            }
                        }
                    }
                }
                let fields: Vec<String> = fields.into_iter().filter(|key| key != "protocol" && key != "operation").collect();
                let required: Vec<String> = fields
                    .iter()
                    .filter(|key| branches.iter().all(|index| required_keys(&requests()[*index]).contains(*key)))
                    .cloned()
                    .collect();
                // Union-shaped choices (e.g. create_tab's url | query) are not in
                // any branch's `required` list, so they are declared explicitly.
                let explicit: Vec<Vec<String>> = match name.as_str() {
                    "browser.create_tab" => vec![vec!["url".to_string()], vec!["query".to_string()]],
                    _ => Vec::new(),
                };
                let alternatives: Vec<Vec<String>> = if explicit.is_empty() {
                    branches
                        .iter()
                        .map(|index| {
                            required_keys(&requests()[*index])
                                .into_iter()
                                .filter(|key| key != "protocol" && key != "operation" && !required.contains(key))
                                .collect()
                        })
                        .collect()
                } else {
                    explicit
                };
                // Like the TS: every non-required field is listed as optional;
                // `operations_using` gives the choice branch priority over it.
                let optional = fields.iter().filter(|key| !required.contains(*key)).cloned().collect();
                table.push((name.clone(), BrowserOperationParameters { required, optional, alternatives }));
            }
            table
        })
        .iter()
        .find(|(name, _)| name.as_str() == operation)
        .map(|(_, parameters)| parameters)
}

// ---------------------------------------------------------------------------
// JSON helpers (JavaScript semantics)
// ---------------------------------------------------------------------------

fn is_record(value: &Value) -> bool {
    value.is_object()
}

fn js_typeof(value: &Value) -> &'static str {
    match value {
        Value::Null => "object",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) | Value::Object(_) => "object",
    }
}

fn with_article(type_name: &str) -> String {
    match type_name.chars().next() {
        Some('a' | 'e' | 'i' | 'o' | 'u') => format!("an {type_name}"),
        _ => format!("a {type_name}"),
    }
}

fn js_json_stringify(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(boolean) => boolean.to_string(),
        Value::Number(number) => js_number_string(number),
        Value::String(text) => serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string()),
        Value::Array(items) => format!("[{}]", items.iter().map(js_json_stringify).collect::<Vec<_>>().join(",")),
        Value::Object(object) => {
            let keys = ordered_keys(object);
            let parts: Vec<String> = keys
                .into_iter()
                .map(|key| format!("{}:{}", serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_string()), js_json_stringify(&object[key])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
    }
}

fn js_json_stringify_opt(value: Option<&Value>) -> String {
    value.map(js_json_stringify).unwrap_or_else(|| "undefined".to_string())
}

fn js_number_string(number: &serde_json::Number) -> String {
    if let Some(integer) = number.as_i64() {
        return integer.to_string();
    }
    if let Some(integer) = number.as_u64() {
        return integer.to_string();
    }
    js_f64_text(number.as_f64().unwrap_or(0.0))
}

fn js_f64_text(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value.is_infinite() {
        return if value < 0.0 { "-Infinity".to_string() } else { "Infinity".to_string() };
    }
    if value == 0.0 {
        return "0".to_string();
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let scientific = format!("{:e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((scientific.as_str(), "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(|ch| *ch != '.').collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let k = digits.len() as i32;
    let n = exponent + 1;
    if k <= n && n <= 21 {
        return format!("{sign}{}{}", digits, "0".repeat((n - k) as usize));
    }
    if 0 < n && n <= 21 {
        let (head, tail) = digits.split_at(n as usize);
        return format!("{sign}{head}.{tail}");
    }
    if -6 < n && n <= 0 {
        return format!("{sign}0.{}{}", "0".repeat((-n) as usize), digits);
    }
    let mantissa = if k == 1 { digits.to_string() } else { format!("{}.{}", &digits[..1], &digits[1..]) };
    let exponent = n - 1;
    format!("{sign}{mantissa}e{}{}", if exponent >= 0 { "+" } else { "-" }, exponent.abs())
}

fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || key.len() > 10 || !key.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    if key.len() > 1 && key.starts_with('0') {
        return None;
    }
    let index: u64 = key.parse().ok()?;
    (index < u32::MAX as u64).then_some(index as u32)
}

fn ordered_keys(object: &Map<String, Value>) -> Vec<&String> {
    let mut indices: Vec<(u32, &String)> = Vec::new();
    let mut others: Vec<&String> = Vec::new();
    for key in object.keys() {
        match array_index(key) {
            Some(index) => indices.push((index, key)),
            None => others.push(key),
        }
    }
    indices.sort_by_key(|(index, _)| *index);
    indices.into_iter().map(|(_, key)| key).chain(others).collect()
}

fn js_deep_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::String(a), Value::String(b)) => a == b,
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| js_deep_equal(x, y)),
        (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(key, x)| b.get(key).map(|y| js_deep_equal(x, y)).unwrap_or(false)),
        _ => false,
    }
}

fn encode_fragment(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn canonical_array_index(key: &str) -> Option<usize> {
    if key == "0" {
        return Some(0);
    }
    if key.is_empty() || key.starts_with('0') || !key.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    key.parse().ok()
}

fn schema_at(root: &Value, schema_path: &str) -> Value {
    let mut node: Option<&Value> = Some(root);
    for segment in schema_path.trim_start_matches('#').split('/').filter(|segment| !segment.is_empty()) {
        let key = segment.replace("~1", "/").replace("~0", "~");
        node = node.and_then(|current| match current {
            Value::Object(object) => object.get(&key),
            Value::Array(items) => canonical_array_index(&key).and_then(|index| items.get(index)),
            _ => None,
        });
    }
    match node {
        Some(value) if value.is_object() => value.clone(),
        _ => Value::Object(Map::new()),
    }
}

fn value_at(root: &Value, instance_path: &str) -> Option<Value> {
    let mut value: Option<&Value> = Some(root);
    for segment in instance_path.split('/').filter(|segment| !segment.is_empty()) {
        let key = segment.replace("~1", "/").replace("~0", "~");
        value = value.and_then(|current| match current {
            Value::Object(object) => object.get(&key),
            Value::Array(items) => canonical_array_index(&key).and_then(|index| items.get(index)),
            _ => None,
        });
    }
    value.cloned()
}

fn schema_type(node: &Value) -> Option<String> {
    if let Some(name) = node.get("type").and_then(Value::as_str) {
        return Some(name.to_string());
    }
    let values = node
        .get("enum")
        .filter(|value| !value.is_null())
        .cloned()
        .or_else(|| node.get("const").map(|constant| Value::Array(vec![constant.clone()])));
    match values {
        Some(Value::Array(items)) if !items.is_empty() => Some(js_typeof(&items[0]).to_string()),
        _ => None,
    }
}

fn matches_type(node: &Value, value: Option<&Value>) -> bool {
    let Some(type_name) = schema_type(node) else {
        return true;
    };
    let Some(value) = value else {
        return false;
    };
    match type_name.as_str() {
        "object" => is_record(value),
        "array" => value.is_array(),
        "integer" => value.as_f64().map(|number| number.is_finite() && number.fract() == 0.0).unwrap_or(false),
        "null" => value.is_null(),
        other => js_typeof(value) == other,
    }
}

fn literal_values(node: &Value) -> Option<Vec<Value>> {
    if let Some(constant) = node.get("const") {
        return Some(vec![constant.clone()]);
    }
    node.get("enum").and_then(Value::as_array).cloned()
}

fn kinds_of(node: &Value) -> Vec<Value> {
    let Some(kind) = node.get("properties").and_then(|properties| properties.get("kind")) else {
        return Vec::new();
    };
    if let Some(constant) = kind.get("const") {
        return vec![constant.clone()];
    }
    kind.get("enum").and_then(Value::as_array).cloned().unwrap_or_default()
}

fn placeholder(key: &str, node: &Value) -> String {
    let values = node
        .get("enum")
        .filter(|value| !value.is_null())
        .cloned()
        .or_else(|| node.get("const").map(|constant| Value::Array(vec![constant.clone()])));
    if let Some(Value::Array(items)) = values {
        if let Some(first) = items.first() {
            return js_json_stringify(first);
        }
    }
    match schema_type(node).as_deref() {
        Some("object") => "{…}".to_string(),
        Some("array") => "[…]".to_string(),
        Some("number") | Some("integer") => "0".to_string(),
        Some("boolean") => "true".to_string(),
        _ => js_json_stringify(&Value::String(format!("<{key}>"))),
    }
}

fn examples_of(node: &Value) -> Vec<String> {
    let variants: Vec<&Value> = match node.get("anyOf").and_then(Value::as_array) {
        Some(items) => items.iter().collect(),
        None => vec![node],
    };
    let mut examples = Vec::new();
    for variant in variants {
        let properties = variant.get("properties").and_then(Value::as_object).cloned().unwrap_or_default();
        let required: Vec<&str> = variant
            .get("required")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).filter(|key| *key != "kind").collect())
            .unwrap_or_default();
        for kind in kinds_of(variant) {
            let mut parts = vec![format!("\"kind\":{}", js_json_stringify(&kind))];
            for key in &required {
                let property = properties.get(*key).cloned().unwrap_or_else(|| Value::Object(Map::new()));
                parts.push(format!("\"{key}\":{}", placeholder(key, &property)));
            }
            examples.push(format!("{{{}}}", parts.join(",")));
        }
    }
    examples
}

fn expectation(node: &Value) -> String {
    let examples = examples_of(node);
    if !examples.is_empty() {
        let listed = if examples.len() == 1 {
            examples[0].clone()
        } else {
            format!("{} or {}", examples[..examples.len() - 1].join(", "), examples[examples.len() - 1])
        };
        return format!("an object like {listed}");
    }
    let variants: Vec<&Value> = match node.get("anyOf").and_then(Value::as_array) {
        Some(items) => items.iter().collect(),
        None => vec![node],
    };
    let mut types: Vec<String> = Vec::new();
    for type_name in variants.iter().filter_map(|variant| schema_type(variant)) {
        if !types.contains(&type_name) {
            types.push(type_name);
        }
    }
    if types.is_empty() {
        "a valid value".to_string()
    } else {
        types.iter().map(|type_name| with_article(type_name)).collect::<Vec<_>>().join(" or ")
    }
}

fn json_type(value: Option<&Value>) -> String {
    match value {
        Some(Value::Null) => "null".to_string(),
        Some(Value::Array(_)) => "an array".to_string(),
        Some(other) => with_article(js_typeof(other)),
        None => with_article("undefined"),
    }
}

// ---------------------------------------------------------------------------
// TypeBox check engine
// ---------------------------------------------------------------------------

fn check_type_name(name: &Value, value: &Value) -> bool {
    match name.as_str() {
        Some("object") => value.is_object(),
        Some("array") => value.is_array(),
        Some("boolean") => value.is_boolean(),
        Some("integer") => value.as_f64().map(|number| number.is_finite() && number.fract() == 0.0).unwrap_or(false),
        Some("number") => value.is_number(),
        Some("null") => value.is_null(),
        Some("string") => value.is_string(),
        _ => true,
    }
}

fn check_type_value(node_type: &Value, value: &Value) -> bool {
    match node_type {
        Value::Array(types) => types.iter().any(|name| check_type_name(name, value)),
        name => check_type_name(name, value),
    }
}

fn code_point_len(text: &str) -> usize {
    text.chars().count()
}

fn matches_pattern(pattern: &str, text: &str) -> bool {
    if pattern == BROWSER_ID_PATTERN {
        return !text.is_empty() && text.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '-'));
    }
    false
}

fn check_additional_properties(object_schema: &Map<String, Value>, additional: &Value, value: &Value) -> bool {
    let instance = value.as_object().expect("object instance");
    let properties = object_schema.get("properties").and_then(Value::as_object);
    for key in ordered_keys(instance) {
        if properties.map(|properties| properties.contains_key(key)).unwrap_or(false) {
            continue;
        }
        if !check_schema(additional, &instance[key]) {
            return false;
        }
    }
    true
}

fn check_schema(schema: &Value, value: &Value) -> bool {
    let Value::Object(object) = schema else {
        return schema.as_bool().unwrap_or(true);
    };
    if let Some(node_type) = object.get("type") {
        if !check_type_value(node_type, value) {
            return false;
        }
    }
    if value.is_object() {
        let instance = value.as_object().expect("object instance");
        if let Some(required) = object.get("required").and_then(Value::as_array) {
            if !required.iter().filter_map(Value::as_str).all(|key| instance.contains_key(key)) {
                return false;
            }
        }
        if let Some(additional) = object.get("additionalProperties") {
            if !check_additional_properties(object, additional, value) {
                return false;
            }
        }
        if let Some(properties) = object.get("properties").and_then(Value::as_object) {
            for (key, property) in properties {
                if let Some(item) = instance.get(key) {
                    if !check_schema(property, item) {
                        return false;
                    }
                }
            }
        }
    }
    if value.is_array() {
        let items = value.as_array().expect("array instance");
        if let Some(item_schema) = object.get("items") {
            if !items.iter().all(|item| check_schema(item_schema, item)) {
                return false;
            }
        }
        if let Some(limit) = object.get("minItems").and_then(Value::as_f64) {
            if (items.len() as f64) < limit {
                return false;
            }
        }
        if let Some(limit) = object.get("maxItems").and_then(Value::as_f64) {
            if (items.len() as f64) > limit {
                return false;
            }
        }
        if object.get("uniqueItems").and_then(Value::as_bool) == Some(true) {
            for index in 0..items.len() {
                for other in (index + 1)..items.len() {
                    if js_deep_equal(&items[index], &items[other]) {
                        return false;
                    }
                }
            }
        }
    }
    if let Some(text) = value.as_str() {
        if let Some(limit) = object.get("minLength").and_then(Value::as_f64) {
            if (code_point_len(text) as f64) < limit {
                return false;
            }
        }
        if let Some(limit) = object.get("maxLength").and_then(Value::as_f64) {
            if (code_point_len(text) as f64) > limit {
                return false;
            }
        }
        if let Some(pattern) = object.get("pattern").and_then(Value::as_str) {
            if !matches_pattern(pattern, text) {
                return false;
            }
        }
    }
    if let Some(number) = value.as_f64() {
        if let Some(limit) = object.get("exclusiveMinimum").and_then(Value::as_f64) {
            if !(number > limit) {
                return false;
            }
        }
        if let Some(limit) = object.get("exclusiveMaximum").and_then(Value::as_f64) {
            if !(number < limit) {
                return false;
            }
        }
        if let Some(limit) = object.get("minimum").and_then(Value::as_f64) {
            if !(number >= limit) {
                return false;
            }
        }
        if let Some(limit) = object.get("maximum").and_then(Value::as_f64) {
            if !(number <= limit) {
                return false;
            }
        }
    }
    if let Some(constant) = object.get("const") {
        if !js_deep_equal(value, constant) {
            return false;
        }
    }
    if let Some(values) = object.get("enum").and_then(Value::as_array) {
        if !values.iter().any(|option| js_deep_equal(value, option)) {
            return false;
        }
    }
    if let Some(not_schema) = object.get("not") {
        if check_schema(not_schema, value) {
            return false;
        }
    }
    if let Some(variants) = object.get("anyOf").and_then(Value::as_array) {
        if !variants.iter().any(|variant| check_schema(variant, value)) {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// TypeBox error engine
// ---------------------------------------------------------------------------

#[derive(Default)]
struct ErrorContext {
    errors: Vec<SchemaError>,
}

impl ErrorContext {
    fn new() -> Self {
        Self::default()
    }

    fn at_capacity(&self) -> bool {
        self.errors.len() >= MAX_SCHEMA_ERRORS
    }

    fn add_error(&mut self, keyword: &str, schema_path: &str, instance_path: &str, message: impl Into<String>) -> bool {
        if !self.at_capacity() {
            self.errors.push(SchemaError {
                keyword: keyword.to_string(),
                schema_path: schema_path.to_string(),
                instance_path: instance_path.to_string(),
                message: message.into(),
            });
        }
        false
    }

    fn add_errors(&mut self, errors: Vec<SchemaError>) -> bool {
        for error in errors {
            if !self.at_capacity() {
                self.errors.push(error);
            }
        }
        false
    }
}

fn error_type(context: &mut ErrorContext, node_type: &Value, schema_path: &str, instance_path: &str, value: &Value) -> bool {
    if check_type_value(node_type, value) {
        return true;
    }
    let message = match node_type {
        Value::Array(names) => format!("must be either {}", names.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" or ")),
        Value::String(name) => format!("must be {name}"),
        _ => "must be a valid type".to_string(),
    };
    context.add_error("type", schema_path, instance_path, message)
}

fn error_required(context: &mut ErrorContext, required: &[Value], schema_path: &str, instance_path: &str, value: &Value) -> bool {
    let instance = value.as_object().expect("object instance");
    let missing: Vec<&str> = required.iter().filter_map(Value::as_str).filter(|key| !instance.contains_key(*key)).collect();
    if missing.is_empty() {
        return true;
    }
    context.add_error("required", schema_path, instance_path, format!("must have required properties {}", missing.join(", ")))
}

fn error_additional_properties(context: &mut ErrorContext, object_schema: &Map<String, Value>, additional: &Value, schema_path: &str, instance_path: &str, value: &Value) -> bool {
    let instance = value.as_object().expect("object instance");
    let properties = object_schema.get("properties").and_then(Value::as_object);
    let mut failed = false;
    for key in ordered_keys(instance) {
        if properties.map(|properties| properties.contains_key(key)).unwrap_or(false) {
            continue;
        }
        let next_schema_path = format!("{schema_path}/additionalProperties");
        let next_instance_path = format!("{instance_path}/{}", encode_fragment(key));
        if !error_schema(context, additional, &next_schema_path, &next_instance_path, &instance[key]) {
            failed = true;
        }
    }
    if failed {
        context.add_error("additionalProperties", schema_path, instance_path, "must not have additional properties");
    }
    !failed
}

fn error_properties(context: &mut ErrorContext, properties: &Map<String, Value>, schema_path: &str, instance_path: &str, value: &Value) -> bool {
    let instance = value.as_object().expect("object instance");
    let mut result = true;
    for (key, property) in properties {
        let Some(item) = instance.get(key) else {
            continue;
        };
        let next_schema_path = format!("{schema_path}/properties/{}", encode_fragment(key));
        let next_instance_path = format!("{instance_path}/{}", encode_fragment(key));
        result &= error_schema(context, property, &next_schema_path, &next_instance_path, item);
    }
    result
}

fn error_items(context: &mut ErrorContext, item_schema: &Value, schema_path: &str, instance_path: &str, items: &[Value]) -> bool {
    let mut result = true;
    for (index, item) in items.iter().enumerate() {
        result &= error_schema(context, item_schema, &format!("{schema_path}/items"), &format!("{instance_path}/{index}"), item);
    }
    result
}

fn error_any_of(context: &mut ErrorContext, variants: &[Value], schema_path: &str, instance_path: &str, value: &Value) -> bool {
    let mut failed: Vec<Vec<SchemaError>> = Vec::new();
    let mut passed = 0usize;
    for (index, variant) in variants.iter().enumerate() {
        let mut next = ErrorContext::new();
        if error_schema(&mut next, variant, &format!("{schema_path}/anyOf/{index}"), instance_path, value) {
            passed += 1;
        } else {
            failed.push(next.errors);
        }
    }
    if passed > 0 {
        return true;
    }
    for errors in failed {
        context.add_errors(errors);
    }
    context.add_error("anyOf", schema_path, instance_path, "must match a schema in anyOf")
}

fn error_schema(context: &mut ErrorContext, schema: &Value, schema_path: &str, instance_path: &str, value: &Value) -> bool {
    if context.at_capacity() {
        return false;
    }
    let Value::Object(object) = schema else {
        return match schema {
            Value::Bool(true) => true,
            Value::Bool(false) => context.add_error("boolean", schema_path, instance_path, "schema is false"),
            _ => true,
        };
    };
    let mut result = true;
    if let Some(node_type) = object.get("type") {
        result &= error_type(context, node_type, schema_path, instance_path, value);
    }
    if value.is_object() {
        if let Some(required) = object.get("required").and_then(Value::as_array) {
            result &= error_required(context, required, schema_path, instance_path, value);
        }
        if let Some(additional) = object.get("additionalProperties") {
            result &= error_additional_properties(context, object, additional, schema_path, instance_path, value);
        }
        if let Some(properties) = object.get("properties").and_then(Value::as_object) {
            result &= error_properties(context, properties, schema_path, instance_path, value);
        }
    }
    if let Some(items) = value.as_array() {
        if let Some(item_schema) = object.get("items") {
            result &= error_items(context, item_schema, schema_path, instance_path, items);
        }
        if let Some(limit) = object.get("minItems").and_then(Value::as_f64) {
            if !((items.len() as f64) >= limit) {
                context.add_error("minItems", schema_path, instance_path, format!("must not have fewer than {} items", js_f64_text(limit)));
                result = false;
            }
        }
        if let Some(limit) = object.get("maxItems").and_then(Value::as_f64) {
            if !((items.len() as f64) <= limit) {
                context.add_error("maxItems", schema_path, instance_path, format!("must not have more than {} items", js_f64_text(limit)));
                result = false;
            }
        }
        if object.get("uniqueItems").and_then(Value::as_bool) == Some(true) {
            let mut duplicate = false;
            for index in 0..items.len() {
                for other in (index + 1)..items.len() {
                    if js_deep_equal(&items[index], &items[other]) {
                        duplicate = true;
                    }
                }
            }
            if duplicate {
                context.add_error("uniqueItems", schema_path, instance_path, "must not have duplicate items");
                result = false;
            }
        }
    }
    if let Some(text) = value.as_str() {
        if let Some(limit) = object.get("minLength").and_then(Value::as_f64) {
            if !((code_point_len(text) as f64) >= limit) {
                context.add_error("minLength", schema_path, instance_path, format!("must not have fewer than {} characters", js_f64_text(limit)));
                result = false;
            }
        }
        if let Some(limit) = object.get("maxLength").and_then(Value::as_f64) {
            if !((code_point_len(text) as f64) <= limit) {
                context.add_error("maxLength", schema_path, instance_path, format!("must not have more than {} characters", js_f64_text(limit)));
                result = false;
            }
        }
        if let Some(pattern) = object.get("pattern").and_then(Value::as_str) {
            if !matches_pattern(pattern, text) {
                context.add_error("pattern", schema_path, instance_path, format!("must match pattern \"{pattern}\""));
                result = false;
            }
        }
    }
    if let Some(number) = value.as_f64() {
        if let Some(limit) = object.get("exclusiveMinimum").and_then(Value::as_f64) {
            if !(number > limit) {
                context.add_error("exclusiveMinimum", schema_path, instance_path, format!("must be > {}", js_f64_text(limit)));
                result = false;
            }
        }
        if let Some(limit) = object.get("exclusiveMaximum").and_then(Value::as_f64) {
            if !(number < limit) {
                context.add_error("exclusiveMaximum", schema_path, instance_path, format!("must be < {}", js_f64_text(limit)));
                result = false;
            }
        }
        if let Some(limit) = object.get("minimum").and_then(Value::as_f64) {
            if !(number >= limit) {
                context.add_error("minimum", schema_path, instance_path, format!("must be >= {}", js_f64_text(limit)));
                result = false;
            }
        }
        if let Some(limit) = object.get("maximum").and_then(Value::as_f64) {
            if !(number <= limit) {
                context.add_error("maximum", schema_path, instance_path, format!("must be <= {}", js_f64_text(limit)));
                result = false;
            }
        }
    }
    if let Some(constant) = object.get("const") {
        if !js_deep_equal(value, constant) {
            context.add_error("const", schema_path, instance_path, "must be equal to constant");
            result = false;
        }
    }
    if let Some(values) = object.get("enum").and_then(Value::as_array) {
        if !values.iter().any(|option| js_deep_equal(value, option)) {
            context.add_error("enum", schema_path, instance_path, "must be equal to one of the allowed values");
            result = false;
        }
    }
    if let Some(not_schema) = object.get("not") {
        if check_schema(not_schema, value) {
            context.add_error("not", schema_path, instance_path, "must not be valid");
            result = false;
        }
    }
    if let Some(variants) = object.get("anyOf").and_then(Value::as_array) {
        result &= error_any_of(context, variants, schema_path, instance_path, value);
    }
    result
}

// ---------------------------------------------------------------------------
// Error formatting
// ---------------------------------------------------------------------------

fn instance_path_of(schema_path: &str, errors: &[SchemaError]) -> String {
    let segments: Vec<&str> = schema_path
        .trim_start_matches('#')
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.len() % 2 == 0 && segments.iter().enumerate().all(|(index, segment)| index % 2 == 1 || *segment == "properties") {
        return segments.iter().enumerate().filter(|(index, _)| index % 2 == 1).map(|(_, segment)| format!("/{segment}")).collect();
    }
    errors.iter().map(|error| error.instance_path.clone()).min_by_key(|path| path.len()).unwrap_or_default()
}

fn format_schema_error(root: &Value, value: &Value, error: &SchemaError) -> String {
    let path = if error.instance_path.is_empty() { "/".to_string() } else { error.instance_path.clone() };
    let actual = value_at(value, &error.instance_path);
    let node = schema_at(root, &error.schema_path);
    match error.keyword.as_str() {
        "type" => format!("{path}: expected {}, got {}", expectation(&node), json_type(actual.as_ref())),
        "enum" => match node.get("enum").and_then(Value::as_array) {
            Some(values) => format!(
                "{path}: expected one of {}, got {}",
                values.iter().map(js_json_stringify).collect::<Vec<_>>().join(", "),
                js_json_stringify_opt(actual.as_ref())
            ),
            None => format!("{path}: {}", error.message),
        },
        "const" => format!(
            "{path}: expected {}, got {}",
            js_json_stringify_opt(node.get("const")),
            js_json_stringify_opt(actual.as_ref())
        ),
        "boolean" => format!("{path}: not accepted here"),
        _ => format!("{path}: {}", error.message),
    }
}

fn format_union_errors(root: &Value, value: &Value, base: &str, errors: &[SchemaError]) -> Vec<String> {
    let node = schema_at(root, base);
    let variants: Vec<Value> = node.get("anyOf").and_then(Value::as_array).cloned().unwrap_or_default();
    let instance_path = instance_path_of(base, errors);
    let path = if instance_path.is_empty() { "/".to_string() } else { instance_path.clone() };
    let actual = value_at(value, &instance_path);
    let kinds: Vec<Value> = variants.iter().flat_map(kinds_of).collect();
    let in_variant = |index: usize| -> Vec<SchemaError> {
        let prefix = format!("{base}/anyOf/{index}/");
        let exact = format!("{base}/anyOf/{index}");
        errors
            .iter()
            .filter(|error| error.schema_path == exact || error.schema_path.starts_with(prefix.as_str()))
            .cloned()
            .collect()
    };
    let literals: Vec<Option<Vec<Value>>> = variants.iter().map(literal_values).collect();
    if literals.iter().all(Option::is_some) {
        let mut flat: Vec<Value> = Vec::new();
        for values in literals.into_iter().flatten() {
            for item in values {
                if !flat.iter().any(|existing| js_deep_equal(existing, &item)) {
                    flat.push(item);
                }
            }
        }
        return vec![format!(
            "{path}: expected one of {}, got {}",
            flat.iter().map(js_json_stringify).collect::<Vec<_>>().join(", "),
            js_json_stringify_opt(actual.as_ref())
        )];
    }
    let mut variant: Option<usize> = None;
    if actual.as_ref().map(is_record).unwrap_or(false) && !kinds.is_empty() {
        let kind = actual.as_ref().and_then(|value| value.get("kind"));
        variant = variants.iter().position(|candidate| match kind {
            Some(kind) => kinds_of(candidate).iter().any(|candidate_kind| js_deep_equal(candidate_kind, kind)),
            None => false,
        });
        if variant.is_none() {
            return vec![format!(
                "{path}/kind: expected one of {}, got {}",
                kinds.iter().map(js_json_stringify).collect::<Vec<_>>().join(", "),
                match kind {
                    Some(kind) => js_json_stringify(kind),
                    None => "nothing".to_string(),
                }
            )];
        }
    } else {
        let mut candidates: Vec<(usize, usize, usize)> = variants
            .iter()
            .enumerate()
            .map(|(index, _)| {
                let nested = in_variant(index);
                let mismatched = nested.iter().filter(|error| error.keyword == "const" || error.keyword == "enum").count();
                (index, mismatched, nested.len())
            })
            .filter(|(index, _, _)| matches_type(&variants[*index], actual.as_ref()))
            .collect();
        candidates.sort_by(|left, right| left.1.cmp(&right.1).then(left.2.cmp(&right.2)));
        variant = candidates.first().map(|candidate| candidate.0);
    }
    let nested = variant.map(in_variant).unwrap_or_default();
    if nested.is_empty() {
        return vec![format!("{path}: expected {}, got {}", expectation(&node), json_type(actual.as_ref()))];
    }
    let mut messages = format_schema_errors(root, value, &nested, format!("{base}/anyOf/{}", variant.unwrap_or(0)).len());
    let description = node.get("description");
    if kinds.is_empty() {
        if let Some(description) = description.and_then(Value::as_str) {
            messages.push(format!("({description})"));
        }
    }
    messages
}

fn format_schema_errors(root: &Value, value: &Value, errors: &[SchemaError], offset: usize) -> Vec<String> {
    let mut messages: Vec<String> = Vec::new();
    let mut unions: Vec<String> = Vec::new();
    let rejected: Vec<&str> = errors.iter().filter(|error| error.keyword == "boolean").map(|error| error.instance_path.as_str()).collect();
    for error in errors {
        let search = error.schema_path.get(offset..).unwrap_or("");
        if let Some(relative) = search.find("/anyOf/") {
            let base = &error.schema_path[..offset + relative];
            if !unions.iter().any(|union| union == base) {
                unions.push(base.to_string());
            }
        } else if error.keyword == "anyOf" {
            if !unions.contains(&error.schema_path) {
                unions.push(error.schema_path.clone());
            }
        } else if error.keyword != "additionalProperties"
            || !rejected.iter().any(|rejected_path| {
                let prefix = format!("{}/", error.instance_path);
                rejected_path.starts_with(prefix.as_str())
            })
        {
            messages.push(format_schema_error(root, value, error));
        }
    }
    for base in unions {
        let prefix = format!("{base}/anyOf/");
        let variants: Vec<SchemaError> = errors
            .iter()
            .filter(|error| error.schema_path.starts_with(prefix.as_str()))
            .cloned()
            .collect();
        messages.extend(format_union_errors(root, value, &base, &variants));
    }
    let mut unique: Vec<String> = Vec::new();
    for message in messages {
        if !unique.contains(&message) {
            unique.push(message);
        }
    }
    unique
}

// ---------------------------------------------------------------------------
// Operation parameters
// ---------------------------------------------------------------------------

fn alternatives_clause(operation: &str) -> String {
    let Some(parameters) = browser_operation_parameters_entry(operation) else {
        return String::new();
    };
    if parameters.alternatives.len() < 2 {
        return String::new();
    }
    if parameters.alternatives.iter().all(|fields| !fields.is_empty()) {
        let mut flat: Vec<&str> = Vec::new();
        for fields in &parameters.alternatives {
            for field in fields {
                if !flat.contains(&field.as_str()) {
                    flat.push(field);
                }
            }
        }
        return format!("; supply exactly one of {}", flat.join(", "));
    }
    let branches = operation_branch_indices(operation);
    parameters
        .alternatives
        .iter()
        .enumerate()
        .map(|(index, fields)| {
            if fields.is_empty() {
                return String::new();
            }
            let Some(own) = branches.get(index) else {
                return String::new();
            };
            let mut conflicts: Vec<String> = Vec::new();
            for branch in &branches {
                if branch == own {
                    continue;
                }
                if let Some(properties) = requests()[*branch].get("properties").and_then(Value::as_object) {
                    for key in properties.keys() {
                        if accepts_field(&requests()[*branch], key) && !accepts_field(&requests()[*own], key) && !conflicts.contains(key) {
                            conflicts.push(key.clone());
                        }
                    }
                }
            }
            if conflicts.is_empty() {
                String::new()
            } else {
                format!("; {} cannot be combined with {}", fields.join(", "), conflicts.join(", "))
            }
        })
        .collect()
}

pub fn browser_operation_parameters(operation: &str) -> String {
    let parameters = browser_operation_parameters_entry(operation).unwrap_or_else(|| panic!("unknown browser operation: {operation}"));
    let selection = alternatives_clause(operation);
    format!(
        "{operation}: required [protocol, operation{}]; optional [{}]{}.",
        if parameters.required.is_empty() { String::new() } else { format!(", {}", parameters.required.join(", ")) },
        parameters.optional.join(", "),
        selection
    )
}

fn accepts_field(branch: &Value, key: &str) -> bool {
    branch
        .get("properties")
        .and_then(|properties| properties.get(key))
        .map(|property| property.get("not").is_none())
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Request normalization and validation
// ---------------------------------------------------------------------------

fn js_trim(text: &str) -> &str {
    text.trim_matches(|ch: char| {
        matches!(
            ch,
            '\u{0009}' | '\u{000A}' | '\u{000B}' | '\u{000C}' | '\u{000D}' | '\u{0020}' | '\u{00A0}' | '\u{1680}'
                | '\u{2000}'..='\u{200A}'
                | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
        )
    })
}

fn normalize_scope(scope: &str) -> Value {
    let text = js_trim(scope);
    if text == "viewport" || text == "document" {
        return json!({ "kind": text });
    }
    if !text.starts_with('{') {
        return Value::String(scope.to_string());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(parsed) if is_record(&parsed) => parsed,
        _ => Value::String(scope.to_string()),
    }
}

fn normalize_browser_run_request(value: &Value) -> Value {
    let Some(object) = value.as_object() else {
        return value.clone();
    };
    let Some(operation) = object.get("operation").and_then(Value::as_str) else {
        return value.clone();
    };
    if operation != "page.text.snapshot" && operation != "page.elements.snapshot" {
        return value.clone();
    }
    match object.get("scope") {
        Some(Value::String(scope)) => {
            let mut normalized = object.clone();
            normalized.insert("scope".to_string(), normalize_scope(scope));
            Value::Object(normalized)
        }
        _ => value.clone(),
    }
}
fn runtime_problems(value: &Map<String, Value>, options: &BrowserRunRequestOptions) -> Vec<String> {
    let url = value.get("url");
    let query = value.get("query");
    let mut problems: Vec<String> = Vec::new();
    if let Some(Value::String(url_text)) = url {
        if browser_address_kind(js_trim(url_text)) == BrowserAddressKind::Search && !options.is_local_file_address(url_text) {
            problems.push(format!(
                "/url: {} is not an http(s) URL or host name; send the full URL, such as https://example.com/, or use query to search.",
                js_json_stringify(&Value::String(url_text.clone()))
            ));
        }
    }
    if let Some(Value::String(query_text)) = query {
        if js_trim(query_text).is_empty() {
            problems.push("/query: must contain a non-whitespace character.".to_string());
        }
    }
    if url.is_some() && query.is_some() {
        problems.push("Send either url or query, not both.".to_string());
    }
    problems
}

pub fn as_browser_run_request(value: &Value) -> Option<Value> {
    as_browser_run_request_with(value, &BrowserRunRequestOptions::default())
}

pub fn as_browser_run_request_with(value: &Value, options: &BrowserRunRequestOptions) -> Option<Value> {
    let request = normalize_browser_run_request(value);
    if !check_schema(browser_run_input_schema(), &request) {
        return None;
    }
    let object = request.as_object()?;
    if !runtime_problems(object, options).is_empty() {
        return None;
    }
    Some(request)
}

fn describe_operation_errors(operation: &str, value: &Map<String, Value>) -> Vec<String> {
    let keys: Vec<&str> = ordered_keys(value).into_iter().map(String::as_str).filter(|key| *key != "protocol" && *key != "operation").collect();
    let instance = Value::Object(value.clone());
    let mut candidates: Vec<(usize, Vec<String>, Vec<String>, Vec<SchemaError>)> = operation_branch_indices(operation)
        .into_iter()
        .map(|index| {
            let branch = &requests()[index];
            let extra: Vec<String> = keys.iter().filter(|key| !accepts_field(branch, key)).map(|key| (*key).to_string()).collect();
            let missing: Vec<String> = required_keys(branch).into_iter().filter(|key| !value.contains_key(key)).collect();
            let mut context = ErrorContext::new();
            error_schema(&mut context, branch, "#", "", &instance);
            (index, extra, missing, context.errors)
        })
        .collect();
    candidates.sort_by(|left, right| {
        left.1
            .len()
            .cmp(&right.1.len())
            .then(left.2.len().cmp(&right.2.len()))
            .then(left.3.len().cmp(&right.3.len()))
    });
    let Some((branch_index, extra, missing, errors)) = candidates.into_iter().next() else {
        return Vec::new();
    };
    let Some(parameters) = browser_operation_parameters_entry(operation) else {
        return Vec::new();
    };
    if !extra.is_empty() {
        let kept: Vec<String> = keys
            .iter()
            .filter(|key| !extra.contains(&(*key).to_string()) && !parameters.required.contains(&(*key).to_string()))
            .map(|key| (*key).to_string())
            .collect();
        return vec![format!("{} cannot be combined with {}.", extra.join(", "), kept.join(", "))];
    }
    if !missing.is_empty() {
        let mut flat: Vec<&str> = Vec::new();
        for fields in &parameters.alternatives {
            for field in fields {
                if !flat.contains(&field.as_str()) {
                    flat.push(field);
                }
            }
        }
        return vec![format!("Supply exactly one of {}.", flat.join(", "))];
    }
    format_schema_errors(&requests()[branch_index], &instance, &errors, 0)
}

pub fn describe_invalid_browser_run_request(input: &Value) -> String {
    describe_invalid_browser_run_request_with(input, &BrowserRunRequestOptions::default())
}

pub fn describe_invalid_browser_run_request_with(input: &Value, options: &BrowserRunRequestOptions) -> String {
    let prefix = format!("Invalid {BROWSER_AUTOMATION_PROTOCOL} request.");
    let value = normalize_browser_run_request(input);
    let Some(object) = value.as_object() else {
        return format!("{prefix} Expected an object with protocol and operation.");
    };
    if object.get("protocol").and_then(Value::as_str) != Some(BROWSER_AUTOMATION_PROTOCOL) {
        return format!("{prefix} protocol must be \"{BROWSER_AUTOMATION_PROTOCOL}\".");
    }
    let operation = object.get("operation").and_then(Value::as_str).filter(|operation| browser_operation_parameters_entry(operation).is_some());
    let Some(operation) = operation else {
        return format!("{prefix} operation must be one of: {}.", browser_operations().join(", "));
    };
    let parameters = browser_operation_parameters_entry(operation).expect("known operation");
    let missing: Vec<&str> = parameters.required.iter().filter(|key| !object.contains_key(key.as_str())).map(String::as_str).collect();
    let mut allowed: Vec<&str> = vec!["protocol", "operation"];
    allowed.extend(parameters.required.iter().map(String::as_str));
    allowed.extend(parameters.optional.iter().map(String::as_str));
    let unexpected: Vec<&str> = ordered_keys(object).into_iter().map(String::as_str).filter(|key| !allowed.contains(key)).collect();
    let mut problems: Vec<String> = Vec::new();
    if !missing.is_empty() {
        problems.push(format!("Missing required parameters: {}.", missing.join(", ")));
    }
    if !unexpected.is_empty() {
        problems.push(format!("Unexpected parameters: {}.", unexpected.join(", ")));
    }
    if missing.contains(&"tabId") {
        problems.push("Get tabId from browser.get_state or browser.create_tab and include it explicitly.".to_string());
    }
    if problems.is_empty() {
        problems.extend(describe_operation_errors(operation, object));
        problems.extend(runtime_problems(object, options));
    }
    format!("{prefix} {} {}", problems.join(" "), browser_operation_parameters(operation))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const P: &str = BROWSER_AUTOMATION_PROTOCOL;

    #[core::prelude::v1::test]
    fn builds_the_operation_table_from_every_request_branch() {
        assert_eq!(browser_operations().len(), 42);
        assert_eq!(browser_operations()[0], "browser.get_history");
        assert_eq!(browser_operations()[41], "page.dialog.respond");
        assert_eq!(operation_branch_indices("page.text.snapshot"), vec![20, 21]);
        assert_eq!(operation_branch_indices("page.element.select_option"), vec![39, 40, 41]);
        assert!(browser_operation_parameters_entry("browser.destroy_everything").is_none());
        assert_eq!(browser_run_input_schema()["type"], json!("object"));
        assert_eq!(browser_run_input_schema()["required"], json!(["protocol", "operation"]));
        assert_eq!(browser_run_input_schema()["anyOf"].as_array().unwrap().len(), 46);
    }

    #[core::prelude::v1::test]
    fn summarizes_operation_parameters() {
        assert_eq!(
            browser_operation_parameters("page.text.snapshot"),
            "page.text.snapshot: required [protocol, operation, tabId]; optional [scope, maxChars, cursor]; cursor cannot be combined with scope, maxChars."
        );
        assert_eq!(
            browser_operation_parameters("page.elements.snapshot"),
            "page.elements.snapshot: required [protocol, operation, tabId]; optional [scope, filter, limit, maxChars, cursor]; cursor cannot be combined with scope, filter, limit, maxChars."
        );
        assert!(browser_operation_parameters("page.element.select_option").contains("; supply exactly one of value, label, index."));
        assert_eq!(browser_operation_parameters("tab.navigate"), "tab.navigate: required [protocol, operation, tabId, url]; optional [].");
        assert_eq!(browser_operation_parameters("browser.get_state"), "browser.get_state: required [protocol, operation]; optional [].");
    }

    #[core::prelude::v1::test]
    fn accepts_first_wave_operations() {
        let valid = [
            json!({ "protocol": P, "operation": "browser.get_history" }),
            json!({ "protocol": P, "operation": "tab.set_device_mode", "tabId": "tab-1", "device": { "enabled": false } }),
            json!({ "protocol": P, "operation": "browser.create_tab", "url": "https://example.com/" }),
            json!({ "protocol": P, "operation": "browser.create_tab", "query": "biomap company" }),
            json!({ "protocol": P, "operation": "tab.navigate", "tabId": "tab-1", "url": "https://example.com/" }),
            json!({ "protocol": P, "operation": "tab.wait_for_load", "tabId": "tab-1", "state": "dom_ready", "timeoutMs": 5000 }),
            json!({ "protocol": P, "operation": "page.visual.click", "tabId": "tab-1", "snapshotId": "visual-1", "x": 10, "y": 20 }),
            json!({ "protocol": P, "operation": "page.visual.drag_path", "tabId": "tab-1", "snapshotId": "visual-1", "points": [{ "x": 10, "y": 20 }, { "x": 80, "y": 90 }, { "x": 10, "y": 20 }], "button": "left", "durationMs": 500, "modifiers": ["Shift"] }),
            json!({ "protocol": P, "operation": "page.visual.press_key", "tabId": "tab-1", "keys": ["ControlOrMeta", "A"] }),
            json!({ "protocol": P, "operation": "page.element.fill", "tabId": "tab-1", "snapshotId": "elements-1", "ref": "e1", "text": "hello" }),
            json!({ "protocol": P, "operation": "page.dialog.respond", "tabId": "tab-1", "dialogId": "dialog-1", "accept": false }),
        ];
        for request in valid {
            assert_eq!(as_browser_run_request(&request), Some(request.clone()), "{request}");
        }
        for selector in [json!({ "value": "" }), json!({ "label": "Medium" }), json!({ "index": 0 })] {
            let mut request = json!({ "protocol": P, "operation": "page.element.select_option", "tabId": "tab-1", "snapshotId": "elements-1", "ref": "e1" });
            for (key, value) in selector.as_object().unwrap() {
                request.as_object_mut().unwrap().insert(key.clone(), value.clone());
            }
            assert_eq!(as_browser_run_request(&request), Some(request.clone()), "{request}");
        }
    }

    #[core::prelude::v1::test]
    fn rejects_unknown_ambiguous_and_unbounded_inputs() {
        let invalid = [
            json!({ "protocol": P, "operation": "browser.destroy_everything" }),
            json!({ "protocol": P, "operation": "tab.navigate", "tabId": "tab-1" }),
            json!({ "protocol": P, "operation": "browser.get_state", "extra": true }),
            json!({ "protocol": P, "operation": "page.dialog.respond", "tabId": "tab-1", "dialogId": "dialog-1" }),
            json!({ "protocol": P, "operation": "page.dialog.respond", "tabId": "tab-1", "dialogId": "dialog-1", "accept": true, "files": [] }),
            json!({ "protocol": P, "operation": "tab.wait_for_load", "tabId": "tab-1", "state": "idle", "timeoutMs": 1 }),
            json!({ "protocol": P, "operation": "page.element.select_option", "tabId": "tab-1", "snapshotId": "elements-1", "ref": "e1", "value": "m", "label": "Medium" }),
            json!({ "protocol": P, "operation": "page.element.select_option", "tabId": "tab-1", "snapshotId": "elements-1", "ref": "e1" }),
            json!({ "protocol": P, "operation": "tab.reload", "tabId": "" }),
            json!({ "protocol": P, "operation": "tab.reload", "tabId": "x".repeat(129) }),
            json!({ "protocol": P, "operation": "tab.reload", "tabId": "invalid id" }),
            json!({ "protocol": P, "operation": "page.visual.press_key", "tabId": "tab-1", "keys": [] }),
            json!({ "protocol": P, "operation": "page.visual.press_key", "tabId": "tab-1", "keys": ["x".repeat(33)] }),
            json!({ "protocol": P, "operation": "page.visual.drag", "tabId": "tab-1", "snapshotId": "s-1", "from": { "x": 0, "y": 0, "extra": true }, "to": { "x": 1, "y": 1 } }),
            // `Type.Integer({ minimum: 0 })` has no upper bound, so large integers
            // are valid; only negative or fractional indexes are rejected.
            json!({ "protocol": P, "operation": "page.element.select_option", "tabId": "tab-1", "snapshotId": "s-1", "ref": "e-1", "index": -1 }),
            json!({ "protocol": P, "operation": "page.element.select_option", "tabId": "tab-1", "snapshotId": "s-1", "ref": "e-1", "index": 1.5 }),
            json!({ "protocol": P, "operation": "browser.switch_tab" }),
            json!({ "protocol": P, "operation": "browser.switch_tab", "tabId": "tab-1", "url": "https://example.com" }),
        ];
        for request in invalid {
            assert!(as_browser_run_request(&request).is_none(), "{request}");
        }
    }

    #[core::prelude::v1::test]
    fn normalizes_snapshot_scopes() {
        let text = json!({ "protocol": P, "operation": "page.text.snapshot", "tabId": "tab-1" });
        for (scope, expected) in [
            (json!("{\"kind\":\"document\"}"), json!({ "kind": "document" })),
            (json!("{\"kind\":\"element\",\"snapshotId\":\"elements-1\",\"ref\":\"e1\"}"), json!({ "kind": "element", "snapshotId": "elements-1", "ref": "e1" })),
            (json!(" document "), json!({ "kind": "document" })),
            (json!("viewport"), json!({ "kind": "viewport" })),
        ] {
            let mut request = text.clone();
            request.as_object_mut().unwrap().insert("scope".to_string(), scope);
            let parsed = as_browser_run_request(&request).expect("normalized scope");
            assert_eq!(parsed["scope"], expected);
        }
        let elements = json!({ "protocol": P, "operation": "page.elements.snapshot", "tabId": "tab-1", "scope": "{\"kind\":\"viewport\"}", "limit": 20 });
        assert_eq!(as_browser_run_request(&elements).unwrap()["scope"], json!({ "kind": "viewport" }));
        for (request, scope) in [
            (text.clone(), json!("page")),
            (text.clone(), json!("{\"kind\":\"page\"}")),
            (text.clone(), json!("{\"kind\":")),
            (text.clone(), json!({ "kind": "element", "ref": "e1" })),
            (json!({ "protocol": P, "operation": "page.elements.snapshot", "tabId": "tab-1" }), json!({ "kind": "element", "snapshotId": "elements-1", "ref": "e1" })),
            (json!({ "protocol": P, "operation": "page.elements.snapshot", "tabId": "tab-1" }), json!("element")),
        ] {
            let mut request = request;
            request.as_object_mut().unwrap().insert("scope".to_string(), scope.clone());
            assert!(as_browser_run_request(&request).is_none(), "scope {scope}");
        }
        let typed = json!({ "protocol": P, "operation": "page.visual.type_text", "tabId": "tab-1", "text": "{\"kind\":\"document\"}" });
        assert_eq!(as_browser_run_request(&typed), Some(typed.clone()));
        let mut both = text;
        both.as_object_mut().unwrap().insert("scope".to_string(), json!({ "kind": "document" }));
        both.as_object_mut().unwrap().insert("cursor".to_string(), json!("cursor-1"));
        assert!(as_browser_run_request(&both).is_none());
    }

    #[core::prelude::v1::test]
    fn enforces_runtime_url_and_query_rules() {
        let local = BrowserRunRequestOptions { isLocalFileAddress: Some(Rc::new(|value: &str| value.starts_with('/'))) };
        let request = json!({ "protocol": P, "operation": "tab.navigate", "tabId": "tab-1", "url": "/Users/me/notes.html" });
        assert!(as_browser_run_request(&request).is_none());
        assert!(describe_invalid_browser_run_request(&request).contains("is not an http(s) URL or host name"));
        assert_eq!(as_browser_run_request_with(&request, &local), Some(request.clone()));
        let mut notes = request.clone();
        notes.as_object_mut().unwrap().insert("url".to_string(), json!("my notes"));
        assert!(as_browser_run_request_with(&notes, &local).is_none());

        for url in [
            "https://www.google.com/search?q=biomap+company",
            "http://example.com",
            " https://example.com/ ",
            "example.com",
            "www.google.com/search?q=biomap",
            "localhost:5174/test",
            "127.0.0.1:58627",
            "intranet:8080",
        ] {
            let request = json!({ "protocol": P, "operation": "tab.navigate", "tabId": "tab-1", "url": url });
            assert_eq!(as_browser_run_request(&request), Some(request.clone()), "{url}");
        }

        for request in [
            json!({ "protocol": P, "operation": "tab.search", "tabId": "tab-1", "query": "" }),
            json!({ "protocol": P, "operation": "tab.search", "tabId": "tab-1", "query": "x".repeat(1025) }),
            json!({ "protocol": P, "operation": "tab.search", "tabId": "tab-1" }),
            json!({ "protocol": P, "operation": "tab.search", "query": "biomap" }),
            json!({ "protocol": P, "operation": "tab.search", "tabId": "tab-1", "query": 42 }),
            json!({ "protocol": P, "operation": "browser.create_tab", "query": "" }),
            json!({ "protocol": P, "operation": "tab.navigate", "tabId": "tab-1", "url": "https://example.com/", "query": "biomap" }),
        ] {
            assert!(as_browser_run_request(&request).is_none(), "{request}");
        }

        for query in ["biomap company", "h", "[    ", " leading and trailing ", "a&b=c#d?e", "北京 天气", "x".repeat(1024).as_str()] {
            for request in [
                json!({ "protocol": P, "operation": "tab.search", "tabId": "tab-1", "query": query }),
                json!({ "protocol": P, "operation": "browser.create_tab", "query": query }),
            ] {
                assert_eq!(as_browser_run_request(&request), Some(request.clone()), "{query}");
            }
        }

        for request in [
            json!({ "protocol": P, "operation": "tab.search", "tabId": "tab-1", "query": " " }),
            json!({ "protocol": P, "operation": "tab.search", "tabId": "tab-1", "query": "  \n\t" }),
            json!({ "protocol": P, "operation": "browser.create_tab", "query": "\u{a0} " }),
        ] {
            assert!(as_browser_run_request(&request).is_none(), "{request}");
            assert!(describe_invalid_browser_run_request(&request).contains("/query: must contain a non-whitespace character."));
        }

        let both = json!({ "protocol": P, "operation": "browser.create_tab", "url": "https://example.com/", "query": "biomap" });
        assert!(describe_invalid_browser_run_request(&both).contains("Send either url or query, not both."));
        let search_text = json!({ "protocol": P, "operation": "browser.create_tab", "url": "biomap company" });
        assert!(describe_invalid_browser_run_request(&search_text).contains("or use query to search"));
    }

    #[core::prelude::v1::test]
    fn validates_device_mode_branches() {
        let valid = [
            json!({ "enabled": false }),
            json!({ "enabled": true, "profileId": "iphone-16-pro", "orientation": "portrait", "scaleMode": "fit" }),
            json!({ "enabled": true, "profileId": "iphone-16-pro", "orientation": "landscape", "scaleMode": "fixed", "scale": 0.5 }),
            json!({ "enabled": true, "profileId": "responsive", "orientation": "portrait", "width": 390, "height": 844, "scaleMode": "fit" }),
            json!({ "enabled": true, "profileId": "responsive", "orientation": "landscape", "width": 844, "height": 390, "scaleMode": "fixed", "scale": 1 }),
        ];
        for device in valid {
            let request = json!({ "protocol": P, "operation": "tab.set_device_mode", "tabId": "tab-1", "device": device });
            assert_eq!(as_browser_run_request(&request), Some(request.clone()), "{request}");
            let mut extra = request.clone();
            extra["device"].as_object_mut().unwrap().insert("extra".to_string(), json!(true));
            assert!(as_browser_run_request(&extra).is_none());
        }
        let invalid = [
            json!({ "enabled": true, "profileId": "responsive", "orientation": "portrait", "scaleMode": "fit" }),
            json!({ "enabled": true, "profileId": "iphone-16", "width": 390, "height": 844, "orientation": "portrait", "scaleMode": "fit" }),
            json!({ "enabled": true, "profileId": "iphone-16", "orientation": "portrait", "scaleMode": "fixed" }),
            json!({ "enabled": false, "width": 390 }),
            json!({ "enabled": true, "profileId": "unknown", "orientation": "portrait", "scaleMode": "fit" }),
        ];
        for device in invalid {
            let request = json!({ "protocol": P, "operation": "tab.set_device_mode", "tabId": "tab-1", "device": device });
            assert!(as_browser_run_request(&request).is_none(), "{request}");
        }
        let described = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "tab.set_device_mode", "tabId": "tab-1", "device": { "enabled": true } }));
        assert!(described.contains("/device: must have required properties"));
        assert!(described.contains("Enabling requires profileId"));
        assert!(!described.contains("expected false"));
    }

    #[core::prelude::v1::test]
    fn validates_drag_paths_and_key_chords() {
        let drag = |points: Value| json!({ "protocol": P, "operation": "page.visual.drag_path", "tabId": "tab-1", "snapshotId": "s-1", "points": points });
        let short = drag(json!([{ "x": 1, "y": 1 }]));
        assert!(as_browser_run_request(&short).is_none());
        assert!(describe_invalid_browser_run_request(&short).contains("/points: must not have fewer than 2 items"));
        let long: Vec<Value> = (0..501).map(|x| json!({ "x": x, "y": 0 })).collect();
        let long = drag(Value::Array(long));
        assert!(as_browser_run_request(&long).is_none());
        assert!(describe_invalid_browser_run_request(&long).contains("/points: must not have more than 500 items"));
        let typed = drag(json!([{ "x": 1, "y": 1 }, { "x": "a", "y": 2 }]));
        assert!(describe_invalid_browser_run_request(&typed).contains("/points/1/x: expected a number, got a string"));
        let incomplete = drag(json!([{ "x": 1, "y": 1 }, { "x": 2 }]));
        assert!(describe_invalid_browser_run_request(&incomplete).contains("/points/1: must have required properties y"));
        let key = json!({ "protocol": P, "operation": "page.visual.press_key", "tabId": "tab-1", "keys": [""] });
        assert!(describe_invalid_browser_run_request(&key).contains("/keys/0"));
    }

    #[core::prelude::v1::test]
    fn describes_missing_and_unexpected_parameters() {
        assert!(describe_invalid_browser_run_request(&json!(42)).contains("Expected an object with protocol and operation."));
        assert!(describe_invalid_browser_run_request(&json!({ "protocol": "x", "operation": "tab.reload" })).contains("protocol must be \"kimi.browser/1.0.0\"."));
        assert!(describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "nope" })).contains("operation must be one of: browser.get_history, "));
        let missing_tab = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "tab.navigate", "url": "https://example.com/" }));
        assert!(missing_tab.contains("Missing required parameters: tabId."));
        assert!(missing_tab.contains("Get tabId from browser.get_state or browser.create_tab and include it explicitly."));
        let unexpected = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "browser.switch_tab", "tabId": "tab-1", "url": "https://example.com" }));
        assert!(unexpected.contains("Unexpected parameters: url."));
    }

    #[core::prelude::v1::test]
    fn formats_type_and_literal_union_errors() {
        let hover = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "page.visual.hover", "tabId": "tab-1", "snapshotId": "s-1", "x": "wrong", "y": 2 }));
        assert!(hover.contains("/x: expected a number, got a string"), "{hover}");
        let load = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "tab.wait_for_load", "tabId": "tab-1", "state": "idle" }));
        assert!(load.contains("/state: expected one of \"committed\", \"dom_ready\", \"complete\", got \"idle\""), "{load}");
        let click = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "page.visual.click", "tabId": "tab-1", "snapshotId": "visual-1", "x": 1, "y": 2, "button": "back", "clickCount": 3 }));
        assert!(click.contains("/button: expected one of \"left\", \"right\", \"middle\", got \"back\""), "{click}");
        assert!(click.contains("/clickCount: expected one of 1, 2, got 3"), "{click}");
        let timeout = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "page.wait_for", "tabId": "tab-1", "condition": { "kind": "url", "value": "https://example.com/", "match": "exact" }, "timeoutMs": 60000 }));
        assert!(timeout.contains("/timeoutMs: must be <= 30000"), "{timeout}");
    }

    #[core::prelude::v1::test]
    fn formats_scope_and_condition_errors() {
        let text = json!({ "protocol": P, "operation": "page.text.snapshot", "tabId": "tab-1", "scope": "everything", "maxChars": 12000 });
        let message = describe_invalid_browser_run_request(&text);
        assert!(
            message.contains("/scope: expected an object like {\"kind\":\"viewport\"}, {\"kind\":\"document\"} or {\"kind\":\"element\",\"snapshotId\":\"<snapshotId>\",\"ref\":\"<ref>\"}, got a string"),
            "{message}"
        );
        let elements = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "page.elements.snapshot", "tabId": "tab-1", "scope": "everything" }));
        assert!(elements.contains("/scope: expected an object like {\"kind\":\"viewport\"} or {\"kind\":\"document\"}, got a string"), "{elements}");
        let numeric = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "page.text.snapshot", "tabId": "tab-1", "scope": 42 }));
        assert!(numeric.contains("/scope: expected an object like {\"kind\":\"viewport\"}"), "{numeric}");
        let kind = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "page.text.snapshot", "tabId": "tab-1", "scope": { "kind": "page" } }));
        assert!(kind.contains("/scope/kind: expected one of \"viewport\", \"document\", \"element\", got \"page\""), "{kind}");
        let missing = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "page.text.snapshot", "tabId": "tab-1", "scope": { "kind": "element", "ref": "e1" } }));
        assert!(missing.contains("/scope: must have required properties snapshotId"), "{missing}");
        let element_scope = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "page.elements.snapshot", "tabId": "tab-1", "scope": { "kind": "element" } }));
        assert!(element_scope.contains("/scope/kind: expected one of \"viewport\", \"document\", got \"element\""), "{element_scope}");
        let combined = describe_invalid_browser_run_request(&json!({ "protocol": P, "operation": "page.text.snapshot", "tabId": "tab-1", "scope": { "kind": "document" }, "cursor": "cursor-1" }));
        assert!(combined.contains("cursor cannot be combined with scope."), "{combined}");

        let wait = json!({ "protocol": P, "operation": "page.wait_for", "tabId": "tab-1" });
        let mut text_wait = wait.clone();
        text_wait.as_object_mut().unwrap().insert("condition".to_string(), json!({ "kind": "text", "text": "Saved" }));
        let message = describe_invalid_browser_run_request(&text_wait);
        assert!(message.contains("/condition: must have required properties state"), "{message}");
        assert!(!message.contains("locator"), "{message}");
        assert!(!message.contains("must be equal to constant"), "{message}");
        let mut string_condition = wait;
        string_condition.as_object_mut().unwrap().insert("condition".to_string(), json!("url"));
        assert!(describe_invalid_browser_run_request(&string_condition).contains("/condition: expected an object like {\"kind\":\"element\""));
    }

    #[core::prelude::v1::test]
    fn formats_selector_and_disambiguation_errors() {
        let select = json!({ "protocol": P, "operation": "page.element.select_option", "tabId": "tab-1", "snapshotId": "elements-1", "ref": "e1" });
        assert!(describe_invalid_browser_run_request(&select).contains("Supply exactly one of value, label, index."));
        let mut ambiguous = select.clone();
        ambiguous.as_object_mut().unwrap().insert("value".to_string(), json!("a"));
        ambiguous.as_object_mut().unwrap().insert("label".to_string(), json!("A"));
        assert!(describe_invalid_browser_run_request(&ambiguous).contains("label cannot be combined with value."));
        let mut extra = select.clone();
        extra.as_object_mut().unwrap().insert("index".to_string(), json!(0));
        extra.as_object_mut().unwrap().insert("value".to_string(), json!("a"));
        assert!(describe_invalid_browser_run_request(&extra).contains("index cannot be combined with value."));
        let mut negative = select.clone();
        negative.as_object_mut().unwrap().insert("index".to_string(), json!(-1));
        assert!(describe_invalid_browser_run_request(&negative).contains("/index: must be >= 0"));
        let mut fractional = select;
        fractional.as_object_mut().unwrap().insert("index".to_string(), json!(0.5));
        assert!(describe_invalid_browser_run_request(&fractional).contains("/index: expected an integer, got a number"));
        let mut huge = json!({ "protocol": P, "operation": "page.element.select_option", "tabId": "tab-1", "snapshotId": "elements-1", "ref": "e1" });
        huge.as_object_mut().unwrap().insert("index".to_string(), json!(9007199254740992_i64));
        assert_eq!(as_browser_run_request(&huge), Some(huge.clone()));
    }

    #[core::prelude::v1::test]
    fn check_and_error_engines_agree_on_shared_keywords() {
        let schema = json!({
            "type": "object",
            "required": ["a"],
            "additionalProperties": false,
            "properties": {
                "a": { "type": "string", "minLength": 2, "enum": ["ab", "cd"] },
                "b": { "type": "array", "items": { "type": "integer" }, "minItems": 1, "maxItems": 2, "uniqueItems": true }
            }
        });
        assert!(check_schema(&schema, &json!({ "a": "ab", "b": [1, 2] })));
        for value in [
            json!({ "a": "ab", "b": [1, 2], "c": true }),
            json!({ "b": [1] }),
            json!({ "a": "ef" }),
            json!({ "a": "ab", "b": [] }),
            json!({ "a": "ab", "b": [1, 1] }),
            json!({ "a": "ab", "b": [1, 2, 3] }),
            json!({ "a": "ab", "b": [1.5] }),
        ] {
            assert!(!check_schema(&schema, &value), "{value}");
            let mut context = ErrorContext::new();
            assert!(!error_schema(&mut context, &schema, "#", "", &value), "{value}");
            assert!(!context.errors.is_empty(), "{value}");
        }
        let mut context = ErrorContext::new();
        assert!(!error_schema(&mut context, &schema, "#", "", &json!({ "a": "ab", "b": [1, 1, 3] })));
        let messages: Vec<String> = context.errors.iter().map(|error| format_schema_error(&schema, &json!({ "a": "ab", "b": [1, 1, 3] }), error)).collect();
        assert!(messages.iter().any(|message| message.contains("/b: must not have duplicate items")), "{messages:?}");
        assert!(messages.iter().any(|message| message.contains("/b: must not have more than 2 items")), "{messages:?}");
    }
}
