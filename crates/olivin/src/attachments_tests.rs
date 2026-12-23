use gpui::{ClipboardItem, Image, ImageFormat, TestAppContext};

use crate::root::Launch;
use crate::ui_tests::{Fixture, opening, repaint, start, text, workspace};

#[gpui::test]
fn pasting_an_image_writes_and_links_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "")]);
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    cx.update(|_, app| {
        app.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, vec![1, 2, 3])))
    });
    cx.simulate_keystrokes("secondary-v");
    repaint(cx);
    assert_eq!(std::fs::read(fixture.root.join("Pasted image.png")).unwrap(), [1, 2, 3]);
    assert_eq!(text(cx, &workspace).as_deref(), Some("![[Pasted image.png]]"));
}

use crate::ui_tests::status;
use crate::workspace::{TabKind, Workspace};
use gpui::{Entity, VisualTestContext};
use olivin_core::VaultPath;
use olivin_vault::{AttachmentPlace, Vault, VaultConfig};
use std::path::PathBuf;

fn save_place(fixture: &Fixture, place: AttachmentPlace) {
    let vault = Vault::open(&fixture.root).unwrap();
    let mut config = VaultConfig::default();
    config.attachments = place;
    config.save(&vault).unwrap();
}

fn drop_files(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, files: Vec<PathBuf>, after: Option<bool>) {
    cx.update(|window, app| {
        workspace.update(app, |workspace, cx| {
            let note = workspace.active_note().unwrap();
            let TabKind::Note(editor) = &workspace.tabs.get(workspace.active.unwrap()).unwrap().kind else {
                panic!("note")
            };
            let editor = editor.clone();
            workspace.dropped_attachments(&editor, &note, &files, cx);
            if let Some(close) = after {
                if close {
                    workspace.close(0, window, cx);
                } else {
                    workspace.activate(1, window, cx);
                }
            }
        })
    });
    repaint(cx);
}

fn paste_case(cx: &mut TestAppContext, place: AttachmentPlace, directory: &str) {
    let fixture = Fixture::new(&[("notes/note.md", "")]);
    save_place(&fixture, place);
    let launch = Launch { open: vec!["notes/note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    cx.update(|_, app| {
        app.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, vec![1, 2, 3])))
    });
    cx.simulate_keystrokes("secondary-v");
    repaint(cx);
    let path = fixture.root.join(directory).join("Pasted image.png");
    assert_eq!(std::fs::read(path).unwrap(), [1, 2, 3]);
    assert_eq!(text(cx, &workspace).as_deref(), Some("![[Pasted image.png]]"));
    cx.read(|app| {
        let workspace = workspace.read(app);
        let note = VaultPath::new("notes/note.md").unwrap();
        assert_eq!(
            workspace.session.index().resolve("Pasted image.png", &note),
            VaultPath::from_fs(&fixture.root, &fixture.root.join(directory).join("Pasted image.png")).as_ref()
        );
    });
    cx.simulate_keystrokes("secondary-v");
    repaint(cx);
    assert!(fixture.root.join(directory).join("Pasted image 1.png").is_file());
}

#[gpui::test]
fn paste_to_vault(cx: &mut TestAppContext) {
    paste_case(cx, AttachmentPlace::VaultRoot, "");
}
#[gpui::test]
fn paste_to_folder(cx: &mut TestAppContext) {
    paste_case(cx, AttachmentPlace::Folder(VaultPath::new("assets").unwrap()), "assets");
}
#[gpui::test]
fn paste_beside_note(cx: &mut TestAppContext) {
    paste_case(cx, AttachmentPlace::SameFolder, "notes");
}
#[gpui::test]
fn paste_to_subfolder(cx: &mut TestAppContext) {
    paste_case(cx, AttachmentPlace::Subfolder("assets".into()), "notes/assets");
}

#[gpui::test]
fn drop_external_files_and_internal_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", ""), ("other.md", "other")]);
    let external = tempfile::tempdir().unwrap();
    let picture = external.path().join("photo.png");
    let pdf = external.path().join("paper.pdf");
    std::fs::write(&picture, b"png").unwrap();
    std::fs::write(&pdf, b"pdf").unwrap();
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    drop_files(cx, &workspace, vec![picture, pdf, fixture.root.join("other.md")], None);
    assert_eq!(text(cx, &workspace).as_deref(), Some("![[photo.png]]\n[[paper.pdf]]\n[[other]]"));
    assert_eq!(std::fs::read(fixture.root.join("photo.png")).unwrap(), b"png");
    assert_eq!(std::fs::read(fixture.root.join("paper.pdf")).unwrap(), b"pdf");
    assert!(!fixture.root.join("other 1.md").exists());
}

