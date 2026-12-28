//! Emphasis, as deep as the marks allow. `styles` walks a note line by line and lets emphasis hold
//! emphasis; these tests pin down that every level of it is styled, whatever the text puts around
//! it: a dozen marks that pair one inside the next, a mark whose pair the grammar refuses, and
//! characters wider than one byte.

use super::{Style, StyleRun, parse, styles};

/// The runs of a note as `(start, end, style)`, in the order `styles` sorts them.
fn runs(text: &str) -> Vec<(usize, usize, Style)> {
    styles(text).into_iter().map(|run| (run.range.start, run.range.end, run.style)).collect()
}

/// The ranges of a note that carry `style`, in the order `styles` sorts them.
fn spans(text: &str, style: Style) -> Vec<(usize, usize)> {
    styles(text).into_iter().filter(|run| run.style == style).map(|run| (run.range.start, run.range.end)).collect()
}

/// The stretch each run covers, from the note itself: a reader of the note slices it this way.
fn covered<'a>(text: &'a str, run: &StyleRun) -> &'a str {
    text.get(run.range.clone()).unwrap_or_default()
}

#[test]
fn emphasis_nests_as_far_as_the_marks_go() {
    // This example mixes all five delimiter forms in the same paragraph.
    let text = "*a __b _c **d ~~e~~ d** c_ b__ a*";

    let styled = runs(text);
    assert_eq!(
        styled,
        [
            (0, 33, Style::Emphasis),
            (0, 1, Style::Markup),
            (3, 30, Style::Strong),
            (3, 5, Style::Markup),
            (7, 26, Style::Emphasis),
            (7, 8, Style::Markup),
            (10, 23, Style::Strong),
            (10, 12, Style::Markup),
            (14, 19, Style::Strikethrough),
            (14, 16, Style::Markup),
            (17, 19, Style::Markup),
            (21, 23, Style::Markup),
            (25, 26, Style::Markup),
            (28, 30, Style::Markup),
            (32, 33, Style::Markup),
        ]
    );

    // Each level lies inside the one before it, and the word at the middle is inside them all.
    let levels = [(0usize, 33usize), (3, 30), (7, 26), (10, 23), (14, 19)];
    for pair in levels.windows(2) {
        let (outer, inner) = match pair {
            [outer, inner] => (*outer, *inner),
            _ => panic!("a window of two levels"),
        };
        assert!(outer.0 <= inner.0 && inner.1 <= outer.1, "{outer:?} does not hold {inner:?}");
    }
    assert_eq!(text.get(16..17), Some("e"));
}

#[test]
fn twelve_underscores_nest_twelve_pairs_deep() {
    // Twelve `_` open, a word sits in the middle, twelve `_` close. Every opening mark has a
    // closing mark of its own, so the note nests twelve pairs: each level is styled, from the
    // outermost to the innermost, and no closer is left without its opener.
    let text = format!("{}core{}", "_a ".repeat(12), " b_".repeat(12));
    assert_eq!(text.len(), 76);
    let emphasis_pairs = spans(&text, Style::Emphasis);

    assert_eq!(
        emphasis_pairs,
        [
            (0, 76),
            (3, 73),
            (6, 70),
            (9, 67),
            (12, 64),
            (15, 61),
            (18, 58),
            (21, 55),
            (24, 52),
            (27, 49),
            (30, 46),
            (33, 43),
        ]
    );

    // The marks themselves, opening and closing: one byte each, twice twelve of them.
    assert_eq!(
        spans(&text, Style::Markup),
        [
            (0, 1),
            (3, 4),
            (6, 7),
            (9, 10),
            (12, 13),
            (15, 16),
            (18, 19),
            (21, 22),
            (24, 25),
            (27, 28),
            (30, 31),
            (33, 34),
            (42, 43),
            (45, 46),
            (48, 49),
            (51, 52),
            (54, 55),
            (57, 58),
            (60, 61),
            (63, 64),
            (66, 67),
            (69, 70),
            (72, 73),
            (75, 76),
        ]
    );

    assert_eq!(text.get(33..43), Some("_a core b_"));
    // Every level lies inside the one before it, from twelve marks down to one.
    for pair in emphasis_pairs.windows(2) {
        if let [outer, inner] = pair {
            assert!(outer.0 < inner.0 && inner.1 < outer.1, "{outer:?} does not hold {inner:?}");
        }
    }
}

#[test]
fn the_depth_of_the_marks_is_the_only_limit() {
    // No count of levels is special: forty pairs nest as the twelve above do. A fixed depth would
    // stop part way here and style a flat stretch instead.
    let text = format!("{}core{}", "_a ".repeat(40), " b_".repeat(40));
    let emphasis = spans(&text, Style::Emphasis);

    assert_eq!(emphasis.len(), 40);
    let mut wanted: Vec<(usize, usize)> = (0..40).map(|level| (level * 3, text.len() - level * 3)).collect();
    wanted.sort_unstable();
    assert_eq!(emphasis, wanted);
    assert!(covered(&text, &styles(&text)[0]).contains("core"));
}

#[test]
fn strong_underscores_nest_as_deeply_as_they_run() {
    // The same note with `__`: one more mark of every pair, and the pairs nest just as far.
    let text = format!("{}core{}", "__a ".repeat(12), " b__".repeat(12));
    assert_eq!(text.len(), 100);

    assert_eq!(
        spans(&text, Style::Strong),
        [
            (0, 100),
            (4, 96),
            (8, 92),
            (12, 88),
            (16, 84),
            (20, 80),
            (24, 76),
            (28, 72),
            (32, 68),
            (36, 64),
            (40, 60),
            (44, 56),
        ]
    );
    assert_eq!(text.get(44..56), Some("__a core b__"));
}

