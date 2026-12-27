//! A block of HTML drawn as a browser draws it, in a headless window: tables with `rowspan` and
//! `colspan`, lists, definition lists, quotes, `<pre>`, nested blocks, `<details>` inside
//! `<details>`, the CSS of `style` and of the old attributes, pictures, and tags that are never
//! closed or closed twice.

use std::rc::Rc;

use gpui::{AnyView, Entity, Hsla, Modifiers, Rgba, TestAppContext, VisualTestContext, point, px, size};

use super::Page;
use crate::Editor;

const WIDTH: f32 = 800.0;
const HEIGHT: f32 = 600.0;

/// The page of `html`, which stands in the note after a paragraph and a blank line, so the caret
/// at the start of the note is outside it.
fn open<'a>(html: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(crate::init);
    let note = format!("x\n\n{html}");
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(note, cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    view.update(cx, |view, _| view.buffer.move_to(0, false));
    paint(&view, cx);
    paint(&view, cx);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
}

fn page(view: &Entity<Editor>, cx: &mut TestAppContext) -> Rc<Page> {
    view.read_with(cx, |view, _| view.layout.borrow().html_page(2)).expect("the block is drawn as a page")
}

/// Where the words of the page stand: `(x, y, word)` in the order they are painted.
fn words(page: &Page) -> Vec<(f32, f32, String)> {
    page.texts().into_iter().map(|(origin, word, _)| (f32::from(origin.x), f32::from(origin.y), word)).collect()
}

fn word(page: &Page, wanted: &str) -> (f32, f32) {
    let found = words(page).into_iter().find(|(_, _, word)| word == wanted);
    let (x, y, _) = found.unwrap_or_else(|| panic!("`{wanted}` is on the page: {:?}", words(page)));
    (x, y)
}

fn colour_of(page: &Page, wanted: &str) -> Rgba {
    let found = page.texts().into_iter().find(|(_, word, _)| word == wanted);
    let (_, _, colour): (_, _, Hsla) = found.unwrap_or_else(|| panic!("`{wanted}` is on the page"));
    Rgba::from(colour)
}

fn near(one: f32, other: f32) -> bool {
    (one - other).abs() < 0.02
}

#[gpui::test]
fn a_table_has_its_caption_head_body_and_foot_in_that_order_and_a_grid_of_columns(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<table><tfoot><tr><td>f1</td><td>f2</td></tr></tfoot><caption>Cap</caption>\
         <tbody><tr><td>a</td><td>b</td></tr></tbody>\
         <thead><tr><th>H1</th><th>H2</th></tr></thead></table>",
        cx,
    );
    let page = page(&view, cx);
    let (cap, head, a, foot) = (word(&page, "Cap"), word(&page, "H1"), word(&page, "a"), word(&page, "f1"));
    assert!(cap.1 < head.1 && head.1 < a.1 && a.1 < foot.1, "{:?}", words(&page));
    // The columns line up. A head is centred in a column of whole pixels, so its word may start half a pixel later.
    assert!((word(&page, "H1").0 - word(&page, "a").0).abs() <= 0.5);
    assert!(near(word(&page, "a").0, word(&page, "f1").0));
    assert!(word(&page, "H2").0 > word(&page, "H1").0);
    assert!(near(word(&page, "H2").1, word(&page, "H1").1));
    // The block owns its height; the lines of the source take none.
    let heights = view.read_with(cx, |view, _| view.layout.borrow().paragraph_heights());
    assert_eq!(heights.get(2).copied(), page.height());
    assert!(page.height().is_some_and(|height| height > px(60.)));
}

#[gpui::test]
fn colspan_spreads_a_cell_over_columns_and_rowspan_over_rows(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<table border=1>\
         <tr><td colspan=2>wide</td><td rowspan=2>tall</td></tr>\
         <tr><td>a</td><td>b</td></tr>\
         <tr><td>c</td><td>d</td><td>e</td></tr></table>",
        cx,
    );
    let page = page(&view, cx);
    let (wide, a, b, tall, c, d) = (
        word(&page, "wide"),
        word(&page, "a"),
        word(&page, "b"),
        word(&page, "tall"),
        word(&page, "c"),
        word(&page, "d"),
    );
    assert!(near(wide.0, a.0) && near(a.0, c.0));
    assert!(wide.1 < a.1);
    assert!(b.0 > a.0 && near(b.0, d.0));
    // The tall cell stands in the third column, beside two rows, and is centred between them.
    assert!(tall.0 > b.0);
    assert!(tall.1 > wide.1 && tall.1 < c.1, "{:?}", words(&page));
    assert!(near(word(&page, "e").0, tall.0));
}

