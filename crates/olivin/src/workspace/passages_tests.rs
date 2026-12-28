use std::fs;

use gpui::{Entity, Focusable, Modifiers, TestAppContext, VisualTestContext, point, px};
use olivin_editor::layout::text_width;
use olivin_editor::{EditorEvent, Embed, Mention, PassageSource};
use olivin_index::LinkFormat;
use olivin_markdown::parse;

use super::Workspace;
use crate::root::Launch;
use crate::settings;
use crate::ui_tests::{
    Fixture, active_path, advance, bounds, click, disk, opening, path, repaint, start, status, text, workspace,
};

#[path = "passages_tests/video.rs"]
mod video;

const ITEM: &str = "- item ^id\n  - one\n  - two\n";
const SOURCE: &str = "- item ^id\n  - one\n  - two\n\nOutside\n";
const HOST: &str = "![[Note#^id]]\n";

fn launch(fixture: &Fixture, open: &[&str]) -> Launch {
    Launch { open: open.iter().map(|name| (*name).into()).collect(), ..opening(fixture) }
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn type_keys(cx: &mut VisualTestContext, keys: &str) {
    for key in keys.chars() {
        cx.simulate_input(&key.to_string());
        repaint(cx);
    }
}

fn command(cx: &mut VisualTestContext, title: &str) {
    press(cx, "secondary-p");
    cx.simulate_input(title);
    repaint(cx);
    press(cx, "enter");
}

fn open(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, name: &str) {
    workspace.update_in(cx, |ws, window, cx| ws.open_path(&path(name), window, cx));
    repaint(cx);
}

fn emit(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, event: EditorEvent) {
    let editor = cx.read(|app| workspace.read(app).note_for_test().unwrap().clone());
    cx.update(|_, app| editor.update(app, |_, cx| cx.emit(event)));
    repaint(cx);
}

fn mentions(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<Mention> {
    cx.read(|app| workspace.read(app).mentions_for_test())
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text()))
}

fn click_excerpt(cx: &mut VisualTestContext, y: f32) {
    let document = bounds(cx, "document");
    cx.simulate_click(point(document.center().x, document.top() + px(y)), Modifiers::default());
    repaint(cx);
}

#[gpui::test]
fn a_closed_embed_source_is_edited_in_place_after_the_delay(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", HOST), ("Note.md", SOURCE)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    repaint(cx);
    assert_eq!(
        cx.read(|app| ws.read(app).embeds_trace[0].1.clone()),
        Embed::Note { name: "Note".into(), text: ITEM.replace(" ^id", "") }
    );
    // One source line above the embed; click the end of the first passage line.
    click_excerpt(cx, 101.);
    type_keys(cx, "abcde");
    assert_eq!(text(cx, &ws).as_deref(), Some(HOST));
    advance(cx, 999);
    assert_eq!(disk(&fixture, "Note.md"), SOURCE);
    advance(cx, 1);
    assert_eq!(disk(&fixture, "Note.md"), SOURCE.replace("item", "itemabcde"));
}

#[gpui::test]
fn an_open_embed_source_updates_with_one_undo_and_saves(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", HOST), ("Note.md", SOURCE)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Note.md", "Host.md"]));
    let ws = workspace(cx, &root);
    repaint(cx);
    click_excerpt(cx, 101.);
    type_keys(cx, "x");
    press(cx, "secondary-1");
    let edited = SOURCE.replace("item", "itemx");
    assert_eq!(text(cx, &ws).as_deref(), Some(edited.as_str()));
    assert_eq!(disk(&fixture, "Note.md"), SOURCE);
    advance(cx, 1000);
    assert_eq!(disk(&fixture, "Note.md"), edited);
    press(cx, "secondary-z");
    assert_eq!(text(cx, &ws).as_deref(), Some(SOURCE));
    advance(cx, 1000);
    assert_eq!(disk(&fixture, "Note.md"), SOURCE);
}

