//! What the reader view and "Save page to vault" read out of a page.

use super::article::{Article, Block, quoted_note, read};

/// A paragraph long enough that a page of it is an article.
const LONG: &str = "First we walked along the river, then up through the wood where the path is not marked, and the \
    light came through the leaves in the way that makes a walk worth the morning it costs. Then we sat by the water, \
    ate what we had, and talked about nothing in particular for an hour.";

const PAGE: &str = r#"<!DOCTYPE html>
<html lang="en"><head>
<title>A walk in the hills | The Example</title>
<meta property="og:site_name" content="The Example">
<meta name="author" content="Jane Doe">
<meta property="article:published_time" content="2024-03-02T10:00:00Z">
</head><body>
<nav class="site-nav"><a href="/">Home</a><a href="/about">About us</a></nav>
<div class="sidebar"><a href="/elsewhere">Something beside the text</a></div>
<article class="post content">
<h1>A walk in the hills</h1>
<p>We started in the morning, before the sun had found the valley floor, and walked for hours.</p>
<h2>Lunch</h2>
<p>Bread and cheese at a stone wall, with a view over the river that made the walk worth it.</p>
<ul><li>Bread</li><li>Cheese</li></ul>
<blockquote>Keep walking.</blockquote>
<pre><code>cargo test</code></pre>
<figure><img src="/pictures/hill.png" alt="A hill"><figcaption>From above</figcaption></figure>
<p>More text, so that the article of this page is long enough to count as an article and not as a teaser.</p>
</article>
<footer>Copyright of nobody</footer>
</body></html>"#;

#[test]
fn reads_the_article_of_a_page() {
    let article = read(PAGE, "https://example.com/hills").expect("an article");
    assert_eq!(article.title, "A walk in the hills");
    assert_eq!(article.author.as_deref(), Some("Jane Doe"));
    assert_eq!(article.site.as_deref(), Some("The Example"));
    assert_eq!(article.published.as_deref(), Some("2024-03-02"));
    assert_eq!(article.url, "https://example.com/hills");
    let text = article.text();
    assert!(text.contains("Bread and cheese"), "{text}");
    assert!(text.contains("Keep walking."), "{text}");
    assert!(!text.contains("Copyright"), "what stands beside the article stays out: {text}");
    assert!(!text.contains("About us"), "{text}");
    assert!(!text.contains("Something beside the text"), "{text}");
}

#[test]
fn the_first_heading_that_repeats_the_title_is_let_out() {
    let article = read(PAGE, "https://example.com/hills").expect("an article");
    assert!(matches!(article.blocks.first(), Some(Block::Paragraph(_))), "{:?}", article.blocks.first());
    assert!(article.blocks.iter().any(|block| matches!(block, Block::Heading { level: 2, text } if text == "Lunch")));
}

#[test]
fn the_markdown_of_the_article() {
    let article = read(PAGE, "https://example.com/hills").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.starts_with("We started in the morning"), "{markdown}");
    assert!(markdown.contains("## Lunch"), "{markdown}");
    assert!(markdown.contains("- Bread\n- Cheese"), "{markdown}");
    assert!(markdown.contains("> Keep walking."), "{markdown}");
    assert!(markdown.contains("```\ncargo test\n```"), "{markdown}");
    assert!(markdown.contains("![A hill](https://example.com/pictures/hill.png)"), "{markdown}");
    assert!(!markdown.contains("# A walk in the hills"), "{markdown}");
}

#[test]
fn the_note_holds_its_properties_and_the_markdown() {
    let article = read(PAGE, "https://example.com/hills").expect("an article");
    let note = article.note("2024-03-05");
    let head = "---\ntitle: A walk in the hills\nsource: https://example.com/hills\nauthor: Jane Doe\n\
                published: 2024-03-02\ncreated: 2024-03-05\n---\n\n";
    assert!(note.starts_with(head), "{note}");
    assert!(note.contains("## Lunch"), "{note}");
}

#[test]
fn a_selection_keeps_the_properties_and_quotes_the_words() {
    let article = read(PAGE, "https://example.com/hills").expect("an article");
    let note = article.selection_note("We started in the morning.\nBread and cheese.", "2024-03-05");
    let head = "---\ntitle: A walk in the hills\nsource: https://example.com/hills\nauthor: Jane Doe\n\
                published: 2024-03-02\ncreated: 2024-03-05\n---\n\n";
    assert!(note.starts_with(head), "{note}");
    assert!(note.contains("> We started in the morning.\n> Bread and cheese.\n"), "{note}");
    assert!(!note.contains("## Lunch"), "{note}");
}

#[test]
fn a_property_with_a_colon_is_quoted() {
    let page = format!(
        "<html><head><title>Time: a note</title><meta name=\"author\" content='Ann &quot;A&quot; Bee'></head>\
         <body><article><p>{LONG}</p><p>{LONG}</p></article></body></html>"
    );
    let article = read(&page, "https://example.com/time").expect("an article");
    assert_eq!(article.title, "Time: a note");
    let note = article.note("2024-01-01");
    assert!(note.contains("title: \"Time: a note\""), "{note}");
    assert!(note.contains("author: \"Ann \\\"A\\\" Bee\""), "{note}");
}