#[gpui::test]
fn the_cells_of_a_table_stand_on_whole_pixels_so_no_line_is_lost(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<table><tr><th>Tag</th><th colspan=2>Termin</th></tr>\
         <tr><td rowspan=2>Montag</td><td>9 Uhr</td><td>frei</td></tr>\
         <tr><td>14 Uhr</td><td><b>belegt</b></td></tr></table>",
        cx,
    );
    let boxes = page(&view, cx).boxes();
    let right = |at: usize| boxes.get(at).map(|(bounds, ..)| f32::from(bounds.right())).expect("a cell");
    assert_eq!(boxes.len(), 7);
    assert_eq!((right(1), right(1)), (right(4), right(6)));
    for (bounds, ..) in &boxes {
        for edge in [bounds.left(), bounds.right(), bounds.top(), bounds.bottom()] {
            assert_eq!(edge, edge.round(), "{bounds:?}");
        }
    }
}

#[gpui::test]
fn rowspan_zero_and_a_rowspan_past_the_end_stop_at_the_end_of_their_group(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<table><tr><td rowspan=0>L</td><td>a</td></tr><tr><td>b</td></tr><tr><td rowspan=9>M</td><td>c</td></tr></table>",
        cx,
    );
    let page = page(&view, cx);
    assert!(near(word(&page, "a").0, word(&page, "b").0));
    assert!(word(&page, "c").1 > word(&page, "b").1);
    assert!(word(&page, "M").0 < word(&page, "c").0);
}

#[gpui::test]
fn align_and_width_of_a_cell_place_its_text(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<table><tr><td width=200 align=left>l</td><td>x</td></tr><tr><td align=right>r</td><td>y</td></tr>\
         <tr><td align=center>c</td><td>z</td></tr></table>",
        cx,
    );
    let page = page(&view, cx);
    let (l, r, c) = (word(&page, "l"), word(&page, "r"), word(&page, "c"));
    assert!(r.0 > c.0 && c.0 > l.0, "{:?}", words(&page));
    assert!(word(&page, "x").0 - l.0 >= 190.);
}

#[gpui::test]
fn lists_number_by_start_type_and_reversed(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<ul><li>one</li><li>two<ul><li>deep</li></ul></li></ul>\
         <ol start=3 type=a><li>x</li><li>y</li></ol>\
         <ol reversed><li>p</li><li>q</li><li>r</li></ol>\
         <ol type=I><li>s</li><li>t</li></ol>",
        cx,
    );
    let page = page(&view, cx);
    let all = words(&page);
    let markers: Vec<&str> = all
        .iter()
        .map(|(_, _, word)| word.as_str())
        .filter(|word| word.ends_with('.') || *word == "•" || *word == "◦" || *word == "▪")
        .collect();
    let mut markers = markers;
    markers.sort_unstable();
    let mut expected = ["•", "◦", "•", "c.", "d.", "3.", "2.", "1.", "I.", "II."];
    expected.sort_unstable();
    assert_eq!(markers, expected, "{all:?}");
    assert!(word(&page, "deep").0 > word(&page, "two").0);
    assert!(word(&page, "two").1 > word(&page, "one").1);
    assert!(near(word(&page, "one").0, word(&page, "two").0));
}

#[gpui::test]
fn a_definition_list_indents_its_definitions(cx: &mut TestAppContext) {
    let (view, cx) = open("<dl><dt>Term</dt><dd>Meaning</dd><dt>Other<dd>More</dl>", cx);
    let page = page(&view, cx);
    assert!(word(&page, "Meaning").0 > word(&page, "Term").0 + 10.);
    assert!(near(word(&page, "More").0, word(&page, "Meaning").0));
    assert!(word(&page, "Other").1 > word(&page, "Meaning").1);
}

