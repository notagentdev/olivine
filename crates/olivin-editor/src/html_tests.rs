//! Source offsets, shapes and host answers for the HTML drawn by the editor.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{AnyView, Entity, Modifiers, Pixels, TestAppContext, TextAlign, VisualTestContext, point, px, rgb, size};
use olivin_markdown::syntax::LineKind;

use crate::blocks::Patch;
use crate::inline::{Face, Tone};
use crate::layout::PADDING;
use crate::{Editor, EditorEvent, Embed, Mode};

const WIDTH: f32 = 800.;
const HEIGHT: f32 = 1300.;

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(crate::init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    let focus = view.read_with(cx, |view, _| view.focus_handle.clone());
    cx.update(|window, _| window.focus(&focus));
    press(&view, cx, "secondary-down");
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    paint(view, cx);
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

fn mode(view: &Entity<Editor>, cx: &mut VisualTestContext, mode: Mode) {
    view.update(cx, |view, cx| view.set_mode(mode, cx));
    paint(view, cx);
}

fn drawn(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize) -> Option<String> {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_text(index).map(str::to_owned))
}

fn height(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize) -> Pixels {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_heights()[index])
}

fn face(view: &Entity<Editor>, cx: &mut VisualTestContext, line: usize, at: usize) -> Face {
    view.read_with(cx, |view, _| {
        view.layout
            .borrow()
            .faces(line)
            .iter()
            .filter(|(range, _)| range.contains(&at))
            .fold(Face::default(), |outer, (_, face)| outer.over(*face))
    })
}

fn events(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, cx| {
        cx.subscribe(view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    log
}

#[gpui::test]
fn pairs_format_their_body_and_reveal_only_where_the_caret_or_selection_touches(cx: &mut TestAppContext) {
    let line = "a <b>bold</b> and <i>it</i> and <u>under</u> and <s>gone</s> word";
    let (view, cx) = open(&format!("{line}\n\nend"), cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("a bold and it and under and gone word"));
    assert!(face(&view, cx, 0, line.find("bold").unwrap()).bold);
    assert!(face(&view, cx, 0, line.find("it</").unwrap()).italic);
    assert!(face(&view, cx, 0, line.find("under").unwrap()).underline);
    assert!(face(&view, cx, 0, line.find("gone").unwrap()).struck);
    let (origin, caret) = view.read_with(cx, |view, _| {
        (view.column.get().origin, view.layout.borrow().caret(line.find("bold").unwrap() + 2))
    });
    cx.simulate_click(point(origin.x + caret.x, origin.y + px(PADDING + 3.) + caret.y), Modifiers::none());
    paint(&view, cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("a <b>bold</b> and it and under and gone word"));
    assert_eq!(face(&view, cx, 0, 3).tone, Tone::Faint);
    press(&view, cx, "secondary-down");
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("a bold and it and under and gone word"));
    press(&view, cx, "secondary-a secondary-c");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), Some(format!("{line}\n\nend")));
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some(line));
    mode(&view, cx, Mode::Reading);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("a bold and it and under and gone word"));
    mode(&view, cx, Mode::Source);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some(line));
    assert_eq!(face(&view, cx, 0, 3).tone, Tone::Faint);
    view.read_with(cx, |view, _| assert_eq!(view.text(), format!("{line}\n\nend")));
}

#[gpui::test]
fn synonymous_nested_and_markdown_faces_compose(cx: &mut TestAppContext) {
    let line = "<strong>bold</strong> <em>ital</em> <del>deleted</del> <strike>struck</strike> <B>upper</B> <b><i>x</i></b> **<u>y</u>**";
    let (view, cx) = open(&format!("{line}\n\nend"), cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("bold ital deleted struck upper x y"));
    for (word, expected) in [
        ("bold", Face::bold()),
        ("ital", Face::italic()),
        ("deleted", Face::struck()),
        ("struck", Face::struck()),
        ("upper", Face::bold()),
        ("x</", Face { italic: true, ..Face::bold() }),
        ("y</", Face { underline: true, ..Face::bold() }),
    ] {
        assert_eq!(face(&view, cx, 0, line.find(word).unwrap()), expected);
    }
}

