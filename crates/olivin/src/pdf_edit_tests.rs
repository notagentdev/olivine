//! Headless tests of changing the PDF file itself: the write and its checks, the version in file recovery, undo
//! and redo, and the links of the notes that follow a page which moved or left.

use gpui::{Entity, TestAppContext, VisualTestContext};
use olivin_core::VaultPath;
use olivin_pdf::engine::{Document, OpenError};
use olivin_pdf::{LinkTarget, PdfRect};
use olivin_pdf_edit::{Change, Markup};
use olivin_pdf_view::{FileRequest, LinkPlace, PdfEvent};

use super::Workspace;
use crate::root::Root;
use crate::ui_tests::{Fixture, click, disk, opening, path, repaint, row_of, start, status, tabs, workspace};

/// A PDF a test made: one page per text, with the cross-reference table in the right place.
fn make_pdf(pages: &[&str]) -> Vec<u8> {
    build(page_objects(pages))
}

/// The same file, with a signature in it: changing it breaks the signature, so the app asks first.
fn make_signed_pdf(pages: &[&str]) -> Vec<u8> {
    let mut objects = page_objects(pages);
    objects.push("<< /Type /Sig /ByteRange [0 0 9999999999 9999999999] >>".to_owned());
    let bytes = build(objects);
    // Fill in the range with numbers of the same width, so that every offset stays where the table says.
    let placeholder = "[0 0 9999999999 9999999999]";
    let length = 8;
    let start = bytes.len().saturating_sub(length);
    let filled = format!("[0 0 {start:010} {length:010}]");
    let kept = match bytes.windows(placeholder.len()).position(|window| window == placeholder.as_bytes()) {
        Some(at) => at,
        None => return bytes,
    };
    let mut out = bytes;
    out.splice(kept..kept + placeholder.len(), filled.bytes());
    out
}

/// The objects of a file of `pages` pages: the catalogue, the page tree, a font, then a page and its text each.
fn page_objects(pages: &[&str]) -> Vec<String> {
    let count = pages.len();
    let kids = (0..count).map(|page| format!("{} 0 R", 4 + 2 * page)).collect::<Vec<_>>().join(" ");
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{kids}] /Count {count} /MediaBox [0 0 600 800] /Resources << /Font << /F1 3 0 R >> >> >>"
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    for (page, text) in pages.iter().enumerate() {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /Contents {} 0 R >>", 5 + 2 * page));
        let stream = format!("BT /F1 24 Tf 40 700 Td ({text}) Tj ET");
        objects.push(format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()));
    }
    objects
}

/// Writes the objects, their cross-reference table and the trailer.
fn build(objects: Vec<String>) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    let trailer = format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
    out.extend_from_slice(trailer.as_bytes());
    out
}

/// A vault with `a.md` and a PDF called `Paper.pdf` made from `bytes`, the PDF open, and a folder for file recovery.
fn open_pdf<'a>(
    cx: &'a mut TestAppContext,
    note: &str,
    bytes: Vec<u8>,
) -> (Fixture, Entity<Root>, &'a mut VisualTestContext) {
    open_pdf_at(cx, &[("a.md", note)], "Paper.pdf", bytes)
}

/// The vault of `files`, with the PDF at `pdf` made from `bytes`, the PDF open, and a folder for file recovery.
fn open_pdf_at<'a>(
    cx: &'a mut TestAppContext,
    files: &[(&str, &str)],
    pdf: &str,
    bytes: Vec<u8>,
) -> (Fixture, Entity<Root>, &'a mut VisualTestContext) {
    let fixture = Fixture::new(files);
    let at = fixture.root.join(pdf);
    if let Some(folder) = at.parent() {
        std::fs::create_dir_all(folder).expect("the folder of the PDF");
    }
    std::fs::write(&at, bytes).expect("write the PDF");
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let folder = fixture.dir.path().join("recovery");
    ws.update(cx, |ws, cx| ws.set_snapshot_folder(folder, 1_000, cx));
    // The folders of the sidebar are folded away until a row opens one.
    let mut folder = String::new();
    for part in pdf.split('/').take(pdf.split('/').count().saturating_sub(1)) {
        if !folder.is_empty() {
            folder.push('/');
        }
        folder.push_str(part);
        click(cx, &row_of(cx, &ws, &folder));
    }
    click(cx, &row_of(cx, &ws, pdf));
    repaint(cx);
    (fixture, root, cx)
}