#[gpui::test]
fn a_quote_is_indented_and_pre_keeps_its_lines_and_spaces(cx: &mut TestAppContext) {
    let (view, cx) = open("<p>plain</p><blockquote>quoted</blockquote><pre>first\n    second</pre>", cx);
    let page = page(&view, cx);
    assert!(word(&page, "quoted").0 > word(&page, "plain").0 + 10.);
    let first = word(&page, "first");
    let second = words(&page).into_iter().find(|(_, _, word)| word.trim() == "second").expect("a line of pre");
    assert!(second.1 > first.1);
    // The four spaces are kept in the text of the line.
    assert!(second.2.starts_with("    "));
}

#[gpui::test]
fn figures_and_sections_flow_in_document_order_and_nest_without_limit(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<header>H</header><nav>N</nav><main><section><article><aside>S</aside><figure>F\
         <figcaption>Cap</figcaption></figure></article></section></main><address>A</address><footer>Z</footer>",
        cx,
    );
    let page = page(&view, cx);
    let order = ["H", "N", "S", "F", "Cap", "A", "Z"].map(|name| word(&page, name).1);
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    // Depth: forty nested `div`s are drawn.
    let deep = format!("{}deep{}", "<section>".repeat(40), "</section>".repeat(40));
    let (view, cx) = open(&deep, cx);
    assert!(words(&page_of(&view, cx)).iter().any(|(_, _, word)| word == "deep"));
}

fn page_of(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Rc<Page> {
    view.read_with(cx, |view, _| view.layout.borrow().html_page(2)).expect("a page")
}

#[gpui::test]
fn a_table_in_a_cell_and_a_list_in_a_quote_are_drawn(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<table><tr><td>out<table><tr><td>in1</td><td>in2</td></tr></table></td></tr></table>\
         <blockquote><ol><li>q1</li><li>q2</li></ol></blockquote>",
        cx,
    );
    let page = page(&view, cx);
    assert!(word(&page, "in1").1 > word(&page, "out").1);
    assert!(word(&page, "in2").0 > word(&page, "in1").0);
    assert!(word(&page, "q2").1 > word(&page, "q1").1);
}

#[gpui::test]
fn details_may_stand_more_than_once_and_inside_each_other_and_a_click_opens_each(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<details><summary>One</summary>alpha<details><summary>Inner</summary>deep text</details></details>\
         <details open><summary>Two</summary>omega</details>",
        cx,
    );
    let one = page(&view, cx);
    assert!(words(&one).iter().all(|(_, _, word)| word != "alpha"));
    assert!(words(&one).iter().any(|(_, _, word)| word == "omega"));
    assert_eq!(one.toggles().len(), 2, "the summaries of the two outer ones");
    let (origin, toggle) = {
        let origin = view.read_with(cx, |view, _| view.text_origin(view.column.get()));
        let top = view
            .read_with(cx, |view, _| view.layout.borrow().paragraph_heights())
            .into_iter()
            .take(2)
            .fold(px(0.), |sum, height| sum + height);
        (point(origin.x, origin.y + top), one.toggles()[0])
    };
    let at = point(origin.x + toggle.center().x, origin.y + toggle.center().y);
    cx.simulate_click(at, Modifiers::none());
    paint(&view, cx);
    paint(&view, cx);
    let opened = page_of(&view, cx);
    assert!(words(&opened).iter().any(|(_, _, word)| word == "alpha"));
    assert_eq!(opened.toggles().len(), 3, "the inner one shows now");
    let shows =
        |cx: &mut VisualTestContext, wanted: &str| words(&page_of(&view, cx)).iter().any(|(_, _, word)| word == wanted);
    let press = |cx: &mut VisualTestContext, number: usize| {
        let toggle = page_of(&view, cx).toggles()[number];
        cx.simulate_click(point(origin.x + toggle.center().x, origin.y + toggle.center().y), Modifiers::none());
        paint(&view, cx);
        paint(&view, cx);
    };
    // The inner one has its own state: closed, then opened and closed by its own summary.
    assert!(!shows(cx, "deep"), "the inner one is closed");
    press(cx, 1);
    assert!(shows(cx, "deep") && shows(cx, "alpha"));
    press(cx, 1);
    assert!(!shows(cx, "deep") && shows(cx, "alpha"));
    // A second click closes the outer one again.
    press(cx, 0);
    assert!(!shows(cx, "alpha"));
}

