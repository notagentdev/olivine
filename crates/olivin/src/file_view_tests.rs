//! Headless tests of the tab of a picture and of any other file: a real window on a vault in a temporary folder.

use std::fs;
use std::io::Cursor;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use olivin_vault::VaultEvent;
use serde_json::Value;

use crate::root::Launch;
use crate::sidebar::SidebarEvent;
use crate::ui_tests::{
    Fixture, active_path, advance, apply, bounds, click, editor_modes, opening, path, repaint, row_of, start, status,
    titles, workspace,
};
use crate::workspace::Workspace;
use crate::workspace::file_view::{self, FileView, size_text};

const LAST: &str = ".olivin/workspace.json";

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbaImage::new(width, height)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("encode a picture");
    bytes
}

fn put(fixture: &Fixture, name: &str, bytes: &[u8]) {
    fs::write(fixture.root.join(name), bytes).expect("write a test file");
}

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| (*name).into()).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1260.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn show(cx: &mut VisualTestContext, ws: &Entity<Workspace>, file: &str) {
    let file = path(file);
    cx.update(|window, app| ws.update(app, |ws, cx| ws.open_path(&file, window, cx)));
    repaint(cx);
}

fn run(cx: &mut VisualTestContext, title: &str) {
    cx.simulate_keystrokes("secondary-p");
    repaint(cx);
    cx.simulate_input(title);
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
}

fn view(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Entity<FileView> {
    ws.read_with(cx, |ws, _| ws.file_view_for_test().cloned()).expect("a tab of a file")
}

fn picture(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Option<(f32, f32)> {
    view(cx, ws).read_with(cx, |view, _| view.natural())
}

/// A click on the top left of the picture: its middle can be out of the tab.
fn click_picture(cx: &mut VisualTestContext) {
    let origin = bounds(cx, "file-picture").origin;
    cx.simulate_click(origin + point(px(4.), px(4.)), Modifiers::default());
    cx.run_until_parked();
    repaint(cx);
}

#[gpui::test]
fn a_click_on_a_picture_in_the_tree_opens_its_tab_once(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    put(&fixture, "pic.png", &png(4, 2));
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    click(cx, &row_of(cx, &ws, "pic.png"));
    repaint(cx);
    assert_eq!(titles(cx, &ws), ["a", "pic.png"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("pic.png"));
    assert_eq!(status(cx, &ws), None);
    assert_eq!(picture(cx, &ws), Some((4., 2.)));
    click(cx, &row_of(cx, &ws, "a.md"));
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    click(cx, &row_of(cx, &ws, "pic.png"));
    assert_eq!(titles(cx, &ws), ["a", "pic.png"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("pic.png"));
    assert_eq!(status(cx, &ws), None);
}

#[gpui::test]
fn a_picture_is_fitted_to_its_tab_and_a_click_changes_the_size(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "small.png", &png(100, 50));
    put(&fixture, "large.png", &png(3000, 1500));
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    for (file, natural) in [("small.png", (100., 50.)), ("large.png", (3000., 1500.))] {
        show(cx, &ws, file);
        repaint(cx);
        let (tab, own) = view(cx, &ws).read_with(cx, |view, _| view.state());
        assert!(tab.0 > 400. && tab.1 > 400., "the tab was measured: {tab:?}");
        assert!(!own);
        let (width, height) = file_view::picture_size(natural, tab, false);
        let shown = bounds(cx, "file-picture");
        assert_eq!((f32::from(shown.size.width), f32::from(shown.size.height)), (width, height));
        if file == "small.png" {
            assert_eq!((width, height), natural);
        } else {
            assert_eq!(width / height, 2.);
            assert!(width <= tab.0 - 32. && height <= tab.1 - 32.);
        }
        click_picture(cx);
        assert!(view(cx, &ws).read_with(cx, |view, _| view.state().1));
        let shown = bounds(cx, "file-picture");
        assert_eq!((f32::from(shown.size.width), f32::from(shown.size.height)), natural);
        click_picture(cx);
        assert!(!view(cx, &ws).read_with(cx, |view, _| view.state().1));
        let shown = bounds(cx, "file-picture");
        assert_eq!((f32::from(shown.size.width), f32::from(shown.size.height)), (width, height));
    }
}

#[gpui::test]
fn avif_opens_in_a_picture_tab_and_zooms_at_its_natural_size(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "red.AVIF", include_bytes!("../tests/fixtures/red.avif"));
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    show(cx, &ws, "red.AVIF");
    assert_eq!(picture(cx, &ws), Some((8., 4.)));
    click_picture(cx);
    let shown = bounds(cx, "file-picture");
    assert_eq!((shown.size.width, shown.size.height), (px(8.), px(4.)));
}

#[gpui::test]
fn every_ending_of_a_picture_is_one_and_the_others_are_files(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let endings = [
        "avif", "AVIF", "png", "PNG", "jpg", "JPG", "jpeg", "JPEG", "gif", "GIF", "webp", "WEBP", "bmp", "BMP", "svg",
        "SVG",
    ];
    let names: Vec<String> = endings.iter().map(|ending| format!("p.{ending}")).collect();
    for name in &names {
        put(&fixture, name, &png(3, 3));
    }
    for name in ["x.pdf", "x.mp3"] {
        put(&fixture, name, &png(3, 3));
    }
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    for name in &names {
        show(cx, &ws, name);
        assert_eq!(picture(cx, &ws), Some((3., 3.)), "{name}");
    }
    for name in ["x.pdf", "x.mp3"] {
        show(cx, &ws, name);
        assert_eq!(picture(cx, &ws), None, "{name}");
        assert_eq!(view(cx, &ws).read_with(cx, |view, _| view.fault()), None, "{name}");
    }
    put(&fixture, "vector.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"></svg>"#);
    apply(cx, &ws, vec![VaultEvent::Changed(path("vector.svg"))]);
    show(cx, &ws, "vector.svg");
    assert_eq!(picture(cx, &ws), Some((40., 20.)));
}

#[gpui::test]
fn text_with_the_ending_of_a_picture_is_shown_as_another_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("fake.png", "this is text"), ("fake.svg", "this is text")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    for name in ["fake.png", "fake.svg"] {
        show(cx, &ws, name);
        assert_eq!(picture(cx, &ws), None);
        assert_eq!(view(cx, &ws).read_with(cx, |view, _| view.fault()), Some("Cannot show this picture"));
        bounds(cx, "file-fault");
        bounds(cx, "file-open");
    }
}

#[gpui::test]
fn a_broken_epub_shows_the_fault_and_external_open_button(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("broken.epub", "not an archive")]);
    let (ws, cx) = open(cx, &fixture, &["broken.epub"]);
    assert_eq!(view(cx, &ws).read_with(cx, |view, _| view.name().to_owned()), "broken.epub");
    bounds(cx, "file-fault");
    bounds(cx, "file-open");
}

