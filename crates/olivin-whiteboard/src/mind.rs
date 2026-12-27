//! Mind maps in the view: the keys, the tool, the drop of a branch and the marks of folded branches.
//!
//! The tree and its layout are `olivin_canvas::mindmap`. `lib.rs` calls in at the places named here.

use std::collections::{HashMap, HashSet};

use gpui::{App, BorderStyle, Bounds, Context, SharedString, TextAlign, Window, point, px, quad, size};
use olivin_canvas::mindmap::{MIND_MAX_WIDTH, MIND_MIN};
use olivin_canvas::{CanvasDoc, NodeType, Shape};
use olivin_core::{Rect, Vec2};
use olivin_ui::FONT_UI_SMALL;

use crate::shapes::text_area;
use crate::{
    Board, CARD_PADDING, FONT_SIZE, LINE_HEIGHT, Tool, WhiteboardEvent, WhiteboardView, interact, node_colour, shape,
};

/// The diameter of a mark, in view pixels.
const MARK: f32 = 18.0;
/// From the side of a card to the middle of its mark, in view pixels.
const MARK_OFFSET: f32 = 20.0;
/// A second mark at the same side stands this much further out, in view pixels.
const MARK_STEP: f32 = 22.0;
/// A card lower than this shows no marks, in view pixels.
const MARK_MIN_HEIGHT: f32 = 24.0;
/// Room around a new card that the camera follows, in view pixels.
const FOLLOW_ROOM: f32 = 60.0;
/// The text of a root the tool makes.
const ROOT_TEXT: &str = "Central topic";

/// What a key asks of the mind map the selected card belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MindKey {
    /// `tab`: a card under this one, ready to be written.
    Child,
    /// `enter`: a card after this one under the same card.
    Sibling,
    Up,
    Down,
    Left,
    Right,
}

/// What the view remembers of mind maps between two events.
#[derive(Default)]
pub(crate) struct State {
    /// The card a key or a mark made, while its first text is written: it goes again when it stays empty.
    fresh: Option<String>,
}

/// A mark beside a card of a mind map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    /// "+": a card under this one.
    Add,
    /// "−": fold the cards under this one.
    Fold,
    /// The count of the hidden cards: show them again.
    Unfold(usize),
}

impl WhiteboardView {
    /// A key on the board while no text is written. `false`: not for a mind map, the board goes on.
    pub(crate) fn mind_key(&mut self, key: MindKey, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let [id] = self.selected.as_slice() else {
            return false;
        };
        let id = id.clone();
        let Some(node) = self.doc.node(&id) else {
            return false;
        };
        if !self.doc.in_mind_map(&id) {
            if key != MindKey::Child || node.kind != NodeType::Text {
                return false;
            }
            // A root and its first card are one step, and go together when that card stays empty.
            let before = self.doc.clone();
            self.make_root(&id, window);
            return self.add_mind_card(before, &id, None, window, cx);
        }
        match key {
            MindKey::Child => self.add_mind_card(self.doc.clone(), &id, None, window, cx),
            MindKey::Sibling => match self.doc.mind_parent(&id).map(str::to_owned) {
                Some(parent) => self.add_mind_card(self.doc.clone(), &parent, Some(&id), window, cx),
                None => self.add_mind_card(self.doc.clone(), &id, None, window, cx),
            },
            _ => {
                let Some(next) = neighbour(&self.doc, &id, key) else {
                    return false;
                };
                self.selected = vec![next];
                self.links.clear();
                cx.notify();
                true
            }
        }
    }

    /// `Child` or `Sibling` while the text of a card is written. `false`: the editor gets the key.
    pub(crate) fn mind_edit_key(&mut self, key: MindKey, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(editing) = self.edit.as_ref() else {
            return false;
        };
        let id = editing.edit.id.clone();
        if editing.editor.read(cx).suggestions_shown() || !self.doc.in_mind_map(&id) {
            return false;
        }
        match key {
            MindKey::Sibling => self.end_edit(window, cx),
            MindKey::Child => {
                self.end_edit(window, cx);
                // An empty new card is gone with the end of its writing.
                if self.doc.node(&id).is_some() {
                    self.add_mind_card(self.doc.clone(), &id, None, window, cx);
                }
            }
            _ => return false,
        }
        true
    }