/// The reader of the PDF tab.
fn reader(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> Entity<olivin_pdf_view::PdfView> {
    let file = ws.read_with(cx, |ws, _| ws.file_view_for_test().expect("a PDF tab").clone());
    file.read_with(cx, |file, _| file.pdf().expect("a reader").clone())
}

/// Highlights a word of `page`, the way the selection menu does.
fn highlight(reader: &Entity<olivin_pdf_view::PdfView>, cx: &mut VisualTestContext, page: usize) {
    let change = Change::AddMarkup {
        page,
        kind: Markup::Highlight,
        quads: vec![PdfRect { x0: 30., y0: 100., x1: 50., y1: 120. }],
        color: [1., 1., 0.],
        contents: None,
    };
    reader.update(cx, |_, cx| cx.emit(PdfEvent::Change(change)));
    repaint(cx);
}

/// Sends one change to the app and lets the write happen.
fn change(reader: &Entity<olivin_pdf_view::PdfView>, cx: &mut VisualTestContext, change: Change) {
    reader.update(cx, |_, cx| cx.emit(PdfEvent::Change(change)));
    repaint(cx);
}

fn bytes(fixture: &Fixture) -> Vec<u8> {
    std::fs::read(fixture.root.join("Paper.pdf")).expect("read the PDF")
}

fn pages(of: &std::path::Path) -> usize {
    Document::open(std::fs::read(of).expect("read the PDF"), None).expect("open the PDF").page_count()
}

fn steps(ws: &Entity<Workspace>, cx: &TestAppContext) -> (usize, usize) {
    steps_of(ws, cx, "Paper.pdf")
}

fn steps_of(ws: &Entity<Workspace>, cx: &TestAppContext, file: &str) -> (usize, usize) {
    ws.read_with(cx, |ws, _| ws.pdf.edits.steps(&path(file)))
}

/// The file the user chose in the page menu.
fn pick(ws: &Entity<Workspace>, cx: &mut VisualTestContext, request: FileRequest, path: &std::path::Path) {
    let file = ws.read_with(cx, |ws, _| ws.file_view_for_test().expect("a PDF tab").clone());
    cx.update(|window, app| ws.update(app, |ws, cx| ws.pdf_picked(&file, request, path, window, cx)));
    repaint(cx);
}

fn command(cx: &mut VisualTestContext, id: &str) {
    let command = crate::commands::find(id).expect("a command");
    cx.update(|window, app| window.dispatch_action((command.action)(), app));
    repaint(cx);
}

#[gpui::test]
fn a_highlight_is_written_into_the_file_and_kept_by_file_recovery(cx: &mut TestAppContext) {
    let original = make_pdf(&["one", "two"]);
    let (fixture, root, cx) = open_pdf(cx, "", original.clone());
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    highlight(&reader, cx, 0);
    let written = bytes(&fixture);
    assert_ne!(written, original, "the file is changed");
    let document = Document::open(written.clone(), None).expect("the changed file opens");
    assert_eq!(document.page_count(), 2, "no page is lost");
    assert_eq!(document.annotations(0).len(), 1, "the highlight is in the file");
    assert!(document.annotations(1).is_empty());
    assert_eq!(steps(&ws, cx), (1, 0));
    let kept = std::fs::read_dir(fixture.dir.path().join("recovery")).expect("the recovery folder");
    assert!(kept.count() > 0, "the version before the change went to file recovery");
}

#[gpui::test]
fn the_change_of_a_pdf_is_taken_back_and_made_again(cx: &mut TestAppContext) {
    let original = make_pdf(&["one"]);
    let (fixture, root, cx) = open_pdf(cx, "", original.clone());
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    highlight(&reader, cx, 0);
    let written = bytes(&fixture);
    command(cx, "pdf:undo");
    assert_eq!(bytes(&fixture), original, "the file is the one before the change");
    assert_eq!(steps(&ws, cx), (0, 1));
    command(cx, "pdf:redo");
    assert_eq!(bytes(&fixture), written, "the change is made again");
    assert_eq!(steps(&ws, cx), (1, 0));
    let document = Document::open(bytes(&fixture), None).expect("the file opens");
    assert_eq!(document.annotations(0).len(), 1);
}

#[gpui::test]
fn a_file_that_another_program_changed_is_not_overwritten(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "", make_pdf(&["one"]));
    let ws = workspace(cx, &root);
    highlight(&reader(cx, &ws), cx, 0);
    let other = make_pdf(&["elsewhere"]);
    std::fs::write(fixture.root.join("Paper.pdf"), &other).expect("another program writes the file");
    // The tab still shows the file of before: its change does not belong to the file on disk.
    highlight(&reader(cx, &ws), cx, 0);
    assert_eq!(bytes(&fixture), other, "the file of the other program is left alone");
    assert_eq!(steps(&ws, cx), (0, 0), "the history of the old file is gone with the tab");
    let message = status(cx, &ws).unwrap_or_default();
    assert!(message.contains("another program"), "{message}");
}

#[gpui::test]
fn a_tab_that_was_left_behind_changes_the_file_it_shows_now(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "", make_pdf(&["one"]));
    let ws = workspace(cx, &root);
    // A highlight is written, and the tab reloads the file it wrote.
    highlight(&reader(cx, &ws), cx, 0);
    let before = reader(cx, &ws);
    // Another program writes the file, while the tab still shows the one of before.
    let other = make_pdf(&["elsewhere", "and more"]);
    std::fs::write(fixture.root.join("Paper.pdf"), &other).expect("another program writes the file");
    highlight(&before, cx, 0);
    assert_eq!(steps(&ws, cx), (0, 0));
    command(cx, "pdf:undo");
    let message = status(cx, &ws).unwrap_or_default();
    assert!(message.contains("Nothing to undo"), "{message}");
    // The tab shows the file of the other program now, and a change belongs to that one.
    let reloaded = reader(cx, &ws);
    highlight(&reloaded, cx, 0);
    let document = Document::open(bytes(&fixture), None).expect("the changed file opens");
    assert_eq!(document.page_count(), 2, "the pages of the other program are kept");
    assert_eq!(document.annotations(0).len(), 1, "the change is written on top of it");
    assert_eq!(steps(&ws, cx), (1, 0), "and it has a history of its own");
}