#[gpui::test]
fn the_page_of_another_file_has_its_name_its_size_and_the_button(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    fs::create_dir_all(fixture.root.join("docs")).expect("a folder");
    put(&fixture, "docs/paper.bin", &vec![0; 1_258_291]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    show(cx, &ws, "docs/paper.bin");
    repaint(cx);
    assert_eq!(titles(cx, &ws), ["a", "paper.bin"]);
    let page = view(cx, &ws);
    assert_eq!(page.read_with(cx, |view, _| view.name().to_owned()), "paper.bin");
    assert_eq!(page.read_with(cx, |view, _| view.size_line()), "1.2 MB");
    bounds(cx, "file-name");
    bounds(cx, "file-size");
    assert_eq!(page.read_with(cx, |view, _| view.fault()), None);
    click(cx, "file-open");
    let expected = fixture.root.join("docs").join("paper.bin");
    assert_eq!(page.read_with(cx, |view, _| view.opened().to_vec()), vec![expected.clone()]);
    assert_eq!(page.read_with(cx, |view, _| view.system_path()), expected);
}

#[gpui::test]
fn the_tab_follows_a_rename_a_delete_and_a_change_on_disk(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "pic.png", &png(4, 2));
    put(&fixture, "doc.pdf", &[1, 2, 3]);
    let (ws, cx) = open(cx, &fixture, &["a.md", "pic.png", "doc.pdf"]);
    let sidebar = ws.read_with(cx, |ws, _| ws.sidebar_for_test().clone());
    sidebar.update(cx, |_, cx| cx.emit(SidebarEvent::Rename { from: path("pic.png"), name: "renamed".into() }));
    repaint(cx);
    assert_eq!(titles(cx, &ws), ["a", "renamed.png", "doc.pdf"]);
    show(cx, &ws, "renamed.png");
    assert_eq!(picture(cx, &ws), Some((4., 2.)));

    put(&fixture, "renamed.png", &png(40, 20));
    apply(cx, &ws, vec![VaultEvent::Changed(path("renamed.png"))]);
    assert_eq!(picture(cx, &ws), Some((40., 20.)));
    show(cx, &ws, "doc.pdf");
    put(&fixture, "doc.pdf", &[1, 2, 3, 4, 5]);
    apply(cx, &ws, vec![VaultEvent::Changed(path("doc.pdf"))]);
    assert_eq!(view(cx, &ws).read_with(cx, |view, _| view.size_line()), "5 B");

    sidebar.update(cx, |_, cx| cx.emit(SidebarEvent::Delete(path("renamed.png"))));
    repaint(cx);
    assert_eq!(titles(cx, &ws), ["a", "doc.pdf"]);
}

