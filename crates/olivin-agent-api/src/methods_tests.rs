use std::collections::HashSet;

use crate::{Decision, EVENT_KINDS, ParamKind, method, methods};

#[test]
fn downloads_has_only_the_required_page_url() {
    use crate::methods::{Access, Resource};

    let entry = method("web.downloads").unwrap();
    assert_eq!(entry.access, Access::Control);
    assert_eq!(entry.params.len(), 1);
    let page = entry.params.first().unwrap();
    assert_eq!(page.name, "url");
    assert_eq!(page.kind, ParamKind::Text);
    assert!(page.required);
    assert_eq!(page.resource, Some(Resource::Url));
}

#[test]
fn cancel_download_requires_page_and_opaque_id() {
    use crate::methods::{Access, Resource};
    let entry = method("web.cancelDownload").unwrap();
    assert_eq!(entry.access, Access::Control);
    assert_eq!(entry.params.len(), 2);
    let page = entry.params.first().unwrap();
    assert_eq!(
        (page.name, page.kind, page.required, page.resource),
        ("url", ParamKind::Text, true, Some(Resource::Url))
    );
    let id = entry.params.get(1).unwrap();
    assert_eq!((id.name, id.kind, id.required, id.resource), ("id", ParamKind::Text, true, None));
}

#[test]
fn method_list_matches_contract_invariants() {
    let all = methods();
    assert_eq!(all.len(), 85);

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
    assert_eq!(&EVENT_KINDS[..5], ["file.created", "file.changed", "file.deleted", "file.renamed", "tab.active"]);
    assert_eq!(EVENT_KINDS.len(), 18);
}

#[test]
fn task_methods_need_read_access_for_reading_and_write_access_for_writing() {
    use crate::{Access, Otherwise, Profile};
    let reader = Profile {
        name: "r".into(),
        token: "t".repeat(32),
        allow: vec!["@read".into()],
        ask: vec![],
        deny: vec![],
        otherwise: Otherwise::Deny,
    };
    let writer = Profile { allow: vec!["@read".into(), "@write".into()], ..reader.clone() };
    let tasks: Vec<_> = methods().iter().filter(|m| m.name.starts_with("tasks.")).collect();
    assert_eq!(tasks.len(), 31);
    for m in tasks {
        let reads = m.access == Access::Read;
        assert_eq!(reader.decide(m.name, None) == Decision::Allow, reads, "{}", m.name);
        assert_eq!(writer.decide(m.name, None), Decision::Allow, "{}", m.name);
    }
}