#[gpui::test]
fn pending_passages_are_opened_and_save_all_flushes_them(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", HOST), ("Note.md", SOURCE)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    repaint(cx);
    click_excerpt(cx, 101.);
    type_keys(cx, "x");
    let edited = SOURCE.replace("item", "itemx");
    assert_eq!(disk(&fixture, "Note.md"), SOURCE);
    ws.update_in(cx, |ws, _, cx| ws.save_all(cx));
    assert_eq!(disk(&fixture, "Note.md"), edited);
    repaint(cx);
    type_keys(cx, "y");
    open(cx, &ws, "Note.md");
    assert_eq!(disk(&fixture, "Note.md"), edited);
    assert_eq!(text(cx, &ws), Some(SOURCE.replace("item", "itemxy")));
    advance(cx, 1000);
    assert_eq!(disk(&fixture, "Note.md"), SOURCE.replace("item", "itemxy"));
}

#[gpui::test]
fn a_delayed_passage_save_preserves_an_external_edit(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", HOST), ("Note.md", SOURCE)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    emit(cx, &ws, EditorEvent::EmbedEdited { link: parse(HOST).links.remove(0), text: "changed".into() });
    fs::write(fixture.root.join("Note.md"), "external").unwrap();
    advance(cx, 1000);
    assert_eq!(status(cx, &ws).as_deref(), Some("Cannot save passage: Note.md changed on disk"));
    ws.update_in(cx, |ws, _, cx| assert!(!ws.check_passage_source(&path("Note.md"), cx)));
    assert_eq!(disk(&fixture, "Note.md"), "external");
}

#[gpui::test]
fn reverting_a_mention_before_the_delay_clears_the_pending_edit(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", "Host"), ("Source.md", "[[Host]] one\n\n[[Host]] two\n")]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    for value in ["[[Host]] longer", "[[Host]] one"] {
        let id = mentions(cx, &ws)[0].id.clone();
        emit(cx, &ws, EditorEvent::MentionEdited { id, text: value.into() });
        assert!(cx.read(|app| ws.read(app).pending_passage_base(&path("Source.md")).is_some()));
    }
    advance(cx, 1000);
    assert!(cx.read(|app| ws.read(app).pending_passage_base(&path("Source.md")).is_none()));
    assert_eq!(disk(&fixture, "Source.md"), "[[Host]] one\n\n[[Host]] two\n");
}

