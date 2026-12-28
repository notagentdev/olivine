//! What a request made from the board reads, and where the answer it brings goes: the text of the selected card, or of
//! every text card when the whole board is asked for, and a confirmed answer as a new card beside the one it came from.
//! Only text is read: no note is opened, no address is fetched, no picture is decoded, and nothing reaches the board
//! but the answer the user agreed to.

use gpui::Context;
use olivin_canvas::{Node, NodeType};
use olivin_core::{Rect, Vec2};

use crate::WhiteboardView;
use crate::interact::NEW_CARD;

/// The most cards one request reads.
const MAX_CARDS: usize = 24;

/// The most characters one request reads from all of its cards together.
const MAX_CHARS: usize = 6000;

/// The most a single card adds to a request.
const MAX_CARD: usize = 800;

/// The gap left between a card and the answer added beside it.
const GAP: f32 = 16.0;

/// How many places are tried before an answer goes right of the board.
const PLACES: usize = 32;

/// The places tried stand in this many columns.
const COLUMNS: usize = 4;

/// What a request from the board reads: the text cards it is about, by id, in board order.
///
/// A context is a snapshot: the board and the selection it was taken from are checked again before an answer is
/// written, so an answer about text that has changed since is never added.
#[derive(Clone, Debug, PartialEq)]
pub struct CanvasContext {
    /// The card the request is about, or `None` when it reads the whole board.
    node: Option<String>,
    cards: Vec<(String, String)>,
}

impl CanvasContext {
    /// The card the request is about, or `None` when it reads the whole board.
    pub fn node(&self) -> Option<&str> {
        self.node.as_deref()
    }

    /// The cards the request reads, by id, with the text each one gave, in board order.
    pub fn cards(&self) -> &[(String, String)] {
        &self.cards
    }

    /// How many cards the request reads.
    pub fn card_count(&self) -> usize {
        self.cards.len()
    }

    /// The text of the cards, one after the other, as the request reads it.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for (_, card) in &self.cards {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(card);
        }
        text
    }
}

impl WhiteboardView {
    /// The text of the one selected card, or of every text card of the board when `whole` is set.
    ///
    /// `None` when that would read nothing: no card selected, no text in it, or an empty board. Files, addresses and
    /// pictures are not part of a request, whatever a card shows.
    pub fn canvas_context(&self, whole: bool) -> Option<CanvasContext> {
        let node = if whole {
            None
        } else {
            let selected = self.selected.as_slice();
            let [only] = selected else { return None };
            Some(only.clone())
        };
        let cards = self.canvas_read(node.as_deref());
        if cards.is_empty() {
            return None;
        }
        Some(CanvasContext { node, cards })
    }

    /// Whether the board or the selection changed since `context` was taken.
    pub fn canvas_context_stale(&self, context: &CanvasContext) -> bool {
        if let Some(node) = context.node.as_deref() {
            let selected = self.selected.as_slice();
            if selected.len() != 1 || selected.first().map(String::as_str) != Some(node) {
                return true;
            }
        }
        self.canvas_read(context.node.as_deref()) != context.cards
    }

    /// Adds `answer` as a text card beside the card the request read, or in free space when it read the whole board,
    /// as one undo step that tells the host. Returns the id of the new card.
    ///
    /// `None`, and the board untouched, when the answer is empty, the board may not change, an edit is open, or the
    /// board or the selection changed since `context` was taken.
    pub fn canvas_apply(&mut self, context: &CanvasContext, answer: &str, cx: &mut Context<Self>) -> Option<String> {
        let text = answer.trim();
        if text.is_empty() || self.locked() || self.drag.is_some() || self.edit.is_some() {
            return None;
        }
        if self.canvas_context_stale(context) {
            return None;
        }
        let from = context.node.as_deref().and_then(|id| self.doc.node(id)).map(Node::rect);
        let rect = self.free_place(from, NEW_CARD);
        let before = self.doc.clone();
        let id = self.doc.add_text_node(rect, text);
        self.selected = vec![id.clone()];
        self.links.clear();
        self.changed(before, cx);
        Some(id)
    }

