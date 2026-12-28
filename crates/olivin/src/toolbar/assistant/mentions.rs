//! The parts of the note a prompt mentions.
//!
//! The prompt of the writing assistant is a plain instruction, so a mention is a word inside it: typing `@`
//! opens a chooser of the three parts of the note the assistant may see — the selection, the text around it and
//! the properties — the arrows move through it, Tab or Enter writes the chosen part into the prompt, Escape
//! gives it up, and the letters typed after the `@` narrow the list.
//!
//! A mention is a word of the instruction and nothing more. Writing one never turns the selection, the text
//! around it or the properties on or off in the request: those stay the switches the user set, so a part of the
//! note starts leaving the computer only because the user turned it on, never because a word was typed.
//!
//! The chooser opens on an `@` that starts a word, so an address such as `user@example.com` leaves it closed,
//! and it ends with the word, so it never reaches across a line break.

use std::ops::Range;

use gpui::Keystroke;
use olivin_core::Edit;

use super::*;

/// A part of the note a prompt can mention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    /// The selected text.
    Selection,
    /// The text around the selection.
    Context,
    /// The properties of the note.
    Properties,
}

impl Choice {
    /// Every choice, in the order the chooser shows them with an empty query.
    const ALL: [Self; 3] = [Self::Selection, Self::Context, Self::Properties];

    /// The word the prompt carries once the choice is taken.
    fn name(self) -> &'static str {
        match self {
            Self::Selection => "selection",
            Self::Context => "context",
            Self::Properties => "properties",
        }
    }

    /// How the choice reads in the chooser.
    fn label(self) -> &'static str {
        match self {
            Self::Selection => "The selection",
            Self::Context => "The text around it",
            Self::Properties => "The properties",
        }
    }

    /// Whether the choice answers the letters typed after the `@`.
    fn matches(self, query: &str) -> bool {
        if query.is_empty() || self.name().starts_with(query) {
            return true;
        }
        self.label().split_whitespace().any(|word| word.to_lowercase().starts_with(query))
    }
}

/// What a key did to the chooser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Taken {
    /// The arrows moved through the choices.
    Moved,
    /// The choice is to be written into the prompt.
    Insert(Choice),
    /// Escape closed the chooser.
    Dismissed,
}

/// The `@` being typed, from its byte offset to the letters after it.
#[derive(Clone, Debug)]
struct Open {
    at: usize,
    query: String,
}

/// The chooser of what the prompt mentions, kept beside the prompt of the dialog.
#[derive(Default)]
pub(super) struct Mentions {
    open: Option<Open>,
    chosen: usize,
    /// The mention the user gave up on, so it stays closed until its letters change.
    dismissed: Option<(usize, String)>,
}

impl Mentions {
    /// Whether the chooser stands open.
    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The choice the arrows stand on.
    pub(super) fn chosen(&self) -> usize {
        self.chosen
    }

    /// The choice the chooser shows at `index`, if the query leaves that many.
    pub(super) fn row(&self, index: usize) -> Option<Choice> {
        let open = self.open.as_ref()?;
        rows(&open.query).get(index).copied()
    }

    /// Follow the text and the caret of the prompt.
    pub(super) fn sync(&mut self, text: &str, cursor: usize) {
        let Some(open) = open_at(text, cursor) else {
            self.open = None;
            self.dismissed = None;
            return;
        };
        let offered = rows(&open.query);
        if offered.is_empty() {
            self.open = None;
            return;
        }
        if let Some((at, query)) = &self.dismissed
            && *at == open.at
            && query == &open.query
        {
            self.open = None;
            return;
        }
        self.dismissed = None;
        let changed = match &self.open {
            Some(shown) => shown.at != open.at || shown.query != open.query,
            None => true,
        };
        self.chosen = if changed { 0 } else { self.chosen.min(offered.len().saturating_sub(1)) };
        self.open = Some(open);
    }

    /// Take a key for the chooser. `None` while it is closed or the key is not its own, so the dialog keeps
    /// Enter and Escape as it had them.
    pub(super) fn key(&mut self, keystroke: &Keystroke) -> Option<Taken> {
        self.open.as_ref()?;
        let modifiers = keystroke.modifiers;
        match keystroke.key.as_str() {
            "down" => self.move_by(true).then_some(Taken::Moved),
            "up" => self.move_by(false).then_some(Taken::Moved),
            "tab" if modifiers.shift => self.move_by(false).then_some(Taken::Moved),
            "tab" => self.standing().map(Taken::Insert),
            "enter" if !modifiers.shift && !modifiers.secondary() => self.standing().map(Taken::Insert),
            "escape" => self.dismiss().then_some(Taken::Dismissed),
            _ => None,
        }
    }

    /// Write the choice over the `@` and its letters.
    pub(super) fn insert(&mut self, choice: Choice, prompt: &Entity<Editor>, cx: &mut Context<Workspace>) {
        let Some(open) = self.open.take() else {
            return;
        };
        let Some(range) = mention_range(&open) else {
            return;
        };
        let text = mention_text(choice);
        prompt.update(cx, |editor, cx| {
            editor.edit(&Edit { range, text }, cx);
        });
        self.chosen = 0;
    }

