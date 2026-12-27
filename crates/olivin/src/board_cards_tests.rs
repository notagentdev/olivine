//! What the app does for the cards of a board: links and edits in their Markdown, the embeds of the editors that
//! draw them, a base, a PDF and a web page as the view of a card, and pictures from the web.

use gpui::{Entity, EntityId, TestAppContext, VisualTestContext, px, size};
use olivin_core::{Edit, Link, LinkKind};
use olivin_editor::Editor;
use olivin_vault::VaultEvent;
use olivin_web_view::WebView;
use olivin_whiteboard::{BoardSettings, MenuTarget, WhiteboardEvent, WhiteboardView};

use super::{Page, page_of};
use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, apply, bounds, click, disk, double_click, opening, repaint, start, status, titles,
    workspace,
};
use crate::workspace::Workspace;
use crate::workspace::file_view::FileView;
use crate::workspace::web_pictures::{Limits, Store};

/// A text card with Markdown that links and embeds, a note card, a base card and a PDF card.
const BOARD: &str = r##"{"nodes":[
  {"id":"text","x":0,"y":0,"width":300,"height":200,"type":"text","text":"# Card\n[[notes/a]] and ![[book.pdf]]"},
  {"id":"note","x":320,"y":0,"width":300,"height":200,"type":"file","file":"notes/a.md"},
  {"id":"part","x":0,"y":220,"width":300,"height":200,"type":"file","file":"notes/a.md","subpath":"#Second"},
  {"id":"base","x":320,"y":220,"width":300,"height":200,"type":"file","file":"tasks.base"},
  {"id":"pdf","x":640,"y":0,"width":300,"height":200,"type":"file","file":"book.pdf"},
  {"id":"page","x":640,"y":220,"width":300,"height":200,"type":"link","url":"https://example.org/page"}
],"edges":[]}"##;

const NOTE: &str = "# First\n- [ ] task [[b]]\n\n# Second\nbody\n";

fn opened(fixture: &Fixture) -> Launch {
    Launch { open: vec!["board.canvas".to_owned()], ..opening(fixture) }
}

fn fixture() -> Fixture {
    Fixture::new(&[
        ("board.canvas", BOARD),
        ("notes/a.md", NOTE),
        ("notes/b.md", "# B\ntext of b"),
        ("tasks.base", "views:\n  - type: table\n    name: All\n"),
        ("book.pdf", "%PDF-1.4\n"),
    ])
}

fn board(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Entity<WhiteboardView> {
    cx.read(|app| workspace.read(app).whiteboard_for_test().cloned()).expect("a board tab")
}

fn emit(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, event: WhiteboardEvent) {
    let view = board(cx, workspace);
    cx.update(|_, app| view.update(app, |_, cx| cx.emit(event)));
    repaint(cx);
}

fn editor_of(cx: &TestAppContext, workspace: &Entity<Workspace>, card: &str) -> Option<Entity<Editor>> {
    let view = board(cx, workspace);
    cx.read(|app| view.read(app).card_editors().into_iter().find(|(id, _)| id == card).map(|(_, editor)| editor))
}

fn link(target: &str) -> Link {
    Link { kind: LinkKind::Wiki, target: target.to_owned(), heading: None, alias: None, embed: false, range: 0..0 }
}

#[gpui::test]
fn a_link_in_a_card_opens_from_the_board_or_from_the_note_of_the_card(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    emit(cx, &workspace, WhiteboardEvent::OpenLink { card: "text".into(), link: link("notes/a") });
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("notes/a.md"));
}

#[gpui::test]
fn an_edit_of_a_note_card_reaches_its_note_whole_or_in_part(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    let whole = NOTE.replace("- [ ]", "- [x]");
    emit(
        cx,
        &workspace,
        WhiteboardEvent::NoteEdited {
            file: "notes/a.md".into(),
            subpath: None,
            before: NOTE.into(),
            text: whole.clone(),
        },
    );
    advance(cx, 2000);
    assert_eq!(disk(&fixture, "notes/a.md"), whole);
    emit(
        cx,
        &workspace,
        WhiteboardEvent::NoteEdited {
            file: "notes/a.md".into(),
            subpath: Some("#Second".into()),
            before: "# Second\nbody\n".into(),
            text: "# Second\nnew body\n".into(),
        },
    );
    advance(cx, 2000);
    assert_eq!(disk(&fixture, "notes/a.md"), "# First\n- [x] task [[b]]\n\n# Second\nnew body\n");
}

