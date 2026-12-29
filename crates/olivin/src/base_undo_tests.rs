use std::fs;

use gpui::{Focusable, TestAppContext, VisualTestContext, px, size};
use olivin_base_view::{BaseViewEvent, NotePlace};
use olivin_core::Edit;
use olivin_markdown::PropertyValue;

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, disk, opening, path, repaint, start, workspace};

const BASE: &str = "views: [{type: table, order: [file.name, n]}]\n";

fn open<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: vec!["R.base".into()], ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1200.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn view(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<olivin_base_view::BaseView> {
    cx.read(|app| {
        let ws = ws.read(app);
        let tab = ws.active.and_then(|index| ws.tabs.get(index)).unwrap();
        let TabKind::Base(base) = &tab.kind else { panic!("not a base") };
        base.view.clone()
    })
}

fn emit(ws: &Entity<Workspace>, cx: &mut VisualTestContext, events: Vec<BaseViewEvent>) {
    let view = view(ws, cx);
    view.update(cx, |_, cx| {
        for event in events {
            cx.emit(event);
        }
    });
    repaint(cx);
}

fn press(ws: &Entity<Workspace>, cx: &mut VisualTestContext, key: &str) {
    let view = view(ws, cx);
    cx.update(|window, app| window.focus(&view.focus_handle(app)));
    repaint(cx);
    cx.simulate_keystrokes(key);
    repaint(cx);
}

fn set(name: &str, value: f64) -> BaseViewEvent {
    BaseViewEvent::SetProperty { path: path(name), key: "n".into(), value: Some(PropertyValue::Number(value)) }
}

#[gpui::test]
fn a_paste_over_many_files_is_one_step_of_undo_and_redo(cx: &mut TestAppContext) {
    let (a, b) = ("---\nn: 1\n---\nA\n", "---\nn: 2\n---\nB\n");
    let fixture = Fixture::new(&[("R.base", BASE), ("A.md", a), ("B.md", b)]);
    let (ws, cx) = open(cx, &fixture);
    emit(&ws, cx, vec![set("A.md", 10.), set("B.md", 20.), set("A.md", 11.)]);
    let (new_a, new_b) = (disk(&fixture, "A.md"), disk(&fixture, "B.md"));
    assert!(new_a.contains("n: 11") && new_b.contains("n: 20"));
    press(&ws, cx, "secondary-z");
    assert_eq!((disk(&fixture, "A.md").as_str(), disk(&fixture, "B.md").as_str()), (a, b));
    press(&ws, cx, "secondary-shift-z");
    assert_eq!((disk(&fixture, "A.md"), disk(&fixture, "B.md")), (new_a, new_b));
}

#[gpui::test]
fn a_file_changed_since_is_named_and_left_alone(cx: &mut TestAppContext) {
    let (a, b) = ("---\nn: 1\n---\n", "---\nn: 2\n---\n");
    let fixture = Fixture::new(&[("R.base", BASE), ("A.md", a), ("B.md", b)]);
    let (ws, cx) = open(cx, &fixture);
    emit(&ws, cx, vec![set("A.md", 10.), set("B.md", 20.)]);
    fs::write(fixture.root.join("A.md"), "other").unwrap();
    press(&ws, cx, "secondary-z");
    assert_eq!(disk(&fixture, "A.md"), "other");
    assert_eq!(disk(&fixture, "B.md"), b);
    let status = crate::ui_tests::status(cx, &ws).unwrap_or_default();
    assert!(status.contains("A.md"), "{status}");
}

#[gpui::test]
fn a_failed_row_write_keeps_previous_undo_and_file_bytes(cx: &mut TestAppContext) {
    let (a, b) = ("---\nn: 1\n---\n", "---\nn: 2\n---\n");
    let fixture = Fixture::new(&[("R.base", BASE), ("A.md", a), ("B.md", b)]);
    let (ws, cx) = open(cx, &fixture);
    emit(&ws, cx, vec![set("A.md", 10.)]);
    let changed = disk(&fixture, "A.md");
    assert!(changed.contains("n: 10"));
    let id = view(&ws, cx).entity_id();
    let event = set("B.md", 20.);
    let mut attempted = false;
    ws.update_in(cx, |ws, window, cx| {
        ws.base_event_with_writer(id, &event, window, cx, |_, path, old, text, _| {
            attempted = true;
            assert_eq!(path.as_str(), "B.md");
            assert_eq!(old, b);
            assert!(text.contains("n: 20"));
            Err("injected write failure".into())
        });
    });
    assert!(attempted);
    repaint(cx);
    assert_eq!(disk(&fixture, "B.md"), b);
    fs::write(fixture.root.join("B.md"), "external").unwrap();
    press(&ws, cx, "secondary-z");
    assert_eq!(disk(&fixture, "A.md"), a);
    assert_eq!(disk(&fixture, "B.md"), "external");
    press(&ws, cx, "secondary-shift-z");
    assert_eq!(disk(&fixture, "A.md"), changed);
    assert_eq!(disk(&fixture, "B.md"), "external");
}

#[gpui::test]
fn an_unreadable_row_keeps_the_previous_undo_and_no_phantom_step(cx: &mut TestAppContext) {
    let (a, b) = ("---\nn: 1\n---\n", "---\nn: 2\n---\n");
    let fixture = Fixture::new(&[("R.base", BASE), ("A.md", a), ("B.md", b)]);
    let (ws, cx) = open(cx, &fixture);
    emit(&ws, cx, vec![set("A.md", 10.)]);
    let changed = disk(&fixture, "A.md");
    assert!(changed.contains("n: 10"));

    // A directory cannot be read as a note, even when the tests run as root.
    let b_path = fixture.root.join("B.md");
    fs::remove_file(&b_path).unwrap();
    fs::create_dir(&b_path).unwrap();
    emit(&ws, cx, vec![set("B.md", 20.)]);
    fs::remove_dir(&b_path).unwrap();
    fs::write(&b_path, "external").unwrap();

    press(&ws, cx, "secondary-z");
    assert_eq!(disk(&fixture, "A.md"), a);
    assert_eq!(disk(&fixture, "B.md"), "external");
    press(&ws, cx, "secondary-shift-z");
    assert_eq!(disk(&fixture, "A.md"), changed);
    assert_eq!(disk(&fixture, "B.md"), "external");
}

#[gpui::test]
fn a_note_made_a_file_moved_and_a_view_changed_are_undone_in_turn(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("R.base", BASE), ("A.md", "a"), ("Sub/keep.md", "k")]);
    let (ws, cx) = open(cx, &fixture);
    let saved = disk(&fixture, "R.base");

    emit(&ws, cx, vec![BaseViewEvent::MoveFile { path: path("A.md"), folder: Some(path("Sub")) }]);
    assert!(fixture.root.join("Sub/A.md").exists());
    let mut changed = olivin_bases::model::BaseFile::parse(&saved).unwrap().views.remove(0);
    changed.set_option_text("rowHeight", "tall");
    emit(&ws, cx, vec![BaseViewEvent::ViewChanged(changed)]);
    assert!(disk(&fixture, "R.base").contains("tall"));

    press(&ws, cx, "secondary-z");
    assert!(!disk(&fixture, "R.base").contains("tall"));
    assert!(fixture.root.join("Sub/A.md").exists());
    press(&ws, cx, "secondary-z");
    assert!(fixture.root.join("A.md").exists() && !fixture.root.join("Sub/A.md").exists());
    press(&ws, cx, "secondary-shift-z");
    assert!(fixture.root.join("Sub/A.md").exists());

    let id = view(&ws, cx).entity_id();
    let note =
        BaseViewEvent::NewNote { properties: vec![("n".into(), PropertyValue::Number(3.))], place: NotePlace::Host };
    emit(&ws, cx, vec![note]);
    assert!(fixture.root.join("Untitled.md").exists());
    cx.update(|window, app| ws.update(app, |ws, cx| ws.step_base(id, true, window, cx)));
    repaint(cx);
    assert!(!fixture.root.join("Untitled.md").exists());
    cx.update(|window, app| ws.update(app, |ws, cx| ws.step_base(id, false, window, cx)));
    repaint(cx);
    assert!(disk(&fixture, "Untitled.md").contains("n: 3"));
}

