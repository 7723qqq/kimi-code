use serde_json::Value;

fn gbnf_string_literal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Compiler {
    rules: Vec<String>,
    seq: usize,
}

impl Compiler {
    fn alloc_rule(&mut self, prefix: &str, body: String) -> String {
        self.seq += 1;
        let name = format!("{prefix}-{}", self.seq);
        self.rules.push(format!("{name} ::= {body}"));
        name
    }

    fn compile(&mut self, node: &Value) -> String {
        if let Some(cval) = node.get("const") {
            let lit = serde_json::to_string(cval).unwrap_or_else(|_| "\"\"".into());
            return self.alloc_rule("const", gbnf_string_literal(&lit));
        }
        let variants = node
            .get("anyOf")
            .and_then(Value::as_array)
            .or_else(|| node.get("oneOf").and_then(Value::as_array));
        if let Some(vars) = variants {
            let alts: Vec<String> = vars
                .iter()
                .filter(|item| item.is_object())
                .map(|item| self.compile(item))
                .collect();
            if !alts.is_empty() {
                return self.alloc_rule("union", format!("({})", alts.join(" | ")));
            }
        }
        if let Some(enums) = node.get("enum").and_then(Value::as_array) {
            if !enums.is_empty() {
                let alts: Vec<String> = enums
                    .iter()
                    .map(|val| {
                        let lit = serde_json::to_string(val).unwrap_or_else(|_| "\"\"".into());
                        gbnf_string_literal(&lit)
                    })
                    .collect();
                return self.alloc_rule("enum", format!("({})", alts.join(" | ")));
            }
        }
        if let Some(kind_arr) = node.get("type").and_then(Value::as_array) {
            let alts: Vec<String> = kind_arr
                .iter()
                .filter_map(Value::as_str)
                .map(|entry| {
                    let mut cloned = node.clone();
                    if let Some(obj) = cloned.as_object_mut() {
                        obj.insert("type".to_string(), Value::String(entry.to_string()));
                    }
                    self.compile(&cloned)
                })
                .collect();
            if !alts.is_empty() {
                return self.alloc_rule("type", format!("({})", alts.join(" | ")));
            }
        }
        match node.get("type").and_then(Value::as_str) {
            Some("string") => "string".into(),
            Some("boolean") => "boolean".into(),
            Some("integer") => "integer".into(),
            Some("number") => "number".into(),
            Some("null") => "null".into(),
            Some("array") => {
                let item_rule = node
                    .get("items")
                    .filter(|v| v.is_object())
                    .map(|v| self.compile(v))
                    .unwrap_or_else(|| "string".into());
                let min_items = node.get("minItems").and_then(Value::as_u64).unwrap_or(0);
                if min_items >= 1 {
                    self.alloc_rule(
                        "arr",
                        format!("\"[\" ws {item_rule} (ws \",\" ws {item_rule})* ws \"]\""),
                    )
                } else {
                    self.alloc_rule(
                        "arr",
                        format!("\"[\" ws ({item_rule} (ws \",\" ws {item_rule})*)? ws \"]\""),
                    )
                }
            }
            Some("object") => {
                let Some(props) = node.get("properties").and_then(Value::as_object) else {
                    return "object".into();
                };
                if props.is_empty() {
                    return "object".into();
                }
                let req_keys: Vec<String> = match node.get("required").and_then(Value::as_array) {
                    Some(arr) => arr
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|k| props.contains_key(*k))
                        .map(str::to_string)
                        .collect(),
                    None => props.keys().cloned().collect(),
                };
                let opt_keys: Vec<String> = props
                    .keys()
                    .filter(|k| !req_keys.contains(*k))
                    .cloned()
                    .collect();
                let mut compile_member = |key: &str| {
                    let val = props.get(key).unwrap_or(&Value::Null);
                    let val_rule = self.compile(val);
                    let key_lit = serde_json::to_string(key).unwrap_or_else(|_| "\"\"".into());
                    format!("{} ws \":\" ws {val_rule}", gbnf_string_literal(&key_lit))
                };
                let req_parts: Vec<String> = req_keys.iter().map(|k| compile_member(k)).collect();
                let opt_parts: Vec<String> = opt_keys.iter().map(|k| compile_member(k)).collect();
                if opt_parts.is_empty() {
                    self.alloc_rule(
                        "obj",
                        format!("\"{{\" ws {} ws \"}}\"", req_parts.join(" ws \",\" ws ")),
                    )
                } else if !req_parts.is_empty() {
                    let suffix = opt_parts
                        .iter()
                        .map(|part| format!("(ws \",\" ws {part})?"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    self.alloc_rule(
                        "obj",
                        format!(
                            "\"{{\" ws {} {suffix} ws \"}}\"",
                            req_parts.join(" ws \",\" ws ")
                        ),
                    )
                } else {
                    let optional_body = opt_parts
                        .iter()
                        .enumerate()
                        .map(|(idx, part)| {
                            let rest = opt_parts[idx + 1..]
                                .iter()
                                .map(|next| format!("(ws \",\" ws {next})?"))
                                .collect::<Vec<_>>()
                                .join(" ");
                            if rest.is_empty() {
                                part.clone()
                            } else {
                                format!("({part} {rest})")
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" | ");
                    self.alloc_rule("obj", format!("\"{{\" ws ({optional_body})? ws \"}}\""))
                }
            }
            _ => "string".into(),
        }
    }
}

pub fn json_schema_to_gbnf(schema: &Value) -> String {
    let mut compiler = Compiler {
        rules: Vec::new(),
        seq: 0,
    };
    let root_ref = compiler.compile(schema);
    let mut lines = Vec::with_capacity(compiler.rules.len() + 9);
    lines.push(format!("root ::= {root_ref}"));
    lines.extend(compiler.rules);
    lines.push("ws ::= [ \\t\\n\\r]*".into());
    lines.push(
        "string ::= \"\\\"\" ([^\"\\\\] | \"\\\\\" ([\"\\\\/bfnrt] | \"u\" [0-9a-fA-F]{4}))* \"\\\"\"".into(),
    );
    lines.push("boolean ::= \"true\" | \"false\"".into());
    lines.push("null ::= \"null\"".into());
    lines.push("integer ::= \"-\"? ([0-9] | [1-9] [0-9]*)".into());
    lines.push("number ::= \"-\"? ([0-9] | [1-9] [0-9]*) (\".\" [0-9]+)? ([eE] [+-]? [0-9]+)?".into());
    lines.push(
        "object ::= \"{\" ws (string ws \":\" ws string (ws \",\" ws string ws \":\" ws string)*)? ws \"}\"".into(),
    );
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::json_schema_to_gbnf;
    use serde_json::json;

    #[test]
    fn compiles_review_schema_into_parseable_gbnf() {
        let schema = json!({
            "type": "object",
            "properties": {
                "severity": { "type": "string", "enum": ["ok", "warn", "error"] },
                "summary": { "type": "string" },
                "fix": { "type": "string" },
                "sourceRefs": { "type": "array", "items": { "type": "string", "enum": ["a.rs:1"] }, "minItems": 1 }
            },
            "required": ["severity", "summary", "fix", "sourceRefs"],
            "additionalProperties": false
        });
        let gbnf = json_schema_to_gbnf(&schema);
        let parsed = spark_cuda::grammar::Grammar::parse(&gbnf, "root");
        assert!(parsed.is_ok(), "invalid gbnf:\n{gbnf}\nerr={:?}", parsed.err());
    }
}
