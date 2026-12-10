//! The note editor in a window: `cargo run -p olivin-editor --example editor -- [seconds]`.
//!
//! Prints every editor event to stderr and quits by itself. It does not take
//! focus from the user.

use std::time::Duration;

use gpui::{
    App, Application, Bounds, Context, Entity, IntoElement, Render, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};
use olivin_editor::{Editor, EditorEvent, init};

/// The first lines show every element the editor draws: front matter, headings
/// of both forms, strong, emphasis, strikethrough, highlight, escape, entity,
/// math, comment, footnote and its definition, a block id, a rule, a table,
/// code, a fenced block, a quote, list markers, links, a tag, and the markup
/// characters themselves.
fn head() -> &'static str {
    "---
title: Every style
tags: [demo]
---

# Links in the editor

A paragraph with **strong text**, *emphasis*, ~~struck out text~~, `inline code`, an [[Note]] link, a
[markdown link](docs/note.md) and a #tag. The characters that mark the markup are drawn muted.

A ==highlighted== word, an escape like \\*not emphasis\\*, an entity such as &amp;, inline math like
$a^2 + b^2$, a comment %%that the note does not show%%, a footnote reference[^1] and a block id. ^a-block-id

> A quote line that is long enough to wrap over the few lines that follow it, so a quote
> looks like a quote and not like a paragraph.

- a list item with a [[Note]]
- a second item, this one a `[[code]]` span that is not a link
- [x] a task that is done

| a | b |
| - | - |
| 1 | 2 |

---

A setext heading
================

[^1]: The footnote itself, with its marker drawn as a number.

```rust
// A fenced block: nothing inside it is styled again.
let a = [[not a link]] and [not a link](either.md);
```

## About 200 lines more

"
}

/// About 200 lines: headings, long paragraphs, every kind of link, non-Latin
/// text and an emoji.
fn note() -> String {
    let mut text = String::from(head());
    text.push_str("## Section 1\n\n");
    for index in 2..=12 {
        text.push_str(&format!("## Section {index}\n\n"));
        text.push_str(&format!(
            "The editor draws [[Note {index}]] in the accent colour, and a link can point at a heading such as \
             [[Note {index}#Details]] or carry its own text like [[Note {index}|a better name]]. An embed, \
             ![[image-{index}.png]], is a link too. Markdown links work as well: [the docs](docs/note-{index}.md), \
             [a heading](note-{index}.md#Details) and [an angle one](<folder/note {index}.md> \"title\"). \
             That was a long paragraph, long enough to wrap over a few lines and to show where the column of a \
             run of up and down moves goes.\n\n"
        ));
        text.push_str(
            "A paragraph in other scripts: 日本語のテキストはここにあります。 Ελληνικά κείμενα ζουν κι εδώ, und \
             Deutsch mit Umlauten: äöü ß. An emoji in the middle 😀 and one at the end 🙂.\n\n",
        );
        text.push_str("- a list item that links to [[Note {index}]]\n");
        text.push_str("- a second item, this one a `[[code]]` inline code span that is not a link\n");
        text.push_str(&format!("- a third item with [a relative link](../notes/{index}.md)\n\n"));
        text.push_str(&format!(
            "A short line.\n\nAnd the same paragraph again, with a link at its very start: [[Note {index}]] \
             is what it points at.\n\n"
        ));
    }
    text.push_str("```\n[[not a link]] and [not a link](either.md)\n```\n");
    text.push_str("\nThe end.\n");
    text
}

/// The window: a one-line filter field above the note.
struct Demo {
    input: Entity<Editor>,
    editor: Entity<Editor>,
}

impl Render for Demo {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .size_full()
            .p_2()
            .child(div().flex_none().h(px(40.)).child(self.input.clone()))
            .child(div().flex_1().child(self.editor.clone()))
    }
}

fn main() {
    let seconds: u64 = std::env::args().nth(1).and_then(|arg| arg.parse().ok()).unwrap_or(5);

    Application::new().run(move |cx: &mut App| {
        olivin_ui::init(cx);
        init(cx);
        let text = note();
        eprintln!("editor example: {} lines, {seconds} s", text.lines().count());

        // The example closes itself; the user keeps working in their own window.
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            let _ = cx.update(|app| app.quit());
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(700.), px(500.)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("Olivine editor".into()), ..Default::default() }),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |_, cx| {
            let input = cx.new(|cx| Editor::single_line(String::new(), "Filter notes…", cx));
            let editor = cx.new(|cx| Editor::new(text, cx));
            cx.subscribe(&input, |_, event: &EditorEvent, _| eprintln!("input event: {event:?}")).detach();
            cx.subscribe(&editor, |_, event: &EditorEvent, _| eprintln!("editor event: {event:?}")).detach();
            cx.new(|_| Demo { input, editor })
        });
        if let Err(error) = opened {
            eprintln!("editor example: cannot open the window: {error}");
            cx.quit();
        }
    });
}
