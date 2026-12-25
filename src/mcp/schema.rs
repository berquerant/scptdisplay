use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::JsonObject;
use serde_json::{Map, Value};
use std::sync::Arc;

const OUTER_KEYWORDS: &[&str] = &[
    "$id",
    "$schema",
    "$comment",
    "$defs",
    "definitions",
    "$anchor",
    "$dynamicAnchor",
    "$vocabulary",
    "title",
    "description",
    "default",
    "deprecated",
    "readOnly",
    "writeOnly",
    "examples",
];

const SCHEMA_MAP_KEYWORDS: &[&str] = &[
    "$defs",
    "definitions",
    "properties",
    "patternProperties",
    "dependentSchemas",
];

const SCHEMA_ARRAY_KEYWORDS: &[&str] = &["prefixItems", "allOf", "anyOf", "oneOf"];

const SINGLE_SCHEMA_KEYWORDS: &[&str] = &[
    "additionalItems",
    "contains",
    "unevaluatedItems",
    "additionalProperties",
    "propertyNames",
    "unevaluatedProperties",
    "not",
    "if",
    "then",
    "else",
    "contentSchema",
];

/// Rewrites multi-type arrays (e.g. `["string", "null"]`) in all registered tool
/// input and output schemas into single-type `anyOf` branches for strict MCP client portability.
pub(crate) fn normalize_tool_router<S>(router: &mut ToolRouter<S>) {
    for route in router.map.values_mut() {
        let mut input = (*route.attr.input_schema).clone();
        normalize_schema_object(&mut input);
        route.attr.input_schema = Arc::new(input);

        if let Some(output_schema) = &route.attr.output_schema {
            let mut output = (**output_schema).clone();
            normalize_schema_object(&mut output);
            route.attr.output_schema = Some(Arc::new(output));
        }
    }
}

/// Recursively normalizes a JSON Schema object in place, splitting multi-type
/// `"type": [...]` arrays into single-type `"anyOf"` branches while preserving
/// nullability semantics and metadata keywords.
pub(crate) fn normalize_schema_object(schema: &mut JsonObject) {
    for key in SCHEMA_MAP_KEYWORDS {
        if let Some(Value::Object(map)) = schema.get_mut(*key) {
            for child in map.values_mut() {
                if let Value::Object(child_obj) = child {
                    normalize_schema_object(child_obj);
                }
            }
        }
    }

    for key in SCHEMA_ARRAY_KEYWORDS {
        if let Some(Value::Array(list)) = schema.get_mut(*key) {
            for child in list {
                if let Value::Object(child_obj) = child {
                    normalize_schema_object(child_obj);
                }
            }
        }
    }

    if let Some(items) = schema.get_mut("items") {
        match items {
            Value::Object(child_obj) => normalize_schema_object(child_obj),
            Value::Array(list) => {
                for child in list {
                    if let Value::Object(child_obj) = child {
                        normalize_schema_object(child_obj);
                    }
                }
            }
            _ => {}
        }
    }

    for key in SINGLE_SCHEMA_KEYWORDS {
        if let Some(Value::Object(child_obj)) = schema.get_mut(*key) {
            normalize_schema_object(child_obj);
        }
    }

    split_type_array(schema);
}

