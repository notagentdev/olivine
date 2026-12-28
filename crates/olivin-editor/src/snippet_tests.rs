//! The CSS snippets of the vault, drawn in a note: what a snippet changes on
//! screen, line by line.

use gpui::{Entity, Hsla, Pixels, SharedString, TestAppContext, TextAlign, px};

use crate::Editor;
use crate::snippet::set_look;
use crate::ui_tests::{focus, open, paint};

/// A note read from `css`, now the look of every note of the window.
fn with_snippets(css: &str, cx: &mut TestAppContext) {
    let note =
        cx.update(|app| olivin_ui::css::Note::read(&olivin_ui::css::parse::parse(css), &olivin_ui::theme(app), false));
    cx.update(|app| set_look(app, Some(note)));
}

/// The colour `value` names, as Olivine reads it.
fn colour(value: &str) -> Hsla {
    olivin_ui::css::colour::colour(value).expect("a colour of a snippet")
}

/// The colours the paragraph at `index` was shaped with.
fn run_colours(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Vec<Hsla> {
    view.read_with(cx, |view, _| view.layout.borrow().run_colours(index).map(<[Hsla]>::to_vec).unwrap_or_default())
}

/// The text drawn for the paragraph at `index`.
fn paragraph_text(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Option<String> {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_text(index).map(str::to_owned))
}

fn boxed(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> bool {
    view.read_with(cx, |view, _| view.layout.borrow().line_boxed(index))
}

/// The size the paragraph at `index` was shaped at.
fn shaped_size(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Option<Pixels> {
    view.read_with(cx, |view, _| view.layout.borrow().shaped_font_size(index))
}

/// The families the runs of the paragraph at `index` were shaped in.
fn families(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Vec<SharedString> {
    view.read_with(cx, |view, _| {
        view.layout.borrow().run_families(index).map(<[SharedString]>::to_vec).unwrap_or_default()
    })
}

/// The side the paragraph at `index` stands on.
fn align(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Option<TextAlign> {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_align(index))
}

/// A heading is drawn in the `mdHeading` colour of the theme, and a snippet of
/// the vault puts its own colour there.
#[gpui::test]
fn a_snippet_colours_a_heading(cx: &mut TestAppContext) {
    let (view, cx) = open("# Title", cx);
    let theme = view.read_with(cx, |_, cx| olivin_ui::theme(cx).markdown.heading);
    assert!(run_colours(&view, cx, 0).contains(&theme), "the theme's heading colour");

    with_snippets("h1 { color: #ff8800 }", cx);
    paint(&view, cx);
    let orange = colour("#ff8800");
    let runs = run_colours(&view, cx, 0);
    assert!(runs.contains(&orange), "the colour of the snippet: {runs:?}");
    assert!(!runs.contains(&theme), "the theme's colour is gone");
}

/// The text of a quote, and the bar beside it, are coloured by a snippet.
#[gpui::test]
fn a_snippet_colours_a_quote(cx: &mut TestAppContext) {
    let (view, cx) = open("> quoted", cx);
    let theme = view.read_with(cx, |_, cx| olivin_ui::theme(cx).markdown.quote);
    assert!(run_colours(&view, cx, 0).contains(&theme), "the theme's quote colour");

    with_snippets("blockquote { color: #00ff00 }", cx);
    paint(&view, cx);
    let green = colour("#00ff00");
    let runs = run_colours(&view, cx, 0);
    assert!(runs.contains(&green), "the colour of the snippet: {runs:?}");
    assert!(!runs.contains(&theme), "the theme's colour is gone");
}

/// A callout is an element of its own: a snippet names the kind of callout a
/// line stands in.
#[gpui::test]
fn a_snippet_colours_a_callout(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!warning] Careful", cx);

    with_snippets(".callout[data-callout=\"warning\"] { color: #ff00ff }", cx);
    paint(&view, cx);
    let magenta = colour("#ff00ff");
    let runs = run_colours(&view, cx, 0);
    assert!(runs.contains(&magenta), "the colour of the callout: {runs:?}");
}

/// A snippet is an addition to the theme: turned off, the note is the theme's
/// again, and the lines are shaped again for it.
#[gpui::test]
fn a_note_is_the_theme_again_without_a_snippet(cx: &mut TestAppContext) {
    let (view, cx) = open("# Title", cx);
    with_snippets("h1 { color: #ff8800 }", cx);
    paint(&view, cx);
    let orange = colour("#ff8800");
    assert!(run_colours(&view, cx, 0).contains(&orange), "the colour of the snippet");

    cx.update(|_, app| set_look(app, None));
    paint(&view, cx);
    let theme = view.read_with(cx, |_, cx| olivin_ui::theme(cx).markdown.heading);
    let runs = run_colours(&view, cx, 0);
    assert!(runs.contains(&theme), "the theme's heading colour again: {runs:?}");
    assert!(!runs.contains(&orange), "the snippet's colour is gone");
}

/// `display: none` draws nothing of the line.
#[gpui::test]
fn a_snippet_hides_a_line(cx: &mut TestAppContext) {
    let (view, cx) = open("# Title\ntext", cx);
    // The caret stands in the heading, so its markup is drawn with it.
    assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("# Title"), "the heading is drawn");

    assert_eq!(paragraph_text(&view, cx, 1).as_deref(), Some("text"));
    with_snippets("h1 { display: none }", cx);
    paint(&view, cx);
    assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some(""), "nothing of the heading is drawn");
    assert_eq!(paragraph_text(&view, cx, 1).as_deref(), Some("text"), "the text below it is drawn");
}

/// A background or a border of a snippet is the box of the line.
#[gpui::test]
fn a_snippet_puts_a_box_around_a_line(cx: &mut TestAppContext) {
    let (view, cx) = open("# Title\ntext", cx);
    assert!(!boxed(&view, cx, 0), "a heading has no box of the theme");

    with_snippets("h1 { background: #ff0000 }", cx);
    paint(&view, cx);
    assert!(boxed(&view, cx, 0), "the background of the snippet");
    assert!(!boxed(&view, cx, 1), "only the heading is filled");

    with_snippets("h1 { border: 1px solid #0000ff }", cx);
    paint(&view, cx);
    assert!(boxed(&view, cx, 0), "the border of the snippet");
}

/// A line of plain text has no face of its own: a snippet's colour is drawn all
/// the same.
#[gpui::test]
fn a_snippet_colours_a_paragraph(cx: &mut TestAppContext) {
    let (view, cx) = open("text", cx);
    let theme = view.read_with(cx, |_, cx| olivin_ui::theme(cx).text);
    assert_eq!(run_colours(&view, cx, 0), [theme], "the theme's text colour");

    with_snippets("p { color: #ff8800 }", cx);
    paint(&view, cx);
    assert_eq!(run_colours(&view, cx, 0), [colour("#ff8800")], "the colour of the snippet");
}

/// A note typed into comes out in the colours of the snippets it is drawn with.
#[gpui::test]
fn typing_keeps_the_colours_of_a_snippet(cx: &mut TestAppContext) {
    let (view, cx) = open("text", cx);
    with_snippets("p { color: #ff8800 }", cx);
    paint(&view, cx);
    focus(&view, cx);
    cx.simulate_keystrokes("more");
    paint(&view, cx);
    let orange = colour("#ff8800");
    let runs = run_colours(&view, cx, 0);
    assert!(runs.contains(&orange), "the typed line is drawn in the snippet's colour: {runs:?}");
    // The caret starts the note, so what is typed comes first.
    assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("moretext"), "the line grew");
}

