//! Builds the mdbase type document for TaskNotes.

use olivin_tasks::{mdbase, notes::Identifier};
use serde_json::{Map, Value, json};

use super::task_type_match::type_match;

/// Builds the Markdown type document for a TaskNotes identifier.
///
/// The document describes the type and its schema but does not change the
/// vault or the user's settings. `status_key` and `priority_key` are the
/// names of the corresponding settings properties; their supplied values are
/// the only values advertised by the schema.
pub(super) fn document(
    id: &Identifier,
    status_key: &str,
    statuses: &[String],
    priority_key: &str,
    priorities: &[String],
) -> Result<String, String> {
    validate_field_name(status_key)?;
    validate_field_name(priority_key)?;
    if status_key == priority_key {
        return Err("TaskNotes status and priority must use different fields".into());
    }

    let mut properties = Map::new();
    properties.insert(status_key.to_owned(), string_enum(statuses));
    properties.insert(priority_key.to_owned(), string_enum(priorities));

    let schema = json!({
        "dialect": "json-schema-2020-12",
        "value": {
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "properties": properties,
        }
    });
    let front_matter = json!({
        "kind": "mdbase.type",
        "name": "task",
        "version": 1,
        "match": type_match(id)?,
        "schema": schema,
    });
    let Some(properties) = front_matter.as_object() else {
        return Err("Could not build the TaskNotes type document".into());
    };
    let yaml =
        mdbase::emit(properties.clone()).ok_or_else(|| "Could not encode the TaskNotes type document".to_owned())?;

    Ok(format!("---\n{yaml}---\n\n# Task\n"))
}

/// A JSON Schema string property. Empty input still declares the field's
/// type, while supplied values are deduplicated and kept in their given order.
fn string_enum(values: &[String]) -> Value {
    let mut unique = Vec::new();
    for value in values {
        if !unique.contains(value) {
            unique.push(value.clone());
        }
    }
    let mut property = Map::new();
    property.insert("type".into(), Value::String("string".into()));
    if !unique.is_empty() {
        property.insert("enum".into(), Value::Array(unique.into_iter().map(Value::String).collect()));
    }
    Value::Object(property)
}

/// Rejects names that cannot be written as plain YAML keys, and empty names.
fn validate_field_name(key: &str) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("TaskNotes field name cannot be empty".into());
    }
    if key.trim() != key {
        return Err(format!("Unsafe TaskNotes field name: {key}"));
    }
    let Some(first) = key.chars().next() else {
        return Err("TaskNotes field name cannot be empty".into());
    };
    let ordinary = first.is_alphabetic() || first == '_';
    let rest = key.chars().skip(1).all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '));
    let reserved = matches!(key.to_ascii_lowercase().as_str(), "true" | "false" | "null" | "yes" | "no" | "on" | "off");
    if !ordinary || !rest || reserved {
        return Err(format!("Unsafe TaskNotes field name: {key}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front_matter(text: &str) -> Map<String, Value> {
        let yaml = text.strip_prefix("---\n").unwrap_or(text);
        let yaml = yaml.split_once("\n---").map_or(yaml, |(yaml, _)| yaml);
        mdbase::properties(yaml).unwrap()
    }

    #[test]
    fn document_has_the_expected_type_metadata() {
        let text = document(
            &Identifier::Tag("task".into()),
            "status",
            &["open".into(), "done".into()],
            "priority",
            &["high".into()],
        )
        .unwrap();
        let properties = front_matter(&text);

        assert_eq!(properties["kind"], "mdbase.type");
        assert_eq!(properties["name"], "task");
        assert_eq!(properties["version"], 1);
        assert_eq!(properties["match"], json!({ "where": { "tags": { "contains": "task" } } }));
        assert!(text.ends_with("\n---\n\n# Task\n"));
    }

    #[test]
    fn document_schema_preserves_supplied_values_and_order() {
        let text = document(
            &Identifier::Property { key: "category".into(), value: "task".into() },
            "status",
            &["done".into(), "open".into()],
            "priority",
            &["high".into(), "high".into()],
        )
        .unwrap();
        let properties = front_matter(&text);
        let schema = &properties["schema"];
        let schema_properties = &schema["value"]["properties"];

        assert_eq!(schema["dialect"], "json-schema-2020-12");
        assert_eq!(schema_properties["status"], json!({ "type": "string", "enum": ["done", "open"] }));
        assert_eq!(schema_properties["priority"], json!({ "type": "string", "enum": ["high"] }));
    }

    #[test]
    fn document_identifier_is_preserved() {
        let text = document(
            &Identifier::Property { key: "category".into(), value: "task".into() },
            "status",
            &[],
            "priority",
            &[],
        )
        .unwrap();
        let properties = front_matter(&text);

        assert_eq!(properties["match"], json!({ "where": { "category": { "eq": "task" } } }));
    }

    #[test]
    fn empty_enum_is_omitted() {
        let text = document(&Identifier::Tag("task".into()), "status", &[], "priority", &[]).unwrap();
        let properties = front_matter(&text);
        let schema_properties = &properties["schema"]["value"]["properties"];

        assert_eq!(schema_properties["status"], json!({ "type": "string" }));
        assert_eq!(schema_properties["priority"], json!({ "type": "string" }));
    }

    #[test]
    fn empty_field_names_are_rejected() {
        assert!(document(&Identifier::Tag("task".into()), "", &[], "priority", &[],).is_err());
        assert!(document(&Identifier::Tag("task".into()), "status", &[], "  ", &[],).is_err());
    }

    #[test]
    fn duplicate_field_names_are_rejected() {
        assert!(document(&Identifier::Tag("task".into()), "status", &[], "status", &[],).is_err());
    }

    #[test]
    fn unsafe_field_names_are_rejected() {
        assert!(document(&Identifier::Tag("task".into()), "bad: name", &[], "priority", &[],).is_err());
        assert!(document(&Identifier::Tag("task".into()), "status", &[], "2024", &[],).is_err());
    }
}