fn split_type_array(schema: &mut JsonObject) {
    let type_names: Vec<String> = match schema.get("type") {
        Some(Value::Array(types)) if types.is_empty() => return,
        Some(Value::Array(types)) if types.len() == 1 => {
            if let Some(single) = types.first().cloned() {
                schema.insert("type".to_string(), single);
            }
            return;
        }
        Some(Value::Array(types)) => {
            if schema
                .get("anyOf")
                .and_then(Value::as_array)
                .is_some_and(|branches| !branches.is_empty())
            {
                return;
            }
            let Some(names) = types
                .iter()
                .map(|v| v.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
            else {
                return;
            };
            names
        }
        _ => return,
    };

    let mut outer = Map::new();
    let mut branch_template = Map::new();

    for (key, value) in std::mem::take(schema) {
        if key == "type" || key == "anyOf" {
            continue;
        }
        if OUTER_KEYWORDS.contains(&key.as_str()) {
            outer.insert(key, value);
        } else {
            branch_template.insert(key, value);
        }
    }

    let branches: Vec<Value> = type_names
        .into_iter()
        .map(|type_name| {
            if type_name == "null" {
                let mut null_branch = Map::new();
                null_branch.insert("type".to_string(), Value::String("null".to_string()));
                Value::Object(null_branch)
            } else {
                let mut branch = branch_template.clone();
                branch.insert("type".to_string(), Value::String(type_name));
                Value::Object(branch)
            }
        })
        .collect();

    outer.insert("anyOf".to_string(), Value::Array(branches));
    *schema = outer;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn as_obj(value: Value) -> JsonObject {
        value.as_object().expect("expected JSON object").clone()
    }

    #[test]
    fn test_single_element_type_array_collapses_to_scalar() {
        let mut schema = as_obj(json!({
            "type": ["string"],
            "description": "single"
        }));
        normalize_schema_object(&mut schema);
        assert_eq!(
            Value::Object(schema),
            json!({
                "type": "string",
                "description": "single"
            })
        );
    }

    #[test]
    fn test_existing_any_of_is_preserved() {
        let original = json!({
            "type": ["string", "null"],
            "anyOf": [
                {"type": "string"},
                {"type": "number"}
            ]
        });
        let mut schema = as_obj(original.clone());
        normalize_schema_object(&mut schema);
        assert_eq!(Value::Object(schema), original);
    }

    #[test]
    fn test_splits_nullable_array_and_moves_items_into_array_branch() {
        let mut schema = as_obj(json!({
            "type": "object",
            "properties": {
                "buttons": {
                    "title": "Buttons",
                    "description": "A list of up to three button names",
                    "type": ["array", "null"],
                    "items": { "type": "string" }
                }
            }
        }));
        normalize_schema_object(&mut schema);
        assert_eq!(
            Value::Object(schema),
            json!({
                "type": "object",
                "properties": {
                    "buttons": {
                        "title": "Buttons",
                        "description": "A list of up to three button names",
                        "anyOf": [
                            {
                                "type": "array",
                                "items": { "type": "string" }
                            },
                            {
                                "type": "null"
                            }
                        ]
                    }
                }
            })
        );
    }

    #[test]
    fn test_splits_nullable_integer_and_moves_numeric_constraints() {
        let mut schema = as_obj(json!({
            "description": "Seconds before auto-dismiss",
            "type": ["integer", "null"],
            "format": "uint8",
            "minimum": 0,
            "maximum": 255
        }));
        normalize_schema_object(&mut schema);
        assert_eq!(
            Value::Object(schema),
            json!({
                "description": "Seconds before auto-dismiss",
                "anyOf": [
                    {
                        "type": "integer",
                        "format": "uint8",
                        "minimum": 0,
                        "maximum": 255
                    },
                    {
                        "type": "null"
                    }
                ]
            })
        );
    }

    #[test]
    fn test_recursive_normalization_in_nested_properties_and_defs() {
        let mut schema = as_obj(json!({
            "type": "object",
            "$defs": {
                "Nested": {
                    "type": "object",
                    "properties": {
                        "label": {
                            "description": "Optional label",
                            "type": ["string", "null"]
                        }
                    }
                }
            },
            "properties": {
                "nested": {
                    "description": "Nested object",
                    "type": ["object", "null"],
                    "properties": {
                        "count": {
                            "description": "Optional count",
                            "type": ["integer", "null"]
                        }
                    }
                }
            }
        }));
        normalize_schema_object(&mut schema);
        assert_eq!(
            Value::Object(schema),
            json!({
                "type": "object",
                "$defs": {
                    "Nested": {
                        "type": "object",
                        "properties": {
                            "label": {
                                "description": "Optional label",
                                "anyOf": [
                                    { "type": "string" },
                                    { "type": "null" }
                                ]
                            }
                        }
                    }
                },
                "properties": {
                    "nested": {
                        "description": "Nested object",
                        "anyOf": [
                            {
                                "type": "object",
                                "properties": {
                                    "count": {
                                        "description": "Optional count",
                                        "anyOf": [
                                            { "type": "integer" },
                                            { "type": "null" }
                                        ]
                                    }
                                }
                            },
                            { "type": "null" }
                        ]
                    }
                }
            })
        );
    }
}
