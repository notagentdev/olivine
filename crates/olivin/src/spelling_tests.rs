//! Spelling: what a check walks, what it leaves alone, and one misspelling at a time.
//!
//! The dictionary is a tiny one built in the test, so the words the note misses are known here.

use std::collections::HashSet;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use spellbook::Dictionary;

use super::{Check, around, is_checkable, misspelling_in};
use crate::root::Launch;
use crate::ui_tests::{Fixture, click, opening, path, repaint, selector, start, status, text, workspace};
use crate::workspace::Workspace;

/// A dictionary file that says how its words are written and which letters to try.
const AFF: &str = "SET UTF-8\nTRY abcdefghijklmnopqrstuvwxyz\n";

/// Eight words, as a `.dic` file holds them: the count first, one word a line.
const WORDS: &str = "8\nsentence\nthe\nnote\nhas\na\nwith\ntypo\nword\n";

/// A dictionary that knows those eight words and nothing else. Never read from the disk here.
fn dictionary() -> Dictionary {
    match Dictionary::new(AFF, WORDS) {
        Ok(dictionary) => dictionary,
        Err(_) => panic!("the test dictionary is a Hunspell dictionary"),
    }
}

/// The misspellings of `text`, in order, from the start.
fn misspellings(text: &str, dictionary: &Dictionary) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(word) = misspelling_in(text, &(0..text.len()), from, dictionary, &HashSet::new()) {
        from = word.range.end;
        found.push((word.range.start, word.word));
    }
    found
}

/// Waits for the work of a background thread, which no test clock moves.
fn wait_until(cx: &mut VisualTestContext, done: impl Fn(&mut VisualTestContext) -> bool) -> bool {
    for _ in 0..400 {
        repaint(cx);
        if done(cx) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// Whether the dialog about a misspelling is drawn.
fn asking(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(selector("spell-context")).is_some()
}

/// A window on a vault with its note open and the test dictionary in place.
fn window<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: vec!["note.md".into()], ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    let view = workspace(cx, &root);
    cx.update(|_, app| view.update(app, |workspace, cx| workspace.use_dictionary(dictionary(), cx)));
    repaint(cx);
    (view, cx)
}

#[test]
fn prose_is_checked_but_code_links_and_metadata_are_not() {
    let text = "---\ntitle: sentense\n---\n\nthe note has a sentense\n\n```\nsentense\n```\n\ninline `sentense` here\n\nand [a sentense](https://example.com/sentense) too\n";
    let found = misspellings(text, &dictionary());
    let prose = text.find("has a sentense").expect("the note says it") + "has a ".len();
    let linked = text.find("[a sentense]").expect("the link says it") + "[a ".len();
    assert_eq!(
        found,
        vec![(prose, "sentense".to_string()), (linked, "sentense".to_string())],
        "the front matter, the code and the web address are not words of the note"
    );
}

#[test]
fn a_word_with_a_digit_or_an_underscore_is_left_alone() {
    assert!(is_checkable("word"));
    assert!(!is_checkable("word2"), "a number is not a word to spell");
    assert!(!is_checkable("two_words"), "an identifier is not a word to spell");
    assert!(!is_checkable("—"));
    assert!(!is_checkable(""));
    let text = "the note2 and two_words";
    assert!(misspelling_in(text, &(0..text.len()), 0, &dictionary(), &HashSet::new()).is_none());
}

#[test]
fn a_capitalised_word_is_checked_with_a_lower_case_letter() {
    let text = "The note has a typo";
    assert!(
        misspelling_in(text, &(0..text.len()), 0, &dictionary(), &HashSet::new()).is_none(),
        "the sentence's The is the dictionary's the"
    );
}

#[test]
fn an_ignored_word_is_passed_over() {
    let text = "the sentense";
    let scope = 0..text.len();
    let ignored: HashSet<String> = ["sentense".to_string()].into_iter().collect();
    assert!(misspelling_in(text, &scope, 0, &dictionary(), &ignored).is_none());
    assert!(misspelling_in(text, &scope, 0, &dictionary(), &HashSet::new()).is_some());
}

#[test]
fn a_check_covers_only_the_range_it_was_given() {
    let text = "the sentense and the typo";
    let start = text.find("typo").expect("the note says it");
    let found = misspelling_in(text, &(start..text.len()), 0, &dictionary(), &HashSet::new());
    assert!(found.is_none(), "the selection starts after the misspelling");
    let found = misspelling_in(text, &(0..start), 0, &dictionary(), &HashSet::new());
    assert_eq!(found.map(|word| word.range.start), text.find("sentense"));
}

#[test]
fn the_context_of_a_misspelling_stays_on_one_line() {
    let text = "first line\nsecond line with a sentense and more\n";
    let at = text.find("sentense").expect("the note says it");
    let before = around(text, at, true);
    let after = around(text, at, false);
    assert!(!before.contains('\n') && !after.contains('\n'), "the context is one line");
    assert!(before.ends_with(' '), "a space is kept before the word: {before:?}");
    assert!(after.starts_with("sentense"), "the word itself starts the text after it: {after:?}");
    assert!(before.contains("second line"), "{before}");
}

#[gpui::test]
fn a_typed_word_replaces_the_misspelling_and_can_be_undone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "the note has a sentense with a typo\n")]);
    let (view, cx) = window(cx, &fixture);
    cx.dispatch_action(Check);
    repaint(cx);
    assert!(asking(cx), "the check asks about the first misspelling");
    cx.simulate_input("sentence");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(text(cx, &view).as_deref(), Some("the note has a sentence with a typo\n"));
    assert_eq!(status(cx, &view).as_deref(), Some("Corrected 1 misspelling"));
    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    assert_eq!(text(cx, &view).as_deref(), Some("the note has a sentense with a typo\n"), "one edit, one undo");
}