#[test]
fn a_page_of_links_has_no_article() {
    let page = "<html><head><title>Links</title></head><body><ul>\
        <li><a href=\"/a\">A link with a few words</a></li>\
        <li><a href=\"/b\">Another link of the list</a></li>\
        <li><a href=\"/c\">And a third link beside them</a></li>\
        </ul></body></html>";
    assert!(read(page, "https://example.com/").is_none());
}

#[test]
fn a_page_with_little_text_has_no_article() {
    let page = "<html><head><title>Nothing</title></head><body><p>Just a little text.</p></body></html>";
    assert!(read(page, "https://example.com/").is_none());
}

#[test]
fn a_page_without_a_title_has_no_article() {
    let page = format!("<html><body><article><p>{LONG}</p></article></body></html>");
    assert!(read(&page, "https://example.com/").is_none());
}

#[test]
fn links_and_pictures_are_absolute_and_entities_read_plain() {
    let page = format!(
        "<html><head><title>Plain &amp; simple</title></head><body><article>\
        <p>{LONG} A <a href=\"/beside\">link</a> and a <a href=\"#here\">#</a> that goes nowhere.</p>\
        <p><img src=\"pictures/two.png\" alt=\"Second\"> and more words, so that the article passes the least \
        number of characters that counts as an article.</p></article></body></html>"
    );
    let article = read(&page, "https://example.com/a/page").expect("an article");
    assert_eq!(article.title, "Plain & simple");
    let markdown = article.markdown();
    assert!(markdown.contains("[link](https://example.com/beside)"), "{markdown}");
    assert!(!markdown.contains("#here"), "{markdown}");
    assert!(markdown.contains("![Second](https://example.com/a/pictures/two.png)"), "{markdown}");
}