    /// A press with the tool "Mind map": a root on the empty board, or a text card that becomes one.
    pub(crate) fn mind_press(&mut self, world: Vec2, window: &mut Window, cx: &mut Context<Self>) {
        self.set_tool(Tool::Select, cx);
        if self.locked() {
            return;
        }
        let before = self.doc.clone();
        match self.doc.node_at(world) {
            Some(node) if node.kind == NodeType::Text => {
                let id = node.id.clone();
                if !self.doc.in_mind_map(&id) {
                    self.make_root(&id, window);
                    self.history.record(&before);
                    cx.emit(WhiteboardEvent::Changed);
                }
                self.selected = vec![id];
                self.links.clear();
            }
            Some(_) => {}
            None => {
                let area = Rect::from_center_size(world, measure(ROOT_TEXT, Shape::Pill, None, window));
                let id = self.doc.add_text_node(area, ROOT_TEXT);
                self.doc.set_mind_root(&id, true);
                self.history.record(&before);
                self.selected = vec![id.clone()];
                self.links.clear();
                cx.emit(WhiteboardEvent::Changed);
                self.begin_edit(interact::Edit { id, before: ROOT_TEXT.to_owned() }, window, cx);
                if let Some(editing) = &self.edit {
                    editing.editor.update(cx, |editor, cx| editor.select_all(cx));
                }
            }
        }
        cx.notify();
    }

    /// A press with the tool "Select", before anything else gets it. `true`: a mark of a branch took it.
    pub(crate) fn mind_mark_press(&mut self, world: Vec2, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let camera = self.camera();
        let visible = camera.visible_world(self.viewport());
        let radius = MARK / 2.0 / camera.zoom;
        let marks = marks(&self.doc, &self.selected, self.hover_card.as_deref(), camera.zoom, false, visible);
        let Some((id, mark, _)) = marks.into_iter().find(|(_, _, middle)| (*middle - world).length() <= radius) else {
            return false;
        };
        match mark {
            Mark::Add => {
                self.add_mind_card(self.doc.clone(), &id, None, window, cx);
            }
            Mark::Fold | Mark::Unfold(_) => {
                let before = self.doc.clone();
                self.doc.fold_mind_card(&id, mark == Mark::Fold);
                self.doc.layout_mind_map(&id);
                if self.doc != before {
                    self.history.record(&before);
                    cx.emit(WhiteboardEvent::Changed);
                }
                let doc = &self.doc;
                self.selected.retain(|id| doc.node(id).is_some_and(|node| !node.hidden()));
                cx.notify();
            }
        }
        true
    }

    /// The text of the card `id` was written. The undo step is made already: what changes here belongs to it.
    pub(crate) fn mind_edited(&mut self, id: &str, window: &mut Window, _cx: &mut Context<Self>) {
        if self.mind.fresh.as_deref() == Some(id) {
            self.mind.fresh = None;
        }
        if !self.doc.in_mind_map(id) {
            return;
        }
        let Some(node) = self.doc.node(id) else {
            return;
        };
        let area = measure(node.text.as_deref().unwrap_or_default(), node.shape(), node.own_mind_width(), window);
        // A root grows around its middle, so the map does not move.
        let area = if node.is_mind_root() {
            Rect::from_center_size(node.rect().center(), area)
        } else {
            Rect::from_origin_size(node.rect().min, area)
        };
        self.doc.resize_node(id, area);
        self.doc.layout_mind_map(id);
    }

    /// The writing of the card `id` ended without a change: a new card that stayed empty goes, with its undo step.
    pub(crate) fn mind_unchanged(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.mind.fresh.as_deref() != Some(id) {
            return;
        }
        self.mind.fresh = None;
        let parent = self.doc.mind_parent(id).map(str::to_owned);
        if self.history.take_back(&mut self.doc) {
            self.selected = parent.into_iter().collect();
            self.links.clear();
            cx.emit(WhiteboardEvent::Changed);
            cx.notify();
        }
    }