const BLOCK_NOTE: &str = "Intro\n\n```base\nviews: [{type: table, order: [file.name]}]\n```\n\nEnd\n";
const BLOCK_BODY: &str = "views: [{type: table, order: [file.name]}]";

/// The text of the note as its open editor has it.
fn note(cx: &mut VisualTestContext, editor: &Entity<Editor>) -> String {
    cx.read(|app| editor.read(app).text().to_owned())
}

/// The base in the first `base` block of the note, and its id.
fn block_base(
    ws: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    note: &str,
) -> (Entity<olivin_base_view::BaseView>, gpui::EntityId) {
    cx.read(|app| {
        let ws = ws.read(app);
        let tab = ws.tabs.iter().find(|tab| tab.path() == Some(&path(note))).unwrap();
        let host = tab.note_bases.iter().find(|host| host.path().is_none()).unwrap();
        (host.base.view.clone(), host.id())
    })
}

fn open_note<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: vec!["Note.md".into()], ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1200.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn tall(base: &Entity<olivin_base_view::BaseView>, cx: &mut VisualTestContext) {
    let mut changed = olivin_bases::model::BaseFile::parse(BLOCK_BODY).unwrap().views.remove(0);
    changed.set_option_text("rowHeight", "tall");
    cx.update(|_, app| base.update(app, |_, cx| cx.emit(BaseViewEvent::ViewChanged(changed))));
    repaint(cx);
}

