//! Offline spelling: a Hunspell dictionary the user picks, and one misspelling at a time.
//!
//! Nothing is fetched. The dictionary is a `.dic` the user chooses, with its `.aff` beside it, read
//! and parsed off the UI thread and kept for the next check. A check walks the note (or the part of
//! it that is selected) and asks about the first misspelling it finds: the word in context, the
//! dictionary's suggestions, its own input for another word, ignore and cancel. A replacement is one
//! undo step in the editor.
//!
//! The walk skips what is not prose: front matter, fenced and indented code, inline code, math,
//! comments, HTML, tags, block ids, footnote markers, markup characters and link destinations. The
//! range of every misspelling is a byte range of the note as it stands at that moment, and it is
//! checked again just before the editor is asked to replace it, so a note that moved on is never
//! overwritten.

use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;

use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, IntoElement, PathPromptOptions, Render, SharedString, Window,
    div, prelude::*, px,
};
use olivin_core::{Edit, VaultPath};
use olivin_editor::Editor;
use olivin_markdown::{LineKind, SpanKind, syntax};
use olivin_ui::theme;
use spellbook::Dictionary;
use unicode_segmentation::UnicodeSegmentation;

use super::{Workspace, note_menu::menu_item};
use crate::commands::Command;
use crate::modal::{Modal, ModalChrome, title};
use crate::named;
use crate::switcher::{DismissSwitcher, OpenMarked, SelectNext, SelectPrevious};

/// How many suggestions the dialog lists at most.
const SUGGESTIONS: usize = 8;
/// How many bytes of the text around a misspelling the dialog shows.
const AROUND: usize = 30;

pub(crate) static COMMANDS: &[Command] = &[
    Command {
        id: "spell:check",
        title: "Spelling: Check the note or the selection",
        key: None,
        action: || Box::new(Check),
    },
    Command {
        id: "spell:choose-dictionary",
        title: "Spelling: Choose the Hunspell dictionary",
        key: None,
        action: || Box::new(ChooseDictionary),
    },
];

#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = olivin, no_json)]
pub(crate) struct Check;

#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = olivin, no_json)]
pub(crate) struct ChooseDictionary;

/// The dictionary, and the check that is running with it, if any.
#[derive(Default)]
pub(super) struct Spelling {
    /// The dictionary of the last pick, kept for the next check.
    dictionary: Option<Dictionary>,
    /// Set while a dictionary is being read.
    loading: bool,
    /// The check in progress: where it is, and what it has done.
    review: Option<Review>,
    /// The dialog of the check, while one is open.
    pub(super) dialog: Option<Entity<SpellDialog>>,
}

/// One check: the note, the text it covers and where it has got to.
struct Review {
    note: VaultPath,
    /// The editor the check replaces words in.
    editor: Entity<Editor>,
    /// The text the check covers: the selection, or the whole note.
    scope: Range<usize>,
    /// Where the search for the next misspelling starts.
    position: usize,
    /// The words the user passed over.
    ignored: HashSet<String>,
    /// The misspelling the dialog is about.
    current: Option<Found>,
    /// How many words the check replaced.
    replaced: usize,
}

/// One misspelling: where it is and the text around it.
#[derive(Clone)]
struct Found {
    range: Range<usize>,
    word: String,
    before: String,
    after: String,
}

