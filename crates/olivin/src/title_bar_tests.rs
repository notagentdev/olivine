use std::cell::Cell;
use std::fs;

use gpui::{Entity, Styled, TestAppContext, VisualTestContext, point, px, size};
use olivin_vault::VaultRegistry;

use crate::root::{Launch, Root};
use crate::settings::WindowFrame;
use crate::title_bar::{Layout, Platform, Request, TitleBar, content_opacity, layout};
use crate::ui_tests::{
    Fixture, bounds, click, double_click, drag, opening, panel_widths, repaint, right_click, titles, workspace,
};

const BUTTONS: [&str; 3] = ["window-minimize", "window-maximize", "window-close"];

#[gpui::test]
fn the_header_has_the_page_color(cx: &mut TestAppContext) {
    cx.update(|cx| {
        olivin_ui::set_theme_mode(olivin_ui::ThemeMode::Dark, cx);
        let theme = olivin_ui::theme(cx);
        let mut header = TitleBar::new(Platform::Windows, WindowFrame::Custom).strip(theme);
        assert_eq!(header.style().background, Some(theme.background.into()));
    });
}

#[test]
fn inactive_title_bar_content_has_half_opacity() {
    assert_eq!(content_opacity(true), 1.);
    assert_eq!(content_opacity(false), 0.5);
}

#[test]
fn title_bar_policy() {
    use Platform::{Linux, Mac, Windows};
    use WindowFrame::{Custom, Native};
    for (platform, client, fullscreen, left_inset, captions) in [
        (Mac, false, false, 80., false),
        (Mac, false, true, 0., false),
        (Windows, false, false, 0., true),
        (Windows, false, true, 0., true),
        (Linux, false, false, 0., false),
        (Linux, false, true, 0., false),
        (Linux, true, false, 0., true),
        (Linux, true, true, 0., true),
    ] {
        assert_eq!(layout(platform, Custom, client, fullscreen), Layout { left_inset, captions });
    }
    // The native frame is the system's: no inset and no buttons, but Linux draws none itself.
    for (platform, client, fullscreen, captions) in [
        (Mac, false, false, false),
        (Mac, false, true, false),
        (Windows, false, false, false),
        (Windows, true, false, false),
        (Linux, false, false, false),
        (Linux, true, false, true),
        (Linux, true, true, true),
    ] {
        assert_eq!(layout(platform, Native, client, fullscreen), Layout { left_inset: 0., captions });
    }
}

pub(crate) fn start<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    launch: Launch,
    title_bar: TitleBar,
) -> (Entity<Root>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        olivin_ui::init(cx);
        olivin_editor::init(cx);
        olivin_whiteboard::init(cx);
        crate::init(cx);
    });
    let registry = VaultRegistry::load_from(fixture.dir.path().join("vaults.json"));
    let (root, cx) = cx.add_window_view(|window, cx| Root::with_title_bar(launch, registry, title_bar, window, cx));
    cx.run_until_parked();
    cx.simulate_resize(size(px(1200.), px(800.)));
    repaint(cx);
    (root, cx)
}

fn open(fixture: &Fixture) -> Launch {
    Launch { open: vec!["a.md".to_string(), "b.md".to_string()], ..opening(fixture) }
}

#[gpui::test]
fn the_title_bar_redraws_when_window_activation_changes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    for launch in [Launch::default(), open(&fixture)] {
        let picker = launch.vault.is_none();
        let title_bar = TitleBar::new(Platform::Windows, WindowFrame::Custom);
        let drawn = title_bar.drawn_opacity.clone();
        let (root, cx) = start(cx, &fixture, launch, title_bar);
        check_activation(cx, &drawn);
        if picker {
            root.update(cx, Root::loading_for_test);
            check_activation(cx, &drawn);
        }
    }
}

fn check_activation(cx: &mut VisualTestContext, drawn: &Cell<Option<f32>>) {
    cx.update(|window, _| window.activate_window());
    repaint(cx);
    assert_eq!(drawn.take(), Some(1.));
    cx.deactivate_window();
    repaint(cx);
    assert_eq!(drawn.take(), Some(0.5));
    cx.update(|window, _| window.activate_window());
    repaint(cx);
    assert_eq!(drawn.take(), Some(1.));
}

