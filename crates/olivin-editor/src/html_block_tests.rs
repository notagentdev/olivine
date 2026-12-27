//! What a block of HTML is read as: the tags it may hold, what each of its lines
//! draws, and where its `<details>` folds.

use std::cell::Cell;
use std::rc::Rc;

use gpui::TextAlign;
use olivin_markdown::syntax;

use crate::html_block::{Block, DETAILS, token};

/// The block the note starts with, when its first line is one of HTML.
fn block(note: &str) -> Option<Block> {
    let parsed = syntax::syntax(note);
    Block::read(&parsed, note, 0, None)
}

/// The block the note starts with.
fn read(note: &str) -> Block {
    block(note).expect("the note starts a block of HTML")
}

#[test]
fn malformed_tags_do_not_swallow_following_text() {
    assert!(block("plain").is_none());
    for tag in ["</div class=x>", "<div <b>", "<div title='unfinished>"] {
        assert!(token(tag).is_none(), "{tag}");
    }
}

#[test]
fn details_of_more_than_a_thousand_lines_are_drawn_and_fold() {
    let source = format!("<details>\n{}</details>", "row\n".repeat(1001));
    let block = read(&source);
    assert!(block.supported);
    assert!(block.details.is_some());
    assert_eq!(block.end, 1003);
}

#[test]
fn a_font_and_mark_inside_a_block_style_their_body() {
    let text = "<div><font color='#123456'><mark>word</mark></font></div>";
    let block = read(text);
    let plan = block.plan(0).unwrap();
    assert!(plan.faces.iter().any(|(range, _)| text.get(range.clone()) == Some("<mark>word</mark>")));
    assert_eq!(text.get(plan.patches[0].0.clone()), Some("word"));
}

#[test]
fn a_block_is_the_run_of_html_lines_of_the_note() {
    let note = "<div>\ntext\n</div>\n\nend";
    let block = read(note);
    assert!(block.supported);
    assert_eq!((block.start, block.end), (0, 3), "the blank line ends the block");
    assert_eq!(block.range, 0.."<div>\ntext\n</div>".len());
    assert!(!block.stale(&syntax::syntax(note), note, 3));
    // An edit that moves its lines reads it again.
    let edited = "a\n\n<div>\ntext\n</div>\n\nend";
    let min = "a\n".len();
    assert!(block.stale(&syntax::syntax(edited), edited, 6));
    assert_ne!(min, 0);
}

#[test]
fn only_the_tags_a_block_may_hold_are_drawn_without_them() {
    for note in [
        "<div>x</div>",
        "<p>x</p>",
        "<center>x</center>",
        "<h1>x</h1>",
        "<h6>x</h6>",
        "<hr>",
        "<div><a href=\"x.md\">x</a></div>",
        "<div><b><i>x</i></b></div>",
        "<div><span style=\"color: red\">x</span></div>",
        "<details><summary>x</summary></details>",
        // Drawn as a page, as a browser draws them.
        "<table><tr><td>x</td></tr></table>",
        "<ul><li>x</li></ul>",
        "<script>x</script>",
        "<style>x</style>",
    ] {
        assert!(block(note).is_some_and(|block| block.supported), "{note} may be drawn without its tags");
    }
    for note in ["<img src=x.png>", "<iframe>x</iframe>"] {
        assert!(block(note).is_some_and(|block| !block.supported), "{note} stays the text it is");
    }
}

#[test]
fn a_line_of_only_tags_draws_no_text_and_takes_no_room() {
    let block = read("<div>\n<p>\ntext\n</p>\n</div>");
    let room: Vec<bool> = block.lines.iter().map(|plan| plan.has_text).collect();
    assert_eq!(room, [false, false, true, false, false]);
    for plan in &block.lines {
        assert_eq!(plan.hidden.len(), plan.text.matches('<').count(), "every tag is left out of the drawing");
    }
}

#[test]
fn a_break_is_left_out_and_starts_a_row() {
    for spelling in ["<br>", "<br/>", "<br />", "<BR>", "<Br />"] {
        let note = format!("<div>a{spelling}b</div>");
        let at = note.find(spelling).unwrap_or_default();
        let block = read(&note);
        let plan = block.lines.first().expect("one line");
        assert_eq!(plan.breaks.len(), 1, "{spelling} breaks the line");
        assert_eq!(plan.breaks.first(), Some(&(at..at + spelling.len())));
        assert!(plan.hidden.contains(&(at..at + spelling.len())), "{spelling} is left out too");
        assert!(plan.has_text);
    }
}

#[test]
fn a_rule_is_a_line_of_its_own() {
    let note = "<div>\n<hr>\n</div>";
    let block = read(note);
    assert!(!block.lines.first().is_some_and(|plan| plan.rule), "the first line is no rule");
    let rule = block.lines.get(1).expect("a second line");
    assert!(rule.rule);
    assert!(!rule.has_text, "nothing of the tag is drawn");
    let at = note.find("<hr>").unwrap_or_default();
    assert_eq!(rule.hidden.len(), 1, "nothing else of the tag is drawn");
    assert_eq!(rule.hidden.first(), Some(&(at..at + "<hr>".len())));
}