/// What the check found, or why it cannot go on.
enum Verdict {
    Found(Found),
    Done,
    Stop(&'static str),
}

enum Event {
    /// A query typed into the dialog. The list of suggestions does not filter.
    Input,
    /// Put this text in place of the misspelling.
    Replace(String),
    /// Pass this word over, everywhere it appears.
    Ignore,
    /// Leave the note as it is and stop.
    Dismiss,
}

/// The one question of a check: what to put in place of the misspelling.
pub(super) struct SpellDialog {
    modal: Modal<String>,
    /// The text around the misspelling, the misspelling itself marked.
    around: Vec<(String, bool)>,
    focus: FocusHandle,
}

impl EventEmitter<Event> for SpellDialog {}

impl SpellDialog {
    fn new(found: &Found, mut suggestions: Vec<String>, cx: &mut Context<Self>) -> Self {
        suggestions.truncate(SUGGESTIONS);
        let mut modal = Modal::new("The word to put there", |_| Event::Input, cx);
        modal.set_rows(suggestions, cx);
        let focus = modal.focus_handle(cx);
        let around = vec![(found.before.clone(), false), (found.word.clone(), true), (found.after.clone(), false)];
        Self { modal, around, focus }
    }

    /// What to put in place of the misspelling: what was typed, else the suggestion chosen.
    fn replacement(&self, cx: &App) -> Option<String> {
        let typed = self.modal.query(cx);
        let typed = typed.trim();
        if !typed.is_empty() {
            return Some(typed.to_string());
        }
        self.modal.selected().cloned()
    }
}

impl Render for SpellDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx).clone();
        let around = named(title(&self.around, &colors), "spell-context");
        self.modal
            .render_with(
                ModalChrome {
                    name: "spell",
                    question: None,
                    footer: vec!["↑↓ to move".into(), "↵ to replace".into(), "esc to close".into()],
                },
                |suggestion: &String| Event::Replace(suggestion.clone()),
                |row, suggestion, colors| row.child(SharedString::from(suggestion.clone())).text_color(colors.text),
                window,
                cx,
            )
            .child(div().px(px(12.)).pt(px(8.)).child(around))
            .child(
                div().flex().flex_row().gap_2().px(px(12.)).py(px(8.)).children([
                    menu_item("spell-ignore".to_string(), "Ignore", colors.text, &colors)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Ignore))),
                    menu_item("spell-cancel".to_string(), "Cancel", colors.text_muted, &colors)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Dismiss))),
                ]),
            )
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.modal.navigate(true, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.modal.navigate(false, cx)))
            .on_action(cx.listener(|this, _: &OpenMarked, _, cx| {
                if let Some(text) = this.replacement(cx) {
                    cx.emit(Event::Replace(text));
                }
            }))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(Event::Dismiss)))
    }
}