#[test]
fn a_mark_whose_pair_the_grammar_refuses_opens_the_next_one() {
    // `*` ends the emphasis it meets, and the `_` inside it finds no closer of its own: it is
    // dropped with its opener, and the `_` at the end has nothing left to close.
    let text = "*a _b* c_";

    assert_eq!(runs(text), [(0, 6, Style::Emphasis), (0, 1, Style::Markup), (5, 6, Style::Markup)]);
}

#[test]
fn an_underscore_inside_a_word_is_a_letter_of_it() {
    // Underscores in a name stay text, as they always did, and an opener inside the word is no
    // opener: only the pair that a space makes possible is emphasis.
    assert_eq!(styles("snake_case_name"), []);
    assert_eq!(runs("_a_b_"), [(0, 5, Style::Emphasis), (0, 1, Style::Markup), (4, 5, Style::Markup)]);
}

#[test]
fn twenty_thousand_pairs_nest_without_leaving_the_note() {
    // Deeper than any note a person writes, to show that nothing in the scan recurses and nothing
    // walks the line again for each mark: one pass, one pair per closer, and every range is a
    // stretch of this note that a view can slice.
    let text = format!("{}core{}", "_a ".repeat(20_000), " b_".repeat(20_000));
    let styled = styles(&text);
    let emphasis = spans(&text, Style::Emphasis);

    assert_eq!(emphasis.len(), 20_000);
    assert_eq!(emphasis.first(), Some(&(0, text.len())));
    let innermost = emphasis.last().copied().unwrap_or_default();
    assert!(text.get(innermost.0..innermost.1).is_some_and(|inside| inside.contains("core")));
    for run in &styled {
        assert!(
            run.range.start < run.range.end
                && run.range.end <= text.len()
                && text.is_char_boundary(run.range.start)
                && text.is_char_boundary(run.range.end),
            "{run:?} of a note of {len} bytes",
            len = text.len()
        );
    }
}

#[test]
fn emphasis_holds_a_link_and_a_tag_of_wider_characters() {
    // Every range is bytes of the note: a wider character counts as more than one, and no range
    // may end in the middle of one.
    // A tag keeps `_`, `-` and `/`, so `#t_` would be one tag and would eat the closer after it: the
    // marks here stand clear of the tag, and the link and the tag both sit inside the emphasis.
    let text = "*ä _ü [[n]] ö_ #t*";
    let note = parse(text);
    let styled = styles(text);

    assert_eq!(covered(text, &styled[0]), "*ä _ü [[n]] ö_ #t*");
    assert_eq!(styled[0].style, Style::Emphasis);
    for run in &styled {
        assert!(
            text.is_char_boundary(run.range.start) && text.is_char_boundary(run.range.end),
            "{run:?} of {text:?} splits a character"
        );
    }

    let nested: Vec<&str> =
        styled.iter().filter(|run| run.style == Style::Emphasis).map(|run| covered(text, run)).collect();
    assert_eq!(nested, ["*ä _ü [[n]] ö_ #t*", "_ü [[n]] ö_"]);

    let link = note.links.first().expect("the wiki link inside the emphasis");
    assert_eq!((link.target.as_str(), link.range.clone()), ("n", 8..13));
    assert_eq!(note.tags, ["t"]);
    let link_run = styled.iter().find(|run| run.style == Style::Link).expect("the link is styled");
    assert_eq!(link_run.range, 8..13);
    let tag_run = styled.iter().find(|run| run.style == Style::Tag).expect("the tag is styled");
    assert_eq!(tag_run.range, 18..20);
}

#[test]
fn marks_that_no_pair_closes_style_nothing() {
    // `_` between a space and a word opens emphasis that nothing closes, fifty thousand times. A
    // scan that looked for the closer of every one of them would walk the rest of the line again
    // and again and not come back; this one remembers what it has looked for, styles nothing and
    // returns after one pass.
    let text = "_a ".repeat(50_000);

    assert_eq!(styles(&text), [], "unclosed emphasis is not styled");
}

#[test]
fn a_note_of_every_mark_stays_inside_the_note() {
    // Malformed on purpose: lone marks, runs of them, brackets that open nothing. Whatever comes
    // out, it must be a range of this note that a view can slice.
    let mut text = String::new();
    for index in 0..4_000 {
        text.push_str(match index % 8 {
            0 => "*a **b ~c ",
            1 => "~~d [e _f ",
            2 => "~~[[g] h_ ",
            3 => "**i *j #k ",
            4 => "~~l~~ m_ *n* ",
            5 => "**_o_** ~~p~~ ",
            6 => "~~**~~** q ",
            _ => "ü _r_ ~~s~~ ",
        });
    }
    for run in &styles(&text) {
        assert!(
            run.range.start < run.range.end
                && run.range.end <= text.len()
                && text.is_char_boundary(run.range.start)
                && text.is_char_boundary(run.range.end),
            "{run:?} of a note of {len} bytes",
            len = text.len()
        );
    }
}

#[test]
fn a_run_of_markers_closes_inner_delimiters_first_and_never_opens_empty_emphasis() {
    let styled = runs("***a***");
    assert!(styled.contains(&(0, 7, Style::Emphasis)));
    assert!(styled.contains(&(1, 6, Style::Strong)));
    assert!(runs("a **** b").is_empty());
    let text = format!("{}core{}", "*a ".repeat(12), " b*".repeat(12));
    let runs = styles(&text);
    assert_eq!(runs.iter().filter(|r| r.style == Style::Emphasis).count(), 12);
}