#[gpui::test]
fn the_css_of_style_sets_colour_background_border_and_size(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<div style=\"color: #00f; background-color: rgb(0 255 0); padding: 4px; border: 2px solid red\">boxed</div>\
         <p style=\"font-size: 200%; font-weight: bold; opacity: 0.5\">big</p>\
         <p>small</p>\
         <p style=\"display: none\">hidden</p>",
        cx,
    );
    let page = page(&view, cx);
    let blue = colour_of(&page, "boxed");
    assert!(near(blue.b, 1.) && near(blue.r, 0.), "{blue:?}");
    assert!(words(&page).iter().all(|(_, _, word)| word != "hidden"));
    let boxes = page.boxes();
    let green = boxes
        .iter()
        .find(|(_, background, _)| background.map(Rgba::from).is_some_and(|c| near(c.g, 1.) && near(c.r, 0.)));
    let (_, _, sides) = green.expect("a box with a green background");
    assert!(sides.iter().all(|(width, _)| *width == px(2.)));
    assert!(near(Rgba::from(sides[0].1).r, 1.));
    // `opacity` fades the text, `font-size` makes the line taller.
    assert!(colour_of(&page, "big").a < 0.9);
    let (big, small) = (word(&page, "big"), word(&page, "small"));
    assert!(small.1 - big.1 > 30.);
}

#[gpui::test]
fn text_align_width_margin_and_white_space_place_a_block(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<p style=\"text-align: right\">right</p>\
         <p style=\"text-align: center\">middle</p>\
         <p style=\"margin: 0 0 0 40px\">pushed</p>\
         <p style=\"width: 50%; margin: auto\">half</p>\
         <p style=\"white-space: pre\">a    b</p>",
        cx,
    );
    let page = page(&view, cx);
    let (right, middle, pushed, half) =
        (word(&page, "right"), word(&page, "middle"), word(&page, "pushed"), word(&page, "half"));
    assert!(right.0 > middle.0 && middle.0 > pushed.0 + 20.);
    assert!(pushed.0 >= 40.);
    assert!(half.0 > 100.);
}

#[gpui::test]
fn the_old_attributes_colour_and_size_a_block(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<table bgcolor=\"#ff0000\" cellpadding=10 border=0><tr><td><font color=\"blue\" size=6>old</font></td></tr></table>",
        cx,
    );
    let page = page(&view, cx);
    assert!(near(colour_of(&page, "old").b, 1.));
    assert!(page.boxes().iter().any(|(_, background, _)| background.map(Rgba::from).is_some_and(|c| near(c.r, 1.))));
    // `border="0"` draws no line.
    assert!(
        page.boxes().iter().all(|(_, _, sides)| sides.iter().all(|(width, _)| *width == px(0.) || *width == px(1.)))
    );
}

#[gpui::test]
fn a_picture_among_other_content_has_the_size_the_tag_gives_it(cx: &mut TestAppContext) {
    let (view, cx) = open("<p>before <img src=\"missing.png\" width=\"40\" height=\"20\"> after</p>", cx);
    let page = page(&view, cx);
    let pictures = page.pictures();
    assert_eq!(pictures.len(), 1);
    assert_eq!((pictures[0].size.width, pictures[0].size.height), (px(40.), px(20.)));
    assert!(word(&page, "after").0 > word(&page, "before").0 + 40.);
}

#[gpui::test]
fn script_and_style_are_never_run_and_drawn_without_their_content(cx: &mut TestAppContext) {
    let (view, cx) =
        open("<div>seen</div><script>alert(1)</script><style>div { display: none }</style><ul><li>item</li></ul>", cx);
    let page = page(&view, cx);
    let all = words(&page);
    assert!(all.iter().any(|(_, _, word)| word == "seen"));
    assert!(all.iter().all(|(_, _, word)| !word.contains("alert") && word != "display"));
}