#[gpui::test]
fn patches_and_small_runs_share_the_body_line_height(cx: &mut TestAppContext) {
    let line = "<mark>m</mark> <kbd>Ctrl</kbd> <code>c</code> a<sub>2</sub> b<sup>2</sup> c<small>s</small>";
    let (view, cx) = open(&format!("{line}\n\nend"), cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("m Ctrl c a2 b2 cs"));
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        let patches = layout
            .html_patches(0)
            .iter()
            .map(|(range, patch)| (line.get(range.clone()).unwrap(), *patch))
            .collect::<Vec<_>>();
        assert_eq!(patches, [("m", Patch::Highlight), ("Ctrl", Patch::Code), ("c", Patch::Code)]);
        let font = layout.paragraph_font_size(0).unwrap();
        assert_eq!(layout.html_font_sizes(0).unwrap(), [font, font * 0.8, font, font * 0.8, font, font * 0.8]);
        assert_eq!(layout.paragraph_heights()[0], layout.line_height());
        for (start, _) in line.match_indices("2</") {
            let start = layout.caret(start);
            assert_eq!(start.y, px(0.));
            assert!(start.x > px(0.));
        }
    });
}

#[gpui::test]
fn a_wrapped_small_run_retains_source_hit_positions(cx: &mut TestAppContext) {
    let line = format!("a <small>{}</small> z", "small words ".repeat(12));
    let (view, cx) = open(&format!("{line}\n\nend"), cx);
    cx.simulate_resize(size(px(250.), px(HEIGHT)));
    cx.draw(point(px(0.), px(0.)), size(px(250.), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        let offset = line.rfind("words").unwrap() + 2;
        let point = layout.caret(offset);
        assert!(point.y >= layout.line_height());
        assert_eq!(layout.index_for_point(point + gpui::point(px(0.), px(2.))), offset);
        assert!(layout.selection_rects(2..line.len(), gpui::point(px(0.), px(0.))).len() > 1);
    });
}

#[gpui::test]
fn colours_are_literal_and_unknown_names_do_not_change_the_body(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<span style=\"color: #ff0000\">r</span>\n<span STYLE=\"COLOR:red\">r</span>\n<font color=\"#f00\">r</font>\n<font color=\"unknown\">r</font>\nplain\n\nend",
        cx,
    );
    for index in 0..4 {
        assert_eq!(drawn(&view, cx, index).as_deref(), Some("r"));
    }
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        for index in 0..3 {
            assert_eq!(layout.run_colours(index), Some(&[rgb(0xff0000).into()][..]));
        }
        assert_eq!(layout.run_colours(3), layout.run_colours(4));
    });
}

#[gpui::test]
fn comments_take_no_room_in_reading_and_unmatched_or_unsupported_html_stays_source(cx: &mut TestAppContext) {
    let unchanged = ["a <b>bold", "a </b> b", "a <div>x</div>", "a <script>alert(1)</script>"];
    let note = format!("a <!-- note --> b\n\n<!-- standalone -->\n\n{}\n\nend", unchanged.join("\n\n"));
    let (view, cx) = open(&note, cx);
    for current in [Mode::LivePreview, Mode::Source, Mode::Reading] {
        mode(&view, cx, current);
        for (index, line) in unchanged.iter().enumerate() {
            assert_eq!(drawn(&view, cx, 4 + 2 * index).as_deref(), Some(*line));
        }
        if current == Mode::Reading {
            assert_eq!(drawn(&view, cx, 0).as_deref(), Some("a  b"));
            assert_eq!(height(&view, cx, 2), px(0.));
        } else {
            assert_eq!(drawn(&view, cx, 0).as_deref(), Some("a <!-- note --> b"));
            assert_eq!(face(&view, cx, 0, 8).tone, Tone::Faint);
        }
    }
}

#[gpui::test]
fn multiline_comments_keep_surrounding_text_but_do_not_reserve_rows(cx: &mut TestAppContext) {
    let (view, cx) = open("a <!-- first\nmiddle\nlast --> b\n\n<!-- raw\n\nmiddle\nlast -->\n\nend", cx);
    assert_eq!(drawn(&view, cx, 1).as_deref(), Some("middle"));
    assert_eq!(face(&view, cx, 1, 0).tone, Tone::Faint);
    mode(&view, cx, Mode::Reading);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("a "));
    assert_eq!(drawn(&view, cx, 2).as_deref(), Some(" b"));
    for index in [1, 4, 5, 6, 7] {
        assert_eq!(height(&view, cx, index), px(0.), "paragraph {index}");
    }
}