    /// The text cards `node` reads, or every text card when it is `None`, bounded.
    fn canvas_read(&self, node: Option<&str>) -> Vec<(String, String)> {
        let mut cards = Vec::new();
        let mut used = 0;
        for candidate in &self.doc.nodes {
            if candidate.kind != NodeType::Text {
                continue;
            }
            if node.is_some_and(|id| candidate.id.as_str() != id) {
                continue;
            }
            let Some(text) = candidate.text.as_deref().map(str::trim) else { continue };
            if text.is_empty() {
                continue;
            }
            let text = bounded(text, MAX_CARD);
            let length = text.chars().count();
            if used + length > MAX_CHARS {
                break;
            }
            used += length;
            cards.push((candidate.id.clone(), text));
            if cards.len() >= MAX_CARDS {
                break;
            }
        }
        cards
    }

    /// A place for a new card of `size`: right of `from`, else the first free place of a grid right of the board.
    fn free_place(&self, from: Option<Rect>, size: Vec2) -> Rect {
        let origin = match from.or_else(|| self.board_rect()) {
            Some(rect) => Vec2::new(rect.max.x + GAP, rect.min.y),
            None => Vec2::ZERO,
        };
        for slot in 0..PLACES {
            let column = (slot % COLUMNS) as f32;
            let row = (slot / COLUMNS) as f32;
            let rect = Rect::from_origin_size(
                Vec2::new(origin.x + column * (size.x + GAP), origin.y + row * (size.y + GAP)),
                size,
            );
            if self.touches_nothing(rect) {
                return rect;
            }
        }
        let right = self.board_rect().map_or(origin.x, |rect| rect.max.x) + GAP;
        Rect::from_origin_size(Vec2::new(right, origin.y), size)
    }

    /// The area every card of the board covers.
    fn board_rect(&self) -> Option<Rect> {
        self.doc.nodes.iter().map(Node::rect).reduce(Rect::union)
    }

    /// Whether `rect` covers none of the cards. A group is a frame around cards, so a card may go in one.
    fn touches_nothing(&self, rect: Rect) -> bool {
        self.doc.nodes.iter().filter(|node| node.kind != NodeType::Group).all(|node| !node.rect().intersects(rect))
    }
}

