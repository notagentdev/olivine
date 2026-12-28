//! The whiteboard view: an infinite canvas showing a [`CanvasDoc`].
//!
//! Everything is drawn by hand into a gpui `canvas`: the cards, their text,
//! the edges and the selection. The view only redraws when something changed,
//! never every frame.

mod arrange;
mod board_api;
mod card_paint;
mod cards;
mod controls;
mod drawing;
#[cfg(test)]
mod drawing_tests;
mod edge;
mod help;
mod interact;
mod links;
mod mind;
#[cfg(test)]
mod mind_tests;
mod readers;
#[cfg(test)]
mod readers_tests;
mod select;
mod shapes;
#[cfg(test)]
mod shapes_tests;
mod snap;
mod tools;

pub use arrange::Arrange;
pub use board_api::ai::CanvasContext;
pub use cards::{CardInfo, pdf_page};
pub use controls::{MenuTarget, PickKind};
pub use help::{SHORTCUT_KEYS, SHORTCUT_MOUSE};
pub use links::LinkDirection;
pub use readers::{READABLE_ZOOM, is_picture_url};
pub use tools::Tool;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, BorderStyle, Bounds, ContentMask, Context, CursorStyle, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, Hsla, KeyBinding, KeyDownEvent, KeyUpEvent, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Path, PathBuilder, Pixels, Point, RenderImage, Rgba, ScrollWheelEvent, SharedString,
    Subscription, TextAlign, TextRun, Window, WrappedLine, actions, canvas, div, point, prelude::*, px, quad, rgb,
    size, transparent_black,
};
use olivin_canvas::{CanvasDoc, Dash, End, History, Node, NodeType, Shape, Side, Stroke, Way};
use olivin_core::{Camera, Rect, Vec2};
use olivin_editor::{Editor, EditorEvent};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, RADIUS_M, RADIUS_S, Theme, theme, to_point, to_vec2};

use interact::Preview;

actions!(
    whiteboard,
    [
        Undo,
        Redo,
        DeleteSelection,
        EndEdit,
        FitBoard,
        FitSelection,
        SelectAll,
        Child,
        Sibling,
        GoUp,
        GoDown,
        GoLeft,
        GoRight
    ]
);

/// The key context the bindings of this view listen in.
const CONTEXT: &str = "Whiteboard";
/// Where the board's own keys are bound: not while the editor over a card has
/// them, where `shift-1` types `!` and `secondary-a` selects its text.
const KEYS: &str = "Whiteboard && !Editor";

/// Space between a card's border and its text, in world units.
const CARD_PADDING: f32 = 8.0;
/// Text size at zoom 1, in view pixels.
const FONT_SIZE: f32 = 14.0;
/// Edge label size at zoom 1, in view pixels.
const LABEL_SIZE: f32 = 11.0;
/// Text is not drawn smaller than this, however far out the camera is.
const MIN_FONT_SIZE: f32 = 6.0;
/// Line height as a multiple of the font size.
const LINE_HEIGHT: f32 = 1.35;
/// Card border width, in view pixels.
const CARD_BORDER: f32 = 2.0;
/// Edge line width, in view pixels.
const EDGE_WIDTH: f32 = 2.0;
/// Arrowhead length, in view pixels.
const ARROW_SIZE: f32 = 11.0;
/// Free space left around the board when it is fitted into a new viewport.
const FIT_PADDING: f32 = 40.0;
/// How strongly a scroll wheel zooms, per pixel.
const ZOOM_PER_PIXEL: f32 = 0.0025;
/// Scroll deltas in lines are converted with this line height.
const SCROLL_LINE_HEIGHT: f32 = 20.0;
/// How much of a card colour its border shows.
const BORDER_ALPHA: f32 = 0.7;
/// How much of a card colour its fill shows, over the background.
const FILL_ALPHA: f32 = 0.07;
/// How much of its colour the fill of the root of a mind map shows, of `text_muted` without one.
const ROOT_ALPHA: f32 = 0.2;
/// Space between a card's top edge and the label written above it, in board
/// units.
const ABOVE_GAP: f32 = 4.0;
/// Padding around the text of an edge label's patch, in view pixels.
const LABEL_PATCH: f32 = 3.0;
/// Distance between grid dots at zoom 1, in board units.
const DOT_SPACING: f32 = 20.0;
/// Diameter of a grid dot, in view pixels.
const DOT_SIZE: f32 = 1.5;
/// Dots are never closer together than this on screen, in view pixels.
const DOT_GAP: f32 = 24.0;
/// Most dots drawn in one frame.
const MAX_DOTS: f32 = 8000.0;
/// What one press on a zoom button multiplies the zoom by.
const ZOOM_STEP: f32 = 1.25;
/// Card colour left visible around the editor, in view pixels.
const EDIT_FRAME: f32 = 4.0;
/// Shaped texts kept for reuse; a small board fits many times over.
const MAX_SHAPES: usize = 512;
/// The width of the narrowest letters, in parts of the font size.
const NARROW: f32 = 0.2;
/// A card stays the hovered one this far around it, in view pixels: its ports and marks stand outside of it.
const HOVER_REACH: f32 = 56.0;
/// The outline of the card a link would end at stands this far outside it, in view pixels.
const AIM_GAP: f32 = 3.0;
/// The width of that outline, in view pixels.
const AIM_WIDTH: f32 = 2.0;
/// How much of the accent colour a selection box shows.
const BOX_ALPHA: f32 = 0.1;

/// What the board allows, beside the document itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardSettings {
    /// Moved and sized cards land on multiples of [`snap::GRID`].
    pub snap_to_grid: bool,
    /// Cards snap to the edges and middles of the cards that do not move.
    pub snap_to_objects: bool,
    /// Nothing changes the document; the board can still be looked at.
    pub read_only: bool,
}

impl Default for BoardSettings {
    fn default() -> Self {
        Self { snap_to_grid: true, snap_to_objects: true, read_only: false }
    }
}

pub enum WhiteboardEvent {
    /// The document was edited and should be saved.
    Changed,
    /// The user types in a card or a label: [`WhiteboardView::written`] differs from what was saved, but no step of
    /// undo is made yet.
    Typing,
    /// The user opened a file card; carries the vault path as written in the
    /// document.
    OpenFile(String),
    /// A PDF card opens at its one-based page, including page one without a subpath.
    OpenPdf { file: String, page: usize },

    /// The user asked for this address in the browser of the system.
    OpenUrl(String),
    /// The user pressed the right button: the host shows the menu of what was
    /// pressed, at `position` in the view.
    Menu { target: MenuTarget, position: Point<Pixels> },
    /// The user asked for a file of the vault; a card of it goes with its
    /// middle at `at`, in board units.
    PickFile { kind: PickKind, at: Vec2 },
    /// A click on a link in the Markdown of the card `card`: the host resolves it from the board.
    OpenLink { card: String, link: olivin_core::Link },
    /// The text of a note card was written in place, or a task box in it was set: the host saves the note. With a
    /// subpath the text is that part of the note. `before` is the text the card showed when this change began.
    NoteEdited { file: String, subpath: Option<String>, before: String, text: String },
    /// The cards in view changed, or the embeds of one: the host resolves the embeds of [`WhiteboardView::card_editors`]
    /// and gives the views of [`WhiteboardView::shown_cards`].
    CardsShown,
    /// "Show this page" on a web card; with `always` the page is shown at once from now on.
    ShowPage { id: String, url: String, always: bool },
    /// "Load this picture", or with `always` "Always from <host>", on a web picture.
    LoadWebPicture { address: String, always: bool },
}

/// The editable state carried between views of the same board. Each keeps its own camera and focus.
pub struct BoardRevision {
    doc: CanvasDoc,
    history: History,
    drawing_folder: Option<String>,
}

pub struct WhiteboardView {
    doc: CanvasDoc,
    /// `None` until the first paint of a board that has something to show,
    /// which is when the board is fitted into the viewport.
    camera: Rc<Cell<Option<Camera>>>,
    /// The area of the canvas, known only while painting.
    bounds: Rc<RefCell<Bounds<Pixels>>>,
    /// Shaped text, by text: shaping is the expensive part of a frame.
    text: Rc<RefCell<HashMap<String, Shaped>>>,
    /// The opening text of file cards, by the path written in the document.
    file_texts: Rc<RefCell<HashMap<String, String>>>,
    file_images: Rc<HashMap<String, Arc<RenderImage>>>,
    image_messages: Rc<HashMap<String, String>>,
    pdf_pages: HashMap<String, usize>,
    hovered_pdf: Option<String>,
    selected: Vec<String>,
    drag: Option<interact::Drag>,
    tool: Tool,
    drawing_folder: Option<String>,
    drawing_target: Option<String>,
    ink: drawing::Session,
    mind: mind::State,
    history: History,
    focus_handle: FocusHandle,
    /// The card whose text is being written, if any.
    edit: Option<Editing>,
    /// The link whose label is being written, if any.
    label_edit: Option<LabelEdit>,
    /// The selected links, by id.
    links: Vec<String>,
    /// The link under the pointer, which shows its handles.
    hover: Option<String>,
    /// The card under the pointer or beside it, which shows its ports and marks.
    hover_card: Option<String>,
    /// The port under the pointer, which is drawn larger.
    hot_port: Option<(String, Side)>,
    settings: BoardSettings,
    /// The panel of a control that stands open, if any.
    panel: Option<controls::Panel>,
    /// Space held: a drag of the board moves the camera, and nothing snaps.
    space: bool,
    /// The cursor the pointer asks for, by what it is over.
    cursor: CursorStyle,
    /// The editors that draw the Markdown of the cards in view, by card.
    readers: HashMap<String, readers::Reader>,
    /// What the host gives for the cards: views, web pictures, titles.
    hosted: readers::Hosted,
    /// The file and web cards in view at a readable zoom, in the last frame.
    shown: Vec<String>,
}

/// An open edit: which text is being written where.
struct Editing {
    edit: interact::Edit,
    /// A note card: its file and the part of it the card shows. Its text goes to the note, not to the board.
    note: Option<(String, Option<String>)>,
    editor: Entity<Editor>,
    _changed: Subscription,
}

/// A label being written: which link or group, and the field over it.
struct LabelEdit {
    edge: String,
    editor: Entity<Editor>,
    _changed: Subscription,
}

/// Writes the label of the link or the group `id`. False when nothing changed.
fn write_label(doc: &mut CanvasDoc, history: &mut History, id: &str, text: &str) -> bool {
    if doc.edges.iter().any(|link| link.id == id) {
        links::set_label(doc, history, id, text)
    } else {
        cards::set_label(doc, history, id, text)
    }
}

/// Text that has been shaped, and what it was shaped for.
struct Shaped {
    font_size: Pixels,
    wrap: Option<Pixels>,
    color: Rgba,
    bold: bool,
    /// How many times this text was shaped, so a test can tell a repaint from
    /// a reshape.
    shapes: usize,
    lines: Vec<WrappedLine>,
}