#[gpui::test]
fn editing_an_embed_keeps_the_replaced_block_line_end(cx: &mut TestAppContext) {
    let host = "![[Note#^b1]]";
    let fixture = Fixture::new(&[("Host.md", host), ("Note.md", "Before\n\nbeta ^b1\n\n- p ^p1\n")]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    emit(cx, &ws, EditorEvent::EmbedEdited { link: parse(host).links.remove(0), text: "beta one\n\nbeta two".into() });
    advance(cx, 1000);
    assert_eq!(disk(&fixture, "Note.md"), "Before\n\nbeta one ^b1\n\nbeta two\n\n- p ^p1\n");
}

#[gpui::test]
fn editing_a_mention_keeps_the_replaced_block_line_end(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", "Host"), ("Source.md", "Before\r\n\r\n[[Host]] beta\r\n\r\n- p\r\n")]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    let id = mentions(cx, &ws)[0].id.clone();
    emit(cx, &ws, EditorEvent::MentionEdited { id, text: "[[Host]] beta one\r\n\r\nbeta two".into() });
    advance(cx, 1000);
    assert_eq!(disk(&fixture, "Source.md"), "Before\r\n\r\n[[Host]] beta one\r\n\r\nbeta two\r\n\r\n- p\r\n");
}

#[gpui::test]
fn a_missing_anchor_reports_once_until_the_passage_is_written(cx: &mut TestAppContext) {
    let host = "![[Note#Nope]]";
    let original = "# Other\n\nOriginal\n";
    let fixture = Fixture::new(&[("Host.md", host), ("Note.md", original)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    let edit = |cx: &mut VisualTestContext, text: &str| {
        emit(cx, &ws, EditorEvent::EmbedEdited { link: parse(host).links.remove(0), text: text.into() });
    };
    let missing = Some("Cannot save passage: its source changed or the part is missing");
    edit(cx, "Not written");
    assert_eq!(status(cx, &ws).as_deref(), missing);
    ws.update_in(cx, |ws, _, cx| ws.report("Other status", cx));
    edit(cx, "Still not written");
    advance(cx, 1000);
    assert_eq!(status(cx, &ws).as_deref(), Some("Other status"));
    assert_eq!(disk(&fixture, "Note.md"), original);

    let source = fixture.root.join("Note.md");
    fs::write(&source, "# Nope\n\nOriginal\n").unwrap();
    edit(cx, "# Nope\n\nWritten");
    advance(cx, 1000);
    assert_eq!(disk(&fixture, "Note.md"), "# Nope\n\nWritten\n");
    ws.update_in(cx, |ws, _, cx| ws.report("Other status", cx));
    fs::write(&source, original).unwrap();
    edit(cx, "Not written again");
    assert_eq!(status(cx, &ws).as_deref(), missing);
}

#[gpui::test]
fn a_stale_anchor_does_not_overwrite_the_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", HOST), ("Note.md", SOURCE)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    let without_anchor = SOURCE.replace(" ^id", "");
    fs::write(fixture.root.join("Note.md"), &without_anchor).unwrap();
    emit(cx, &ws, EditorEvent::EmbedEdited { link: parse(HOST).links.remove(0), text: "stale".into() });
    advance(cx, 1000);
    assert_eq!(disk(&fixture, "Note.md"), without_anchor);
}

#[gpui::test]
fn mentions_are_ordered_by_daily_date_then_path_and_grouped_by_block(cx: &mut TestAppContext) {
    let today = "2026-03-02";
    let yesterday = "2026-03-01";
    let fixture = Fixture::new(&[
        ("Host.md", "[[Host]]"),
        ("2026-03-01.md", "# Heading [[Host]]\n\nNot part of the heading line.\n"),
        ("2026-03-02.md", "# Parent\n\n- Top\n  - [[Host]] nested\n    - Child\n"),
        ("Alpha.md", "# First\n\n## Second\n\n![[Host]] and [[Host]]\n"),
    ]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    let actual = mentions(cx, &ws);
    let rows: Vec<_> = actual
        .iter()
        .map(|mention| {
            (
                mention.source.as_str(),
                mention.crumbs.iter().map(String::as_str).collect::<Vec<_>>(),
                mention.text.as_str(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (today, vec!["Parent", "Top"], "  - [[Host]] nested\n    - Child\n"),
            (yesterday, vec![], "# Heading [[Host]]\n"),
            ("Alpha", vec!["First", "Second"], "![[Host]] and [[Host]]\n"),
        ]
    );
}

#[gpui::test]
fn a_mention_keeps_the_caret_and_opens_at_its_block(cx: &mut TestAppContext) {
    let original = "Unrelated\n\n[[Host]] tail\n\nKeep this.\n";
    let fixture = Fixture::new(&[("Host.md", "Host"), ("Source.md", original)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    repaint(cx);
    let id = mentions(cx, &ws)[0].id.clone();
    // Text, header gap, mentions header and source label above the child.
    click_excerpt(cx, 171.);
    type_keys(cx, "abcde");
    assert_eq!(text(cx, &ws).as_deref(), Some("Host"));
    advance(cx, 1000);
    assert_eq!(disk(&fixture, "Source.md"), original.replace("tail", "tailabcde"));
    assert_eq!(mentions(cx, &ws)[0].id, id);
    let document = bounds(cx, "document");
    let x = document.center().x - px(text_width(document.size.width.into()) / 2.) + px(42.);
    cx.simulate_click(point(x, document.top() + px(151.)), Modifiers::default());
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Source.md"));
    cx.update(|window, app| {
        let editor = ws.read(app).note_for_test().unwrap().read(app);
        assert_eq!(editor.cursor(), "Unrelated\n\n".len());
        assert!(editor.focus_handle(app).is_focused(window));
    });
}

#[gpui::test]
fn toggle_mentions_persists_the_setting(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", "Host"), ("Source.md", "[[Host]]")]);
    let file = fixture.dir.path().join("settings.json");
    settings::save_to(&file, &settings::Settings { mentions_in_note: false, ..Default::default() }).unwrap();
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    ws.update_in(cx, |ws, _, cx| ws.set_settings_file(file.clone(), cx));
    repaint(cx);
    assert!(mentions(cx, &ws).is_empty());
    command(cx, "toggle linked mentions in the note");
    assert!(settings::load_from(&file).mentions_in_note);
    assert_eq!(mentions(cx, &ws).len(), 1);
    command(cx, "toggle linked mentions in the note");
    assert!(!settings::load_from(&file).mentions_in_note);
    assert!(mentions(cx, &ws).is_empty());
}

#[gpui::test]
fn the_switch_of_the_settings_shows_and_hides_mentions(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", "Host"), ("Source.md", "[[Host]]")]);
    let file = fixture.dir.path().join("settings.json");
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    ws.update_in(cx, |ws, _, cx| ws.set_settings_file(file.clone(), cx));
    repaint(cx);
    assert_eq!(mentions(cx, &ws).len(), 1);
    press(cx, "secondary-,");
    click(cx, "settings-section-editor");
    repaint(cx);
    click(cx, "settings-mentions");
    repaint(cx);
    assert!(mentions(cx, &ws).is_empty());
    assert!(!settings::load_from(&file).mentions_in_note);
    click(cx, "settings-mentions");
    repaint(cx);
    assert_eq!(mentions(cx, &ws).len(), 1);
    assert!(settings::load_from(&file).mentions_in_note);
}

#[gpui::test]
fn saving_a_new_link_refreshes_mentions_in_an_open_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", "Host"), ("Source.md", "")]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md", "Source.md"]));
    let ws = workspace(cx, &root);
    repaint(cx);
    cx.simulate_input("[[Host");
    repaint(cx);
    press(cx, "secondary-1");
    assert!(mentions(cx, &ws).is_empty());
    advance(cx, 1000);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Host.md"));
    assert_eq!(mentions(cx, &ws)[0].text, "[[Host]]");
}

#[gpui::test]
fn open_link_moves_the_caret_to_the_part_or_start(cx: &mut TestAppContext) {
    let source = "Start\n\n# Heading\n\nBlock ^id\n";
    let fixture = Fixture::new(&[("Host.md", "Host"), ("Note.md", source)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    for (link, start) in [("[[Note#Heading]]", 7), ("[[Note#^id]]", 18), ("[[#Missing]]", 0)] {
        emit(cx, &ws, EditorEvent::OpenLink(parse(link).links.remove(0)));
        assert_eq!(active_path(cx, &ws).as_deref(), Some("Note.md"));
        assert_eq!(cx.read(|app| ws.read(app).note_for_test().unwrap().read(app).cursor()), start);
    }
}

#[gpui::test]
fn copy_block_commands_insert_reuse_and_undo_an_id(cx: &mut TestAppContext) {
    let source = "---\nkey: value\n---\n\n# Heading\n\nParagraph";
    let fixture = Fixture::new(&[("Note.md", source)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Note.md"]));
    let ws = workspace(cx, &root);
    repaint(cx);
    ws.update_in(cx, |ws, window, cx| ws.move_caret(&path("Note.md"), source.len(), window, cx));
    command(cx, "copy link to block");
    let written = text(cx, &ws).unwrap();
    let id = written.strip_prefix(&format!("{source} ^")).unwrap();
    assert_eq!(id.len(), 6);
    assert!(id.bytes().all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase()));
    assert_eq!(clipboard(cx).unwrap(), format!("[[Note#^{id}]]"));
    command(cx, "copy embed of block");
    assert_eq!(text(cx, &ws).as_deref(), Some(written.as_str()));
    assert_eq!(clipboard(cx).unwrap(), format!("![[Note#^{id}]]"));
    press(cx, "secondary-z");
    assert_eq!(text(cx, &ws).as_deref(), Some(source));
    ws.update_in(cx, |ws, window, cx| ws.move_caret(&path("Note.md"), source.find('#').unwrap(), window, cx));
    command(cx, "copy link to block");
    assert_eq!(clipboard(cx).as_deref(), Some("[[Note#Heading]]"));
    assert_eq!(text(cx, &ws).as_deref(), Some(source));
    ws.update_in(cx, |ws, window, cx| ws.move_caret(&path("Note.md"), 0, window, cx));
    command(cx, "copy link to block");
    assert_eq!(clipboard(cx).as_deref(), Some("[[Note#Heading]]"));
    assert_eq!(status(cx, &ws).as_deref(), Some("This block cannot carry an id"));
    assert_eq!(text(cx, &ws).as_deref(), Some(source));
}

#[gpui::test]
fn a_copied_heading_link_uses_the_vault_path_when_links_are_relative(cx: &mut TestAppContext) {
    let note = "folder/Note.md";
    let fixture = Fixture::new(&[(note, "# Heading\n")]);
    let file = fixture.dir.path().join("settings.json");
    settings::save_to(&file, &settings::Settings { link_format: LinkFormat::Relative, ..Default::default() }).unwrap();
    let (root, cx) = start(cx, &fixture, launch(&fixture, &[note]));
    let ws = workspace(cx, &root);
    ws.update_in(cx, |ws, window, cx| {
        ws.set_settings_file(file, cx);
        ws.move_caret(&path(note), 0, window, cx);
    });
    repaint(cx);
    command(cx, "copy link to block");
    assert_eq!(clipboard(cx).as_deref(), Some("[[folder/Note#Heading]]"));
}

#[gpui::test]
#[ignore = "generates a ten-thousand-note vault"]
fn mentions_of_five_hundred_notes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    olivin_vault::generate_vault(&fixture.root, 9499, 1).unwrap();
    fs::write(fixture.root.join("BenchmarkMentionTarget.md"), "Target").unwrap();
    for i in 0..500 {
        fs::write(fixture.root.join(format!("BenchmarkSource{i}.md")), "[[BenchmarkMentionTarget]]").unwrap();
    }
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["BenchmarkMentionTarget.md"]));
    let ws = workspace(cx, &root);
    assert_eq!(mentions(cx, &ws).len(), 500);
    let (total, main) = cx.read(|app| ws.read(app).mentions_timing_for_test()).unwrap();
    println!("500 mentions / 10,000 notes: {total:?} request to set_mentions, {main:?} on the main thread");
}

#[gpui::test]
fn a_link_in_a_passage_is_followed(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", HOST), ("Note.md", "- item ^id [[Other]]\n"), ("Other.md", "other")]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    repaint(cx);
    let link = parse("[[Other]]").links.remove(0);
    let from = PassageSource::Embed(parse(HOST).links.remove(0));
    emit(cx, &ws, EditorEvent::OpenLinkFrom { link, from });
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Other.md"));
}

const SOURCES: [(&str, &str); 4] = [
    ("hosts/Host.md", "![[Source]]\n"),
    ("hosts/Other.md", "host other"),
    ("sources/Source.md", "[[Other]] and [[Missing]]\n"),
    ("sources/Other.md", "source other"),
];

fn embed_source(cx: &mut VisualTestContext, ws: &Entity<Workspace>, link: &str) {
    let link = parse(link).links.remove(0);
    let from = PassageSource::Embed(parse("![[Source]]").links.remove(0));
    emit(cx, ws, EditorEvent::OpenLinkFrom { link, from });
}

#[gpui::test]
fn a_link_of_an_embed_belongs_to_the_note_it_shows(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&SOURCES);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["hosts/Host.md"]));
    let ws = workspace(cx, &root);
    repaint(cx);
    embed_source(cx, &ws, "[[Other]]");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("sources/Other.md"));
}