#[gpui::test]
fn a_base_in_a_note_undoes_its_block_though_the_note_changed(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Note.md", BLOCK_NOTE), ("A.md", "A")]);
    let (ws, cx) = open_note(cx, &fixture);
    let (base, id) = block_base(&ws, cx, "Note.md");
    tall(&base, cx);
    repaint(cx);
    let editor = cx.read(|app| ws.read(app).open_editor(&path("Note.md")).unwrap().clone());
    assert!(note(cx, &editor).contains("tall"));
    // The rest of the note changes: that does not stop the undo of the block.
    cx.update(|_, app| {
        editor.update(app, |editor, cx| {
            let end = editor.text().len();
            assert!(editor.edit(&Edit { range: end..end, text: "\nMore\n".into() }, cx));
        })
    });
    repaint(cx);
    cx.update(|window, app| ws.update(app, |ws, cx| ws.step_base(id, true, window, cx)));
    repaint(cx);
    let text = note(cx, &editor);
    assert!(text.contains(BLOCK_BODY) && text.contains("More"), "{text}");
    cx.update(|window, app| ws.update(app, |ws, cx| ws.step_base(id, false, window, cx)));
    repaint(cx);
    let text = note(cx, &editor);
    assert!(text.contains("tall") && text.contains("More"), "{text}");
}

#[gpui::test]
fn a_block_changed_since_is_named_and_left_alone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Note.md", BLOCK_NOTE), ("A.md", "A")]);
    let (ws, cx) = open_note(cx, &fixture);
    let (base, id) = block_base(&ws, cx, "Note.md");
    tall(&base, cx);
    repaint(cx);
    let editor = cx.read(|app| ws.read(app).open_editor(&path("Note.md")).unwrap().clone());
    cx.update(|_, app| {
        editor.update(app, |editor, cx| {
            let range = editor.host_blocks().first().unwrap().range.clone();
            assert!(editor.edit(&Edit { range, text: "views: [{type: list}]".into() }, cx));
        })
    });
    repaint(cx);
    cx.update(|window, app| ws.update(app, |ws, cx| ws.step_base(id, true, window, cx)));
    repaint(cx);
    assert!(note(cx, &editor).contains("type: list"));
    let status = crate::ui_tests::status(cx, &ws).unwrap_or_default();
    assert!(status.contains("Note.md"), "{status}");
}