#[gpui::test]
fn a_signed_pdf_is_changed_only_after_a_yes(cx: &mut TestAppContext) {
    let signed = make_signed_pdf(&["one"]);
    let (fixture, root, cx) = open_pdf(cx, "", signed.clone());
    assert!(Document::open(signed.clone(), None).expect("the signed file opens").signed());
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    highlight(&reader, cx, 0);
    assert_eq!(bytes(&fixture), signed, "the signed file is not touched before the answer");
    assert_eq!(steps(&ws, cx), (0, 0));
    // A yes, as the question would give.
    ws.update(cx, |ws, _| {
        if let Some(version) = ws.pdf.edits.keep(&path("Paper.pdf")) {
            version.asked = true;
        }
    });
    highlight(&reader, cx, 0);
    assert_ne!(bytes(&fixture), signed, "after the yes the change is written");
    assert_eq!(steps(&ws, cx), (1, 0));
}

#[gpui::test]
fn moving_a_page_rewrites_the_links_of_the_vault(cx: &mut TestAppContext) {
    let note = "see [[Paper.pdf#page=2]] and [[Paper.pdf#page=1&height=240]]";
    let (fixture, root, cx) = open_pdf(cx, note, make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    assert_eq!(
        disk(&fixture, "a.md"),
        "see [[Paper.pdf#page=1]] and [[Paper.pdf#page=2&height=240]]",
        "every link follows the page that moved, in the same step"
    );
    assert_eq!(pages(&fixture.root.join("Paper.pdf")), 2, "no page is lost");
}

#[gpui::test]
fn extracting_pages_makes_a_new_file_and_the_links_follow_it(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "[[Paper.pdf#page=2]]", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::ExtractPages { pages: vec![1] });
    let made = fixture.root.join("Paper-pages-2.pdf");
    assert!(made.exists(), "the pages are a new file next to the old one");
    assert_eq!(pages(&made), 1);
    assert_eq!(pages(&fixture.root.join("Paper.pdf")), 1, "the pages left the old file");
    assert_eq!(disk(&fixture, "a.md"), "[[Paper-pages-2.pdf#page=1]]", "the link follows the page");
}

#[gpui::test]
fn a_deleted_page_leaves_the_links_without_a_page(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "[[Paper.pdf#page=2]]", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::DeletePages { pages: vec![1] });
    assert_eq!(pages(&fixture.root.join("Paper.pdf")), 1);
    assert_eq!(disk(&fixture, "a.md"), "[[Paper.pdf]]", "the link stays, without a page that is gone");
}

#[gpui::test]
fn a_change_that_does_not_belong_to_the_file_leaves_it_byte_for_byte(cx: &mut TestAppContext) {
    let original = make_pdf(&["one", "two"]);
    let (fixture, root, cx) = open_pdf(cx, "", original.clone());
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::RotatePages { pages: vec![99], degrees: 90 });
    assert_eq!(bytes(&fixture), original, "the file is not written");
    assert_eq!(steps(&ws, cx), (0, 0));
    let message = status(cx, &ws).unwrap_or_default();
    assert!(message.contains("not changed"), "{message}");
}

#[gpui::test]
fn the_pages_of_another_file_are_inserted_and_appended(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "", make_pdf(&["one"]));
    let ws = workspace(cx, &root);
    let extra = fixture.dir.path().join("extra.pdf");
    std::fs::write(&extra, make_pdf(&["three"])).expect("write the other PDF");
    pick(&ws, cx, FileRequest::InsertPages { at: 0 }, &extra);
    assert_eq!(pages(&fixture.root.join("Paper.pdf")), 2, "the page is in");
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::InsertBlankPage { at: 2 });
    assert_eq!(pages(&fixture.root.join("Paper.pdf")), 3, "an empty page is in");
    pick(&ws, cx, FileRequest::Append, &extra);
    assert_eq!(pages(&fixture.root.join("Paper.pdf")), 4, "the file is appended");
}

#[gpui::test]
fn a_file_is_not_inserted_into_a_tab_that_shows_an_old_version(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "", make_pdf(&["one"]));
    let ws = workspace(cx, &root);
    let other = make_pdf(&["elsewhere"]);
    std::fs::write(fixture.root.join("Paper.pdf"), &other).expect("another program writes the file");
    let extra = fixture.dir.path().join("extra.pdf");
    std::fs::write(&extra, make_pdf(&["three"])).expect("write the other PDF");
    pick(&ws, cx, FileRequest::InsertPages { at: 0 }, &extra);
    assert_eq!(bytes(&fixture), other, "the file of the other program is left alone");
    let message = status(cx, &ws).unwrap_or_default();
    assert!(message.contains("another program"), "{message}");
}

#[gpui::test]
fn text_that_is_not_saved_yet_is_written_before_the_change(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "[[Paper.pdf#page=2]]", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    click(cx, &row_of(cx, &ws, "a.md"));
    repaint(cx);
    cx.simulate_input("!");
    repaint(cx);
    assert_eq!(
        tabs(cx, &ws),
        [("Paper.pdf".to_owned(), false), ("a".to_owned(), true)],
        "the note has text that is not saved"
    );
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    assert_eq!(
        disk(&fixture, "a.md"),
        "![[Paper.pdf#page=1]]",
        "the text is saved first, and its link follows the page"
    );
    assert_eq!(
        tabs(cx, &ws),
        [("Paper.pdf".to_owned(), false), ("a".to_owned(), false)],
        "the tab shows the saved text"
    );
}