#[gpui::test]
fn the_cards_in_view_get_their_embeds_and_a_base_and_a_pdf_their_view(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    let view = board(cx, &workspace);
    cx.update(|_, app| {
        view.update(app, |view, cx| {
            view.set_camera(olivin_core::Camera { center: olivin_core::Vec2::new(470.0, 210.0), zoom: 1.0 }, cx)
        })
    });
    repaint(cx);
    repaint(cx);
    let editor = editor_of(cx, &workspace, "text").expect("the text card has an editor");
    let embeds = cx.read(|app| editor.read(app).embeds());
    assert_eq!(embeds.len(), 1, "the card embeds one PDF");
    let readers = cx.read(|app| workspace.read(app).pdf.live().count());
    assert_eq!(readers, 2, "the PDF card and the PDF embedded in the text card each have a reader");
    assert!(editor_of(cx, &workspace, "note").is_some(), "the note card has an editor");
    let views = cx.read(|app| view.read(app).card_views().clone());
    assert!(views.get("pdf").is_some_and(|view| view.clone().downcast::<FileView>().is_ok()), "a PDF is its reader");
    assert!(views.contains_key("base"), "a base is its view");
    assert!(!views.contains_key("page"), "a page is not shown before it is asked for");
}

#[gpui::test]
fn show_this_page_makes_the_page_the_view_of_its_card_and_always_remembers_it(cx: &mut TestAppContext) {
    let fixture = fixture();
    let settings = fixture.dir.path().join("settings.json");
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(settings.clone(), cx));
    let view = board(cx, &workspace);
    cx.update(|_, app| {
        view.update(app, |view, cx| {
            view.set_camera(olivin_core::Camera { center: olivin_core::Vec2::new(790.0, 320.0), zoom: 1.0 }, cx)
        })
    });
    repaint(cx);
    repaint(cx);
    let url = "https://example.org/page";
    emit(cx, &workspace, WhiteboardEvent::ShowPage { id: "page".into(), url: url.into(), always: false });
    let page = cx.read(|app| view.read(app).card_views().get("page").cloned());
    let page = page.and_then(|page| page.downcast::<WebView>().ok()).expect("the page is the view of the card");
    assert_eq!(cx.read(|app| page.read(app).address().to_owned()), url);
    assert!(crate::settings::load_from(&settings).board_pages.is_empty(), "once is not always");
    emit(cx, &workspace, WhiteboardEvent::ShowPage { id: "page".into(), url: url.into(), always: true });
    assert_eq!(crate::settings::load_from(&settings).board_pages, [url]);
    let again = cx.read(|app| view.read(app).card_views().get("page").cloned());
    assert_eq!(again.and_then(|view| view.downcast::<WebView>().ok()), Some(page.clone()), "the same page stays");

    // The page gives way to a menu over the board.
    let shown = |cx: &VisualTestContext| cx.read(|app| page.read(app).shown());
    assert!(cx.read(|app| view.read(app).shown_cards().iter().any(|id| id == "page")), "the card is in view");
    assert!(shown(cx), "the page shows over its card");
    emit(
        cx,
        &workspace,
        WhiteboardEvent::Menu { target: MenuTarget::Board(Default::default()), position: Default::default() },
    );
    workspace.update(cx, |workspace, cx| workspace.sync_board_pages(cx));
    assert!(!shown(cx), "covered by the menu");
}

#[test]
fn a_page_stays_where_it_navigated_and_an_edited_address_makes_a_new_one() {
    // A card that already shows a page keeps it, even when it followed a link away from the address of the card.
    assert_eq!(page_of(true, true, true), Page::Kept);
    assert_eq!(page_of(true, true, false), Page::Kept);
    // A card without a page gets one where the host has web pages and the user allowed the address.
    assert_eq!(page_of(false, true, true), Page::New);
    assert_eq!(page_of(false, true, false), Page::None);
    assert_eq!(page_of(false, false, true), Page::None);
}