    /// Move the arrows through the choices. False while the chooser is closed.
    fn move_by(&mut self, forward: bool) -> bool {
        let Some(open) = &self.open else {
            return false;
        };
        let count = rows(&open.query).len();
        if count == 0 {
            return false;
        }
        self.chosen = if forward { (self.chosen + 1) % count } else { (self.chosen + count.saturating_sub(1)) % count };
        true
    }

    /// The choice the arrows stand on, if the chooser stands open.
    fn standing(&self) -> Option<Choice> {
        self.row(self.chosen)
    }

    /// Close the chooser until its mention changes.
    fn dismiss(&mut self) -> bool {
        let Some(open) = self.open.take() else {
            return false;
        };
        self.dismissed = Some((open.at, open.query));
        true
    }
}

/// The choices the letters after the `@` leave, in their own order.
fn rows(query: &str) -> Vec<Choice> {
    let query = query.to_lowercase();
    Choice::ALL.into_iter().filter(|choice| choice.matches(&query)).collect()
}

/// The `@` the caret stands behind, if it starts a word.
fn open_at(text: &str, cursor: usize) -> Option<Open> {
    let prefix = text.get(..cursor)?;
    let start = prefix
        .char_indices()
        .rev()
        .find(|(_, character)| character.is_whitespace())
        .map_or(0, |(at, character)| at + character.len_utf8());
    let word = prefix.get(start..)?.strip_prefix('@')?;
    if word.contains('@') {
        return None;
    }
    Some(Open { at: start, query: word.to_owned() })
}

/// The bytes the mention covers, from its `@` to the caret.
fn mention_range(open: &Open) -> Option<Range<usize>> {
    let end = open.at.checked_add(1)?.checked_add(open.query.len())?;
    Some(open.at..end)
}

/// The word the mention leaves in the prompt, with a space so it does not open again.
fn mention_text(choice: Choice) -> String {
    format!("@{} ", choice.name())
}

/// The chooser, drawn under the prompt of the dialog.
pub(super) fn panel(dialog: &Dialog, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    if !dialog.mentions.is_open() {
        return None;
    }
    let colors = theme(cx).clone();
    let mut list = named(div().flex().flex_col().gap_1(), "assistant-mentions")
        .child(heading("What the prompt mentions", &colors));
    let mut index = 0;
    while let Some(choice) = dialog.mentions.row(index) {
        list = list.child(row(
            format!("assistant-mention-{index}"),
            choice.label(),
            index == dialog.mentions.chosen(),
            cx,
            move |workspace, _window, cx| workspace.assistant_mention_choose(index, cx),
        ));
        index += 1;
    }
    Some(list.into_any_element())
}

impl Workspace {
    /// Follow the prompt of the dialog, so the chooser opens and closes with the letters typed.
    pub(crate) fn assistant_mention_sync(&mut self, cx: &mut Context<Self>) {
        self.follow_prompt(cx);
        cx.notify();
    }

    /// Take a key for the chooser of what the prompt mentions. False while it is closed.
    ///
    /// The keys of a window go to the bindings of the focused view before they reach any key listener, and the
    /// prompt is an editor, which binds Tab, Enter and the arrows. The caller therefore hands the strokes over
    /// from a keystroke interceptor (`App::intercept_keystrokes`) while the dialog is open, and this answers
    /// false so the strokes of a closed chooser reach the editor as usual.
    pub(crate) fn assistant_mention_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.follow_prompt(cx);
        let Some(dialog) = self.toolbar.assistant.dialog.as_mut() else {
            return false;
        };
        let Some(taken) = dialog.mentions.key(keystroke) else {
            return false;
        };
        if let Taken::Insert(choice) = taken {
            let prompt = dialog.prompt.clone();
            dialog.mentions.insert(choice, &prompt, cx);
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
        true
    }