#[gpui::test]
fn html_image_candidates_in_raw_blocks_or_code_do_not_reach_the_host(cx: &mut TestAppContext) {
    let (view, cx) =
        open("<script>\n<img src=raw.png>\n</script>\n\n`<img src=code.png>`\n\n<img src=real.png>\n\nend", cx);
    let links = view.read_with(cx, |view, _| view.embeds());
    assert_eq!(links.iter().map(|link| link.target.as_str()).collect::<Vec<_>>(), ["real.png"]);
}

#[gpui::test]
fn hosted_images_share_markdown_picture_sizing_and_web_boxes(cx: &mut TestAppContext) {
    let path = std::env::temp_dir().join(format!("olivin-html-{}.png", std::process::id()));
    std::fs::write(&path, include_bytes!("../../../assets/app-icon/png/olivin-16.png")).unwrap();
    let url = "https://example.org/a.png";
    let note = format!(
        "<IMG SRC=\"pic.png\" WIDTH=\"100\">\n\n<img src='pic.png' height='50'>\n\n<img src=pic.png>\n\n<img src=pic.png width=900>\n\n<img src='{url}'>\n\ninline <img src=pic.png width=30> picture\n\nend"
    );
    let (view, cx) = open(&note, cx);
    let links = view.read_with(cx, |view, _| view.embeds());
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].target, "pic.png");
    assert_eq!(note.get(links[0].range.clone()), Some("<IMG SRC=\"pic.png\" WIDTH=\"100\">"));
    assert_eq!(drawn(&view, cx, 10).as_deref(), Some("inline <img src=pic.png width=30> picture"));
    view.update(cx, |view, cx| view.set_embeds(vec![(links[0].clone(), Embed::Image(path.clone()))], cx));
    let column = view.read_with(cx, |view, _| view.column.get().size.width);
    let sizes = [px(100.), px(50.), px(16.), column];
    let starts = std::iter::once(0).chain(note.match_indices('\n').map(|(i, _)| i + 1)).step_by(2).collect::<Vec<_>>();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        paint(&view, cx);
        let actual: Vec<_> = view.read_with(cx, |view, _| {
            starts.iter().take(4).map(|&at| view.state.borrow().embed.html_picture_size(at)).collect()
        });
        if actual.iter().zip(sizes).all(|(got, wanted)| *got == Some(size(wanted, wanted))) {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "picture sizes: {actual:?}, expected {sizes:?}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    for index in [0, 2, 4, 6, 8] {
        assert_eq!(drawn(&view, cx, index), None);
    }
    assert_eq!(drawn(&view, cx, 10).as_deref(), Some("inline  picture"));
    let log = events(&view, cx);
    let top = view.read_with(cx, |view, _| {
        let top = view.layout.borrow().paragraph_heights().iter().take(8).fold(px(PADDING), |y, h| y + *h);
        view.column.get().origin + point(px(40.), top + px(10.) - view.scroll.get())
    });
    cx.simulate_click(top, Modifiers::none());
    assert!(log.borrow().iter().any(|event| matches!(event, EditorEvent::OpenUrl(got) if got == url)));
    std::fs::remove_file(path).unwrap();
}

#[gpui::test]
fn editing_an_inline_image_notifies_the_host(cx: &mut TestAppContext) {
    let (view, cx) = open("a <img src=pic.png> b", cx);
    view.update(cx, |view, cx| {
        view.set_embeds(Vec::new(), cx);
        let at = view.text().find("pic.png").unwrap();
        view.move_to(at, cx);
    });
    let log = events(&view, cx);
    press(&view, cx, "x");
    assert!(log.borrow().contains(&EditorEvent::EmbedsChanged));
    view.read_with(cx, |view, _| assert_eq!(view.embeds().first().unwrap().target, "xpic.png"));
}

#[gpui::test]
fn an_unchanged_frame_reuses_two_hundred_pairs(cx: &mut TestAppContext) {
    let line = "<b>x</b> ".repeat(200);
    let (view, cx) = open(&format!("{line}\n\nend"), cx);
    assert_eq!(drawn(&view, cx, 0), Some("x ".repeat(200)));
    let repairs = view.read_with(cx, |view, _| view.layout.borrow().html_repairs());
    assert!(repairs > 0);
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.layout.borrow().html_repairs()), repairs);
}