#[gpui::test]
fn undoing_a_page_move_takes_the_links_back(cx: &mut TestAppContext) {
    let original = make_pdf(&["one", "two"]);
    let (fixture, root, cx) = open_pdf(cx, "[[Paper.pdf#page=2]]", original.clone());
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    assert_eq!(disk(&fixture, "a.md"), "[[Paper.pdf#page=1]]");
    command(cx, "pdf:undo");
    assert_eq!(bytes(&fixture), original, "the file is the one before the change");
    assert_eq!(disk(&fixture, "a.md"), "[[Paper.pdf#page=2]]", "the link goes back with the page");
    command(cx, "pdf:redo");
    assert_eq!(disk(&fixture, "a.md"), "[[Paper.pdf#page=1]]", "and follows it again");
}

#[gpui::test]
fn undo_does_not_overwrite_an_externally_replaced_pdf_or_move_its_links(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "[[Paper.pdf#page=2]]", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    assert_eq!(disk(&fixture, "a.md"), "[[Paper.pdf#page=1]]");
    let replacement = make_pdf(&["external"]);
    std::fs::write(fixture.root.join("Paper.pdf"), &replacement).expect("another editor replaces the PDF");
    command(cx, "pdf:undo");
    assert_eq!(bytes(&fixture), replacement, "the external PDF is preserved");
    assert_eq!(disk(&fixture, "a.md"), "[[Paper.pdf#page=1]]", "the link is not moved back");
}

#[gpui::test]
fn a_note_that_is_not_what_the_change_left_behind_is_named(cx: &mut TestAppContext) {
    let original = make_pdf(&["one", "two"]);
    let (fixture, root, cx) = open_pdf(cx, "[[Paper.pdf#page=2]]", original.clone());
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    std::fs::write(fixture.root.join("a.md"), "edited in between").expect("another editor writes the note");
    command(cx, "pdf:undo");
    assert_eq!(bytes(&fixture), original, "the file is taken back all the same");
    assert_eq!(disk(&fixture, "a.md"), "edited in between", "the text of the other editor is kept");
}

#[gpui::test]
fn extracted_pages_are_put_beside_the_pdf(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf_at(cx, &[("a.md", "")], "docs/Paper.pdf", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::ExtractPages { pages: vec![1] });
    assert!(fixture.root.join("docs/Paper-pages-2.pdf").exists(), "the new file is beside the PDF");
    assert!(!fixture.root.join("Paper-pages-2.pdf").exists(), "and not in the root of the vault");
}

#[gpui::test]
fn an_extraction_that_is_refused_leaves_no_new_file(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    // A folder for the versions that cannot be written: without the old version nothing is changed.
    let blocked = fixture.root.join("a.md");
    ws.update(cx, |ws, cx| ws.set_snapshot_folder(blocked, 1_000, cx));
    change(&reader, cx, Change::ExtractPages { pages: vec![1] });
    assert!(!fixture.root.join("Paper-pages-2.pdf").exists(), "no new file is left behind");
    assert_eq!(pages(&fixture.root.join("Paper.pdf")), 2, "and the PDF is left as it is");
}