#[gpui::test]
fn tags_never_closed_or_closed_twice_are_drawn_all_the_same(cx: &mut TestAppContext) {
    let (view, cx) =
        open("<div><b>bold<ul><li>one<li>two</div></div></b></ul><table><tr><td>cell<td>next<tr><td>row", cx);
    let page = page(&view, cx);
    for name in ["bold", "one", "two", "cell", "next", "row"] {
        word(&page, name);
    }
    assert!(word(&page, "row").1 > word(&page, "cell").1);
}

#[gpui::test]
fn a_block_of_html_of_many_lines_with_umlauts_and_japanese_keeps_its_text(cx: &mut TestAppContext) {
    let (view, cx) = open("<table>\n<tr>\n<td>Größe</td>\n<td>日本語</td>\n</tr>\n</table>\n", cx);
    let page = page(&view, cx);
    assert!(word(&page, "日本語").0 > word(&page, "Größe").0);
}

#[gpui::test]
fn the_caret_in_the_block_shows_its_source_and_a_click_on_a_link_opens_it(cx: &mut TestAppContext) {
    let (view, cx) = open("<table><tr><td><a href=\"https://example.org\">site</a></td></tr></table>", cx);
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| {
        app.subscribe(&view, move |_, event: &crate::EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    let page = page(&view, cx);
    let (x, y) = word(&page, "site");
    let origin = view.read_with(cx, |view, _| view.text_origin(view.column.get()));
    let top = view
        .read_with(cx, |view, _| view.layout.borrow().paragraph_heights())
        .into_iter()
        .take(2)
        .fold(px(0.), |sum, height| sum + height);
    cx.simulate_click(point(origin.x + px(x) + px(4.), origin.y + top + px(y) + px(6.)), Modifiers::none());
    assert!(
        log.borrow()
            .iter()
            .any(|event| matches!(event, crate::EditorEvent::OpenUrl(url) if url == "https://example.org"))
    );
    // With the caret in the block, it is its source.
    view.update(cx, |view, _| view.buffer.move_to(5, false));
    paint(&view, cx);
    assert!(view.read_with(cx, |view, _| view.layout.borrow().html_page(2)).is_none());
}

#[gpui::test]
fn a_table_inside_an_inline_tag_is_a_table(cx: &mut TestAppContext) {
    let (view, cx) = open("<div><b>lead<table><tr><td>left</td><td>right</td></tr></table></b></div>", cx);
    let page = page(&view, cx);
    let (lead, left, right) = (word(&page, "lead"), word(&page, "left"), word(&page, "right"));
    assert!(left.1 > lead.1 && near(left.1, right.1) && right.0 > left.0, "{:?}", words(&page));
}

#[gpui::test]
fn deep_nests_of_tables_and_tags_are_laid_out_at_once(cx: &mut TestAppContext) {
    // Each table measures its cells three times: without what it keeps, thirty tables in each other never end.
    let (view, cx) = open(&format!("{}core", "<table><tr><td>t".repeat(30)), cx);
    assert!(words(&page(&view, cx)).iter().any(|(_, _, word)| word == "tcore"));
    let (view, cx) = open(&format!("<div>{}core</div>", "<ul><li><blockquote><font size=\"3\">".repeat(2_000)), cx);
    assert!(words(&page(&view, cx)).iter().any(|(_, _, word)| word == "core"));
    let (view, cx) = open(&format!("{}core", "<table><tr><td>".repeat(2_000)), cx);
    assert!(words(&page(&view, cx)).iter().any(|(_, _, word)| word == "core"));
}

#[gpui::test]
fn sizes_no_page_can_have_do_not_break_it(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "<div style=\"font-size: 99999999px; margin: -99999999999px\">huge</div>\
         <ol start=\"9223372036854775807\"><li>one<li>two</ol>\
         <table width=\"999999999999\"><tr><td colspan=\"99999\">wide</td></tr></table>",
        cx,
    );
    let page = page(&view, cx);
    let height = page.height().expect("a height");
    assert!(f32::from(height).is_finite());
    assert!(words(&page).iter().any(|(_, _, word)| word == "two"));
}