#[gpui::test]
fn windows_captions_follow_the_links_toggle(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (_, cx) = start(cx, &fixture, open(&fixture), TitleBar::new(Platform::Windows, WindowFrame::Custom));
    let links = bounds(cx, "links-toggle");
    assert!(links.top() >= px(0.) && links.bottom() <= px(40.));
    assert!(links.left() >= px(0.) && links.right() < px(1200.));
    assert_eq!(links.size, size(px(26.), px(26.)));
    let mut x = links.right() + px(12.);
    for selector in BUTTONS {
        let caption = bounds(cx, selector);
        assert_eq!(caption.left(), x);
        assert_eq!(caption.top(), px(0.));
        assert_eq!(caption.size, size(px(46.), px(40.)));
        x = caption.right();
    }
    assert_eq!(x, px(1200.));

    right_click(cx, "tab-1-label");
    click(cx, "tab-menu-item-0");
    repaint(cx);
    assert!(bounds(cx, "group-1-strip").right() <= links.left());
    assert_eq!(bounds(cx, "links-toggle"), links);
    click(cx, "links-toggle");
    repaint(cx);
    assert!(bounds(cx, "group-1-strip").right() <= links.left());
    assert_eq!(bounds(cx, "links-toggle"), links);
}

#[gpui::test]
fn mac_traffic_lights_shift_the_content_except_in_fullscreen(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let title_bar = TitleBar::new(Platform::Mac, WindowFrame::Custom);
    let requests = title_bar.requests.clone();
    let (_, cx) = start(cx, &fixture, open(&fixture), title_bar);
    for selector in BUTTONS {
        assert!(cx.debug_bounds(selector).is_none());
    }
    let files = bounds(cx, "files-toggle");
    assert!(files.left() >= px(80.));
    assert!(bounds(cx, "tab-0").left() >= bounds(cx, "header-left").right());

    cx.update(|window, _| {
        window.toggle_fullscreen();
        window.refresh();
    });
    repaint(cx);
    assert_eq!(bounds(cx, "files-toggle").left(), files.left() - px(80.));

    cx.update(|window, _| {
        window.toggle_fullscreen();
        window.refresh();
    });
    repaint(cx);
    assert_eq!(bounds(cx, "files-toggle"), files);

    double_click(cx, "header-drag");
    assert_eq!(&*requests.borrow(), &[Request::TitleBarDoubleClick]);
}

#[gpui::test]
fn one_tab_strip_spans_the_centre_up_to_the_dock_icons_or_toggle(cx: &mut TestAppContext) {
    for platform in [Platform::Mac, Platform::Windows, Platform::Linux] {
        let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
        let (_, cx) = start(cx, &fixture, open(&fixture), TitleBar::new(platform, WindowFrame::Custom));
        let strip = bounds(cx, "group-0-strip");
        assert_eq!(strip.left(), bounds(cx, "splitter-left").right());
        let panel = bounds(cx, "splitter-right").left();
        let dock_icons = bounds(cx, "right-tab-links").left();
        assert_eq!(strip.right(), panel.min(dock_icons));

        click(cx, "links-toggle");
        repaint(cx);
        assert_eq!(bounds(cx, "group-0-strip").right(), bounds(cx, "alerts-toggle").left());
    }
}

#[gpui::test]
fn two_tab_strips_align_with_their_documents(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (_, cx) = start(cx, &fixture, open(&fixture), TitleBar::new(Platform::Mac, WindowFrame::Custom));
    right_click(cx, "tab-1-label");
    click(cx, "tab-menu-item-0");
    repaint(cx);

    assert_eq!(bounds(cx, "group-0-strip").left(), bounds(cx, "splitter-left").right());
    assert_eq!(bounds(cx, "group-1-strip").right(), bounds(cx, "splitter-right").left());
    for index in 0..2 {
        let strip = bounds(cx, &format!("group-{index}-strip"));
        let document = bounds(cx, &format!("group-{index}-document"));
        assert_eq!((strip.left(), strip.right()), (document.left(), document.right()));
    }
}

#[gpui::test]
fn the_tab_strip_moves_with_the_left_splitter(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (_, cx) = start(cx, &fixture, open(&fixture), TitleBar::new(Platform::Windows, WindowFrame::Custom));
    let left = bounds(cx, "group-0-strip").left();
    let splitter = bounds(cx, "splitter-left").center();
    drag(cx, splitter, point(splitter.x + px(100.), splitter.y));
    assert_eq!(bounds(cx, "group-0-strip").left(), left + px(100.));
}

#[gpui::test]
fn mac_traffic_lights_and_left_buttons_fit_at_minimum_sidebar_width(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, r#"{"ribbon": false}"#).expect("the settings file");
    let (root, cx) = start(cx, &fixture, open(&fixture), TitleBar::new(Platform::Mac, WindowFrame::Custom));
    let ws = workspace(cx, &root);
    ws.update(cx, |ws, cx| ws.set_settings_file(file, cx));
    repaint(cx);

    let splitter = bounds(cx, "splitter-left").center();
    drag(cx, splitter, point(px(20.), splitter.y));
    assert_eq!(panel_widths(cx, &ws).0, 40);
    assert_eq!(bounds(cx, "splitter-left").left(), px(40.), "no room is taken by the ribbon");
    let files = bounds(cx, "files-toggle");
    assert!(files.left() >= px(80.), "files: {files:?}");
    let bookmarks = bounds(cx, "bookmarks-toggle");
    let header = bounds(cx, "header-left");
    assert!(bookmarks.right() <= header.right(), "bookmarks: {bookmarks:?}, header: {header:?}");
}

