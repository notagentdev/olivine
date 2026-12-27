//! Mind maps on a board: which cards are a tree, and where the tree puts them. No text is measured here.
//!
//! A branch is an ordinary link with a mark in `extra`, so another app shows the same picture. A link without the mark
//! is no part of the tree, however it runs. The order of brothers is their order from top to bottom on the board, so a
//! file keeps it without a field of its own.

use std::collections::HashMap;

use olivin_core::{Rect, Vec2};
use serde_json::Value;

use crate::{CanvasDoc, Edge, End, Node, Shape, Side, round};

/// On the link from a card to the card under it.
const BRANCH: &str = "olivinBranch";
/// On the card a mind map was made from.
const ROOT: &str = "olivinMindMap";
/// On a card whose branch is folded away.
const FOLDED: &str = "olivinFolded";
/// The user gave the card its width.
const WIDTH: &str = "olivinWidth";

/// From the side of a card to the side of the cards under it.
pub const MIND_GAP_X: f32 = 60.0;
/// Between two brothers, one under the other.
pub const MIND_GAP_Y: f32 = 16.0;
/// Between two brothers under the root.
pub const MIND_ROOT_GAP_Y: f32 = 28.0;
/// The smallest card of a mind map, and the size of a new one before its text is measured.
pub const MIND_MIN: Vec2 = Vec2::new(80.0, 40.0);
/// A card of a mind map wraps its text at this width while the user gave it no width of its own.
pub const MIND_MAX_WIDTH: f32 = 280.0;

impl Edge {
    /// This link is a branch of a mind map: `from_node` stands above `to_node`.
    pub fn is_branch(&self) -> bool {
        flag(&self.extra, BRANCH)
    }

    pub fn set_branch(&mut self, branch: bool) {
        set_flag(&mut self.extra, BRANCH, branch);
    }
}

impl Node {
    /// A mind map was made from this card.
    pub fn is_mind_root(&self) -> bool {
        flag(&self.extra, ROOT)
    }

    /// The cards under this one are folded away.
    pub fn mind_folded(&self) -> bool {
        flag(&self.extra, FOLDED)
    }

    /// The width the user gave the card, which its text does not change.
    pub fn own_mind_width(&self) -> Option<f32> {
        flag(&self.extra, WIDTH).then_some(self.width as f32)
    }
}