impl Workspace {
    pub(super) fn spelling_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &Check, window, cx| this.check_spelling(window, cx)))
            .on_action(cx.listener(|this, _: &ChooseDictionary, window, cx| this.choose_dictionary(window, cx, false)))
    }

    /// The command: check the note on screen, or the part of it that is selected.
    pub(super) fn check_spelling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.spelling.review.is_some() {
            return self.report("A spelling check is already running", cx);
        }
        if self.spelling.dictionary.is_none() {
            if self.spelling.loading {
                return self.report("The spelling dictionary is still being read", cx);
            }
            return self.choose_dictionary(window, cx, true);
        }
        self.begin_check(window, cx);
    }

    /// Start a check of the note on screen, from the selection or from its first line.
    fn begin_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(note) = self.active_note() else {
            return self.report("Open a note to check its spelling", cx);
        };
        let Some(editor) = self.open_editor(&note).cloned() else {
            return self.report("Open a note to check its spelling", cx);
        };
        let (text, selection) = {
            let view = editor.read(cx);
            (view.text().to_string(), view.selection())
        };
        let scope = if selection.is_empty() { 0..text.len() } else { selection };
        self.spelling.review = Some(Review {
            note,
            editor,
            position: scope.start,
            scope,
            ignored: HashSet::new(),
            current: None,
            replaced: 0,
        });
        self.next_misspelling(window, cx);
    }

    /// Look for the next misspelling of the check and ask about it, or finish.
    fn next_misspelling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.look_for_misspelling(cx) {
            Verdict::Found(found) => self.ask_about(found, window, cx),
            Verdict::Done => {
                let replaced = self.spelling.review.as_ref().map_or(0, |review| review.replaced);
                self.spelling.review = None;
                self.dismiss_modal(window, cx);
                let notice = match replaced {
                    0 => "No misspellings".to_string(),
                    1 => "Corrected 1 misspelling".to_string(),
                    count => format!("Corrected {count} misspellings"),
                };
                self.report(notice, cx);
            }
            Verdict::Stop(why) => self.stop_check(window, cx, why),
        }
    }

    /// The next misspelling of the check, from where it last stopped.
    fn look_for_misspelling(&self, cx: &App) -> Verdict {
        let Some(review) = self.spelling.review.as_ref() else {
            return Verdict::Done;
        };
        let Some(editor) = self.open_editor(&review.note) else {
            return Verdict::Stop("its note is closed");
        };
        if editor.entity_id() != review.editor.entity_id() || self.active_note().as_ref() != Some(&review.note) {
            return Verdict::Stop("its note is no longer on screen");
        }
        let Some(dictionary) = self.spelling.dictionary.as_ref() else {
            return Verdict::Stop("there is no dictionary");
        };
        let text = editor.read(cx).text().to_string();
        if text.get(review.scope.clone()).is_none() {
            return Verdict::Stop("the note is shorter than the text that was checked");
        }
        misspelling_in(&text, &review.scope, review.position, dictionary, &review.ignored)
            .map_or(Verdict::Done, Verdict::Found)
    }

    /// Open the dialog about one misspelling, with the dictionary's suggestions.
    fn ask_about(&mut self, found: Found, window: &mut Window, cx: &mut Context<Self>) {
        let mut suggestions = Vec::new();
        if let Some(dictionary) = self.spelling.dictionary.as_ref() {
            dictionary.suggest(&found.word, &mut suggestions);
        }
        self.dismiss_modal(window, cx);
        if let Some(review) = self.spelling.review.as_mut() {
            review.current = Some(found.clone());
        }
        let dialog = cx.new(|cx| SpellDialog::new(&found, suggestions, cx));
        cx.subscribe_in(&dialog, window, |this, _, event, window, cx| match event {
            Event::Input => {}
            Event::Replace(text) => this.replace_misspelling(text.clone(), window, cx),
            Event::Ignore => this.ignore_misspelling(window, cx),
            Event::Dismiss => this.stop_check(window, cx, "you closed it"),
        })
        .detach();
        window.focus(&dialog.read(cx).focus);
        self.spelling.dialog = Some(dialog);
        cx.notify();
    }

    /// Replace the misspelling the dialog is about, as one undo step, and go on.
    fn replace_misspelling(&mut self, replacement: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some((found, editor, note)) = self
            .spelling
            .review
            .as_ref()
            .and_then(|review| Some((review.current.clone()?, review.editor.clone(), review.note.clone())))
        else {
            return;
        };
        let here = self.open_editor(&note).is_some_and(|open| open.entity_id() == editor.entity_id())
            && self.active_note().as_ref() == Some(&note);
        if !here {
            return self.stop_check(window, cx, "its note is no longer on screen");
        }
        // The word must still be where the check found it: a note that moved on is left alone.
        let replaced = editor.update(cx, |editor, cx| {
            if editor.text().get(found.range.clone()) != Some(found.word.as_str()) {
                return false;
            }
            editor.edit(&Edit { range: found.range.clone(), text: replacement.clone() }, cx)
        });
        if let Some(review) = self.spelling.review.as_mut() {
            review.current = None;
            if replaced {
                review.position = found.range.start + replacement.len();
                review.replaced += 1;
            } else {
                review.position = found.range.start;
            }
        }
        self.next_misspelling(window, cx);
    }

    /// Pass the word the dialog is about over, everywhere it appears.
    fn ignore_misspelling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.spelling.review.as_ref().and_then(|review| review.current.clone()) else {
            return;
        };
        if let Some(review) = self.spelling.review.as_mut() {
            review.ignored.insert(found.word.to_lowercase());
            review.position = found.range.end;
            review.current = None;
        }
        self.next_misspelling(window, cx);
    }

    /// Give the note back and say why the check stopped.
    fn stop_check(&mut self, window: &mut Window, cx: &mut Context<Self>, why: &'static str) {
        let note = self.spelling.review.take().map(|review| review.note);
        self.dismiss_modal(window, cx);
        let notice = note.map_or_else(
            || format!("Spelling check stopped: {why}"),
            |note| format!("Spelling check of {note} stopped: {why}"),
        );
        self.report(notice, cx);
    }

    /// Ask for the `.dic` to check with, and keep it for the next check.
    fn choose_dictionary(&mut self, window: &mut Window, cx: &mut Context<Self>, then_check: bool) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose the Hunspell dictionary (.dic) to spell with".into()),
        };
        let paths = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(dic) = paths.into_iter().next()
            {
                this.update_in(cx, |this, window, cx| this.load_dictionary(window, cx, dic, then_check)).ok();
            }
        })
        .detach();
    }

    /// Read a dictionary off the UI thread, keep it, and run a check with it when asked.
    pub(super) fn load_dictionary(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        dic: PathBuf,
        then_check: bool,
    ) {
        let Some(name) = dic.file_name().map(|name| name.to_string_lossy().into_owned()) else {
            return self.report("A dictionary needs a file name", cx);
        };
        if self.spelling.loading {
            return self.report("The spelling dictionary is already being read", cx);
        }
        self.spelling.loading = true;
        self.report(format!("Reading {name}…"), cx);
        let task_path = dic.clone();
        let task = cx.background_executor().spawn(async move {
            let aff = task_path.with_extension("aff");
            let aff_text = std::fs::read_to_string(&aff).map_err(|error| format!("{}: {error}", aff.display()))?;
            let dic_text =
                std::fs::read_to_string(&task_path).map_err(|error| format!("{}: {error}", task_path.display()))?;
            Dictionary::new(&aff_text, &dic_text)
                .map_err(|_| format!("{} and its .aff are not a Hunspell dictionary", task_path.display()))
        });
        cx.spawn_in(window, async move |this, cx| {
            let loaded = task.await;
            this.update_in(cx, |this, window, cx| this.dictionary_loaded(window, cx, dic, loaded, then_check)).ok();
        })
        .detach();
    }

    /// The dictionary, once it has been read: keep it, and check with it when asked.
    fn dictionary_loaded(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        dic: PathBuf,
        loaded: Result<Dictionary, String>,
        then_check: bool,
    ) {
        self.spelling.loading = false;
        let dictionary = match loaded {
            Ok(dictionary) => dictionary,
            Err(error) => return self.report(format!("Spelling: {error}"), cx),
        };
        let name =
            dic.file_name().map_or_else(|| dic.display().to_string(), |name| name.to_string_lossy().into_owned());
        self.spelling.dictionary = Some(dictionary);
        self.report(format!("Spelling with {name}"), cx);
        if then_check {
            self.begin_check(window, cx);
        }
    }

    /// Check with this dictionary, without asking for a file.
    #[cfg(test)]
    pub(super) fn use_dictionary(&mut self, dictionary: Dictionary, cx: &mut Context<Self>) {
        self.spelling.dictionary = Some(dictionary);
        cx.notify();
    }
}

