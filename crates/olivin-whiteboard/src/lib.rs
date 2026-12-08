//! The whiteboard view: an infinite canvas showing a [`CanvasDoc`].
//!
//! Everything is drawn by hand into a gpui `canvas`: the cards, their text,
//! the edges and the selection. The view only redraws when something changed,
//! never every frame.

mod edge;
mod interact;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    App, BorderStyle, Bounds, ContentMask, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Path, PathBuilder, Pixels, Point, Rgba,
    ScrollWheelEvent, SharedString, TextAlign, TextRun, Window, WrappedLine, actions, canvas, div, point, prelude::*,
    px, quad, rgb, size, transparent_black,
};
use olivin_canvas::{CanvasDoc, End, History, Node, NodeType, Side};
use olivin_core::{Camera, Rect, Vec2};
use olivin_editor::Editor;
use olivin_ui::{Theme, theme, to_point, to_vec2};

use interact::Preview;

actions!(whiteboard, [Undo, Redo, DeleteSelection, EndEdit, FitBoard, FitSelection, SelectAll]);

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
/// Card corner radius, in view pixels at zoom 1.
const CORNER_RADIUS: f32 = 6.0;
/// Edge line width, in view pixels.
const EDGE_WIDTH: f32 = 1.5;
/// Arrowhead length, in view pixels.
const ARROW_SIZE: f32 = 11.0;
/// Free space left around the board when it is fitted into a new viewport.
const FIT_PADDING: f32 = 40.0;
/// How strongly a scroll wheel zooms, per pixel.
const ZOOM_PER_PIXEL: f32 = 0.0025;
/// Scroll deltas in lines are converted with this line height.
const SCROLL_LINE_HEIGHT: f32 = 20.0;
/// How much of a card colour shows through.
const TINT: f32 = 0.16;
/// Card colour left visible around the editor, in view pixels.
const EDIT_FRAME: f32 = 4.0;
/// Shaped texts kept for reuse; a small board fits many times over.
const MAX_SHAPES: usize = 512;
/// How much of a note a file card shows below its name, in bytes.
const TEXT_HEAD: usize = 2000;

pub enum WhiteboardEvent {
    /// The document was edited and should be saved.
    Changed,
    /// The user opened a file card; carries the vault path as written in the
    /// document.
    OpenFile(String),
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
    selected: Vec<String>,
    drag: Option<interact::Drag>,
    history: History,
    focus_handle: FocusHandle,
    /// The card whose text is being written, if any.
    edit: Option<Editing>,
}

/// An open edit: which text is being written where.
struct Editing {
    edit: interact::Edit,
    editor: Entity<Editor>,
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
    cx.bind_keys([
        KeyBinding::new("secondary-z", Undo, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-z", Redo, Some(CONTEXT)),
        KeyBinding::new("delete", DeleteSelection, Some(CONTEXT)),
        KeyBinding::new("backspace", DeleteSelection, Some(CONTEXT)),
        KeyBinding::new("escape", EndEdit, Some(CONTEXT)),
        KeyBinding::new("shift-1", FitBoard, Some(KEYS)),
        KeyBinding::new("shift-2", FitSelection, Some(KEYS)),
        KeyBinding::new("secondary-a", SelectAll, Some(KEYS)),
    ]);
}

impl WhiteboardView {
    pub fn new(doc: CanvasDoc, cx: &mut Context<Self>) -> Self {
        Self {
            doc,
            camera: Rc::new(Cell::new(None)),
            bounds: Rc::new(RefCell::new(Bounds::default())),
            text: Rc::new(RefCell::new(HashMap::new())),
            file_texts: Rc::new(RefCell::new(HashMap::new())),
            selected: Vec::new(),
            drag: None,
            history: History::new(),
            focus_handle: cx.focus_handle(),
            edit: None,
        }
    }

    /// The document as it is now, including edits.
    pub fn doc(&self) -> &CanvasDoc {
        &self.doc
    }

    /// Shows another document, as one opened from disk. The camera and the
    /// edits history belong to the other document and are dropped; nothing is
    /// reported as changed.
    pub fn set_doc(&mut self, doc: CanvasDoc, cx: &mut Context<Self>) {
        self.doc = doc;
        self.selected.clear();
        self.drag = None;
        self.edit = None;
        self.history = History::new();
        cx.notify();
    }