fn flag(extra: &serde_json::Map<String, Value>, key: &str) -> bool {
    extra.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn set_flag(extra: &mut serde_json::Map<String, Value>, key: &str, on: bool) {
    if on {
        extra.insert(key.to_owned(), true.into());
    } else {
        extra.remove(key);
    }
}

/// The middle of a card, doubled so that it is exact in whole numbers.
fn middle(node: &Node) -> (i64, i64) {
    (node.x.saturating_mul(2).saturating_add(node.width), node.y.saturating_mul(2).saturating_add(node.height))
}

/// The preset after `color`; the first one after no preset.
fn next_preset(color: Option<&str>) -> String {
    match color.and_then(|color| color.trim().parse::<u8>().ok()).filter(|preset| (1..=6).contains(preset)) {
        Some(preset) => (preset % 6 + 1).to_string(),
        None => "1".to_owned(),
    }
}

/// The tree the branches make, by the index of a card in `nodes`.
struct Tree {
    parent: Vec<Option<usize>>,
    /// The branch that counts into a card, by its index in `edges`.
    edge: Vec<Option<usize>>,
    /// In the order of `mind_children`.
    children: Vec<Vec<usize>>,
}

impl Tree {
    fn parent(&self, card: usize) -> Option<usize> {
        self.parent.get(card).copied().flatten()
    }

    fn edge(&self, card: usize) -> Option<usize> {
        self.edge.get(card).copied().flatten()
    }

    fn children(&self, card: usize) -> &[usize] {
        self.children.get(card).map_or(&[], Vec::as_slice)
    }

    /// The card at the top. Ends: the tree has no ring.
    fn top(&self, mut card: usize) -> usize {
        while let Some(parent) = self.parent(card) {
            card = parent;
        }
        card
    }

    /// `above` is `card` or a card above it.
    fn reaches(&self, card: usize, above: usize) -> bool {
        let mut at = Some(card);
        while let Some(card) = at {
            if card == above {
                return true;
            }
            at = self.parent(card);
        }
        false
    }

    /// Every card under `card`, parents before their children.
    fn below(&self, card: usize) -> Vec<usize> {
        let mut all = Vec::new();
        let mut stack: Vec<usize> = self.children(card).iter().rev().copied().collect();
        while let Some(card) = stack.pop() {
            all.push(card);
            stack.extend(self.children(card).iter().rev());
        }
        all
    }

    /// The child of the top that `card` hangs under, or `card` itself; `None` for the top.
    fn branch_top(&self, mut card: usize) -> Option<usize> {
        let mut parent = self.parent(card)?;
        while let Some(above) = self.parent(parent) {
            card = parent;
            parent = above;
        }
        Some(card)
    }
}

impl CanvasDoc {
    /// The card is in a mind map: the root made as one, or a card with a branch above it.
    pub fn in_mind_map(&self, id: &str) -> bool {
        let Some(card) = self.position(id) else {
            return false;
        };
        self.nodes.get(card).is_some_and(|node| flag(&node.extra, ROOT)) || self.tree().parent(card).is_some()
    }

    /// The mark `olivinMindMap` of a root; a text card that becomes one is a pill.
    pub fn set_mind_root(&mut self, id: &str, root: bool) {
        let Some(node) = self.nodes.iter_mut().find(|node| node.id == id) else {
            return;
        };
        set_flag(&mut node.extra, ROOT, root);
        if root {
            self.set_shape(id, Shape::Pill);
        }
    }

    /// The card of a mind map keeps the width it has now: the user made it so.
    pub fn keep_mind_width(&mut self, id: &str) {
        if self.in_mind_map(id)
            && let Some(node) = self.nodes.iter_mut().find(|node| node.id == id)
        {
            set_flag(&mut node.extra, WIDTH, true);
        }
    }

    pub fn mind_root<'a>(&'a self, id: &'a str) -> &'a str {
        let Some(card) = self.position(id) else {
            return id;
        };
        self.id_at(self.tree().top(card)).unwrap_or(id)
    }

    pub fn mind_parent(&self, id: &str) -> Option<&str> {
        let card = self.position(id)?;
        self.id_at(self.tree().parent(card)?)
    }

    /// From top to bottom, by the middle of the cards; of a root first those at the right.
    pub fn mind_children(&self, id: &str) -> Vec<&str> {
        let Some(card) = self.position(id) else {
            return Vec::new();
        };
        self.tree().children(card).iter().filter_map(|&child| self.id_at(child)).collect()
    }

    /// The parent of every card that has one, from one look at the links: for many cards at once.
    pub fn mind_parents(&self) -> HashMap<&str, &str> {
        let tree = self.tree();
        (0..self.nodes.len()).filter_map(|card| Some((self.id_at(card)?, self.id_at(tree.parent(card)?)?))).collect()
    }

    /// All cards under the card, without it.
    pub fn mind_branch(&self, id: &str) -> Vec<&str> {
        let Some(card) = self.position(id) else {
            return Vec::new();
        };
        self.tree().below(card).into_iter().filter_map(|card| self.id_at(card)).collect()
    }

    /// A card under `parent`, after `after` or as the last one. `None`: no such card.
    ///
    /// It stands where its place among its brothers is, at the side of `after`, at the right of a root; a child of the
    /// root takes the preset after the one its last brother has, any other card the colour of its branch.
    pub fn add_mind_child(&mut self, parent: &str, after: Option<&str>, text: &str) -> Option<String> {
        let tree = self.tree();
        let host = self.position(parent)?;
        let brothers = tree.children(host);
        let after = match after {
            Some(after) => Some(brothers.iter().copied().find(|&card| self.id_at(card) == Some(after))?),
            None => None,
        };
        let top = tree.parent(host).is_none();
        let left = match after {
            Some(after) => self.left(&tree, after),
            None => !top && self.left(&tree, host),
        };
        let y = match after {
            Some(after) => self.middle_y(after) + 1.0,
            None => self.last_y(&tree, host, left, None),
        };
        let color = if top {
            Some(next_preset(after.or_else(|| brothers.last().copied()).and_then(|card| self.color_at(card))))
        } else {
            tree.branch_top(host).and_then(|card| self.color_at(card)).map(str::to_owned)
        };
        let rect = self.nodes.get(host)?.rect();
        let x = if left { rect.min.x - MIND_GAP_X - MIND_MIN.x } else { rect.max.x + MIND_GAP_X };
        self.fold_mind_card(parent, false);
        let id = self.add_text_node(Rect::from_origin_size(Vec2::new(x, y - MIND_MIN.y / 2.0), MIND_MIN), text);
        if let Some(node) = self.nodes.last_mut() {
            node.color.clone_from(&color);
        }
        let link = self.add_edge(parent, &id)?;
        if let Some(edge) = self.edges.iter_mut().find(|edge| edge.id == link) {
            edge.set_branch(true);
            edge.to_end = Some(End::None);
            edge.color = color;
            (edge.from_side, edge.to_side) = sides(left);
        }
        Some(id)
    }

    /// Hangs a card with its branch under another one. False for a card of its own branch.
    ///
    /// It goes before `before`, or as the last one; under a root at the side it stands, or at the side of `before`.
    /// A card that had the colour of its branch takes the colour of the new one, a new branch of the root the next
    /// preset; a colour of its own stays.
    pub fn move_mind_card(&mut self, id: &str, parent: &str, before: Option<&str>) -> bool {
        let tree = self.tree();
        let (Some(card), Some(host)) = (self.position(id), self.position(parent)) else {
            return false;
        };
        if tree.reaches(host, card) {
            return false;
        }
        let brothers: Vec<usize> = tree.children(host).iter().copied().filter(|&other| other != card).collect();
        let before = match before {
            Some(before) => match brothers.iter().copied().find(|&other| self.id_at(other) == Some(before)) {
                Some(before) => Some(before),
                None => return false,
            },
            None => None,
        };
        let top = tree.parent(host).is_none();
        let left = match before {
            Some(before) => self.left(&tree, before),
            None if top => {
                self.nodes.get(card).zip(self.nodes.get(host)).is_some_and(|(c, h)| middle(c).0 < middle(h).0)
            }
            None => self.left(&tree, host),
        };
        let y = match before {
            Some(before) => self.middle_y(before) - 1.0,
            None => self.last_y(&tree, host, left, Some(card)),
        };
        let (Some(rect), Some(own)) = (self.nodes.get(host).map(Node::rect), self.nodes.get(card).map(Node::rect))
        else {
            return false;
        };
        let x = if left { rect.min.x - MIND_GAP_X - own.width() } else { rect.max.x + MIND_GAP_X };
        let delta = (round(x - own.min.x), round(y - own.center().y));
        for moved in std::iter::once(card).chain(tree.below(card)) {
            if let Some(node) = self.nodes.get_mut(moved) {
                node.x = node.x.saturating_add(delta.0);
                node.y = node.y.saturating_add(delta.1);
            }
        }

        let inherited = match tree.edge(card).and_then(|edge| self.edges.get(edge)) {
            Some(edge) => self.nodes.get(card).is_some_and(|node| node.color == edge.color),
            None => self.color_at(card).is_none(),
        };
        let fresh = top && inherited;
        let color = fresh.then(|| next_preset(brothers.last().and_then(|&other| self.color_at(other))));
        match tree.edge(card) {
            Some(edge) => {
                if let Some(edge) = self.edges.get_mut(edge) {
                    edge.from_node = parent.to_owned();
                    if color.is_some() {
                        edge.color.clone_from(&color);
                    }
                }
            }
            None => {
                let Some(link) = self.add_edge(parent, id) else {
                    return false;
                };
                if let Some(edge) = self.edges.iter_mut().find(|edge| edge.id == link) {
                    edge.set_branch(true);
                    edge.to_end = Some(End::None);
                    edge.color.clone_from(&color);
                }
            }
        }
        if let Some(node) = self.nodes.get_mut(card) {
            if color.is_some() {
                node.color = color;
            }
            if flag(&node.extra, ROOT) {
                set_flag(&mut node.extra, ROOT, false);
                self.set_shape(id, Shape::Card);
            }
        }
        self.fold_mind_card(parent, false);
        true
    }

    pub fn mind_folded(&self, id: &str) -> bool {
        self.node(id).is_some_and(Node::mind_folded)
    }

    /// Hides the cards under the card, or shows them again; those under a card that is folded itself stay hidden.
    /// A card without cards under it is not folded.
    pub fn fold_mind_card(&mut self, id: &str, folded: bool) {
        let tree = self.tree();
        let Some(card) = self.position(id) else {
            return;
        };
        if folded {
            if tree.children(card).is_empty() {
                return;
            }
            for hidden in tree.below(card) {
                if let Some(node) = self.nodes.get_mut(hidden) {
                    node.set_hidden(true);
                }
            }
        } else {
            let mut stack = tree.children(card).to_vec();
            while let Some(shown) = stack.pop() {
                let Some(node) = self.nodes.get_mut(shown) else {
                    continue;
                };
                node.set_hidden(false);
                if !flag(&node.extra, FOLDED) {
                    stack.extend(tree.children(shown));
                }
            }
        }
        if let Some(node) = self.nodes.get_mut(card) {
            set_flag(&mut node.extra, FOLDED, folded);
        }
    }

    /// Puts the whole tree of `id` in order; its root stays where it is.
    ///
    /// One pass over the tree: the height of every block from the bottom up, then the places from the top down. A
    /// card is in the middle of its block and of the block of its children, the blocks of brothers lie one under the
    /// other, so two branches never overlap. The branches get their sides, no arrow and the colour of their branch.
    pub fn layout_mind_map(&mut self, id: &str) {
        let tree = self.tree();
        let Some(start) = self.position(id) else {
            return;
        };
        let root = tree.top(start);
        let count = self.nodes.len();
        let root_x = self.nodes.get(root).map_or(0, |node| middle(node).0);
        let folded = |doc: &Self, card: usize| doc.nodes.get(card).is_some_and(|node| flag(&node.extra, FOLDED));

        // What shows, parents before their children, and the side of each card.
        let mut order = Vec::new();
        let mut left = vec![false; count];
        let mut stack = vec![root];
        while let Some(card) = stack.pop() {
            order.push(card);
            if folded(self, card) {
                continue;
            }
            let side = left.get(card).copied().unwrap_or(false);
            for &child in tree.children(card).iter().rev() {
                let child_left =
                    if card == root { self.nodes.get(child).is_some_and(|node| middle(node).0 < root_x) } else { side };
                if let Some(slot) = left.get_mut(child) {
                    *slot = child_left;
                }
                stack.push(child);
            }
        }

        let mut block = vec![0.0_f32; count];
        for &card in order.iter().rev() {
            let own = self.nodes.get(card).map_or(0.0, |node| node.height as f32);
            let below =
                if card == root || folded(self, card) { 0.0 } else { stack_height(&tree, card, &block, MIND_GAP_Y) };
            if let Some(slot) = block.get_mut(card) {
                *slot = own.max(below);
            }
        }

        let mut colors: Vec<Option<String>> = vec![None; count];
        for &card in &order {
            if !folded(self, card)
                && let Some(host) = self.nodes.get(card).map(Node::rect)
            {
                let gap = if card == root { MIND_ROOT_GAP_Y } else { MIND_GAP_Y };
                for side in [false, true] {
                    let group: Vec<usize> =
                        tree.children(card).iter().copied().filter(|&child| left.get(child) == Some(&side)).collect();
                    let total = group.iter().map(|&child| block.get(child).copied().unwrap_or(0.0)).sum::<f32>()
                        + gap * group.len().saturating_sub(1) as f32;
                    let mut top = host.center().y - total / 2.0;
                    for child in group {
                        let height = block.get(child).copied().unwrap_or(0.0);
                        if let Some(node) = self.nodes.get_mut(child) {
                            node.y = round(top + height / 2.0 - node.height as f32 / 2.0);
                            node.x = if side {
                                round(host.min.x - MIND_GAP_X).saturating_sub(node.width)
                            } else {
                                round(host.max.x + MIND_GAP_X)
                            };
                        }
                        top += height + gap;
                    }
                }
            }

            // The colour of the branch, from its top down; a card keeps a colour of its own.
            let Some(parent) = tree.parent(card) else {
                continue;
            };
            let branch = if parent == root {
                self.color_at(card).map(str::to_owned)
            } else {
                colors.get(parent).cloned().flatten()
            };
            if let (Some(edge), Some(node)) =
                (tree.edge(card).and_then(|edge| self.edges.get_mut(edge)), self.nodes.get_mut(card))
            {
                if parent != root && node.color == edge.color {
                    node.color.clone_from(&branch);
                }
                edge.color.clone_from(&branch);
                edge.to_end = Some(End::None);
                (edge.from_side, edge.to_side) = sides(left.get(card).copied().unwrap_or(false));
            }
            if let Some(slot) = colors.get_mut(card) {
                *slot = branch;
            }
        }
    }

    /// The index of the card `id`: the first one, as everywhere else.
    fn position(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.id == id)
    }

    fn id_at(&self, card: usize) -> Option<&str> {
        self.nodes.get(card).map(|node| node.id.as_str())
    }

    fn color_at(&self, card: usize) -> Option<&str> {
        self.nodes.get(card)?.color.as_deref()
    }

    fn middle_y(&self, card: usize) -> f32 {
        self.nodes.get(card).map_or(0.0, |node| node.rect().center().y)
    }

    /// A card stands at the left of its root: the child of the root it hangs under does.
    fn left(&self, tree: &Tree, card: usize) -> bool {
        let Some(branch) = tree.branch_top(card) else {
            return false;
        };
        let top = tree.top(card);
        self.nodes.get(branch).zip(self.nodes.get(top)).is_some_and(|(branch, top)| middle(branch).0 < middle(top).0)
    }

    /// The middle of a card that comes after every child of `host` at its side, without `except`.
    fn last_y(&self, tree: &Tree, host: usize, left: bool, except: Option<usize>) -> f32 {
        let top = tree.parent(host).is_none();
        tree.children(host)
            .iter()
            .filter(|&&child| Some(child) != except && (!top || self.left(tree, child) == left))
            .map(|&child| self.middle_y(child))
            .reduce(f32::max)
            .map_or_else(|| self.middle_y(host), |last| last + 1.0)
    }

    /// The tree the branches make. A file may hold anything: of two branches into one card the first counts, one that
    /// would close a ring is cut, a branch to a missing card is ignored.
    fn tree(&self) -> Tree {
        let count = self.nodes.len();
        let mut index: HashMap<&str, usize> = HashMap::with_capacity(count);
        for (card, node) in self.nodes.iter().enumerate() {
            index.entry(node.id.as_str()).or_insert(card);
        }
        let mut tree = Tree { parent: vec![None; count], edge: vec![None; count], children: vec![Vec::new(); count] };
        for (link, edge) in self.edges.iter().enumerate() {
            if !edge.is_branch() {
                continue;
            }
            let (Some(&from), Some(&to)) = (index.get(edge.from_node.as_str()), index.get(edge.to_node.as_str()))
            else {
                continue;
            };
            if tree.parent(to).is_some() || tree.reaches(from, to) {
                continue;
            }
            if let Some(slot) = tree.parent.get_mut(to) {
                *slot = Some(from);
            }
            if let Some(slot) = tree.edge.get_mut(to) {
                *slot = Some(link);
            }
        }
        for child in 0..count {
            if let Some(parent) = tree.parent(child)
                && let Some(list) = tree.children.get_mut(parent)
            {
                list.push(child);
            }
        }
        let middles: Vec<(i64, i64)> = self.nodes.iter().map(middle).collect();
        let at = |card: usize| middles.get(card).copied().unwrap_or_default();
        for (parent, list) in tree.children.iter_mut().enumerate() {
            let top = tree.parent.get(parent).copied().flatten().is_none();
            let host = at(parent).0;
            list.sort_by_key(|&child| (top && at(child).0 < host, at(child).1));
        }
        tree
    }
}

