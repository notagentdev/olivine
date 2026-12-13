use super::*;

#[gpui::test]
fn unreadable_notes_are_excluded_from_rows_links_and_backlinks(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Public.md", "[[Secret]]"), ("Secret.md", "[[Public]]")]);
    let (ws, cx) = open(cx, &fixture, &["Public.md"]);
    let public = path("Public.md");
    let secret = path("Secret.md");
    let index = cx.read(|app| ws.read(app).session.link_snapshot());
    assert_eq!(index.backlinks(&public), vec![&secret]);
    let records = base_records::filtered_records(
        &fixture.root,
        &[public.clone(), secret.clone()],
        index,
        |p| {
            assert_eq!(p, &public);
            None
        },
        |s| s != secret.as_str(),
    );
    assert_eq!(records.all().len(), 1);
    assert!(records.get(&secret).is_none());
    assert!(records.resolve("Secret", &public).is_none());
    assert!(records.get(&public).unwrap().links.first().unwrap().path.is_none());
    assert!(records.backlinks(&public).is_empty());
}
