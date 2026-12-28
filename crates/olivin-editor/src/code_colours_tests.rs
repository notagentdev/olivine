//! Syntax colours through the same buffer, shape, and input paths as a note.

use std::time::Instant;

use gpui::{AnyView, Entity, Hsla, Keystroke, Rgba, TestAppContext, VisualTestContext, point, px, size};
use olivin_ui::{ThemeMode, set_theme_mode, theme};

use crate::{Editor, Mode, init, inline};

const RUST: &str = "fn main() {\n    let x = \"a\"; // c\n    let number: u32 = 42;\n}";

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(init);
    // add_window_view would also drain the loader before the first paint.
    let window = cx.add_window(|_, cx| Editor::new(source.to_owned(), cx));
    let view = window.root(cx).unwrap();
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    cx.simulate_resize(size(px(800.), px(600.)));
    let focus = view.read_with(cx, |editor, _| editor.focus_handle.clone());
    cx.update(|window, _| window.focus(&focus));
    paint(&view, cx);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(view.clone()));
}

fn ready(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    paint(view, cx);
    assert!(view.read_with(cx, |editor, _| editor.state.borrow().code.load_time().is_some()));
    settle(view, cx);
}

fn settle(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    paint(view, cx);
}

fn go(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
    view.update(cx, |editor, cx| editor.move_to(offset, cx));
    paint(view, cx);
}

fn input(view: &Entity<Editor>, cx: &mut VisualTestContext, key: &str) {
    // Unlike simulate_input, only perform the main-thread work.
    cx.update(|window, cx| window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx));
    paint(view, cx);
}

fn count(view: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |editor, _| editor.state.borrow().code.highlights)
}

/// A line of a block whose language is not known, or of a block without one:
/// drawn in the code-block colour of the theme.
fn plain(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize) {
    view.read_with(cx, |editor, cx| {
        assert_eq!(editor.layout.borrow().run_colours(index).unwrap(), [theme(cx).markdown.code_block]);
    });
}

/// A theme colour as the drawn run carries it: the 8 bits a channel keeps.
fn drawn(colour: Hsla) -> Hsla {
    gpui::rgb(u32::from(Rgba::from(colour)) >> 8).into()
}

/// The run containing a token, not just some run on the same line.
fn colour(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize, token: &str) -> Hsla {
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        let source = editor.text().split('\n').nth(index).unwrap();
        let at = source.find(token).unwrap();
        let runs = inline::runs(layout.faces(index), source.len());
        let colours = layout.run_colours(index).unwrap();
        assert_eq!(runs.len(), colours.len());
        let (run, (range, face)) = runs.iter().enumerate().find(|(_, (range, _))| range.contains(&at)).unwrap();
        assert!(face.mono && !face.bold && !face.italic);
        assert!(range.end >= at + token.len(), "token split: {token}");
        *colours.get(run).unwrap()
    })
}

#[gpui::test]
fn rust_runs_use_each_theme_in_all_modes(cx: &mut TestAppContext) {
    let (view, cx) = open(&format!("```rust\n{RUST}\n```"), cx);
    ready(&view, cx);
    for variant in [ThemeMode::Dark, ThemeMode::Light] {
        cx.update(|_, cx| set_theme_mode(variant, cx));
        for mode in [Mode::LivePreview, Mode::Source, Mode::Reading] {
            view.update(cx, |editor, cx| editor.set_mode(mode, cx));
            paint(&view, cx);
            let colours = view.read_with(cx, |_, cx| {
                let theme = theme(cx);
                [
                    theme.syntax.keyword,
                    theme.syntax.function,
                    theme.syntax.string,
                    theme.syntax.number,
                    theme.syntax.type_name,
                    theme.syntax.comment,
                    theme.syntax.operator,
                    theme.syntax.punctuation,
                    theme.text,
                ]
            });
            let [keyword, function, text, number, type_name, comment, operator, punctuation, body] = colours;
            for (row, token, want) in [
                (1, "fn", keyword),
                (1, "main", function),
                (2, "let", keyword),
                (2, "\"a\"", text),
                (2, "// c", comment),
                (3, "number", body),
                (3, "u32", type_name),
                (3, "42", number),
                (3, "=", operator),
                (3, ";", punctuation),
            ] {
                assert_eq!(colour(&view, cx, row, token), drawn(want), "{token}");
            }
        }
    }
    assert_eq!(count(&view, cx), 1);
}

#[gpui::test]
fn named_fences_and_aliases_only(cx: &mut TestAppContext) {
    let (view, cx) = open("```rs\nfn main() {}\n```", cx);
    ready(&view, cx);
    for name in ["rs", "Rust", "RUST", ""] {
        view.update(cx, |editor, cx| editor.set_text(format!("```{name}\nfn main() {{}}\n```"), cx));
        paint(&view, cx);
        settle(&view, cx);
        if name.is_empty() {
            plain(&view, cx, 1);
        } else {
            let keyword = view.read_with(cx, |_, cx| theme(cx).syntax.keyword);
            assert_eq!(colour(&view, cx, 1, "fn"), drawn(keyword), "{name}");
        }
    }
    view.update(cx, |editor, cx| editor.set_text("```nonsense\nfn main() {}\n```\n\n    fn main() {}".into(), cx));
    paint(&view, cx);
    plain(&view, cx, 1);
    plain(&view, cx, 4);
    assert_eq!(count(&view, cx), 0);
}