#[gpui::test]
fn a_renamed_pdf_starts_its_history_again(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "", make_pdf(&["one"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    highlight(&reader, cx, 0);
    assert_eq!(steps(&ws, cx), (1, 0));
    ws.update(cx, |ws, cx| {
        let _ = ws.relocate_result(&path("Paper.pdf"), &path("Notes.pdf"), "rename", cx);
    });
    repaint(cx);
    assert!(fixture.root.join("Notes.pdf").exists(), "the file has its new name");
    assert_eq!(steps_of(&ws, cx, "Notes.pdf"), (0, 0), "the renamed file starts again");
    assert_eq!(steps_of(&ws, cx, "Paper.pdf"), (0, 0), "and no other file gets the history");
}

#[gpui::test]
fn an_encrypted_pdf_says_why_it_is_not_changed(cx: &mut TestAppContext) {
    let original = make_pdf(&["one"]);
    let (fixture, root, cx) = open_pdf(cx, "", original.clone());
    let ws = workspace(cx, &root);
    let message =
        ws.read_with(cx, |ws, _| ws.cannot_open(&VaultPath::new("Paper.pdf").expect("a path"), &OpenError::Encrypted));
    assert!(message.contains("encrypted"), "{message}");
    assert!(message.contains("stays as it is"), "{message}");
    assert_eq!(bytes(&fixture), original, "a file with no right to change stays as it is");
}

/// A whiteboard of two cards: a PDF card that shows page 2, and a text card that links to page 1.
fn board_cards() -> String {
    let nodes = concat!(
        r##"{"id":"f1","x":0,"y":0,"width":250,"height":160,"type":"file","file":"Paper.pdf","subpath":"#page=2"},"##,
        r##"{"id":"t1","x":300,"y":0,"width":250,"height":160,"type":"text","text":"see [[Paper.pdf#page=1]]"}"##
    );
    format!("{{\"nodes\":[{nodes}],\"edges\":[]}}")
}

/// The whiteboard of a fixture as `CanvasDoc` reads it.
fn board_of(fixture: &Fixture) -> olivin_canvas::CanvasDoc {
    olivin_canvas::CanvasDoc::from_json(&disk(fixture, "Board.canvas")).expect("a whiteboard")
}

/// What a whiteboard says now: the page of the PDF card, and the text of the text card.
fn cards_of(fixture: &Fixture) -> (Option<String>, Option<String>) {
    let doc = board_of(fixture);
    let file = doc.node("f1").and_then(|node| node.subpath.clone());
    let text = doc.node("t1").and_then(|node| node.text.clone());
    (file, text)
}

#[gpui::test]
fn a_whiteboard_takes_the_pages_of_its_cards_along(cx: &mut TestAppContext) {
    let canvas = board_cards();
    let (fixture, root, cx) =
        open_pdf_at(cx, &[("Board.canvas", canvas.as_str())], "Paper.pdf", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    // A whiteboard is not a note of the index, so it is no backlink: the cards are looked for in the entries.
    let backlinks = ws.read_with(cx, |ws, _| ws.session.index().backlinks(&path("Paper.pdf")).len());
    assert_eq!(backlinks, 0, "a whiteboard is not a note, so the index knows no backlink to it");

    let reader = reader(cx, &ws);
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    let (file, text) = cards_of(&fixture);
    assert_eq!(file.as_deref(), Some("#page=1"), "the PDF card shows the page it showed before the move");
    assert_eq!(text.as_deref(), Some("see [[Paper.pdf#page=2]]"), "and the link of the text card follows it");

    command(cx, "pdf:undo");
    let (file, text) = cards_of(&fixture);
    assert_eq!(file.as_deref(), Some("#page=2"), "the card goes back with the page");
    assert_eq!(text.as_deref(), Some("see [[Paper.pdf#page=1]]"));

    command(cx, "pdf:redo");
    let (file, text) = cards_of(&fixture);
    assert_eq!(file.as_deref(), Some("#page=1"), "and follows it again");
    assert_eq!(text.as_deref(), Some("see [[Paper.pdf#page=2]]"));
}

#[gpui::test]
fn a_whiteboard_card_follows_a_page_that_left_for_a_new_file(cx: &mut TestAppContext) {
    let canvas = board_cards();
    let (fixture, root, cx) =
        open_pdf_at(cx, &[("Board.canvas", canvas.as_str())], "Paper.pdf", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::ExtractPages { pages: vec![1] });
    let doc = board_of(&fixture);
    let file = doc.node("f1").and_then(|node| node.file.clone());
    let subpath = doc.node("f1").and_then(|node| node.subpath.clone());
    assert_eq!(file.as_deref(), Some("Paper-pages-2.pdf"), "the card shows the page in the file it went to");
    assert_eq!(subpath.as_deref(), Some("#page=1"));
}

#[gpui::test]
fn a_link_in_a_front_matter_property_does_not_follow_a_page(cx: &mut TestAppContext) {
    let note = "---\nrelated: \"[[Paper.pdf#page=2]]\"\n---\n\ntext\n";
    let (fixture, root, cx) = open_pdf(cx, note, make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    assert_eq!(disk(&fixture, "a.md"), note, "a property is not a link: it is left as it is");
}

#[gpui::test]
fn a_whiteboard_card_follows_a_page_that_kept_its_number(cx: &mut TestAppContext) {
    // Page 1 of the old file is page 1 of the new one: the page stays and only the file changes.
    let canvas = concat!(
        r##"{"nodes":["##,
        r##"{"id":"f1","x":0,"y":0,"width":250,"height":160,"type":"file","file":"Paper.pdf","subpath":"#page=1"},"##,
        r##"{"id":"t1","x":300,"y":0,"width":250,"height":160,"type":"text","text":"see [[Paper.pdf#page=1]]"}"##,
        r##"],"edges":[]}"##
    );
    let (fixture, root, cx) = open_pdf_at(cx, &[("Board.canvas", canvas)], "Paper.pdf", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::ExtractPages { pages: vec![0] });
    let doc = board_of(&fixture);
    let card = doc.node("f1").and_then(|node| Some((node.file.clone(), node.subpath.clone())));
    assert_eq!(
        card,
        Some((Some("Paper-pages-1.pdf".to_owned()), Some("#page=1".to_owned()))),
        "the card went to the new file and kept its page"
    );
    let text = doc.node("t1").and_then(|node| node.text.clone());
    assert_eq!(
        text.as_deref(),
        Some("see [[Paper-pages-1.pdf#page=1]]"),
        "and the link of the text card follows the page to the new file"
    );
}

#[gpui::test]
fn a_whiteboard_that_cannot_be_read_is_named(cx: &mut TestAppContext) {
    let note = "[[Paper.pdf#page=2]]";
    let (fixture, root, cx) = open_pdf_at(
        cx,
        &[("a.md", note), ("Board.canvas", "{not a whiteboard, it names Paper.pdf")],
        "Paper.pdf",
        make_pdf(&["one", "two"]),
    );
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    assert_eq!(disk(&fixture, "a.md"), "[[Paper.pdf#page=1]]", "the note still follows the page");
    let message = status(cx, &ws).unwrap_or_default();
    assert!(message.contains("could not be updated"), "{message}");
    assert!(message.contains("Board.canvas"), "{message}");
}

#[gpui::test]
fn an_extraction_goes_past_a_hundred_taken_names(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "", make_pdf(&["one", "two"]));
    for attempt in 0..=100 {
        let name = match attempt {
            0 => "Paper-pages-2.pdf".to_owned(),
            n => format!("Paper-pages-2-{n}.pdf"),
        };
        std::fs::write(fixture.root.join(name), b"taken").expect("a file with the name");
    }
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::ExtractPages { pages: vec![1] });
    assert!(fixture.root.join("Paper-pages-2-101.pdf").exists(), "the next free name is used");
    assert_eq!(pages(&fixture.root.join("Paper-pages-2-101.pdf")), 1);
}

#[gpui::test]
fn a_change_is_stopped_when_unsaved_text_cannot_be_saved(cx: &mut TestAppContext) {
    let original = make_pdf(&["one", "two"]);
    let (fixture, root, cx) = open_pdf(cx, "[[Paper.pdf#page=2]]", original.clone());
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    click(cx, &row_of(cx, &ws, "a.md"));
    repaint(cx);
    cx.simulate_input("!");
    repaint(cx);
    // The note cannot be written any more: its unsaved words would be lost by the change.
    let note = fixture.root.join("a.md");
    std::fs::remove_file(&note).expect("remove the note");
    std::fs::create_dir(&note).expect("a folder where the note was");
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    assert_eq!(bytes(&fixture), original, "the PDF is left as it is");
    let message = status(cx, &ws).unwrap_or_default();
    assert!(message.contains("there is text that cannot be saved"), "{message}");
}

#[gpui::test]
fn review_f3_links_are_rewritten_where_the_parser_finds_them(cx: &mut TestAppContext) {
    let note = concat!(
        "[x](Paper.pdf#page=2) [y](<Paper.pdf#page=2>) [Paper.pdf](Paper.pdf#page=2) ",
        "[C# guide](Paper.pdf#page=2) [[Paper.pdf#page=2|Paper.pdf]]\n\n| [[Paper.pdf#page=2\\|t]] |\n| - |\n"
    );
    let (fixture, root, cx) = open_pdf(cx, note, make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::ExtractPages { pages: vec![1] });
    let new = "Paper-pages-2.pdf";
    let want = format!(
        "[x]({new}#page=1) [y](<{new}#page=1>) [Paper.pdf]({new}#page=1) [C# guide]({new}#page=1) \
         [[{new}#page=1|Paper.pdf]]\n\n| [[{new}#page=1\\|t]] |\n| - |\n"
    );
    assert_eq!(disk(&fixture, "a.md"), want);
}

#[gpui::test]
fn review_f3_an_encoded_link_keeps_its_form(cx: &mut TestAppContext) {
    let note = "[x](My%20Paper.pdf#page=2)";
    let (fixture, root, cx) = open_pdf_at(cx, &[("a.md", note)], "My Paper.pdf", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::ExtractPages { pages: vec![1] });
    assert_eq!(disk(&fixture, "a.md"), "[x](My%20Paper-pages-2.pdf#page=1)");
}

#[gpui::test]
fn review_f10_changes_that_follow_at_once_work_on_what_was_written_last(cx: &mut TestAppContext) {
    let original = make_pdf(&["one"]);
    let (fixture, root, cx) = open_pdf(cx, "", original.clone());
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    let turn = Change::RotatePages { pages: vec![0], degrees: 90 };
    // Both are sent before the reader has loaded the first result.
    reader.update(cx, |_, cx| {
        cx.emit(PdfEvent::Change(turn.clone()));
        cx.emit(PdfEvent::Change(turn.clone()));
    });
    repaint(cx);
    assert_eq!(steps(&ws, cx), (2, 0));
    let document = Document::open(bytes(&fixture), None).expect("it opens");
    assert_eq!(document.page(0).expect("a page").rotation, 180);
    cx.update(|window, app| {
        let undo = crate::commands::find("pdf:undo").expect("a command");
        window.dispatch_action((undo.action)(), app);
        window.dispatch_action((undo.action)(), app);
    });
    repaint(cx);
    assert_eq!(bytes(&fixture), original);
    assert_eq!(steps(&ws, cx), (0, 2));
}

#[gpui::test]
fn review_f11_an_encrypted_pdf_is_changed_with_the_password_typed_for_it(cx: &mut TestAppContext) {
    let mut doc = lopdf::Document::load_mem(&make_pdf(&["one"])).expect("it loads");
    doc.trailer.set("ID", vec![lopdf::Object::string_literal("0123456789abcdef"); 2]);
    let state = lopdf::EncryptionState::try_from(lopdf::EncryptionVersion::V2 {
        document: &doc,
        owner_password: "owner",
        user_password: "pw",
        key_length: 128,
        permissions: lopdf::Permissions::all(),
    })
    .expect("the file encrypts");
    doc.encrypt(&state).expect("the file encrypts");
    let mut original = Vec::new();
    doc.save_to(&mut original).expect("it saves");
    let (fixture, root, cx) = open_pdf(cx, "", original.clone());
    let ws = workspace(cx, &root);
    let locked = reader(cx, &ws);
    locked.update(cx, |view, cx| olivin_pdf_view::session::unlock(view, "pw".into(), cx));
    repaint(cx);
    highlight(&locked, cx, 0);
    let written = bytes(&fixture);
    assert_ne!(written, original);
    assert!(matches!(Document::open(written.clone(), None), Err(OpenError::Encrypted)));
    assert_eq!(Document::open(written, Some("pw")).expect("it opens").annotations(0).len(), 1);
    // The tab that shows the new file does not ask again.
    let reader = reader(cx, &ws);
    assert!(reader.read_with(cx, |view, _| view.error.is_none() && !view.session.pages().is_empty()));
}

#[gpui::test]
fn review_f18_a_board_is_named_only_when_it_could_hold_a_link_that_moved(cx: &mut TestAppContext) {
    let (_fixture, root, cx) = open_pdf_at(
        cx,
        &[("Board.canvas", "{broken Paper.pdf"), ("Other.canvas", "{broken")],
        "Paper.pdf",
        make_pdf(&["one", "two"]),
    );
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    highlight(&reader, cx, 0);
    let message = status(cx, &ws).unwrap_or_default();
    assert!(!message.contains("canvas"), "no page moved: {message}");
    // The tab shows the new file with a reader of its own.
    let reader = self::reader(cx, &ws);
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    let message = status(cx, &ws).unwrap_or_default();
    assert!(message.contains("1 notes") && message.contains("Board.canvas"), "{message}");
}

#[gpui::test]
fn review_f23_undo_moves_the_links_written_after_the_change(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "[[Paper.pdf#page=2]]", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    std::fs::write(fixture.root.join("b.md"), "[[Paper.pdf#page=1]]").expect("a note written after");
    crate::ui_tests::apply(cx, &ws, vec![olivin_vault::VaultEvent::Changed(path("b.md"))]);
    command(cx, "pdf:undo");
    assert_eq!(disk(&fixture, "a.md"), "[[Paper.pdf#page=2]]");
    assert_eq!(disk(&fixture, "b.md"), "[[Paper.pdf#page=2]]", "the new link follows its page");
    command(cx, "pdf:redo");
    assert_eq!(disk(&fixture, "b.md"), "[[Paper.pdf#page=1]]");
}

#[gpui::test]
fn review_a_card_that_is_being_typed_is_saved_before_its_links_move(cx: &mut TestAppContext) {
    let canvas = board_cards();
    let (fixture, root, cx) =
        open_pdf_at(cx, &[("Board.canvas", canvas.as_str())], "Paper.pdf", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    click(cx, &row_of(cx, &ws, "Board.canvas"));
    repaint(cx);
    // Select the exact card, then start the normal in-place editor with the selection toolbar.
    let board = ws.read_with(cx, |ws, _| ws.whiteboard_for_test().unwrap().clone());
    board.update(cx, |view, cx| view.jump_to("t1", cx));
    repaint(cx);
    click(cx, "selection-edit");
    repaint(cx);
    cx.simulate_input(" typed [[Paper.pdf#page=2]]");
    repaint(cx);
    let pending = ws.read_with(cx, |ws, cx| {
        let board = ws.whiteboard_for_test().unwrap().read(cx);
        board.written(cx).node("t1").and_then(|node| node.text.clone())
    });
    assert_eq!(pending.as_deref(), Some("see [[Paper.pdf#page=1]] typed [[Paper.pdf#page=2]]"));
    change(&reader, cx, Change::MovePages { pages: vec![1], to: 0 });
    repaint(cx);
    assert_eq!(cards_of(&fixture).1.as_deref(), Some("see [[Paper.pdf#page=2]] typed [[Paper.pdf#page=1]]"));
    crate::ui_tests::advance(cx, 1100);
    assert_eq!(cards_of(&fixture).1.as_deref(), Some("see [[Paper.pdf#page=2]] typed [[Paper.pdf#page=1]]"));
}

/// A click on an element of the reader.
fn press(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("missing {selector}")).center();
    cx.simulate_click(at, gpui::Modifiers::none());
    repaint(cx);
}

fn enable_pdf_changes(fixture: &Fixture, root: &Entity<Root>, cx: &mut VisualTestContext) {
    let file = fixture.dir.path().join("settings.json");
    std::fs::write(&file, r#"{"pdf":{"change_files":true}}"#).unwrap();
    let ws = workspace(cx, root);
    ws.update(cx, |ws, cx| {
        ws.set_settings_file(file, cx);
        ws.pdf_settings_changed(cx);
    });
    repaint(cx);
    assert!(reader(cx, &ws).read_with(cx, |view, _| view.options.can_change));
}

#[gpui::test]
fn review_f5_add_current_place_with_and_without_an_outline(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "", make_pdf(&["one"]));
    enable_pdf_changes(&fixture, &root, cx);
    press(cx, "Sidebar");
    press(cx, "Outline");
    for entries in [1, 2] {
        press(cx, "Add current place");
        repaint(cx);
        assert_eq!(Document::open(bytes(&fixture), None).expect("it opens").outline().len(), entries);
    }
}

#[gpui::test]
fn review_f21_the_sidebar_and_the_way_back_stay_over_a_change(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf(cx, "", make_pdf(&["one", "two"]));
    enable_pdf_changes(&fixture, &root, cx);
    let ws = workspace(cx, &root);
    let old = reader(cx, &ws);
    press(cx, "Sidebar");
    press(cx, "Outline");
    old.update(cx, |view, cx| view.open_fragment(olivin_pdf::links::Fragment::parse("page=2"), cx));
    repaint(cx);
    let before = old.read_with(cx, |view, _| view.scroll.y);
    assert!(before > 0., "the jump scrolled to page two before the edit");
    change(&old, cx, Change::RotatePages { pages: vec![0], degrees: 90 });
    repaint(cx);
    let new = reader(cx, &ws);
    assert_ne!(new, old);
    assert!(cx.debug_bounds("Add current place").is_some(), "the sidebar is open on its tab");
    let scroll = new.read_with(cx, |view, _| view.scroll.y);
    assert!(scroll > 0., "reloading the edited PDF kept the reader on page two");
    press(cx, "Back");
    assert!(new.read_with(cx, |view, _| view.scroll.y) < scroll, "the way back stays");
}

/// Pastes `copied` over a place of page 1 and gives the target of the link that is new, when there is one.
fn paste(cx: &mut VisualTestContext, ws: &Entity<Workspace>, fixture: &Fixture, copied: &str) -> Option<LinkTarget> {
    let links = || {
        let written = std::fs::read(fixture.root.join("In/Paper.pdf")).expect("the file");
        Document::open(written, None).expect("it opens").links(0)
    };
    let before = links().len();
    let reader = reader(cx, ws);
    let at = LinkPlace::New(vec![(0, vec![PdfRect { x0: 20., y0: 20., x1: 80., y1: 40. }])]);
    let text = copied.to_owned();
    reader.update(cx, |_, cx| cx.emit(PdfEvent::PasteLink { at, text }));
    repaint(cx);
    repaint(cx);
    links().into_iter().nth(before).map(|link| link.target)
}

#[gpui::test]
fn review_f12_f13_a_copied_link_goes_where_it_says(cx: &mut TestAppContext) {
    let (fixture, root, cx) = open_pdf_at(cx, &[("Note.md", "")], "In/Paper.pdf", make_pdf(&["one", "two"]));
    let ws = workspace(cx, &root);
    std::fs::create_dir_all(fixture.root.join("Archive")).expect("a folder");
    std::fs::write(fixture.root.join("Archive/Paper.pdf"), make_pdf(&["a", "b"])).expect("another file");
    crate::ui_tests::apply(cx, &ws, vec![olivin_vault::VaultEvent::Changed(path("Archive/Paper.pdf"))]);
    let address = "https://a.org/p%20q#part";
    for copied in [address.to_owned(), format!("[x]({address})")] {
        assert_eq!(paste(cx, &ws, &fixture, &copied), Some(LinkTarget::Uri(address.into())), "{copied}");
    }
    let Some(LinkTarget::Internal(here)) = paste(cx, &ws, &fixture, "[[Paper.pdf#page=2]]") else {
        panic!("a page of this file")
    };
    assert_eq!(here.page, 1);
    let Some(LinkTarget::Internal(passage)) = paste(cx, &ws, &fixture, "[[Paper.pdf#page=2&selection=0,0,0,2]]") else {
        panic!("a passage of this file")
    };
    assert!(passage.page == 1 && passage.left.is_some() && passage.top.is_some(), "{passage:?}");
    let file = |path: &str, page| Some(LinkTarget::File { path: path.into(), page, at: None });
    assert_eq!(paste(cx, &ws, &fixture, "[[Archive/Paper.pdf#page=2]]"), file("../Archive/Paper.pdf", Some(1)));
    assert_eq!(paste(cx, &ws, &fixture, "[[Note]]"), file("../Note.md", None));
    assert_eq!(paste(cx, &ws, &fixture, "[[Nothing]]"), None);
    assert!(status(cx, &ws).unwrap_or_default().contains("Nothing"));
    assert_eq!(paste(cx, &ws, &fixture, "plain words"), None);
    assert!(status(cx, &ws).unwrap_or_default().contains("no link"));
}

#[gpui::test]
fn review_f19_marks_over_two_pages_are_one_step_of_undo(cx: &mut TestAppContext) {
    let original = make_pdf(&["one", "two"]);
    let (fixture, root, cx) = open_pdf(cx, "", original.clone());
    let ws = workspace(cx, &root);
    let reader = reader(cx, &ws);
    let mark = |page| Change::AddMarkup {
        page,
        kind: olivin_pdf_edit::Markup::Highlight,
        quads: vec![PdfRect { x0: 20., y0: 20., x1: 80., y1: 40. }],
        color: [1., 0., 0.],
        contents: None,
    };
    change(&reader, cx, Change::Together(vec![mark(0), mark(1)]));
    let document = Document::open(bytes(&fixture), None).expect("it opens");
    assert_eq!((document.annotations(0).len(), document.annotations(1).len()), (1, 1));
    assert_eq!(steps(&ws, cx), (1, 0));
    command(cx, "pdf:undo");
    assert_eq!(bytes(&fixture), original);
}