#[test]
fn image_candidates_follow_edits_that_shift_join_and_split_tags() {
    let mut buffer = crate::buffer::Buffer::new("é <iMG src=a> <im g src=b> <img src=c>".into());
    let mut images = crate::html::Images::default();
    let starts = [3, 28];
    assert_eq!(images.starts(&buffer), starts);
    let at = buffer.text().find("m g").unwrap() + 1;
    buffer.replace_range(at..at + 1, "");
    let expected = |text: &str| text.to_ascii_lowercase().match_indices("<img").map(|(at, _)| at).collect::<Vec<_>>();
    assert_eq!(images.starts(&buffer), expected(buffer.text()));
    for (range, string) in [(0..2, "👋"), (6..6, " "), (0..0, "<img src=d>")] {
        assert!(buffer.replace_range(range, string));
        assert_eq!(images.starts(&buffer), expected(buffer.text()));
    }
}

/// A click in the middle of the line at `index`, and the frame after it.
fn click_line(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize) {
    let at = view.read_with(cx, |view, _| {
        let top = view.layout.borrow().paragraph_heights().iter().take(index).fold(px(PADDING), |y, h| y + *h);
        view.column.get().origin + point(px(40.), top + px(5.) - view.scroll.get())
    });
    cx.simulate_click(at, Modifiers::none());
    paint(view, cx);
}

/// The point of the glyph at `offset`, in window pixels.
fn point_at(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) -> gpui::Point<Pixels> {
    view.read_with(cx, |view, _| {
        let column = view.column.get();
        let caret = view.layout.borrow().caret(offset);
        point(
            column.left() - view.scroll_x.get() + caret.x + px(2.),
            column.top() + px(PADDING) - view.scroll.get() + caret.y + px(3.),
        )
    })
}

fn line_height(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Pixels {
    view.read_with(cx, |view, _| view.layout.borrow().line_height())
}

#[gpui::test]
fn a_break_starts_a_row_at_the_same_inset(cx: &mut TestAppContext) {
    let source = "a<br>bb<br/>ccc<BR />dddd";
    let text = format!("{source}\n\nend");
    let (view, cx) = open(&text, cx);
    let line = line_height(&view, cx);
    // The caret is at the end of the note, so the line is drawn without its tags.
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("abbcccdddd"));
    assert_eq!(height(&view, cx, 0), line * 4., "one row for each word");
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        for (word, row) in [("bb", 1), ("ccc", 2), ("dddd", 3)] {
            let caret = layout.caret(source.find(word).unwrap_or_default() + word.len());
            assert_eq!(caret.y, line * row as f32, "the row of {word}");
            assert_eq!(caret.x, px(word.len() as f32 * 9.6), "at the inset of the line");
        }
    });
    // A quote keeps the same inset on every row.
    let (view, cx) = open("> a<br>b\n\nend", cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("ab"));
    assert_eq!(height(&view, cx, 0), line * 2.);
    assert_eq!(view.read_with(cx, |view, _| view.layout.borrow().inset(0)), crate::blocks::quote::INDENT);
    mode(&view, cx, Mode::Reading);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("ab"), "the reading view breaks it too");
    // A list item keeps the inset of its own text on the second row.
    let (view, cx) = open("- a<br>b\n\nend", cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("ab"));
    assert_eq!(height(&view, cx, 0), line * 2.);
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        let second = layout.caret("- a<br>b".len());
        assert_eq!(second.y, layout.line_height(), "the second row");
        assert!(second.x >= layout.inset(0), "at the inset of the item");
    });
}

#[gpui::test]
fn the_caret_on_the_line_shows_the_tag_of_a_break(cx: &mut TestAppContext) {
    let source = "a<br>b";
    let (view, cx) = open(&format!("{source}\n\nend"), cx);
    let line = line_height(&view, cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("ab"));
    view.update(cx, |view, cx| view.move_to(1, cx));
    paint(&view, cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some(source));
    assert_eq!(height(&view, cx, 0), line, "one row as it is one line");
    mode(&view, cx, Mode::Source);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some(source));
}