/// The next word of `scope`, from `from` on, that the dictionary does not know.
fn misspelling_in(
    text: &str,
    scope: &Range<usize>,
    from: usize,
    dictionary: &Dictionary,
    ignored: &HashSet<String>,
) -> Option<Found> {
    let skipped = skipped(text);
    let start = from.clamp(scope.start, scope.end);
    for region in gaps(start..scope.end, &skipped) {
        let Some(part) = text.get(region.clone()) else {
            continue;
        };
        for (at, word) in part.unicode_word_indices() {
            let range = region.start.saturating_add(at)..region.start.saturating_add(at).saturating_add(word.len());
            if !is_checkable(word) || ignored.contains(&word.to_lowercase()) || known(dictionary, word) {
                continue;
            }
            return Some(Found {
                before: around(text, range.start, true),
                after: around(text, range.end, false),
                range,
                word: word.to_string(),
            });
        }
    }
    None
}

/// Whether a word is prose a dictionary should know: letters, and no digits or underscores.
fn is_checkable(word: &str) -> bool {
    word.chars().any(char::is_alphabetic) && !word.chars().any(|ch| ch.is_ascii_digit() || ch == '_')
}

/// Whether the dictionary knows the word, in its own case or in another.
fn known(dictionary: &Dictionary, word: &str) -> bool {
    if dictionary.check(word) {
        return true;
    }
    let lower = word.to_lowercase();
    lower != word && dictionary.check(&lower)
}

