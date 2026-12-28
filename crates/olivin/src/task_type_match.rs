//! Converts a TaskNotes identifier into the structured predicate used by mdbase views.

use olivin_tasks::notes::Identifier;
use serde_json::{Value, json};

/// Builds the mdbase `where` object for a TaskNotes identifier.
///
/// The returned value does not include mdbase's outer `match` key. TaskNotes
/// identifiers only address a top-level front-matter property, so a property
/// path containing a dot is rejected instead of silently matching a different
/// field. Keys and values are otherwise kept verbatim.
pub(super) fn type_match(id: &Identifier) -> Result<Value, String> {
    match id {
        Identifier::Tag(tag) => {
            if tag.trim().is_empty() {
                return Err("TaskNotes tag identifier cannot be blank".into());
            }
            Ok(json!({
                "where": {
                    "tags": { "contains": tag }
                }
            }))
        }
        Identifier::Property { key, value } => {
            if key.trim().is_empty() {
                return Err("TaskNotes property identifier cannot be empty".into());
            }
            if key.contains('.') {
                return Err(format!("Unsupported TaskNotes property path: {key}"));
            }
            let predicate = if value.is_empty() { json!({ "exists": true }) } else { json!({ "eq": value }) };
            Ok(json!({
                "where": {
                    key: predicate
                }
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_identifier_matches_a_tag() {
        let match_object = type_match(&Identifier::Tag("task".into())).unwrap();

        assert_eq!(match_object, json!({ "where": { "tags": { "contains": "task" } } }));
    }

    #[test]
    fn property_identifier_matches_a_value() {
        let match_object = type_match(&Identifier::Property { key: "category".into(), value: "task".into() }).unwrap();

        assert_eq!(match_object, json!({ "where": { "category": { "eq": "task" } } }));
    }

    #[test]
    fn property_identifier_without_a_value_matches_existence() {
        let match_object = type_match(&Identifier::Property { key: "category".into(), value: String::new() }).unwrap();

        assert_eq!(match_object, json!({ "where": { "category": { "exists": true } } }));
    }

    #[test]
    fn keys_and_values_are_preserved_verbatim() {
        let match_object =
            type_match(&Identifier::Property { key: "Case-Sensitive".into(), value: "Exact Value".into() }).unwrap();

        assert_eq!(match_object, json!({ "where": { "Case-Sensitive": { "eq": "Exact Value" } } }));
    }

    #[test]
    fn blank_tag_is_rejected() {
        assert!(type_match(&Identifier::Tag("  ".into())).is_err());
    }

    #[test]
    fn empty_property_key_is_rejected() {
        assert!(type_match(&Identifier::Property { key: "  ".into(), value: "task".into() }).is_err());
    }

    #[test]
    fn unsupported_property_path_is_rejected() {
        assert!(type_match(&Identifier::Property { key: "project.status".into(), value: String::new() }).is_err());
    }
}