#[test]
fn a_break_in_a_cell_of_a_table_stays_text() {
    let note = "| a<br>b |\n| --- |\n| c |";
    let syntax = olivin_markdown::syntax::syntax(note);
    let line = "| a<br>b |";
    let mut cache = crate::html::Cache::default();
    let caret = crate::blocks::Caret { cursor: note.len(), selection: None, extra: &[] };
    let embeds = crate::blocks::embed::State::default();
    let Some(parsed) = cache.line(&syntax, 0, note, line) else { panic!("the cell holds HTML") };
    let drawn =
        crate::blocks::draw_with_code(&syntax, 0, line, &caret, Mode::LivePreview, None, Some((parsed, &embeds)));
    assert!(drawn.breaks.is_empty(), "a cell has one line");
}

#[gpui::test]
fn an_anchor_is_the_link_its_markdown_spelling_is(cx: &mut TestAppContext) {
    let line = "a <a href=\"https://e.org\">web</a> and <a>none</a> and <a href=\"javascript:1\">bad</a> and <a href=\"data:x\">none</a>";
    let text = format!("{line}\n\nend");
    let (view, cx) = open(&text, cx);
    assert_eq!(
        drawn(&view, cx, 0).as_deref(),
        Some("a web and <a>none</a> and <a href=\"javascript:1\">bad</a> and <a href=\"data:x\">none</a>")
    );
    assert_eq!(face(&view, cx, 0, line.find("web").unwrap()), Face::accent());
    // The address of the web is the URL a click opens; a file of the vault is a link.
    let at = text.find("web").unwrap();
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        assert_eq!(layout.url_at(&text, at).as_deref(), Some("https://e.org"));
        assert!(layout.link_at(&text, at).is_some(), "a web link names a link of the note too");
    });
    let note = "a <a href=\"Notes/Other.md\">other</a>";
    let (view, cx) = open(note, cx);
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        assert_eq!(layout.url_at(note, note.find("other").unwrap()), None);
        let link = layout.link_at(note, note.find("other").unwrap()).expect("the file of the vault is a link");
        assert_eq!(link.target, "Notes/Other.md");
        assert_eq!(link.kind, olivin_core::LinkKind::Markdown);
        assert!(!link.embed);
    });
}

#[gpui::test]
fn a_block_of_html_is_drawn_without_its_tags(cx: &mut TestAppContext) {
    let note = "<div>\ntext <b>bold</b>\n</div>\n\nend";
    let (view, cx) = open(note, cx);
    assert_eq!(drawn(&view, cx, 0), None, "a line of only tags");
    assert_eq!(height(&view, cx, 0), px(0.), "takes no room");
    assert_eq!(drawn(&view, cx, 1).as_deref(), Some("text bold"));
    assert!(face(&view, cx, 1, "text <b>bold</b>".find("bold").unwrap_or_default()).bold, "the looks of the tags stay");
    assert_eq!(drawn(&view, cx, 2), None);
    assert_eq!(height(&view, cx, 2), px(0.));
    assert_eq!(height(&view, cx, 1), line_height(&view, cx), "the text is the text of a paragraph");
    // The reading view draws it without its tags too.
    mode(&view, cx, Mode::Reading);
    assert_eq!(drawn(&view, cx, 1).as_deref(), Some("text bold"));
}

#[test]
fn the_caret_in_a_block_of_html_and_source_mode_keep_its_source() {
    let note = "<div>\ntext <b>bold</b>\n</div>\n\nend";
    let lines = ["<div>", "text <b>bold</b>", "</div>"];
    let syntax = olivin_markdown::syntax::syntax(note);
    let mut cache = crate::html::Cache::default();
    let embeds = crate::blocks::embed::State::default();
    let inside = crate::blocks::Caret { cursor: note.find("text").unwrap_or_default(), selection: None, extra: &[] };
    let source = crate::blocks::Caret { cursor: note.len(), selection: None, extra: &[] };
    for (index, line) in lines.iter().enumerate() {
        let Some(parsed) = cache.line(&syntax, index, note, line) else { panic!("line {index} holds HTML") };
        for (caret, mode, why) in
            [(inside, Mode::LivePreview, "the caret is in the block"), (source, Mode::Source, "the note is its source")]
        {
            let drawn =
                crate::blocks::draw_with_code(&syntax, index, line, &caret, mode, None, Some((parsed, &embeds)));
            assert!(drawn.pieces.is_empty(), "line {index}: {why}");
            assert!(drawn.grade.is_none(), "line {index}: {why}");
        }
    }
}