    /// The cards `ids` were moved and let go at `world`. The undo step is made already, `before` is the board before
    /// the move. True when this changed the board further.
    pub(crate) fn mind_dropped(&mut self, ids: &[String], before: &CanvasDoc, world: Vec2) -> bool {
        let start = self.doc.clone();
        let moved: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let tops: Vec<String> = {
            let parents = self.doc.mind_parents();
            ids.iter()
                .filter(|id| parents.get(id.as_str()).is_none_or(|parent| !moved.contains(parent)))
                .cloned()
                .collect()
        };
        let [top] = tops.as_slice() else {
            // Several cards: they take their branches along, and their maps are put in order.
            let roots: HashSet<String> =
                tops.iter().filter(|id| self.doc.in_mind_map(id)).map(|id| self.doc.mind_root(id).to_owned()).collect();
            for root in roots {
                self.doc.layout_mind_map(&root);
            }
            return self.doc != start;
        };
        let in_map = self.doc.in_mind_map(top);
        let parent = self.doc.mind_parent(top).map(str::to_owned);
        if in_map && parent.is_none() {
            // A root moves the whole map.
            return false;
        }
        let target = self
            .doc
            .nodes
            .iter()
            .rev()
            .find(|node| {
                !node.hidden()
                    && node.kind != NodeType::Group
                    && !moved.contains(node.id.as_str())
                    && node.rect().contains(world)
            })
            .map(|node| node.id.clone());
        let plain = self.doc.node(top).is_some_and(|node| node.kind == NodeType::Text);
        if let Some(target) = target
            && self.doc.in_mind_map(&target)
            && (in_map || plain)
        {
            let old = in_map.then(|| self.doc.mind_root(top).to_owned());
            if self.doc.move_mind_card(top, &target, None) {
                self.doc.layout_mind_map(&target);
                if let Some(old) = old {
                    self.doc.layout_mind_map(&old);
                }
                return true;
            }
        }
        let Some(parent) = parent else {
            return false;
        };
        let root = self.doc.mind_root(top).to_owned();
        let left = |doc: &CanvasDoc| {
            let middle = |id: &str| doc.node(id).map_or(0.0, |node| node.rect().center().x);
            middle(top) < middle(&root)
        };
        let now_left = left(&self.doc);
        if left(before) != now_left {
            // At the other side of the root it hangs under the root there.
            if parent != root {
                self.doc.move_mind_card(top, &root, None);
            }
        } else if !between_brothers(&self.doc, top, &parent, now_left) {
            // Anywhere else it goes back into order.
            for node in &mut self.doc.nodes {
                if moved.contains(node.id.as_str())
                    && let Some(old) = before.node(&node.id)
                {
                    (node.x, node.y) = (old.x, old.y);
                }
            }
        }
        self.doc.layout_mind_map(&root);
        self.doc != start
    }

    /// Cards were removed; the undo step is made already.
    pub(crate) fn mind_removed(&mut self) {
        self.mind.fresh = None;
        // shortcut: every map of the board is put in order, which changes nothing in a map in order; track the maps a
        // removal touched when a board holds maps from another app that are not.
        let roots: Vec<String> = {
            let parents = self.doc.mind_parents();
            let mut roots: Vec<&str> = parents.values().copied().filter(|card| !parents.contains_key(card)).collect();
            roots.sort_unstable();
            roots.dedup();
            roots.into_iter().map(str::to_owned).collect()
        };
        for root in roots {
            self.doc.layout_mind_map(&root);
        }
    }

    /// Makes a text card the root of a mind map, with room for its text between the round ends.
    fn make_root(&mut self, id: &str, window: &mut Window) {
        self.doc.set_mind_root(id, true);
        let Some(node) = self.doc.node(id) else { return };
        let (rect, needed) = (
            node.rect(),
            measure(node.text.as_deref().unwrap_or_default(), node.shape(), node.own_mind_width(), window),
        );
        let size = Vec2::new(rect.width().max(needed.x), rect.height().max(needed.y));
        self.doc.resize_node(id, Rect::from_center_size(rect.center(), size));
    }

    /// Moves the camera just as far as the card `id` needs to be seen with some room around it.
    fn follow(&mut self, id: &str) {
        let Some(node) = self.doc.node(id) else { return };
        let mut camera = self.camera();
        let seen = camera.visible_world(self.viewport());
        let card = node.rect().expand(FOLLOW_ROOM / camera.zoom);
        let need = |min: f32, max: f32, from: f32, to: f32| if min < from { min - from } else { (max - to).max(0.0) };
        let delta = Vec2::new(
            need(card.min.x, card.max.x, seen.min.x, seen.max.x),
            need(card.min.y, card.max.y, seen.min.y, seen.max.y),
        );
        if delta != Vec2::ZERO {
            camera.center += delta;
            self.camera.set(Some(camera));
        }
    }

    /// A new empty card under `parent`, after `after` or as the last one, selected and written at once; one undo
    /// step from `before`. False when there is no such card.
    fn add_mind_card(
        &mut self,
        before: CanvasDoc,
        parent: &str,
        after: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(id) = self.doc.add_mind_child(parent, after, "") else {
            return false;
        };
        self.doc.layout_mind_map(&id);
        self.follow(&id);
        self.history.record(&before);
        self.selected = vec![id.clone()];
        self.links.clear();
        self.mind.fresh = Some(id.clone());
        cx.emit(WhiteboardEvent::Changed);
        self.begin_edit(interact::Edit { id, before: String::new() }, window, cx);
        true
    }
}