#[gpui::test]
fn a_layout_with_such_a_tab_is_written_and_restored(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "pic.png", &png(4, 2));
    put(&fixture, "doc.pdf", &[1, 2, 3]);
    {
        let (_ws, cx) = open(cx, &fixture, &["a.md", "pic.png", "doc.pdf"]);
        advance(cx, 1200);
    }
    let layout: Value = serde_json::from_str(&fs::read_to_string(fixture.root.join(LAST)).expect("a layout"))
        .expect("a layout that is JSON");
    assert_eq!(layout["groups"][0]["tabs"], serde_json::json!(["a.md", "pic.png", "doc.pdf"]));
    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(titles(cx, &ws), ["a", "pic.png", "doc.pdf"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("doc.pdf"));
    assert_eq!(view(cx, &ws).read_with(cx, |view, _| view.size_line()), "3 B");
    fs::remove_file(fixture.root.join("doc.pdf")).expect("remove a file");
    apply(cx, &ws, vec![VaultEvent::Removed(path("doc.pdf"))]);
    assert_eq!(view(cx, &ws).read_with(cx, |view, _| view.fault()), Some("Cannot read this file"));
}

#[gpui::test]
fn a_layout_leaves_out_a_file_that_is_gone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "pic.png", &png(4, 2));
    {
        let (_ws, cx) = open(cx, &fixture, &["a.md", "pic.png"]);
        advance(cx, 1200);
    }
    fs::remove_file(fixture.root.join("pic.png")).expect("remove a file");
    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(titles(cx, &ws), ["a"]);
}

#[gpui::test]
fn the_commands_of_a_note_do_nothing_for_such_a_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "pic.png", &png(4, 2));
    let (ws, cx) = open(cx, &fixture, &["a.md", "pic.png"]);
    let modes = editor_modes(cx, &ws);
    for title in ["Toggle Live Preview and Source mode", "Find in note"] {
        run(cx, title);
    }
    assert_eq!(editor_modes(cx, &ws), modes);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("pic.png"));
    assert_eq!(picture(cx, &ws), Some((4., 2.)));
    assert!(!view(cx, &ws).read_with(cx, |view, _| view.is_loading()));
}

/// A picture of 64 by 64 in which no two pixels are alike, as the bytes of a PNG.
fn noise() -> Vec<u8> {
    let mut bytes = Vec::new();
    let pixels = image::RgbaImage::from_fn(64, 64, |x, y| {
        image::Rgba([(x * 4) as u8, (y * 4) as u8, (x * y) as u8 ^ (x + y) as u8, 255])
    });
    pixels.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).expect("encode a picture");
    bytes
}

#[gpui::test]
fn a_picture_that_cannot_be_decoded_is_another_file_until_it_is_whole(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let whole = noise();
    put(&fixture, "cut.png", &whole[..whole.len() / 2]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    show(cx, &ws, "cut.png");
    assert_eq!(picture(cx, &ws), None);
    assert_eq!(view(cx, &ws).read_with(cx, |view, _| view.fault()), Some("Cannot show this picture"));
    assert_eq!(view(cx, &ws).read_with(cx, |view, _| view.size_line()), size_text(whole.len() as u64 / 2));
    put(&fixture, "cut.png", &whole);
    apply(cx, &ws, vec![VaultEvent::Changed(path("cut.png"))]);
    assert_eq!(picture(cx, &ws), Some((64., 64.)));
}

#[gpui::test]
fn an_svg_is_a_picture_of_its_own_size(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "v.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="10"></svg>"#);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    show(cx, &ws, "v.svg");
    assert_eq!(picture(cx, &ws), Some((30., 10.)));
}

#[gpui::test]
fn picture_wheel_zoom_anchors_the_pointer_and_click_returns_to_fit(cx: &mut TestAppContext) {
    use gpui::{ScrollDelta, ScrollWheelEvent, TouchPhase};
    let fixture = Fixture::new(&[("a.md", "one")]);
    put(&fixture, "photo.png", &png(2000, 1500));
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    show(cx, &ws, "photo.png");
    repaint(cx);
    let fitted = bounds(cx, "file-picture");
    let position = bounds(cx, "file-scroll").center() + point(px(40.), px(20.));
    let wheel = |cx: &mut VisualTestContext, delta| {
        cx.simulate_event(ScrollWheelEvent {
            position,
            delta,
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        });
        repaint(cx);
    };
    wheel(cx, ScrollDelta::Lines(point(0., 20.)));
    let enlarged = bounds(cx, "file-picture");
    assert!(enlarged.size.width > fitted.size.width);
    let factor = f32::from(enlarged.size.width) / f32::from(fitted.size.width);
    let anchored = enlarged.origin + (position - fitted.origin) * factor;
    assert!((anchored.x - position.x).abs() < px(2.));
    assert!((anchored.y - position.y).abs() < px(2.));
    wheel(cx, ScrollDelta::Pixels(point(px(0.), px(-40.))));
    let scrolled = bounds(cx, "file-picture");
    assert_eq!(scrolled.size, enlarged.size);
    assert!(scrolled.origin.y < enlarged.origin.y);
    wheel(cx, ScrollDelta::Lines(point(0., -5.)));
    assert!(bounds(cx, "file-picture").size.width < enlarged.size.width);
    cx.simulate_click(position, Modifiers::none());
    repaint(cx);
    assert_eq!(bounds(cx, "file-picture"), fitted);
}