#[gpui::test]
fn an_edited_address_does_not_show_the_page_of_the_address_before(cx: &mut TestAppContext) {
    let fixture = fixture();
    let settings = fixture.dir.path().join("settings.json");
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(settings, cx));
    let view = board(cx, &workspace);
    cx.update(|_, app| {
        view.update(app, |view, cx| {
            view.set_camera(olivin_core::Camera { center: olivin_core::Vec2::new(790.0, 320.0), zoom: 1.0 }, cx)
        })
    });
    repaint(cx);
    repaint(cx);
    let url = "https://example.org/page";
    emit(cx, &workspace, WhiteboardEvent::ShowPage { id: "page".into(), url: url.into(), always: true });
    assert!(cx.read(|app| view.read(app).card_views().contains_key("page")), "the page shows over its card");

    // The address of the card changes: the page of the address before is not the page of the card any more.
    cx.update(|_, app| view.update(app, |view, cx| view.set_card_url("page", "https://example.org/other", cx)));
    repaint(cx);
    assert!(!cx.read(|app| view.read(app).card_views().contains_key("page")), "no page of the address before");
}

#[gpui::test]
fn a_panel_over_the_board_covers_the_page_of_its_card(cx: &mut TestAppContext) {
    let fixture = fixture();
    let settings = fixture.dir.path().join("settings.json");
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(settings, cx));
    let view = board(cx, &workspace);
    cx.update(|_, app| {
        view.update(app, |view, cx| {
            view.set_camera(olivin_core::Camera { center: olivin_core::Vec2::new(790.0, 320.0), zoom: 1.0 }, cx)
        })
    });
    repaint(cx);
    repaint(cx);
    let url = "https://example.org/page";
    emit(cx, &workspace, WhiteboardEvent::ShowPage { id: "page".into(), url: url.into(), always: true });
    let page = cx.read(|app| view.read(app).card_views().get("page").cloned());
    let page = page.and_then(|page| page.downcast::<WebView>().ok()).expect("the page is the view of the card");
    assert!(cx.read(|app| page.read(app).shown()), "the page shows over its card");

    // A control panel of the board covers the card, so the page over it gives way: it is not painted above it.
    cx.update(|_, app| view.update(app, |view, cx| view.select_all_cards(cx)));
    repaint(cx);
    click(cx, "selection-color");
    assert!(cx.read(|app| view.read(app).panels_shown()), "the colour panel stands open");
    workspace.update(cx, |workspace, cx| workspace.sync_board_pages(cx));
    assert!(!cx.read(|app| page.read(app).shown()), "covered by the panel");
}

#[gpui::test]
fn load_this_picture_and_always_from_the_host_of_a_card(cx: &mut TestAppContext) {
    let fixture = fixture();
    let settings = fixture.dir.path().join("settings.json");
    cx.update(|cx| cx.set_global(Store::for_test(Limits::in_folder_for_test(fixture.dir.path().join("cache")))));
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(settings.clone(), cx));
    repaint(cx);
    let address = "https://pictures.example.org/a.png";
    emit(cx, &workspace, WhiteboardEvent::LoadWebPicture { address: address.into(), always: false });
    assert!(crate::settings::load_from(&settings).web_picture_hosts.is_empty());
    assert!(cx.read(|app| app.global::<Store>().allows_for_test(address)), "this picture may load");
    assert!(!cx.read(|app| app.global::<Store>().allows_for_test("https://pictures.example.org/b.png")));
    emit(cx, &workspace, WhiteboardEvent::LoadWebPicture { address: address.into(), always: true });
    assert_eq!(crate::settings::load_from(&settings).web_picture_hosts, ["pictures.example.org"]);
    assert!(cx.read(|app| app.global::<Store>().allows_for_test("https://pictures.example.org/b.png")));
}

/// One note card in the middle of the board: the whole note, or its section `#Second`.
fn one_card(subpath: &str) -> String {
    format!(
        r#"{{"nodes":[{{"id":"note","x":-150,"y":-100,"width":300,"height":200,"type":"file","file":"notes/a.md"{subpath}}}],"edges":[]}}"#
    )
}