/// The size a snippet names is the size the line is drawn at, a heading with the
/// size of its own included, and the theme's size is back without it.
#[gpui::test]
fn a_snippet_sizes_a_heading(cx: &mut TestAppContext) {
    let (view, cx) = open("# Title", cx);
    let heading = shaped_size(&view, cx, 0).expect("a heading is shaped");

    with_snippets("h1 { font-size: 48px }", cx);
    paint(&view, cx);
    assert_eq!(shaped_size(&view, cx, 0), Some(px(48.)), "the size of the snippet");

    cx.update(|_, app| set_look(app, None));
    paint(&view, cx);
    assert_eq!(shaped_size(&view, cx, 0), Some(heading), "the size of the theme again");
}

/// The family a snippet names is the family the text is drawn in.
#[gpui::test]
fn a_snippet_names_the_family_of_a_paragraph(cx: &mut TestAppContext) {
    let (view, cx) = open("text", cx);
    let theme = families(&view, cx, 0);

    with_snippets("p { font-family: Georgia }", cx);
    paint(&view, cx);
    assert_eq!(families(&view, cx, 0), [SharedString::new_static("Georgia")], "the family of the snippet");

    cx.update(|_, app| set_look(app, None));
    paint(&view, cx);
    assert_eq!(families(&view, cx, 0), theme, "the family of the theme again");
}

/// The side a snippet names is the side the line stands on.
#[gpui::test]
fn a_snippet_puts_a_paragraph_in_the_middle(cx: &mut TestAppContext) {
    let (view, cx) = open("text", cx);
    assert_ne!(align(&view, cx, 0), Some(TextAlign::Center), "the text stands where the theme puts it");

    with_snippets("p { text-align: center }", cx);
    paint(&view, cx);
    assert_eq!(align(&view, cx, 0), Some(TextAlign::Center), "the side of the snippet");

    cx.update(|_, app| set_look(app, None));
    paint(&view, cx);
    assert_ne!(align(&view, cx, 0), Some(TextAlign::Center), "the side of the theme again");
}

/// A snippet names an element inside a line: the text of a link is drawn in the
/// colour of the rule of the link, over the one of the paragraph it stands in.
#[gpui::test]
fn a_snippet_colours_the_text_of_a_link(cx: &mut TestAppContext) {
    let (view, cx) = open("[text](https://example.com)", cx);

    with_snippets("a { color: #ff8800 }", cx);
    paint(&view, cx);
    let orange = colour("#ff8800");
    let runs = run_colours(&view, cx, 0);
    assert!(runs.contains(&orange), "the colour of the link: {runs:?}");
}

/// The address a link goes to is drawn, in the colour the theme gives an
/// address, beside the text of the link.
#[gpui::test]
fn the_address_of_a_link_is_drawn_in_the_colour_of_an_address(cx: &mut TestAppContext) {
    let (view, cx) = open("[text](https://example.com)", cx);
    let (address, text) = view.read_with(cx, |_, cx| {
        let markdown = olivin_ui::theme(cx).markdown;
        (markdown.link_url, markdown.link)
    });
    let runs = run_colours(&view, cx, 0);
    assert!(runs.contains(&address), "the address is drawn: {runs:?}");
    assert!(runs.contains(&text), "the text of the link is drawn: {runs:?}");
}

/// A line typed into keeps the size of the snippet it is drawn with.
#[gpui::test]
fn typing_keeps_the_size_of_a_snippet(cx: &mut TestAppContext) {
    let (view, cx) = open("text", cx);
    with_snippets("p { font-size: 24px }", cx);
    paint(&view, cx);
    focus(&view, cx);
    cx.simulate_keystrokes("more");
    paint(&view, cx);
    assert_eq!(shaped_size(&view, cx, 0), Some(px(24.)), "the typed line keeps the size");
    assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("moretext"), "the line grew");
}