#[gpui::test]
fn a_dropped_note_with_invalid_utf8_reports_the_error_without_a_broken_link(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "original")]);
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    let bad = fixture.root.join("bad.md");
    std::fs::write(&bad, [0xff]).unwrap();
    let editor = cx.read(|app| workspace.read(app).note_for_test().unwrap().clone());
    editor.update(cx, |_, cx| cx.emit(olivin_editor::EditorEvent::Dropped(vec![bad])));
    repaint(cx);
    assert!(status(cx, &workspace).unwrap().starts_with("bad.md:"));
    assert_eq!(text(cx, &workspace).as_deref(), Some("original"));
}

#[gpui::test]
fn a_blocked_attachment_folder_does_not_insert_a_link(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "original"), ("assets", "file")]);
    save_place(&fixture, AttachmentPlace::Folder(VaultPath::new("assets").unwrap()));
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    workspace.update(cx, |ws, cx| {
        let attachment = olivin_editor::Attachment { name: "picture.png".into(), bytes: vec![0] };
        let editor = ws.note_for_test().unwrap().clone();
        ws.pasted_attachment(&editor, &ws.active_note().unwrap(), &attachment, cx);
    });
    assert!(status(cx, &workspace).unwrap().starts_with("picture.png:"));
    assert_eq!(text(cx, &workspace).as_deref(), Some("original"));
}

#[gpui::test]
fn drop_folder_and_missing_file_report_errors(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "")]);
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    drop_files(cx, &workspace, vec![fixture.root.clone()], None);
    assert!(status(cx, &workspace).unwrap().contains("not a file"));
    drop_files(cx, &workspace, vec![fixture.root.join("missing.pdf")], None);
    assert!(status(cx, &workspace).unwrap().contains("missing.pdf"));
    assert_eq!(text(cx, &workspace).as_deref(), Some(""));
}

#[gpui::test]
fn drop_survives_tab_change(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("one.md", ""), ("two.md", "")]);
    let external = tempfile::tempdir().unwrap();
    let file = external.path().join("late.png");
    std::fs::write(&file, b"png").unwrap();
    let launch = Launch { open: vec!["one.md".into(), "two.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    cx.simulate_keystrokes("secondary-1");
    repaint(cx);
    drop_files(cx, &workspace, vec![file], Some(false));
    assert_eq!(status(cx, &workspace), None);
    cx.simulate_keystrokes("secondary-1");
    repaint(cx);
    assert_eq!(text(cx, &workspace).as_deref(), Some("![[late.png]]"));
}

#[gpui::test]
fn drop_survives_closed_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("one.md", ""), ("two.md", "")]);
    let external = tempfile::tempdir().unwrap();
    let file = external.path().join("late.png");
    std::fs::write(&file, b"png").unwrap();
    let launch = Launch { open: vec!["one.md".into(), "two.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    cx.simulate_keystrokes("secondary-1");
    repaint(cx);
    drop_files(cx, &workspace, vec![file], Some(true));
    assert_eq!(status(cx, &workspace).as_deref(), Some("late.png imported, its note is closed"));
    assert!(fixture.root.join("late.png").is_file());
    cx.read(|app| {
        assert!(workspace.read(app).session.index().resolve("late.png", &VaultPath::new("two.md").unwrap()).is_some())
    });
}

#[gpui::test]
#[ignore]
fn benchmark_drop_64_mib(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "")]);
    let external = tempfile::tempdir().unwrap();
    let file = external.path().join("large.bin");
    std::fs::File::create(&file).unwrap().set_len(64 * 1024 * 1024).unwrap();
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    let started = std::time::Instant::now();
    cx.update(|_, app| {
        workspace.update(app, |workspace, cx| {
            let note = workspace.active_note().unwrap();
            let TabKind::Note(editor) = &workspace.tabs.get(workspace.active.unwrap()).unwrap().kind else {
                panic!("note")
            };
            workspace.dropped_attachments(&editor.clone(), &note, &[file], cx);
        })
    });
    println!("64 MiB drop main thread: {:?}", started.elapsed());
    repaint(cx);
}