    /// Gives the file cards their text, by the path written in the document.
    /// A card whose path is not in `texts` shows its name alone.
    pub fn set_file_texts(&mut self, texts: HashMap<String, String>, cx: &mut Context<Self>) {
        *self.file_texts.borrow_mut() = texts;
        cx.notify();
    }

    /// Adds a file card in the middle of what the view shows, on top and
    /// selected, as one undo step.
    pub fn add_file_card(&mut self, file: String, cx: &mut Context<Self>) {
        let camera = self.camera();
        let viewport = self.viewport();
        interact::add_file_card(&mut self.doc, &mut self.selected, &mut self.history, camera, viewport, &file);
        cx.emit(WhiteboardEvent::Changed);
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
        self.edit = Some(Editing { edit, editor });
        cx.notify();
    }

    /// Ends the open edit, writing its text into the document. Does nothing
    /// when no edit is open.
    fn end_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.edit.take() else {
            return;
        };
        let text = editing.editor.read(cx).text().to_owned();
        let changed = interact::end_edit(&mut self.doc, &mut self.history, &editing.edit, &text);
        window.focus(&self.focus_handle);
        if changed {
            cx.emit(WhiteboardEvent::Changed);
        }
        cx.notify();
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        // A press in the box belongs to the editor; a press anywhere else
        // only ends the edit, and does nothing besides.
        if self.edit.is_some() {
            let origin = self.bounds.borrow().origin;
            let there = point(event.position.x - origin.x, event.position.y - origin.y);
            if !self.edit_area().is_some_and(|area| area.contains(&there)) {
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

        if event.click_count >= 2 {
            match self.doc.node_at(world) {
                Some(node) if node.kind == NodeType::File => {
                    if let Some(file) = node.file.clone() {
                        cx.emit(WhiteboardEvent::OpenFile(file));
                    }
                }
                Some(node) if node.kind == NodeType::Text => {
                    if let Some(edit) = interact::start_edit(&self.doc, world) {
                        self.begin_edit(edit, window, cx);
                    }
                    return;
                }
                Some(_) => {}
                None => {
                    let edit = interact::new_card(&mut self.doc, &mut self.selected, &mut self.history, world);
                    cx.emit(WhiteboardEvent::Changed);
                    self.begin_edit(edit, window, cx);
                    return;
                }
            }
        }

        let was = self.selected.clone();
        self.drag = interact::press(&mut self.doc, &mut self.selected, camera, viewport, view, event.modifiers.shift);
        if self.drag.is_some() || self.selected != was {
            cx.notify();
        }
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        let viewport = self.viewport();
        let view = self.view_at(event.position);
        let mut camera = self.camera();
        interact::pointer(&mut self.doc, &mut camera, viewport, &mut drag, view);
        self.camera.set(Some(camera));
        self.drag = Some(drag);
        cx.notify();
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        let preview = drag.preview().is_some();
        let viewport = self.viewport();
        let view = self.view_at(event.position);
        let mut camera = self.camera();
        let changed = interact::release(&mut self.doc, &mut self.history, &mut camera, viewport, drag, view);
        self.camera.set(Some(camera));
        if changed {
            cx.emit(WhiteboardEvent::Changed);
        }
        if changed || preview {
            cx.notify();
        }
    }

    fn on_scroll_wheel(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = to_vec2(event.delta.pixel_delta(px(SCROLL_LINE_HEIGHT)));
        if delta == Vec2::ZERO {
            return;
        }
        // The board moves under the card, so the edit ends first.
        self.end_edit(window, cx);
        let viewport = self.viewport();
        let mut camera = self.camera();
        if event.modifiers.secondary() {
            let anchor = self.view_at(event.position);
            camera.zoom_about(anchor, viewport, (delta.y * ZOOM_PER_PIXEL).exp());
        } else {
            camera.pan_by_view(-delta);
        }
        self.camera.set(Some(camera));
        cx.notify();
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if interact::undo(&mut self.doc, &mut self.history, &mut self.selected) {
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if interact::redo(&mut self.doc, &mut self.history, &mut self.selected) {
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    fn escape(&mut self, _: &EndEdit, window: &mut Window, cx: &mut Context<Self>) {
        self.end_edit(window, cx);
    }

    fn delete_selection(&mut self, _: &DeleteSelection, _: &mut Window, cx: &mut Context<Self>) {
        if interact::delete(&mut self.doc, &mut self.selected, &mut self.history) {
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    fn fit_board(&mut self, _: &FitBoard, _: &mut Window, cx: &mut Context<Self>) {
        self.camera.set(Some(fit(&self.doc, self.viewport())));
        cx.notify();
    }

    fn fit_selection(&mut self, _: &FitSelection, _: &mut Window, cx: &mut Context<Self>) {
        let Some(world) = interact::selection_bounds(&self.doc, &self.selected) else {
            return;
        };
        let mut camera = self.camera();
        camera.fit(world, self.viewport(), FIT_PADDING);
        self.camera.set(Some(camera));
        cx.notify();
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        if interact::select_all(&self.doc, &mut self.selected) {
            cx.notify();
        }
    }
}

impl Render for WhiteboardView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme(cx).clone();
        let background = palette.background;
        let accent = palette.accent;
        let store = self.bounds.clone();
        let camera = self.camera.clone();
        let text = self.text.clone();
        let file_texts = self.file_texts.clone();
        let preview = self.drag.as_ref().and_then(interact::Drag::preview);
        let doc = self.doc.clone();
        let selected = self.selected.clone();
        let editing = self.edit_area().and_then(|area| {
            let editing = self.edit.as_ref()?;
            let node = self.doc.node(&editing.edit.id)?;
            Some((area, editing.editor.clone(), fill(&palette, node)))
        });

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
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            // Released outside the view: the drag still has to end.
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll_wheel(cx.listener(Self::on_scroll_wheel))
            .child(
                canvas(
                    move |bounds, _, _| *store.borrow_mut() = bounds,
                    move |bounds, _, window, cx: &mut App| {
                        let viewport = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
                        let fitted = camera.get().unwrap_or_else(|| {
                            let fitted = fit(&doc, viewport);
                            camera.set(Some(fitted));
                            fitted
                        });
                        let mut cache = text.borrow_mut();
                        let file_texts = file_texts.borrow();
                        Board {
                            camera: fitted,
                            viewport,
                            origin: to_vec2(bounds.origin),
                            palette,
                            selected,
                            preview,
                            text: &mut cache,
                            texts: &file_texts,
                        }
                        .paint(&doc, window, cx);
                    },
                )
                .size_full(),
            )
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
                    .rounded(px(CORNER_RADIUS))
                    .overflow_hidden()
                    .child(editor)
            }))
    }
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

/// The name a file card shows: the last part of its path, without the `.md`.
fn file_name(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name)
}

/// What a file card shows below its name: the start of the note, without its
/// front matter, cut to `TEXT_HEAD` bytes.
fn card_body(text: &str) -> &str {
    head(without_front_matter(text).trim_start())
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

/// The first `TEXT_HEAD` bytes of `text`, cut on a character boundary.
fn head(text: &str) -> &str {
    if text.len() <= TEXT_HEAD {
        return text;
    }
    let mut end = TEXT_HEAD;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.get(..end).unwrap_or("")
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
/// fits.
fn shape<'a>(
    cache: &'a mut HashMap<String, Shaped>,
    body: &str,
    font_size: Pixels,
    wrap: Option<Pixels>,
    color: Hsla,
    bold: bool,
    window: &mut Window,
) -> &'a Shaped {
    // shortcut: drop the whole cache instead of tracking which entries are
    // still used, where a board has hundreds of long cards.
    if cache.len() > MAX_SHAPES {
        cache.clear();
    }
    let rgba = Rgba::from(color);
    let shaped =
        cache.entry(body.to_owned()).or_insert_with(|| Shaped::new(body, font_size, wrap, color, bold, 1, window));
    if shaped.font_size != font_size || shaped.wrap != wrap || shaped.color != rgba || shaped.bold != bold {
        shaped.reshaped(body, font_size, wrap, color, bold, window);
    }
    shaped
}

/// The background a node is painted with.
fn fill(palette: &Theme, node: &Node) -> Hsla {
    match node.color_rgb() {
        Some(hex) => palette.surface.blend(Hsla::from(rgb(hex)).opacity(TINT)),
        None if node.kind == NodeType::Group => palette.surface.opacity(0.4),
        None => palette.surface,
    }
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
    text: &'a mut HashMap<String, Shaped>,
    texts: &'a HashMap<String, String>,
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

impl Board<'_> {
    fn paint(&mut self, doc: &CanvasDoc, window: &mut Window, cx: &mut App) {
        self.edges(doc, window, cx);
        let visible = self.camera.visible_world(self.viewport);
        for node in &doc.nodes {
            if !visible.intersects(node.rect()) {
                continue;
            }
            let selected = self.selected.contains(&node.id);
            self.node(node, selected, window, cx);
        }
        self.selection(doc, window);
        self.dragging(window);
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
        for edge in &doc.edges {
            let Some((start, from_side, end, to_side)) = doc.edge_route(edge) else {
                continue;
            };
            let curve = edge::curve(start, from_side, end, to_side);
            let color = edge.color_rgb().map_or(self.palette.graph_edge, |hex| rgb(hex).into());

            // shortcut: one tessellated path per edge; batch by colour when a
            // board has hundreds.
            let mut path = PathBuilder::stroke(px(EDGE_WIDTH));
            path.move_to(self.at(curve.start));
            path.cubic_bezier_to(self.at(curve.end), self.at(curve.control_a), self.at(curve.control_b));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }

            if edge.start_end() == End::Arrow {
                self.arrow(curve.start, curve.start_direction(), size, color, window);
            }
            if edge.finish_end() == End::Arrow {
                self.arrow(curve.end, curve.end_direction(), size, color, window);
            }
            if let Some(label) = edge.label.clone() {
                self.label(&label, curve.middle(), window, cx);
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

    fn label(&mut self, body: &str, world: Vec2, window: &mut Window, cx: &mut App) {
        let zoom = self.camera.zoom;
        let font_size = px((LABEL_SIZE * zoom).max(MIN_FONT_SIZE));
        let line_height = font_size * LINE_HEIGHT;
        let color = self.palette.text_muted;
        let at = self.at(world);
        let lines = &shape(self.text, body, font_size, None, color, false, window).lines;
        // A label is one line: it is short and never wrapped.
        let Some(line) = lines.first() else {
            return;
        };
        let origin = point(at.x - line.width() / 2.0, at.y - line_height / 2.0);
        let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
    }

    fn node(&mut self, node: &Node, selected: bool, window: &mut Window, cx: &mut App) {
        let area = self.area(node.rect());
        let (width, border) = match (selected, node.color_rgb()) {
            (true, _) => (px(2.0), self.palette.accent),
            (false, Some(hex)) => (px(1.0), rgb(hex).into()),
            (false, None) => (px(1.0), self.palette.border),
        };
        let radius = px(CORNER_RADIUS * self.camera.zoom);
        window.paint_quad(quad(area, radius, fill(&self.palette, node), width, border, BorderStyle::default()));
        self.card_text(node, window, cx);
    }

    fn card_text(&mut self, node: &Node, window: &mut Window, cx: &mut App) {
        let zoom = self.camera.zoom;
        let padding = CARD_PADDING * zoom;
        let area = self.area(node.rect());
        let width = f32::from(area.size.width) - 2.0 * padding;
        let height = f32::from(area.size.height) - 2.0 * padding;
        if width < 1.0 || height < 1.0 {
            return;
        }
        let font_size = px((FONT_SIZE * zoom).max(MIN_FONT_SIZE));
        let wrap = Some(px(width));
        let inner = Bounds {
            origin: point(area.origin.x + px(padding), area.origin.y + px(padding)),
            size: size(px(width), px(height)),
        };
        let (text, muted) = (self.palette.text, self.palette.text_muted);
        let body = body(node);
        let mut top = inner.origin.y;
        match node.kind {
            NodeType::File => {
                // The texts live as long as the board, so the note outlives the
                // mutable use of the shape cache below.
                let texts = self.texts;
                let note = texts.get(body).map_or("", |text| card_body(text));
                top += self.block(
                    Paragraph { text: file_name(body), font_size, wrap: None, color: text, bold: true, inner },
                    top,
                    window,
                    cx,
                );
                self.block(
                    Paragraph { text: note, font_size, wrap, color: muted, bold: false, inner },
                    top,
                    window,
                    cx,
                );
            }
            NodeType::Group => {
                self.block(
                    Paragraph { text: body, font_size, wrap, color: muted, bold: false, inner },
                    top,
                    window,
                    cx,
                );
            }
            NodeType::Text | NodeType::Link => {
                self.block(Paragraph { text: body, font_size, wrap, color: text, bold: false, inner }, top, window, cx);
            }
        }
    }

    /// Shapes and paints one paragraph at `top`, and returns the height it
    /// took. What hangs below the card is clipped away.
    fn block(&mut self, paragraph: Paragraph<'_>, top: Pixels, window: &mut Window, cx: &mut App) -> Pixels {
        if paragraph.text.is_empty() {
            return px(0.0);
        }
        let line_height = paragraph.font_size * LINE_HEIGHT;
        let shaped = shape(
            self.text,
            paragraph.text,
            paragraph.font_size,
            paragraph.wrap,
            paragraph.color,
            paragraph.bold,
            window,
        );
        window.with_content_mask(Some(ContentMask { bounds: paragraph.inner }), |window| {
            let mut y = top;
            for line in &shaped.lines {
                // Failing to paint one line must not take the frame down.
                let _ = line.paint(point(paragraph.inner.origin.x, y), line_height, TextAlign::Left, None, window, cx);
                y += line_height;
            }
        });
        line_height * shaped.lines.len() as f32
    }

    /// The handle and the ports of the one selected node.
    fn selection(&self, doc: &CanvasDoc, window: &mut Window) {
        let [id] = self.selected.as_slice() else {
            return;
        };
        let Some(node) = doc.node(id) else {
            return;
        };
        let rect = node.rect();
        let radius = px(interact::PORT_RADIUS);
        for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
            let center = self.at(edge::port(rect, side));
            let area =
                Bounds { origin: point(center.x - radius, center.y - radius), size: size(radius * 2.0, radius * 2.0) };
            let quad = quad(area, radius, self.palette.accent, px(0.), transparent_black(), BorderStyle::default());
            window.paint_quad(quad);
        }
        let area = self.area(interact::handle(rect, interact::HANDLE_SIZE / self.camera.zoom));
        let quad = quad(area, px(2.0), self.palette.accent, px(0.), transparent_black(), BorderStyle::default());
        window.paint_quad(quad);
    }

    /// The edge that a connection drag is drawing.
    fn dragging(&mut self, window: &mut Window) {
        let Some((start, side, cursor)) = self.preview else {
            return;
        };
        let color = self.palette.accent;
        let curve = edge::curve(start, side, cursor, edge::opposite(side));
        let mut path = PathBuilder::stroke(px(EDGE_WIDTH));
        path.move_to(self.at(curve.start));
        path.cubic_bezier_to(self.at(curve.end), self.at(curve.control_a), self.at(curve.control_b));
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
        assert_eq!(card_body("---\ntags: [a]\n---\n# Title\n"), "# Title\n");
        assert_eq!(card_body("---\r\ntags: a\r\n...\r\nbody"), "body");
        // A block that never closes is text of its own.
        assert_eq!(card_body("---\ntext"), "---\ntext");
        assert_eq!(card_body("no front matter"), "no front matter");
        assert_eq!(card_body("\n\n  start"), "start");
    }

    #[test]
    fn a_card_body_is_cut_to_its_head_on_a_character_boundary() {
        // The two bytes of `é` straddle byte `TEXT_HEAD`.
        let mut text = "a".repeat(TEXT_HEAD - 1);
        text.push('é');
        text.push_str("and more");
        assert_eq!(card_body(&text), "a".repeat(TEXT_HEAD - 1));

        let short = "short text ".repeat(10);
        assert_eq!(card_body(&short), short);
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

#[cfg(test)]
mod ui_tests;
