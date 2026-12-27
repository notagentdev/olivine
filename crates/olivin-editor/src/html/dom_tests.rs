//! The tree a block of HTML is read into: tags that are never closed, closed twice or closed
//! out of order, the elements that end each other, entities, and what is dropped.

use super::*;

fn names(nodes: &[Node]) -> Vec<&str> {
    nodes
        .iter()
        .map(|node| match node {
            Node::Element(element) => element.name.as_str(),
            Node::Text(_) => "#text",
        })
        .collect()
}

fn element(node: &Node) -> &Element {
    match node {
        Node::Element(element) => element,
        Node::Text(text) => panic!("text {text}"),
    }
}

#[test]
fn a_tag_that_is_never_closed_ends_where_the_block_ends() {
    let tree = parse("<div><span>x");
    let div = element(&tree[0]);
    assert_eq!(names(&div.children), ["span"]);
    assert_eq!(text(&tree), "x");
}

#[test]
fn a_closing_tag_without_an_open_one_is_left_out_and_a_tag_closed_twice_is_closed_once() {
    let tree = parse("a</b>b<b>x</b></b>y</div>");
    assert_eq!(text(&tree), "abxy");
    assert_eq!(names(&tree), ["#text", "#text", "b", "#text"]);
}

#[test]
fn a_closing_tag_closes_what_is_open_inside_it() {
    let tree = parse("<div><b><i>x</div>y");
    assert_eq!(names(&tree), ["div", "#text"]);
    let div = element(&tree[0]);
    assert_eq!(names(&div.children), ["b"]);
    assert_eq!(text(&tree), "xy");
}

#[test]
fn a_list_item_a_paragraph_and_a_cell_end_the_one_before_them() {
    let tree = parse("<ul><li>a<li>b<li>c</ul>");
    assert_eq!(element(&tree[0]).children.len(), 3);
    let tree = parse("<p>one<p>two<div>three</div>");
    assert_eq!(names(&tree), ["p", "p", "div"]);
    let tree = parse("<table><tr><td>a<td>b<tr><td>c</table>");
    let table = element(&tree[0]);
    let rows: Vec<_> = table.children.iter().map(element).collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].children.len(), 2);
    assert_eq!(rows[1].children.len(), 1);
    let tree = parse("<dl><dt>a<dd>b<dt>c<dd>d</dl>");
    assert_eq!(element(&tree[0]).children.len(), 4);
}

#[test]
fn a_nested_list_item_does_not_end_the_item_of_the_outer_list() {
    let tree = parse("<ul><li>a<ul><li>b<li>c</ul><li>d</ul>");
    let outer = element(&tree[0]);
    assert_eq!(outer.children.len(), 2);
    let first = element(&outer.children[0]);
    assert_eq!(names(&first.children), ["#text", "ul"]);
    assert_eq!(element(&first.children[1]).children.len(), 2);
}

#[test]
fn tables_nest_and_a_row_group_ends_the_one_before_it() {
    let tree = parse("<table><thead><tr><th>h<tbody><tr><td><table><tr><td>in</table><tfoot><tr><td>f</table>");
    let table = element(&tree[0]);
    assert_eq!(names(&table.children), ["thead", "tbody", "tfoot"]);
    assert_eq!(text(&tree), "hinf");
}

#[test]
fn script_and_style_are_dropped_with_their_content() {
    let tree = parse("<p>a</p><script>alert(\"<b>x</b>\")</script><style>p { color: red }</style><p>b</p>");
    assert_eq!(names(&tree), ["p", "p"]);
    assert_eq!(text(&tree), "ab");
    // Never closed: everything after it goes too.
    assert_eq!(text(&parse("a<script>b")), "a");
    assert_eq!(text(&parse("a<SCRIPT>b</SCRIPT>c")), "ac");
}

#[test]
fn void_elements_and_self_closing_tags_hold_nothing() {
    let tree = parse("a<br>b<br/>c<img src=x.png>d<hr>e<div/>f");
    assert_eq!(names(&tree), ["#text", "br", "#text", "br", "#text", "img", "#text", "hr", "#text", "div", "#text"]);
}

#[test]
fn comments_and_declarations_are_left_out() {
    assert_eq!(text(&parse("a<!-- <b>x</b> -->b<!DOCTYPE html>c")), "abc");
    assert_eq!(text(&parse("a<!-- never closed")), "a");
}

#[test]
fn entities_are_decoded_and_a_lone_ampersand_stays() {
    assert_eq!(decode("&amp; &lt;b&gt; &auml;&#246;&#xFC; &unknown; AT&T"), "& <b> äöü &unknown; AT&T");
    assert_eq!(decode("&#x1F600; &#0;"), "😀 \u{fffd}");
}

#[test]
fn attributes_keep_their_values_in_any_casing_of_their_names() {
    let tree = parse("<TD ColSpan=\"2\" ALIGN='right' hidden>x</TD>");
    let cell = element(&tree[0]);
    assert_eq!(cell.name, "td");
    assert_eq!(cell.get("colspan"), Some("2"));
    assert_eq!(cell.get("align"), Some("right"));
    assert!(cell.get("hidden").is_some());
}

#[test]
fn umlauts_and_japanese_text_pass_through() {
    assert_eq!(text(&parse("<p>Größe 日本語 &amp; ü</p>")), "Größe 日本語 & ü");
}

#[test]
fn a_less_than_sign_that_starts_no_tag_is_text() {
    assert_eq!(text(&parse("1 < 2 and <3 <div")), "1 < 2 and <3 <div");
}

#[test]
fn elements_past_the_deepest_level_stand_beside_each_other_with_all_their_text() {
    let tree = parse(&"<b>x".repeat(20_000));
    assert_eq!(text(&tree).len(), 20_000);
    let mut depth = 0;
    let mut level = &tree;
    while let Some(Node::Element(inner)) = level.iter().find(|node| matches!(node, Node::Element(_))) {
        depth += 1;
        level = &inner.children;
    }
    assert_eq!(depth, DEEPEST);
}

#[test]
fn d1fix_every_named_entity_gives_its_sign() {
    assert_eq!(decode("&alpha; &le; &infin; &ntilde; &frac12; &nbsp;&amp;"), "α ≤ ∞ ñ ½ \u{a0}&");
    assert_eq!(decode("&CounterClockwiseContourIntegral;&Tab;&nosuchname; a & b;"), "∳\t&nosuchname; a & b;");
}