fn card_fixture(subpath: &str) -> Fixture {
    Fixture::new(&[("board.canvas", &one_card(subpath)), ("notes/a.md", NOTE), ("notes/b.md", "# B")])
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    repaint(cx);
}

const SECOND: &str = r##","subpath":"#Second""##;

#[gpui::test]
fn the_edit_of_a_card_whose_heading_was_renamed_changes_that_section_only(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    let edit = |before: &str, text: &str| WhiteboardEvent::NoteEdited {
        file: "notes/a.md".into(),
        subpath: Some("#Second".into()),
        before: before.into(),
        text: text.into(),
    };
    emit(cx, &workspace, edit("# Second\nbody\n", "# Seconds\nbody\n"));
    advance(cx, 2000);
    // The card still names `#Second`, which the note does not have any more.
    emit(cx, &workspace, edit("# Seconds\nbody\n", "# Seconds\nnew body\n"));
    advance(cx, 2000);
    assert_eq!(disk(&fixture, "notes/a.md"), "# First\n- [ ] task [[b]]\n\n# Seconds\nnew body\n");
}

#[gpui::test]
fn a_note_that_changed_meanwhile_keeps_its_text_and_the_card_keeps_the_typed_text(cx: &mut TestAppContext) {
    let fixture = card_fixture("");
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    double_click(cx, "document");
    repaint(cx);
    press(cx, "secondary-end");
    type_text(cx, " more");
    let other = "# First\nsomeone else\n";
    std::fs::write(fixture.root.join("notes/a.md"), other).expect("write the note");
    apply(cx, &workspace, vec![VaultEvent::Changed(crate::ui_tests::path("notes/a.md"))]);
    press(cx, "escape");
    advance(cx, 2000);
    assert_eq!(disk(&fixture, "notes/a.md"), other);
    assert_eq!(status(cx, &workspace).as_deref(), Some("Cannot save passage: notes/a.md changed on disk"));
    // The card is open again with what was typed.
    let view = board(cx, &workspace);
    let kept = cx.update(|_, app| view.update(app, |view, cx| view.unsaved_note_edit(cx)));
    assert_eq!(kept.map(|(_, _, _, text)| text), Some(format!("{NOTE} more")));
}

#[gpui::test]
fn typing_in_a_note_card_is_in_the_note_when_the_tab_or_the_window_closes(cx: &mut TestAppContext) {
    for window in [false, true] {
        let fixture = card_fixture("");
        let (root, cx) = start(cx, &fixture, opened(&fixture));
        let workspace = workspace(cx, &root);
        repaint(cx);
        double_click(cx, "document");
        repaint(cx);
        press(cx, "secondary-end");
        type_text(cx, " more");
        if window {
            cx.update(|_, app| crate::keys::save_everything(app));
        } else {
            press(cx, "secondary-w");
            assert!(titles(cx, &workspace).is_empty(), "the tab closed");
        }
        repaint(cx);
        // A passage keeps the line break that ended the part.
        assert_eq!(disk(&fixture, "notes/a.md"), format!("{NOTE} more\n"), "window: {window}");
    }
}

#[gpui::test]
fn a_heading_changed_in_the_card_over_an_autosave_is_in_the_note_once(cx: &mut TestAppContext) {
    let fixture = card_fixture(SECOND);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let _workspace = workspace(cx, &root);
    repaint(cx);
    double_click(cx, "document");
    repaint(cx);
    press(cx, "secondary-up");
    press(cx, "end");
    type_text(cx, "x");
    advance(cx, 1100);
    type_text(cx, "y");
    press(cx, "escape");
    advance(cx, 2000);
    assert_eq!(disk(&fixture, "notes/a.md"), "# First\n- [ ] task [[b]]\n\n# Secondxy\nbody\n");
}