#[test]
fn a_block_of_html_with_a_tag_a_block_may_not_hold_stays_its_source() {
    let note = "<table>\n<tr><td>x</td></tr>\n</table>\n\nend";
    let lines = ["<table>", "<tr><td>x</td></tr>", "</table>"];
    let syntax = olivin_markdown::syntax::syntax(note);
    let mut cache = crate::html::Cache::default();
    let caret = crate::blocks::Caret { cursor: note.len(), selection: None, extra: &[] };
    let embeds = crate::blocks::embed::State::default();
    for (index, line) in lines.iter().enumerate() {
        let Some(parsed) = cache.line(&syntax, index, note, line) else { panic!("line {index} holds HTML") };
        let drawn =
            crate::blocks::draw_with_code(&syntax, index, line, &caret, Mode::Reading, None, Some((parsed, &embeds)));
        assert!(drawn.pieces.is_empty(), "line {index} keeps the tags it is: {:?}", drawn.pieces);
        assert!(drawn.breaks.is_empty());
        assert!(drawn.grade.is_none(), "and no look of a block");
    }
}

#[gpui::test]
fn a_heading_of_a_block_looks_like_one_and_is_no_heading_of_the_note(cx: &mut TestAppContext) {
    let (view, cx) = open("<h2>Title</h2>\n\nend", cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("Title"));
    assert!(face(&view, cx, 0, 4).bold);
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        let (size, _) = crate::layout::paragraph_metrics(Some(2), layout.font_size());
        assert_eq!(layout.paragraph_font_size(0), Some(size));
        assert_eq!(layout.syntax().lines.first().map(|line| line.kind), Some(LineKind::Html));
    });
}

#[gpui::test]
fn a_rule_of_a_block_is_the_rule_of_three_dashes(cx: &mut TestAppContext) {
    let (view, cx) = open("<div>\n<hr>\n</div>\n\nend", cx);
    assert_eq!(drawn(&view, cx, 1).as_deref(), Some(""), "nothing of the tag is drawn");
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        assert!(layout.html_patches(1).iter().any(|(_, patch)| *patch == Patch::Rule));
        assert_eq!(layout.paragraph_heights()[1], layout.line_height());
    });
}

#[gpui::test]
fn the_lines_of_a_block_stand_where_its_tags_put_them(cx: &mut TestAppContext) {
    let note = "<center>\nmiddle\n</center>\n<div align=\"right\">right</div>\n<h4 align=\"center\">c</h4>\n\nend";
    let (view, cx) = open(note, cx);
    for (index, word) in [(1, "middle"), (3, "right"), (4, "c")] {
        assert_eq!(drawn(&view, cx, index).as_deref(), Some(word));
    }
    // A centered line of two rows stands in the middle of the column, both rows.
    let (view, cx) = open("<center>a<br>b</center>\n\nend", cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("ab"));
    assert_eq!(height(&view, cx, 0), line_height(&view, cx) * 2.);
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        assert_eq!(layout.paragraph_align(0), Some(TextAlign::Center));
    });
    let (view, cx) = open(note, cx);
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        assert_eq!(layout.paragraph_align(1), Some(TextAlign::Center));
        assert_eq!(layout.paragraph_align(3), Some(TextAlign::Right));
        assert_eq!(layout.paragraph_align(4), Some(TextAlign::Center));
        assert_eq!(layout.paragraph_align(6), Some(TextAlign::Left));
    });
}

#[gpui::test]
fn a_details_line_folds_the_rest_of_its_block(cx: &mut TestAppContext) {
    let note = "above\n\n<details>\n<summary>More</summary>\ninside\n</details>\n\nend";
    let (view, cx) = open(note, cx);
    assert_eq!(drawn(&view, cx, 3).as_deref(), Some("More"));
    assert_eq!(drawn(&view, cx, 4), None, "the rest of the block is folded away");
    assert_eq!(height(&view, cx, 4), px(0.));
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        assert_eq!(layout.paragraph_details(3), Some(false), "the summary line draws the mark");
        assert_eq!(layout.paragraph_details(4), None, "and no other line does");
    });
    click_line(&view, cx, 3);
    assert_eq!(drawn(&view, cx, 4).as_deref(), Some("inside"), "a click on the line opens it");
    assert!(height(&view, cx, 4) > px(0.));
    assert_eq!(view.read_with(cx, |view, _| view.layout.borrow().paragraph_details(3)), Some(true));
    // It stays open while the note is open, through an edit that reads it again.
    view.update(cx, |view, cx| view.move_to(1, cx));
    press(&view, cx, "x");
    assert_eq!(drawn(&view, cx, 4).as_deref(), Some("inside"));
    click_line(&view, cx, 3);
    assert_eq!(drawn(&view, cx, 4), None, "a second click hides it again");
    // A new editor starts closed again: the state is not saved.
    let (view, cx) = open(note, cx);
    assert_eq!(drawn(&view, cx, 4), None);
}

