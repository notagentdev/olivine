use olivin_pdf::{
    Destination, Glyph, LinkTarget, OutlineItem, PdfRect,
    text::{Find, PageText, SearchOptions, current_outline},
};

fn glyph(text: &str, x: f32, y: f32) -> Glyph {
    Glyph { text: text.into(), size: 10., vertical: false, rect: PdfRect { x0: x, y0: y, x1: x + 5., y1: y + 10. } }
}

fn row(text: &str) -> PageText {
    PageText::new(text.chars().enumerate().map(|(i, c)| glyph(&c.to_string(), i as f32 * 5., 0.)).collect())
}

#[test]
fn drag_copy_and_find_share_fragment_offsets() {
    let ligature = glyph("ﬃ", 5., 20.);
    let page = PageText::new(vec![glyph("ce", 0., 0.), glyph("o", 0., 20.), ligature.clone(), glyph("-", 10., 20.)]);
    let selection = [0, 0, 1, 2];
    assert_eq!(page.hit((8., 22.)), Some([0, 1, 0, 4]));
    assert_eq!(page.drag((3., 3.), (1., 23.)), Some(selection));
    assert_eq!(page.copy(selection).as_deref(), Some("office"));
    let found = page.search("OFFICE", SearchOptions::default());
    assert_eq!(found[0].selection, selection);
    assert_eq!(found[0].rects, page.rects(selection));
    assert_eq!(found[0].rects.len(), 2);
    assert_eq!(page.search("ﬁ", SearchOptions::default())[0].rects, vec![ligature.rect]);
    assert_eq!(page.rects([1, 1, 1, 2]), vec![glyph("ce", 0., 0.).rect]);
    for invalid in [[0, 0, 0, 99], [1, 1, 0, 1], [0, 0, usize::MAX, 1], [0, 1, 0, 1]] {
        assert!(page.rects(invalid).is_empty());
        assert!(page.copy(invalid).is_none());
    }
}

#[test]
fn whole_words_use_unicode_boundaries_and_scalar_fragment_offsets() {
    let page = row("水猫 猫2 猫_x 🌿猫!");
    let hits = page.search("猫", SearchOptions { whole_words: true, ..SearchOptions::default() });
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].selection, [0, 11, 0, 12]);
    assert_eq!(page.copy(hits[0].selection).as_deref(), Some("猫"));
    assert_eq!(hits[0].rects, vec![glyph("猫", 55., 0.).rect]);
}

#[test]
fn lines_and_word_gaps_join_with_spaces() {
    let page = PageText::new(vec![glyph("c", 0., 0.), glyph("b", 10., 20.), glyph("a", 0., 20.)]);
    assert_eq!(page.lines().collect::<Vec<_>>(), ["a b", "c"]);
    assert_eq!(page.copy([0, 0, 1, 1]).as_deref(), Some("a b c"));
    assert_eq!(page.search("b c", SearchOptions::default())[0].selection, [0, 2, 1, 1]);
}

#[test]
fn combining_marks_survive_copy_and_map_back_after_folding() {
    let page = row("E\u{301} é e Éclair");
    let mut options = SearchOptions::default();
    let matches = page.search("e", options);
    assert_eq!(matches.len(), 4);
    assert_eq!(matches[0].selection, [0, 0, 0, 2]);
    assert_eq!(page.copy(matches[0].selection).as_deref(), Some("E\u{301}"));
    assert_eq!(page.hit((1., 1.)), Some(matches[0].selection));
    assert_eq!(page.hit((6., 1.)), Some(matches[0].selection));
    options.whole_words = true;
    assert_eq!(page.search("é", options).len(), 3);
    options.accent_sensitive = true;
    assert_eq!(page.search("e", options).len(), 1);
    assert_eq!(page.search("é", options).len(), 2);
    options.case_sensitive = true;
    assert_eq!(page.search("É", options), vec![matches[0].clone()]);
    assert!(page.search("", options).is_empty());
}

#[test]
fn rtl_uses_reading_order_even_in_reverse_drag() {
    let page = PageText::new(vec![glyph("ב", 0., 0.), glyph("א", 5., 0.)]);
    let selection = page.drag((1., 2.), (7., 2.)).unwrap();
    assert_eq!(page.copy(selection).as_deref(), Some("אב"));
    assert_eq!(page.search("ב", SearchOptions::default())[0].selection, [0, 1, 0, 2]);
}

#[test]
fn vertical_word_gap_has_its_own_selectable_rectangle() {
    let page = PageText::new(vec![
        Glyph { vertical: true, ..glyph("1", 0., 20.) },
        Glyph { vertical: true, ..glyph("2", 0., 0.) },
    ]);
    assert_eq!(page.lines().collect::<Vec<_>>(), ["1 2"]);
    assert_eq!(page.rects([0, 1, 0, 2]), [PdfRect { x0: 0., x1: 5., y0: 10., y1: 20. }]);
}

#[test]
fn rotated_and_vertical_runs_follow_the_advance() {
    for (vertical, first, last) in [(false, 0., 10.), (false, 10., 0.), (true, 20., 10.)] {
        let page = PageText::new(vec![
            Glyph { vertical, ..glyph("一", 0., first) },
            Glyph { vertical, ..glyph("二", 0., last) },
        ]);
        assert_eq!(page.lines().collect::<Vec<_>>(), ["一二"]);
        assert_eq!(page.drag((1., first + 1.), (1., last + 1.)), Some([0, 0, 0, 2]));
        assert_eq!(page.rects([0, 0, 0, 2])[0].y1, first.max(last) + 10.);
    }
}

#[test]
fn image_or_unmapped_page_has_no_selectable_text() {
    for page in [PageText::default(), PageText::new(vec![glyph("", 0., 0.)])] {
        assert!(page.is_empty());
        assert!(page.hit((1., 1.)).is_none());
        assert!(page.search("page", SearchOptions::default()).is_empty());
    }
}

#[test]
fn find_steps_between_pages_and_clears_highlights() {
    let mut find = Find::default();
    find.search(&[row("a a"), PageText::default(), row("A")], "a", SearchOptions::default());
    assert_eq!(find.highlights(0).count(), 1);
    assert_eq!((find.len(), find.index()), (3, 0));
    assert_eq!(find.step(true).unwrap().0, 2);
    assert_eq!(find.index(), 2);
    assert_eq!(find.step(false).unwrap().0, 0);
    find.highlight_all = true;
    assert_eq!(find.highlights(0).count(), 2);
    assert_eq!(find.highlights(2).count(), 1);
    find.close();
    assert!(find.is_empty());
    assert!(find.step(false).is_none());
    assert_eq!(find.highlights(0).count(), 0);
}

#[test]
fn outline_follows_the_current_section() {
    let item = |page: usize| OutlineItem {
        title: page.to_string(),
        target: Some(LinkTarget::Internal(Destination { page, left: None, top: None, zoom: None })),
        children: Vec::new(),
    };
    let outline = [OutlineItem { children: vec![item(3)], ..item(1) }, item(6)];
    assert!(current_outline(&outline, 0).is_none());
    assert_eq!(current_outline(&outline, 5).unwrap().title, "3");
    assert_eq!(current_outline(&outline, 6).unwrap().title, "6");
}