#[gpui::test]
fn json_python_and_shell_are_coloured(cx: &mut TestAppContext) {
    let (view, cx) =
        open("```json\n{\"key\": \"value\"}\n```\n\n~~~Python\nprint('hello')\n~~~\n\n```shell\n# a comment\n```", cx);
    ready(&view, cx);
    let (text, property, comment) =
        view.read_with(cx, |_, cx| (theme(cx).syntax.string, theme(cx).syntax.variable, theme(cx).syntax.comment));
    assert_eq!(colour(&view, cx, 1, "key"), drawn(property));
    assert_eq!(colour(&view, cx, 1, "\"value\""), drawn(text));
    assert_eq!(colour(&view, cx, 5, "'hello'"), drawn(text));
    assert_eq!(colour(&view, cx, 9, "# a comment"), drawn(comment));
}

#[gpui::test]
fn typing_recolours_only_the_edited_block(cx: &mut TestAppContext) {
    let text = "Before\n\n```rs\nlet value = rest;\n```\n\n```rs\nfn untouched() {}\n```\n\nAfter";
    let (view, cx) = open(text, cx);
    ready(&view, cx);
    let (body, string, function) = view.read_with(cx, |_, cx| {
        let theme = theme(cx);
        (theme.text, theme.syntax.string, theme.syntax.function)
    });
    assert_eq!(colour(&view, cx, 3, "rest"), body);
    assert_eq!(count(&view, cx), 2);
    for _ in 0..20 {
        paint(&view, cx);
    }
    go(&view, cx, text.len());
    input(&view, cx, "x");
    go(&view, cx, 1);
    input(&view, cx, "é");
    assert_eq!(count(&view, cx), 2);
    go(&view, cx, text.find("rest").unwrap() + 'é'.len_utf8());
    input(&view, cx, "\"");
    assert_eq!(count(&view, cx), 3);
    assert_eq!(colour(&view, cx, 7, "untouched"), drawn(function));
    settle(&view, cx);
    assert_eq!(count(&view, cx), 3);
    assert_eq!(colour(&view, cx, 3, "\"rest;"), drawn(string));
}

#[gpui::test]
fn rapid_edits_keep_other_rows_and_only_apply_the_last_snapshot(cx: &mut TestAppContext) {
    let source = "Before\n\n```rs\nfn main() {}\nlet value = rest;\n// tail\n```";
    let (view, cx) = open(source, cx);
    ready(&view, cx);
    let (function, comment) = view.read_with(cx, |_, cx| (theme(cx).syntax.function, theme(cx).syntax.comment));
    go(&view, cx, source.find("rest").unwrap());
    input(&view, cx, "\"");
    assert_eq!(count(&view, cx), 2);
    assert_eq!(colour(&view, cx, 3, "main"), drawn(function));
    input(&view, cx, "backspace");
    input(&view, cx, "/");
    input(&view, cx, "/");
    go(&view, cx, 1);
    input(&view, cx, "é");
    assert_eq!(count(&view, cx), 2, "only one job per block can run at a time");
    assert_eq!(colour(&view, cx, 3, "main"), drawn(function));
    plain(&view, cx, 4);
    assert_eq!(colour(&view, cx, 5, "// tail"), drawn(comment));

    let notices = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = notices.clone();
    cx.update(|_, cx| cx.observe(&view, move |_, _| seen.set(seen.get() + 1)).detach());
    settle(&view, cx);
    assert_eq!(count(&view, cx), 3, "the latest edited snapshot starts one follow-up job");
    assert_eq!(notices.get(), 1, "the stale snapshot does not request a repaint");
    assert_eq!(colour(&view, cx, 4, "//rest;"), drawn(comment));
}

#[gpui::test]
fn colours_a_block_of_more_than_five_thousand_lines(cx: &mut TestAppContext) {
    let (view, cx) = open(&format!("```rust\n{}```", "fn main() {}\n".repeat(5_001)), cx);
    ready(&view, cx);
    assert_eq!(count(&view, cx), 1);
    view.read_with(cx, |editor, cx| {
        assert_ne!(editor.layout.borrow().run_colours(1).unwrap(), [theme(cx).text]);
    });
}