#[gpui::test]
fn a_details_starts_open_and_says_details_without_a_summary(cx: &mut TestAppContext) {
    let (view, cx) = open("<details open>\ninside\n</details>\n\nend", cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("Details"));
    assert_eq!(drawn(&view, cx, 1).as_deref(), Some("inside"));
    let (view, cx) = open("<details>\ninside\n</details>\n\nend", cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("Details"));
    assert_eq!(drawn(&view, cx, 1), None);
}

#[gpui::test]
fn a_secondary_click_on_an_anchor_opens_what_its_address_names(cx: &mut TestAppContext) {
    let note = "a <a href=\"https://example.org\">site</a>\n\nend";
    let (view, cx) = open(note, cx);
    let log = events(&view, cx);
    let at = point_at(&view, cx, note.find("site").unwrap_or_default());
    cx.simulate_click(at, Modifiers::secondary_key());
    assert!(
        log.borrow().iter().any(|event| matches!(event, EditorEvent::OpenUrl(url) if url == "https://example.org")),
        "{:?}",
        log.borrow()
    );
    // A file of the vault is a link, not an address of the web.
    let note = "a <a href=\"Notes/Other.md\">other</a>\n\nend";
    let (view, cx) = open(note, cx);
    let log = events(&view, cx);
    let at = point_at(&view, cx, note.find("other").unwrap_or_default());
    cx.simulate_click(at, Modifiers::secondary_key());
    assert!(
        log.borrow()
            .iter()
            .any(|event| matches!(event, EditorEvent::OpenLink(link) if link.target == "Notes/Other.md")),
        "{:?}",
        log.borrow()
    );
    // A click on the tags of an anchor that is no link moves the caret instead.
    let note = "a <a>x</a>\n\nend";
    let (view, cx) = open(note, cx);
    let log = events(&view, cx);
    let at = point_at(&view, cx, note.find("x").unwrap_or_default());
    cx.simulate_click(at, Modifiers::secondary_key());
    assert!(log.borrow().is_empty(), "nothing of the web is opened: {:?}", log.borrow());
}

#[gpui::test]
fn a_centered_block_gives_room_to_its_text_only(cx: &mut TestAppContext) {
    let note = "<div align=\"center\">\n<p>\nfirst\nsecond\n</div>\n\nend";
    let (view, cx) = open(note, cx);
    mode(&view, cx, Mode::Reading);
    assert_eq!(drawn(&view, cx, 2).as_deref(), Some("first"));
    assert_eq!(drawn(&view, cx, 3).as_deref(), Some("second"));
    for index in [0, 1, 4] {
        assert_eq!(height(&view, cx, index), px(0.), "line {index} holds only tags");
        assert_eq!(drawn(&view, cx, index), None);
    }
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        for index in [2, 3] {
            assert_eq!(layout.paragraph_align(index), Some(TextAlign::Center), "line {index} is centred");
        }
    });
}

#[gpui::test]
fn the_looks_of_the_tags_of_a_block_apply_and_markdown_does_not(cx: &mut TestAppContext) {
    let line = "<div><span style=\"color: red\">red</span> <b>bold</b> **x**</div>";
    let (view, cx) = open(&format!("{line}\n\nend"), cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("red bold **x**"), "no Markdown is read inside a block");
    assert!(face(&view, cx, 0, line.find("bold").unwrap_or_default()).bold);
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        let colours = layout.run_colours(0).expect("the line is shaped");
        assert_eq!(colours.first(), Some(&rgb(0xff0000).into()), "the colour of the tag is the one it writes");
    });
}