#[test]
fn a_list_writes_its_items_and_their_depth() {
    let page = format!(
        "<html><head><title>Steps</title></head><body><article><p>{LONG}</p><p>{LONG}</p>\
        <ol><li>One</li><li>Two<ul><li>Under two</li></ul></li></ol></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.contains("1. One"), "{markdown}");
    assert!(markdown.contains("2. Two"), "{markdown}");
    assert!(markdown.contains("  - Under two"), "{markdown}");
}

#[test]
fn junk_inside_the_article_stays_out() {
    let page = format!(
        "<html><head><title>News</title></head><body><article><p>{LONG}</p>\
        <div class=\"newsletter\">Subscribe to our newsletter</div>\
        <p>And a last paragraph, so that the reading is not the only one of this article.</p></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    assert!(!article.text().contains("newsletter"), "{}", article.text());
    assert!(article.text().contains("And a last paragraph"), "{}", article.text());
}

#[test]
fn a_table_keeps_its_rows() {
    let page = format!(
        "<html><head><title>Numbers</title></head><body><article><p>{LONG}</p>\
        <table><tr><th>Day</th><th>Walk</th></tr><tr><td>Monday</td><td>5 km</td></tr>\
        </table></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.contains("| Day | Walk |"), "{markdown}");
    assert!(markdown.contains("| Monday | 5 km |"), "{markdown}");
}

#[test]
fn a_selection_of_a_page_without_an_article_keeps_its_title_and_address() {
    let note = quoted_note("A page", "https://example.com/page", "First line\n\nSecond line\n", "2025-03-01");
    assert!(note.starts_with("---\ntitle: A page\nsource: https://example.com/page\ncreated: 2025-03-01\n---\n\n> First line\n\n> Second line\n"), "{note}");
}

#[test]
fn a_page_without_a_title_is_saved_under_its_address() {
    let note = quoted_note("", "https://example.com/page", "Words", "2025-03-01");
    assert!(note.contains("title: https://example.com/page"), "{note}");
}

#[test]
fn the_white_space_of_the_page_stays_where_the_page_has_it() {
    let page = format!(
        "<html><head><title>Space</title></head><body><article><p>{LONG} This is <b>bold</b>, then \
         un<i>believ</i>able, and a <code>word</code> too.</p><p>{LONG}</p></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.contains("This is **bold**, then"), "{markdown}");
    assert!(markdown.contains("un*believ*able"), "{markdown}");
    assert!(markdown.contains("a `word` too"), "{markdown}");
    assert!(!markdown.contains("** ,"), "{markdown}");
}

#[test]
fn what_markdown_would_read_as_markup_is_escaped() {
    let page = format!(
        "<html><head><title>Markup</title></head><body><article><p>{LONG}</p>\
        <p>- not a list, *not emphasis*, _not italic_, `not code`, &lt;not a tag> and $5 for a #hash</p>\
        <p># not a heading</p></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.contains("\\- not a list"), "{markdown}");
    assert!(markdown.contains("\\*not emphasis\\*"), "{markdown}");
    assert!(markdown.contains("\\_not italic\\_"), "{markdown}");
    assert!(markdown.contains("\\`not code\\`"), "{markdown}");
    assert!(markdown.contains("\\<not a tag>"), "{markdown}");
    assert!(markdown.contains("\\$5 for a #hash"), "{markdown}");
    assert!(markdown.contains("\\# not a heading"), "{markdown}");
}

#[test]
fn a_break_of_the_page_stays_a_break_and_the_marks_keep_their_meaning() {
    let page = format!(
        "<html><head><title>Marks</title></head><body><article><p>{LONG}</p>\
        <p>First line<br>Second line, some <del>gone</del>, a <mark>marked</mark> word, x<sup>2</sup> and \
        H<sub>2</sub>O.</p></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.contains("First line  \nSecond line"), "{markdown}");
    assert!(markdown.contains("~~gone~~"), "{markdown}");
    assert!(markdown.contains("==marked=="), "{markdown}");
    assert!(markdown.contains("x<sup>2</sup>"), "{markdown}");
    assert!(markdown.contains("H<sub>2</sub>O"), "{markdown}");
}

#[test]
fn a_pipe_in_a_table_cell_stays_in_its_cell() {
    let page = format!(
        "<html><head><title>Cells</title></head><body><article><p>{LONG}</p>\
        <table><tr><th>A</th><th>B</th></tr><tr><td>a | b</td><td>c</td></tr></table></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.contains("| a \\| b | c |"), "{markdown}");
}

#[test]
fn a_code_block_keeps_its_language_and_a_fence_of_its_own() {
    let page = format!(
        "<html><head><title>Code</title></head><body><article><p>{LONG}</p>\
        <pre><code class=\"language-rust\">fn main() {{}}</code></pre>\
        <pre><code>a line\n```\nanother line</code></pre></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.contains("```rust\nfn main() {}\n```"), "{markdown}");
    assert!(markdown.contains("````\na line\n```\nanother line\n````"), "{markdown}");
}

#[test]
fn a_quotation_keeps_the_blocks_it_holds() {
    let page = format!(
        "<html><head><title>Quoted</title></head><body><article><p>{LONG}</p>\
        <blockquote><p>First words</p><ul><li>One</li><li>Two</li></ul></blockquote></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.contains("> First words\n>\n> - One\n> - Two"), "{markdown}");
}

#[test]
fn a_row_of_a_table_is_filled_up_or_cut_to_the_head() {
    let page = format!(
        "<html><head><title>Rows</title></head><body><article><p>{LONG}</p>\
        <table><tr><th>A</th><th>B</th></tr><tr><td>short</td></tr>\
        <tr><td>one</td><td>two</td><td>three</td></tr></table></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.contains("| short |  |"), "{markdown}");
    assert!(markdown.contains("| one | two |"), "{markdown}");
    assert!(!markdown.contains("three"), "{markdown}");
}

#[test]
fn the_words_of_a_link_or_a_picture_hold_their_brackets() {
    let page = format!(
        "<html><head><title>Brackets</title></head><body><article><p>{LONG}</p>\
        <p>See <a href=\"/a b(c)\">the words</a> and <img src=\"/p.png\" alt=\"a [b]\">.</p></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.contains("[the words](https://example.com/a%20b%28c%29)"), "{markdown}");
    assert!(markdown.contains("![a \\[b\\]](https://example.com/p.png)"), "{markdown}");
}

#[test]
fn a_picture_is_read_from_the_set_of_sizes_or_from_its_own_bytes() {
    let page = format!(
        "<html><head><title>Pictures</title></head><body><article><p>{LONG}</p>\
        <p><img srcset=\"/small.png 200w, /big.png 900w\" alt=\"Pick\"></p>\
        <p><img src=\"data:image/png;base64,AAAA\" alt=\"Inline\"></p></article></body></html>"
    );
    let article = read(&page, "https://example.com/").expect("an article");
    let markdown = article.markdown();
    assert!(markdown.contains("![Pick](https://example.com/big.png)"), "{markdown}");
    assert!(markdown.contains("![Inline](data:image/png;base64,AAAA)"), "{markdown}");
}

#[test]
fn the_reader_view_shows_the_title_and_who_wrote_it_above_the_markdown() {
    let page = format!(
        "<html><head><title>A Day in the Hills | Example</title>\
        <meta property=\"og:site_name\" content=\"Example\">\
        <meta name=\"author\" content=\"Ada\">\
        <meta property=\"article:published_time\" content=\"2025-03-01T10:00:00Z\"></head>\
        <body><article><h1>A Day in the Hills</h1><p>{LONG}</p></article></body></html>"
    );
    let article = read(&page, "https://example.com/hills").expect("an article");
    let text = article.reader_markdown();
    assert!(text.starts_with("# A Day in the Hills\n\n*Ada · Example · 2025-03-01*\n"), "{text}");
    assert!(text.contains(LONG), "{text}");
}

#[test]
fn a_title_of_markup_stays_a_title_in_the_reader_view() {
    let article = Article {
        title: "Star *wars* [draft]".to_owned(),
        author: None,
        site: None,
        published: None,
        url: "https://example.com/".to_owned(),
        blocks: vec![Block::Paragraph(LONG.to_owned())],
    };
    let text = article.reader_markdown();
    assert!(text.starts_with("# Star \\*wars\\* \\[draft\\]\n"), "{text}");
}