/// Adds the branches under the cards `ids`: they move and go with them.
pub(crate) fn with_branches(doc: &CanvasDoc, ids: &mut Vec<String>) {
    let parents = doc.mind_parents();
    if parents.is_empty() {
        return;
    }
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for (&child, &parent) in &parents {
        children.entry(parent).or_default().push(child);
    }
    let mut seen: HashSet<String> = ids.iter().cloned().collect();
    let mut stack = ids.clone();
    while let Some(id) = stack.pop() {
        for child in children.get(id.as_str()).into_iter().flatten() {
            if seen.insert((*child).to_owned()) {
                ids.push((*child).to_owned());
                stack.push((*child).to_owned());
            }
        }
    }
}

/// The card an arrow key goes to from `id`: the card above or below at the same side, the parent, the first child.
fn neighbour(doc: &CanvasDoc, id: &str, key: MindKey) -> Option<String> {
    let middle = |id: &str| doc.node(id).map_or(Vec2::ZERO, |node| node.rect().center());
    let root = doc.mind_root(id);
    let left = |id: &str| id != root && middle(id).x < middle(root).x;
    let children = |side: bool| {
        if doc.mind_folded(id) {
            return None;
        }
        doc.mind_children(id).into_iter().find(|&child| left(child) == side)
    };
    let next = match key {
        MindKey::Up | MindKey::Down => {
            let parent = doc.mind_parent(id)?;
            let brothers: Vec<&str> =
                doc.mind_children(parent).into_iter().filter(|&brother| left(brother) == left(id)).collect();
            let at = brothers.iter().position(|brother| *brother == id)?;
            let at = if key == MindKey::Up { at.checked_sub(1)? } else { at + 1 };
            brothers.get(at).copied()
        }
        MindKey::Left if id == root => children(true),
        MindKey::Right if id == root => children(false),
        MindKey::Left if left(id) => children(true),
        MindKey::Right if !left(id) => children(false),
        MindKey::Left | MindKey::Right => doc.mind_parent(id),
        MindKey::Child | MindKey::Sibling => None,
    };
    next.map(str::to_owned)
}

/// The middle of the moved card `id` stands between its brothers at its side, in their column.
fn between_brothers(doc: &CanvasDoc, id: &str, parent: &str, left: bool) -> bool {
    let Some(card) = doc.node(id).map(|node| node.rect()) else {
        return false;
    };
    let root = doc.mind_root(id);
    let root_x = doc.node(root).map_or(0.0, |node| node.rect().center().x);
    let column = doc
        .mind_children(parent)
        .into_iter()
        .filter(|brother| *brother != id)
        .filter_map(|brother| doc.node(brother).map(|node| node.rect()))
        .filter(|rect| parent != root || (rect.center().x < root_x) == left)
        .reduce(Rect::union);
    column.is_some_and(|column| {
        let middle = card.center();
        middle.y > column.min.y && middle.y < column.max.y && card.max.x > column.min.x && card.min.x < column.max.x
    })
}

/// The size of a card of a mind map for `text`: as the board paints it at zoom 1, with its padding, at least
/// `MIND_MIN`; larger where `shape` leaves less room for the text. The text wraps at `MIND_MAX_WIDTH`, or in the
/// `width` the user gave the card.
fn measure(text: &str, shape: Shape, width: Option<f32>, window: &mut Window) -> Vec2 {
    // What the text needs with its padding when it wraps in a room of this width.
    let needed = |room: f32| {
        let font_size = px(FONT_SIZE);
        let wrap = px((room - 2.0 * CARD_PADDING).max(1.0));
        let run = window.text_style().to_run(text.len());
        let lines = window
            .text_system()
            .shape_text(SharedString::from(text.to_owned()), font_size, &[run], Some(wrap), None)
            .map(|lines| lines.to_vec())
            .unwrap_or_default();
        let line_height = font_size * LINE_HEIGHT;
        let (width, height) = lines.iter().fold((0.0_f32, 0.0_f32), |(width, height), line| {
            let extent = line.size(line_height);
            (width.max(f32::from(extent.width)), height + f32::from(extent.height))
        });
        Vec2::new((width + 2.0 * CARD_PADDING).ceil(), (height + 2.0 * CARD_PADDING).ceil().max(MIND_MIN.y))
    };
    let area = |size: Vec2| text_area(shape, Rect::from_origin_size(Vec2::ZERO, size), 1.0).size();
    if let Some(width) = width {
        // Only the height follows the text. A pill has less width for it the higher it is.
        let mut size = Vec2::new(width, MIND_MIN.y);
        for _ in 0..12 {
            let room = area(size);
            let missing = needed(room.x).y - room.y;
            if missing <= 0.0 {
                break;
            }
            size.y += missing;
        }
        return Vec2::new(width, size.y.ceil());
    }
    let mut room = needed(MIND_MAX_WIDTH);
    room.x = room.x.clamp(MIND_MIN.x, MIND_MAX_WIDTH);
    // Every step adds what is missing; a diamond, which gives half of it as room, is there within a unit in 12.
    let mut size = room;
    for _ in 0..12 {
        let missing = room - area(size);
        if missing.x <= 0.0 && missing.y <= 0.0 {
            break;
        }
        size += Vec2::new(missing.x.max(0.0), missing.y.max(0.0));
    }
    Vec2::new(size.x.ceil(), size.y.ceil())
}

