use super::index::{Index, front};
use olivin_core::VaultPath;

#[test]
fn index_uses_markdown_context_and_preserves_line_numbers() {
    let mut index = Index::default();
    let path = VaultPath::new("Weekly.md").unwrap();
    index.add(&path, "---\ntags: [task]\nproject: team\n---\n# Today\n- [ ] parent\n  - [x] child\n```md\n- [ ] example\n```\n%%\n- [ ] comment\n%%\n");
    assert_eq!(index.notes.get(&path).unwrap().title, "Weekly");
    assert_eq!(index.items.len(), 2);
    let child = index.items.last().unwrap();
    assert_eq!(child.line, 6);
    assert_eq!(child.parent, Some(5));
    assert_eq!(child.heading.as_deref(), Some("Today"));
    assert_eq!(child.properties.get("project").unwrap(), "team");
}

#[test]
fn front_range_leaves_fences_and_body_intact() {
    let mut text = "---\r\ntitle: T\r\n---\r\nBody".to_owned();
    text.replace_range(front(&text).unwrap(), "");
    assert_eq!(text, "---\r\n---\r\nBody");
    assert!(front("---\nno end").is_none());
}
