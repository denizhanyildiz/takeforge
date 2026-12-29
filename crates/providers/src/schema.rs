//! Checks a model's JSON reply against the JSON Schema of its step.
//!
//! **Owns:** the subset of JSON Schema the packs use. **Never:** repairs a reply; it says what is
//! wrong with it in words.

use serde_json::Value;

/// Validate `v` against the JSON Schema subset Takeforge's packs use: `type`, `enum`,
/// `properties`, `required`, `additionalProperties: false`, `items`, `minItems`, `maxItems`.
// shortcut: other keywords (oneOf, $ref, pattern, ...) are ignored, so they pass; switch to the
// `jsonschema` crate when a pack schema needs them.
pub fn validate_schema(schema: &Value, v: &Value) -> Result<(), String> {
    check(schema, v, "reply")
}

fn check(schema: &Value, v: &Value, at: &str) -> Result<(), String> {
    if let Some(t) = schema.get("type") {
        let names: Vec<&str> = match t {
            Value::String(s) => vec![s.as_str()],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        if !names.is_empty() && !names.iter().any(|n| is_type(n, v)) {
            return Err(format!("`{at}` should be {}", names.join(" or ")));
        }
    }
    if let Some(Value::Array(options)) = schema.get("enum") {
        if !options.contains(v) {
            return Err(format!("`{at}` is not one of the allowed values"));
        }
    }
    if let Some(obj) = v.as_object() {
        if let Some(Value::Array(req)) = schema.get("required") {
            for key in req.iter().filter_map(Value::as_str) {
                if !obj.contains_key(key) {
                    return Err(format!("`{at}` is missing `{key}`"));
                }
            }
        }
        let props = schema.get("properties").and_then(Value::as_object);
        for (key, val) in obj {
            match props.and_then(|p| p.get(key)) {
                Some(sub) => check(sub, val, &format!("{at}.{key}"))?,
                None if schema.get("additionalProperties") == Some(&Value::Bool(false)) => {
                    return Err(format!("`{at}` has an unexpected `{key}`"))
                }
                None => {}
            }
        }
    }
    if let Some(items) = v.as_array() {
        let len = items.len() as u64;
        if schema
            .get("minItems")
            .and_then(Value::as_u64)
            .is_some_and(|m| len < m)
        {
            return Err(format!("`{at}` has too few items"));
        }
        if schema
            .get("maxItems")
            .and_then(Value::as_u64)
            .is_some_and(|m| len > m)
        {
            return Err(format!("`{at}` has too many items"));
        }
        if let Some(sub) = schema.get("items") {
            for (i, item) in items.iter().enumerate() {
                check(sub, item, &format!("{at}[{i}]"))?;
            }
        }
    }
    Ok(())
}

fn is_type(name: &str, v: &Value) -> bool {
    match name {
        "string" => v.is_string(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|f| f.fract() == 0.0),
        "boolean" => v.is_boolean(),
        "object" => v.is_object(),
        "array" => v.is_array(),
        "null" => v.is_null(),
        _ => true,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use serde_json::json;

    use super::*;

    fn schema() -> Value {
        json!({"type":"object","required":["title","steps"],"additionalProperties":false,
            "properties":{"title":{"type":"string"},
                "steps":{"type":"array","minItems":1,"items":{"type":"string"}}}})
    }

    #[test]
    fn validator_checks_extra_keys_enums_and_nested_items() {
        let s = schema();
        assert!(check(&s, &json!({"title":"a","steps":["b"],"x":1}), "r")
            .unwrap_err()
            .contains("unexpected `x`"));
        assert!(check(&s, &json!({"title":"a","steps":[]}), "r")
            .unwrap_err()
            .contains("too few"));
        assert!(check(&s, &json!({"title":"a","steps":["b",2]}), "r")
            .unwrap_err()
            .contains("steps[1]"));
        assert!(check(&json!({"enum":["x","y"]}), &json!("z"), "r").is_err());
        assert!(check(&json!({"type":"integer"}), &json!(3.0), "r").is_ok());
    }
}