impl Shaped {
    fn new(
        body: &str,
        font_size: Pixels,
        wrap: Option<Pixels>,
        color: Hsla,
        bold: bool,
        shapes: usize,
        window: &mut Window,
    ) -> Self {
        let mut run = TextRun { color, ..window.text_style().to_run(body.len()) };
        if bold {
            run.font.weight = FontWeight::BOLD;
        }
        let lines = window
            .text_system()
            .shape_text(SharedString::from(body.to_owned()), font_size, &[run], wrap, None)
            .map(|lines| lines.to_vec())
            .unwrap_or_default();
        Self { font_size, wrap, color: Rgba::from(color), bold, shapes, lines }
    }

    /// The same text shaped for another look, still counting the shapes.
    fn reshaped(
        &mut self,
        body: &str,
        font_size: Pixels,
        wrap: Option<Pixels>,
        color: Hsla,
        bold: bool,
        window: &mut Window,
    ) {
        let shapes = self.shapes + 1;
        *self = Self::new(body, font_size, wrap, color, bold, shapes, window);
    }
}

impl EventEmitter<WhiteboardEvent> for WhiteboardView {}

impl Focusable for WhiteboardView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Binds the keys the board answers to. Called once by the app.
pub fn init(cx: &mut App) {
    cx.bind_keys(bindings());
}

/// The keys of the board. The help panel lists each of them (`help::SHORTCUTS`); a test holds the two together.
pub(crate) fn bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("secondary-z", Undo, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-z", Redo, Some(CONTEXT)),
        KeyBinding::new("delete", DeleteSelection, Some(CONTEXT)),
        KeyBinding::new("backspace", DeleteSelection, Some(CONTEXT)),
        KeyBinding::new("escape", EndEdit, Some(CONTEXT)),
        // A label is one line, so `enter` ends it; the editor over a card holds
        // `enter` itself, in a deeper context.
        KeyBinding::new("enter", EndEdit, Some(CONTEXT)),
        KeyBinding::new("shift-1", FitBoard, Some(KEYS)),
        KeyBinding::new("shift-2", FitSelection, Some(KEYS)),
        KeyBinding::new("secondary-a", SelectAll, Some(KEYS)),
        KeyBinding::new("tab", Child, Some(KEYS)),
        KeyBinding::new("enter", Sibling, Some(KEYS)),
        KeyBinding::new("up", GoUp, Some(KEYS)),
        KeyBinding::new("down", GoDown, Some(KEYS)),
        KeyBinding::new("left", GoLeft, Some(KEYS)),
        KeyBinding::new("right", GoRight, Some(KEYS)),
    ]
}

impl WhiteboardView {
    pub fn new(doc: CanvasDoc, cx: &mut Context<Self>) -> Self {
        cx.on_release(|view, cx| {
            for image in view.file_images.values() {
                cx.drop_image(image.clone(), None);
            }
        })
        .detach();
        Self {
            doc,
            camera: Rc::new(Cell::new(None)),
            bounds: Rc::new(RefCell::new(Bounds::default())),
            text: Rc::new(RefCell::new(HashMap::new())),
            file_texts: Rc::new(RefCell::new(HashMap::new())),
            file_images: Rc::default(),
            image_messages: Rc::default(),
            pdf_pages: HashMap::new(),
            hovered_pdf: None,
            selected: Vec::new(),
            drag: None,
            tool: Tool::Select,
            ink: Default::default(),
            mind: Default::default(),
            hover_card: None,
            hot_port: None,
            drawing_folder: None,
            drawing_target: None,
            history: History::new(),
            focus_handle: cx.focus_handle(),
            edit: None,
            label_edit: None,
            links: Vec::new(),
            hover: None,
            settings: BoardSettings::default(),
            panel: None,
            space: false,
            cursor: CursorStyle::Arrow,
            readers: HashMap::new(),
            hosted: readers::Hosted::default(),
            shown: Vec::new(),
        }
    }

    /// The document as it is now, including edits.
    pub fn doc(&self) -> &CanvasDoc {
        &self.doc
    }

    pub fn revision(&self, cx: &App) -> BoardRevision {
        let doc = self.written(cx);
        let mut history = self.history.clone();
        if matches!(doc, Cow::Owned(_)) && *doc != self.doc {
            history.record(&self.doc);
        }
        BoardRevision { doc: doc.into_owned(), history, drawing_folder: self.drawing_folder.clone() }
    }

    pub fn apply_revision(&mut self, revision: BoardRevision, cx: &mut Context<Self>) {
        self.set_doc(revision.doc, cx);
        self.history = revision.history;
        self.drawing_folder = revision.drawing_folder;
    }