#[gpui::test]
fn background_load_notifies_and_preserves_caret_selection_and_copy(cx: &mut TestAppContext) {
    let text = "```rs\nlet name = \"é\";\n```";
    let (view, cx) = open(text, cx);
    plain(&view, cx, 1);
    assert_eq!(count(&view, cx), 0);
    let at = text.find("é").unwrap();
    go(&view, cx, at);
    let selection_and_copy = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            for key in ["shift-right", "secondary-c"] {
                window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
            }
        });
        paint(&view, cx);
        view.read_with(cx, |editor, cx| {
            let cursor = editor.cursor();
            let point = editor.layout.borrow().caret(cursor);
            let copied = cx.read_from_clipboard().and_then(|item| item.text()).unwrap();
            (editor.text().to_owned(), cursor, editor.selection(), point, copied)
        })
    };
    let before = selection_and_copy(cx);
    assert_eq!(before.0, text);
    assert_eq!(before.1, at + 2);
    assert_eq!(before.2, at..at + 2);
    assert_eq!(before.4, "é");
    let notices = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = notices.clone();
    cx.update(|_, cx| cx.observe(&view, move |_, _| seen.set(seen.get() + 1)).detach());
    ready(&view, cx);
    assert_eq!(notices.get(), 2, "the loader and first colours each request one repaint without input");
    assert_eq!(view.read_with(cx, |editor, _| (editor.cursor(), editor.selection())), (before.1, before.2.clone()));
    let string = view.read_with(cx, |_, cx| theme(cx).syntax.string);
    assert_eq!(colour(&view, cx, 1, "\"é\""), drawn(string));
    go(&view, cx, at);
    assert_eq!(selection_and_copy(cx), before);
}

#[gpui::test]
#[ignore = "a benchmark, not a test"]
fn colours_in_a_thousand_line_rust_block(cx: &mut TestAppContext) {
    let row = "    let x: u32 = 42; // comment\n";
    let note = format!("```rust\n{}```\n\nParagraph", row.repeat(1_000));
    let start = Instant::now();
    let (view, cx) = open(&note, cx);
    let first = start.elapsed();
    let start = Instant::now();
    ready(&view, cx);
    let first_coloured = start.elapsed();
    let load = view.read_with(cx, |editor, _| editor.state.borrow().code.load_time().unwrap());
    let mut inside = Vec::new();
    let mut outside = Vec::new();
    let mut recolour = Vec::new();
    for _ in 0..5 {
        go(&view, cx, "```rust\n".len() + row.len() * 500 + "    let ".len());
        let start = Instant::now();
        input(&view, cx, "a");
        inside.push(start.elapsed());
        settle(&view, cx);
        recolour.push(start.elapsed());
        let end = view.read_with(cx, |editor, _| editor.text().len());
        go(&view, cx, end);
        let start = Instant::now();
        input(&view, cx, "b");
        outside.push(start.elapsed());
    }
    let start = Instant::now();
    paint(&view, cx);
    let unchanged = start.elapsed();
    inside.sort_unstable();
    outside.sort_unstable();
    recolour.sort_unstable();
    println!(
        "editor: 1,000 Rust lines: load {load:?}, first frame {first:?}, ready + first coloured frame {first_coloured:?}, median inside key + paint {:?}, outside key + paint {:?}, inside key to colours {:?}, unchanged frame {unchanged:?}",
        inside[2], outside[2], recolour[2],
    );
    assert_eq!(count(&view, cx), 6);
}

#[gpui::test]
fn a_theme_file_colours_the_code_and_a_change_costs_no_grammar(cx: &mut TestAppContext) {
    let (view, cx) = open("```rust\nlet x = \"a\";\n```", cx);
    ready(&view, cx);
    let folder = std::env::temp_dir().join(format!(
        "olivin-code-{}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos())
    ));
    std::fs::create_dir_all(&folder).expect("temporary folder");
    std::fs::write(
        folder.join("mine.json"),
        r##"{
            "name": "Mine",
            "vars": {},
            "colors": { "text": "", "muted": "#999999", "dim": "#777777", "accent": "#8888FF",
                "error": "#D80000", "warning": "#FFD800", "success": "#00D800",
                "syntaxString": "#123456" },
            "export": { "pageBg": "#18242C", "cardBg": "#18242C", "infoBg": "#18242C" }
        }"##,
    )
    .expect("theme file");
    let catalog = olivin_ui::ThemeCatalog::load(&folder);
    std::fs::remove_dir_all(&folder).expect("remove temporary themes");
    cx.update(|_, cx| cx.set_global(catalog));
    cx.update(|_, cx| set_theme_mode(ThemeMode::Named("mine".into()), cx));
    paint(&view, cx);
    assert_eq!(colour(&view, cx, 1, "\"a\""), drawn(gpui::rgb(0x123456).into()));
    let reads = count(&view, cx);
    cx.update(|_, cx| set_theme_mode(ThemeMode::Dark, cx));
    paint(&view, cx);
    let string = view.read_with(cx, |_, cx| theme(cx).syntax.string);
    assert_eq!(colour(&view, cx, 1, "\"a\""), drawn(string));
    assert_eq!(count(&view, cx), reads, "a new theme colours the rows it has");
}