/// The marks over the cards in `visible`, and their middles in board units: "+" on the one selected card, "−" on the
/// card under the pointer with cards under it, the count on every folded card. Painting and pressing both ask here,
/// so what is seen is what is hit. A read-only board shows only the counts.
pub(crate) fn marks(
    doc: &CanvasDoc,
    selected: &[String],
    hover: Option<&str>,
    zoom: f32,
    locked: bool,
    visible: Rect,
) -> Vec<(String, Mark, Vec2)> {
    let selected = match selected {
        [id] if !locked => Some(id.as_str()),
        _ => None,
    };
    let hover = hover.filter(|_| !locked);
    let mut marks = Vec::new();
    for node in &doc.nodes {
        let id = node.id.as_str();
        let (add, folded) = (selected == Some(id), node.mind_folded());
        if !(add || folded || hover == Some(id))
            || node.hidden()
            || (node.height as f32) * zoom < MARK_MIN_HEIGHT
            || !visible.intersects(node.rect().expand(MARK_OFFSET * 3.0 / zoom))
            || !doc.in_mind_map(id)
        {
            continue;
        }
        let rect = node.rect();
        let root = doc.mind_root(id);
        let left = root != id && doc.node(root).is_some_and(|root| rect.center().x < root.rect().center().x);
        let (side, out) = if left { (rect.min.x, -1.0) } else { (rect.max.x, 1.0) };
        let mut offset = MARK_OFFSET;
        let mut push = |mark: Mark, offset: f32| {
            marks.push((id.to_owned(), mark, Vec2::new(side + out * offset / zoom, rect.center().y)));
        };
        let hidden = if folded || hover == Some(id) { doc.mind_branch(id).len() } else { 0 };
        if hidden > 0 {
            push(if folded { Mark::Unfold(hidden) } else { Mark::Fold }, offset);
            offset += MARK_STEP;
        }
        if add {
            push(Mark::Add, offset);
        }
    }
    marks
}

impl Board<'_> {
    /// The marks of the branches, over the cards.
    pub(crate) fn mind_marks(&mut self, doc: &CanvasDoc, window: &mut Window, cx: &mut App) {
        let visible = self.camera.visible_world(self.viewport);
        let hover = self.hover_card.clone();
        let marks = marks(doc, &self.selected, hover.as_deref(), self.camera.zoom, self.locked, visible);
        let radius = px(MARK / 2.0);
        let font_size = FONT_UI_SMALL;
        let line_height = font_size * LINE_HEIGHT;
        for (id, mark, middle) in marks {
            let Some(node) = doc.node(&id) else {
                continue;
            };
            let color = node_colour(&self.palette, node).unwrap_or(self.palette.text_muted);
            let center = self.at(middle);
            let area =
                Bounds { origin: point(center.x - radius, center.y - radius), size: size(radius * 2.0, radius * 2.0) };
            window.paint_quad(quad(area, radius, self.palette.background, px(1.0), color, BorderStyle::default()));
            let sign = match mark {
                Mark::Add => "+".to_owned(),
                Mark::Fold => "\u{2212}".to_owned(),
                Mark::Unfold(count) => count.to_string(),
            };
            let Some(line) =
                shape(self.text, &sign, font_size, None, color, false, window).and_then(|shaped| shaped.lines.first())
            else {
                continue;
            };
            let origin = point(center.x - line.width() / 2.0, center.y - line_height / 2.0);
            let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
        }
    }
}