    /// Take the choice at `index`, for a click in the chooser.
    pub(crate) fn assistant_mention_choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(prompt) = self.toolbar.assistant.dialog.as_ref().map(|dialog| dialog.prompt.clone()) else {
            return;
        };
        let Some(dialog) = self.toolbar.assistant.dialog.as_mut() else {
            return;
        };
        let Some(choice) = dialog.mentions.row(index) else {
            return;
        };
        dialog.mentions.insert(choice, &prompt, cx);
        cx.notify();
    }

    /// Read the text and the caret of the prompt into the chooser.
    fn follow_prompt(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.toolbar.assistant.dialog.as_ref().map(|dialog| dialog.prompt.clone()) else {
            return;
        };
        let (text, cursor) = {
            let editor = prompt.read(cx);
            (editor.text().to_owned(), editor.cursor())
        };
        if let Some(dialog) = self.toolbar.assistant.dialog.as_mut() {
            dialog.mentions.sync(&text, cursor);
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::Modifiers;

    use super::*;

    fn key(name: &str, modifiers: Modifiers) -> Keystroke {
        Keystroke { modifiers, key: name.to_owned(), key_char: None }
    }

    fn opened(text: &str) -> Mentions {
        let mut mentions = Mentions::default();
        mentions.sync(text, text.len());
        mentions
    }

    #[test]
    fn an_at_sign_opens_the_three_parts_of_the_note() {
        let mentions = opened("@");
        assert!(mentions.is_open());
        assert_eq!(mentions.row(0), Some(Choice::Selection));
        assert_eq!(mentions.row(1), Some(Choice::Context));
        assert_eq!(mentions.row(2), Some(Choice::Properties));
        assert_eq!(mentions.row(3), None);
        assert_eq!(mentions.chosen(), 0);
    }

    #[test]
    fn an_at_sign_inside_an_address_opens_nothing() {
        assert!(!opened("user@example.com").is_open());
    }

    #[test]
    fn an_at_sign_opens_at_the_start_of_a_word_and_ends_with_it() {
        assert!(opened("@sel").is_open());
        assert!(opened("Shorten this note\n@prop").is_open());
        assert!(!opened("@the text").is_open());
        assert!(!opened("two @ signs").is_open());
    }

    #[test]
    fn the_letters_after_the_at_sign_narrow_the_chooser() {
        let selection = opened("@sel");
        assert!(selection.is_open());
        assert_eq!(selection.row(0), Some(Choice::Selection));
        assert_eq!(selection.row(1), None);
        let context = opened("@text");
        assert!(context.is_open());
        assert_eq!(context.row(0), Some(Choice::Context));
        assert_eq!(context.row(1), None);
        assert_eq!(rows("prop"), vec![Choice::Properties]);
        assert_eq!(rows("around"), vec![Choice::Context]);
        assert_eq!(rows(""), Choice::ALL.to_vec());
        assert!(rows("zzz").is_empty());
        assert!(!opened("@zzz").is_open());
    }

    #[test]
    fn the_arrows_move_through_the_chooser_and_wrap() {
        let mut mentions = opened("@");
        assert_eq!(mentions.key(&key("down", Modifiers::default())), Some(Taken::Moved));
        assert_eq!(mentions.chosen(), 1);
        assert_eq!(mentions.key(&key("down", Modifiers::default())), Some(Taken::Moved));
        assert_eq!(mentions.chosen(), 2);
        assert_eq!(mentions.key(&key("down", Modifiers::default())), Some(Taken::Moved));
        assert_eq!(mentions.chosen(), 0);
        assert_eq!(mentions.key(&key("up", Modifiers::default())), Some(Taken::Moved));
        assert_eq!(mentions.chosen(), 2);
    }

    #[test]
    fn tab_and_enter_take_the_choice_the_arrows_stand_on() {
        let mut mentions = opened("@");
        assert_eq!(mentions.key(&key("tab", Modifiers::default())), Some(Taken::Insert(Choice::Selection)));
        assert!(mentions.is_open(), "the choice is written when it is taken, not when it is chosen");
        let mut mentions = opened("@");
        assert_eq!(mentions.key(&key("down", Modifiers::default())), Some(Taken::Moved));
        assert_eq!(mentions.key(&key("enter", Modifiers::default())), Some(Taken::Insert(Choice::Context)));
    }

    #[test]
    fn shift_tab_moves_back_through_the_chooser() {
        let mut mentions = opened("@");
        assert_eq!(mentions.key(&key("tab", Modifiers::shift())), Some(Taken::Moved));
        assert_eq!(mentions.chosen(), 2);
    }

    #[test]
    fn secondary_enter_belongs_to_the_dialog() {
        let mut mentions = opened("@");
        assert_eq!(mentions.key(&key("enter", Modifiers::secondary_key())), None);
        assert!(mentions.is_open());
    }

    #[test]
    fn escape_gives_the_chooser_up_until_the_letters_change() {
        let mut mentions = opened("@sel");
        assert_eq!(mentions.key(&key("escape", Modifiers::default())), Some(Taken::Dismissed));
        assert!(!mentions.is_open());
        mentions.sync("@sel", 4);
        assert!(!mentions.is_open());
        mentions.sync("@sele", 5);
        assert!(mentions.is_open());
    }

    #[test]
    fn a_closed_chooser_takes_no_key() {
        let mut mentions = Mentions::default();
        for name in ["up", "down", "tab", "enter", "escape"] {
            assert_eq!(mentions.key(&key(name, Modifiers::default())), None);
        }
    }

    #[test]
    fn the_taken_part_is_written_over_the_at_sign_and_its_letters() {
        let mentions = opened("Shorten @sel");
        let open = mentions.open.as_ref().expect("the chooser is open");
        assert_eq!(mention_range(open), Some(8..12));
        assert_eq!(mention_text(Choice::Selection), "@selection ");
        assert_eq!(mention_text(Choice::Properties), "@properties ");
    }
}