#[gpui::test]
fn a_task_box_in_a_note_card_reaches_the_note(cx: &mut TestAppContext) {
    let fixture = card_fixture("");
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    let view = board(cx, &workspace);
    cx.update(|_, app| view.update(app, |view, cx| view.set_camera(Default::default(), cx)));
    repaint(cx);
    repaint(cx);
    let editor = editor_of(cx, &workspace, "note").expect("the note card has an editor");
    let at = NOTE.find("[ ]").expect("a task box") + 1;
    cx.update(|_, app| editor.update(app, |editor, cx| editor.edit(&Edit { range: at..at + 1, text: "x".into() }, cx)));
    advance(cx, 2000);
    assert_eq!(disk(&fixture, "notes/a.md"), NOTE.replace("- [ ]", "- [x]"));
}

#[gpui::test]
fn the_text_of_a_card_is_never_written_into_another_word(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    let note = "# First\neverybody\n";
    std::fs::write(fixture.root.join("notes/a.md"), note).expect("write the note");
    apply(cx, &workspace, vec![VaultEvent::Changed(crate::ui_tests::path("notes/a.md"))]);
    emit(
        cx,
        &workspace,
        WhiteboardEvent::NoteEdited {
            file: "notes/a.md".into(),
            subpath: Some("#Second".into()),
            before: "body".into(),
            text: "new".into(),
        },
    );
    advance(cx, 2000);
    assert_eq!(disk(&fixture, "notes/a.md"), note);
    assert_eq!(status(cx, &workspace).as_deref(), Some("Cannot save passage: notes/a.md changed on disk"));
}

#[gpui::test]
fn a_note_that_cannot_be_saved_does_not_hold_up_its_board(cx: &mut TestAppContext) {
    let fixture = card_fixture("");
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    let view = board(cx, &workspace);
    double_click(cx, "document");
    repaint(cx);
    press(cx, "secondary-end");
    type_text(cx, " more");
    let other = "# First\nsomeone else\n";
    std::fs::write(fixture.root.join("notes/a.md"), other).expect("write the note");
    apply(cx, &workspace, vec![VaultEvent::Changed(crate::ui_tests::path("notes/a.md"))]);
    let new_card = olivin_core::Vec2::new(900.0, 900.0);
    cx.update(|window, app| view.update(app, |view, cx| view.add_card_at(new_card, window, cx)));
    advance(cx, 2000);
    assert_eq!(disk(&fixture, "notes/a.md"), other);
    assert!(disk(&fixture, "board.canvas").contains("\"text\""), "the new card is in the file of the board");
    press(cx, "secondary-w");
    assert!(!titles(cx, &workspace).is_empty(), "the tab stays, it holds text that is in no file");
    let kept = cx.update(|_, app| view.update(app, |view, cx| view.unsaved_note_edit(cx)));
    assert_eq!(kept.map(|(_, _, _, text)| text), Some(format!("{NOTE} more")));
}

fn block(view: &str) -> String {
    format!("```base\nviews:\n  - type: table\n    name: {view}\n```\n")
}