#[gpui::test]
fn a_suggestion_row_fills_the_misspelling_in(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "the note has a sentense with a typo\n")]);
    let (view, cx) = window(cx, &fixture);
    cx.dispatch_action(Check);
    repaint(cx);
    assert!(asking(cx));
    click(cx, "spell-row-0");
    repaint(cx);
    let note = text(cx, &view).unwrap_or_default();
    assert!(!note.contains("sentense"), "a suggestion took the place of the misspelling: {note:?}");
    assert!(note.contains("sentence"), "the dictionary suggested the word it knows: {note:?}");
    assert_eq!(status(cx, &view).as_deref(), Some("Corrected 1 misspelling"));
}

#[gpui::test]
fn ignore_passes_over_every_instance_of_the_word(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "the sentense sentense\n")]);
    let (view, cx) = window(cx, &fixture);
    cx.dispatch_action(Check);
    repaint(cx);
    assert!(asking(cx));
    click(cx, "spell-ignore");
    repaint(cx);
    assert!(!asking(cx), "the second sentense is the first one's word");
    assert_eq!(status(cx, &view).as_deref(), Some("No misspellings"));
    assert_eq!(text(cx, &view).as_deref(), Some("the sentense sentense\n"), "the note is untouched");
}

#[gpui::test]
fn cancel_leaves_the_note_alone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "the sentense\n")]);
    let (view, cx) = window(cx, &fixture);
    cx.dispatch_action(Check);
    repaint(cx);
    assert!(asking(cx));
    click(cx, "spell-cancel");
    repaint(cx);
    assert!(!asking(cx));
    assert_eq!(status(cx, &view).as_deref(), Some("Spelling check of note.md stopped: you closed it"));
    assert_eq!(text(cx, &view).as_deref(), Some("the sentense\n"));
}

#[gpui::test]
fn a_note_that_moved_on_is_not_edited(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "the sentense\n")]);
    let (view, cx) = window(cx, &fixture);
    cx.dispatch_action(Check);
    repaint(cx);
    assert!(asking(cx));
    let editor =
        cx.update(|_, app| view.read(app).open_editor(&path("note.md")).cloned()).expect("the note is on screen");
    cx.update(|_, app| editor.update(app, |editor, cx| editor.set_text("x the sentense\n".to_string(), cx)));
    repaint(cx);
    click(cx, "spell-row-0");
    repaint(cx);
    assert_eq!(
        text(cx, &view).as_deref(),
        Some("x the sentense\n"),
        "the word is no longer where the check found it, so nothing is replaced"
    );
}

#[gpui::test]
fn a_dictionary_is_read_from_disk_and_checked_with(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "the note has a sentense\n")]);
    let (view, cx) = window(cx, &fixture);
    let dic = fixture.dir.path().join("test.dic");
    std::fs::write(&dic, WORDS).expect("the dictionary file");
    std::fs::write(fixture.dir.path().join("test.aff"), AFF).expect("the affix file");
    cx.update(|window, app| {
        view.update(app, |workspace, cx| workspace.load_dictionary(window, cx, dic.clone(), true));
    });
    assert!(wait_until(cx, asking), "the check starts with the dictionary once it is read");
    assert_eq!(status(cx, &view).as_deref(), Some("Spelling with test.dic"));
}

#[gpui::test]
fn a_dictionary_without_its_aff_file_says_so(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "the note has a sentense\n")]);
    let (view, cx) = window(cx, &fixture);
    let dic = fixture.dir.path().join("test.dic");
    std::fs::write(&dic, WORDS).expect("the dictionary file");
    cx.update(|window, app| {
        view.update(app, |workspace, cx| workspace.load_dictionary(window, cx, dic.clone(), true));
    });
    let said = wait_until(cx, |cx| status(cx, &view).is_some_and(|line| line.starts_with("Spelling: ")));
    assert!(said, "a dictionary without its .aff is refused: {:?}", status(cx, &view));
    assert!(status(cx, &view).is_some_and(|line| line.contains("test.aff")), "{:?}", status(cx, &view));
    assert!(!asking(cx), "no check runs without a dictionary");
}

#[gpui::test]
fn a_check_needs_a_note_on_screen(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "the note has a sentense\n")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let view = workspace(cx, &root);
    cx.update(|_, app| view.update(app, |workspace, cx| workspace.use_dictionary(dictionary(), cx)));
    repaint(cx);
    cx.dispatch_action(Check);
    repaint(cx);
    assert!(!asking(cx));
    assert_eq!(status(cx, &view).as_deref(), Some("Open a note to check its spelling"));
}
