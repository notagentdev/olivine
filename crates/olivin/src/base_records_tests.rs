use super::*;

#[gpui::test]
fn filtered_rows_use_unsaved_properties_and_preserve_aliases_and_embeds(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "---\nscore: 1\n---\n![[b|別名]]"), ("b.md", "target")]);
    let (ws, cx) = open(cx, &f, &["a.md"]);
    let index = ws.read_with(cx, |w, _| w.session.link_snapshot());
    let a = path("a.md");
    let b = path("b.md");
    let rows = base_records::filtered_records(
        &f.root,
        &[a.clone(), b.clone()],
        index,
        |p| (p == &a).then(|| "---\r\nscore: 2\r\n---\r\n#work".into()),
        |_| true,
    );
    let row = rows.get(&a).unwrap();
    assert_eq!(row.properties, [("score".into(), PropertyValue::Number(2.))]);
    assert_eq!(row.tags.len(), 1);
    let link = row.links.first().unwrap();
    assert!(link.embed);
    assert_eq!(link.display.as_deref(), Some("別名"));
    assert_eq!(link.path.as_ref(), Some(&b));
    assert_eq!(rows.resolve("b", &a), Some(b.clone()));
    assert_eq!(rows.backlinks(&b), [a]);
}

#[gpui::test]
fn rescanning_a_base_rebuilds_link_resolution_for_new_notes(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: table}]"), ("a.md", "[[新]]")]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    let resolve = |cx: &TestAppContext| {
        ws.read_with(cx, |w, _| w.base_records.snapshot.as_ref().unwrap().resolve("新", &path("a.md")))
    };
    assert_eq!(resolve(cx), None);
    fs::write(f.root.join("新.md"), "new").unwrap();
    crate::ui_tests::apply(cx, &ws, vec![olivin_vault::VaultEvent::Rescan]);
    repaint(cx);
    assert_eq!(resolve(cx), Some(path("新.md")));
}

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
