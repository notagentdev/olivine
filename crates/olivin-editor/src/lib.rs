//! The note editor: plain Markdown text.

mod bidi;
#[cfg(test)]
mod bidi_tests;
mod block_drag;
pub mod blocks;
pub mod buffer;
mod carets;
#[cfg(test)]
mod carets_tests;
mod code_colours;
#[cfg(test)]
mod code_colours_tests;
mod completion;
#[cfg(test)]
mod completion_tests;
pub mod display;
mod drawn;
mod find;
#[cfg(test)]
mod find_tests;
pub mod format;
use layout::fold;
#[cfg(test)]
mod code_font_tests;
#[cfg(test)]
mod fold_tests;
#[cfg(test)]
mod format_tests;
mod host;
#[cfg(test)]
mod host_tests;
pub mod host_toolbar;
mod hover;
#[cfg(test)]
mod hover_tests;
mod html;
mod html_block;
#[cfg(test)]
mod html_block_tests;
mod html_paste;
#[cfg(test)]
mod html_paste_tests;
#[cfg(test)]
mod html_tests;
pub mod inline;
pub mod layout;
#[cfg(test)]
mod lead_tests;
mod line_notes;
mod math;
#[cfg(test)]
mod math_tests;
mod occurrence;
#[cfg(test)]
mod occurrence_tests;
mod options;
#[cfg(test)]
mod options_tests;
mod pairs;
#[cfg(test)]
mod pairs_tests;
mod passage;
#[cfg(test)]
mod passage_tests;
#[cfg(test)]
mod properties_tests;
#[cfg(test)]
mod random;
mod reading;
#[cfg(test)]
mod reading_tests;
#[cfg(test)]
mod renumber_tests;
#[cfg(test)]
mod scale_tests;
pub mod snippet;
#[cfg(test)]
mod snippet_tests;
pub mod suggest;
#[cfg(test)]
mod suggest_tests;
#[cfg(test)]
mod tab_width_tests;
mod tasks;
#[cfg(test)]
#[path = "tasks_tests.rs"]
mod tasks_tests;
#[cfg(test)]
mod timing;
mod vim;
#[cfg(test)]
mod vim_tests;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollWheelEvent, SharedString, UTF16Selection, Window, actions, canvas, div, fill, point, px, size,
};
use olivin_core::Link;
use olivin_ui::{FONT_TEXT, theme};

use crate::buffer::{Buffer, byte_to_utf16, utf16_to_byte};
use crate::layout::{Column, Layout, MONOSPACE, PADDING, Style, scaled_text_width};

pub use blocks::embed::{Embed, WebPicture};
pub use blocks::host_block::{HostBlock, HostView};
pub use blocks::table::TableWidths;
pub use completion::Completion;
pub use drawn::Drawn;
pub use format::{EditorCommand, commands};
pub use host::Attachment;
pub use hover::HoveredLink;
pub use html_paste::{HtmlDrag, HtmlSource};
pub use line_notes::LineNote;
pub use options::EditorOptions;
pub use passage::{Mention, PassageSource};
pub use suggest::{SuggestKind, SuggestRequest, Suggestion};
pub use vim::{VimHost, VimMode};

actions!(
    editor,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        Up,
        Down,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        Home,
        End,
        SelectHome,
        SelectEnd,
        DocStart,
        DocEnd,
        SelectDocStart,
        SelectDocEnd,
        SelectAll,
        SelectNextOccurrence,
        Copy,
        Cut,
        Paste,
        PastePlain,
        Undo,
        Redo,
        Save,
        Enter,
        ShiftEnter,
        Tab,
        ShiftTab,
    ]
);

/// Binds the editor keys. Call once at startup.
///
/// The `Editor` keys are the whole set. The `Input` keys are those of a
/// one-line field: no line breaks, no vertical moves, which the view that hosts
/// the field binds itself, and `secondary`-left and -right for the line ends.
pub fn init(cx: &mut App) {
    let mut keys = bindings("Editor");
    keys.extend(bindings("Input"));
    keys.extend(find::bindings());
    keys.extend(suggest::bindings());
    keys.extend(tasks::bindings());
    keys.extend(passage::bindings());
    keys.extend(reading::bindings());
    keys.extend(fold::bindings());
    keys.extend(vim::bindings());
    cx.bind_keys(keys);
}

/// The keys bound in context `context`: `Editor` for a note, `Input` for a one-line field.
fn bindings(context: &str) -> Vec<KeyBinding> {
    let mut keys = vec![
        KeyBinding::new("backspace", Backspace, Some(context)),
        KeyBinding::new("delete", Delete, Some(context)),
        KeyBinding::new("left", Left, Some(context)),
        KeyBinding::new("shift-left", SelectLeft, Some(context)),
        KeyBinding::new("right", Right, Some(context)),
        KeyBinding::new("shift-right", SelectRight, Some(context)),
        KeyBinding::new("alt-left", WordLeft, Some(context)),
        KeyBinding::new("alt-shift-left", SelectWordLeft, Some(context)),
        KeyBinding::new("alt-right", WordRight, Some(context)),
        KeyBinding::new("alt-shift-right", SelectWordRight, Some(context)),
        KeyBinding::new("home", Home, Some(context)),
        KeyBinding::new("shift-home", SelectHome, Some(context)),
        KeyBinding::new("end", End, Some(context)),
        KeyBinding::new("shift-end", SelectEnd, Some(context)),
        KeyBinding::new("secondary-a", SelectAll, Some(context)),
        KeyBinding::new("secondary-c", Copy, Some(context)),
        KeyBinding::new("secondary-x", Cut, Some(context)),
        KeyBinding::new("secondary-v", Paste, Some(context)),
        KeyBinding::new("secondary-shift-v", PastePlain, Some(context)),
        KeyBinding::new("secondary-z", Undo, Some(context)),
        KeyBinding::new("secondary-shift-z", Redo, Some(context)),
        KeyBinding::new("secondary-y", Redo, Some(context)),
        KeyBinding::new("secondary-s", Save, Some(context)),
    ];
    if context == "Input" {
        // A field is one line: `secondary`-left and -right jump to its ends.
        keys.extend([
            KeyBinding::new("secondary-left", Home, Some(context)),
            KeyBinding::new("secondary-shift-left", SelectHome, Some(context)),
            KeyBinding::new("secondary-right", End, Some(context)),
            KeyBinding::new("secondary-shift-right", SelectEnd, Some(context)),
        ]);
    } else {
        // A note moves between lines and breaks them.
        keys.extend([
            KeyBinding::new("up", Up, Some(context)),
            KeyBinding::new("shift-up", SelectUp, Some(context)),
            KeyBinding::new("down", Down, Some(context)),
            KeyBinding::new("shift-down", SelectDown, Some(context)),
            KeyBinding::new("secondary-up", DocStart, Some(context)),
            KeyBinding::new("secondary-shift-up", SelectDocStart, Some(context)),
            KeyBinding::new("secondary-down", DocEnd, Some(context)),
            KeyBinding::new("secondary-shift-down", SelectDocEnd, Some(context)),
            KeyBinding::new("enter", Enter, Some(context)),
            KeyBinding::new("shift-enter", ShiftEnter, Some(context)),
            KeyBinding::new("tab", Tab, Some(context)),
            KeyBinding::new("shift-tab", ShiftTab, Some(context)),
        ]);
    }
    keys.extend(format::bindings(context));
    keys
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum EditorEvent {
    /// The user's folds changed, or an edit moved or opened one.
    FoldsChanged,
    /// The text was edited.
    Changed,
    /// An image was pasted, except in single-line editors and passages.
    Pasted(Attachment),
    /// Files were dropped, except in single-line editors and passages.
    Dropped(Vec<std::path::PathBuf>),
    /// The user asked to save (`secondary-s`).
    SaveRequested,
    /// The user `secondary`-clicked a link. The editor does not resolve it.
    OpenLink(Link),
    /// A picture was clicked while reading; the click goes on as a click into the text.
    OpenPicture(std::path::PathBuf),
    /// A link was followed inside a passage.
    OpenLinkFrom {
        link: Link,
        from: PassageSource,
    },
    /// A suggestion was written into the text, after `Changed`.
    SuggestionTaken {
        request: SuggestRequest,
        suggestion: Suggestion,
    },
    /// The user `secondary`-clicked a link that opens a URL.
    OpenUrl(String),
    /// The embeds of the text are not the ones they were: the host resolves them
    /// again and calls [`Editor::set_embeds`]. Sent after an edit only, never
    /// when the text was set.
    EmbedsChanged,
    /// A visible passage needs its own links resolved, relative to its source.
    PassageEmbedsChanged,
    /// An edit to a note embedded in a passage. The link is relative to that passage.
    NestedEmbedEdited {
        from: olivin_core::VaultPath,
        link: Link,
        text: String,
    },
    /// A named block's language or text changed, or a block was added or removed.
    HostBlocksChanged,
    /// Up was pressed on the first drawn line while a lead is set.
    LeadRequested,
    Suggest(Option<SuggestRequest>),
    Command(String),
    /// A passage in an embedded note, section, or block changed.
    EmbedEdited {
        link: Link,
        text: String,
    },
    /// A passage in the linked mentions changed.
    MentionEdited {
        id: String,
        text: String,
    },
    /// The user opened the note of a linked-mentions group.
    OpenMention(String),
    /// The internal link under the pointer changed: `None` when there is none.
    LinkHovered(Option<HoveredLink>),
    /// The Vim mode changed, also when the Vim keys were turned on or off.
    VimModeChanged,
    /// A Vim command needs the app: another file, a tab, a window.
    Vim(VimHost),
    /// The user set the widths of the columns of a table: the host keeps them for this note.
    TableWidths(Vec<TableWidths>),
    /// As `TableWidths`, for the note a passage shows: the host keeps them for that note.
    TableWidthsFrom {
        widths: Vec<TableWidths>,
        from: PassageSource,
    },
    /// A click on the [`LineNote`] beside `line` (0-based).
    LineNoteClicked(usize),
    /// A press on "Load this picture" (`always_host` false) or "Always from <host>" (true) in the box of the web
    /// picture `address` that has no answer: the host loads it, and with `always_host` every picture of its host.
    LoadWebPicture {
        address: String,
        always_host: bool,
    },
    /// The user chose a status for the task on `line` (0-based) from its checkbox menu (`tasks.rs`). The editor does
    /// not change the text: the host applies the status (done date, recurrence) and edits the line.
    TaskStatus {
        line: usize,
        symbol: char,
    },
}

/// How much of the Markdown source the editor draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Markdown drawn with its syntax left out, as a note opens.
    #[default]
    LivePreview,
    /// Every character of the Markdown source.
    Source,
    /// Drawn as Live Preview draws it with the caret nowhere, and it cannot be edited.
    Reading,
}

pub struct Editor {
    buffer: Buffer,
    focus_handle: FocusHandle,
    layout: Rc<RefCell<Layout>>,
    /// What the blocks keep between frames, shared with the layout.
    state: Rc<RefCell<blocks::State>>,
    /// The text column, in window pixels. Written by the paint pass.
    column: Rc<Cell<Bounds<Pixels>>>,
    scroll: Rc<Cell<Pixels>>,
    /// How far a one-line field is scrolled sideways.
    scroll_x: Rc<Cell<Pixels>>,
    /// Set after an edit or a move, so the next paint scrolls the caret into view.
    reveal: Rc<Cell<bool>>,
    /// `Some` for a one-line field, holding the placeholder shown while it is empty.
    input: Option<SharedString>,
    heading_input: bool,
    lead: Option<HostView>,
    /// The range the IME is composing, in bytes.
    marked: Option<Range<usize>>,
    /// The column a run of up/down keeps.
    column_x: Column,
    selecting: bool,
    block_grip: Option<(usize, bool)>,
    block_drag: Option<(usize, u64)>,
    brush: Option<host_toolbar::Brush>,
    last_format: Option<host_toolbar::Brush>,
    rectangle_from: Option<Point<Pixels>>,
    #[cfg(test)]
    drawn_carets: RefCell<Vec<Bounds<Pixels>>>,
    #[cfg(test)]
    drawn_selections: RefCell<Vec<Bounds<Pixels>>>,
    /// The origin the placeholder was painted at, per frame.
    #[cfg(test)]
    drawn_placeholder: RefCell<Vec<Point<Pixels>>>,
    /// The origin each completion was painted at, per frame.
    #[cfg(test)]
    drawn_completions: RefCell<Vec<Point<Pixels>>>,
    /// The suffix the host offers at the caret, from `completion`.
    completion: Option<completion::Completion>,
    mode: Mode,
    options: EditorOptions,
    scale: f32,
    code_font: Option<SharedString>,
    tab_width: u8,
    /// `:set nowrap`: the lines run past the edge instead of wrapping.
    nowrap: bool,
    /// The reader of the HTML on the system clipboard, when Paste converts it.
    html_paste: Option<HtmlSource>,
    strict_line_breaks: bool,
    center_vertically: bool,
    /// No background and no room around the text: see [`Editor::set_bare`].
    bare: bool,
    /// The find bar, once it was opened.
    find: Option<find::State>,
    highlights: Vec<Range<usize>>,
    scroll_target: Cell<Option<usize>>,
    suggest: suggest::State,
    tasks: tasks::State,
    passages: passage::State,
    reading: reading::State,
    hover: hover::State,
    vim: vim::State,
    line_notes: line_notes::State,
    /// Set while a key of the user changes the text: the lists it touched are numbered again.
    renumber: bool,
}

impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Editor {
    pub fn new(text: String, cx: &mut Context<Self>) -> Self {
        code_colours::attach(cx);
        let layout = Layout::new();
        let state = layout.state();
        let editor = Self {
            buffer: Buffer::new(text),
            focus_handle: cx.focus_handle(),
            layout: Rc::new(RefCell::new(layout)),
            state,
            column: Rc::new(Cell::new(Bounds::new(point(px(0.), px(0.)), size(px(0.), px(0.))))),
            scroll: Rc::new(Cell::new(px(0.))),
            scroll_x: Rc::new(Cell::new(px(0.))),
            reveal: Rc::new(Cell::new(true)),
            input: None,
            heading_input: false,
            lead: None,
            marked: None,
            column_x: Column::default(),
            selecting: false,
            block_grip: None,
            block_drag: None,
            brush: None,
            last_format: None,
            rectangle_from: None,
            #[cfg(test)]
            drawn_carets: RefCell::default(),
            #[cfg(test)]
            drawn_selections: RefCell::default(),
            #[cfg(test)]
            drawn_placeholder: RefCell::default(),
            #[cfg(test)]
            drawn_completions: RefCell::default(),
            completion: None,
            mode: Mode::LivePreview,
            options: EditorOptions::default(),
            scale: 1.,
            code_font: None,
            tab_width: 4,
            nowrap: false,
            html_paste: None,
            strict_line_breaks: false,
            center_vertically: false,
            bare: false,
            find: None,
            highlights: Vec::new(),
            scroll_target: Cell::new(None),
            suggest: suggest::State::default(),
            tasks: tasks::State::default(),
            passages: passage::State::default(),
            reading: reading::State::default(),
            hover: hover::State::default(),
            vim: vim::State::default(),
            line_notes: line_notes::State::default(),
            renumber: false,
        };
        editor.web_pictures();
        editor
    }

    /// A one-line input field: no wrapping, no styles, `placeholder` shown muted
    /// while it is empty. Its key context is `Input`; the host binds `enter`,
    /// `escape`, `up`, `down` and `tab` for it.
    pub fn single_line(text: String, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        let mut editor = Self::new(text, cx);
        editor.input = Some(placeholder.into());
        editor
    }

    /// A masked one-line field. Only `text()` exposes the value, not copy or cut.
    pub fn password(placeholder: &str, cx: &mut Context<Self>) -> Self {
        let editor = Self::single_line(String::new(), placeholder.to_owned(), cx);
        editor.layout.borrow_mut().password = true;
        editor
    }

    /// A one-line field drawn as a level-one heading, scaled with note text and
    /// read-only in Reading mode.
    pub fn single_line_heading(text: String, cx: &mut Context<Self>) -> Self {
        let mut editor = Self::single_line(text, "", cx);
        editor.heading_input = true;
        editor.layout.borrow_mut().heading_input = true;
        editor
    }

    /// Whether this is a one-line input field.
    fn is_input(&self) -> bool {
        self.input.is_some()
    }

    /// How much of the Markdown source is drawn.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Switches between Live Preview, the Markdown source and the reading view. Ordinary one-line
    /// fields have no modes. The text, the caret, the selection and the undo history stay.
    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if (self.is_input() && !self.heading_input) || self.mode == mode {
            return;
        }
        let joins_change = self.strict_line_breaks && (reading::on(self.mode) || reading::on(mode));
        let previous_vim = self.vim_mode();
        self.tasks.menu = None;
        self.mode = mode;
        self.vim_view_changed(previous_vim, cx);
        self.set_passage_modes(mode, cx);
        self.column_x.reset();
        self.release_completion();
        // Preserve the text at the top when switching between joined and source lines.
        self.reveal.set(!reading::on(mode) && !joins_change);
        if reading::on(mode) {
            self.brush = None;
            self.update_suggestions(cx);
        }
        cx.notify();
    }

    /// Scales the note's text and maximum column width, and headings in one-line fields.
    pub fn set_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if (self.is_input() && !self.heading_input) || !scale.is_finite() || scale <= 0. {
            return;
        }
        if self.scale != scale {
            self.scale = scale;
            cx.notify();
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The family code is drawn in. `None`: the monospace family of the platform.
    pub fn set_code_font(&mut self, family: Option<SharedString>, cx: &mut Context<Self>) {
        if self.code_font == family {
            return;
        }
        self.code_font = family;
        self.set_passage_code_font(cx);
        cx.notify();
    }

    /// The configured code family, before applying the platform default.
    pub fn code_font(&self) -> Option<&SharedString> {
        self.code_font.as_ref()
    }

    /// Sets the visual tab stop interval in spaces, without changing the source.
    pub fn set_tab_width(&mut self, columns: u8, cx: &mut Context<Self>) {
        let columns = columns.max(1);
        if self.tab_width != columns {
            self.tab_width = columns;
            self.set_passage_tab_width(cx);
            cx.notify();
        }
    }

    pub fn tab_width(&self) -> u8 {
        self.tab_width
    }

    /// `:set nowrap`: draws the lines unwrapped.
    pub fn nowrap(&self) -> bool {
        self.nowrap
    }

    pub fn set_nowrap(&mut self, wrap: bool, cx: &mut Context<Self>) {
        let nowrap = !wrap;
        if self.nowrap != nowrap {
            self.nowrap = nowrap;
            cx.notify();
        }
    }

    /// The name the Vim keys know the note by, for the `%` register.
    pub fn set_vim_name(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        self.vim.name = name;
        let _ = cx;
    }

    /// Draws CommonMark soft breaks as spaces in the Reading view only.
    pub fn set_strict_line_breaks(&mut self, strict: bool, cx: &mut Context<Self>) {
        if self.strict_line_breaks != strict {
            self.strict_line_breaks = strict;
            self.set_passage_strict_line_breaks(cx);
            cx.notify();
        }
    }

    pub fn strict_line_breaks(&self) -> bool {
        self.strict_line_breaks
    }

    /// The inherited family used in the most recent text layout.
    pub fn shaped_text_family(&self) -> Option<SharedString> {
        self.layout.borrow().text_family()
    }

    /// Centers a short note vertically. Longer notes scroll as usual.
    pub fn set_center_vertically(&mut self, center: bool, cx: &mut Context<Self>) {
        if !self.is_input() && self.center_vertically != center {
            self.center_vertically = center;
            cx.notify();
        }
    }

    /// A bare editor paints no background, no scroll bar and no line numbers, and keeps no room around its text:
    /// the text starts at its own top left corner and is as wide as the editor. Off by default.
    pub fn set_bare(&mut self, bare: bool, cx: &mut Context<Self>) {
        if self.bare != bare {
            self.bare = bare;
            cx.notify();
        }
    }

    /// The room kept around the text: none in a bare editor, `PADDING` otherwise.
    pub(crate) fn padding(&self) -> Pixels {
        px(if self.bare { 0. } else { PADDING })
    }

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    /// Changes whenever this editor's text changes. Compare only within the same editor.
    pub fn text_version(&self) -> u64 {
        self.buffer.version()
    }

    /// Replaces the whole text, e.g. after the file changed on disk.
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        let version = self.buffer.version();
        self.tasks.menu = None;
        self.buffer.set_text(text);
        if self.buffer.version() != version {
            self.folds_after_edit(true, cx);
            self.place_initial_caret_after_properties();
        }
        // The blocks keep what they drew of the text that is gone no longer.
        self.reset_blocks();
        self.refresh_host_blocks();
        self.marked = None;
        self.release_completion();
        self.column_x.reset();
        self.reveal.set(true);
        self.update_suggestions(cx);
        cx.notify();
    }

    /// Puts the caret after the last character, without a selection. Emits no
    /// event and records no undo step.
    pub fn move_to_end(&mut self, cx: &mut Context<Self>) {
        self.buffer.collapse();
        let from = self.buffer.cursor();
        self.buffer.doc_end(false);
        self.moved(from, cx);
    }

    /// Puts the caret at byte `offset`, clamped to the text and back to a
    /// character boundary, with no selection. Emits nothing.
    pub fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.buffer.collapse();
        let from = self.buffer.cursor();
        let offset = self.buffer.clamp_offset(offset);
        self.buffer.move_to(offset, false);
        self.moved(from, cx);
    }

    /// Puts one caret at the start of the text and takes focus.
    pub fn focus_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.buffer.collapse();
        self.buffer.move_to(0, false);
        self.after_move(cx);
        self.scroll.set(px(0.));
        self.reveal.set(false);
        window.focus(&self.focus_handle);
    }

    /// Selects the whole text. Emits nothing.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let from = self.buffer.cursor();
        self.buffer.select_all();
        self.moved(from, cx);
    }

    fn after_edit(&mut self, changed: bool, cx: &mut Context<Self>) {
        self.tasks.menu = None;
        if changed {
            self.block_drag = None;
            self.block_grip = None;
        }
        if changed && self.renumber && self.options.smart_lists {
            self.numbers_again(cx);
        }
        self.folds_after_edit(changed, cx);
        self.state.borrow_mut().code.advance(&self.buffer);
        self.state.borrow_mut().diagram.advance(&self.buffer);
        self.marked = None;
        self.release_completion();
        self.column_x.reset();
        self.buffer.reset_columns();
        self.reveal.set(true);
        if changed {
            cx.emit(EditorEvent::Changed);
            self.embeds_changed(cx);
            self.host_blocks_changed(cx);
        }
        self.update_suggestions(cx);
        cx.notify();
    }

    /// After a move that changes no text: the block of the line the caret ends
    /// on may pull it back (see `blocks`, place 4).
    fn moved(&mut self, from: usize, cx: &mut Context<Self>) {
        self.clamped(from);
        self.after_move(cx);
    }

    fn after_move(&mut self, cx: &mut Context<Self>) {
        self.reveal_folds(cx);
        self.finish_move(cx);
    }

    fn finish_move(&mut self, cx: &mut Context<Self>) {
        self.marked = None;
        self.release_completion();
        self.column_x.reset();
        self.buffer.reset_columns();
        self.reveal.set(true);
        self.update_suggestions(cx);
        cx.notify();
    }

    /// Lets the block of the line the caret moved onto pull it back.
    fn clamped(&mut self, from: usize) {
        let to = self.buffer.cursor();
        let extend = self.buffer.has_selection();
        let mut allowed = self.layout.borrow_mut().allowed(self.buffer.text(), from, to);
        if !extend {
            allowed = self.layout.borrow_mut().past_box(self.buffer.text(), allowed);
        }
        if allowed != to {
            self.buffer.move_to(allowed, extend);
        }
    }

    /// One step back. Before the text of a task is its box, so the step goes to the line above.
    fn step_back(&mut self, step: impl Fn(&mut Buffer), cx: &mut Context<Self>) {
        let mut carets = Vec::new();
        self.at_carets(|editor, _, _| {
            let at = editor.buffer.cursor();
            let text = editor.buffer.text();
            let first = !text.get(..at).unwrap_or_default().contains('\n');
            let boxed = at.checked_sub(1).is_some_and(|before| {
                text.is_char_boundary(before) && editor.layout.borrow_mut().past_box(text, before) == at
            });
            if boxed && !editor.buffer.has_selection() {
                carets.push((at, first));
            }
            false
        });
        self.move_carets(
            |buffer| match carets.iter().find(|(at, _)| *at == buffer.cursor() && !buffer.has_selection()) {
                Some((_, true)) => {}
                Some((_, false)) => {
                    buffer.line_start(false);
                    buffer.left(false);
                }
                None => step(buffer),
            },
            cx,
        );
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        if reading::on(self.mode) {
            return;
        }
        if self.table_clear(cx) {
            return;
        }
        let changed = self.at_carets(|editor, _, _| {
            if !editor.buffer.has_selection()
                && let Some(options) = editor.pair_options()
                && let Some(range) = pairs::backspace(editor.text(), editor.cursor(), options)
                && editor.layout.borrow_mut().pair_backspace_allowed(editor.text(), editor.cursor())
            {
                return editor.buffer.replace_range(range, "");
            }
            match editor.keys().backspace {
                Some(edit) => editor.apply(edit),
                None => editor.buffer.delete_backward(),
            }
        });
        self.after_key(changed, cx);
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        if reading::on(self.mode) {
            return;
        }
        if self.table_clear(cx) {
            return;
        }
        let changed = self.at_carets(|editor, _, _| match editor.keys().delete {
            Some(edit) => editor.apply(edit),
            None => editor.buffer.delete_forward(),
        });
        self.after_key(changed, cx);
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let steps = self.visual_steps(false);
        self.step_back(
            move |buffer| match steps.iter().find(|(from, _)| *from == buffer.cursor()) {
                Some((_, to)) => buffer.move_to(*to, false),
                None => buffer.left(false),
            },
            cx,
        );
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.sideways(false, true, cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        self.sideways(true, false, cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.sideways(true, true, cx);
    }

    /// Where one column to a side of each caret lands, as the line is drawn: a
    /// line read right to left puts the next byte to the left of the caret.
    fn visual_steps(&mut self, right: bool) -> Vec<(usize, usize)> {
        let mut steps = Vec::new();
        self.at_carets(|editor, _, _| {
            let at = editor.buffer.cursor();
            if !editor.buffer.has_selection()
                && let Some(to) = editor.layout.borrow().visual_neighbour(at, right)
            {
                steps.push((at, to));
            }
            false
        });
        steps
    }

    /// One column across the drawn text, to the side `right` names.
    fn sideways(&mut self, right: bool, extend: bool, cx: &mut Context<Self>) {
        let steps = self.visual_steps(right);
        self.move_carets(
            |buffer| match steps.iter().find(|(from, _)| *from == buffer.cursor()) {
                Some((_, to)) => buffer.move_to(*to, extend),
                None if right => buffer.right(extend),
                None => buffer.left(extend),
            },
            cx,
        );
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.step_back(|buffer| buffer.word_left(false), cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.move_carets(|buffer| buffer.word_left(true), cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.move_carets(|buffer| buffer.word_right(false), cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.move_carets(|buffer| buffer.word_right(true), cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_carets(|buffer| buffer.line_start(false), cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.move_carets(|buffer| buffer.line_start(true), cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_carets(|buffer| buffer.line_end(false), cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.move_carets(|buffer| buffer.line_end(true), cx);
    }

    fn doc_start(&mut self, _: &DocStart, _: &mut Window, cx: &mut Context<Self>) {
        if reading::on(self.mode) {
            return self.scroll_to_edge(false, cx);
        }
        self.move_carets(|buffer| buffer.doc_start(false), cx);
    }

    fn select_doc_start(&mut self, _: &SelectDocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.move_carets(|buffer| buffer.doc_start(true), cx);
    }

    fn doc_end(&mut self, _: &DocEnd, _: &mut Window, cx: &mut Context<Self>) {
        if reading::on(self.mode) {
            return self.scroll_to_edge(true, cx);
        }
        self.move_carets(|buffer| buffer.doc_end(false), cx);
    }

    fn select_doc_end(&mut self, _: &SelectDocEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.move_carets(|buffer| buffer.doc_end(true), cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if self.move_status(-1, cx) {
            return;
        }
        if reading::on(self.mode) {
            return self.scroll_lines(-1., cx);
        }
        if self.suggest_move(-1, cx) {
            return;
        }
        if self.lead.is_some() && self.layout.borrow().line_target(self.buffer.cursor(), -1.).is_none() {
            self.scroll.set(px(0.));
            self.reveal.set(false);
            cx.emit(EditorEvent::LeadRequested);
            cx.notify();
            return;
        }
        self.move_vertical(-1., false, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(-1., true, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if self.move_status(1, cx) {
            return;
        }
        if reading::on(self.mode) {
            return self.scroll_lines(1., cx);
        }
        if self.suggest_move(1, cx) {
            return;
        }
        self.move_vertical(1., false, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(1., true, cx);
    }

    /// Moves the caret one line up (`direction` -1) or down (1), keeping the
    /// column of the first move of the run on short lines. Off the first line
    /// it goes to the start of the text, off the last line to its end.
    fn move_vertical(&mut self, direction: f32, extend: bool, cx: &mut Context<Self>) {
        let multiple = self.buffer.multiple();
        self.at_carets(|editor, _, _| {
            let cursor = editor.buffer.cursor();
            let mut active = editor.buffer.active();
            let offset = {
                let layout = editor.layout.borrow();
                match layout.line_target(cursor, direction) {
                    Some(layout::LineTarget::Offset(offset)) => offset,
                    Some(layout::LineTarget::Y(y)) => {
                        let actual_x = layout.caret(cursor).x;
                        let x = if multiple || active.column.is_some() {
                            px(*active.column.get_or_insert(f32::from(actual_x)))
                        } else {
                            editor.column_x.x(actual_x)
                        };
                        layout.vertical_index(point(x, y), direction)
                    }
                    None if direction < 0. => layout.fold.visible_offset(0),
                    None => layout.fold.vertical_end(editor.buffer.text().len(), extend),
                }
            };
            editor.buffer.activate(active);
            editor.buffer.move_to(offset, extend);
            editor.clamped(cursor);
            false
        });
        self.reveal_folds(cx);
        // The caret may be clamped on a short line; the run keeps aiming for `x`.
        self.marked = None;
        self.reveal.set(true);
        self.update_suggestions(cx);
        cx.notify();
    }

    fn enter(&mut self, _: &Enter, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = &self.tasks.menu {
            return self.choose_status(menu.selected, cx);
        }
        if reading::on(self.mode) {
            return;
        }
        if self.suggest_take(cx) {
            return;
        }
        // A block that owns a container says what its next line starts with.
        let changed = self.at_carets(|editor, _, _| {
            if !editor.options.smart_lists && editor.layout.borrow_mut().list_item_at(editor.text(), editor.cursor()) {
                return editor.insert_raw("\n");
            }
            match editor.keys().enter {
                Some(edit) => editor.apply(edit),
                None => editor.insert_raw("\n"),
            }
        });
        self.after_key(changed, cx);
    }

    fn shift_enter(&mut self, _: &ShiftEnter, _: &mut Window, cx: &mut Context<Self>) {
        if reading::on(self.mode) {
            return;
        }
        let changed = self.at_carets(|editor, _, _| match editor.keys().shift_enter {
            Some(edit) => editor.apply(edit),
            None => editor.insert_raw("\n"),
        });
        self.after_edit(changed, cx);
    }

    fn tab(&mut self, _: &Tab, _: &mut Window, cx: &mut Context<Self>) {
        if reading::on(self.mode) {
            return;
        }
        if self.suggest_take(cx) {
            return;
        }
        if self.take_completion(cx) {
            return;
        }
        let changed = self.at_carets(|editor, _, _| match editor.keys().tab {
            Some(edit) => editor.apply(edit),
            None => editor.insert_raw(if editor.options.indent_with_tabs { "\t" } else { "    " }),
        });
        self.after_key(changed, cx);
    }

    fn shift_tab(&mut self, _: &ShiftTab, _: &mut Window, cx: &mut Context<Self>) {
        if reading::on(self.mode) {
            return;
        }
        let changed = self.at_carets(|editor, _, _| editor.keys().shift_tab.is_some_and(|edit| editor.apply(edit)));
        self.after_key(changed, cx);
    }

    /// What the block of the caret's line does with the keys (see `blocks`).
    fn keys(&self) -> blocks::Keys {
        let selection = self.buffer.selection();
        self.layout.borrow_mut().keys(self.buffer.text(), self.buffer.cursor(), selection.as_ref())
    }

    /// Makes the edit a block asked for, in place of the editor's own.
    pub(crate) fn apply(&mut self, edit: blocks::Edit) -> bool {
        match edit {
            blocks::Edit::Insert(text) => self.insert_raw(&text),
            blocks::Edit::DeleteBefore(len) => {
                let end = self.buffer.cursor();
                let Some(start) = end.checked_sub(len) else { return false };
                self.buffer.replace_range(start..end, "")
            }
            blocks::Edit::Replace { range, text, select } => {
                let text = self.sanitised(&text);
                let changed = self.buffer.replace_range(range, &text);
                self.buffer.select(select);
                changed
            }
            blocks::Edit::Select(range) => {
                self.buffer.select(range);
                false
            }
        }
    }
    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if reading::on(self.mode) {
            return;
        }
        let changed = self.buffer.undo();
        self.after_edit(changed, cx);
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if reading::on(self.mode) {
            return;
        }
        let changed = self.buffer.redo();
        self.after_edit(changed, cx);
    }

    fn select_all_key(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all(cx);
        self.paint_brush(cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.layout.borrow().password {
            return;
        }
        if self.table_copy(false, cx) {
            return;
        }
        if self.buffer.multiple() {
            self.copy_selections(cx);
            return;
        }
        let Some(text) = self.buffer.selection().and_then(|range| self.buffer.text().get(range)) else {
            if !reading::on(self.mode) {
                self.copy_line(cx);
            }
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if self.layout.borrow().password || reading::on(self.mode) {
            return;
        }
        if self.table_copy(true, cx) {
            return;
        }
        if self.buffer.multiple() {
            self.copy_selections(cx);
            let changed = self.at_carets(|editor, _, _| editor.buffer.delete_selection());
            self.after_key(changed, cx);
            return;
        }
        if !self.buffer.has_selection() && self.cut_line(cx) {
            return;
        }
        if let Some(text) = self.buffer.selection().and_then(|range| self.buffer.text().get(range)) {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        }
        let changed = self.buffer.delete_selection();
        self.after_key(changed, cx);
    }

    fn copy_selections(&self, cx: &mut Context<Self>) {
        let text =
            self.selections().into_iter().filter_map(|range| self.text().get(range)).collect::<Vec<_>>().join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if reading::on(self.mode) {
            return;
        }
        if self.table_paste(cx) {
            return;
        }
        self.renumber = true;
        self.paste_from_clipboard(false, cx);
        self.renumber = false;
    }

    fn paste_plain(&mut self, _: &PastePlain, _: &mut Window, cx: &mut Context<Self>) {
        if reading::on(self.mode) {
            return;
        }
        if self.table_paste(cx) {
            return;
        }
        self.renumber = true;
        self.paste_from_clipboard(true, cx);
        self.renumber = false;
    }

    fn save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(EditorEvent::SaveRequested);
    }

    fn wheel(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.passages.is_child() {
            return;
        }
        // The delta moves the content, `scroll` is how far down the content starts: the signs are opposite.
        let delta = event.delta.pixel_delta(window.line_height());
        if self.is_input() {
            self.scroll_x.set((self.scroll_x.get() - delta.x).max(px(0.)));
        } else {
            self.scroll.set((self.scroll.get() - delta.y).max(px(0.)));
        }
        self.reveal.set(false);
        self.hover_again(cx);
        cx.notify();
    }

    fn scroll_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let reader = cx.entity();
        let writer = reader.clone();
        let source = olivin_ui::ScrollSource::custom(
            move |cx| {
                let editor = reader.read(cx);
                let area = editor.suggest.bounds.get();
                let margin =
                    if editor.center_vertically { (editor.padding() * 2.).min(area.size.height) } else { px(0.) };
                (area, editor.content_height().unwrap_or_default() + margin, editor.scroll.get())
            },
            move |offset, cx| {
                writer.update(cx, |editor, cx| {
                    editor.scroll.set(offset);
                    editor.reveal.set(false);
                    editor.hover_again(cx);
                    cx.notify();
                })
            },
        );
        olivin_ui::scrollbar(("editor-bar", cx.entity_id()), gpui::Axis::Vertical, source)
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.hover_end(cx);
        if self.table_mouse_down(event, window, cx) {
            return;
        }
        if self.line_note_click(event, cx) || self.in_gutter(event.position.x) {
            return;
        }
        let can_add = !reading::on(self.mode) && !self.passages.is_child() && !self.vim_command_mode();
        if event.button == MouseButton::Middle {
            if self.cancel_brush(cx) {
                return;
            }
            if can_add {
                self.passage_mouse_down(window, cx);
                window.focus(&self.focus_handle);
                self.rectangle_from = Some(self.document_point(event.position));
                self.selecting = false;
            }
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        self.passage_mouse_down(window, cx);
        window.focus(&self.focus_handle);
        if can_add && !self.bare && !self.is_input() && self.over_grip(event.position.x) {
            self.selecting = false;
            self.track_block(event.position, cx);
            self.block_drag = self.block_grip.map(|(line, _)| (line, self.buffer.version()));
            cx.notify();
            return;
        }
        self.reading_down(event);
        let alt = event.modifiers.alt && !event.modifiers.secondary() && can_add;
        let position = self.document_point(event.position);
        if alt && event.modifiers.shift {
            self.rectangle_from = Some(position);
            self.selecting = false;
            self.select_rectangle(position, position, cx);
            return;
        }
        let add_caret = alt && !self.layout.borrow().blocks_extra_caret(position);
        let collapsed = !event.modifiers.secondary() && !add_caret && self.buffer.collapse();
        if !add_caret && self.clicked(event, cx) {
            if collapsed {
                self.after_move(cx);
            }
            return;
        }
        let from = self.buffer.cursor();
        let offset = self.offset_for(event.position);
        if event.modifiers.secondary() {
            // A `secondary`-click opens a link and leaves the caret where it is.
            let (url, link) = {
                let layout = self.layout.borrow();
                let text = self.buffer.text();
                (layout.url_at(text, offset), layout.link_at(text, offset))
            };
            if let Some(url) = url {
                cx.emit(EditorEvent::OpenUrl(url));
                return;
            }
            if let Some(link) = link {
                cx.emit(EditorEvent::OpenLink(link));
                return;
            }
        }
        if add_caret {
            self.buffer.toggle_caret(offset);
            self.after_move(cx);
            return;
        }
        self.buffer.collapse();
        if event.modifiers.shift {
            self.buffer.move_to(offset, true);
        } else if event.click_count >= 2 {
            self.selecting = false;
            self.buffer.select_word_at(offset);
            let selection = self.selection();
            let start = self.layout.borrow().fold.visible_offset(selection.start);
            if start != selection.start {
                self.buffer.select(start..selection.end.max(start));
            }
        } else {
            self.selecting = true;
            self.buffer.move_to(offset, false);
        }
        self.moved(from, cx);
        self.vim_mouse(false, cx);
        if !self.selecting {
            self.paint_brush(cx);
        }
    }

    /// A right click: the block of the line under the pointer may claim it.
    fn right_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Right || self.in_gutter(event.position.x) {
            return;
        }
        if self.cancel_brush(cx) {
            cx.stop_propagation();
            return;
        }
        self.passage_mouse_down(window, cx);
        window.focus(&self.focus_handle);
        self.point_at_drawn(event.position, window);
        // A block that takes the click opens its own menu: none of what is around the editor opens over it.
        if self.clicked(event, cx) {
            cx.stop_propagation();
        }
    }

    fn in_gutter(&self, x: Pixels) -> bool {
        let left = self.column.get().left();
        x < left && x >= left - self.layout.borrow().gutter_width()
    }

    /// Asks the block of the line under the pointer what the click does (see
    /// `blocks`, place 8). Answers whether the block handled it.
    fn clicked(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        let origin = self.text_origin(self.column.get());
        let position = point(event.position.x - origin.x, event.position.y - origin.y);
        if self.fold_click(position, event, cx) {
            return true;
        }
        let answer =
            self.layout.borrow().click_with_tasks(position, event.button, event.modifiers, Some(&mut self.tasks));
        if self.tasks.menu.is_some() {
            self.suggest.dismissed = true;
            cx.stop_propagation();
        }
        if reading::on(self.mode) {
            return self.reading_answer(answer, cx);
        }
        match answer {
            blocks::Answer::Pass => false,
            blocks::Answer::Repaint => {
                cx.notify();
                true
            }
            blocks::Answer::Edit(edit) => {
                let changed = self.apply(edit);
                self.after_edit(changed, cx);
                true
            }
            blocks::Answer::Event(event) => {
                cx.emit(event);
                true
            }
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.button == MouseButton::Left && self.finish_block_drag(event.position, cx) {
            return;
        }
        if self.table_mouse_up(event, cx) {
            return;
        }
        if std::mem::take(&mut self.selecting) {
            self.paint_brush(cx);
        }
        if let Some(from) = self.rectangle_from.take() {
            self.select_rectangle(from, self.document_point(event.position), cx);
        }
        self.reading_up(event, cx);
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.track_block(event.position, cx);
        if self.block_drag.is_some() {
            return;
        }
        if self.table_mouse_move(event, cx) {
            return;
        }
        self.hover_move(event, cx);
        self.reading_hover(event.position, cx);
        self.fold_hover(event.position, cx);
        self.line_note_hover(event.position, cx);
        if let Some(from) = self.rectangle_from {
            self.select_rectangle(from, self.document_point(event.position), cx);
            return;
        }
        if !self.selecting {
            return;
        }
        let from = self.buffer.cursor();
        let offset = self.offset_for(event.position);
        self.buffer.move_to(offset, true);
        self.moved(from, cx);
        self.vim_mouse(true, cx);
    }

    fn select_rectangle(&mut self, from: Point<Pixels>, to: Point<Pixels>, cx: &mut Context<Self>) {
        let carets = self.layout.borrow().rectangle(from, to);
        if carets.is_empty() {
            if !self.buffer.collapse() && !self.buffer.has_selection() {
                return;
            }
            self.buffer.move_to(self.buffer.cursor(), false);
        } else {
            self.buffer.set_carets(carets);
        }
        self.after_move(cx);
        self.reveal.set(false);
    }

    /// Inserts `text` in place of the selection, or at the caret. The block of
    /// the line may claim it (see `blocks`, place 3).
    fn insert_typed(&mut self, text: &str, options: Option<EditorOptions>) -> bool {
        if self.buffer.multiple() {
            return self.insert_many(|_| text, options);
        }
        let text = self.sanitised(text);
        let edit = self.layout.borrow_mut().typed_key(self.text(), &text, self.selection(), options);
        if let Some(edit) = edit {
            return self.apply_typed(edit);
        }
        self.insert_raw(&text)
    }

    fn insert_many<'a>(&mut self, text: impl Fn(usize) -> &'a str, options: Option<EditorOptions>) -> bool {
        let inputs =
            self.selections().into_iter().enumerate().map(|(index, range)| (self.sanitised(text(index)), range));
        let mut edits = self.layout.borrow_mut().typed_many(self.text(), inputs, options);
        self.at_carets(|editor, index, _| {
            if let Some(edit) = edits.get_mut(index).and_then(Option::take) {
                editor.apply_typed(edit)
            } else {
                let typed = editor.sanitised(text(index));
                editor.insert_raw(&typed)
            }
        })
    }

    fn apply_typed(&mut self, edit: layout::TypedEdit) -> bool {
        match edit {
            layout::TypedEdit::Block(edit) => self.apply(edit),
            layout::TypedEdit::Pair(pairs::Edit { insert, select }) => {
                let range = self.selection();
                let backward = !range.is_empty() && self.cursor() == range.start;
                let changed = insert.is_some_and(|text| self.buffer.replace_range(range, &text));
                if backward {
                    self.buffer.move_to(select.end, false);
                    self.buffer.move_to(select.start, true);
                } else {
                    self.buffer.select(select);
                }
                changed
            }
        }
    }

    /// Inserts `text` as it is: what a key the editor does not hand to a block
    /// does.
    fn insert_raw(&mut self, text: &str) -> bool {
        match self.buffer.selection() {
            Some(range) => self.buffer.replace_range(range, text),
            None => self.buffer.insert(text),
        }
    }

    /// The text a one-line field accepts: a line break becomes a space.
    fn sanitised<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if !self.is_input() || !text.contains(['\n', '\r']) {
            return Cow::Borrowed(text);
        }
        let mut one_line = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    one_line.push(' ');
                }
                '\n' => one_line.push(' '),
                _ => one_line.push(ch),
            }
        }
        Cow::Owned(one_line)
    }

    /// The room above the first line of the text, in window pixels: none in a
    /// child, half of what is left of the height of the field after one line in
    /// a one-line field, `PADDING` in a note.
    fn top_space(&self, height: Pixels) -> Pixels {
        if self.passages.is_child() {
            px(0.)
        } else if self.is_input() {
            ((height - self.layout.borrow().line_height()) / 2.).max(px(0.))
        } else {
            self.padding()
        }
    }

    /// The top left corner of the text, in window pixels.
    fn text_origin(&self, column: Bounds<Pixels>) -> Point<Pixels> {
        point(
            column.left() - self.scroll_x.get(),
            column.top() + self.top_space(column.size.height) - self.scroll.get(),
        )
    }

    /// The text offset under a point in window pixels.
    fn offset_for(&self, position: Point<Pixels>) -> usize {
        self.layout.borrow().index_for_point(self.document_point(position))
    }

    fn document_point(&self, position: Point<Pixels>) -> Point<Pixels> {
        let text = self.text_origin(self.column.get());
        point(position.x - text.x, position.y - text.y)
    }

    fn compose_at_carets(&mut self, range: Option<Range<usize>>, text: &str) -> bool {
        let marked_len = self.marked.as_ref().map(Range::len);
        self.caret_pass(marked_len.is_some(), |editor, _, main| {
            let end = editor.cursor();
            let target = if main { range.clone() } else { None }
                .or_else(|| marked_len.map(|len| end.saturating_sub(len)..end))
                .unwrap_or_else(|| editor.selection());
            editor.buffer.replace_range(target, text)
        })
    }

    /// The byte range of an IME range, in UTF-16 units.
    fn byte_range(&self, range_utf16: Range<usize>) -> Range<usize> {
        let text = self.buffer.text();
        utf16_to_byte(text, range_utf16.start)..utf16_to_byte(text, range_utf16.end)
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        if self.layout.borrow().password {
            return None;
        }
        let text = self.buffer.text();
        let range = self.byte_range(range_utf16);
        let range = range.start..range.end.min(text.len());
        *actual_range = Some(byte_to_utf16(text, range.start)..byte_to_utf16(text, range.end));
        text.get(range).map(str::to_string)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let text = self.buffer.text();
        let reversed = self.buffer.anchor() > self.buffer.cursor();
        let selection = self.buffer.selection();
        let range = selection.unwrap_or_else(|| {
            let caret = self.buffer.cursor();
            caret..caret
        });
        let range = byte_to_utf16(text, range.start)..byte_to_utf16(text, range.end);
        Some(UTF16Selection { range, reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let text = self.buffer.text();
        let marked = self.marked.clone()?;
        Some(byte_to_utf16(text, marked.start)..byte_to_utf16(text, marked.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if reading::on(self.mode) {
            return;
        }
        if self.vim_line_input(new_text, cx) || self.vim_drop_input() {
            return;
        }
        if range_utf16.is_none() && self.marked.is_none() {
            // R: the characters under the caret are overwritten.
            if let Some(range) = self.vim_type(new_text, cx) {
                let changed = self.buffer.replace_range(range, new_text);
                self.after_edit(changed, cx);
                return;
            }
            // Text typed at the caret: the block of the line may claim it.
            let changed = self.insert_typed(new_text, self.pair_options());
            self.after_edit(changed, cx);
            return;
        }
        let range = match range_utf16 {
            Some(range) => Some(self.byte_range(range)),
            None => self.marked.clone().or_else(|| self.buffer.selection()),
        };
        let new_text = self.sanitised(new_text);
        let changed = if self.buffer.multiple() {
            self.compose_at_carets(range, &new_text)
        } else {
            match range {
                Some(range) if !range.is_empty() => self.buffer.replace_range(range, &new_text),
                _ => self.buffer.insert(&new_text),
            }
        };
        self.after_edit(changed, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if reading::on(self.mode) || self.vim_drop_input() {
            return;
        }
        let range = match range_utf16 {
            Some(range) => self.byte_range(range),
            None => {
                let fallback = self.marked.clone().or_else(|| self.buffer.selection());
                fallback.unwrap_or_else(|| {
                    let caret = self.buffer.cursor();
                    caret..caret
                })
            }
        };
        let new_text = self.sanitised(new_text);
        let (changed, start) = if self.buffer.multiple() {
            let changed = self.compose_at_carets(Some(range), &new_text);
            self.buffer.keep_composing(changed);
            (changed, self.buffer.cursor().saturating_sub(new_text.len()))
        } else {
            let start = range.start;
            (self.buffer.compose(range, &new_text), start)
        };
        self.folds_after_edit(changed, cx);
        self.state.borrow_mut().code.advance(&self.buffer);
        self.state.borrow_mut().diagram.advance(&self.buffer);
        // shortcut: the preedit caret sits after the marked text; the IME's own
        // selection inside the preedit is ignored.
        self.marked = if new_text.is_empty() { None } else { Some(start..start + new_text.len()) };
        self.release_completion();
        if changed {
            cx.emit(EditorEvent::Changed);
            self.embeds_changed(cx);
            self.host_blocks_changed(cx);
        }
        self.reveal.set(true);
        self.update_suggestions(cx);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.byte_range(range_utf16);
        let layout = self.layout.borrow();
        let origin = self.text_origin(element_bounds);
        let start = layout.caret(range.start);
        let end = layout.caret(range.end);
        Some(Bounds::from_corners(
            point(origin.x + start.x, origin.y + start.y),
            point(origin.x + end.x, origin.y + end.y + layout.line_height_at(range.end)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(byte_to_utf16(self.buffer.text(), self.offset_for(position)))
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        code_colours::sync(self, cx);
        self.table_forget();
        let background = theme(cx).background;
        let nested = self.passages.is_child();
        let entity = cx.entity();
        let prepaint_entity = entity.clone();
        let paint_entity = entity.clone();
        let prepaint_layout = self.layout.clone();
        let paint_layout = self.layout.clone();
        let prepaint_column = self.column.clone();
        let paint_column = self.column.clone();
        let prepaint_scroll = self.scroll.clone();
        let paint_scroll = self.scroll.clone();
        let prepaint_scroll_x = self.scroll_x.clone();
        let paint_scroll_x = self.scroll_x.clone();
        let prepaint_reveal = self.reveal.clone();
        let suggest_bounds = self.suggest.bounds.clone();
        let paint_focus = self.focus_handle.clone();
        let context = reading::context(self.mode, nested).unwrap_or(if nested {
            "Passage"
        } else if self.is_input() {
            "Input"
        } else {
            "Editor"
        });

        let host_views = self.host_view_layer(cx);
        let has_host_views = host_views.is_some();
        let mut bar: Vec<AnyElement> = self
            .find_bar(window, cx)
            .map(|bar| if has_host_views { gpui::deferred(bar).into_any_element() } else { bar.into_any_element() })
            .into_iter()
            .collect();
        bar.extend(self.vim_line(cx).map(IntoElement::into_any_element));
        let editor = Self::format_actions(Self::find_actions(Self::fold_actions(div(), cx), cx), cx)
            .id(("editor", cx.entity_id()))
            .relative()
            .key_context(self.vim_context(context))
            .when(self.tasks.menu.is_some(), |editor| editor.key_context("TaskMenu"))
            .track_focus(&self.focus_handle)
            .cursor(self.cursor_style())
            .size_full()
            .when(!nested && !self.bare, |view| view.bg(background))
            .on_action(cx.listener(Self::escape_passage))
            .on_action(cx.listener(Self::vim_key))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::select_doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::select_doc_end))
            .on_action(cx.listener(Self::select_all_key))
            .on_action(cx.listener(Self::select_next_occurrence_key))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::paste_plain))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::shift_enter))
            .on_action(cx.listener(Self::tab))
            .on_action(cx.listener(Self::shift_tab))
            .on_action(cx.listener(Self::suggest_escape))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_drop(cx.listener(Self::drop_external))
            .on_drop(cx.listener(Self::drop_fragment))
            .on_scroll_wheel(cx.listener(Self::wheel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_hover(cx.listener(|editor, hovered: &bool, _, cx| {
                if !hovered {
                    if editor.block_grip.take().is_some() {
                        cx.notify();
                    }
                    editor.hover_end(cx);
                }
            }))
            .on_modifiers_changed(cx.listener(Self::hover_modifiers))
            .children(blocks::diagram::overlay(self, window, cx))
            .children(self.suggest_element(cx))
            .children(self.task_menu(cx))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        suggest_bounds.set(bounds);
                        let text_style = window.text_style();
                        let editor = prepaint_entity.read(cx);
                        let single_line = editor.input.is_some();
                        let options = editor.options();
                        let mut layout = prepaint_layout.borrow_mut();
                        let available = (bounds.size.width - editor.padding() * 2.).max(px(0.));
                        let code_font = editor.code_font.clone().unwrap_or_else(|| MONOSPACE.into());
                        let gutter = layout.configure_gutter(
                            editor.text(),
                            !single_line
                                && !nested
                                && !editor.bare
                                && options.line_numbers
                                && !reading::on(editor.mode),
                            !single_line && options.indentation_guides && reading::formats(editor.mode),
                            (editor.scale, &code_font),
                            (available - px(1.)).max(px(0.)),
                            window.text_system(),
                        ) + line_notes::width(editor, window);
                        // A note stands in a centred column; a field fills the room it has.
                        let width = if single_line || nested || editor.bare {
                            bounds.size.width
                        } else if options.readable_line_length {
                            px(scaled_text_width(f32::from(bounds.size.width), editor.scale)).min(available - gutter)
                        } else {
                            available - gutter
                        };
                        let left = bounds.left() + (bounds.size.width - width + gutter) / 2.;
                        let mut column = Bounds::new(point(left, bounds.top()), size(width, bounds.size.height));

                        let colors = theme(cx);
                        let style = Style {
                            font: if editor.heading_input { text_style.font().bold() } else { text_style.font() },
                            code_font,
                            tab_width: editor.tab_width,
                            join_soft_breaks: editor.strict_line_breaks && reading::on(editor.mode) && !single_line,
                            // An ordinary field keeps the size of the text around it.
                            size: if single_line && !editor.heading_input {
                                text_style.font_size.to_pixels(window.rem_size())
                            } else {
                                FONT_TEXT * editor.scale
                            },
                            color: colors.text,
                            error: colors.error,
                            muted: colors.text_muted,
                            faint: colors.text_faint,
                            accent: colors.accent,
                            accent_text: colors.accent_text,
                            surface: colors.surface,
                            highlight: colors.highlight,
                            border: colors.border,
                            hues: colors.palette,
                            markdown: colors.markdown,
                            snippets: crate::snippet::look(cx),
                            single_line,
                            nowrap: editor.nowrap && !single_line,
                        };
                        let (mut viewport, scroll) =
                            editor.passage_viewport(bounds, width, prepaint_scroll.get(), window);
                        if editor.center_vertically && !nested {
                            viewport.height = (viewport.height - editor.padding() * 2.).max(px(0.));
                        }
                        let cursor = editor.buffer.cursor();
                        layout.fold.disabled = nested || single_line;
                        layout.set_passage_layout(
                            editor.passages.height(),
                            nested && !editor.focus_handle.is_focused(window),
                        );
                        editor.state.borrow_mut().embed.update_focus(window);
                        editor.state.borrow_mut().embed.card_scale = editor.bare.then_some(editor.scale);
                        editor.state.borrow_mut().diagram.configure(width, editor.scale(), window.scale_factor(), cx);
                        editor.state.borrow_mut().math.scale = window.scale_factor();
                        let mut prepared = layout.prepare(
                            &editor.buffer,
                            window.text_system(),
                            &style,
                            &viewport,
                            scroll,
                            editor.mode,
                        );
                        code_colours::launch(editor, prepaint_entity.downgrade(), cx);
                        if nested {
                            blocks::diagram::launch(editor, prepaint_entity.downgrade(), cx);
                            math::launch(editor, prepaint_entity.downgrade(), cx);
                            prepaint_column.set(column);
                            return;
                        }
                        if let Some(offset) = editor.scroll_target.take() {
                            // First bring the paragraph into view, then use its measured wrap positions.
                            for _ in 0..2 {
                                let wanted = layout.caret(offset).y + editor.padding();
                                prepared = layout.prepare(
                                    &editor.buffer,
                                    window.text_system(),
                                    &style,
                                    &viewport,
                                    wanted,
                                    editor.mode,
                                );
                            }
                        } else if prepaint_reveal.get() {
                            prepaint_reveal.set(false);
                            let margin = editor.padding();
                            let caret_y = layout.caret(cursor).y;
                            // A one-line field has one line: there is nothing to scroll up or down.
                            let wanted = if layout.single_line() {
                                prepared
                            } else if caret_y - prepared < margin {
                                caret_y - margin
                            } else if caret_y + layout.line_height_at(cursor) + margin > prepared + viewport.height {
                                caret_y + layout.line_height_at(cursor) + margin - viewport.height
                            } else {
                                prepared
                            };
                            if wanted != prepared {
                                prepared = layout.prepare(
                                    &editor.buffer,
                                    window.text_system(),
                                    &style,
                                    &viewport,
                                    wanted,
                                    editor.mode,
                                );
                            }
                            // A one-line field scrolls sideways instead.
                            if layout.single_line() {
                                let x = layout.caret(cursor).x;
                                let scroll_x = prepaint_scroll_x.get();
                                let edge = (width - margin).max(px(1.));
                                let wanted = if x < scroll_x {
                                    x
                                } else if x > scroll_x + edge {
                                    x - edge
                                } else {
                                    scroll_x
                                };
                                prepaint_scroll_x.set(wanted.max(px(0.)));
                            }
                        }
                        math::launch(editor, prepaint_entity.downgrade(), cx);
                        if editor.center_vertically {
                            let spare = viewport.height - layout.height();
                            column.origin.y += spare.max(px(0.)) / 2.;
                        }
                        blocks::diagram::launch(editor, prepaint_entity.downgrade(), cx);
                        if layout.single_line() {
                            let end = layout.caret(editor.text().len()).x + editor.padding();
                            prepaint_scroll_x.set(prepaint_scroll_x.get().min((end - width).max(px(0.))));
                        }
                        prepaint_column.set(column);
                        prepaint_scroll.set(if layout.single_line() { px(0.) } else { prepared });
                    },
                    move |bounds, (), window, cx| {
                        let column = paint_column.get();
                        window.handle_input(&paint_focus, ElementInputHandler::new(column, paint_entity.clone()), cx);

                        let colors = theme(cx);
                        let (selection_colour, caret_colour, highlight) =
                            (colors.selection, colors.text, colors.highlight);
                        let editor = paint_entity.read(cx);
                        let empty = editor.buffer.text().is_empty();
                        let placeholder = editor.input.clone().filter(|_| empty);
                        #[cfg(test)]
                        {
                            editor.drawn_selections.borrow_mut().clear();
                            editor.drawn_carets.borrow_mut().clear();
                            editor.drawn_placeholder.borrow_mut().clear();
                            editor.drawn_completions.borrow_mut().clear();
                        }
                        let origin = point(
                            column.left() - paint_scroll_x.get(),
                            column.top() + editor.top_space(column.size.height) - paint_scroll.get(),
                        );
                        let layout = paint_layout.borrow();
                        if let Some(placeholder) = placeholder {
                            #[cfg(test)]
                            editor.drawn_placeholder.borrow_mut().push(origin);
                            layout.paint_placeholder(&placeholder, origin, window, cx);
                        }
                        let matches =
                            paint_entity.read(cx).find_rects(&layout, origin, paint_scroll.get(), bounds.size.height);
                        for rect in matches {
                            window.paint_quad(fill(rect, highlight));
                        }
                        let editor = paint_entity.read(cx);
                        for caret in editor.buffer.carets().filter(|caret| caret.anchor != caret.head) {
                            for rect in layout.selection_rects(caret.range(), origin) {
                                #[cfg(test)]
                                editor.drawn_selections.borrow_mut().push(rect);
                                window.paint_quad(fill(rect, selection_colour));
                            }
                        }
                        let viewport = bounds.intersect(&window.content_mask().bounds);
                        let cursor = editor.buffer.cursor();
                        layout.paint_text(origin, viewport, window, cx);
                        if let Some(completion) = paint_entity.read(cx).completion.clone() {
                            let caret = layout.caret(completion.at);
                            let at = point(origin.x + caret.x, origin.y + caret.y);
                            #[cfg(test)]
                            paint_entity.read(cx).drawn_completions.borrow_mut().push(at);
                            let height = layout.line_height_at(completion.at);
                            layout.paint_completion(completion.text.as_str(), at, height, window, cx);
                        }
                        layout.paint_guides(paint_entity.read(cx).text(), origin, viewport, window);
                        if layout.gutter_width() > px(0.) {
                            layout.paint_numbers(cursor, origin, viewport, window, cx);
                        }
                        paint_entity.read(cx).paint_grip(&layout, origin, window, theme(cx).text_muted);
                        line_notes::paint(paint_entity.read(cx), &layout, origin, viewport, window, cx);
                        if paint_focus.is_focused(window) && !reading::on(paint_entity.read(cx).mode) {
                            let editor = paint_entity.read(cx);
                            let caret_colour =
                                if editor.vim_command_mode() { caret_colour.opacity(0.55) } else { caret_colour };
                            for cursor in editor.buffer.carets().map(|caret| caret.head) {
                                let (caret, width, height) = editor.vim_caret(cursor, &layout);
                                let rect =
                                    Bounds::new(point(origin.x + caret.x, origin.y + caret.y), size(width, height));
                                #[cfg(test)]
                                editor.drawn_carets.borrow_mut().push(rect);
                                window.paint_quad(fill(rect, caret_colour));
                            }
                        }
                    },
                )
                .size_full(),
            )
            .children(self.mentions_element(cx))
            .children(blocks::element(&mut self.state.borrow_mut(), cx, has_host_views))
            .when(!nested && !self.bare && !self.is_input(), |view| view.child(self.scroll_bar(cx)))
            .children(bar);
        if let Some(layer) = host_views {
            // Focus inside the layer cannot dispatch through the editor's key handlers.
            div()
                .id(("editor-with-host-views", cx.entity_id()))
                .size_full()
                .child(editor)
                .child(layer)
                .into_any_element()
        } else {
            editor.into_any_element()
        }
    }
}

#[cfg(test)]
mod web_tests;

/// Headless tests on gpui's test platform: a real window, so the view lays
/// out, hit-tests, paints and handles mouse and keyboard input for real. No
/// frames run on their own, so every frame here is one the test asked for.
#[cfg(test)]
mod ui_tests {
    use std::cell::RefCell;
    use std::ops::Range;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::inline::{Face, Tone};
    use gpui::{
        AnyView, ClipboardItem, Entity, Hsla, Modifiers, MouseButton, MouseDownEvent, ScrollDelta, ScrollHandle,
        ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, size,
    };

    /// The editor fills the window, so window coordinates are view coordinates.
    const WIDTH: f32 = 800.0;
    const HEIGHT: f32 = 600.0;

    /// A view of `text` in its own window, bound, drawn once.
    pub(crate) fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
        cx.update(init);
        let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
        cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
        paint(&view, cx);
        (view, cx)
    }

    /// Draws one frame.
    pub(crate) fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
        cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
    }

    /// A one-line input field in its own window, bound, drawn once.
    pub(crate) fn open_input<'a>(
        source: &str,
        placeholder: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Editor>, &'a mut VisualTestContext) {
        cx.update(init);
        let placeholder = placeholder.to_owned();
        let (view, cx) = cx.add_window_view(|_, cx| Editor::single_line(source.to_owned(), placeholder, cx));
        cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
        paint(&view, cx);
        (view, cx)
    }

    /// Resizes the window and draws a frame at the new size.
    fn resize(view: &Entity<Editor>, cx: &mut VisualTestContext, width: f32, height: f32) {
        cx.simulate_resize(size(px(width), px(height)));
        cx.draw(point(px(0.0), px(0.0)), size(px(width), px(height)), |_, _| AnyView::from(view.clone()));
    }

    /// Focuses the editor and draws, which registers its input handler: typing
    /// before that frame goes nowhere.
    pub(crate) fn focus(view: &Entity<Editor>, cx: &mut VisualTestContext) {
        let handle = view.read_with(cx, |view, _| view.focus_handle.clone());
        cx.update(|window, _| window.focus(&handle));
        paint(view, cx);
    }

    fn text(view: &Entity<Editor>, cx: &mut TestAppContext) -> String {
        view.read_with(cx, |view, _| view.text().to_owned())
    }

    fn caret(view: &Entity<Editor>, cx: &mut TestAppContext) -> usize {
        view.read_with(cx, |view, _| view.buffer.cursor())
    }

    fn anchor(view: &Entity<Editor>, cx: &mut TestAppContext) -> usize {
        view.read_with(cx, |view, _| view.buffer.anchor())
    }

    fn selection(view: &Entity<Editor>, cx: &mut TestAppContext) -> Option<Range<usize>> {
        view.read_with(cx, |view, _| view.buffer.selection())
    }

    fn scroll(view: &Entity<Editor>, cx: &mut TestAppContext) -> Pixels {
        view.read_with(cx, |view, _| view.scroll.get())
    }

    fn scroll_x(view: &Entity<Editor>, cx: &mut TestAppContext) -> Pixels {
        view.read_with(cx, |view, _| view.scroll_x.get())
    }

    /// The faces the layout drew the note's lines with.
    fn drawn_faces(view: &Entity<Editor>, cx: &mut TestAppContext) -> Vec<Face> {
        view.read_with(cx, |view, _| {
            let layout = view.layout.borrow();
            let count = layout.paragraph_heights().len();
            (0..count).flat_map(|index| layout.faces(index).iter().map(|(_, face)| *face)).collect()
        })
    }

    fn height(view: &Entity<Editor>, cx: &mut TestAppContext) -> Pixels {
        view.read_with(cx, |view, _| view.layout.borrow().height())
    }

    fn line_height(view: &Entity<Editor>, cx: &mut TestAppContext) -> Pixels {
        view.read_with(cx, |view, _| view.layout.borrow().line_height())
    }

    fn set_text(view: &Entity<Editor>, cx: &mut TestAppContext, text: &str) {
        view.update(cx, |view, cx| view.set_text(text.to_owned(), cx));
    }

    fn select(view: &Entity<Editor>, cx: &mut TestAppContext, range: Range<usize>) {
        view.update(cx, |view, _| view.buffer.select(range));
    }

    /// Whether the caret of `offset` is inside the visible part of the text.
    fn visible(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) -> bool {
        view.read_with(cx, |view, _| {
            let caret = view.layout.borrow().caret(offset).y;
            let top = view.scroll.get();
            caret >= top && caret <= top + px(HEIGHT)
        })
    }

    /// A point inside the glyph at `offset`, for clicking there.
    pub(crate) fn point_at(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) -> Point<Pixels> {
        view.read_with(cx, |view, _| {
            let origin = view.text_origin(view.column.get());
            let caret = view.layout.borrow().caret(offset);
            point(origin.x + caret.x + px(2.0), origin.y + caret.y + px(3.0))
        })
    }

    /// Clicks on the glyph at `offset`.
    fn click(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize, modifiers: Modifiers) {
        let at = point_at(view, cx, offset);
        cx.simulate_click(at, modifiers);
    }

    /// Presses and releases the left button twice on the glyph at `offset`.
    fn double_click(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
        let position = point_at(view, cx, offset);
        cx.simulate_event(MouseDownEvent {
            position,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: 2,
            first_mouse: false,
        });
    }

    fn mouse_down(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize, modifiers: Modifiers) {
        let at = point_at(view, cx, offset);
        cx.simulate_mouse_down(at, MouseButton::Left, modifiers);
    }

    fn mouse_up(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize, modifiers: Modifiers) {
        let at = point_at(view, cx, offset);
        cx.simulate_mouse_up(at, MouseButton::Left, modifiers);
    }

    /// Moves the pointer to `offset` with the left button still held.
    fn drag_to(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
        let at = point_at(view, cx, offset);
        cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::none());
    }

    /// Moves the pointer to `offset` with no button held.
    fn hover_at(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
        let at = point_at(view, cx, offset);
        cx.simulate_mouse_move(at, None, Modifiers::none());
    }

    fn wheel(dy: f32, at: Point<Pixels>) -> ScrollWheelEvent {
        ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        }
    }

    /// Collects the events the editor emits.
    pub(crate) fn events(view: &Entity<Editor>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<EditorEvent>>> {
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = log.clone();
        cx.update(|app| {
            app.subscribe(view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
        });
        log
    }

    /// `count` paragraphs of a document longer than any window.
    fn paragraphs(count: usize) -> String {
        (0..count).map(|index| format!("paragraph {index}\n")).collect()
    }

    #[gpui::test]
    fn the_content_height_is_that_of_the_last_layout(cx: &mut TestAppContext) {
        let (view, cx) = open("One line", cx);
        let fresh = cx.new(|cx| Editor::new("Never drawn".to_owned(), cx));
        assert_eq!(fresh.read_with(cx, |view, _| view.content_height()), None, "no frame yet");
        let one = view.read_with(cx, |view, _| view.content_height()).expect("laid out");
        assert_eq!(one, height(&view, cx));
        assert!(one > px(0.));
        set_text(&view, cx, "# A heading\n\nOne line\n\nTwo lines");
        paint(&view, cx);
        let more = view.read_with(cx, |view, _| view.content_height()).expect("laid out");
        assert_eq!(more, height(&view, cx));
        assert!(more > one * 3., "a heading and three paragraphs are higher than one line: {more:?} {one:?}");
    }

    #[gpui::test]
    fn a_bare_editor_starts_its_text_at_its_corner_and_fills_its_width(cx: &mut TestAppContext) {
        let source = "First line of the note\n\nSecond paragraph";
        let (view, cx) = open(source, cx);
        let note = view.read_with(cx, |view, _| (view.column.get(), view.text_origin(view.column.get())));
        let note_height = view.read_with(cx, |view, _| view.content_height());
        view.update(cx, |view, cx| view.set_bare(true, cx));
        paint(&view, cx);
        let (column, origin) = view.read_with(cx, |view, _| (view.column.get(), view.text_origin(view.column.get())));
        assert_eq!(origin, point(px(0.), px(0.)), "the text starts at the editor's top left corner");
        assert_eq!(column.size.width, px(WIDTH), "the text is as wide as the editor: no room, no scroll bar");
        assert!(view.read_with(cx, |view, _| view.content_height()).is_some());

        // The caret is painted where the hit test puts it: at the corner, and at the start of the second paragraph.
        focus(&view, cx);
        cx.simulate_click(point(px(1.), px(2.)), Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), 0);
        let drawn = view.read_with(cx, |view, _| view.drawn_carets.borrow().first().copied()).expect("a caret");
        assert_eq!(drawn.origin, point(px(0.), px(0.)), "the caret is painted at the corner");
        let second = source.find("Second").expect("second");
        let at = view.read_with(cx, |view, _| view.layout.borrow().caret(second));
        cx.simulate_click(point(at.x + px(2.), at.y + px(3.)), Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), second, "a click on the text lands where the text is drawn");

        // Back to a note: unchanged to the pixel.
        view.update(cx, |view, cx| view.set_bare(false, cx));
        paint(&view, cx);
        assert_eq!(view.read_with(cx, |view, _| (view.column.get(), view.text_origin(view.column.get()))), note);
        assert_eq!(view.read_with(cx, |view, _| view.content_height()), note_height);
    }

    #[gpui::test]
    fn reader_positions_and_highlights_preserve_selection(cx: &mut TestAppContext) {
        let source = paragraphs(300);
        let offset = source.find("paragraph 100").unwrap();
        let (view, cx) = open(&source, cx);
        for mode in [Mode::LivePreview, Mode::Source, Mode::Reading] {
            view.update(cx, |v, cx| {
                v.set_mode(mode, cx);
                v.buffer.select_all();
                v.set_highlights(vec![offset..offset + 2, offset + 1..offset + 5], cx);
                v.scroll_to_offset(offset + 2, cx);
            });
            paint(&view, cx);
            view.update(cx, |v, cx| {
                assert_eq!(v.top_offset(), offset);
                assert_eq!(v.selection(), 0..source.len());
                assert_eq!(v.find_rects(&v.layout.borrow(), Point::default(), v.scroll.get(), px(300.)).len(), 1);
                v.set_highlights(Vec::new(), cx);
                assert!(v.find_rects(&v.layout.borrow(), Point::default(), v.scroll.get(), px(300.)).is_empty());
            });
        }
    }

    #[gpui::test]
    fn drawing_an_empty_document_does_not_panic(cx: &mut TestAppContext) {
        let (view, cx) = open("", cx);
        paint(&view, cx);
        assert_eq!(text(&view, cx), "");
        assert_eq!(caret(&view, cx), 0);

        // A caret, a selection and a click on nothing still paint.
        focus(&view, cx);
        paint(&view, cx);
        view.update(cx, |view, _| view.buffer.select_all());
        paint(&view, cx);
        cx.simulate_click(point(px(10.0), px(10.0)), Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), 0);
    }

    #[gpui::test]
    fn drawing_a_long_document_at_its_start_middle_and_end_does_not_panic(cx: &mut TestAppContext) {
        let document = paragraphs(500);
        let (view, cx) = open(&document, cx);

        // The start.
        paint(&view, cx);
        assert_eq!(scroll(&view, cx), px(0.0));

        // The middle, scrolled with the wheel.
        cx.simulate_event(wheel(-1500.0, point(px(400.0), px(300.0))));
        paint(&view, cx);
        assert!(scroll(&view, cx) > px(0.0), "the wheel scrolls down");
        assert!(scroll(&view, cx) < height(&view, cx));
        let before = scroll(&view, cx);
        let track = point(px(WIDTH - 5.), px(HEIGHT - 20.));
        cx.simulate_mouse_move(track, None, Modifiers::none());
        paint(&view, cx);
        cx.simulate_click(track, Modifiers::none());
        paint(&view, cx);
        assert!(scroll(&view, cx) > before, "the scrollbar pages down");

        // The end: moving the caret there scrolls it into view.
        view.update(cx, |view, cx| view.move_to_end(cx));
        paint(&view, cx);
        assert!(scroll(&view, cx) > px(1500.0));
        assert!(visible(&view, cx, document.len()), "the caret is scrolled into view");

        // And far past the end, which the paint pass clamps.
        view.update(cx, |view, _| view.scroll.set(px(1_000_000.0)));
        paint(&view, cx);
        let end = height(&view, cx) - px(HEIGHT);
        assert!(scroll(&view, cx) == end, "the scroll is clamped to the document: {:?} != {end:?}", scroll(&view, cx));
        paint(&view, cx);
    }

    #[gpui::test]
    fn drawing_wrapped_and_unwrapped_paragraphs_does_not_panic(cx: &mut TestAppContext) {
        let long = "a long paragraph that wraps several times over, ".repeat(20);
        let (view, cx) = open(&format!("{long}\n\nshort\n{long}"), cx);
        paint(&view, cx);

        // Scroll the caret at the end of the long paragraph past the view.
        view.update(cx, |view, cx| view.move_to_end(cx));
        paint(&view, cx);
        assert!(scroll(&view, cx) > px(0.0));

        // A selection across the wrapped lines paints one rect per line.
        view.update(cx, |view, _| view.buffer.select(0..long.len()));
        paint(&view, cx);
        let rects = view.read_with(cx, |view, _| {
            let layout = view.layout.borrow();
            layout.selection_rects(0..long.len(), point(px(0.0), px(0.0)))
        });
        assert!(rects.len() > 1, "a wrapped selection is painted line by line: {}", rects.len());
    }

    #[gpui::test]
    fn drawing_links_at_the_start_middle_and_end_does_not_panic(cx: &mut TestAppContext) {
        let text = "[[Start]] then [[Middle]] then [[End]]";
        let (view, cx) = open(text, cx);
        paint(&view, cx);

        // Each link is at a link range.
        for link in ["Start", "Middle", "End"] {
            let offset = text.find(link).unwrap_or_default();
            let is_link =
                view.read_with(cx, |view, _| view.layout.borrow().link_at(view.buffer.text(), offset).is_some());
            assert!(is_link, "{link} is a link");
        }
        // The same note with a link at the very start and at the very end.
        set_text(&view, cx, "[[Only]]");
        paint(&view, cx);
        set_text(&view, cx, "text [[End]]");
        paint(&view, cx);
        let link = view.read_with(cx, |view, _| view.layout.borrow().link_at("text [[End]]", 7));
        assert!(link.is_some(), "the link at the end of the line is found");
    }

    #[gpui::test]
    fn drawing_wide_glyphs_combining_marks_and_tabs_does_not_panic(cx: &mut TestAppContext) {
        let text = "日本語のテキスト\ne\u{301} combining\n😀👨‍👩‍👧‍👦 family\na\tb\tc\nمرحبا";
        let (view, cx) = open(text, cx);
        paint(&view, cx);

        // The caret sits on every grapheme boundary without panicking.
        let mut offset = 0;
        while offset < text.len() {
            view.update(cx, |view, _| view.buffer.move_to(offset, false));
            paint(&view, cx);
            offset += 1;
        }
        paint(&view, cx);

        // A selection over all of it paints.
        view.update(cx, |view, _| view.buffer.select_all());
        paint(&view, cx);
    }

    #[gpui::test]
    fn drawing_line_break_styles_does_not_panic(cx: &mut TestAppContext) {
        for text in ["", "\n", "\n\n", "text", "text\n", "one\r\ntwo\r\n", "one\r\n", "a\r\n\r\nb"] {
            let (view, cx) = open(text, cx);
            paint(&view, cx);
            view.update(cx, |view, _| view.buffer.doc_end(false));
            paint(&view, cx);
            view.update(cx, |view, _| view.buffer.select_all());
            paint(&view, cx);
        }
    }

    #[gpui::test]
    fn drawing_in_a_tiny_and_a_wide_window_does_not_panic(cx: &mut TestAppContext) {
        let (view, cx) = open("hello world\nsecond line\n\nthird", cx);

        resize(&view, cx, 40.0, 40.0);
        paint(&view, cx);
        view.update(cx, |view, _| view.buffer.doc_end(false));
        paint(&view, cx);

        resize(&view, cx, 1600.0, 240.0);
        paint(&view, cx);

        resize(&view, cx, WIDTH, HEIGHT);
        paint(&view, cx);
    }

    #[gpui::test]
    fn drawing_a_selection_across_paragraphs_and_past_the_view_does_not_panic(cx: &mut TestAppContext) {
        let document = paragraphs(80);
        let (view, cx) = open(&document, cx);
        paint(&view, cx);

        // Selected from the top to far below the last visible line.
        view.update(cx, |view, cx| {
            let from = view.buffer.cursor();
            view.buffer.select(4..document.len());
            view.moved(from, cx);
        });
        paint(&view, cx);
        assert!(scroll(&view, cx) > px(0.0));

        // A selection whose anchor is below its caret paints just the same.
        view.update(cx, |view, _| {
            view.buffer.select(4..document.len());
            view.buffer.move_to(4, false);
        });
        paint(&view, cx);
        assert_eq!(selection(&view, cx), None);

        // Every paragraph on screen is painted as the selection reaches it.
        view.update(cx, |view, _| view.scroll.set(px(0.0)));
        paint(&view, cx);
        let lines = view.read_with(cx, |view, _| {
            view.layout.borrow().selection_rects(0..document.len(), point(px(0.0), px(0.0))).len()
        });
        assert!(lines > 1, "the selection paints one rect per visible paragraph: {lines}");
    }

    #[gpui::test]
    fn a_scrolled_frame_paints_the_paragraphs_in_its_viewport(cx: &mut TestAppContext) {
        let (view, cx) = open(&paragraphs(200), cx);
        let row_height = line_height(&view, cx);
        view.update(cx, |view, _| view.scroll.set(row_height * 90.));
        crate::timing::take();
        paint(&view, cx);

        let frames = crate::timing::count("paint_text");
        let painted = crate::timing::count("text");
        let fits = (HEIGHT / f32::from(row_height)) as u64;
        assert!(frames > 0);
        assert!(
            ((fits - 1) * frames..=(fits + 2) * frames).contains(&painted),
            "painted {painted} paragraphs in {frames} frames"
        );
    }

    #[gpui::test]
    fn a_shorter_document_while_scrolled_keeps_the_view_valid(cx: &mut TestAppContext) {
        let (view, cx) = open(&paragraphs(200), cx);
        view.update(cx, |view, _| view.scroll.set(px(2000.0)));
        paint(&view, cx);
        assert_eq!(scroll(&view, cx), px(2000.0));

        set_text(&view, cx, "short");
        paint(&view, cx);
        assert_eq!(scroll(&view, cx), px(0.0), "there is nothing left to scroll");
        assert_eq!(caret(&view, cx), 0, "the text was replaced under the caret");

        // A selection beyond the new text does not reach the layout.
        set_text(&view, cx, &paragraphs(200));
        select(&view, cx, 0..4000);
        paint(&view, cx);
        set_text(&view, cx, "short");
        paint(&view, cx);
        paint(&view, cx);
    }

    /// Types `keys` after drawing a frame, so the keymap and the input handler
    /// are the ones the last frame installed.
    fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
        paint(view, cx);
        cx.simulate_keystrokes(keys);
        paint(view, cx);
    }

    /// Puts the caret at `offset`, keeping the anchor.
    pub(crate) fn move_caret(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) {
        view.update(cx, |view, _| view.buffer.move_to(offset, false));
    }

    const THREE_LINES: &str = "one two three\nfour five six\nseven";

    #[gpui::test]
    fn typing_inserts_text_and_emits_changed_for_each_edit(cx: &mut TestAppContext) {
        let (view, cx) = open("", cx);
        let log = events(&view, cx);

        // Nothing holds the focus yet, so there is no input handler and what is
        // typed goes nowhere.
        cx.simulate_input("lost");
        paint(&view, cx);
        assert_eq!(text(&view, cx), "");
        assert!(log.borrow().is_empty());

        focus(&view, cx);
        cx.simulate_input("abc");
        assert_eq!(text(&view, cx), "abc");
        assert_eq!(caret(&view, cx), 3);
        assert_eq!(log.borrow().len(), 3, "one Changed per keystroke");
        assert!(log.borrow().iter().all(|event| *event == EditorEvent::Changed));

        // Typing over a selection replaces it.
        log.borrow_mut().clear();
        view.update(cx, |view, _| view.buffer.select_all());
        cx.simulate_input("xy");
        assert_eq!(text(&view, cx), "xy");
        assert_eq!(log.borrow().len(), 2);

        // Wide glyphs go in whole.
        log.borrow_mut().clear();
        cx.simulate_input("日本語");
        assert_eq!(text(&view, cx), "xy日本語");
        assert_eq!(caret(&view, cx), "xy日本語".len());
        assert_eq!(log.borrow().len(), 3);
        paint(&view, cx);
    }

    #[gpui::test]
    fn set_text_replaces_the_text_without_emitting_changed(cx: &mut TestAppContext) {
        let (view, cx) = open("first", cx);
        let log = events(&view, cx);
        focus(&view, cx);

        // A file changed on disk: the editor follows it and says nothing.
        set_text(&view, cx, "second draft");
        paint(&view, cx);
        assert_eq!(text(&view, cx), "second draft");
        assert_eq!(caret(&view, cx), 0);
        assert!(log.borrow().is_empty(), "set_text is not a user edit");

        // The input handler still edits the new text.
        cx.simulate_input("!");
        assert_eq!(text(&view, cx), "!second draft");
        assert_eq!(log.borrow().len(), 1);
        paint(&view, cx);
    }

    #[gpui::test]
    fn every_bound_key_moves_the_caret_and_extends_the_selection(cx: &mut TestAppContext) {
        let (view, cx) = open(THREE_LINES, cx);
        let log = events(&view, cx);
        focus(&view, cx);

        // Every case starts at offset 20, inside `five`. The expected caret and
        // selection are what the buffer's own rules make of it.
        let cases: &[(&str, usize, Option<Range<usize>>)] = &[
            ("left", 19, None),
            ("right", 21, None),
            ("shift-left", 19, Some(19..20)),
            ("shift-right", 21, Some(20..21)),
            ("alt-left", 19, None),
            ("alt-right", 24, None),
            ("alt-shift-left", 19, Some(19..20)),
            ("alt-shift-right", 24, Some(20..24)),
            ("home", 14, None),
            ("end", 27, None),
            ("shift-home", 14, Some(14..20)),
            ("shift-end", 27, Some(20..27)),
            ("up", 6, None),
            ("down", 33, None),
            ("shift-up", 6, Some(6..20)),
            ("shift-down", 33, Some(20..33)),
            ("secondary-up", 0, None),
            ("secondary-down", 33, None),
            ("secondary-shift-up", 0, Some(0..20)),
            ("secondary-shift-down", 33, Some(20..33)),
            ("secondary-a", 33, Some(0..33)),
        ];
        for (keys, expected_caret, expected_selection) in cases {
            move_caret(&view, cx, 20);
            press(&view, cx, keys);
            assert_eq!(caret(&view, cx), *expected_caret, "caret after {keys}");
            assert_eq!(selection(&view, cx), *expected_selection, "selection after {keys}");
        }
        assert!(log.borrow().is_empty(), "moving the caret is not an edit");
    }

    #[gpui::test]
    fn a_run_of_up_and_down_keeps_the_column(cx: &mut TestAppContext) {
        let (view, cx) = open("abcdefghij\nabc\nabcdefghij", cx);
        focus(&view, cx);
        move_caret(&view, cx, 8);

        // Down onto the short line clamps the caret, and the run keeps aiming
        // for the column it started on.
        press(&view, cx, "down");
        assert_eq!(caret(&view, cx), 14);
        press(&view, cx, "down");
        assert_eq!(caret(&view, cx), 23);
        press(&view, cx, "up");
        assert_eq!(caret(&view, cx), 14);
        press(&view, cx, "up");
        assert_eq!(caret(&view, cx), 8);

        // Up on the first line goes to the start of the text, down on the last
        // line to its end, instead of staying on the line.
        click(&view, cx, 4, Modifiers::none());
        press(&view, cx, "up");
        assert_eq!(caret(&view, cx), 0);
        click(&view, cx, 20, Modifiers::none());
        press(&view, cx, "down");
        assert_eq!(caret(&view, cx), 25, "the last line ends the text");
    }

    #[gpui::test]
    fn up_off_the_first_line_and_down_off_the_last_extend_the_selection(cx: &mut TestAppContext) {
        let (view, cx) = open(THREE_LINES, cx);
        focus(&view, cx);

        // From the middle of the first line to the start of the text.
        move_caret(&view, cx, 4);
        press(&view, cx, "up");
        assert_eq!(caret(&view, cx), 0);
        move_caret(&view, cx, 4);
        press(&view, cx, "shift-up");
        assert_eq!(caret(&view, cx), 0);
        assert_eq!(selection(&view, cx), Some(0..4));

        // From the last line to the end of the text.
        move_caret(&view, cx, 29);
        press(&view, cx, "down");
        assert_eq!(caret(&view, cx), THREE_LINES.len());
        assert_eq!(selection(&view, cx), None);
        move_caret(&view, cx, 29);
        press(&view, cx, "shift-down");
        assert_eq!(caret(&view, cx), THREE_LINES.len());
        assert_eq!(selection(&view, cx), Some(29..THREE_LINES.len()));
    }

    #[gpui::test]
    fn explicit_ime_ranges_use_utf16_after_an_emoji(cx: &mut TestAppContext) {
        let (view, cx) = open("😀ab", cx);
        focus(&view, cx);
        move_caret(&view, cx, 4);
        view.update_in(cx, |view, window, cx| {
            view.replace_text_in_range(Some(2..2), "!", window, cx);
            view.replace_and_mark_text_in_range(Some(3..5), "に", None, window, cx);
            assert_eq!(view.marked_text_range(window, cx), Some(3..4));
            view.replace_text_in_range(None, "日本", window, cx);
        });
        assert_eq!(text(&view, cx), "😀!日本");
    }

    #[gpui::test]
    fn wrapping_a_backward_selection_preserves_the_active_end(cx: &mut TestAppContext) {
        let (view, cx) = open("abc", cx);
        focus(&view, cx);
        move_caret(&view, cx, 3);
        cx.simulate_keystrokes("shift-left shift-left");
        cx.simulate_input("(");
        assert_eq!(text(&view, cx), "a(bc)");
        assert_eq!(caret(&view, cx), 2);
    }

    #[gpui::test]
    fn enter_and_tab_insert_whitespace(cx: &mut TestAppContext) {
        let (view, cx) = open("", cx);
        let log = events(&view, cx);
        focus(&view, cx);

        // Both are bound actions, so the character input does not fire twice.
        press(&view, cx, "enter");
        assert_eq!(text(&view, cx), "\n");
        press(&view, cx, "tab");
        assert_eq!(text(&view, cx), "\n\t");
        assert_eq!(caret(&view, cx), 2);
        assert_eq!(log.borrow().len(), 2, "one Changed per key: {:?}", log.borrow());
    }

    #[gpui::test]
    fn backspace_and_delete_take_one_grapheme_or_the_selection(cx: &mut TestAppContext) {
        // A wide glyph, a combining mark and a `\r\n` break are one step each.
        let (view, cx) = open("a😀e\u{301}\r\nb", cx);
        let log = events(&view, cx);
        focus(&view, cx);
        move_caret(&view, cx, 11);

        let steps = [("backspace", "a😀e\u{301}\r\n", 10), ("backspace", "a😀e\u{301}", 8)];
        for (keys, expected, expected_caret) in steps {
            press(&view, cx, keys);
            assert_eq!(text(&view, cx), expected, "after {keys}");
            assert_eq!(caret(&view, cx), expected_caret);
        }
        press(&view, cx, "backspace");
        assert_eq!(text(&view, cx), "a😀");
        press(&view, cx, "backspace");
        assert_eq!(text(&view, cx), "a");
        press(&view, cx, "backspace");
        assert_eq!(text(&view, cx), "");
        assert_eq!(log.borrow().len(), 5);

        // At the start there is nothing left to delete, and nothing is claimed.
        log.borrow_mut().clear();
        press(&view, cx, "backspace");
        press(&view, cx, "delete");
        assert_eq!(text(&view, cx), "");
        assert!(log.borrow().is_empty());

        // Forward delete takes the grapheme after the caret.
        set_text(&view, cx, "😀e\u{301}x");
        press(&view, cx, "delete");
        assert_eq!(text(&view, cx), "e\u{301}x", "one whole wide glyph");
        press(&view, cx, "delete");
        assert_eq!(text(&view, cx), "x", "one whole combining pair");

        // A selection goes in one step, whichever key deletes it.
        set_text(&view, cx, "keep this");
        select(&view, cx, 0..5);
        press(&view, cx, "backspace");
        assert_eq!(text(&view, cx), "this");
        select(&view, cx, 0..4);
        press(&view, cx, "delete");
        assert_eq!(text(&view, cx), "");
    }

    #[gpui::test]
    fn undo_and_redo_walk_the_edit_history(cx: &mut TestAppContext) {
        let (view, cx) = open("", cx);
        let log = events(&view, cx);
        focus(&view, cx);

        // A typed word is one undo step.
        cx.simulate_input("word");
        assert_eq!(view.read_with(cx, |view, _| view.buffer.undo_depth()), 1);
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), "");
        press(&view, cx, "secondary-shift-z");
        assert_eq!(text(&view, cx), "word");
        press(&view, cx, "secondary-y");
        assert_eq!(text(&view, cx), "word", "redo with nothing to redo");
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), "");
        press(&view, cx, "secondary-y");
        assert_eq!(text(&view, cx), "word");

        // Undoing an edit restores the text and says so; a no-op says nothing.
        assert!(log.borrow().len() >= 4);
        log.borrow_mut().clear();
        press(&view, cx, "secondary-shift-z");
        assert!(log.borrow().is_empty(), "a redo of nothing is not a change: {:?}", log.borrow());
        assert_eq!(text(&view, cx), "word");

        // set_text clears the history: the user did not type the old text.
        set_text(&view, cx, "fresh");
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), "fresh");
        press(&view, cx, "secondary-z");
        paint(&view, cx);
    }

    #[gpui::test]
    fn copy_cut_and_paste_go_through_the_clipboard(cx: &mut TestAppContext) {
        let (view, cx) = open("one\ntwo", cx);
        let log = events(&view, cx);
        focus(&view, cx);

        // Copy leaves the text alone and reports no change.
        select(&view, cx, 0..3);
        press(&view, cx, "secondary-c");
        assert_eq!(text(&view, cx), "one\ntwo");
        assert_eq!(clipboard(cx), "one");
        assert!(log.borrow().is_empty());

        // Copying with no selection takes the line of the caret with its line end.
        cx.write_to_clipboard(ClipboardItem::new_string("untouched".to_owned()));
        move_caret(&view, cx, 3);
        press(&view, cx, "secondary-c");
        assert_eq!(clipboard(cx), "one\n");

        // Cut takes the selection out, newline included, in one step.
        log.borrow_mut().clear();
        select(&view, cx, 0..4);
        press(&view, cx, "secondary-x");
        assert_eq!(text(&view, cx), "two");
        assert_eq!(clipboard(cx), "one\n");
        assert_eq!(log.borrow().len(), 1);

        // Paste puts multi-line text in at the caret.
        cx.write_to_clipboard(ClipboardItem::new_string("a\nb".to_owned()));
        press(&view, cx, "secondary-v");
        assert_eq!(text(&view, cx), "a\nbtwo");
        assert_eq!(caret(&view, cx), 3);

        // Paste over a selection replaces it.
        select(&view, cx, 0..3);
        cx.write_to_clipboard(ClipboardItem::new_string("x".to_owned()));
        press(&view, cx, "secondary-v");
        assert_eq!(text(&view, cx), "xtwo");

        // An empty clipboard pastes nothing and claims no change.
        log.borrow_mut().clear();
        cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
        press(&view, cx, "secondary-v");
        assert_eq!(text(&view, cx), "xtwo");
        assert!(log.borrow().is_empty());
    }

    #[gpui::test]
    fn secondary_s_asks_to_save_and_changes_nothing(cx: &mut TestAppContext) {
        let (view, cx) = open("note", cx);
        let log = events(&view, cx);
        focus(&view, cx);

        press(&view, cx, "secondary-s");
        assert_eq!(log.borrow().len(), 1);
        assert_eq!(log.borrow()[0], EditorEvent::SaveRequested);
        assert_eq!(text(&view, cx), "note");
        assert_eq!(caret(&view, cx), 0);
    }

    #[gpui::test]
    fn clicking_moves_the_caret_and_focuses_the_editor(cx: &mut TestAppContext) {
        let (view, cx) = open("alpha beta gamma\nsecond line", cx);

        // A click inside a glyph puts the caret at its start. The test platform
        // shapes every glyph at the same width, so this is exact.
        click(&view, cx, 6, Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), 6);
        assert_eq!(selection(&view, cx), None);

        // The click focused the editor: typing now lands where it was clicked.
        cx.simulate_input("X");
        assert_eq!(text(&view, cx), "alpha Xbeta gamma\nsecond line");

        // On the second line.
        click(&view, cx, 20, Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), 20);

        // Beyond the last line and past the right edge, the caret goes to the
        // end; above and left of the text it goes to the start.
        cx.simulate_click(point(px(700.0), px(500.0)), Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), text(&view, cx).len());
        cx.simulate_click(point(px(0.0), px(0.0)), Modifiers::none());
        assert_eq!(caret(&view, cx), 0);
    }

    #[gpui::test]
    fn a_double_click_selects_a_word_and_a_shift_click_extends(cx: &mut TestAppContext) {
        let (view, cx) = open("alpha beta gamma\ndelta", cx);

        double_click(&view, cx, 8);
        paint(&view, cx);
        assert_eq!(selection(&view, cx), Some(6..10), "the word under the pointer");
        assert_eq!(caret(&view, cx), 10);

        // A shift-click extends from the anchor the double click left.
        mouse_down(&view, cx, 19, Modifiers::shift());
        assert_eq!(anchor(&view, cx), 6);
        assert_eq!(caret(&view, cx), 19);
        assert_eq!(selection(&view, cx), Some(6..19));
        paint(&view, cx);

        // A double click on a run of spaces selects that run.
        double_click(&view, cx, 10);
        assert_eq!(selection(&view, cx), Some(10..11));
    }

    #[gpui::test]
    fn block_grip_moves_a_list_with_children_and_undo_restores_the_original(cx: &mut TestAppContext) {
        let source = "- Alpha\n  - child\n- Beta";
        let (view, cx) = open(source, cx);
        let mut start = point_at(&view, cx, 3);
        start.x = view.read_with(cx, |editor, _| editor.column.get().left() - px(26.));
        let end = point_at(&view, cx, source.find("Beta").unwrap());
        cx.simulate_mouse_move(start, None, Modifiers::none());
        paint(&view, cx);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        assert_eq!(text(&view, cx), "- Beta\n- Alpha\n  - child");
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), source);
        paint(&view, cx);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
        press(&view, cx, "escape");
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        assert_eq!(text(&view, cx), source);
    }

    #[gpui::test]
    fn dragging_selects_from_the_click_to_the_pointer(cx: &mut TestAppContext) {
        let (view, cx) = open("alpha beta gamma\ndelta", cx);

        mouse_down(&view, cx, 0, Modifiers::none());
        assert_eq!(caret(&view, cx), 0);

        // The drag runs across the line break into the next paragraph.
        drag_to(&view, cx, 19);
        assert_eq!(selection(&view, cx), Some(0..19));
        paint(&view, cx);

        // Releasing ends the drag: moving on does not select any more.
        mouse_up(&view, cx, 19, Modifiers::none());
        hover_at(&view, cx, 3);
        assert_eq!(selection(&view, cx), Some(0..19));
        assert_eq!(caret(&view, cx), 19);
    }

    #[gpui::test]
    fn debug_positions(cx: &mut TestAppContext) {
        let (view, cx) = open("see [[Note]] here", cx);
        paint(&view, cx);
        for offset in [0usize, 4, 5, 6, 8, 10, 12, 14] {
            let caret = view.read_with(cx, |view, _| view.layout.borrow().caret(offset));
            let back = view.read_with(cx, |view, _| view.layout.borrow().index_for_point(_origin_of(caret)));
            println!("offset {offset}: caret {caret:?} back {back}");
        }
        println!("drawn {:?}", paragraph_text(&view, cx, 0));
    }

    fn _origin_of(caret: Point<Pixels>) -> Point<Pixels> {
        point(caret.x + px(2.), caret.y + px(3.))
    }

    #[gpui::test]
    fn a_secondary_click_on_a_link_opens_it_and_leaves_the_caret(cx: &mut TestAppContext) {
        let (view, cx) = open("see [[Note]] here", cx);
        let log = events(&view, cx);
        move_caret(&view, cx, 0);

        mouse_down(&view, cx, 6, Modifiers::secondary_key());
        mouse_up(&view, cx, 6, Modifiers::secondary_key());
        // The listeners run once per simulated event, so both are checked.
        assert!(!log.borrow().is_empty(), "the link was not opened");
        for event in log.borrow().iter() {
            assert!(matches!(event, EditorEvent::OpenLink(link) if link.target == "Note"), "{:?}", log.borrow());
        }
        assert_eq!(caret(&view, cx), 0, "a secondary click does not move the caret");
        assert_eq!(selection(&view, cx), None);
        paint(&view, cx);

        // A plain click on the glyph that starts the link only moves the caret:
        // the marks are hidden, so the click lands on the element's left edge.
        log.borrow_mut().clear();
        click(&view, cx, 6, Modifiers::none());
        assert!(log.borrow().is_empty());
        assert_eq!(caret(&view, cx), 4);
        paint(&view, cx);
        mouse_down(&view, cx, 14, Modifiers::secondary_key());
        mouse_up(&view, cx, 14, Modifiers::secondary_key());
        assert!(log.borrow().is_empty(), "there is no link to open: {:?}", log.borrow());
        assert_eq!(caret(&view, cx), 14);
    }

    #[gpui::test]
    fn the_wheel_scrolls_and_stops_at_both_ends(cx: &mut TestAppContext) {
        let (view, cx) = open(&paragraphs(100), cx);
        let log = events(&view, cx);
        let at = point(px(WIDTH / 2.0), px(HEIGHT / 2.0));

        assert_eq!(scroll(&view, cx), px(0.0));
        // The delta moves the content down, so the system's natural scrolling decides the sign.
        cx.simulate_event(wheel(-120.0, at));
        paint(&view, cx);
        let down = scroll(&view, cx);
        assert!(down > px(0.0), "the wheel down scrolls down: {down:?}");

        cx.simulate_event(wheel(60.0, at));
        paint(&view, cx);
        assert!(scroll(&view, cx) < down, "the wheel up scrolls up");

        // Both ends are clamped, and scrolling is not an edit.
        cx.simulate_event(wheel(100_000.0, at));
        paint(&view, cx);
        assert_eq!(scroll(&view, cx), px(0.0));
        cx.simulate_event(wheel(-100_000.0, at));
        paint(&view, cx);
        assert_eq!(scroll(&view, cx), height(&view, cx) - px(HEIGHT));
        assert_eq!(caret(&view, cx), 0);
        assert!(log.borrow().is_empty());
    }

    /// The editor above a gpui-scrolled `div`, to compare the two on one event.
    struct Page {
        editor: Entity<Editor>,
        scroll: ScrollHandle,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().flex().flex_col().child(div().h(px(HEIGHT / 2.0)).child(self.editor.clone())).child(
                div()
                    .id("scrolled")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(div().h(px(5000.0)).child("tall")),
            )
        }
    }

    #[gpui::test]
    fn the_wheel_moves_the_editor_and_a_scrolled_div_the_same_way(cx: &mut TestAppContext) {
        cx.update(init);
        let (page, cx) = cx.add_window_view(|_, cx| Page {
            editor: cx.new(|cx| Editor::new(paragraphs(100), cx)),
            scroll: ScrollHandle::new(),
        });
        cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
        let draw = |page: &Entity<Page>, cx: &mut VisualTestContext| {
            cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(page.clone()))
        };
        draw(&page, cx);
        let editor = page.read_with(cx, |page, _| page.editor.clone());

        // The same event over the editor, then over the div: the content moves the same way.
        cx.simulate_event(wheel(-120.0, point(px(WIDTH / 2.0), px(HEIGHT / 4.0))));
        draw(&page, cx);
        let down = scroll(&editor, cx);
        assert!(down > px(0.0), "the wheel down scrolls down: {down:?}");

        cx.simulate_event(wheel(-120.0, point(px(WIDTH / 2.0), px(HEIGHT * 3.0 / 4.0))));
        draw(&page, cx);
        let div_offset = page.read_with(cx, |page, _| page.scroll.offset().y);
        assert_eq!(div_offset, -down, "the div and the editor follow the same delta");
    }

    #[gpui::test]
    fn move_to_end_reveals_the_caret_without_a_change(cx: &mut TestAppContext) {
        let document = paragraphs(100);
        let (view, cx) = open(&document, cx);
        let log = events(&view, cx);

        view.update(cx, |view, cx| view.move_to_end(cx));
        paint(&view, cx);
        assert_eq!(caret(&view, cx), document.len());
        assert_eq!(selection(&view, cx), None);
        assert!(visible(&view, cx, document.len()), "the caret is scrolled into view");
        assert!(log.borrow().is_empty());
    }

    #[gpui::test]
    fn the_platform_input_handler_reads_and_replaces_ranges(cx: &mut TestAppContext) {
        let (view, cx) = open("hello\nworld", cx);
        focus(&view, cx);

        // The test platform has no input method, so the calls it makes for one
        // are made here: the same surface, called the same way.
        view.update_in(cx, |view, window, cx| {
            assert_eq!(view.text_for_range(0..5, &mut None, window, cx).as_deref(), Some("hello"));

            let selection = view.selected_text_range(true, window, cx);
            assert_eq!(selection.map(|selection| selection.range), Some(0..0));

            // A composition replaces its own preedit, not the text before it.
            view.replace_and_mark_text_in_range(None, "に", None, window, cx);
            view.replace_and_mark_text_in_range(None, "にほ", None, window, cx);
            assert_eq!(view.marked_text_range(window, cx), Some(0..2), "in UTF-16 units");
            assert_eq!(view.text_for_range(0..2, &mut None, window, cx).as_deref(), Some("にほ"));

            // Committing the composition replaces the marked range.
            view.replace_text_in_range(None, "にほん", window, cx);
            assert_eq!(view.marked_text_range(window, cx), None);

            // The geometry calls the platform makes for the caret and the IME.
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(WIDTH), px(HEIGHT)));
            assert!(view.bounds_for_range(0..3, bounds, window, cx).is_some());
            assert_eq!(view.character_index_for_point(point_at_origin(), window, cx), Some(0));
            view.unmark_text(window, cx);
        });
        assert_eq!(text(&view, cx), "にほんhello\nworld");
        paint(&view, cx);
    }

    // ------------------------------------------------------------ Markdown styles

    /// A note with one of every style.
    const STYLED: &str = "---\ntitle: A\n---\n# Heading\n\n**strong** *emphasis* ~~struck~~ `code`\n\n> quote\n\n- item\n\n- [ ] task\n\n1. one\n\n```\nfenced\n```\n\n[[Link]] and #tag\n";

    /// Every face the elements of `STYLED` are drawn with.
    fn every_face(face: Face) -> bool {
        face.bold || face.italic || face.struck || face.mono || face.underline || face.tone != Tone::Body
    }

    #[gpui::test]
    fn every_style_is_drawn_at_a_wide_and_a_narrow_width(cx: &mut TestAppContext) {
        let (view, cx) = open(STYLED, cx);
        for width in [WIDTH, 400.0, 160.0] {
            resize(&view, cx, width, HEIGHT);
            paint(&view, cx);
            let drawn = drawn_faces(&view, cx);
            for found in [Face::bold(), Face::italic(), Face::struck(), Face::mono(Tone::Body), Face::accent()] {
                assert!(drawn.contains(&found), "{found:?} is drawn at {width}: {drawn:?}");
            }
            for tone in [Tone::Muted, Tone::Faint] {
                assert!(drawn.iter().any(|face| face.tone == tone), "something is {tone:?} at {width}: {drawn:?}");
            }

            // The caret paints at every byte of the styled note.
            for offset in 0..=STYLED.len() {
                view.update(cx, |view, _| view.buffer.move_to(offset, false));
                paint(&view, cx);
            }
        }
        assert!(every_face(Face::bold()), "every kind of face the test looks for is one of them");
    }

    #[gpui::test]
    fn typing_into_a_styled_word_keeps_it_styled(cx: &mut TestAppContext) {
        let (view, cx) = open("a **bold** z", cx);
        focus(&view, cx);
        move_caret(&view, cx, 6);

        // One character per frame, the way a person types: the word and its
        // marks are styled again from the text that is now drawn.
        for typed in ["x", "y", "z"] {
            cx.simulate_input(typed);
            paint(&view, cx);
            let drawn = drawn_faces(&view, cx);
            assert!(drawn.contains(&Face::bold()), "still bold after {typed:?}: {drawn:?}");
        }
        assert_eq!(text(&view, cx), "a **boxyzld** z");
    }

    #[gpui::test]
    fn clicking_inside_bold_text_edits_the_bold_word(cx: &mut TestAppContext) {
        let source = "plain **bold text** plain";
        let (view, cx) = open(source, cx);
        let inside = source.find("old").unwrap_or_default();

        click(&view, cx, inside, Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), inside, "the click landed inside the bold word");

        cx.simulate_input("X");
        assert_eq!(text(&view, cx), "plain **bXold text** plain");
        paint(&view, cx);
        let drawn = drawn_faces(&view, cx);
        assert!(drawn.contains(&Face::bold()), "the word is still bold: {drawn:?}");
        assert!(
            paragraph_text(&view, cx, 0).is_some_and(|text| text.starts_with("plain **bXold")),
            "its marks are still drawn: {:?}",
            paragraph_text(&view, cx, 0)
        );
    }

    // ---------------------------------------------------------------- live preview

    #[gpui::test]
    fn live_preview_hides_the_marks_of_an_element_the_caret_is_not_in(cx: &mut TestAppContext) {
        let source = "some **bold** text";
        let (view, cx) = open(source, cx);
        assert_eq!(caret(&view, cx), 0, "the caret starts outside the bold word");
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("some bold text"), "the ** are left out");

        // A click on the `o` of `bold` lands on it in the source, and its marks reappear.
        click(&view, cx, 8, Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), 8, "the click found the hidden-offset source position");
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some(source), "the marks show while the caret is inside");
    }

    #[gpui::test]
    fn walking_the_caret_through_an_element_moves_it_right(cx: &mut TestAppContext) {
        let source = "some **bold** text";
        let (view, cx) = open(source, cx);
        focus(&view, cx);
        move_caret(&view, cx, 5);
        paint(&view, cx);

        // Right from the opening `**` to the end of the line, one offset at a time.
        let mut previous: Option<(usize, Pixels)> = None;
        for offset in 6..=source.len() {
            press(&view, cx, "right");
            assert_eq!(caret(&view, cx), offset, "one offset per arrow");
            let drawn = paragraph_text(&view, cx, 0).unwrap_or_default().len();
            let x = caret_x(&view, cx, offset);
            // The marks hide at the end of the element, which reflows the line: only
            // compare positions drawn from the same text.
            if let Some((length, before)) = previous
                && length == drawn
            {
                assert!(x >= before, "x went backwards at {offset}: {x:?} after {before:?}");
            }
            previous = Some((drawn, x));
        }
    }

    #[gpui::test]
    fn a_heading_hash_leaves_the_line_only_while_the_caret_is_away(cx: &mut TestAppContext) {
        let (view, cx) = open(HEADING_NOTE, cx);
        move_caret(&view, cx, 8);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("Title"), "`# ` is left out off the line");
        let away = paragraph_heights(&view, cx);

        move_caret(&view, cx, 0);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("# Title"), "the caret on the line shows it");
        assert_eq!(paragraph_heights(&view, cx), away, "the heading stays as tall without its `# `");
    }

    #[gpui::test]
    fn a_selection_reaching_into_an_element_shows_its_marks(cx: &mut TestAppContext) {
        let source = "above\nsome **bold** text";
        let (view, cx) = open(source, cx);
        select(&view, cx, 0..14);
        paint(&view, cx);
        assert_eq!(selection(&view, cx), Some(0..14));
        assert_eq!(paragraph_text(&view, cx, 1).as_deref(), Some("some **bold** text"), "the selected line is source");

        // The highlight of the selection covers the characters it is drawn over.
        let (right, x) = view.read_with(cx, |view, _| {
            let layout = view.layout.borrow();
            let rects = layout.selection_rects(0..14, point(px(0.0), px(0.0)));
            (rects.last().map(|rect| rect.right()), layout.caret(14).x)
        });
        let right = right.unwrap_or_default();
        assert!((right - x).abs() <= px(1.0), "the last rect ends at the caret: {right:?} against {x:?}");
    }

    #[gpui::test]
    fn up_and_down_keep_the_column_across_a_line_whose_marks_are_hidden(cx: &mut TestAppContext) {
        // Both lines draw the same text; the second one draws it with `**` hidden.
        let document = "0123456789012345678901234\n**0123456789**012345678901234";
        let (view, cx) = open(document, cx);
        focus(&view, cx);
        move_caret(&view, cx, 20);
        press(&view, cx, "down");
        assert_eq!(caret(&view, cx), 50, "down lands on the same drawn column of the line below");
        press(&view, cx, "up");
        assert_eq!(caret(&view, cx), 20, "up comes back where it started");
    }

    #[gpui::test]
    fn typing_inside_an_element_keeps_its_marks_shown(cx: &mut TestAppContext) {
        let (view, cx) = open("a **bold** z", cx);
        focus(&view, cx);
        move_caret(&view, cx, 6);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("a **bold** z"));

        cx.simulate_input("x");
        paint(&view, cx);
        assert_eq!(text(&view, cx), "a **boxld** z");
        assert_eq!(caret(&view, cx), 7);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("a **boxld** z"), "the marks stay while typing");
    }

    // ------------------------------------------------- the elements of Live Preview

    #[gpui::test]
    fn a_wikilink_is_drawn_as_its_text(cx: &mut TestAppContext) {
        let source = "a [[Note|text]] b";
        let (view, cx) = open(source, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("a text b"), "the brackets and the note are left out");

        move_caret(&view, cx, 6);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some(source), "the caret inside the link shows its source");
    }

    #[gpui::test]
    fn a_wikilink_to_a_heading_is_drawn_as_a_path(cx: &mut TestAppContext) {
        let (view, cx) = open("[[Note#Head]] and [[#Here]]", cx);
        move_caret(&view, cx, 16);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("Note > Head and Here"));
    }

    #[gpui::test]
    fn an_external_link_is_drawn_as_its_text(cx: &mut TestAppContext) {
        let source = "see [t](https://e.org) now";
        let (view, cx) = open(source, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("see t now"));
        let accent = view.read_with(cx, |view, _| view.layout.borrow().faces(0).to_vec());
        assert!(
            accent.iter().any(|(_, face)| face.underline && face.tone == Tone::Accent),
            "the text of a link is accent and underlined: {accent:?}"
        );
    }

    #[gpui::test]
    fn a_secondary_click_on_an_external_link_opens_its_url(cx: &mut TestAppContext) {
        let (view, cx) = open("see [t](https://e.org) now", cx);
        let log = events(&view, cx);

        mouse_down(&view, cx, 5, Modifiers::secondary_key());
        mouse_up(&view, cx, 5, Modifiers::secondary_key());
        assert!(!log.borrow().is_empty(), "the url was not opened");
        for event in log.borrow().iter() {
            assert!(matches!(event, EditorEvent::OpenUrl(url) if url == "https://e.org"), "{:?}", log.borrow());
        }
        assert_eq!(caret(&view, cx), 0, "a secondary click does not move the caret");
    }

    #[gpui::test]
    fn an_inline_element_hides_its_marks_away_from_the_caret(cx: &mut TestAppContext) {
        // The source, what is drawn away from the element, and an offset inside it.
        let cases = [
            ("a ==x== b", "a x b", 4),
            ("a \\* b", "a * b", 3),
            ("a &amp; b", "a & b", 4),
            ("a %%c%% b", "a %%c%% b", 5),
        ];
        for (source, away, inside) in cases {
            let (view, cx) = open(source, cx);
            assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some(away), "{source:?} away from the caret");

            move_caret(&view, cx, inside);
            paint(&view, cx);
            assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some(source), "{source:?} with the caret inside");
        }

        // A comment is the one element that never hides (rule 5), and it is faint.
        let (view, cx) = open("a %%c%% b", cx);
        let faces = view.read_with(cx, |view, _| view.layout.borrow().faces(0).to_vec());
        assert!(
            faces.iter().any(|(range, face)| *range == (2..7) && face.tone == Tone::Faint),
            "the comment is faint: {faces:?}"
        );
    }

    #[gpui::test]
    fn a_footnote_is_drawn_as_its_number(cx: &mut TestAppContext) {
        let source = "note[^1] here\n\n[^1]: the note";
        let (view, cx) = open(source, cx);
        let definition = source.find("[^1]:").unwrap_or_default();
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("note[1] here"), "the reference is its number");
        assert_eq!(paragraph_text(&view, cx, 2).as_deref(), Some("1. the note"), "the definition is a number inline");

        move_caret(&view, cx, 4);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("note[^1] here"), "the caret on the line shows it");

        move_caret(&view, cx, definition + 2);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 2).as_deref(), Some("[^1]: the note"), "and so does the definition");
    }

    #[gpui::test]
    fn a_list_indents_each_level_and_draws_a_bullet(cx: &mut TestAppContext) {
        let (view, cx) = open("- a\n  - b", cx);
        move_caret(&view, cx, 9);
        paint(&view, cx);
        let (first, second) = view.read_with(cx, |view, _| {
            let layout = view.layout.borrow();
            (layout.inset(0), layout.inset(1))
        });
        assert_eq!((first, second), (px(24.0), px(48.0)), "a level is 24 further in");
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("a"), "the bullet replaces the marker");
        assert_eq!(paragraph_text(&view, cx, 1).as_deref(), Some("  b"), "the inner bullet too");

        // The source of the marker shows while the caret is inside it (rule 4).
        move_caret(&view, cx, 1);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("- a"));
        assert_eq!(paragraph_text(&view, cx, 1).as_deref(), Some("  b"), "only on the line with the caret");
    }

    #[gpui::test]
    fn a_numbered_item_is_drawn_as_typed(cx: &mut TestAppContext) {
        let (view, cx) = open("1. one\n2. two", cx);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("1. one"));
        assert_eq!(paragraph_text(&view, cx, 1).as_deref(), Some("2. two"));
    }

    #[gpui::test]
    fn a_long_item_wraps_under_its_own_text(cx: &mut TestAppContext) {
        let (view, cx) = open("- one two three four five six seven eight nine ten eleven twelve", cx);
        resize(&view, cx, 300.0, HEIGHT);
        let end = text(&view, cx).len();
        move_caret(&view, cx, end);
        paint(&view, cx);
        let heights = paragraph_heights(&view, cx);
        assert!(heights.first().is_some_and(|height| *height > px(36.0)), "the item wraps: {heights:?}");
    }

    #[gpui::test]
    fn a_quote_draws_a_bar_per_level_and_hides_its_marker(cx: &mut TestAppContext) {
        let (view, cx) = open("> a\n> > b\n\nplain", cx);
        // Away from the markers, so that their source is hidden.
        move_caret(&view, cx, 15);
        paint(&view, cx);
        let bars = view.read_with(cx, |view, _| {
            let layout = view.layout.borrow();
            (layout.bars(0), layout.bars(1), layout.bars(2), layout.bars(3))
        });
        assert_eq!(bars, (1, 2, 0, 0), "one bar per level, and none beside plain text");
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("a"));
        assert_eq!(paragraph_text(&view, cx, 1).as_deref(), Some("b"));

        // `>` shows on the line the caret is on, and nowhere else (rule 2).
        move_caret(&view, cx, 0);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("> a"));
        assert_eq!(paragraph_text(&view, cx, 1).as_deref(), Some("b"));
    }

    #[gpui::test]
    fn a_fence_is_a_strip_until_the_caret_is_in_the_block(cx: &mut TestAppContext) {
        let source = "```rust\nlet x = 1;\n```\nafter";
        let (view, cx) = open(source, cx);
        let after = source.find("after").unwrap_or_default();
        move_caret(&view, cx, after);
        paint(&view, cx);
        let heights = paragraph_heights(&view, cx);
        assert_eq!(heights.len(), 4);
        assert!(paragraph_text(&view, cx, 0).is_none(), "the opening fence is a strip");
        assert!(paragraph_text(&view, cx, 2).is_none(), "and so is the closing one");
        assert_eq!(paragraph_text(&view, cx, 1).as_deref(), Some("let x = 1;"), "the code itself is drawn");
        assert!(heights[0] < heights[1], "a strip is half a line: {:?}", heights[0]);

        // With the caret in the block, its fences are text again.
        let inside = source.find("let").unwrap_or_default();
        move_caret(&view, cx, inside);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("```rust"), "the fence shows in the block");
        assert_eq!(paragraph_text(&view, cx, 2).as_deref(), Some("```"));
    }

    #[gpui::test]
    fn a_code_line_is_monospace_and_does_not_wrap(cx: &mut TestAppContext) {
        let source = "```\nlet x = a very long line of code that a narrow window cannot hold\n```\nafter";
        let (view, cx) = open(source, cx);
        let after = source.find("after").unwrap_or_default();
        move_caret(&view, cx, after);
        resize(&view, cx, 240.0, HEIGHT);
        paint(&view, cx);
        let faces = view.read_with(cx, |view, _| view.layout.borrow().faces(1).to_vec());
        assert!(faces.iter().any(|(_, face)| face.mono), "code is monospace: {faces:?}");
        let heights = paragraph_heights(&view, cx);
        assert!(heights.get(1).is_some_and(|height| *height < px(30.0)), "it is cut, not wrapped: {heights:?}");
    }

    #[gpui::test]
    fn front_matter_edges_are_strips_and_its_body_is_muted(cx: &mut TestAppContext) {
        let source = "---\ntitle: A\n---\n# Heading";
        let (view, cx) = open(source, cx);
        let heading = source.find("# Heading").unwrap_or_default();
        move_caret(&view, cx, heading);
        paint(&view, cx);
        assert!(paragraph_text(&view, cx, 0).is_none(), "the opening `---` is a strip");
        assert!(paragraph_text(&view, cx, 2).is_none(), "and the closing one");
        assert_eq!(paragraph_text(&view, cx, 1).as_deref(), Some("title: A"));
        let faces = view.read_with(cx, |view, _| view.layout.borrow().faces(1).to_vec());
        assert!(
            faces.iter().any(|(_, face)| face.mono && face.tone == Tone::Muted),
            "front matter is monospace and muted: {faces:?}"
        );
    }

    #[gpui::test]
    fn a_rule_draws_a_line_instead_of_its_characters(cx: &mut TestAppContext) {
        let source = "a\n\n---\nb";
        let (view, cx) = open(source, cx);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 2).as_deref(), Some(""), "the characters of a rule are left out");

        let rule = source.find("---").unwrap_or_default();
        move_caret(&view, cx, rule + 1);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 2).as_deref(), Some("---"), "the caret on the line shows them");
    }

    #[gpui::test]
    fn a_setext_underline_is_a_strip_under_its_heading(cx: &mut TestAppContext) {
        let source = "Title\n===\nbody";
        let (view, cx) = open(source, cx);
        let body = source.find("body").unwrap_or_default();
        move_caret(&view, cx, body);
        paint(&view, cx);
        assert!(paragraph_text(&view, cx, 1).is_none(), "the underline is a strip");
        let heights = paragraph_heights(&view, cx);
        assert!(heights.get(1).is_some_and(|height| *height < px(16.0)), "half a line: {heights:?}");

        move_caret(&view, cx, 0);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 1).as_deref(), Some("==="), "in the heading it shows");
    }

    #[gpui::test]
    fn the_arrow_keys_walk_every_offset_of_every_kind_of_line(cx: &mut TestAppContext) {
        let source = "# Head\n> quote\n- item\n1. one\n```\ncode\n```\nTitle\n===\na **b** c";
        let (view, cx) = open(source, cx);
        focus(&view, cx);
        move_caret(&view, cx, 0);
        for offset in 1..=source.len() {
            press(&view, cx, "right");
            assert_eq!(caret(&view, cx), offset, "one offset per arrow, at {offset}");
        }
    }

    #[gpui::test]
    fn a_click_on_each_kind_of_line_lands_on_the_character_under_it(cx: &mut TestAppContext) {
        let cases = [
            ("# Heading", 4),
            ("> quoted", 4),
            ("- item", 4),
            ("1. one", 4),
            ("**bold**", 4),
            ("`code`", 3),
            ("a [[Note]] b", 6),
            ("    code", 6),
        ];
        for (source, offset) in cases {
            let (view, cx) = open(source, cx);
            click(&view, cx, offset, Modifiers::none());
            assert_eq!(caret(&view, cx), offset, "the click on {source:?} landed on {offset}");
        }

        // A click on the code of a fence lands in it.
        let (view, cx) = open("```\ncode\n```", cx);
        click(&view, cx, 5, Modifiers::none());
        assert_eq!(caret(&view, cx), 5, "the click landed in the code of the block");
    }

    #[gpui::test]
    fn source_mode_draws_the_exact_source_of_every_kind_of_line(cx: &mut TestAppContext) {
        let source = "---\ntitle: A\n---\n# Head\n\n**bold** and [[Note|text]] and `code` and #tag\n\n> quote\n\n- item\n\n1. one\n\n```rust\ncode\n```\n\n---\n\nTitle\n===\n\n[^1] ref\n\n[^1]: def\n\n%%comment%% ^block-id";
        let (view, cx) = open(source, cx);
        resize(&view, cx, WIDTH, 1200.0);
        view.update(cx, |view, cx| view.set_mode(Mode::Source, cx));
        paint(&view, cx);

        let count = source.split('\n').count();
        let drawn: Vec<String> = (0..count).map(|index| paragraph_text(&view, cx, index).unwrap_or_default()).collect();
        assert_eq!(drawn.join("\n"), source, "every character of the source is drawn");
    }

    #[gpui::test]
    fn source_mode_shows_every_character_and_keeps_the_state(cx: &mut TestAppContext) {
        let (view, cx) = open("some **bold** text", cx);
        focus(&view, cx);
        move_caret(&view, cx, 4);
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("some bold text"));
        cx.simulate_input("x");
        paint(&view, cx);
        let source = text(&view, cx);
        let position = caret(&view, cx);
        let undo = view.read_with(cx, |view, _| view.buffer.undo_depth());

        view.update(cx, |view, cx| view.set_mode(Mode::Source, cx));
        paint(&view, cx);
        assert_eq!(view.read_with(cx, |view, _| view.mode()), Mode::Source);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some(source.as_str()), "the source is drawn whole");
        assert_eq!(text(&view, cx), source);
        assert_eq!(caret(&view, cx), position);
        assert_eq!(view.read_with(cx, |view, _| view.buffer.undo_depth()), undo);

        view.update(cx, |view, cx| view.set_mode(Mode::LivePreview, cx));
        paint(&view, cx);
        assert_eq!(paragraph_text(&view, cx, 0).as_deref(), Some("somex bold text"), "back to Live Preview");
    }

    #[gpui::test]
    fn a_one_line_field_has_no_modes(cx: &mut TestAppContext) {
        let (field, cx) = open_input("some **bold** text", "", cx);
        field.update(cx, |field, cx| field.set_mode(Mode::Source, cx));
        paint(&field, cx);
        assert_eq!(field.read_with(cx, |field, _| field.mode()), Mode::LivePreview, "a field draws its text as it is");
        assert_eq!(paragraph_text(&field, cx, 0).as_deref(), Some("some **bold** text"));
    }

    // --------------------------------------------------------------- one-line fields

    #[gpui::test]
    fn password_masks_unicode_and_blocks_copy_and_cut(cx: &mut TestAppContext) {
        cx.update(init);
        let (view, cx) = cx.add_window_view(|_, cx| Editor::password("Password", cx));
        focus(&view, cx);
        cx.simulate_input("xΩ🔑");
        paint(&view, cx);
        view.update_in(cx, |view, window, cx| {
            assert_eq!(view.layout.borrow().paragraph_text(0), Some("•••"));
            assert!(view.text_for_range(0..4, &mut None, window, cx).is_none());
        });
        cx.write_to_clipboard(ClipboardItem::new_string("untouched".to_owned()));
        press(&view, cx, "secondary-a secondary-c secondary-x");
        assert_eq!(clipboard(cx), "untouched");
        assert_eq!(text(&view, cx), "xΩ🔑");
    }

    #[gpui::test]
    fn a_one_line_field_types_without_styles_or_wrapping(cx: &mut TestAppContext) {
        let (view, cx) = open_input("", "Type here", cx);
        let log = events(&view, cx);
        focus(&view, cx);

        cx.simulate_input("a #tag **x**");
        paint(&view, cx);
        assert_eq!(text(&view, cx), "a #tag **x**");
        assert!(log.borrow().iter().all(|event| *event == EditorEvent::Changed));
        assert!(drawn_faces(&view, cx).is_empty(), "a field is not styled: {:?}", drawn_faces(&view, cx));
        assert!(view.read_with(cx, |view, _| view.layout.borrow().single_line()));
        assert_eq!(height(&view, cx), line_height(&view, cx), "a field never wraps");
    }

    #[gpui::test]
    fn a_one_line_field_turns_breaks_into_spaces(cx: &mut TestAppContext) {
        let (view, cx) = open_input("", "Type here", cx);
        focus(&view, cx);

        // A paste of several lines keeps its words and loses its breaks.
        cx.write_to_clipboard(ClipboardItem::new_string("one\r\ntwo\nthree".to_owned()));
        press(&view, cx, "secondary-v");
        assert_eq!(text(&view, cx), "one two three");
        assert_eq!(caret(&view, cx), 13);
        assert_eq!(height(&view, cx), line_height(&view, cx));

        // The same for text an input method commits.
        view.update_in(cx, |view, window, cx| view.replace_text_in_range(None, "a\nb", window, cx));
        paint(&view, cx);
        assert_eq!(text(&view, cx), "one two threea b");
        assert_eq!(height(&view, cx), line_height(&view, cx));
    }

    #[gpui::test]
    fn an_empty_one_line_field_shows_its_placeholder(cx: &mut TestAppContext) {
        let (view, cx) = open_input("", "Type here", cx);
        focus(&view, cx);

        assert_eq!(text(&view, cx), "");
        assert_eq!(view.read_with(cx, |view, _| view.input.clone()), Some(SharedString::new("Type here")));
        paint(&view, cx);
        assert_eq!(scroll_x(&view, cx), px(0.0));

        // Typing replaces it, backspacing the last character brings it back.
        cx.simulate_input("a");
        paint(&view, cx);
        assert_eq!(text(&view, cx), "a");
        press(&view, cx, "backspace");
        paint(&view, cx);
        assert_eq!(text(&view, cx), "");
        assert_eq!(caret(&view, cx), 0);
    }

    #[gpui::test]
    fn a_one_line_field_scrolls_sideways_to_keep_the_caret_in_view(cx: &mut TestAppContext) {
        let (view, cx) = open_input("", "Type here", cx);
        focus(&view, cx);
        assert_eq!(scroll_x(&view, cx), px(0.0));

        // More text than a line holds: the field scrolls instead of wrapping.
        let long = "x".repeat(400);
        cx.simulate_input(&long);
        paint(&view, cx);
        assert_eq!(text(&view, cx), long);
        let scrolled = scroll_x(&view, cx);
        assert!(scrolled > px(0.0), "the field scrolled sideways: {scrolled:?}");

        let (caret_x, width) =
            view.read_with(cx, |view, _| (view.layout.borrow().caret(long.len()).x, view.column.get().size.width));
        assert!(caret_x - scrolled >= px(0.), "the caret is not left of the field");
        assert!(caret_x - scrolled <= width, "the caret is not right of the field");
        assert_eq!(height(&view, cx), line_height(&view, cx));

        // Back at the start of the text it scrolls back.
        press(&view, cx, "secondary-left");
        paint(&view, cx);
        assert_eq!(caret(&view, cx), 0, "secondary-left is the start of the line in a field");
        assert_eq!(scroll_x(&view, cx), px(0.0));
    }

    actions!(ui_tests, [HostUp, HostDown, HostEnter, HostTab]);

    /// A view that hosts a one-line field and binds the keys a field leaves for
    /// its host, the way a form does.
    struct Host {
        editor: Entity<Editor>,
        fired: Rc<RefCell<Vec<&'static str>>>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context("Input")
                .size_full()
                .on_action(cx.listener(|host: &mut Self, _: &HostUp, _, _| host.fired.borrow_mut().push("up")))
                .on_action(cx.listener(|host: &mut Self, _: &HostDown, _, _| host.fired.borrow_mut().push("down")))
                .on_action(cx.listener(|host: &mut Self, _: &HostEnter, _, _| host.fired.borrow_mut().push("enter")))
                .on_action(cx.listener(|host: &mut Self, _: &HostTab, _, _| host.fired.borrow_mut().push("tab")))
                .child(self.editor.clone())
        }
    }

    #[gpui::test]
    fn a_one_line_field_leaves_enter_and_up_down_and_tab_to_its_host(cx: &mut TestAppContext) {
        cx.update(init);
        cx.update(|app| {
            app.bind_keys(vec![
                KeyBinding::new("up", HostUp, Some("Input")),
                KeyBinding::new("down", HostDown, Some("Input")),
                KeyBinding::new("enter", HostEnter, Some("Input")),
                KeyBinding::new("tab", HostTab, Some("Input")),
            ])
        });
        let fired = Rc::new(RefCell::new(Vec::new()));
        let log = fired.clone();
        let (host, cx) = cx.add_window_view(|_, cx| Host {
            editor: cx.new(|cx| Editor::single_line("abc".to_owned(), "Type here", cx)),
            fired: log,
        });
        cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
        let editor = host.read_with(cx, |host, _| host.editor.clone());
        let handle = editor.read_with(cx, |editor, _| editor.focus_handle.clone());
        cx.update(|window, _| window.focus(&handle));
        cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(host.clone()));

        for keys in ["up", "down", "enter", "tab"] {
            cx.simulate_keystrokes(keys);
            cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(host.clone()));
        }
        assert_eq!(
            *fired.borrow(),
            ["up", "down", "enter", "tab"],
            "the field leaves the arrows, enter and tab to its host"
        );
        assert_eq!(text(&editor, cx), "abc", "and nothing typed a line break");
        assert_eq!(caret(&editor, cx), 0);
    }

    // ------------------------------------------------ the place of the line in the field

    /// A view that hosts a one-line field in a box of a fixed height, below the
    /// top of the window, built like the row of a group in the graph controls
    /// (`crates/olivin/src/graph_bar.rs`).
    struct Boxed {
        editor: Entity<Editor>,
        /// The height the host gives the field.
        height: f32,
    }

    impl Render for Boxed {
        fn render(&mut self, _: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().pt(px(100.0)).child(
                div()
                    .flex()
                    .items_center()
                    .h(px(self.height))
                    .px(px(6.0))
                    .id("field-box")
                    .debug_selector(|| "field-box".to_owned())
                    .child(self.editor.clone()),
            )
        }
    }

    /// Draws one frame of the host view.
    fn paint_host(host: &Entity<Boxed>, cx: &mut VisualTestContext) {
        cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(host.clone()));
    }

    /// A focused one-line field in a box `height` high, drawn once.
    fn open_boxed<'a>(
        text: &str,
        height: f32,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Boxed>, Entity<Editor>, &'a mut VisualTestContext) {
        cx.update(init);
        let text = text.to_owned();
        let (host, cx) = cx
            .add_window_view(|_, cx| Boxed { editor: cx.new(|cx| Editor::single_line(text, "Type here", cx)), height });
        cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
        let field = host.read_with(cx, |host, _| host.editor.clone());
        let handle = field.read_with(cx, |field, _| field.focus_handle.clone());
        cx.update(|window, _| window.focus(&handle));
        paint_host(&host, cx);
        (host, field, cx)
    }

    /// The bounds of the box the host gives the field.
    fn box_bounds(cx: &mut VisualTestContext) -> Bounds<Pixels> {
        cx.debug_bounds("field-box").expect("the box is in the frame")
    }

    /// Where the text of the field starts, in window pixels.
    fn field_origin(field: &Entity<Editor>, cx: &mut TestAppContext) -> Point<Pixels> {
        field.read_with(cx, |field, _| field.text_origin(field.column.get()))
    }

    /// The x of the caret for `offset`, in window pixels.
    fn field_caret_x(field: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) -> Pixels {
        field.read_with(cx, |field, _| field.text_origin(field.column.get()).x + field.layout.borrow().caret(offset).x)
    }

    /// The bounds the caret was painted in, in the last frame.
    fn drawn_caret(field: &Entity<Editor>, cx: &mut TestAppContext) -> Bounds<Pixels> {
        let carets = field.read_with(cx, |field, _| field.drawn_carets.borrow().clone());
        assert_eq!(carets.len(), 1, "one caret: {carets:?}");
        *carets.first().expect("the focused field painted a caret")
    }

    #[gpui::test]
    fn a_one_line_field_stands_in_the_middle_of_the_box_its_host_gives_it(cx: &mut TestAppContext) {
        for height in [24.0, 40.0] {
            let (host, field, cx) = open_boxed("abcdef", height, cx);
            paint_host(&host, cx);
            let bounds = box_bounds(cx);
            assert_eq!(bounds.size.height, px(height), "the field gets the height of the box");

            let caret = drawn_caret(&field, cx);
            assert!(
                caret.top() >= bounds.top() && caret.bottom() <= bounds.bottom(),
                "the caret lies inside the box: {caret:?} in {bounds:?}"
            );
            let off = (caret.center().y - bounds.center().y).abs();
            assert!(
                off <= px(1.0),
                "the middle of the line is the middle of the box: {caret:?} in {bounds:?}, off by {off:?}"
            );
        }
    }

    #[gpui::test]
    fn a_box_one_line_high_or_lower_leaves_no_room_above_the_line(cx: &mut TestAppContext) {
        // Exactly one line high: there is nothing to centre the line in.
        let (host, field, cx) = open_boxed("abcdef", 24.0, cx);
        paint_host(&host, cx);
        let bounds = box_bounds(cx);
        assert_eq!(bounds.size.height, line_height(&field, cx), "the box is exactly one line high");
        assert_eq!(field_origin(&field, cx).y, bounds.top(), "no room above the line");

        // Lower than one line: the room is 0, not below 0.
        let (host, field, cx) = open_boxed("abcdef", 8.0, cx);
        paint_host(&host, cx);
        let bounds = box_bounds(cx);
        assert!(bounds.size.height < line_height(&field, cx), "the box is lower than one line");
        assert_eq!(field_origin(&field, cx).y, bounds.top(), "the room above the line is 0, not below 0");
    }

    #[gpui::test]
    fn an_empty_one_line_field_paints_its_placeholder_where_its_text_starts(cx: &mut TestAppContext) {
        let (host, field, cx) = open_boxed("", 40.0, cx);
        paint_host(&host, cx);
        let origin = field_origin(&field, cx);
        let painted = field.read_with(cx, |field, _| field.drawn_placeholder.borrow().clone());
        assert_eq!(painted.len(), 1, "the placeholder was painted once: {painted:?}");
        assert_eq!(painted.first().copied(), Some(origin), "the placeholder starts where the text does");

        let bounds = box_bounds(cx);
        assert!(
            origin.y >= bounds.top() && origin.y < bounds.bottom(),
            "the placeholder is in the box: {origin:?} in {bounds:?}"
        );
    }

    #[gpui::test]
    fn a_click_and_a_drag_in_a_one_line_field_land_where_they_are_drawn(cx: &mut TestAppContext) {
        let (host, field, cx) = open_boxed("abcdef", 40.0, cx);
        paint_host(&host, cx);
        let bounds = box_bounds(cx);
        let middle = bounds.center().y;

        // The middle of the box, a pixel into the third character.
        let third = point(field_caret_x(&field, cx, 2) + px(1.0), middle);
        cx.simulate_click(third, Modifiers::none());
        paint_host(&host, cx);
        let at = caret(&field, cx);
        assert!(at == 2 || at == 3, "the click landed in the third character, not at {at}");

        // A drag along the line selects text inside the box.
        let (start, end) = (point(field_caret_x(&field, cx, 0), middle), point(field_caret_x(&field, cx, 4), middle));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        paint_host(&host, cx);
        assert_eq!(selection(&field, cx), Some(0..4), "the drag selected `abcd`");

        let rects = field.read_with(cx, |field, _| field.drawn_selections.borrow().clone());
        assert!(!rects.is_empty(), "the selection was painted");
        for rect in rects {
            assert!(
                rect.top() >= bounds.top() && rect.bottom() <= bounds.bottom(),
                "the selection lies inside the box: {rect:?} in {bounds:?}"
            );
        }
    }

    #[gpui::test]
    fn a_long_one_line_field_scrolls_sideways_but_never_up_or_down(cx: &mut TestAppContext) {
        let (host, field, cx) = open_boxed("", 40.0, cx);
        paint_host(&host, cx);

        let typed = "x".repeat(200);
        cx.simulate_input(&typed);
        paint_host(&host, cx);
        assert_eq!(text(&field, cx), typed);
        assert_eq!(scroll(&field, cx), px(0.0), "a field does not scroll up or down");
        assert!(scroll_x(&field, cx) > px(0.0), "it scrolls sideways to keep the caret in view");

        for keys in ["home", "end"] {
            paint_host(&host, cx);
            cx.simulate_keystrokes(keys);
            paint_host(&host, cx);
            assert_eq!(scroll(&field, cx), px(0.0), "no vertical scroll after {keys}");

            let bounds = box_bounds(cx);
            let caret = drawn_caret(&field, cx);
            assert!(
                caret.top() >= bounds.top() && caret.bottom() <= bounds.bottom(),
                "the caret lies inside the box after {keys}: {caret:?} in {bounds:?}"
            );
        }
    }

    // ------------------------------------------------------------ moving and selecting

    #[gpui::test]
    fn move_to_lands_on_a_character_boundary_and_inside_the_text(cx: &mut TestAppContext) {
        let source = "日本語 ok";
        let (view, cx) = open(source, cx);
        let log = events(&view, cx);

        // Inside a wide glyph it snaps back to the start of that glyph.
        view.update(cx, |view, cx| view.move_to(2, cx));
        assert_eq!(caret(&view, cx), 0);
        view.update(cx, |view, cx| view.move_to(3, cx));
        assert_eq!(caret(&view, cx), 3, "the next boundary is a whole glyph on");

        // Past the end it stays at the end, and it is scrolled into view there.
        view.update(cx, |view, cx| view.move_to(source.len() + 100, cx));
        assert_eq!(caret(&view, cx), source.len());
        paint(&view, cx);
        assert!(visible(&view, cx, source.len()));

        // A move drops the selection, and none of it is an edit.
        view.update(cx, |view, _| view.buffer.select_all());
        view.update(cx, |view, cx| view.move_to(4, cx));
        assert_eq!(selection(&view, cx), None);
        assert_eq!(caret(&view, cx), 3);
        assert!(log.borrow().is_empty(), "moving is not an edit: {:?}", log.borrow());
    }

    #[gpui::test]
    fn select_all_selects_the_whole_text_without_emitting_anything(cx: &mut TestAppContext) {
        let (view, cx) = open(THREE_LINES, cx);
        let log = events(&view, cx);

        view.update(cx, |view, cx| view.select_all(cx));
        assert_eq!(selection(&view, cx), Some(0..THREE_LINES.len()));
        assert_eq!(caret(&view, cx), THREE_LINES.len());
        assert!(log.borrow().is_empty(), "selecting is not an edit");

        paint(&view, cx);
        let rects = view.read_with(cx, |view, _| {
            view.layout.borrow().selection_rects(0..THREE_LINES.len(), point(px(0.0), px(0.0))).len()
        });
        assert!(rects >= 3, "every line is highlighted: {rects}");
    }

    // ---------------------------------------------------------------- the look

    /// A heading line and a body line.
    const HEADING_NOTE: &str = "# Title\ntext";

    /// The heights of the paragraphs of the drawn note, in order.
    fn paragraph_heights(view: &Entity<Editor>, cx: &mut TestAppContext) -> Vec<Pixels> {
        view.read_with(cx, |view, _| view.layout.borrow().paragraph_heights())
    }

    /// The text the layout drew for the paragraph at `index`.
    fn paragraph_text(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Option<String> {
        view.read_with(cx, |view, _| view.layout.borrow().paragraph_text(index).map(str::to_owned))
    }

    /// The x of the caret for `offset`, as the layout drew it.
    fn caret_x(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) -> Pixels {
        view.read_with(cx, |view, _| view.layout.borrow().caret(offset).x)
    }

    #[gpui::test]
    fn a_heading_line_is_taller_than_a_body_line(cx: &mut TestAppContext) {
        let (view, cx) = open(HEADING_NOTE, cx);
        let heights = paragraph_heights(&view, cx);
        let (heading, body) = match heights.as_slice() {
            [heading, body] => (*heading, *body),
            other => panic!("two paragraphs, not {other:?}"),
        };
        assert_eq!(body, px(24.0), "body text is 16 at 1.5");
        assert!(heading > body, "the heading is taller: {heading:?} against {body:?}");

        // The caret of the heading is a heading line high.
        let caret_height = view.read_with(cx, |view, _| view.layout.borrow().line_height_at(0));
        assert!(caret_height > px(24.0), "a heading caret is taller: {caret_height:?}");
    }

    #[gpui::test]
    fn a_click_on_the_body_line_under_a_heading_lands_in_it(cx: &mut TestAppContext) {
        let (view, cx) = open(HEADING_NOTE, cx);

        click(&view, cx, 9, Modifiers::none());
        assert_eq!(caret(&view, cx), 9, "the click landed in `text`");

        // A click left of the column is the start of the line it is on.
        let at = view.read_with(cx, |view, _| {
            let caret = view.layout.borrow().caret(9);
            point(px(2.0), view.column.get().top() + px(PADDING) - view.scroll.get() + caret.y + px(3.0))
        });
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(caret(&view, cx), 8, "the start of the body line");
    }

    #[gpui::test]
    fn up_and_down_cross_between_a_heading_and_the_body_line(cx: &mut TestAppContext) {
        let (view, cx) = open(HEADING_NOTE, cx);
        focus(&view, cx);
        move_caret(&view, cx, 0);

        press(&view, cx, "down");
        assert_eq!(caret(&view, cx), 8, "down from the heading reaches the body line");

        press(&view, cx, "up");
        assert_eq!(caret(&view, cx), 0, "up comes back to the heading");
    }

    #[gpui::test]
    fn a_one_line_field_is_one_line_of_the_surrounding_text(cx: &mut TestAppContext) {
        let (field, cx) = open_input("", "placeholder", cx);
        let size = field.read_with(cx, |field, _| field.layout.borrow().font_size());
        assert_eq!(height(&field, cx), size * 1.5, "one line of the parent's text size");
        // A field is no column: it fills the room it has.
        assert_eq!(field.read_with(cx, |field, _| field.column.get().size.width), px(WIDTH));
    }

    #[gpui::test]
    fn a_note_is_drawn_at_the_body_text_size(cx: &mut TestAppContext) {
        let (view, cx) = open("one line", cx);
        let size = view.read_with(cx, |view, _| view.layout.borrow().font_size());
        assert_eq!(size, FONT_TEXT);
        assert_eq!(line_height(&view, cx), px(24.0));

        // Centred, at most 700 wide, 32 free on both sides here.
        let (width, left) = view.read_with(cx, |view, _| (view.column.get().size.width, view.column.get().left()));
        assert_eq!(width, px(700.0));
        assert_eq!(left, px(50.0));
    }

    #[gpui::test]
    fn a_theme_change_reaches_the_next_frame(cx: &mut TestAppContext) {
        cx.update(|app| {
            olivin_ui::init(app);
            olivin_ui::set_theme_mode(olivin_ui::ThemeMode::Light, app);
        });
        let (view, cx) = open("# Title\ntext", cx);

        let (drawn, light) =
            view.read_with(cx, |view, cx| (view.layout.borrow().text_colour(), olivin_ui::theme(cx).text));
        assert_eq!(drawn, Some(light), "the light theme's text colour");

        // The theme can change while the editor is open: the next frame follows it.
        cx.update(|_, app| olivin_ui::set_theme_mode(olivin_ui::ThemeMode::Dark, app));
        paint(&view, cx);
        let (drawn, dark) =
            view.read_with(cx, |view, cx| (view.layout.borrow().text_colour(), olivin_ui::theme(cx).text));
        assert_eq!(drawn, Some(dark), "the dark theme's text colour");
        assert_ne!(dark, light, "the two themes differ");
    }

    /// The colours of the runs the first line was shaped with.
    fn run_colours(view: &Entity<Editor>, cx: &mut TestAppContext) -> Option<Vec<Hsla>> {
        view.read_with(cx, |view, _| view.layout.borrow().run_colours(0).map(<[Hsla]>::to_vec))
    }

    /// A theme change bakes new colours into the runs of a line, so every kept
    /// shape is taken again.
    #[gpui::test]
    fn a_theme_change_shapes_the_lines_again(cx: &mut TestAppContext) {
        cx.update(|app| {
            olivin_ui::init(app);
            olivin_ui::set_theme_mode(olivin_ui::ThemeMode::Light, app);
        });
        let (view, cx) = open("# Title\ntext", cx);
        let light = view.read_with(cx, |_, cx| olivin_ui::theme(cx).text);
        assert!(run_colours(&view, cx).is_some_and(|runs| runs.contains(&light)), "the light text colour");

        cx.update(|_, app| olivin_ui::set_theme_mode(olivin_ui::ThemeMode::Dark, app));
        paint(&view, cx);
        let dark = view.read_with(cx, |_, cx| olivin_ui::theme(cx).text);
        assert_ne!(dark, light, "the two themes differ");
        let runs = run_colours(&view, cx);
        assert!(
            runs.as_ref().is_some_and(|runs| runs.contains(&dark)),
            "the runs were taken again in the new theme: {runs:?}"
        );
        assert!(runs.is_some_and(|runs| !runs.contains(&light)), "no run keeps the old colour");
    }

    /// A shape belongs to the faces and the size it was taken with: a line drawn
    /// as code is shaped again, in the code face and at the code size.
    #[gpui::test]
    fn typing_a_fence_above_a_line_shapes_it_as_code(cx: &mut TestAppContext) {
        // The first line is empty, so filling it with a fence adds no paragraph and
        // the line below keeps its index: only its faces and its size change.
        let (view, cx) = open("\nplain", cx);
        focus(&view, cx);
        let body = view.read_with(cx, |view, _| view.layout.borrow().paragraph_font_size(1));
        assert!(body.is_some(), "the line below was laid out");
        assert!(!drawn_faces(&view, cx).iter().any(|face| face.mono), "body text, not code yet");

        cx.simulate_input("```");
        paint(&view, cx);
        let (size, shaped, mono) = view.read_with(cx, |view, _| {
            let layout = view.layout.borrow();
            (
                layout.paragraph_font_size(1),
                layout.shaped_font_size(1),
                layout.faces(1).iter().any(|(_, face)| face.mono),
            )
        });
        assert!(mono, "the line below is drawn in the code face");
        assert!(size.is_some() && size != body, "the line below is drawn at the code size");
        assert_eq!(shaped, size, "and it was shaped again at that size");
    }

    /// A shape is kept for the lines on screen and the one the caret is in only:
    /// scrolling a long note to its end leaves the lines above without one.
    #[gpui::test]
    fn only_the_lines_on_screen_keep_their_shape(cx: &mut TestAppContext) {
        let note: String = (0..500).map(|index| format!("line {index} of the note\n")).collect();
        let (view, cx) = open(&note, cx);
        let step = line_height(&view, cx) * 10.0;
        let mut scroll = px(0.);
        let mut frames = 0;
        while scroll < height(&view, cx) && frames < 200 {
            view.update(cx, |view, _| view.scroll.set(scroll));
            paint(&view, cx);
            scroll += step;
            frames += 1;
        }
        let shaped = view.read_with(cx, |view, _| view.layout.borrow().shaped_paragraphs());
        assert!(frames > 10, "the note took {frames} frames to scroll through");
        assert!(shaped < 100, "{shaped} paragraphs keep a shape after scrolling the whole note");
    }

    /// A keystroke shapes the line it was typed on and nothing else, though the
    /// lines off screen keep no shape to be found by their place.
    #[gpui::test]
    fn a_keystroke_shapes_only_the_line_it_is_typed_on(cx: &mut TestAppContext) {
        // Lines of one height: typing on one of them moves no other onto the screen.
        let note: String = (0..5000).map(|index| format!("line {index} of the note\n")).collect();
        let (view, cx) = open(&note, cx);
        focus(&view, cx);
        move_caret(&view, cx, note.len() / 2);
        // A keystroke scrolls the caret into view: the frame that follows shapes
        // the lines the scroll brought on screen, so type once and settle.
        press(&view, cx, "a");
        paint(&view, cx);
        paint(&view, cx);

        timing::take();
        cx.simulate_input("x");
        paint(&view, cx);
        assert_eq!(timing::count("shape"), 1, "only the line typed on was shaped");
    }

    // ------------------------------------------------- the places a block plugs in

    /// A note whose first line the test-only block owns: an HTML line, then a
    /// blank line, then plain body text from offset 8. The line holds a tag no
    /// block of HTML may be drawn without, so the test-only block keeps it.
    const PROBE_NOTE: &str = "<table>x\n\nbody";

    /// What the test-only block kept between frames.
    fn probe<T>(
        view: &Entity<Editor>,
        cx: &mut TestAppContext,
        read: impl FnOnce(&crate::blocks::probe::State) -> T,
    ) -> T {
        view.read_with(cx, |view, _| read(&view.state.borrow().probe))
    }

    /// Place 1: every block kind has a state of its own, the view owns it, and
    /// `set_text` starts it over.
    #[gpui::test]
    fn a_block_keeps_state_that_set_text_resets(cx: &mut TestAppContext) {
        let (view, cx) = open(PROBE_NOTE, cx);
        let painted = probe(&view, cx, |probe| probe.before);
        assert!(painted > 0, "the block was asked to paint its line");
        assert_eq!(probe(&view, cx, |probe| probe.after), painted, "once before the text and once after");

        // It keeps what it is given from one frame to the next.
        view.update(cx, |view, cx| {
            let mut state = view.state.borrow_mut();
            state.probe.menu = true;
            state.probe.below = true;
            drop(state);
            cx.notify();
        });
        paint(&view, cx);
        assert!(probe(&view, cx, |probe| probe.menu && probe.below), "the block kept its state across a frame");

        // New text starts every block over.
        set_text(&view, cx, PROBE_NOTE);
        assert!(!probe(&view, cx, |probe| probe.menu), "set_text resets every block's state");
        assert!(!probe(&view, cx, |probe| probe.below));
    }

    /// Place 2: an edit replaces a range, says where the caret goes afterwards, is
    /// one undo step, and only a change of text emits `Changed`.
    #[gpui::test]
    fn an_edit_places_the_caret_and_is_one_undo_step(cx: &mut TestAppContext) {
        let (view, cx) = open(THREE_LINES, cx);
        focus(&view, cx);
        let log = events(&view, cx);

        view.update(cx, |view, cx| {
            let edit = blocks::Edit::Replace { range: 4..7, text: "TWO".to_owned(), select: 0..0 };
            assert!(view.apply(edit));
            view.after_edit(true, cx);
        });
        assert_eq!(text(&view, cx), "one TWO three\nfour five six\nseven");
        assert_eq!(caret(&view, cx), 0, "the edit said where the caret goes");
        assert_eq!(log.borrow().len(), 1);

        // A move of the selection changes no text, so it says nothing.
        view.update(cx, |view, _| assert!(!view.apply(blocks::Edit::Select(4..7))));
        assert_eq!(selection(&view, cx), Some(4..7));
        assert_eq!(log.borrow().len(), 1, "no Changed without a change of text");

        // The whole replacement is one undo step.
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), THREE_LINES);
    }

    /// Place 3: the block answers every key that changes text, and typed text
    /// arrives as the text itself.
    #[gpui::test]
    fn a_block_answers_the_keys_that_change_its_text(cx: &mut TestAppContext) {
        let keys = [
            ("enter", "<enter>"),
            ("shift-enter", "<shift-enter>"),
            ("tab", "<tab>"),
            ("shift-tab", "<shift-tab>"),
            ("backspace", "<backspace>"),
            ("delete", "<delete>"),
        ];
        for (key, inserted) in keys {
            let (view, cx) = open(PROBE_NOTE, cx);
            focus(&view, cx);
            move_caret(&view, cx, 2);
            press(&view, cx, key);
            assert_eq!(text(&view, cx), format!("<t{inserted}able>x\n\nbody"), "for {key}");
            assert_eq!(caret(&view, cx), 2 + inserted.len(), "for {key}");
        }

        // Typed text is handed over as the text.
        let (view, cx) = open(PROBE_NOTE, cx);
        focus(&view, cx);
        move_caret(&view, cx, 2);
        cx.simulate_input("A");
        paint(&view, cx);
        assert_eq!(text(&view, cx), "<t<typed A>able>x\n\nbody");
    }

    #[gpui::test]
    fn unicode_input_in_a_probe_replaces_the_selection_in_one_undo_step(cx: &mut TestAppContext) {
        let (view, cx) = open(PROBE_NOTE, cx);
        focus(&view, cx);
        select(&view, cx, 1..6);
        paint(&view, cx);
        cx.simulate_input("🦦");
        paint(&view, cx);
        assert_eq!(text(&view, cx), "<<typed 🦦>>x\n\nbody");
        assert_eq!(caret(&view, cx), "<<typed 🦦>".len());
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), PROBE_NOTE);
        assert_eq!(selection(&view, cx), Some(1..6));
    }

    /// Place 4: the block answers where a caret move may land.
    #[gpui::test]
    fn a_block_answers_where_a_caret_move_may_land(cx: &mut TestAppContext) {
        let (view, cx) = open(PROBE_NOTE, cx);
        focus(&view, cx);
        move_caret(&view, cx, 0);

        // A move into the block's line is pulled back to the start of it.
        press(&view, cx, "right");
        assert_eq!(caret(&view, cx), 0, "the block pulled the caret back");
        press(&view, cx, "shift-right");
        assert_eq!(selection(&view, cx), None, "a move it refuses leaves no selection either");

        // A move out of the line is allowed.
        view.update(cx, |view, cx| view.move_to_end(cx));
        assert_eq!(caret(&view, cx), PROBE_NOTE.len(), "a move out of the line lands");
    }

    /// Place 5: the block shapes its own text from the space it is given, and a
    /// line drawn instead of its text takes the height of what it drew.
    #[gpui::test]
    fn a_block_shapes_its_own_text_and_sets_the_height_of_its_line(cx: &mut TestAppContext) {
        let (view, cx) = open(PROBE_NOTE, cx);
        let space = probe(&view, cx, |probe| probe.space).expect("the block was given the space of its line");
        assert_eq!(space.0, px(crate::layout::text_width(WIDTH)), "the width of the column");
        assert!(space.1 > px(0.) && space.2 > px(0.), "a font size and a line height: {space:?}");
        assert_eq!(probe(&view, cx, |probe| probe.shaped), 1, "shaped with the window's text system");
        assert_eq!(paragraph_heights(&view, cx).first().copied(), Some(px(48.)), "instead of its text");

        // Below the text, the text is drawn too and the line grows by the block.
        view.update(cx, |view, cx| {
            view.state.borrow_mut().probe.below = true;
            cx.notify();
        });
        paint(&view, cx);
        let heights = paragraph_heights(&view, cx);
        assert!(heights.first().copied().unwrap_or_default() > px(48.), "text plus the block: {heights:?}");
    }

    /// Place 6: the block is asked to paint twice per line, before and after its
    /// text, with the bounds of the line and of the space it asked for.
    #[gpui::test]
    fn a_block_paints_before_and_after_the_text_of_its_line(cx: &mut TestAppContext) {
        let (view, cx) = open(PROBE_NOTE, cx);
        let (before, after) = probe(&view, cx, |probe| (probe.before, probe.after));
        assert!(before > 0, "asked before the text of its line");
        assert_eq!(before, after, "and once after each time");

        let bounds = probe(&view, cx, |probe| probe.painted_bounds).expect("the bounds of its line");
        let own = probe(&view, cx, |probe| probe.painted_own).expect("the bounds of the space it asked for");
        assert_eq!(bounds.size.height, px(48.));
        assert_eq!(own.size.height, px(48.));
        assert_eq!(
            own.origin.y + own.size.height,
            bounds.origin.y + bounds.size.height,
            "the space sits at the bottom"
        );
    }

    /// Place 7: the block says where the caret is on the line it drew, which
    /// offset a point is, and what a selected range covers.
    #[gpui::test]
    fn a_block_answers_the_geometry_of_the_line_it_drew(cx: &mut TestAppContext) {
        let (view, cx) = open(PROBE_NOTE, cx);

        let caret = view.read_with(cx, |view, _| view.layout.borrow().caret(3));
        assert_eq!(caret, point(px(30.), px(4.)), "the block's answer for the caret, placed by the layout");

        let offset = view.read_with(cx, |view, _| view.layout.borrow().index_for_point(point(px(30.), px(5.))));
        assert_eq!(offset, 3, "the block's answer for a point");

        let rects = view.read_with(cx, |view, _| view.layout.borrow().selection_rects(0..2, point(px(0.), px(0.))));
        assert_eq!(rects, vec![Bounds::new(point(px(0.), px(0.)), size(px(20.), px(8.)))], "the block's rects");
    }

    /// Place 8: a click on the line goes to its block first — which may repaint,
    /// edit, speak, or leave the click to the editor — and a block may draw one
    /// element over the text.
    #[gpui::test]
    fn a_click_goes_to_the_block_of_the_line_and_its_element_draws(cx: &mut TestAppContext) {
        let (view, cx) = open(PROBE_NOTE, cx);
        let log = events(&view, cx);
        focus(&view, cx);
        assert!(cx.debug_bounds("probe-menu").is_none(), "no element yet");

        // A right click speaks instead of moving the caret. A listener may run
        // more than once for one simulated event, so every word it says is read.
        let at = point_at(&view, cx, 3);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        let said = log.borrow().clone();
        assert!(!said.is_empty(), "the block said nothing");
        assert!(said.iter().all(|event| *event == EditorEvent::OpenUrl("probe://click".to_owned())), "{said:?}");
        assert_eq!(text(&view, cx), PROBE_NOTE, "a click of its own changes no text");
        assert_eq!(caret(&view, cx), 0, "the editor did not handle the click");

        // A left click only repaints: the menu opens, the caret stays, nothing is said.
        log.borrow_mut().clear();
        click(&view, cx, 3, Modifiers::none());
        assert_eq!(caret(&view, cx), 0, "the editor did not handle the click");
        assert!(log.borrow().is_empty(), "a repaint says nothing: {:?}", log.borrow());
        paint(&view, cx);
        assert!(cx.debug_bounds("probe-menu").is_some(), "the block's element is drawn over the text");

        // A click the block leaves alone is the editor's, as before.
        let body = "<table>x\n\n".len();
        click(&view, cx, body, Modifiers::none());
        assert_eq!(caret(&view, cx), body, "the editor moved the caret");
        assert!(log.borrow().is_empty(), "and said nothing");

        // A shifted click on the line is passed back to the editor, which asks
        // where the caret may land: across the line, the block allows it.
        click(&view, cx, 3, Modifiers::shift());
        assert_eq!(caret(&view, cx), 3, "the editor handled the click it was given");
        assert_eq!(selection(&view, cx), Some(3..body), "a shifted click selects to it");

        // A secondary click asks for an edit, and says where the caret goes with it.
        click(&view, cx, 3, Modifiers::secondary_key());
        assert_eq!(text(&view, cx), "<click>\n\nbody");
        assert_eq!(caret(&view, cx), "<click>".len(), "the edit said where the caret goes");
        assert_eq!(log.borrow().last(), Some(&EditorEvent::Changed));
    }

    // ---------------------------------------------------------------- benchmarks

    /// The note the editor benchmark types into: 5000 lines, a style on most of them.
    pub(crate) fn bench_note() -> String {
        (0..5000)
            .map(|index| match index % 5 {
                0 => format!("# A heading of some considerable length, number {index}\n"),
                1 => format!("- a list item with **strong** text and a #tag numbered {index}\n"),
                2 => format!("> a quote with *emphasis* and ~~struck~~ text, number {index}\n"),
                3 => format!("A paragraph with `code` and a [[Link]] in it, number {index}\n"),
                _ => format!("Just some plain prose of the length that an ordinary note has, number {index}\n"),
            })
            .collect()
    }

    #[gpui::test]
    #[ignore = "a benchmark, not a test"]
    fn typing_one_character_in_a_big_note_is_fast(cx: &mut TestAppContext) {
        let note = bench_note();
        assert!(note.len() > 300_000, "the note is {} bytes", note.len());
        let (view, cx) = open(&note, cx);
        focus(&view, cx);
        move_caret(&view, cx, note.len() / 2);
        paint(&view, cx);

        // Warm up the frames that shape paragraphs for the first time.
        for _ in 0..3 {
            cx.simulate_input("x");
            paint(&view, cx);
        }
        let mut times: Vec<Duration> = (0..15)
            .map(|_| {
                let start = Instant::now();
                cx.simulate_input("x");
                paint(&view, cx);
                start.elapsed()
            })
            .collect();
        times.sort();
        let typed = times.get(times.len() / 2).copied().unwrap_or_default();
        println!("editor: one character typed into {} bytes took {typed:?} (median of {})", note.len(), times.len());
        assert!(typed < Duration::from_millis(3), "one character took {typed:?}");
    }

    /// One frame of a benchmark, and the part of it the syntax cache took.
    #[derive(Clone, Copy, Default)]
    struct FrameTime {
        frame: Duration,
        syntax: Duration,
    }

    impl FrameTime {
        /// The frame without reading the Markdown again: the work of this crate.
        fn effective(self) -> Duration {
            self.frame.saturating_sub(self.syntax)
        }
    }

    /// Runs one frame and times it, with the stages `timed!` measured in it.
    fn measure(frame: impl FnOnce()) -> (FrameTime, Vec<(&'static str, Duration)>) {
        timing::take();
        let start = Instant::now();
        frame();
        let frame = start.elapsed();
        let taken = timing::take();
        (FrameTime { frame, syntax: timing::of(&taken, "syntax") }, taken)
    }

    /// Times `count` frames and keeps the middle one.
    fn median_of(count: usize, mut frame: impl FnMut()) -> FrameTime {
        let mut times: Vec<FrameTime> = (0..count).map(|_| measure(&mut frame).0).collect();
        times.sort_by_key(|time| time.effective());
        times.get(times.len() / 2).copied().unwrap_or_default()
    }

    /// A note of plain prose of at least `bytes` bytes: lines of words, no Markdown.
    fn prose_note(bytes: usize) -> String {
        const WORDS: [&str; 8] = ["the", "quick", "brown", "fox", "jumps", "over", "a", "lazy"];
        let mut note = String::with_capacity(bytes + 64);
        let mut column = 0;
        let mut index = 0;
        while note.len() < bytes {
            let word = WORDS.get(index % WORDS.len()).copied().unwrap_or("word");
            if column > 0 && column + 1 + word.len() > 60 {
                note.push('\n');
                column = 0;
            }
            if column > 0 {
                note.push(' ');
                column += 1;
            }
            note.push_str(word);
            column += word.len();
            index += 1;
        }
        note
    }

    /// The four frames of one note: the first, one that changes nothing, one
    /// character typed, and the caret one place right.
    struct Frames {
        first: Duration,
        unchanged: FrameTime,
        typed: FrameTime,
        caret: FrameTime,
    }

    impl Frames {
        fn print(&self, label: &str, bytes: usize) {
            println!(
                "editor: {label} ({bytes} bytes): first {:?}, unchanged {:?} ({:?} without the syntax), \
                 typed {:?} ({:?}), caret right {:?} ({:?})",
                self.first,
                self.unchanged.frame,
                self.unchanged.effective(),
                self.typed.frame,
                self.typed.effective(),
                self.caret.frame,
                self.caret.effective(),
            );
        }
    }

    /// Times the four frames of `note`; `split` prints the stages of one frame
    /// of each kind, through the counters `timed!` keeps in `timing`.
    fn frames_of(note: &str, cx: &mut TestAppContext, split: bool) -> Frames {
        timing::take();
        let start = Instant::now();
        let (view, cx) = open(note, cx);
        let first = start.elapsed();
        if split {
            timing::report(&format!("the first frame of a {} byte line", note.len()), &timing::take());
        }
        focus(&view, cx);

        let unchanged = median_of(5, || paint(&view, cx));
        if split {
            let (_, taken) = measure(|| paint(&view, cx));
            timing::report("a frame with nothing changed", &taken);
        }

        let mut typed: Vec<FrameTime> = Vec::new();
        for index in 0..5 {
            let (time, taken) = measure(|| {
                cx.simulate_input("x");
                paint(&view, cx);
            });
            if split && index == 0 {
                timing::report("a character typed and a frame", &taken);
            }
            typed.push(time);
        }
        typed.sort_by_key(|time| time.effective());
        let typed = typed.get(typed.len() / 2).copied().unwrap_or_default();

        let mut carets: Vec<FrameTime> = Vec::new();
        for _ in 0..5 {
            let offset = caret(&view, cx) + 1;
            let (time, _) = measure(|| {
                move_caret(&view, cx, offset);
                paint(&view, cx);
            });
            carets.push(time);
        }
        carets.sort_by_key(|time| time.effective());
        let caret = carets.get(carets.len() / 2).copied().unwrap_or_default();

        Frames { first, unchanged, typed, caret }
    }

    /// A frame paints the patches of the rows on screen only: those rects must
    /// be the ones every row of the wrapped line gave before.
    #[gpui::test]
    fn the_patches_of_a_wrapped_paragraph_are_where_they_were(cx: &mut TestAppContext) {
        // One paragraph of many rows, each with a code span, a tag and a
        // highlight, so a patch is cut into one rect per row it covers.
        let note = "`code` #tag ==highlight== and a few more words ".repeat(20);
        let (view, cx) = open(&note, cx);
        let line_height = line_height(&view, cx);
        let rows = height(&view, cx) / line_height;
        assert!(rows >= 3., "the paragraph wraps into {rows} rows");

        let compare = |cx: &mut TestAppContext| {
            let (on_screen, every_row) = view.read_with(cx, |view, _| {
                let layout = view.layout.borrow();
                let origin = point(px(0.0), px(0.0));
                (layout.patch_rects(origin, px(HEIGHT)), layout.patch_rects_reference(origin, px(HEIGHT)))
            });
            assert!(on_screen.len() > 3, "the patches of the rows on screen: {}", on_screen.len());
            assert_eq!(on_screen, every_row, "the patches are where every row of the line put them");
        };
        compare(cx);

        // Scrolled past the first rows, the patches on screen are still the
        // ones those rows alone got.
        view.update(cx, |view, _| view.scroll.set(line_height * 3.0));
        paint(&view, cx);
        compare(cx);
    }

    #[gpui::test]
    #[ignore = "a benchmark, not a test"]
    fn a_frame_costs_what_the_text_on_screen_costs(cx: &mut TestAppContext) {
        // One line of 300 000 bytes with an element every few words, the same
        // line cut short, and a note of plain prose.
        let a = format!("Text {}", bench_note().replace('\n', " "));
        let b = a.get(..20_000).unwrap_or_default().to_owned();
        let c = prose_note(304_000);
        println!(
            "editor: A is one line of {} bytes, B its first {} bytes, C {} bytes of plain prose",
            a.len(),
            b.len(),
            c.len()
        );

        let frames_a = frames_of(&a, cx, true);
        frames_a.print("A", a.len());
        let frames_b = frames_of(&b, cx, false);
        frames_b.print("B", b.len());
        let frames_c = frames_of(&c, cx, false);
        frames_c.print("C", c.len());

        // A is 15 times as many bytes as B: a frame that costs much more than 15
        // times as much is not linear in the length of the line.
        let ratio = |long: Duration, short: Duration| long.as_secs_f64() / short.as_secs_f64().max(1e-9);
        let unchanged = ratio(frames_a.unchanged.effective(), frames_b.unchanged.effective());
        let caret = ratio(frames_a.caret.effective(), frames_b.caret.effective());
        let bytes = a.len() as f64 / b.len().max(1) as f64;
        println!(
            "editor: A is {bytes:.1} times as long as B and its frames cost {unchanged:.1} times \
             as much (unchanged) and {caret:.1} times as much (caret right)"
        );
        assert!(unchanged < 40., "a frame that changes nothing costs {unchanged:.1} times what B costs");
        assert!(caret < 40., "a frame after moving the caret costs {caret:.1} times what B costs");
    }

    /// The top left corner of the text column, where the first glyph starts.
    fn point_at_origin() -> Point<Pixels> {
        point(px(50.0 + 2.0), px(PADDING + 3.0))
    }

    fn clipboard(cx: &mut TestAppContext) -> String {
        cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
    }
}
