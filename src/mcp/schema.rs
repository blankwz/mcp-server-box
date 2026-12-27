use anyhow::{bail, Result};
use rmcp::model::{JsonObject, Tool, ToolAnnotations};
use serde_json::{json, Value};
use std::sync::Arc;

pub fn ann_readonly(open_world: bool) -> ToolAnnotations {
    ToolAnnotations::new()
        .read_only(true)
        .destructive(false)
        .idempotent(true)
        .open_world(open_world)
}

pub fn ann_write(idempotent: bool) -> ToolAnnotations {
    ToolAnnotations::new()
        .read_only(false)
        .destructive(true)
        .idempotent(idempotent)
        .open_world(false)
}

pub fn ann_exec(open_world: bool) -> ToolAnnotations {
    ToolAnnotations::new()
        .read_only(false)
        .destructive(true)
        .idempotent(false)
        .open_world(open_world)
}

pub fn make_tool(
    name: &str,
    description: &str,
    schema: Value,
    annotations: ToolAnnotations,
) -> Tool {
    let input_schema: JsonObject = match schema {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    Tool::new(
        name.to_string(),
        description.to_string(),
        Arc::new(input_schema),
    )
    .with_annotations(annotations)
}

/// Recursively sanitize a JSON Schema `Value` for strict Gemini Web Custom Connector compatibility:
/// - Strips `$schema`, `additionalProperties`, `$defs`, `const`
/// - Clamps `minimum`/`maximum` into signed 32-bit integer range `[i32::MIN, i32::MAX]`
/// - Flattens `anyOf`/`oneOf` and fills empty `{}` property schemas with `{"type": "string"}`
pub fn sanitize_schema_for_gemini(val: &mut Value) {
    let Some(obj) = val.as_object_mut() else {
        return;
    };
    for key in ["$schema", "additionalProperties", "$defs", "const"] {
        obj.remove(key);
    }
    for bound_key in ["minimum", "maximum"] {
        if let Some(n) = obj.get(bound_key).and_then(|v| v.as_i64()) {
            let clamped = n.clamp(i32::MIN as i64, i32::MAX as i64);
            obj.insert(bound_key.to_string(), json!(clamped));
        }
    }
    for union_key in ["anyOf", "oneOf"] {
        if let Some(arr) = obj.remove(union_key).and_then(|v| v.as_array().cloned()) {
            let picked = arr
                .into_iter()
                .find(|item| item.get("type").and_then(|t| t.as_str()) != Some("null"));
            if let Some(Value::Object(map)) = picked {
                for (k, v) in map {
                    obj.entry(k).or_insert(v);
                }
            } else {
                obj.entry("type".to_string()).or_insert(json!("string"));
            }
        }
    }
    if let Some(Value::Object(props)) = obj.get_mut("properties") {
        for (_k, prop_val) in props.iter_mut() {
            if let Some(po) = prop_val.as_object_mut() {
                if po.is_empty() {
                    po.insert("type".to_string(), json!("string"));
                }
            }
            sanitize_schema_for_gemini(prop_val);
        }
    }
    if let Some(items) = obj.get_mut("items") {
        if let Some(io) = items.as_object_mut() {
            if io.is_empty() {
                io.insert("type".to_string(), json!("string"));
            }
        }
        sanitize_schema_for_gemini(items);
    }
}

pub fn sanitize_tool_schema_for_gemini(tool: &mut Tool) {
    let mut val = Value::Object(tool.input_schema.as_ref().clone());
    sanitize_schema_for_gemini(&mut val);
    if let Value::Object(map) = val {
        tool.input_schema = Arc::new(map);
    }
}

/// Strictly validate that a tool's input_schema conforms to Gemini-compatible flat JSON Schema:
/// - No `$schema`, `anyOf`, `oneOf`, `allOf`, `$defs`, `$ref`
/// - Top-level `type` == `"object"`
/// - Every property has a non-empty `type` (no empty `{}` schema objects); arrays define `items.type`.
pub fn validate_gemini_schema(tool_name: &str, schema: &JsonObject) -> Result<()> {
    fn check_node(tool: &str, path: &str, val: &Value) -> Result<()> {
        let Some(obj) = val.as_object() else {
            return Ok(());
        };
        for forbidden in ["$schema", "anyOf", "oneOf", "allOf", "$defs", "$ref"] {
            if obj.contains_key(forbidden) {
                bail!(
                    "tool '{}' schema at '{}' contains forbidden key '{}'",
                    tool,
                    path,
                    forbidden
                );
            }
        }
        if let Some(props) = obj.get("properties").and_then(|v| v.as_object()) {
            for (k, prop_val) in props {
                let p = format!("{}.{}", path, k);
                let Some(po) = prop_val.as_object() else {
                    bail!("tool '{}' property '{}' must be a schema object", tool, p);
                };
                if po.is_empty() {
                    bail!("tool '{}' property '{}' must not be empty {{}}", tool, p);
                }
                let ty = po.get("type").and_then(|t| t.as_str()).unwrap_or("");
                if ty.is_empty() {
                    bail!("tool '{}' property '{}' is missing 'type'", tool, p);
                }
                if ty == "array" {
                    let item_ty = po
                        .get("items")
                        .and_then(|i| i.as_object())
                        .and_then(|io| io.get("type"))
                        .and_then(|t| t.as_str())
                        .unwrap_or("");
                    if item_ty.is_empty() {
                        bail!(
                            "tool '{}' array property '{}' is missing 'items.type'",
                            tool,
                            p
                        );
                    }
                }
                check_node(tool, &p, prop_val)?;
            }
        }
        if let Some(items) = obj.get("items") {
            check_node(tool, &format!("{}[]", path), items)?;
        }
        Ok(())
    }

    let top_type = schema.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if top_type != "object" {
        bail!(
            "tool '{}' top-level schema type must be 'object', got '{}'",
            tool_name,
            top_type
        );
    }
    check_node(tool_name, "$", &Value::Object(schema.clone()))
}