#[gpui::test]
fn a_link_of_a_mention_belongs_to_the_note_of_the_mention(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("hosts/Host.md", "Host"),
        ("hosts/Other.md", "host other"),
        ("sources/Source.md", "[[Host]] [[Other]]\n"),
        ("sources/Other.md", "source other"),
    ]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["hosts/Host.md"]));
    let ws = workspace(cx, &root);
    let id = mentions(cx, &ws)[0].id.clone();
    let link = parse("[[Other]]").links.remove(0);
    emit(cx, &ws, EditorEvent::OpenLinkFrom { link, from: PassageSource::Mention(id) });
    assert_eq!(active_path(cx, &ws).as_deref(), Some("sources/Other.md"));
}

#[gpui::test]
fn a_missing_link_of_an_embed_makes_the_note_where_the_settings_say(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&SOURCES);
    let vault = olivin_vault::Vault::open(&fixture.root).unwrap();
    let mut config = olivin_vault::VaultConfig::default();
    config.new_notes = olivin_vault::NewNotePlace::Folder(olivin_core::VaultPath::new("Inbox").unwrap());
    config.save(&vault).unwrap();
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["hosts/Host.md"]));
    let ws = workspace(cx, &root);
    repaint(cx);
    embed_source(cx, &ws, "[[Missing]]");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Inbox/Missing.md"));
}