#[test]
fn a_heading_and_a_center_carry_their_lines() {
    let block = read("<h2>\ntitle</h2>\n<center>\nmiddle\n</center>");
    let grades: Vec<Option<u8>> = block.lines.iter().map(|plan| plan.grade).collect();
    assert_eq!(grades, [None, Some(2), None, None, None], "the text of the heading has the look of one");
    let aligns: Vec<TextAlign> = block.lines.iter().map(|plan| plan.align).collect();
    assert_eq!(aligns, [TextAlign::Left, TextAlign::Left, TextAlign::Left, TextAlign::Center, TextAlign::Left]);
    let right = read("<div align=\"right\">\nright\n</div>");
    assert_eq!(right.lines.get(1).map(|plan| plan.align), Some(TextAlign::Right));
}

#[test]
fn a_details_folds_the_lines_after_its_summary() {
    let note = "<details>\n<summary>More</summary>\ninside\n</details>\n\nend";
    let block = read(note);
    let details = block.details.as_ref().expect("the block holds a details");
    assert_eq!((details.line, details.end), (1, 3), "the summary line, and the line of its end");
    assert!(!details.open.get());
    assert!(!block.folded(1), "the line of the triangle stays");
    assert!(block.folded(2) && block.folded(3), "the rest of the details waits behind it");
    assert!(!block.folded(4));
    assert!(block.triangle(1).is_some(), "and the summary line draws the triangle");
    let summary = block.plan(1).expect("the summary line");
    assert_eq!(summary.hidden, [10..19, 23..33], "only the text of the summary is drawn");
    assert!(summary.has_text);
}

#[test]
fn a_details_open_starts_open_and_keeps_the_state_it_was_given() {
    let note = "<details open>\ninside\n</details>";
    let block = read(note);
    assert!(block.details.as_ref().is_some_and(|details| details.open.get()));
    assert!(!block.folded(1));
    let open = Rc::new(Cell::new(false));
    let parsed = syntax::syntax(note);
    let kept = Block::read(&parsed, note, 0, Some(open.clone())).expect("a block");
    assert!(kept.details.as_ref().is_some_and(|details| !details.open.get()), "the state it was given wins");
    assert!(kept.folded(1));
}

#[test]
fn a_details_without_a_summary_says_details() {
    let block = read("<details>\ninside\n</details>");
    let line = block.plan(0).expect("the line of the details");
    let (range, shown) = line.shown.clone().expect("the tag is drawn as the word");
    assert_eq!(line.text.get(range.start - line.start..range.end - line.start), Some("<details>"));
    assert_eq!(shown, DETAILS);
    assert!(line.has_text);
    assert_eq!(block.details.as_ref().map(|details| details.line), Some(0));
}

#[test]
fn an_anchor_without_an_address_a_click_may_follow_stays_text() {
    for anchor in ["<a>x</a>", "<a href=\"\">x</a>", "<a href=\"javascript:x\">x</a>", "<a href=\"data:x\">x</a>"] {
        let note = format!("<div>{anchor}</div>");
        let block = read(&note);
        let plan = block.lines.first().expect("one line");
        let hidden: Vec<&str> = plan.hidden.iter().filter_map(|range| note.get(range.clone())).collect();
        assert_eq!(hidden, ["<div>", "</div>"], "{anchor} is the text it is");
        assert!(plan.has_text);
    }
    let note = "<div><a href=\"Notes/Other.md\">x</a></div>";
    let link = read(note);
    let plan = link.lines.first().expect("one line");
    let hidden: Vec<&str> = plan.hidden.iter().filter_map(|range| note.get(range.clone())).collect();
    assert_eq!(hidden.len(), 4, "both tags of the link are left out too: {hidden:?}");
    assert_eq!(plan.faces.len(), 1, "and its text has the look of a link");
}

#[test]
fn a_less_than_that_opens_no_tag_is_the_text_it_is() {
    let block = read("<div>\na < b\n</div>");
    let plan = block.plan(1).expect("the line with the sign");
    assert!(plan.hidden.is_empty(), "{:?}", plan.hidden);
    assert!(plan.has_text);
    assert!(block.supported, "a sign that opens no tag does not make the block its source");
}

#[test]
fn a_tag_is_read_from_its_sign_to_the_one_that_closes_it() {
    let tag = token("<a href=\"a>b\">x</a>").expect("a tag");
    assert_eq!((tag.name, tag.closing, tag.len), ("a", false, 14));
    assert_eq!(tag.href().as_deref(), Some("a>b"), "a quoted `>` closes no tag");
    let closing = token("</DIV>").expect("a closing tag");
    assert!(closing.closing);
    assert_eq!(closing.name, "DIV");
    assert!(token("a < b").is_none(), "the sign opens no tag");
    assert!(token("<3>").is_none(), "a digit names no tag");
    assert!(read("<hr/>").lines.first().is_some_and(|plan| plan.rule), "a tag closed with the slash is one tag");
}
