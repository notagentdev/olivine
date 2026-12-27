//! A board in a window: `cargo run -p olivin-whiteboard --example board -- [seconds]`.
//!
//! Opens a window with a small board, prints every event the view emits, and
//! quits by itself. It does not take focus from the user.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use olivin_canvas::{CanvasDoc, Node, NodeType};
use olivin_core::{Rect, Vec2};
use olivin_whiteboard::{WhiteboardEvent, WhiteboardView};

fn main() {
    let seconds: u64 = std::env::args().nth(1).and_then(|arg| arg.parse().ok()).unwrap_or(5);

    Application::new().with_assets(olivin_ui::Assets).run(move |cx: &mut App| {
        olivin_ui::init(cx);
        olivin_editor::init(cx);
        olivin_whiteboard::init(cx);

        let doc = board();
        let texts = notes();
        eprintln!("board: {} nodes, {} edges, {seconds} s", doc.nodes.len(), doc.edges.len());

        // The example closes itself; the user keeps working in their own window.
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            let _ = cx.update(|app| app.quit());
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(900.), px(600.)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("Olivine board".into()), ..Default::default() }),
            ..Default::default()
        };
        let window = cx.open_window(options, move |_, cx| {
            let view = cx.new(|cx| {
                let mut view = WhiteboardView::new(doc, cx);
                view.set_file_texts(texts, cx);
                view
            });
            let _subscription = cx.subscribe(&view, |_, event: &WhiteboardEvent, _| match event {
                WhiteboardEvent::Changed => eprintln!("board: changed"),
                WhiteboardEvent::Typing => eprintln!("board: typing"),
                WhiteboardEvent::OpenFile(file) => eprintln!("board: open {file}"),
                WhiteboardEvent::OpenPdf { file, page } => eprintln!("board: open {file}#page={page}"),
                WhiteboardEvent::OpenUrl(url) => eprintln!("board: open url {url}"),
                WhiteboardEvent::Menu { target, .. } => eprintln!("board: menu {target:?}"),
                WhiteboardEvent::PickFile { kind, at } => eprintln!("board: pick {kind:?} at {at:?}"),
                _ => eprintln!("board: a card needs the app"),
            });
            _subscription.detach();
            view
        });
        if let Err(error) = window {
            eprintln!("board: cannot open the window: {error}");
            cx.quit();
        }
    });
}

/// A group with four coloured cards in it, two file cards and three edges.
fn board() -> CanvasDoc {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(Node {
        id: "group".to_owned(),
        x: 40,
        y: 40,
        width: 720,
        height: 400,
        color: None,
        kind: NodeType::Group,
        text: None,
        file: None,
        subpath: None,
        url: None,
        label: Some("Reading".to_owned()),
        background: None,
        background_style: None,
        extra: Default::default(),
    });

    let one = card(&mut doc, Vec2::new(80.0, 80.0), "1", "Inbox\nthree notes\nand a question");
    let two = card(&mut doc, Vec2::new(380.0, 80.0), "2", "Someday\nmaybe\nlater");
    let three = card(&mut doc, Vec2::new(80.0, 240.0), "3", "Ideas\nthat grew\ninto a page");
    let four = card(&mut doc, Vec2::new(380.0, 240.0), "4", "Done\nnothing left\nbut the next one");

    let file =
        doc.add_file_node(Rect::from_origin_size(Vec2::new(80.0, 480.0), Vec2::new(260.0, 90.0)), "Notes/Ideas.md");
    let long =
        doc.add_file_node(Rect::from_origin_size(Vec2::new(380.0, 480.0), Vec2::new(260.0, 90.0)), "Notes/Long.md");

    doc.add_edge(&one, &two);
    doc.add_edge(&two, &three);
    doc.add_edge(&four, &file);
    doc.add_edge(&file, &long);
    doc
}

/// What the file cards of the example board show. The second one is far longer
/// than a card can hold, so only its head is drawn.
fn notes() -> HashMap<String, String> {
    let long = "A whiteboard is a graph you can arrange by hand. ".repeat(80);
    HashMap::from([
        ("Notes/Ideas.md".to_owned(), "# Ideas\n\n- a graph to think in\n- a board to think with".to_owned()),
        ("Notes/Long.md".to_owned(), long),
    ])
}

/// A text card of one of the preset colours.
fn card(doc: &mut CanvasDoc, min: Vec2, color: &str, text: &str) -> String {
    let id = doc.add_text_node(Rect::from_origin_size(min, Vec2::new(260.0, 140.0)), text);
    if let Some(node) = doc.nodes.iter_mut().find(|node| node.id == id) {
        node.color = Some(color.to_owned());
    }
    id
}