/// The byte ranges of `text` that are not prose: code, metadata, markup and link destinations.
fn skipped(text: &str) -> Vec<Range<usize>> {
    let syntax = syntax(text);
    let mut skipped = Vec::new();
    for line in &syntax.lines {
        match line.kind {
            LineKind::FrontMatter
            | LineKind::FrontMatterEdge
            | LineKind::Fence
            | LineKind::Code
            | LineKind::Math
            | LineKind::MathEdge
            | LineKind::Html
            | LineKind::Rule
            | LineKind::Definition
            | LineKind::TableDelimiter(_) => skipped.push(line.range.clone()),
            _ => {}
        }
    }
    for span in &syntax.spans {
        let raw = text.get(span.range.clone()).unwrap_or_default();
        let whole = match &span.kind {
            SpanKind::Code
            | SpanKind::Math
            | SpanKind::Comment
            | SpanKind::Html
            | SpanKind::BlockId
            | SpanKind::Image { .. }
            | SpanKind::Tag
            | SpanKind::FootnoteRef
            | SpanKind::Markup
            | SpanKind::Shown(_) => true,
            // A wiki link names a note and a bare address or autolink is not a word of the note.
            // The text of `[text](address)` stays prose: its address is markup.
            SpanKind::Link { url } => raw.starts_with("[[") || (url.is_some() && !raw.starts_with('[')),
            _ => false,
        };
        if whole {
            skipped.push(span.range.clone());
        }
    }
    skipped.sort_by_key(|range| range.start);
    skipped
}

/// The parts of `range` that `skipped` leaves.
fn gaps(range: Range<usize>, skipped: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut gaps = Vec::new();
    let mut at = range.start;
    for skip in skipped {
        let start = skip.start.max(range.start);
        let end = skip.end.min(range.end);
        if end <= at || start >= range.end {
            continue;
        }
        if start > at {
            gaps.push(at..start);
        }
        at = at.max(end);
        if at >= range.end {
            break;
        }
    }
    if at < range.end {
        gaps.push(at..range.end);
    }
    gaps
}

/// The text just before or just after `at`, on one line, shortened.
fn around(text: &str, at: usize, before: bool) -> String {
    let mut start = at.saturating_sub(AROUND);
    while start < at && !text.is_char_boundary(start) {
        start += 1;
    }
    let mut end = at.saturating_add(AROUND).min(text.len());
    while end > at && !text.is_char_boundary(end) {
        end -= 1;
    }
    let cut = if before { start > 0 } else { end < text.len() };
    let words = if before {
        let part = text.get(start..at).unwrap_or_default();
        part.rsplit(['\n', '\r']).next().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        let part = text.get(at..end).unwrap_or_default();
        part.split(['\n', '\r']).next().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let after = if cut && before { "…" } else { "" };
    let tail = if cut && !before { "…" } else { "" };
    let space = if before { " " } else { "" };
    format!("{after}{words}{space}{tail}")
}

#[cfg(test)]
#[path = "spelling_tests.rs"]
mod tests;