    /// The document as it is to be saved: with the text of a card or a label that is still being typed.
    pub fn written(&self, cx: &App) -> Cow<'_, CanvasDoc> {
        let mut doc = Cow::Borrowed(&self.doc);
        if let Some(label) = &self.label_edit {
            write_label(doc.to_mut(), &mut History::new(), &label.edge, label.editor.read(cx).text());
        }
        if let Some(editing) = &self.edit {
            interact::end_edit(doc.to_mut(), &mut History::new(), &editing.edit, editing.editor.read(cx).text());
        }
        doc
    }

    /// Tells the host about every change of the text in `editor`.
    fn typing(editor: &Entity<Editor>, cx: &mut Context<Self>) -> Subscription {
        cx.subscribe(editor, |_, _, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::Changed) {
                cx.emit(WhiteboardEvent::Typing);
            }
        })
    }

    /// What the board allows right now.
    pub fn settings(&self) -> BoardSettings {
        self.settings
    }

    /// Sets what the board allows. Asks for a new frame only when something
    /// changed.
    pub fn set_settings(&mut self, settings: BoardSettings, cx: &mut Context<Self>) {
        if self.settings == settings {
            return;
        }
        let read_only = settings.read_only && !self.settings.read_only;
        self.settings = settings;
        if read_only && self.tool != Tool::Select {
            self.set_tool(Tool::Select, cx);
        }
        if read_only && (self.edit.is_some() || self.label_edit.is_some()) {
            self.drop_edit(cx);
        }
        cx.notify();
    }

    /// Lines the selected cards up, as one undo step. Needs two cards, and
    /// three to distribute them.
    pub fn arrange(&mut self, how: Arrange, cx: &mut Context<Self>) {
        if self.locked() || self.drag.is_some() {
            return;
        }
        let before = self.doc.clone();
        if !arrange::apply(&mut self.doc, &self.selected, how) {
            return;
        }
        self.history.record(&before);
        cx.emit(WhiteboardEvent::Changed);
        cx.notify();
    }

    /// Whether the document may change at all.
    fn locked(&self) -> bool {
        self.settings.read_only
    }

    /// What a drag does, from the settings and the keyboard.
    fn options(&self, modifiers: Modifiers) -> interact::Options {
        interact::Options {
            shift: modifiers.shift,
            space: self.space,
            snap_to_grid: self.settings.snap_to_grid,
            snap_to_objects: self.settings.snap_to_objects,
        }
    }

    /// Shows another document, as one opened from disk. The camera and the
    /// edits history belong to the other document and are dropped; nothing is
    /// reported as changed.
    pub fn set_doc(&mut self, doc: CanvasDoc, cx: &mut Context<Self>) {
        // A note written over a card belongs to the note file, not to the board: it goes to the host before the
        // document does, so that a board reloaded from disk keeps what was typed. The text of a card goes with the
        // document it belongs to.
        if let Some(editing) = self.edit.take()
            && editing.note.is_some()
        {
            let text = editing.editor.read(cx).text().to_owned();
            self.end_note_edit(editing, text, cx);
        }
        self.doc = doc;
        self.drawing_target = None;
        self.selected.clear();
        self.drag = None;
        self.edit = None;
        self.label_edit = None;
        self.links.clear();
        self.hover = None;
        self.hovered_pdf = None;
        self.panel = None;
        self.readers.clear();
        self.history = History::new();
        cx.notify();
    }

    /// Gives the file cards their text, by the path written in the document.
    /// A card whose path is not in `texts` shows its name alone.
    pub fn set_file_texts(&mut self, texts: HashMap<String, String>, cx: &mut Context<Self>) {
        *self.file_texts.borrow_mut() = texts;
        cx.notify();
    }

    /// Pictures keyed by file and optional subpath, like the texts of note cards.
    pub fn set_file_images(&mut self, images: HashMap<String, Arc<RenderImage>>, cx: &mut Context<Self>) {
        for (key, old) in self.file_images.iter() {
            if !images.get(key).is_some_and(|new| Arc::ptr_eq(old, new)) {
                cx.drop_image(old.clone(), None);
            }
        }
        self.file_images = Rc::new(images);
        cx.notify();
    }

    /// Loading and error messages, and the page counts of rendered PDFs.
    pub fn set_file_image_status(
        &mut self,
        messages: HashMap<String, String>,
        pdf_pages: HashMap<String, usize>,
        cx: &mut Context<Self>,
    ) {
        self.pdf_pages = pdf_pages;
        self.image_messages = Rc::new(messages);
        cx.notify();
    }

    /// Adds a file card in the middle of what the view shows, on top and
    /// selected, as one undo step.
    pub fn add_file_card(&mut self, file: String, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let camera = self.camera();
        let viewport = self.viewport();
        interact::add_file_card(&mut self.doc, &mut self.selected, &mut self.history, camera, viewport, &file);
        cx.emit(WhiteboardEvent::Changed);
        cx.notify();
    }

    /// The selected cards, in the order of the document.
    pub fn selected_cards(&self) -> Vec<CardInfo> {
        self.doc.nodes.iter().filter(|node| self.selected.contains(&node.id)).map(CardInfo::of).collect()
    }

    /// Every group: its id and its label, in the order of the document.
    pub fn groups(&self) -> Vec<(String, String)> {
        self.doc
            .nodes
            .iter()
            .filter(|node| node.kind == NodeType::Group)
            .map(|node| (node.id.clone(), node.label.clone().unwrap_or_default()))
            .collect()
    }

    /// Selects this card alone and shows it in the whole view. An id that no
    /// card has changes nothing.
    pub fn jump_to(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(node) = self.doc.node(id) else {
            return;
        };
        let world = node.rect();
        self.selected = vec![node.id.clone()];
        self.links.clear();
        let mut camera = self.camera();
        camera.fit(world, self.viewport(), FIT_PADDING);
        self.camera.set(Some(camera));
        cx.notify();
    }

    /// A group around the selected cards, or an empty one with its middle at
    /// `at`; the group is the selection and its label is in edit, as one undo
    /// step.
    pub fn create_group(&mut self, at: Vec2, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let id = cards::create_group(&mut self.doc, &mut self.history, &mut self.selected, at);
        self.links.clear();
        cx.emit(WhiteboardEvent::Changed);
        self.begin_label_edit(id, window, cx);
    }

    /// Starts the edit of the label of the one selected group.
    pub fn rename_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let [id] = self.selected.as_slice() else {
            return;
        };
        let id = id.clone();
        if self.doc.node(&id).is_none_or(|node| node.kind != NodeType::Group) {
            return;
        }
        self.begin_label_edit(id, window, cx);
    }

    /// Place the card at a window position using the current pan and zoom.
    pub fn drop_file(&mut self, file: String, position: Point<Pixels>, cx: &mut Context<Self>) {
        let world = self.camera().view_to_world(self.view_at(position), self.viewport());
        self.add_file_card_at(file, world, cx);
    }

    /// A file card for `file` with its middle at `at`, selected, as one undo
    /// step.
    pub fn add_file_card_at(&mut self, file: String, at: Vec2, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        cards::add_file_card(&mut self.doc, &mut self.history, &mut self.selected, &file, at);
        self.links.clear();
        cx.emit(WhiteboardEvent::Changed);
        cx.notify();
    }

    /// A web card for `url` with its middle at `at`, selected, as one undo step.
    /// An address of nothing but white space makes no card.
    pub fn add_web_card(&mut self, url: &str, at: Vec2, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let added = cards::add_web_card(&mut self.doc, &mut self.history, &mut self.selected, url, at);
        if added.is_none() {
            return;
        }
        self.links.clear();
        cx.emit(WhiteboardEvent::Changed);
        cx.notify();
    }

    /// Makes the card `id` a file card of `file`: a file card gets another file
    /// and loses its subpath, a text card becomes a file card and loses its
    /// text. A group, a web card and an id no card has change nothing.
    pub fn set_card_file(&mut self, id: &str, file: String, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if cards::set_file(&mut self.doc, &mut self.history, id, &file) {
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// Narrows the file card `id` to a heading or a block; `None` shows the
    /// whole file. A card of another kind and an id no card has change nothing.
    pub fn set_card_subpath(&mut self, id: &str, subpath: Option<String>, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if cards::set_subpath(&mut self.doc, &mut self.history, id, subpath.as_deref()) {
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// Gives the web card `id` another address, by the rules of `add_web_card`.
    pub fn set_card_url(&mut self, id: &str, url: &str, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if cards::set_url(&mut self.doc, &mut self.history, id, url) {
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// Copies the selected cards and the links between two of them, 20 to the
    /// right and 20 down; the copies are the selection. One undo step.
    pub fn duplicate_selection(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if cards::duplicate(&mut self.doc, &mut self.history, &mut self.selected) {
            self.links.clear();
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// The selected links, by id.
    pub fn selected_links(&self) -> Vec<String> {
        self.links.clone()
    }

    /// The direction all selected links have; `None` when they differ or when
    /// no link is selected.
    pub fn link_direction(&self) -> Option<LinkDirection> {
        links::direction(&self.doc, &self.links)
    }

    /// Gives every selected link `direction`, as one undo step.
    pub fn set_link_direction(&mut self, direction: LinkDirection, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if links::set_direction(&mut self.doc, &mut self.history, &self.links, direction) {
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// Gives every selected link the stroke `dash`, as one undo step.
    pub fn set_link_dash(&mut self, dash: Dash, cx: &mut Context<Self>) {
        self.restyle_links(|link| link.set_dash(dash), cx);
    }

    /// Sends every selected link the way `way`, as one undo step.
    pub fn set_link_way(&mut self, way: Way, cx: &mut Context<Self>) {
        self.restyle_links(|link| link.set_way(way), cx);
    }

    fn restyle_links(&mut self, change: impl Fn(&mut olivin_canvas::Edge) -> bool, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if links::restyle(&mut self.doc, &mut self.history, &self.links, change) {
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// Links each selected card with the next one, in the order they were
    /// selected, as one undo step.
    pub fn connect_selection(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if links::connect_all(&mut self.doc, &mut self.history, &self.selected) {
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// The card whose ports show because the pointer is over it: only for the
    /// tool "Select" on a board that may change.
    fn port_card(&self) -> Option<String> {
        self.hover_card.clone().filter(|_| !self.locked() && self.tool == Tool::Select)
    }

    /// Gives every selected card and link `color`: `None` takes the colour
    /// away, `"1"` to `"6"` is a preset of the theme, `"#rrggbb"` a colour of
    /// its own, and any other text changes nothing.
    pub fn set_color(&mut self, color: Option<String>, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let changed = links::set_color(&mut self.doc, &mut self.history, &self.selected, &self.links, color);
        if changed {
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// Starts the edit of the label of the one selected link.
    pub fn edit_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let [id] = self.links.as_slice() else {
            return;
        };
        let id = id.clone();
        self.begin_label_edit(id, window, cx);
    }

    /// Takes the label off every selected link, as one undo step.
    pub fn remove_label(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if links::remove_labels(&mut self.doc, &mut self.history, &self.links) {
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// Moves the camera to the card at the end of the one selected link that is
    /// further from the middle of the view. The zoom stays, and nothing is
    /// changed in the document.
    pub fn follow_link(&mut self, cx: &mut Context<Self>) {
        let [id] = self.links.as_slice() else {
            return;
        };
        let viewport = self.viewport();
        let mut camera = self.camera();
        let center = camera.view_to_world(viewport / 2.0, viewport);
        let Some(far) = links::far_end(&self.doc, id, center) else {
            return;
        };
        camera.center = far;
        self.camera.set(Some(camera));
        cx.notify();
    }

    fn camera(&self) -> Camera {
        self.camera.get().unwrap_or_default()
    }

    fn viewport(&self) -> Vec2 {
        let bounds = self.bounds.borrow();
        Vec2::new(bounds.size.width.into(), bounds.size.height.into())
    }

    /// A window position relative to the canvas, in view pixels.
    fn view_at(&self, position: Point<Pixels>) -> Vec2 {
        let bounds = self.bounds.borrow();
        to_vec2(position - bounds.origin)
    }

    /// Where the open edit is drawn, relative to the view.
    fn edit_area(&self) -> Option<Bounds<Pixels>> {
        let editing = self.edit.as_ref()?;
        let node = self.doc.node(&editing.edit.id)?;
        let bounds = *self.bounds.borrow();
        let viewport = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
        let box_ = interact::edit_box(self.camera(), viewport, node.rect());
        Some(Bounds { origin: to_point(box_.min), size: size(px(box_.width()), px(box_.height())) })
    }

    /// Where the open label edit is drawn, relative to the view: over the
    /// middle of its link, at the place of the label of its group.
    fn label_area(&self) -> Option<Bounds<Pixels>> {
        let label = self.label_edit.as_ref()?;
        if let Some(link) = self.doc.edges.iter().find(|link| link.id == label.edge) {
            let middle = links::middle(&self.doc, &label.edge)?;
            let extent = links::label_size(link.label.as_deref().unwrap_or_default());
            let center = self.camera().world_to_view(middle, self.viewport());
            let origin = point(px(center.x - extent.x / 2.0), px(center.y - extent.y / 2.0));
            return Some(Bounds { origin, size: size(px(extent.x), px(extent.y)) });
        }
        let node = self.doc.node(&label.edge)?;
        let zoom = self.camera().zoom;
        let extent = cards::label_extent(node, f32::from(FONT_UI_MEDIUM));
        let corner = self.camera().world_to_view(node.rect().min, self.viewport());
        let origin = point(px(corner.x), px(corner.y - extent.y - ABOVE_GAP * zoom));
        Some(Bounds { origin, size: size(px(extent.x), px(extent.y)) })
    }

    /// Opens the editor over the card `edit` names and gives it the keys.
    fn begin_edit(&mut self, edit: interact::Edit, window: &mut Window, cx: &mut Context<Self>) {
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(edit.before.clone(), cx);
            // A card is opened to go on writing at its end.
            editor.move_to_end(cx);
            editor
        });
        window.focus(&editor.read(cx).focus_handle(cx));
        // The frame of this board takes the focus back on the same press; it
        // steps aside when the press was already answered.
        window.prevent_default();
        let changed = Self::typing(&editor, cx);
        self.edit = Some(Editing { edit, note: None, editor, _changed: changed });
        cx.notify();
    }

    /// Opens the one-line field over the middle of the link `id`, or at the
    /// place of the label of the group `id`, holding its label.
    fn begin_label_edit(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let label = match self.doc.edges.iter().find(|link| link.id == id) {
            Some(link) => link.label.clone().unwrap_or_default(),
            // A group carries its own label on the card itself.
            None => match self.doc.node(&id) {
                Some(node) if node.kind == NodeType::Group => node.label.clone().unwrap_or_default(),
                _ => return,
            },
        };
        let editor = cx.new(|cx| {
            let mut editor = Editor::single_line(label, "", cx);
            // The field is opened to go on writing at its end.
            editor.move_to_end(cx);
            editor
        });
        window.focus(&editor.read(cx).focus_handle(cx));
        window.prevent_default();
        let changed = Self::typing(&editor, cx);
        self.label_edit = Some(LabelEdit { edge: id, editor, _changed: changed });
        cx.notify();
    }

    /// Ends the open label edit, writing its text onto the link or the group as
    /// one undo step. Does nothing when no label is open.
    fn end_label_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(label) = self.label_edit.take() else {
            return;
        };
        let text = label.editor.read(cx).text().to_owned();
        let changed = write_label(&mut self.doc, &mut self.history, &label.edge, &text);
        window.focus(&self.focus_handle);
        if changed {
            cx.emit(WhiteboardEvent::Changed);
        }
        cx.notify();
    }

    /// Ends the open edit, writing its text into the document. Does nothing
    /// when no edit is open.
    fn end_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_label_edit(window, cx);
        let Some(editing) = self.edit.take() else {
            return;
        };
        let text = editing.editor.read(cx).text().to_owned();
        if editing.note.is_some() {
            window.focus(&self.focus_handle);
            self.end_note_edit(editing, text, cx);
            cx.notify();
            return;
        }
        let changed = interact::end_edit(&mut self.doc, &mut self.history, &editing.edit, &text);
        window.focus(&self.focus_handle);
        if changed {
            self.mind_edited(&editing.edit.id, window, cx);
            cx.emit(WhiteboardEvent::Changed);
        } else {
            self.mind_unchanged(&editing.edit.id, cx);
        }
        cx.notify();
    }

    /// Tells the host the text of a note card whose edit ended.
    fn end_note_edit(&mut self, editing: Editing, text: String, cx: &mut Context<Self>) {
        let Some((file, subpath)) = editing.note else { return };
        if text != editing.edit.before {
            let key = cards::text_key(&file, subpath.as_deref()).into_owned();
            self.file_texts.borrow_mut().insert(key, text.clone());
            cx.emit(WhiteboardEvent::NoteEdited { file, subpath, before: editing.edit.before, text });
        }
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        self.panel = None;
        // A press in the box belongs to the editor; a press anywhere else
        // only ends the edit, and does nothing besides.
        if self.edit.is_some() || self.label_edit.is_some() {
            let origin = self.bounds.borrow().origin;
            let there = point(event.position.x - origin.x, event.position.y - origin.y);
            let area = self.edit_area().or_else(|| self.label_area());
            if !area.is_some_and(|area| area.contains(&there)) {
                self.end_edit(window, cx);
            }
            return;
        }

        // Keys only reach the board while it has the focus.
        window.focus(&self.focus_handle);

        let camera = self.camera();
        let viewport = self.viewport();
        let view = self.view_at(event.position);
        let world = camera.view_to_world(view, viewport);
        let locked = self.locked();

        // Space held, a drag of the board moves the camera instead.
        if self.space {
            self.drag = Some(interact::pan(view));
            cx.notify();
            return;
        }

        match self.tool {
            Tool::Select => {
                if !locked && self.mind_mark_press(world, window, cx) {
                    return;
                }
            }
            // A drag from anywhere on a card draws a link; the empty board does nothing.
            Tool::Connector => {
                if let Some(id) = interact::card_at(&self.doc, world).map(|node| node.id.clone()) {
                    self.drag = interact::connect_from(&self.doc, &id, world);
                    self.links.clear();
                    cx.notify();
                }
                return;
            }
            Tool::MindMap => return self.mind_press(world, window, cx),
            Tool::Shape(shape) => return self.shape_press(shape, world, cx),
            _ => return self.start_drawing(world, cx),
        }

        // A press with the key of the platform on a web card opens its page, at
        // any zoom and on a read-only board.
        if event.modifiers.secondary()
            && let Some(node) = self.doc.node_at(world)
            && node.kind == NodeType::Link
        {
            if let Some(url) = node.url.clone() {
                cx.emit(WhiteboardEvent::OpenUrl(url));
            }
            return;
        }

        if event.click_count >= 2 {
            match self.doc.node_at(world) {
                Some(node) if !locked && self.drawing_folder.is_some() && self.doc.drawings.contains_key(&node.id) => {
                    let id = node.id.clone();
                    self.set_tool(Tool::Pen, cx);
                    self.drawing_target = Some(id);
                    return;
                }
                Some(node) if node.kind == NodeType::File && !locked && self.note_text(node).is_some() => {
                    let node = node.clone();
                    self.begin_note_edit(&node, window, cx);
                    return;
                }
                Some(node) if node.kind == NodeType::File => {
                    if let Some(file) = node.file.clone() {
                        if let Some(page) = pdf_page(node) {
                            cx.emit(WhiteboardEvent::OpenPdf { file, page });
                        } else {
                            cx.emit(WhiteboardEvent::OpenFile(file));
                        }
                    }
                }
                // The page itself is not shown: gpui has no web view.
                Some(node) if node.kind == NodeType::Link => {
                    if let Some(url) = node.url.clone() {
                        cx.emit(WhiteboardEvent::OpenUrl(url));
                    }
                }
                Some(node) if node.kind == NodeType::Text && !locked => {
                    if let Some(edit) = interact::start_edit(&self.doc, world) {
                        self.begin_edit(edit, window, cx);
                    }
                    return;
                }
                // A group is body, not a card: a double click on a link over it
                // writes the label of the link.
                Some(node) if node.kind == NodeType::Group && !locked => {
                    if let Some(id) = links::under(&self.doc, world, camera.zoom) {
                        self.begin_label_edit(id, window, cx);
                    }
                }
                Some(_) => {}
                None if !locked => {
                    // A double click on a link writes its label, on the label of
                    // a group that label, and on the empty board leaves a card.
                    if let Some(id) = links::under(&self.doc, world, camera.zoom) {
                        self.begin_label_edit(id, window, cx);
                        return;
                    }
                    let font_size = f32::from(FONT_UI_MEDIUM);
                    if let Some(id) = cards::label_at(&self.doc, world, font_size, camera.zoom) {
                        self.begin_label_edit(id, window, cx);
                        return;
                    }
                    let edit = interact::new_card(&mut self.doc, &mut self.selected, &mut self.history, world);
                    cx.emit(WhiteboardEvent::Changed);
                    self.begin_edit(edit, window, cx);
                    return;
                }
                None => {}
            }
        }

        let was = self.selected.clone();
        let was_links = self.links.clone();
        let shift = event.modifiers.shift;
        // The card under the press shows its ports, moved to or not.
        self.hover(event.position, cx);
        let hover = self.port_card();
        // A read-only board still selects and still draws a box; it changes
        // nothing else, and a press on a handle starts no resize.
        self.drag = if locked {
            match interact::target(&self.doc, &self.selected, None, world, camera.zoom) {
                interact::Target::Node(id) => {
                    select::card_press(&mut self.selected, &id, shift);
                    None
                }
                interact::Target::Link(id) => {
                    if !shift {
                        self.selected.clear();
                    }
                    Some(interact::Drag::Link(id))
                }
                interact::Target::Background => {
                    interact::press(&mut self.doc, &mut self.selected, None, camera, viewport, view, shift)
                }
                interact::Target::Resize(_) | interact::Target::Port(..) | interact::Target::LinkEnd(..) => None,
            }
        } else {
            interact::press(&mut self.doc, &mut self.selected, hover.as_deref(), camera, viewport, view, shift)
        };
        if let Some(interact::Drag::Move { ids, .. }) = self.drag.as_mut() {
            mind::with_branches(&self.doc, ids);
        }
        // A press on a link picks it; any other press lets the links go, and a
        // box with shift keeps them.
        match self.drag.as_ref() {
            Some(interact::Drag::Link(id)) => links::select(&mut self.links, id, shift),
            Some(interact::Drag::LinkEnd { .. }) => {}
            Some(interact::Drag::Select { .. }) if shift => {}
            _ => self.links.clear(),
        }
        let options = self.options(event.modifiers);
        if let Some(drag) = self.drag.as_mut() {
            drag.options(options);
            // Alt at the press copies the selection: the copies move, the
            // originals stay where they are.
            if event.modifiers.alt && !drag.copy(&mut self.doc, &mut self.selected) {
                drag.lasso();
            }
        }
        if self.drag.is_some() || self.selected != was || self.links != was_links {
            cx.notify();
        }
    }

    /// The middle button drags the camera, whatever lies under it.
    fn on_mouse_middle(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        self.cancel_drawing();
        self.drag = Some(interact::pan(self.view_at(event.position)));
        cx.notify();
    }

    pub(crate) fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let view = self.view_at(event.position);
        // The link under the pointer shows its handles; a link is not shown
        // while a text is being written over the board.
        let camera = self.camera();
        if self.tool == Tool::Eraser {
            cx.notify();
        }
        let hover = if self.tool != Tool::Select || self.edit.is_some() || self.label_edit.is_some() {
            None
        } else {
            let world = camera.view_to_world(view, self.viewport());
            links::under(&self.doc, world, camera.zoom)
        };
        if hover != self.hover {
            self.hover = hover;
            cx.notify();
        }
        let Some(mut drag) = self.drag.take() else {
            self.hover(event.position, cx);
            return;
        };
        drag.options(self.options(event.modifiers));
        let viewport = self.viewport();
        let mut camera = self.camera();
        interact::pointer(&mut self.doc, &mut camera, viewport, &mut drag, view);
        self.camera.set(Some(camera));
        self.drag = Some(drag);
        cx.notify();
    }

    /// A pointer with no button down: the resize cursor of the handle it is
    /// over, or the plain one.
    fn hover(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let camera = self.camera();
        let world = camera.view_to_world(self.view_at(position), self.viewport());
        let reach = HOVER_REACH / camera.zoom;
        let near = |id: &String| self.doc.node(id).is_some_and(|node| node.rect().expand(reach).contains(world));
        // A port stands half outside its card: near one, the card is the one under the pointer.
        let under = interact::end_at(&self.doc, world, camera.zoom).map(|(id, _)| id);
        let card = under.or_else(|| self.hover_card.clone().filter(near));
        if self.hover_card != card {
            self.hover_card = card;
            cx.notify();
        }
        let pdf = self.doc.node_at(world).filter(|node| pdf_page(node).is_some()).map(|node| node.id.clone());
        if self.hovered_pdf != pdf {
            self.hovered_pdf = pdf;
            cx.notify();
        }
        let target = interact::target(&self.doc, &self.selected, self.port_card().as_deref(), world, camera.zoom);
        let hot = match &target {
            interact::Target::Port(id, side) if !self.locked() => Some((id.clone(), *side)),
            _ => None,
        };
        if self.hot_port != hot {
            self.hot_port = hot;
            cx.notify();
        }
        let cursor = match target {
            _ if self.tool == Tool::Connector => CursorStyle::Crosshair,
            interact::Target::Resize(handle) => resize_cursor(handle),
            _ => CursorStyle::Arrow,
        };
        if self.cursor != cursor {
            self.cursor = cursor;
            cx.notify();
        }
    }

    /// Space held turns a drag of the board into a drag of the camera, and
    /// turns snapping off while a card moves or is sized.
    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.edit.is_none()
            && self.label_edit.is_none()
            && !event.keystroke.modifiers.modified()
            && let Some(tool) = Tool::of_key(&event.keystroke.key)
        {
            self.set_tool(tool, cx);
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key == "space" && !self.space {
            self.space = true;
            cx.notify();
        }
    }

    fn on_key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "space" && self.space {
            self.space = false;
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        let viewport = self.viewport();
        let view = self.view_at(event.position);
        let mut camera = self.camera();
        // A box is the view's own: it selects what it touched and changes no
        // document.
        if let interact::Drag::Lasso { mut points, before } = drag {
            points.push(camera.view_to_world(view, viewport));
            let mut selected = before;
            for id in self.doc.nodes_in_lasso(&points) {
                if !selected.iter().any(|known| known == id) {
                    selected.push(id.to_owned());
                }
            }
            self.selected = selected;
            cx.notify();
            return;
        }
        if let interact::Drag::Select { start, before, .. } = drag {
            let cursor = camera.view_to_world(view, viewport);
            if select::finish(&self.doc, &mut self.selected, start, cursor, before) {
                cx.notify();
            }
            return;
        }
        if let Some((shape, area)) = shapes::drawn(&drag) {
            self.shape_release(shape, area, window, cx);
            return;
        }
        if matches!(drag, interact::Drag::Draw { .. }) {
            let mut drag = drag;
            interact::pointer(&mut self.doc, &mut camera, viewport, &mut drag, view);
            self.ink_release(drag, cx);
            return;
        }
        let world = camera.view_to_world(view, viewport);
        // A link drag let go of on the empty board leaves a card there, linked
        // from where it began, ready to be written. A read-only board leaves none.
        if !self.locked()
            && let Some(edit) = links::drop_card(&mut self.doc, &mut self.history, &drag, world, camera.zoom)
        {
            self.selected = vec![edit.id.clone()];
            self.links.clear();
            cx.emit(WhiteboardEvent::Changed);
            self.begin_edit(edit, window, cx);
            return;
        }
        // Let go on a card: a link to it, or the one there already, selected.
        if let interact::Drag::Connect { from, side, left, .. } = &drag {
            if !self.locked()
                && let Some((id, made)) =
                    interact::connect(&mut self.doc, &mut self.history, from, *side, *left, world, camera.zoom)
            {
                if made {
                    cx.emit(WhiteboardEvent::Changed);
                } else {
                    self.selected.clear();
                    self.links = vec![id];
                }
            } else if self.tool == Tool::Select {
                // Let go where it began, a port is a part of its card: a click on it selects the card.
                self.selected = vec![from.clone()];
                self.links.clear();
            }
            cx.notify();
            return;
        }
        let preview = drag.preview().is_some();
        let guides = !drag.guides().is_empty();
        let moved = match &drag {
            interact::Drag::Move { ids, before, .. } => Some((ids.clone(), before.clone())),
            _ => None,
        };
        let mut changed = interact::release(&mut self.doc, &mut self.history, &mut camera, viewport, drag, view);
        if changed && let Some((ids, before)) = moved {
            changed |= self.mind_dropped(&ids, &before, world);
        }
        self.camera.set(Some(camera));
        // A link may be gone with the drag, or with a card it hung on.
        self.links.retain(|id| self.doc.edges.iter().any(|link| &link.id == id));
        if changed {
            cx.emit(WhiteboardEvent::Changed);
        }
        if changed || preview || guides {
            cx.notify();
        }
    }

    pub(crate) fn on_scroll_wheel(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = to_vec2(event.delta.pixel_delta(px(SCROLL_LINE_HEIGHT)));
        if delta == Vec2::ZERO || self.wheel_scrolls_card(event) {
            return;
        }
        // The board moves under the card, so the edit ends first.
        self.end_edit(window, cx);
        let viewport = self.viewport();
        let mut camera = self.camera();
        if event.modifiers.secondary() || self.space {
            let anchor = self.view_at(event.position);
            camera.zoom_about(anchor, viewport, (delta.y * ZOOM_PER_PIXEL).exp());
        } else {
            camera.pan_by_view(-delta);
        }
        self.camera.set(Some(camera));
        cx.notify();
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        self.undo_now(cx);
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        self.redo_now(cx);
    }

    fn escape(&mut self, _: &EndEdit, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool != Tool::Select && self.edit.is_none() && self.label_edit.is_none() {
            self.set_tool(Tool::Select, cx);
        }
        self.panel = None;
        self.end_edit(window, cx);
    }

    /// A key of the mind map the selected card is in; elsewhere `enter` writes the one selected card and the others
    /// go on to who else listens.
    fn mind_action(&mut self, key: mind::MindKey, window: &mut Window, cx: &mut Context<Self>) {
        if !self.locked() && self.mind_key(key, window, cx) {
            return;
        }
        if key == mind::MindKey::Sibling && self.selected.len() == 1 {
            self.edit_card(window, cx);
        } else {
            cx.propagate();
        }
    }

    fn delete_selection(&mut self, _: &DeleteSelection, _: &mut Window, cx: &mut Context<Self>) {
        self.remove_selection(cx);
    }

    fn fit_board(&mut self, _: &FitBoard, _: &mut Window, cx: &mut Context<Self>) {
        self.fit_all(cx);
    }

    fn fit_selection(&mut self, _: &FitSelection, _: &mut Window, cx: &mut Context<Self>) {
        self.zoom_to_selection(cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        let had_links = !self.links.is_empty();
        self.links.clear();
        if interact::select_all(&self.doc, &mut self.selected) || had_links {
            cx.notify();
        }
    }

    /// Takes one step back, as the undo key does.
    pub fn undo_now(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        self.cancel_drawing();
        if interact::undo(&mut self.doc, &mut self.history, &mut self.selected) {
            self.links.clear();
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// Puts back one step, as the redo key does.
    pub fn redo_now(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        self.cancel_drawing();
        if interact::redo(&mut self.doc, &mut self.history, &mut self.selected) {
            self.links.clear();
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// Shows the whole board, as the fit key does.
    pub(crate) fn fit_all(&mut self, cx: &mut Context<Self>) {
        self.camera.set(Some(fit(&self.doc, self.viewport())));
        cx.notify();
    }

    /// Zooms about the middle of the view, which stays where it is.
    pub(crate) fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        let viewport = self.viewport();
        let mut camera = self.camera();
        camera.zoom_about(viewport / 2.0, viewport, factor);
        self.camera.set(Some(camera));
        cx.notify();
    }
}

impl Render for WhiteboardView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_readers(cx);
        let palette = theme(cx).clone();
        let this = cx.entity().downgrade();
        let drawn_for = (self.camera.get(), self.viewport());
        let lasso = self.drag.as_ref().and_then(|drag| drag.lasso_line().map(<[Vec2]>::to_vec));
        let layers = self.card_layers(&palette, cx);
        // The layers stand between the cards, where a card over them overlaps the card of the layer.
        let cuts = card_cuts(&self.doc, layers.iter().map(|(index, _)| *index));
        let runs = card_runs(self.doc.nodes.len(), &cuts);
        let help = self.help_panel(&palette, cx);
        let covered: HashSet<String> = self
            .readers
            .keys()
            .chain(self.hosted.views.keys().filter(|id| self.shown.contains(id)))
            .cloned()
            .chain(self.doc.nodes.iter().filter(|node| self.web_covered(node)).map(|node| node.id.clone()))
            .collect();
        let background = palette.background;
        let accent = palette.accent;
        let preview = self.drag.as_ref().and_then(interact::Drag::preview);
        let box_ = self.drag.as_ref().and_then(interact::Drag::box_);
        let shape = self.drag.as_ref().and_then(shapes::drawn);
        let guides = self.drag.as_ref().map(|drag| drag.guides().to_vec()).unwrap_or_default();
        let cursor = self.cursor;
        let selected = self.selected.clone();
        let groups = self.control_groups(&palette, cx);
        let tools = self.tool_bar(&palette, cx);
        let eraser = self.tool == Tool::Eraser;
        let live = self.live_ink();
        let add = self.add_button(&palette, cx);
        let selection = self.selection_controls(&palette, cx);
        let pages = self.page_controls(&palette, cx);
        let editing = self.edit_area().and_then(|area| {
            let editing = self.edit.as_ref()?;
            let node = self.doc.node(&editing.edit.id)?;
            Some((area, editing.editor.clone(), fill(&palette, node)))
        });
        let label_links = self.links.clone();
        let hover = self.hover.clone();
        let hover_card = self.port_card();
        let hot_port = self.hot_port.clone();
        let aim = match self.drag.as_ref() {
            Some(interact::Drag::Connect { from, cursor, .. }) => {
                interact::end_at(&self.doc, *cursor, self.camera().zoom).filter(|(id, _)| id != from)
            }
            _ => None,
        };
        let editing_label = self.label_edit.as_ref().map(|label| label.edge.clone());
        let locked = self.locked();
        let label = self.label_area().and_then(|area| {
            let label = self.label_edit.as_ref()?;
            Some((area, label.editor.clone()))
        });
        // What every run of the board and every layer between them paints with.
        let frame = Rc::new(Frame {
            doc: self.doc.clone(),
            palette,
            selected,
            preview,
            links: label_links,
            hover,
            hover_card,
            hot_port,
            aim,
            locked,
            editing_label,
            box_,
            guides,
            covered,
            lasso,
            live,
            shape,
            eraser,
        });
        // The layers that cut the run of cards stand between the runs; the rest stands over the whole board.
        let mut cutting = HashMap::new();
        let mut above = Vec::new();
        for (index, element) in layers {
            if cuts.binary_search(&index).is_ok() {
                cutting.insert(index, element);
            } else {
                above.push(element);
            }
        }
        let last_run = runs.len().saturating_sub(1);
        let mut board_children: Vec<AnyElement> = Vec::with_capacity(runs.len() + above.len() + cutting.len());
        for (run, cards) in runs.iter().enumerate() {
            let base = run == 0;
            let furniture = run == last_run;
            // A run with no card paints nothing of its own, unless it holds the dots, the edges or the handles.
            if base || furniture || !cards.is_empty() {
                let cards = cards.clone();
                board_children.push(self.board_run(frame.clone(), cards, base, furniture, drawn_for, this.clone()));
            }
            if let Some(cut) = cuts.get(run)
                && let Some(element) = cutting.remove(cut)
            {
                board_children.push(element);
            }
        }
        board_children.extend(above);

        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(background)
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::delete_selection))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::fit_board))
            .on_action(cx.listener(Self::fit_selection))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(|view, _: &Child, window, cx| view.mind_action(mind::MindKey::Child, window, cx)))
            .on_action(
                cx.listener(|view, _: &Sibling, window, cx| view.mind_action(mind::MindKey::Sibling, window, cx)),
            )
            .on_action(cx.listener(|view, _: &GoUp, window, cx| view.mind_action(mind::MindKey::Up, window, cx)))
            .on_action(cx.listener(|view, _: &GoDown, window, cx| view.mind_action(mind::MindKey::Down, window, cx)))
            .on_action(cx.listener(|view, _: &GoLeft, window, cx| view.mind_action(mind::MindKey::Left, window, cx)))
            .on_action(cx.listener(|view, _: &GoRight, window, cx| view.mind_action(mind::MindKey::Right, window, cx)))
            // While a card is written, the board looks at these keys before the editor does.
            .capture_action(cx.listener(|view, _: &olivin_editor::Tab, window, cx| {
                if view.edit.is_some() && view.mind_edit_key(mind::MindKey::Child, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|view, _: &olivin_editor::Enter, window, cx| {
                if view.edit.is_some() && view.mind_edit_key(mind::MindKey::Sibling, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_menu))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_mouse_middle))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_mouse_up))
            // Released outside the view: the drag still has to end.
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::on_mouse_up))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_key_up(cx.listener(Self::on_key_up))
            .on_scroll_wheel(cx.listener(Self::on_scroll_wheel))
            .cursor(cursor)
            .children(board_children)
            .child(groups)
            .children(tools)
            .children(add)
            .children(selection)
            .children(pages)
            .children(editing.map(|(area, editor, color)| {
                // The editor paints its own background, so the card colour and
                // the accent frame are what is left around it.
                div()
                    .absolute()
                    .left(area.origin.x)
                    .top(area.origin.y)
                    .w(area.size.width)
                    .h(area.size.height)
                    .p(px(EDIT_FRAME))
                    .bg(color)
                    .border_2()
                    .border_color(accent)
                    .rounded(RADIUS_M)
                    .overflow_hidden()
                    .child(editor)
            }))
            .children(label.map(|(area, editor)| {
                // The field of a label: the patch of a label, framed in the
                // accent colour.
                div()
                    .absolute()
                    .left(area.origin.x)
                    .top(area.origin.y)
                    .w(area.size.width)
                    .h(area.size.height)
                    .px(px(LABEL_PATCH))
                    .bg(background)
                    .border_1()
                    .border_color(accent)
                    .rounded(RADIUS_S)
                    .overflow_hidden()
                    .child(editor)
            }))
            .children(help)
    }
}

/// What every run of the board and every layer between them paints with: the document and the state of the frame,
/// shared by the runs, which paint different cards of it.
struct Frame {
    doc: CanvasDoc,
    palette: Theme,
    selected: Vec<String>,
    preview: Option<Preview>,
    links: Vec<String>,
    hover: Option<String>,
    hover_card: Option<String>,
    hot_port: Option<(String, Side)>,
    aim: Option<(String, Option<Side>)>,
    locked: bool,
    editing_label: Option<String>,
    box_: Option<Rect>,
    guides: Vec<snap::Guide>,
    covered: HashSet<String>,
    lasso: Option<Vec<Vec2>>,
    live: Option<Stroke>,
    shape: Option<(Shape, Rect)>,
    eraser: bool,
}

impl WhiteboardView {
    /// One run of the board: the cards between two layers, with the dots and the edges under the first run and the
    /// handles and the drag in progress over the last.
    fn board_run(
        &self,
        frame: Rc<Frame>,
        cards: std::ops::Range<usize>,
        base: bool,
        furniture: bool,
        drawn_for: (Option<Camera>, Vec2),
        this: gpui::WeakEntity<Self>,
    ) -> AnyElement {
        let store = self.bounds.clone();
        let camera = self.camera.clone();
        let text = self.text.clone();
        let file_texts = self.file_texts.clone();
        let images = self.file_images.clone();
        let messages = self.image_messages.clone();
        canvas(
            move |bounds, _, _| *store.borrow_mut() = bounds,
            move |bounds, _, window, cx: &mut App| {
                // One run registers the events the editors over the cards must not see; every run would register them
                // once more.
                if base {
                    WhiteboardView::capture_events(this, window);
                }
                let viewport = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
                let fitted = camera.get().unwrap_or_else(|| {
                    let fitted = fit(&frame.doc, viewport);
                    camera.set(Some(fitted));
                    fitted
                });
                // Layout first supplies the viewport during this frame. Refresh is a no-op while
                // painting, so schedule a new frame for the card editors and hosted views.
                if base && drawn_for != (Some(fitted), viewport) {
                    window.request_animation_frame();
                }
                let mut cache = text.borrow_mut();
                let file_texts = file_texts.borrow();
                let mut board = Board {
                    camera: fitted,
                    viewport,
                    origin: to_vec2(bounds.origin),
                    palette: frame.palette.clone(),
                    selected: frame.selected.clone(),
                    preview: frame.preview,
                    links: frame.links.clone(),
                    hover: frame.hover.clone(),
                    hover_card: frame.hover_card.clone(),
                    hot_port: frame.hot_port.clone(),
                    aim: frame.aim.clone(),
                    locked: frame.locked,
                    editing_label: frame.editing_label.clone(),
                    box_: frame.box_,
                    guides: frame.guides.clone(),
                    text: &mut cache,
                    texts: &file_texts,
                    images: &images,
                    messages: &messages,
                    covered: &frame.covered,
                    cards,
                    base,
                    furniture,
                };
                board.paint(&frame.doc, window, cx);
                if furniture {
                    if let Some(lasso) = &frame.lasso {
                        board.lasso(lasso, window);
                    }
                    if let Some(stroke) = &frame.live {
                        board.ink(stroke, Vec2::ZERO, Vec2::new(1.0, 1.0), window);
                    }
                    if let Some((shape, area)) = frame.shape {
                        board.shape_outline(shape, area, window);
                    }
                    if frame.eraser {
                        board.eraser(window);
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }
}

/// The cursor of a handle: the direction it sizes the selection in.
fn resize_cursor(handle: select::Handle) -> CursorStyle {
    match handle {
        select::Handle::TopLeft | select::Handle::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        select::Handle::TopRight | select::Handle::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
        select::Handle::Left | select::Handle::Right => CursorStyle::ResizeLeftRight,
        select::Handle::Top | select::Handle::Bottom => CursorStyle::ResizeUpDown,
    }
}

/// The runs of cards the board paints between two layers. A card with a layer of its own over it, an editor or a
/// view, stands above the cards drawn before it and below those drawn after it, so the board paints the cards in one
/// run before each layer. The card of a cut is left to its layer.
fn card_runs(count: usize, cuts: &[usize]) -> Vec<std::ops::Range<usize>> {
    let mut runs = Vec::with_capacity(cuts.len() + 1);
    let mut start = 0;
    for cut in cuts {
        runs.push(start..(*cut).min(count));
        start = (*cut + 1).min(count);
    }
    runs.push(start..count);
    runs
}

/// The cards that cut the run of cards: a card with a layer of its own over it cuts it where a card drawn after it
/// overlaps it, so that card stands over the layer. A layer that nothing drawn later overlaps stands over the board.
fn card_cuts(doc: &CanvasDoc, layers: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut cuts: Vec<usize> = layers
        .filter(|index| {
            let Some(node) = doc.nodes.get(*index) else { return false };
            let area = node.rect();
            doc.nodes.iter().skip(*index + 1).any(|later| later.rect().intersects(area))
        })
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    cuts
}

/// The camera that shows the whole board, in the given viewport.
fn fit(doc: &CanvasDoc, viewport: Vec2) -> Camera {
    let mut camera = Camera::default();
    let Some(world) = doc.bounds() else {
        return camera;
    };
    camera.fit(world, viewport, FIT_PADDING);
    camera
}

/// The dash array of a stroke, in view pixels, so it looks the same at every
/// zoom; `None` for a solid line.
///
/// shortcut: gpui's path builder has no round caps, so a dot is a dash as long
/// as the line is wide; upgrade if the builder gets caps.
fn dashes(dash: Dash) -> Option<[Pixels; 2]> {
    match dash {
        Dash::Solid => None,
        Dash::Dotted => Some([px(EDGE_WIDTH), px(6.0 - EDGE_WIDTH)]),
        Dash::Short => Some([px(6.0), px(6.0)]),
        Dash::Long => Some([px(14.0), px(8.0)]),
    }
}

/// The name a file card shows: the last part of its path, without the `.md`.
fn file_name(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name)
}

/// What a file card shows below its name: the start of the note, without its
/// front matter, as much as a card of this size, in board units, has room for.
fn card_body(text: &str, size: Vec2) -> &str {
    let lines = (size.y / (FONT_SIZE * LINE_HEIGHT)).ceil();
    let letters = (size.x / (FONT_SIZE * NARROW)).ceil();
    head(without_front_matter(text).trim_start(), (lines * letters) as usize)
}

/// The text without the front matter block it opens with. A block that never
/// closes is text of its own, and stays.
fn without_front_matter(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("---\r\n").or_else(|| text.strip_prefix("---\n")) else {
        return text;
    };
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        let line = line.trim_end_matches(['\r', '\n']);
        if line == "---" || line == "..." {
            return rest.get(offset..).unwrap_or("");
        }
    }
    text
}

/// The first `count` characters of `text`.
fn head(text: &str, count: usize) -> &str {
    text.char_indices().nth(count).and_then(|(end, _)| text.get(..end)).unwrap_or(text)
}

/// The text a node shows: its Markdown for a card, its path or URL for a file
/// or link, its label for a group.
fn body(node: &Node) -> &str {
    match node.kind {
        NodeType::Text => node.text.as_deref().or(node.label.as_deref()).unwrap_or(""),
        NodeType::File => node.file.as_deref().unwrap_or(""),
        NodeType::Link => node.url.as_deref().unwrap_or(""),
        NodeType::Group => node.label.as_deref().unwrap_or(""),
    }
}

/// Shapes `body` for the given look, reusing the cached shape when it still
/// fits. `None` where nothing could be shaped.
fn shape<'a>(
    cache: &'a mut HashMap<String, Shaped>,
    body: &str,
    font_size: Pixels,
    wrap: Option<Pixels>,
    color: Hsla,
    bold: bool,
    window: &mut Window,
) -> Option<&'a Shaped> {
    // shortcut: drop the whole cache instead of tracking which entries are
    // still used, where a board has hundreds of long cards.
    if cache.len() > MAX_SHAPES {
        cache.clear();
    }
    let rgba = Rgba::from(color);
    // A body the cache already holds is looked up, never copied.
    if !cache.contains_key(body) {
        #[cfg(test)]
        counted::add(&counted::COPIES);
        cache.insert(body.to_owned(), Shaped::new(body, font_size, wrap, color, bold, 1, window));
    }
    let shaped = cache.get_mut(body)?;
    if shaped.font_size != font_size || shaped.wrap != wrap || shaped.color != rgba || shaped.bold != bold {
        shaped.reshaped(body, font_size, wrap, color, bold, window);
    }
    Some(shaped)
}

/// The colour a node carries, as the theme shows it: one of the six presets
/// from the palette, or the hex written in the document.
fn colour(palette: &Theme, color: Option<&str>, hex: Option<u32>) -> Option<Hsla> {
    const PRESETS: [&str; 6] = ["1", "2", "3", "4", "5", "6"];
    let color = color?;
    if let Some(index) = PRESETS.iter().position(|preset| *preset == color.trim()) {
        let preset = u8::try_from(index + 1).ok()?;
        return palette.canvas_color(preset);
    }
    hex.map(|hex| rgb(hex).into())
}

/// The theme colour a node is drawn in, if it has one.
fn node_colour(palette: &Theme, node: &Node) -> Option<Hsla> {
    colour(palette, node.color.as_deref(), node.color_rgb())
}

/// The background a node is painted with.
fn fill(palette: &Theme, node: &Node) -> Hsla {
    if node.is_mind_root() {
        let color = node_colour(palette, node).unwrap_or(palette.text_muted);
        return palette.background.blend(color.opacity(ROOT_ALPHA));
    }
    node_colour(palette, node).map_or(palette.background, |color| palette.background.blend(color.opacity(FILL_ALPHA)))
}

/// The border a node is painted with.
fn border(palette: &Theme, node: &Node, selected: bool) -> Hsla {
    if selected {
        return palette.accent;
    }
    node_colour(palette, node).map_or(palette.canvas_card_border, |color| color.opacity(BORDER_ALPHA))
}

/// The spacing of the dot grid, in board units: a multiple of [`DOT_SPACING`],
/// which doubles as often as it must so that dots are never closer than
/// [`DOT_GAP`] on screen, and so that one frame draws at most [`MAX_DOTS`].
fn dot_step(zoom: f32, viewport: Vec2) -> f32 {
    let mut step = DOT_SPACING;
    // Bounded: the step passes the viewport long before 32 doublings.
    for _ in 0..32 {
        let apart = step * zoom;
        let dots = (viewport.x / apart).ceil() * (viewport.y / apart).ceil();
        if !(zoom < 1.0 && apart < DOT_GAP) && dots <= MAX_DOTS {
            return step;
        }
        step *= 2.0;
    }
    step
}

/// One frame of the board.
struct Board<'a> {
    camera: Camera,
    viewport: Vec2,
    /// The canvas origin in window pixels.
    origin: Vec2,
    palette: Theme,
    selected: Vec<String>,
    preview: Option<Preview>,
    /// The selected links, by id.
    links: Vec<String>,
    /// The link under the pointer.
    hover: Option<String>,
    /// The card under the pointer or beside it.
    hover_card: Option<String>,
    /// The port under the pointer.
    hot_port: Option<(String, Side)>,
    /// The card a link being drawn would end at, and the side of the port it
    /// is near.
    aim: Option<(String, Option<Side>)>,
    /// Nothing changes the document: no marks that change it.
    locked: bool,
    /// The link whose label is being written, and so not painted.
    editing_label: Option<String>,
    /// The box the background drag is drawing, in world units.
    box_: Option<Rect>,
    /// The lines the move or size in progress snapped to.
    guides: Vec<snap::Guide>,
    text: &'a mut HashMap<String, Shaped>,
    texts: &'a HashMap<String, String>,
    images: &'a HashMap<String, Arc<RenderImage>>,
    messages: &'a HashMap<String, String>,
    /// The cards with a layer of their own over them: their body is not painted here.
    covered: &'a HashSet<String>,
    /// The run of cards this layer of the board paints: the ones between two cards with a layer of their own.
    cards: std::ops::Range<usize>,
    /// Whether this is the first run: the dots and the edges stand under every card.
    base: bool,
    /// Whether this is the last run: the handles, the marks and the drag in progress stand over every card.
    furniture: bool,
}

/// One run of text in a card: what to shape, and where it may show.
struct Paragraph<'a> {
    text: &'a str,
    font_size: Pixels,
    wrap: Option<Pixels>,
    color: Hsla,
    bold: bool,
    inner: Bounds<Pixels>,
}

/// The name of a file card, or the label of a group, as one line standing
/// just above the top left corner of `area`, and where that line starts.
fn above<'a>(
    area: Bounds<Pixels>,
    text: &'a str,
    font_size: Pixels,
    color: Hsla,
    bold: bool,
    zoom: f32,
) -> (Paragraph<'a>, Pixels) {
    let line_height = font_size * LINE_HEIGHT;
    let top = area.origin.y - line_height - px(ABOVE_GAP * zoom);
    let inner = Bounds { origin: point(area.origin.x, top), size: size(area.size.width, line_height) };
    (Paragraph { text, font_size, wrap: None, color, bold, inner }, top)
}

impl Board<'_> {
    fn paint(&mut self, doc: &CanvasDoc, window: &mut Window, cx: &mut App) {
        if self.base {
            #[cfg(test)]
            {
                counted::DRAG_PATHS.set(0);
                counted::EDGE_PATHS.set(0);
            }
            self.dots(window);
            self.edges(doc, window, cx);
        }
        let visible = self.camera.visible_world(self.viewport);
        for node in doc.nodes.get(self.cards.clone()).unwrap_or_default() {
            if node.hidden() || !visible.intersects(node.rect()) {
                continue;
            }
            let selected = self.selected.contains(&node.id);
            if let Some(drawing) = doc.drawings.get(&node.id) {
                let card = node.rect();
                let scale = drawing.scale(card);
                let offset = card.min - Vec2::new(drawing.view.min.x * scale.x, drawing.view.min.y * scale.y);
                for stroke in &drawing.strokes {
                    self.ink(stroke, offset, scale, window);
                }
                if selected {
                    window.paint_quad(quad(
                        self.area(card),
                        RADIUS_M,
                        transparent_black(),
                        px(CARD_BORDER),
                        self.palette.accent,
                        BorderStyle::default(),
                    ));
                }
            } else {
                self.node(node, selected, window, cx);
            }
        }
        if self.furniture {
            self.mind_marks(doc, window, cx);
            self.selection(doc, window);
            self.ports(doc, window);
            self.link_handles(doc, window);
            self.selecting(window);
            self.guide(window);
            self.dragging(window);
        }
    }

    /// A world point in window pixels.
    fn at(&self, world: Vec2) -> Point<Pixels> {
        to_point(self.camera.world_to_view(world, self.viewport) + self.origin)
    }

    /// A world rectangle in window pixels.
    fn area(&self, rect: Rect) -> Bounds<Pixels> {
        let min = self.camera.world_to_view(rect.min, self.viewport) + self.origin;
        let max = self.camera.world_to_view(rect.max, self.viewport) + self.origin;
        Bounds { origin: to_point(min), size: size(px(max.x - min.x), px(max.y - min.y)) }
    }

    fn edges(&mut self, doc: &CanvasDoc, window: &mut Window, cx: &mut App) {
        let size = ARROW_SIZE / self.camera.zoom;
        let visible = self.camera.visible_world(self.viewport);
        for edge in &doc.edges {
            let Some(line) = links::line_of(doc, edge) else {
                continue;
            };
            // An edge wholly off the view is not drawn, and not shaped.
            if !visible.intersects(line.bounds(size)) {
                continue;
            }
            #[cfg(test)]
            counted::add(&counted::EDGE_PATHS);
            let selected = self.links.contains(&edge.id);
            let color = if selected {
                self.palette.accent
            } else {
                edge.color_rgb().map_or(self.palette.text_faint, |hex| rgb(hex).into())
            };
            let width = if selected { links::SELECTED_WIDTH } else { EDGE_WIDTH };

            // shortcut: one tessellated path per edge; batch by colour when a
            // board has hundreds.
            let mut path = PathBuilder::stroke(px(width));
            if let Some(dashes) = dashes(edge.dash()) {
                path = path.dash_array(&dashes);
            }
            self.trace(&mut path, &line);
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }

            if edge.start_end() == End::Arrow {
                self.arrow(line.start, line.start_direction(), size, color, window);
            }
            if edge.finish_end() == End::Arrow {
                self.arrow(line.end, line.end_direction(), size, color, window);
            }
            if let Some(label) = edge.label.clone() {
                // The field of the edit stands there instead.
                if self.editing_label.as_deref() != Some(edge.id.as_str()) {
                    self.label(&label, line.middle(), window, cx);
                }
            }
        }
    }

    /// Adds `line` to `path`, in window pixels.
    fn trace(&self, path: &mut PathBuilder, line: &edge::Line) {
        path.move_to(self.at(line.start));
        match &line.bend {
            edge::Bend::Curve(a, b) => path.cubic_bezier_to(self.at(line.end), self.at(*a), self.at(*b)),
            edge::Bend::Corners(corners) => {
                for corner in corners {
                    path.line_to(self.at(*corner));
                }
                path.line_to(self.at(line.end));
            }
        }
    }

    fn arrow(&self, tip: Vec2, direction: Vec2, size: f32, color: Hsla, window: &mut Window) {
        let [tip, left, right] = edge::arrow_head(tip, direction, size);
        let solid = (point(0., 1.), point(0., 1.), point(0., 1.));
        let mut path = Path::new(self.at(tip));
        path.push_triangle((self.at(tip), self.at(left), self.at(right)), solid);
        window.paint_path(path, color);
    }

    /// The dot grid under everything else. A dot is one quad, which is the
    /// cheapest thing to draw thousands of.
    fn dots(&self, window: &mut Window) {
        let step = dot_step(self.camera.zoom, self.viewport);
        let visible = self.camera.visible_world(self.viewport);
        let radius = px(DOT_SIZE / 2.0);
        let first = |from: f32| (from / step).floor() * step;
        let mut y = first(visible.min.y);
        while y <= visible.max.y {
            let mut x = first(visible.min.x);
            while x <= visible.max.x {
                let center = self.at(Vec2::new(x, y));
                let area = Bounds {
                    origin: point(center.x - radius, center.y - radius),
                    size: size(radius * 2.0, radius * 2.0),
                };
                window.paint_quad(quad(
                    area,
                    radius,
                    self.palette.canvas_dot,
                    px(0.),
                    transparent_black(),
                    BorderStyle::default(),
                ));
                x += step;
            }
            y += step;
        }
    }

    fn label(&mut self, body: &str, world: Vec2, window: &mut Window, cx: &mut App) {
        let zoom = self.camera.zoom;
        let font_size = px((LABEL_SIZE * zoom).max(MIN_FONT_SIZE));
        let line_height = font_size * LINE_HEIGHT;
        let color = self.palette.text;
        let patch = self.palette.background;
        let at = self.at(world);
        let Some(shaped) = shape(self.text, body, font_size, None, color, false, window) else {
            return;
        };
        let lines = &shaped.lines;
        // A label is one line: it is short and never wrapped.
        let Some(line) = lines.first() else {
            return;
        };
        let origin = point(at.x - line.width() / 2.0, at.y - line_height / 2.0);
        let area = Bounds {
            origin: point(origin.x - px(LABEL_PATCH), origin.y),
            size: size(line.width() + px(LABEL_PATCH * 2.0), line_height),
        };
        window.paint_quad(quad(area, RADIUS_S, patch, px(0.), transparent_black(), BorderStyle::default()));
        let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
    }

    /// The ports of the one selected card, of the card under the pointer and
    /// of the card a link being drawn would end at, which is marked. The port
    /// under the pointer, or the one the link would end at, is larger.
    fn ports(&self, doc: &CanvasDoc, window: &mut Window) {
        let zoom = self.camera.zoom;
        if let Some(node) = self.aim.as_ref().and_then(|(id, _)| doc.node(id)) {
            let ring = AIM_GAP / zoom;
            let quad = quad(
                self.area(node.rect().expand(ring)),
                RADIUS_M,
                transparent_black(),
                px(AIM_WIDTH),
                self.palette.accent,
                BorderStyle::default(),
            );
            window.paint_quad(quad);
        }
        let one = match self.selected.as_slice() {
            [id] => Some(id),
            _ => None,
        };
        let aimed = self.aim.as_ref().map(|(id, _)| id);
        let mut cards: Vec<&String> = Vec::new();
        for id in [one, self.hover_card.as_ref(), aimed].into_iter().flatten() {
            if !cards.contains(&id) {
                cards.push(id);
            }
        }
        for node in cards.into_iter().filter_map(|id| doc.node(id)) {
            let rect = node.rect();
            if !interact::has_ports(rect, zoom) {
                continue;
            }
            for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
                let hot = self.hot_port.as_ref().is_some_and(|(id, at)| *id == node.id && *at == side)
                    || self.aim.as_ref().is_some_and(|(id, at)| *id == node.id && *at == Some(side));
                let radius = px(if hot { interact::PORT_HOT } else { interact::PORT_RADIUS });
                let center = self.at(edge::port(rect, side));
                let area = Bounds {
                    origin: point(center.x - radius, center.y - radius),
                    size: size(radius * 2.0, radius * 2.0),
                };
                let quad = quad(area, radius, self.palette.accent, px(0.), transparent_black(), BorderStyle::default());
                window.paint_quad(quad);
            }
        }
    }

    /// The corners of the one selected node.
    fn selection(&self, doc: &CanvasDoc, window: &mut Window) {
        let [id] = self.selected.as_slice() else {
            return;
        };
        let Some(node) = doc.node(id) else {
            return;
        };
        let rect = node.rect();
        // Only the corners are marked; an edge is sized from the band beside
        // it, and the pointer over it shows the cursor of its direction.
        for corner in select::corners(rect, select::CORNER / self.camera.zoom) {
            let area = self.area(corner);
            let quad =
                quad(area, px(1.0), self.palette.background, px(1.0), self.palette.accent, BorderStyle::default());
            window.paint_quad(quad);
        }
    }

    /// The free line of a lasso, closed back to where it began.
    fn lasso(&self, points: &[Vec2], window: &mut Window) {
        let points: Vec<_> = points.iter().map(|point| self.at(*point)).collect();
        if points.len() < 2 {
            return;
        }
        let mut path = PathBuilder::stroke(px(1.0));
        path.add_polygon(&points, true);
        if let Ok(path) = path.build() {
            window.paint_path(path, self.palette.accent);
        }
    }

    /// The box a drag of the background is drawing.
    fn selecting(&self, window: &mut Window) {
        let Some(box_) = self.box_ else {
            return;
        };
        let fill = self.palette.accent.opacity(BOX_ALPHA);
        let quad = quad(self.area(box_), px(0.), fill, px(1.0), self.palette.accent, BorderStyle::default());
        window.paint_quad(quad);
    }

    /// The round handles at both ends of every selected link, and of the link
    /// under the pointer.
    fn link_handles(&self, doc: &CanvasDoc, window: &mut Window) {
        let mut shown = self.links.clone();
        if let Some(id) = self.hover.clone()
            && !shown.contains(&id)
        {
            shown.push(id);
        }
        // Half of `HANDLE_SIZE` in board units, so the circle keeps its 10 view
        // pixels at every zoom.
        let radius = interact::HANDLE_SIZE / 2.0 / self.camera.zoom;
        let around = Vec2::new(radius * 2.0, radius * 2.0);
        for id in shown {
            let Some(line) = links::line(doc, &id) else {
                continue;
            };
            for end in [line.start, line.end] {
                let area = self.area(Rect::from_center_size(end, around));
                let quad = quad(
                    area,
                    px(radius * self.camera.zoom),
                    self.palette.background,
                    px(2.0),
                    self.palette.accent,
                    BorderStyle::default(),
                );
                window.paint_quad(quad);
            }
        }
    }

    /// The lines a move or a size snapped to.
    fn guide(&self, window: &mut Window) {
        if self.guides.is_empty() {
            return;
        }
        let mut path = PathBuilder::stroke(px(1.0));
        for guide in &self.guides {
            let (from, to) = if guide.vertical {
                (Vec2::new(guide.at, guide.from), Vec2::new(guide.at, guide.to))
            } else {
                (Vec2::new(guide.from, guide.at), Vec2::new(guide.to, guide.at))
            };
            path.move_to(self.at(from));
            path.line_to(self.at(to));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, self.palette.accent);
        }
    }

    /// The edge that a connection drag is drawing.
    fn dragging(&mut self, window: &mut Window) {
        let Some((start, side, cursor)) = self.preview else {
            return;
        };
        let color = self.palette.accent;
        let curve = edge::curve(start, side, cursor, edge::opposite(side));
        #[cfg(test)]
        counted::add(&counted::DRAG_PATHS);
        let mut path = PathBuilder::stroke(px(EDGE_WIDTH));
        self.trace(&mut path, &curve);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
        self.arrow(curve.end, curve.end_direction(), ARROW_SIZE / self.camera.zoom, color, window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_board_is_fitted_into_the_viewport() {
        let mut doc = CanvasDoc::default();
        doc.add_text_node(Rect::from_origin_size(Vec2::new(-1000.0, -100.0), Vec2::new(2000.0, 200.0)), "wide");
        let viewport = Vec2::new(800.0, 600.0);

        let camera = fit(&doc, viewport);
        let visible = camera.visible_world(viewport);
        assert!(visible.contains(Vec2::new(-1000.0, -100.0)));
        assert!(visible.contains(Vec2::new(1000.0, 100.0)));
        assert!(visible.width() > 2000.0, "padding is left around the board");
        assert_eq!(camera.center, Vec2::ZERO);
    }

    #[test]
    fn an_empty_board_has_nothing_to_fit() {
        assert_eq!(fit(&CanvasDoc::default(), Vec2::new(800.0, 600.0)).zoom, Camera::default().zoom);
        assert_eq!(fit(&CanvasDoc::default(), Vec2::ZERO).center, Vec2::ZERO);
    }

    #[test]
    fn a_file_name_is_the_last_path_part_without_markdown() {
        assert_eq!(file_name("Notes/Ideas.md"), "Ideas");
        assert_eq!(file_name("Notes\\deep\\Plan.md"), "Plan");
        assert_eq!(file_name("README"), "README");
        assert_eq!(file_name(""), "");
    }

    #[test]
    fn front_matter_is_not_part_of_a_card_body() {
        let card_body = |text| card_body(text, Vec2::new(400.0, 300.0));
        assert_eq!(card_body("---\ntags: [a]\n---\n# Title\n"), "# Title\n");
        assert_eq!(card_body("---\r\ntags: a\r\n...\r\nbody"), "body");
        // A block that never closes is text of its own.
        assert_eq!(card_body("---\ntext"), "---\ntext");
        assert_eq!(card_body("no front matter"), "no front matter");
        assert_eq!(card_body("\n\n  start"), "start");
    }

    #[test]
    fn a_card_body_is_what_the_card_has_room_for() {
        let text = "é".repeat(50_000);
        // 6 lines of 36 letters.
        assert_eq!(card_body(&text, Vec2::new(100.0, 100.0)), "é".repeat(216));
        assert_eq!(card_body(&text, Vec2::new(2_000.0, 2_000.0)), text);
        assert_eq!(card_body("short text", Vec2::new(100.0, 100.0)), "short text");
    }

    /// A card of the given colour, for the tests of the theme colours.
    fn card_with(color: Option<&str>) -> Node {
        Node {
            id: "a".to_owned(),
            x: 0,
            y: 0,
            width: 100,
            height: 100,
            color: color.map(str::to_owned),
            kind: NodeType::Text,
            text: Some("hello".to_owned()),
            file: None,
            subpath: None,
            url: None,
            label: None,
            background: None,
            background_style: None,
            extra: Default::default(),
        }
    }

    #[test]
    fn a_card_takes_its_border_and_fill_from_the_theme() {
        for palette in [Theme::dark(), Theme::light()] {
            let plain = card_with(None);
            assert_eq!(
                border(&palette, &plain, false),
                palette.canvas_card_border,
                "a card without a colour has the plain border of the palette"
            );
            assert_eq!(fill(&palette, &plain), palette.background, "and the background as its fill");

            // A preset colour is the palette's, so it follows the theme.
            let preset = card_with(Some("1"));
            let color = palette.canvas_color(1).unwrap_or(palette.accent);
            assert_eq!(node_colour(&palette, &preset), Some(color), "preset 1 is the first colour of the palette");
            assert_eq!(border(&palette, &preset, false), color.opacity(BORDER_ALPHA));
            assert_eq!(fill(&palette, &preset), palette.background.blend(color.opacity(FILL_ALPHA)));

            // A hex colour is the one the document wrote.
            let red: Hsla = rgb(0xff_00_00).into();
            let hex = card_with(Some("#ff0000"));
            assert_eq!(node_colour(&palette, &hex), Some(red), "a hex colour is used as it is");
            assert_eq!(border(&palette, &hex, false), red.opacity(BORDER_ALPHA));
            assert_eq!(fill(&palette, &hex), palette.background.blend(red.opacity(FILL_ALPHA)));

            // The colour of the selection wins over the colour of the card.
            assert_eq!(border(&palette, &preset, true), palette.accent);
            assert_eq!(border(&palette, &plain, true), palette.accent);
        }
    }

    #[test]
    fn the_dot_grid_coarsens_as_the_camera_zooms_out() {
        let viewport = Vec2::new(800.0, 600.0);
        assert_eq!(dot_step(1.0, viewport), DOT_SPACING, "at zoom 1 dots are a plain {DOT_SPACING} board units apart");
        assert_eq!(dot_step(2.0, viewport), DOT_SPACING, "zooming in keeps that step");

        for zoom in [0.9, 0.5, 0.2, 0.1, Camera::MIN_ZOOM] {
            let step = dot_step(zoom, viewport);
            assert!(step * zoom >= DOT_GAP - 1e-3, "at zoom {zoom} dots are {} pixels apart", step * zoom);
            let doublings = step / DOT_SPACING;
            assert_eq!(doublings, doublings.floor(), "the step stays a multiple of {DOT_SPACING}");
            assert_eq!(doublings.log2().fract(), 0.0, "doubled as often as needed, so a power of two of it");
        }

        // A viewport that would hold more dots than one frame draws.
        let huge = Vec2::new(8000.0, 6000.0);
        let step = dot_step(1.0, huge);
        let dots = (huge.x / step).ceil() * (huge.y / step).ceil();
        assert!(dots <= MAX_DOTS, "{dots} dots is more than the {MAX_DOTS} a frame may draw");
    }

    #[test]
    fn a_node_shows_the_field_of_its_type() {
        let mut card = Node {
            id: "a".to_owned(),
            x: 0,
            y: 0,
            width: 100,
            height: 100,
            color: None,
            kind: NodeType::Text,
            text: Some("hello".to_owned()),
            file: None,
            subpath: None,
            url: None,
            label: None,
            background: None,
            background_style: None,
            extra: Default::default(),
        };
        assert_eq!(body(&card), "hello");
        card.kind = NodeType::File;
        card.file = Some("Notes/a.md".to_owned());
        assert_eq!(body(&card), "Notes/a.md");
        card.kind = NodeType::Link;
        card.url = Some("https://example.com".to_owned());
        assert_eq!(body(&card), "https://example.com");
        card.kind = NodeType::Group;
        card.label = Some("Reading".to_owned());
        assert_eq!(body(&card), "Reading");
        card.kind = NodeType::Text;
        card.text = None;
        card.label = None;
        assert_eq!(body(&card), "");
    }
}

/// What a frame painted, which is the only part of a frame a headless test can
/// read back. Per thread, as every test draws in its own.
#[cfg(test)]
pub(crate) mod counted {
    use std::cell::Cell;
    use std::thread::LocalKey;

    thread_local! {
        /// The curves a connection drag painted, emptied by every frame, so a
        /// test reads the last frame.
        pub(crate) static DRAG_PATHS: Cell<usize> = const { Cell::new(0) };
        /// The card bodies copied into the shape cache, which runs on.
        pub(crate) static COPIES: Cell<usize> = const { Cell::new(0) };
        /// The edges a frame drew, emptied by every frame, so a test reads the
        /// last frame.
        pub(crate) static EDGE_PATHS: Cell<usize> = const { Cell::new(0) };
    }

    /// Counts one more of `counter`.
    pub(crate) fn add(counter: &'static LocalKey<Cell<usize>>) {
        counter.set(counter.get() + 1);
    }
}

#[cfg(test)]
mod arrange_tests;
#[cfg(test)]
mod cards_tests;
#[cfg(test)]
mod controls_tests;
#[cfg(test)]
mod layer_tests;
#[cfg(test)]
mod links_tests;
#[cfg(test)]
mod ui_tests;