/// Two cards side by side, `a` and `b`, large enough to show a view.
fn two_cards(a: &str, b: &str) -> String {
    let card = |id: &str, x: i32, content: &str| {
        format!(r#"{{"id":"{id}","x":{x},"y":0,"width":340,"height":400,{content}}}"#)
    };
    format!(r#"{{"nodes":[{},{}],"edges":[]}}"#, card("a", 0, a), card("b", 400, b))
}

fn text_content(text: &str) -> String {
    format!(r#""type":"text","text":"{}""#, text.replace('\n', "\\n"))
}

fn look_at(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, x: f32) {
    let view = board(cx, workspace);
    cx.update(|_, app| {
        view.update(app, |view, cx| {
            view.set_camera(olivin_core::Camera { center: olivin_core::Vec2::new(x, 200.0), zoom: 1.0 }, cx)
        })
    });
    repaint(cx);
    advance(cx, 500);
}

fn open_cards<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (root, cx) = start(cx, fixture, opened(fixture));
    let workspace = workspace(cx, &root);
    cx.simulate_resize(size(px(1500.), px(900.)));
    repaint(cx);
    look_at(cx, &workspace, 370.0);
    (workspace, cx)
}

/// The hosted bases by the name of their first view: its id, the view shown, the rows.
fn hosts(cx: &VisualTestContext, workspace: &Entity<Workspace>) -> Vec<(String, EntityId, usize, usize)> {
    cx.read(|app| {
        let tabs = workspace.read(app).tabs.iter();
        let mut hosts: Vec<_> = tabs
            .flat_map(|tab| tab.note_bases.iter())
            .map(|host| {
                let name = host.base.file.as_ref().ok().and_then(|file| file.views.first()?.name.clone());
                let rows = host
                    .base
                    .result
                    .as_ref()
                    .map_or(0, |result| result.groups.iter().map(|group| group.rows.len()).sum());
                (name.unwrap_or_default(), host.id(), host.base.shown, rows)
            })
            .collect();
        hosts.sort_by(|a, b| a.0.cmp(&b.0));
        hosts
    })
}

fn card_text(cx: &TestAppContext, workspace: &Entity<Workspace>, card: &str) -> String {
    let view = board(cx, workspace);
    cx.read(|app| view.read(app).doc().node(card).and_then(|node| node.text.clone()).unwrap_or_default())
}

fn add_a_view_by_the_toolbar(cx: &mut VisualTestContext) {
    click(cx, "base-toolbar-views");
    repaint(cx);
    click(cx, "base-views-add");
    advance(cx, 2000);
}

#[gpui::test]
fn a_text_card_shows_the_table_of_its_base_block(cx: &mut TestAppContext) {
    let canvas = two_cards(&text_content(&block("A")), &text_content("plain"));
    let fixture = Fixture::new(&[("board.canvas", &canvas), ("Task.md", "Task")]);
    let (workspace, cx) = open_cards(cx, &fixture);
    bounds(cx, "base-embed");
    let hosts = hosts(cx, &workspace);
    assert_eq!(hosts.len(), 1);
    assert!(hosts.iter().all(|host| host.3 > 0), "the table has rows: {hosts:?}");
}

#[gpui::test]
fn each_card_keeps_its_own_base_while_one_leaves_the_view_and_comes_back(cx: &mut TestAppContext) {
    let two = |a: &str, b: &str| format!("{}  - type: table\n    name: {b}\n```\n", block(a).trim_end_matches("```\n"));
    let canvas = two_cards(&text_content(&two("A1", "A2")), &text_content(&two("B1", "B2")));
    let fixture = Fixture::new(&[("board.canvas", &canvas)]);
    let (workspace, cx) = open_cards(cx, &fixture);
    let before = hosts(cx, &workspace);
    let [(_, a, ..), (_, b, ..)] = before.as_slice() else { panic!("two bases: {before:?}") };
    let (a, b) = (*a, *b);
    workspace.update(cx, |workspace, cx| workspace.show_base_view(a, 1, cx));
    look_at(cx, &workspace, -370.0);
    let away = hosts(cx, &workspace);
    let [(_, id, shown, _)] = away.as_slice() else { panic!("one base: {away:?}") };
    assert_eq!((*id, *shown), (a, 1), "the card in view keeps its view");
    look_at(cx, &workspace, 370.0);
    let back = hosts(cx, &workspace);
    let [first, second] = back.as_slice() else { panic!("two bases again: {back:?}") };
    assert_eq!((first.1, first.2), (a, 1));
    assert_eq!((second.0.as_str(), second.2), ("B1", 0));
    assert_ne!(second.1, b, "the host of the card that left was dropped");
}

#[gpui::test]
fn a_click_in_the_toolbar_changes_the_base_of_its_text_card_and_the_board_file(cx: &mut TestAppContext) {
    let canvas = two_cards(&text_content(&block("A")), &text_content(&block("B")));
    let fixture = Fixture::new(&[("board.canvas", &canvas)]);
    let (workspace, cx) = open_cards(cx, &fixture);
    // The toolbar found is the one painted last: that of card `b`.
    add_a_view_by_the_toolbar(cx);
    assert_eq!(card_text(cx, &workspace, "a"), block("A"));
    assert!(card_text(cx, &workspace, "b").contains("name: Table"));
    assert!(disk(&fixture, "board.canvas").contains("name: Table"));
}

#[gpui::test]
fn a_click_in_the_toolbar_of_a_note_card_changes_the_note(cx: &mut TestAppContext) {
    let canvas = two_cards(&text_content("plain"), r#""type":"file","file":"n.md""#);
    let note = block("N");
    let fixture = Fixture::new(&[("board.canvas", &canvas), ("n.md", &note)]);
    let (_, cx) = open_cards(cx, &fixture);
    add_a_view_by_the_toolbar(cx);
    assert!(disk(&fixture, "n.md").contains("name: Table"));
}

#[gpui::test]
fn a_locked_board_is_not_changed_by_a_view_in_a_card(cx: &mut TestAppContext) {
    let canvas = two_cards(&text_content("plain"), &text_content(&block("B")));
    let fixture = Fixture::new(&[("board.canvas", &canvas)]);
    let (workspace, cx) = open_cards(cx, &fixture);
    let view = board(cx, &workspace);
    cx.update(|_, app| {
        view.update(app, |view, cx| {
            let settings = view.settings();
            view.set_settings(BoardSettings { read_only: true, ..settings }, cx)
        })
    });
    add_a_view_by_the_toolbar(cx);
    assert_eq!(card_text(cx, &workspace, "b"), block("B"));
    assert_eq!(disk(&fixture, "board.canvas"), canvas);
    bounds(cx, "base-embed");
}

#[gpui::test]
fn a_tasks_block_in_a_card_follows_its_task_in_another_note(cx: &mut TestAppContext) {
    let canvas = two_cards(&text_content("```tasks\nnot done\n```\n"), &text_content("plain"));
    let fixture = Fixture::new(&[("board.canvas", &canvas), ("Tasks.md", "- [ ] First\n")]);
    let (workspace, cx) = open_cards(cx, &fixture);
    assert!(cx.debug_bounds("task:0").is_some(), "the card shows the task");
    assert!(cx.debug_bounds("task:1").is_none());
    std::fs::write(fixture.root.join("Tasks.md"), "- [ ] First\n- [ ] Second\n").expect("write the tasks");
    apply(cx, &workspace, vec![VaultEvent::Changed(crate::ui_tests::path("Tasks.md"))]);
    repaint(cx);
    assert!(cx.debug_bounds("task:1").is_some(), "the card follows the change");
}

#[gpui::test]
fn this_in_a_base_is_the_note_of_its_card_and_else_the_board(cx: &mut TestAppContext) {
    let block = |view: &str| {
        format!("```base\nviews:\n  - type: table\n    name: {view}\n    filters: 'this.file.ext == \"md\"'\n```\n")
    };
    let canvas = two_cards(&text_content(&block("A").replace('"', "\\\"")), r#""type":"file","file":"n.md""#);
    let fixture = Fixture::new(&[("board.canvas", &canvas), ("n.md", &block("N"))]);
    let (workspace, cx) = open_cards(cx, &fixture);
    let hosts = hosts(cx, &workspace);
    let [(_, _, _, board), (_, _, _, note)] = hosts.as_slice() else { panic!("two bases: {hosts:?}") };
    assert_eq!(*board, 0, "the board is no Markdown file");
    assert!(*note > 0, "the note is one");
}

#[gpui::test]
fn the_web_pictures_of_a_base_in_a_card_load(cx: &mut TestAppContext) {
    let canvas = two_cards(&text_content(&block("A")), &text_content("plain"));
    let fixture = Fixture::new(&[("board.canvas", &canvas), ("Task.md", "Task")]);
    cx.update(|cx| cx.set_global(Store::for_test(Limits::in_folder_for_test(fixture.dir.path().join("cache")))));
    let (workspace, cx) = open_cards(cx, &fixture);
    let settings = fixture.dir.path().join("settings.json");
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(settings, cx));
    let address = "https://pictures.example.org/a.png";
    emit(cx, &workspace, WhiteboardEvent::LoadWebPicture { address: address.into(), always: true });
    let id = hosts(cx, &workspace).first().map(|host| host.1).expect("a base");
    assert!(cx.read(|app| workspace.read(app).web_pictures_shown_in(id)));
}

#[gpui::test]
fn a_kanban_and_a_tasknotes_block_in_a_card_are_live(cx: &mut TestAppContext) {
    let canvas =
        two_cards(&text_content("```kanban\nnot done\n```\n"), &text_content("```tasknotes\nview: kanban\n```\n"));
    let fixture = Fixture::new(&[("board.canvas", &canvas), ("Tasks.md", "Title\n- [ ] First\n")]);
    let (workspace, cx) = open_cards(cx, &fixture);
    bounds(cx, "tasknotes-view");
    click(cx, "query-card-Tasks.md-1");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Tasks.md"), "a click on a task opens its note");
}

#[gpui::test]
fn mixed_case_card_fences_dispatch_tasks_and_save_the_right_base(cx: &mut TestAppContext) {
    let tasks = "```TaSkS\nnot done\n```\n";
    let base = block("Letters").replace("```base", "```BaSe");
    let canvas = two_cards(&text_content(tasks), &text_content(&base));
    let fixture = Fixture::new(&[("board.canvas", &canvas), ("Tasks.md", "- [ ] First\n")]);
    let (workspace, cx) = open_cards(cx, &fixture);
    assert_eq!(hosts(cx, &workspace).len(), 1, "only the Base fence hosts a base");
    bounds(cx, "task:0");
    add_a_view_by_the_toolbar(cx);
    assert_eq!(card_text(cx, &workspace, "a"), tasks);
    let edited = card_text(cx, &workspace, "b");
    assert!(edited.starts_with("```BaSe\n"));
    assert!(edited.contains("name: Table"));
    assert!(disk(&fixture, "board.canvas").contains("name: Table"));
}

#[gpui::test]
fn a_pdf_card_shows_only_highlights_for_its_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        (
            "board.canvas",
            r#"{"nodes":[{"id":"pdf","x":0,"y":0,"width":400,"height":480,"type":"file","file":"book.pdf"}],"edges":[]}"#,
        ),
        ("book.pdf", "%PDF-1.4\n"),
        ("other.pdf", "%PDF-1.4\n"),
        (
            "quote.md",
            "[[book.pdf#page=1&annotation=1&color=yellow]] [[book.pdf#page=2]] [[other.pdf#page=1&annotation=2]]",
        ),
    ]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    let view = board(cx, &workspace);
    repaint(cx);
    repaint(cx);
    view.read_with(cx, |view, app| {
        let card = view.card_views()["pdf"].clone().downcast::<FileView>().ok().expect("a PDF reader");
        let file = card.read(app);
        assert!(file.options.embedded);
        assert_eq!(file.highlights.len(), 1);
        assert_eq!(file.highlights[0].source, "quote.md");
        assert!(file.highlights[0].fragment.annotation.is_some());
    });
}

#[gpui::test]
fn duplicate_board_mirrors_typing_undo_and_save_in_both_groups(cx: &mut TestAppContext) {
    let source = r#"{"nodes":[{"id":"a","x":0,"y":0,"width":260,"height":120,"type":"text","text":"old"}],"edges":[]}"#;
    let fixture = Fixture::new(&[("board.canvas", source)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);
    let first = board(cx, &ws);
    crate::ui_tests::right_click(cx, "tab-0-label");
    let labels = ws.read_with(cx, |ws, _| ws.tab_menu_labels_for_test());
    let index = labels.iter().position(|label| *label == "Duplicate to the right").unwrap();
    click(cx, &format!("tab-menu-item-{index}"));
    repaint(cx);
    let second = board(cx, &ws);
    assert_ne!(first, second);
    let check = |cx: &TestAppContext, expected: &str| {
        for view in [&first, &second] {
            view.read_with(cx, |view, cx| {
                assert_eq!(view.written(cx).node("a").and_then(|node| node.text.as_deref()), Some(expected));
            });
        }
    };
    double_click(cx, "group-1-document");
    repaint(cx);
    type_text(cx, " new");
    check(cx, "old new");
    press(cx, "escape");
    click(cx, "group-0-tab-0-label");
    repaint(cx);
    press(cx, "secondary-z");
    check(cx, "old");
    double_click(cx, "group-0-document");
    repaint(cx);
    type_text(cx, " again");
    check(cx, "old again");
    press(cx, "escape");
    advance(cx, 1500);
    let doc = olivin_canvas::CanvasDoc::from_json(&disk(&fixture, "board.canvas")).unwrap();
    assert_eq!(doc.node("a").unwrap().text.as_deref(), Some("old again"));
}