#[gpui::test]
fn a_link_of_a_removed_embed_is_followed_from_the_host(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&SOURCES);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["hosts/Host.md"]));
    let ws = workspace(cx, &root);
    repaint(cx);
    press(cx, "secondary-a");
    press(cx, "backspace");
    assert_eq!(text(cx, &ws).as_deref(), Some(""));
    embed_source(cx, &ws, "[[Other]]");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("hosts/Other.md"));
}

#[gpui::test]
fn every_linked_mention_is_shown_in_the_note(cx: &mut TestAppContext) {
    let links = "[[Target]]\n\n".repeat(620);
    let fixture = Fixture::new(&[("Target.md", "Target"), ("Source.md", links.as_str())]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Target.md"]));
    let ws = workspace(cx, &root);
    assert_eq!(mentions(cx, &ws).len(), 620);
}

#[gpui::test]
fn nested_note_embeds_use_the_folder_of_each_passage_and_break_cycles(cx: &mut TestAppContext) {
    let outer = "![[a/Start]]";
    let mid = "![[./End.md]]";
    let inner = "body\n![[Host]]";
    let fixture = Fixture::new(&[("Host.md", outer), ("a/Start.md", mid), ("a/End.md", inner), ("End.md", "wrong")]);
    let (root, cx) = start(cx, &fixture, launch(&fixture, &["Host.md"]));
    let ws = workspace(cx, &root);
    for _ in 0..4 {
        repaint(cx);
    }
    let host = cx.read(|app| ws.read(app).note_for_test().unwrap().clone());
    let child = host.read_with(cx, |editor, _| editor.embedded_notes().pop().unwrap().1);
    let end = child.read_with(cx, |editor, _| editor.embedded_notes().pop().unwrap().1);
    assert_eq!(end.read_with(cx, |editor, _| editor.text().to_owned()), inner);
    assert!(end.read_with(cx, |editor, _| editor.embedded_notes().is_empty()));
    let handle = end.read_with(cx, |editor, app| editor.focus_handle(app));
    cx.update(|window, _| window.focus(&handle));
    end.update(cx, |editor, cx| editor.move_to(4, cx));
    cx.simulate_input("!");
    repaint(cx);
    advance(cx, 1100);
    assert_eq!(disk(&fixture, "a/End.md"), "body!\n![[Host]]");
    assert_eq!(disk(&fixture, "End.md"), "wrong");
    assert_eq!(disk(&fixture, "a/Start.md"), mid);
    assert_eq!(disk(&fixture, "Host.md"), outer);
}