/// `text` cut to `limit` characters, and to whole words when the cut would split one.
fn bounded(text: &str, limit: usize) -> String {
    let kept: String = text.chars().take(limit).collect();
    if text.chars().count() <= limit {
        return kept;
    }
    let whole = kept.trim_end_matches(|ch: char| !ch.is_whitespace());
    if whole.trim().is_empty() { kept } else { whole.trim_end().to_owned() }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use olivin_canvas::CanvasDoc;

    use super::*;
    use crate::ui_tests::*;

    const NOTE: &str = "Note.md";

    /// A text card of the usual size, at a place of the test's choosing.
    fn text_card(id: &str, at: Vec2, text: &str) -> Node {
        card(id, Rect::from_origin_size(at, Vec2::new(200.0, 100.0)), text)
    }

    /// A board of two text cards with a file card below the first of them, drawn and fitted.
    fn two_cards(cx: &mut TestAppContext) -> (Entity<WhiteboardView>, &mut VisualTestContext) {
        let mut doc = CanvasDoc::default();
        doc.nodes.push(text_card("one", Vec2::new(40.0, 40.0), "first card"));
        doc.nodes.push(text_card("two", Vec2::new(300.0, 200.0), "second card"));
        doc.nodes.push(file_card(
            "note",
            Rect::from_origin_size(Vec2::new(40.0, 200.0), Vec2::new(200.0, 100.0)),
            NOTE,
        ));
        let (view, cx) = open(doc, cx);
        place(&view, cx, camera());
        (view, cx)
    }

    /// The context of the card `one`, which is selected by a click on it.
    fn selected_context(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext) -> CanvasContext {
        view.read_with(cx, |view, _| view.canvas_context(false)).expect("the selected card is a context")
    }

    #[gpui::test]
    fn the_selected_card_is_the_context(cx: &mut TestAppContext) {
        let (view, cx) = two_cards(cx);

        assert_eq!(view.read_with(cx, |view, _| view.canvas_context(false)), None, "no card is selected yet");

        click(&view, cx, at(camera(), Vec2::new(140.0, 90.0)));
        let context = selected_context(&view, cx);
        assert_eq!(context.node(), Some("one"));
        assert_eq!(context.card_count(), 1);
        assert_eq!(context.cards().first().map(|(id, text)| (id.as_str(), text.as_str())), Some(("one", "first card")));
        assert_eq!(context.text(), "first card");
    }

    #[gpui::test]
    fn the_whole_board_is_read_when_it_is_asked_for(cx: &mut TestAppContext) {
        let (view, cx) = two_cards(cx);

        // A request for the whole board is about no one card, so none has to be selected for it.
        let context = view.read_with(cx, |view, _| view.canvas_context(true)).expect("the board is a context");

        assert_eq!(context.node(), None, "a request for the whole board is about no one card");
        assert_eq!(context.card_count(), 2);
        assert_eq!(context.text(), "first card\n\nsecond card");
        assert!(!context.text().contains(NOTE), "the file of a card is not read");
    }

    #[gpui::test]
    fn a_card_without_text_is_no_context(cx: &mut TestAppContext) {
        let mut doc = CanvasDoc::default();
        doc.nodes.push(text_card("empty", Vec2::new(40.0, 40.0), ""));
        let (view, cx) = open(doc, cx);
        place(&view, cx, camera());

        assert_eq!(view.read_with(cx, |view, _| view.canvas_context(true)), None, "an empty board reads nothing");

        click(&view, cx, at(camera(), Vec2::new(140.0, 90.0)));
        assert_eq!(view.read_with(cx, |view, _| view.canvas_context(false)), None);
        assert_eq!(view.read_with(cx, |view, _| view.canvas_context(true)), None);
    }

    #[gpui::test]
    fn a_request_reads_a_bounded_amount_of_text(cx: &mut TestAppContext) {
        let long = "word ".repeat(2000);
        let mut doc = CanvasDoc::default();
        for index in 0..10 {
            doc.nodes.push(text_card(&format!("card {index}"), Vec2::new(index as f32 * 300.0, 40.0), &long));
        }
        let (view, cx) = open(doc, cx);
        place(&view, cx, camera());

        let context = view.read_with(cx, |view, _| view.canvas_context(true)).expect("a context");

        assert!(context.card_count() < 10, "not every card of a long board is read");
        assert!(context.card_count() <= MAX_CARDS);
        assert!(context.text().chars().count() <= MAX_CHARS, "a board reads no more than it may");
        let (_, text) = context.cards().first().expect("the first card that was read");
        assert!(text.chars().count() <= MAX_CARD, "one card adds no more than it may");
        assert!(text.ends_with("word"), "the cut keeps whole words");
    }

    #[gpui::test]
    fn the_answer_becomes_a_card_beside_its_own(cx: &mut TestAppContext) {
        let (view, cx) = two_cards(cx);
        click(&view, cx, at(camera(), Vec2::new(140.0, 90.0)));
        let context = selected_context(&view, cx);
        let events = events(&view, cx);
        let before = board_of(&view, cx);

        let answer = "The answer\nwith a second line";
        let id =
            view.update(cx, |view, cx| view.canvas_apply(&context, answer, cx)).expect("the answer becomes a card");

        let doc = board_of(&view, cx);
        assert_eq!(doc.nodes.len(), 4, "no card is lost");
        assert_eq!(doc.node(&id).and_then(|node| node.text.clone()), Some(answer.to_owned()));
        assert_eq!(
            doc.node("one").and_then(|node| node.text.clone()),
            Some("first card".to_owned()),
            "the card it came from is as it was"
        );
        let placed = doc.node(&id).map(Node::rect).expect("the new card");
        assert_eq!(placed.min, Vec2::new(256.0, 40.0), "right of its own card, with a gap");
        for other in &doc.nodes {
            if other.id != id {
                assert!(!placed.intersects(other.rect()), "the answer covers no card");
            }
        }
        assert_eq!(selected(&view, cx), vec![id.clone()], "the answer is the selection");
        assert_eq!(events.borrow().clone(), vec!["changed".to_owned()], "one change is reported");
        assert_eq!(steps(&view, cx), (true, false), "as one step of undo");

        keys(&view, cx, "secondary-z");
        assert_eq!(board_of(&view, cx), before, "one undo takes the answer away again");
    }

    #[gpui::test]
    fn an_answer_to_the_whole_board_goes_to_free_space(cx: &mut TestAppContext) {
        let (view, cx) = two_cards(cx);
        let context = view.read_with(cx, |view, _| view.canvas_context(true)).expect("the board is a context");
        let events = events(&view, cx);

        let id = view
            .update(cx, |view, cx| view.canvas_apply(&context, "an answer", cx))
            .expect("the answer becomes a card");

        let doc = board_of(&view, cx);
        let placed = doc.node(&id).map(Node::rect).expect("the new card");
        for other in &doc.nodes {
            if other.id != id {
                assert!(!placed.intersects(other.rect()), "the answer covers no card");
            }
        }
        assert!(placed.min.x >= 500.0, "and stands right of the board, not over it");
        assert_eq!(events.borrow().clone(), vec!["changed".to_owned()]);
    }

    #[gpui::test]
    fn an_empty_answer_is_no_card(cx: &mut TestAppContext) {
        let (view, cx) = two_cards(cx);
        click(&view, cx, at(camera(), Vec2::new(140.0, 90.0)));
        let context = selected_context(&view, cx);
        let before = board_of(&view, cx);

        let id = view.update(cx, |view, cx| view.canvas_apply(&context, " \n ", cx));

        assert_eq!(id, None);
        assert_eq!(board_of(&view, cx), before, "the board is untouched");
    }

    #[gpui::test]
    fn a_card_that_changed_makes_the_context_stale(cx: &mut TestAppContext) {
        let (view, cx) = two_cards(cx);
        click(&view, cx, at(camera(), Vec2::new(140.0, 90.0)));
        let context = selected_context(&view, cx);
        let before = board_of(&view, cx);

        double_click(&view, cx, at(camera(), Vec2::new(140.0, 90.0)));
        cx.simulate_input(" more");
        paint(&view, cx);
        keys(&view, cx, "escape");

        assert!(view.read_with(cx, |view, _| view.canvas_context_stale(&context)), "the text is not the one it read");
        assert_eq!(view.update(cx, |view, cx| view.canvas_apply(&context, "an answer", cx)), None);
        assert_eq!(board_of(&view, cx).nodes.len(), before.nodes.len(), "no answer about old text is added");
    }

    #[gpui::test]
    fn another_selection_makes_the_context_stale(cx: &mut TestAppContext) {
        let (view, cx) = two_cards(cx);
        click(&view, cx, at(camera(), Vec2::new(140.0, 90.0)));
        let context = selected_context(&view, cx);

        click(&view, cx, at(camera(), Vec2::new(400.0, 250.0)));

        assert_eq!(selected(&view, cx), vec!["two".to_owned()]);
        assert!(
            view.read_with(cx, |view, _| view.canvas_context_stale(&context)),
            "it is about the card selected before"
        );
        assert_eq!(view.update(cx, |view, cx| view.canvas_apply(&context, "an answer", cx)), None);
        assert_eq!(board_of(&view, cx).nodes.len(), 3, "nothing was added");
    }

    #[gpui::test]
    fn a_card_added_meanwhile_makes_the_context_stale(cx: &mut TestAppContext) {
        let (view, cx) = two_cards(cx);
        let context = view.read_with(cx, |view, _| view.canvas_context(true)).expect("the board is a context");

        view.update(cx, |view, cx| {
            view.selected = vec!["one".to_owned()];
            view.paste_at(Vec2::new(600.0, 300.0), "a card of my own", cx);
        });

        assert!(
            view.read_with(cx, |view, _| view.canvas_context_stale(&context)),
            "the board has a card it did not read"
        );
        assert_eq!(view.update(cx, |view, cx| view.canvas_apply(&context, "an answer", cx)), None);
        assert_eq!(board_of(&view, cx).nodes.len(), 4, "nothing was added");
    }
}
