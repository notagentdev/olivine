use std::collections::HashSet;

use crate::{EVENT_KINDS, ParamKind, method, methods};

#[test]
fn method_list_matches_contract_invariants() {
    let all = methods();
    assert_eq!(all.len(), 37);

    let mut seen = HashSet::new();
    for entry in all {
        assert!(seen.insert(entry.name), "duplicate method name: {}", entry.name);
        let parts: Vec<&str> = entry.name.split('.').collect();
        assert_eq!(parts.len(), 2, "method name must be <group>.<word>: {}", entry.name);
        assert!(!parts[0].is_empty() && !parts[1].is_empty());
        assert!(!entry.summary.is_empty());

        let found = method(entry.name).expect("method() must find every method");
        assert_eq!(found.name, entry.name);
        assert_eq!(found.access, entry.access);

        for param in entry.params {
            assert!(!param.name.is_empty());
            assert!(!param.summary.is_empty());
            if param.resource.is_some() {
                assert_eq!(param.kind, ParamKind::Text, "resource param {}.{} must be Text", entry.name, param.name);
            }
        }
    }

    assert!(method("nonexistent.method").is_none());
    assert!(method("auth").is_none());
    assert_eq!(EVENT_KINDS, &["file.created", "file.changed", "file.deleted", "file.renamed", "tab.active"]);
}