/// The height of the children of `card`, one block under the other.
fn stack_height(tree: &Tree, card: usize, block: &[f32], gap: f32) -> f32 {
    let children = tree.children(card);
    children.iter().map(|&child| block.get(child).copied().unwrap_or(0.0)).sum::<f32>()
        + gap * children.len().saturating_sub(1) as f32
}

/// The sides a branch leaves its card and reaches the next, by its direction.
fn sides(left: bool) -> (Option<Side>, Option<Side>) {
    if left { (Some(Side::Left), Some(Side::Right)) } else { (Some(Side::Right), Some(Side::Left)) }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::NodeType;

    /// A small random generator, the same every run.
    struct Dice(u64);

    impl Dice {
        fn next(&mut self, below: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % below
        }
    }

    fn root_board() -> (CanvasDoc, String) {
        let mut doc = CanvasDoc::default();
        let root = doc.add_text_node(Rect::from_origin_size(Vec2::new(0.0, 0.0), Vec2::new(160.0, 60.0)), "root");
        doc.set_mind_root(&root, true);
        (doc, root)
    }

    fn rect(doc: &CanvasDoc, id: &str) -> Rect {
        doc.node(id).unwrap().rect()
    }

    fn overlap(a: Rect, b: Rect) -> bool {
        a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
    }

    /// A map of `count` cards under random parents, of random sizes, half of the root's children at the left.
    fn random_map(count: usize, dice: &mut Dice) -> (CanvasDoc, String) {
        let (mut doc, root) = root_board();
        let mut ids = vec![root.clone()];
        for _ in 1..count {
            let parent = ids[dice.next(ids.len() as u64) as usize].clone();
            let id = doc.add_mind_child(&parent, None, "card").unwrap();
            let (width, height) = (40 + dice.next(361), 40 + dice.next(361));
            let at = rect(&doc, &id).min;
            let x = if parent == root && dice.next(2) == 0 { -1000.0 } else { at.x };
            doc.resize_node(&id, Rect::from_origin_size(Vec2::new(x, at.y), Vec2::new(width as f32, height as f32)));
            ids.push(id);
        }
        (doc, root)
    }

    #[test]
    fn two_hundred_cards_of_any_size_never_overlap_and_a_second_layout_changes_nothing() {
        let (mut doc, root) = random_map(200, &mut Dice(7));
        let before = rect(&doc, &root);
        doc.layout_mind_map(&root);
        assert_eq!(rect(&doc, &root), before, "the root stays");
        let children = doc.mind_children(&root);
        let at_left = children.iter().filter(|id| rect(&doc, id).center().x < before.center().x).count();
        assert!(at_left > 0 && at_left < children.len(), "both sides: {at_left} of {}", children.len());
        for (i, a) in doc.nodes.iter().enumerate() {
            for b in doc.nodes.iter().skip(i + 1) {
                assert!(!overlap(a.rect(), b.rect()), "{:?} and {:?}", a.rect(), b.rect());
            }
        }
        for id in doc.mind_branch(&root) {
            let parent = rect(&doc, doc.mind_parent(id).unwrap());
            let card = rect(&doc, id);
            assert!(card.min.x == parent.max.x + 60.0 || card.max.x == parent.min.x - 60.0, "60 from the side");
        }
        let laid = doc.clone();
        let first = doc.mind_children(&root)[0].to_owned();
        doc.layout_mind_map(&first);
        assert_eq!(doc, laid, "a second layout changes nothing");
    }

    #[test]
    fn children_stand_one_under_the_other_with_their_middle_at_the_parent() {
        let (mut doc, root) = root_board();
        let a = doc.add_mind_child(&root, None, "a").unwrap();
        let b = doc.add_mind_child(&root, None, "b").unwrap();
        let c = doc.add_mind_child(&a, None, "c").unwrap();
        doc.layout_mind_map(&root);
        let (ra, rb, rc, rr) = (rect(&doc, &a), rect(&doc, &b), rect(&doc, &c), rect(&doc, &root));
        assert_eq!(rb.min.y - ra.max.y, 28.0, "28 apart at the root");
        assert_eq!((ra.min.y + rb.max.y) / 2.0, rr.center().y, "the block has its middle at the parent");
        assert_eq!(ra.min.x, rr.max.x + 60.0);
        assert_eq!((rc.center().y, rc.min.x), (ra.center().y, ra.max.x + 60.0));
        assert_eq!(doc.mind_children(&root), [a.as_str(), b.as_str()]);
        let branch = doc.edges.iter().find(|edge| edge.to_node == c).unwrap();
        assert!(branch.is_branch());
        assert_eq!(
            (branch.from_side, branch.to_side, branch.to_end),
            (Some(Side::Right), Some(Side::Left), Some(End::None))
        );
        assert_eq!(doc.node(&a).unwrap().color.as_deref(), Some("1"));
        assert_eq!(doc.node(&b).unwrap().color.as_deref(), Some("2"), "the preset after the last brother's");
        assert_eq!(doc.node(&c).unwrap().color.as_deref(), Some("1"), "the colour of its branch");
        assert_eq!(branch.color.as_deref(), Some("1"));
    }

    #[test]
    fn a_moved_card_takes_its_place_its_side_and_the_colour_of_its_new_branch() {
        let (mut doc, root) = root_board();
        let ids: Vec<String> =
            ["a", "b", "c"].iter().map(|text| doc.add_mind_child(&root, None, text).unwrap()).collect();
        let (a, b, c) = (&ids[0], &ids[1], &ids[2]);
        let under = doc.add_mind_child(c, None, "under").unwrap();
        let own = doc.add_mind_child(c, None, "own").unwrap();
        doc.node_mut(&own).color = Some("#123456".to_owned());
        doc.layout_mind_map(&root);

        assert!(doc.move_mind_card(c, &root, Some(a)));
        doc.layout_mind_map(&root);
        assert_eq!(doc.mind_children(&root), [c.as_str(), a.as_str(), b.as_str()]);
        assert!(doc.move_mind_card(c, b, None));
        doc.layout_mind_map(&root);
        assert_eq!(doc.mind_children(&root), [a.as_str(), b.as_str()]);
        assert_eq!(doc.mind_children(b), [c.as_str()]);
        assert_eq!(doc.mind_parent(&under), Some(c.as_str()), "the branch goes along");
        assert_eq!(doc.node(c).unwrap().color.as_deref(), Some("2"), "the colour of the new branch");
        assert_eq!(doc.node(&under).unwrap().color.as_deref(), Some("2"));
        assert_eq!(doc.node(&own).unwrap().color.as_deref(), Some("#123456"), "a colour by hand stays");
        assert!(!doc.move_mind_card(b, &under, None), "not into its own branch");
        assert!(!doc.move_mind_card(b, b, None));

        // At the left of the root, as the last one there.
        doc.node_mut(a).x = -500;
        assert!(doc.move_mind_card(a, &root, None));
        doc.layout_mind_map(&root);
        assert!(rect(&doc, a).max.x == rect(&doc, &root).min.x - 60.0, "it changed the side");
        assert_eq!(doc.mind_children(&root), [b.as_str(), a.as_str()], "those at the right first");
    }

    #[test]
    fn a_folded_branch_takes_the_room_of_its_card_and_keeps_a_folded_branch_inside() {
        let (mut doc, root) = root_board();
        let a = doc.add_mind_child(&root, None, "a").unwrap();
        let b = doc.add_mind_child(&root, None, "b").unwrap();
        let inner = doc.add_mind_child(&a, None, "inner").unwrap();
        let deep = doc.add_mind_child(&inner, None, "deep").unwrap();
        let other = doc.add_mind_child(&a, None, "other").unwrap();
        doc.layout_mind_map(&root);

        doc.fold_mind_card(&inner, true);
        doc.fold_mind_card(&a, true);
        assert!(doc.mind_folded(&a) && doc.mind_folded(&inner));
        assert!([&inner, &deep, &other].iter().all(|id| doc.node(id).unwrap().hidden()));
        doc.layout_mind_map(&root);
        assert_eq!(rect(&doc, &b).min.y - rect(&doc, &a).max.y, 28.0, "the folded branch takes the room of its card");

        doc.fold_mind_card(&a, false);
        assert!(!doc.mind_folded(&a));
        assert!(!doc.node(&inner).unwrap().hidden() && !doc.node(&other).unwrap().hidden());
        assert!(doc.node(&deep).unwrap().hidden(), "the folded branch inside stays folded");
        doc.fold_mind_card(&deep, true);
        assert!(!doc.mind_folded(&deep), "a card without cards under it is not folded");
        doc.add_mind_child(&inner, None, "new").unwrap();
        assert!(!doc.mind_folded(&inner) && !doc.node(&deep).unwrap().hidden(), "a new card unfolds its parent");
    }

    #[test]
    fn rings_double_branches_and_missing_cards_neither_loop_nor_fail() {
        let mut doc = CanvasDoc::default();
        for id in ["a", "b", "c", "d"] {
            let card = doc.add_text_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 40.0)), id);
            doc.node_mut(&card).id = id.to_owned();
        }
        doc.set_mind_root("a", true);
        for (from, to) in [("a", "b"), ("b", "c"), ("c", "a"), ("d", "c"), ("b", "missing"), ("c", "c")] {
            let id = doc.new_id();
            let mut edge = Edge {
                id,
                from_node: from.to_owned(),
                from_side: None,
                from_end: None,
                to_node: to.to_owned(),
                to_side: None,
                to_end: None,
                color: None,
                label: None,
                extra: Default::default(),
            };
            edge.set_branch(true);
            doc.edges.push(edge);
        }
        assert_eq!(doc.mind_parent("a"), None, "the ring is cut where it closes");
        assert_eq!(doc.mind_parent("c"), Some("b"), "of two branches into one card the first counts");
        assert_eq!(doc.mind_branch("a"), ["b", "c"]);
        assert_eq!(doc.mind_root("c"), "a");
        assert!(doc.in_mind_map("a") && doc.in_mind_map("c") && !doc.in_mind_map("d") && !doc.in_mind_map("x"));
        assert_eq!(doc.mind_root("missing"), "missing");
        doc.layout_mind_map("c");
        doc.fold_mind_card("a", true);
        doc.fold_mind_card("a", false);
        assert!(doc.add_mind_child("missing", None, "").is_none());
        assert!(doc.add_mind_child("a", Some("d"), "").is_none(), "after a card that is no child");
        assert!(!doc.move_mind_card("a", "c", None), "a root into its own branch");
        assert_eq!(doc.node("a").unwrap().rect(), Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 40.0)));
        assert_eq!(doc.node("a").unwrap().kind, NodeType::Text);
    }

    #[test]
    fn two_thousand_cards_are_laid_out_in_one_pass() {
        let (mut doc, root) = random_map(2000, &mut Dice(11));
        let started = Instant::now();
        doc.layout_mind_map(&root);
        println!("layout of 2000 cards: {:?}", started.elapsed());
        let laid = doc.clone();
        doc.layout_mind_map(&root);
        assert_eq!(doc, laid);
    }

    impl CanvasDoc {
        fn node_mut(&mut self, id: &str) -> &mut Node {
            self.nodes.iter_mut().find(|node| node.id == id).unwrap()
        }
    }
}