#[gpui::test]
fn linux_captions_and_header_respond_without_stealing_tab_or_panel_input(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let mut title_bar = TitleBar::new(Platform::Linux, WindowFrame::Custom);
    title_bar.client_decorations = true;
    let requests = title_bar.requests.clone();
    let (root, cx) = start(cx, &fixture, open(&fixture), title_bar);
    let ws = workspace(cx, &root);

    click(cx, "window-maximize");
    click(cx, "window-minimize");
    assert_eq!(&*requests.borrow(), &[Request::Zoom, Request::Minimize]);
    requests.borrow_mut().clear();

    let free = bounds(cx, "header-drag").center();
    let tab = bounds(cx, "tab-0-label").center();
    drag(cx, free, tab);
    assert_eq!(&*requests.borrow(), &[Request::Move]);
    requests.borrow_mut().clear();

    double_click(cx, "tab-filler");
    assert_eq!(&*requests.borrow(), &[Request::Zoom]);
    requests.borrow_mut().clear();

    let filler = bounds(cx, "tab-filler").center();
    drag(cx, tab, filler);
    assert_eq!(titles(cx, &ws), ["b", "a"]);
    assert!(requests.borrow().is_empty());

    click(cx, "search-toggle");
    assert!(ws.read_with(cx, |ws, _| ws.search_for_test().is_some()));
    click(cx, "files-toggle");
    assert!(ws.read_with(cx, |ws, _| ws.search_for_test().is_none()));
}

#[gpui::test]
fn windows_captions_also_show_in_picker_and_loading(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, Launch::default(), TitleBar::new(Platform::Windows, WindowFrame::Custom));
    for selector in BUTTONS {
        assert_eq!(bounds(cx, selector).size, size(px(46.), px(40.)));
    }
    root.update(cx, Root::loading_for_test);
    repaint(cx);
    for selector in BUTTONS {
        assert_eq!(bounds(cx, selector).size, size(px(46.), px(40.)));
    }
}

#[gpui::test]
fn the_linux_close_button_closes_the_window(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let mut title_bar = TitleBar::new(Platform::Linux, WindowFrame::Custom);
    title_bar.client_decorations = true;
    let (_, window) = start(cx, &fixture, Launch::default(), title_bar);
    click(window, "window-close");
    assert!(cx.read(|app| app.windows().is_empty()));
}

#[gpui::test]
fn desktop_menu_opens_the_palette_and_windows_offers_window_actions(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let bar = TitleBar::new(Platform::Windows, WindowFrame::Custom);
    let requests = bar.requests.clone();
    let (root, cx) = start(cx, &fixture, open(&fixture), bar);
    let ws = workspace(cx, &root);
    right_click(cx, "header-drag");
    repaint(cx);
    click(cx, "app-menu-item-0");
    assert_eq!(&*requests.borrow(), &[Request::Minimize]);
    right_click(cx, "header-drag");
    repaint(cx);
    click(cx, "app-menu-item-1");
    assert_eq!(&*requests.borrow(), &[Request::Minimize, Request::Zoom]);
    click(cx, "app-menu-button");
    click(cx, "app-menu-item-1");
    click(cx, "app-menu-back");
    click(cx, "app-menu-item-2");
    click(cx, "app-menu-item-0");
    repaint(cx);
    assert!(ws.read_with(cx, |ws, _| ws.palette_for_test().is_some()));
}

#[gpui::test]
fn desktop_menu_and_eight_linux_resize_handles_use_window_requests(cx: &mut TestAppContext) {
    use gpui::ResizeEdge::*;
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let mut bar = TitleBar::new(Platform::Linux, WindowFrame::Custom);
    bar.client_decorations = true;
    let requests = bar.requests.clone();
    let (_, cx) = start(cx, &fixture, open(&fixture), bar);
    right_click(cx, "header-drag");
    assert!(matches!(requests.borrow().last(), Some(Request::Menu(_))));
    for edge in [Top, TopRight, Right, BottomRight, Bottom, BottomLeft, Left, TopLeft] {
        click(cx, &format!("resize-{edge:?}"));
        assert_eq!(requests.borrow().last(), Some(&Request::Resize(edge)));
    }
    click(cx, "app-menu-button");
    assert!(cx.debug_bounds("app-menu-popup").is_some());
    click(cx, "links-toggle");
    assert_eq!(requests.borrow().len(), 9);
}
