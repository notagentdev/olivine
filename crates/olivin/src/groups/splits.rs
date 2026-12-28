//! A split tree of groups: arbitrary nesting of both axes, with weighted children.
//!
//! Contract: `docs/contracts.md`. The workspace keeps its groups in one ordered list of columns
//! and rows today; this is the tree that replaces that pair, so a group can sit in a row inside a
//! column inside a row, and every branch keeps its own share of the space its parent gives it.
//!
//! Nothing here touches gpui: [`Splits::areas`] turns the tree into rectangles the view lays out,
//! and every edit keeps the shares of the branches it does not touch as they were. Group ids and
//! directions come from [`Groups`](super::Groups), so a tree holds the same `GroupId`s the tabs
//! already point at.
//!
//! The tree is flat: every node is one entry of a list and a child names its node by index. Nothing
//! nests in memory, so validation, traversal, resizing, serializing and dropping walk explicit
//! stacks instead of the call stack, and storage grows linearly with the number of nodes.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{Direction, GroupId};

/// The narrowest share a divider can drag a child down to.
const MIN_FRACTION: f32 = 0.01;
/// How far apart two edges may be and still count as touching, for neighbour selection.
const TOLERANCE: f32 = 0.5;

/// The axis the children of a split stand along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Axis {
    /// Children stand side by side, left to right.
    Horizontal,
    /// Children stand one above the other, top to bottom.
    Vertical,
}

impl Axis {
    fn of(direction: Direction) -> Self {
        match direction {
            Direction::Left | Direction::Right => Self::Horizontal,
            Direction::Up | Direction::Down => Self::Vertical,
        }
    }

    fn size(self, area: Area) -> f32 {
        match self {
            Self::Horizontal => area.width,
            Self::Vertical => area.height,
        }
    }
}

/// Whether a new group tried in `direction` comes before the group it is tried on.
fn comes_before(direction: Direction) -> bool {
    matches!(direction, Direction::Left | Direction::Up)
}

/// A rectangle in window coordinates: what the view turns into gpui bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub(super) fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    fn right(self) -> f32 {
        self.x + self.width
    }

    fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// The part of this rectangle that starts `offset` along `axis` and is `size` long.
    fn at(self, offset: f32, size: f32, axis: Axis) -> Self {
        match axis {
            Axis::Horizontal => Self::new(self.x + offset, self.y, size, self.height),
            Axis::Vertical => Self::new(self.x, self.y + offset, self.width, size),
        }
    }
}

/// One node of the tree. A slot names its children by their index in [`Splits::nodes`], never by
/// ownership, so nesting costs neither the call stack nor a recursive drop.
#[derive(Clone, Debug, PartialEq)]
enum Slot {
    Leaf(GroupId),
    Split(Split),
}

/// A branch: the axis its children stand along and the children themselves.
#[derive(Clone, Debug, PartialEq)]
struct Split {
    axis: Axis,
    children: Vec<Child>,
}

#[derive(Clone, Debug, PartialEq)]
struct Child {
    /// Share of the parent's room, before the minimum and the gaps are taken.
    weight: f32,
    /// Index of this child's slot in [`Splits::nodes`].
    node: usize,
}

/// Two children that share their parent's room between them.
fn halves(first: usize, second: usize) -> Vec<Child> {
    vec![Child { weight: 0.5, node: first }, Child { weight: 0.5, node: second }]
}

/// The boundary between two children of one split, as the drag that moves it needs to name it.
///
/// A divider identifies two consecutive children. Recompute it after any structural change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Divider {
    parent: usize,
    index: usize,
    depth: usize,
}

pub(super) struct Boundary {
    pub divider: Divider,
    pub area: Area,
    pub row: bool,
    pub before: f32,
    pub pair: f32,
    pub first_min: f32,
    pub second_min: f32,
}

pub(super) struct Geometry {
    pub frame: Area,
    pub leaves: Vec<(GroupId, Area)>,
    pub boundaries: Vec<Boundary>,
}

/// The split tree of a window's groups.
///
/// Every node is one entry of `nodes` and a child holds the index of its entry, so the depth of a
/// tree never appears in memory or on the call stack. Everything that has to visit or copy a whole
/// tree carries its own stack.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Splits {
    nodes: Vec<Slot>,
    /// Index of the root slot in `nodes`.
    root: usize,
    focused: GroupId,
}

impl Splits {
    /// A window holding one group.
    #[cfg(test)]
    pub(super) fn new(first: GroupId) -> Self {
        Self { nodes: vec![Slot::Leaf(first)], root: 0, focused: first }
    }

    /// The slot of the leaf holding `id`, if the tree holds it.
    fn leaf(&self, id: GroupId) -> Option<usize> {
        self.nodes.iter().position(|slot| matches!(slot, Slot::Leaf(only) if *only == id))
    }

    /// The children of a slot, in the order the eye reads them.
    fn children(&self, index: usize) -> &[Child] {
        match self.nodes.get(index) {
            Some(Slot::Split(split)) => &split.children,
            _ => &[],
        }
    }

    /// The slot that holds `node` as one of its children, if it is not the root.
    fn parent_of(&self, node: usize) -> Option<usize> {
        self.nodes.iter().position(|slot| match slot {
            Slot::Split(split) => split.children.iter().any(|child| child.node == node),
            Slot::Leaf(_) => false,
        })
    }

    /// Adds a leaf for `id` and hands back the slot it took.
    fn push_leaf(&mut self, id: GroupId) -> usize {
        let index = self.nodes.len();
        self.nodes.push(Slot::Leaf(id));
        index
    }

    /// Every group, in the order the eye reads them: left to right, top to bottom.
    pub(super) fn ids(&self) -> Vec<GroupId> {
        let mut ids = Vec::new();
        let mut stack = vec![self.root];
        while let Some(index) = stack.pop() {
            let Some(slot) = self.nodes.get(index) else { continue };
            match slot {
                Slot::Leaf(id) => ids.push(*id),
                Slot::Split(split) => {
                    for child in split.children.iter().rev() {
                        stack.push(child.node);
                    }
                }
            }
        }
        ids
    }

    pub(super) fn has(&self, id: GroupId) -> bool {
        self.leaf(id).is_some()
    }

    #[cfg(test)]
    pub(super) fn is_split(&self) -> bool {
        matches!(self.nodes.get(self.root), Some(Slot::Split(_)))
    }

    pub(super) fn focused(&self) -> GroupId {
        self.focused
    }

    /// Makes `id` the focused group; the old one stays unless the caller removes it.
    pub(super) fn focus(&mut self, id: GroupId) -> bool {
        if !self.has(id) {
            return false;
        }
        self.focused = id;
        true
    }

    /// Splits the group `at` in two, the new group `new` landing on the `direction` side of it.
    pub(super) fn split(&mut self, at: GroupId, direction: Direction, new: GroupId) -> bool {
        if !self.has(at) || self.has(new) {
            return false;
        }
        self.insert_beside(at, Axis::of(direction), comes_before(direction), new)
    }

    /// Puts the leaf `new` beside the leaf `target`, on `axis`, before it or after it.
    fn insert_beside(&mut self, target: GroupId, axis: Axis, before: bool, new: GroupId) -> bool {
        let Some(leaf) = self.leaf(target) else { return false };
        if let Some(parent) = self.parent_of(leaf)
            && matches!(self.nodes.get(parent), Some(Slot::Split(split)) if split.axis == axis)
        {
            // The parent already runs this way: the target's share becomes the two new halves.
            let new = self.push_leaf(new);
            let Some(Slot::Split(split)) = self.nodes.get_mut(parent) else { return false };
            let Some(position) = split.children.iter().position(|child| child.node == leaf) else {
                return false;
            };
            let weight = split.children.get(position).map_or(1., |child| child.weight) / 2.;
            let Some(sibling) = split.children.get_mut(position) else { return false };
            sibling.weight = weight;
            let child = Child { weight, node: new };
            split.children.insert(if before { position } else { position + 1 }, child);
            return true;
        }
        // The root and cross-axis splits both replace the original leaf. Its
        // old group needs a distinct slot so the new split cannot point to itself.
        let target = self.push_leaf(target);
        let new = self.push_leaf(new);
        let (first, second) = if before { (new, target) } else { (target, new) };
        let Some(slot) = self.nodes.get_mut(leaf) else { return false };
        *slot = Slot::Split(Split { axis, children: halves(first, second) });
        true
    }

    /// Drops the group `id`, giving its room to the groups it shared a split with.
    ///
    /// The last group of a window never leaves: closing it is the window's business, not the tree's.
    pub(super) fn remove(&mut self, id: GroupId) -> bool {
        let Some(leaf) = self.leaf(id) else { return false };
        if leaf == self.root {
            return false;
        }
        let Some(parent) = self.parent_of(leaf) else { return false };
        let collapse = {
            let Some(Slot::Split(split)) = self.nodes.get_mut(parent) else { return false };
            let Some(position) = split.children.iter().position(|child| child.node == leaf) else {
                return false;
            };
            split.children.remove(position);
            // A split left with one child is no split at all any more.
            if split.children.len() == 1 { split.children.first().map(|child| child.node) } else { None }
        };
        if let Some(only) = collapse {
            // The child that is left takes the place of the split it shared, so the rest keeps its room.
            let Some(slot) = self.nodes.get(only).cloned() else { return false };
            let Some(target) = self.nodes.get_mut(parent) else { return false };
            *target = slot;
        }
        // The removed branch is now unreachable; dropping it is one walk over the arena.
        self.prune();
        if self.focused == id {
            let first = self.ids().first().copied();
            if let Some(first) = first {
                self.focused = first;
            }
        }
        true
    }

    /// Rebuilds the arena from the root in reading order, so a removed branch leaves no room behind.
    ///
    /// The walk keeps its own stack and copies one slot at a time; no slot owns another, so a branch
    /// of any depth is dropped without recursing.
    fn prune(&mut self) {
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut stack = vec![self.root];
        while let Some(index) = stack.pop() {
            order.push(index);
            for child in self.children(index).iter().rev() {
                stack.push(child.node);
            }
        }
        let mut index_of = vec![None; self.nodes.len()];
        for (new, old) in order.iter().enumerate() {
            if let Some(slot) = index_of.get_mut(*old) {
                *slot = Some(new);
            }
        }
        let mut nodes = Vec::with_capacity(order.len());
        for old in &order {
            let slot = match self.nodes.get(*old) {
                Some(Slot::Leaf(id)) => Slot::Leaf(*id),
                Some(Slot::Split(split)) => {
                    let mut children = Vec::with_capacity(split.children.len());
                    for child in &split.children {
                        if let Some(node) = index_of.get(child.node).copied().flatten() {
                            children.push(Child { weight: child.weight, node });
                        }
                    }
                    Slot::Split(Split { axis: split.axis, children })
                }
                None => continue,
            };
            nodes.push(slot);
        }
        self.nodes = nodes;
        self.root = 0;
    }

    /// Moves the group `id` beside the group `target`, on the `direction` side of it.
    ///
    /// A move that would leave it where it already is changes nothing and reports so.
    pub(super) fn move_beside(&mut self, id: GroupId, target: GroupId, direction: Direction) -> bool {
        if id == target || !self.has(id) || !self.has(target) || self.is_beside(id, target, direction) {
            return false;
        }
        let focused = self.focused;
        if !self.remove(id) {
            return false;
        }
        // `target` is still there: the group taken out was another one, and removing a leaf never
        // takes its whole branch with it. A root of one leaf is split around the target as well.
        let moved = self.insert_beside(target, Axis::of(direction), comes_before(direction), id);
        if moved {
            self.focused = focused;
        }
        moved
    }

    /// Whether `id` already sits directly before (left, up) or after (right, down) `target`.
    fn is_beside(&self, id: GroupId, target: GroupId, direction: Direction) -> bool {
        let (Some(origin), Some(anchor)) = (self.leaf(id), self.leaf(target)) else { return false };
        let Some(parent) = self.parent_of(origin) else { return false };
        if self.parent_of(anchor) != Some(parent) {
            return false;
        }
        if !matches!(self.nodes.get(parent), Some(Slot::Split(split)) if split.axis == Axis::of(direction)) {
            return false;
        }
        let position = |node: usize| self.children(parent).iter().position(|child| child.node == node);
        let (Some(origin), Some(anchor)) = (position(origin), position(anchor)) else { return false };
        if comes_before(direction) {
            origin.checked_add(1) == Some(anchor)
        } else {
            anchor.checked_add(1) == Some(origin)
        }
    }

    /// Compute minimum sizes from the leaves upwards before allocating extra space.
    fn minima(&self, width: f32, height: f32, gap: f32) -> Vec<Area> {
        let mut minima = vec![Area::new(0., 0., width, height); self.nodes.len()];
        let mut order = Vec::new();
        let mut pending = vec![self.root];
        while let Some(node) = pending.pop() {
            if let Some(Slot::Split(split)) = self.nodes.get(node) {
                order.push(node);
                pending.extend(split.children.iter().map(|child| child.node));
            }
        }
        for node in order.into_iter().rev() {
            let Some(Slot::Split(split)) = self.nodes.get(node) else { continue };
            let mut size = Area::new(0., 0., 0., 0.);
            let gaps = gap * split.children.len().saturating_sub(1) as f32;
            for child in &split.children {
                let Some(min) = minima.get(child.node) else { continue };
                match split.axis {
                    Axis::Horizontal => {
                        size.width += min.width;
                        size.height = size.height.max(min.height);
                    }
                    Axis::Vertical => {
                        size.height += min.height;
                        size.width = size.width.max(min.width);
                    }
                }
            }
            match split.axis {
                Axis::Horizontal => size.width += gaps,
                Axis::Vertical => size.height += gaps,
            }
            if let Some(stored) = minima.get_mut(node) {
                *stored = size;
            }
        }
        minima
    }

    pub(super) fn minimum_width(&self, width: f32, gap: f32) -> f32 {
        self.minima(width, 0., gap).get(self.root).map_or(width, |area| area.width)
    }

    pub(super) fn geometry(&self, mut frame: Area, gap: f32, width: f32, height: f32) -> Geometry {
        let gap = gap.max(0.);
        let minima = self.minima(width, height, gap);
        if let Some(min) = minima.get(self.root) {
            frame.width = frame.width.max(min.width);
            frame.height = frame.height.max(min.height);
        }
        let mut geometry = Geometry { frame, leaves: Vec::new(), boundaries: Vec::new() };
        let mut stack = vec![(self.root, frame, 0usize)];
        while let Some((parent, area, depth)) = stack.pop() {
            let Some(slot) = self.nodes.get(parent) else { continue };
            let split = match slot {
                Slot::Leaf(id) => {
                    geometry.leaves.push((*id, area));
                    continue;
                }
                Slot::Split(split) => split,
            };
            let axis = split.axis;
            let reserved = minima.get(parent).copied().map_or(0., |min| axis.size(min));
            let extra = (axis.size(area) - reserved).max(0.);
            let total: f32 = split.children.iter().map(|child| child.weight).sum();
            let mut used = 0.;
            let mut placed = Vec::with_capacity(split.children.len());
            for (index, child) in split.children.iter().enumerate() {
                let min = minima.get(child.node).copied().map_or(0., |min| axis.size(min));
                let size = if index + 1 == split.children.len() {
                    (axis.size(area) - used).max(0.)
                } else {
                    min + extra * (child.weight / total)
                };
                placed.push((child.node, area.at(used, size, axis), min));
                used += size + gap;
            }
            for (index, pair) in placed.windows(2).enumerate() {
                let [(_, first, first_min), (_, second, second_min)] = pair else { continue };
                let row = axis == Axis::Vertical;
                let start = if row { first.bottom() - area.y } else { first.right() - area.x };
                let before = axis.size(*first);
                geometry.boundaries.push(Boundary {
                    divider: Divider { parent, index, depth },
                    area: area.at(start, gap, axis),
                    row,
                    before,
                    pair: before + axis.size(*second),
                    first_min: *first_min,
                    second_min: *second_min,
                });
            }
            stack.extend(placed.into_iter().rev().map(|(node, bounds, _)| (node, bounds, depth + 1)));
        }
        geometry
    }

    #[cfg(test)]
    pub(super) fn areas(&self, frame: Area, gap: f32) -> Vec<(GroupId, Area)> {
        self.geometry(frame, gap, 0., 0.).leaves
    }

    #[cfg(test)]
    /// The rectangle of one group, if it is in the tree.
    pub(super) fn area_of(&self, frame: Area, gap: f32, id: GroupId) -> Option<Area> {
        self.areas(frame, gap).into_iter().find(|(group, _)| *group == id).map(|(_, area)| area)
    }

    /// The group that lies next to `id` in `direction`, if any: the closest one that shares an edge's
    /// worth of room with it.
    #[cfg(test)]
    pub(super) fn neighbour(&self, frame: Area, gap: f32, id: GroupId, direction: Direction) -> Option<GroupId> {
        self.neighbour_in(&self.areas(frame, gap), id, direction)
    }

    pub(super) fn neighbour_in(&self, areas: &[(GroupId, Area)], id: GroupId, direction: Direction) -> Option<GroupId> {
        let current = areas.iter().find(|(group, _)| *group == id).map(|(_, area)| *area)?;
        let mut best: Option<Choice> = None;
        for (group, area) in areas {
            if *group == id {
                continue;
            }
            let Some((distance, overlap)) = side_gap(current, *area, direction) else { continue };
            let choice = Choice { group: *group, distance, overlap };
            if best.as_ref().is_none_or(|best| choice.better_than(best)) {
                best = Some(choice);
            }
        }
        best.map(|choice| choice.group)
    }

    /// Every divider of the tree, in reading order.
    #[cfg(test)]
    pub(super) fn dividers(&self) -> Vec<Divider> {
        self.geometry(Area::new(0., 0., 1., 1.), 0., 0., 0.)
            .boundaries
            .into_iter()
            .map(|boundary| boundary.divider)
            .collect()
    }

    /// Moves the divider to `fraction` of the room its two children share.
    pub(super) fn resize(&mut self, divider: &Divider, fraction: f32) -> bool {
        let fraction = fraction.clamp(MIN_FRACTION, 1. - MIN_FRACTION);
        let index = divider.parent;
        let Some(Slot::Split(split)) = self.nodes.get_mut(index) else { return false };
        let Some(tail) = split.children.get_mut(divider.index..) else { return false };
        let Some((before, rest)) = tail.split_first_mut() else { return false };
        let Some(after) = rest.first_mut() else { return false };
        let total = before.weight + after.weight;
        if total <= 0. {
            return false;
        }
        before.weight = total * fraction;
        after.weight = total - before.weight;
        true
    }

    /// Builds the tree the columns and rows of the workspace spell out today.
    ///
    /// Each column is one child of a horizontal split, weighted by its share of the width, and each
    /// column's groups are children of a vertical split, weighted by their shares of the height. A
    /// column with one group needs no split of its own; neither does a window with one column.
    pub(super) fn from_columns(columns: &[Column], focused: GroupId) -> Option<Self> {
        let mut seen = HashSet::new();
        let mut nodes = Vec::new();
        let mut built = Vec::with_capacity(columns.len());
        for column in columns {
            if !(column.share.is_finite() && column.share > 0.) {
                return None;
            }
            let mut children = Vec::with_capacity(column.groups.len());
            for (id, height) in &column.groups {
                if !(height.is_finite() && *height > 0.) || !seen.insert(*id) {
                    return None;
                }
                let index = nodes.len();
                nodes.push(Slot::Leaf(*id));
                children.push(Child { weight: *height, node: index });
            }
            let node = match children.len() {
                0 => return None,
                1 => children.pop()?.node,
                _ => {
                    let index = nodes.len();
                    nodes.push(Slot::Split(Split { axis: Axis::Vertical, children }));
                    index
                }
            };
            built.push(Child { weight: column.share, node });
        }
        let root = match built.len() {
            0 => return None,
            1 => built.pop()?.node,
            _ => {
                let index = nodes.len();
                nodes.push(Slot::Split(Split { axis: Axis::Horizontal, children: built }));
                index
            }
        };
        let splits = Self { nodes, root, focused };
        splits.has(focused).then_some(splits)
    }

    /// The tree as plain records a layout file can hold.
    ///
    /// The records are written in reading order, root first, so the file does not depend on the
    /// order slots happen to have taken in memory.
    pub(super) fn encode(&self) -> Flat {
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut stack = vec![self.root];
        while let Some(index) = stack.pop() {
            order.push(index);
            for child in self.children(index).iter().rev() {
                stack.push(child.node);
            }
        }
        let mut index_of = vec![None; self.nodes.len()];
        for (new, old) in order.iter().enumerate() {
            if let Some(slot) = index_of.get_mut(*old) {
                *slot = Some(new);
            }
        }
        let mut nodes = Vec::with_capacity(order.len());
        for old in &order {
            let Some(slot) = self.nodes.get(*old) else { continue };
            match slot {
                Slot::Leaf(group) => nodes.push(FlatNode::Leaf { group: group.0 }),
                Slot::Split(split) => {
                    let mut children = Vec::with_capacity(split.children.len());
                    for child in &split.children {
                        if let Some(node) = index_of.get(child.node).copied().flatten() {
                            children.push(FlatChild { node, weight: child.weight });
                        }
                    }
                    nodes.push(FlatNode::Split { axis: split.axis, children });
                }
            }
        }
        Flat { root: 0, focused: self.focused.0, nodes }
    }

    /// Reads a tree back, refusing anything that would not be a tree of known groups.
    ///
    /// Nothing here recurses: the read keeps a stack of enter and leave steps, so the depth of the
    /// records is bounded only by their number and a cycle is reported rather than followed.
    pub(super) fn decode(flat: &Flat, known: impl Fn(usize) -> bool) -> Result<Self, SplitError> {
        if flat.nodes.is_empty() {
            return Err(SplitError::Empty);
        }
        /// One step of the read: opening a node or closing it again.
        enum Step {
            Enter(usize),
            Leave(usize),
        }
        let mut visited = HashSet::new();
        let mut open = HashSet::new();
        let mut groups = HashSet::new();
        let mut stack = vec![Step::Enter(flat.root)];
        while let Some(step) = stack.pop() {
            match step {
                Step::Leave(index) => {
                    open.remove(&index);
                }
                Step::Enter(index) => {
                    if open.contains(&index) {
                        return Err(SplitError::Cycle);
                    }
                    if !visited.insert(index) {
                        return Err(SplitError::RepeatedNode(index));
                    }
                    match flat.nodes.get(index) {
                        None => return Err(SplitError::MissingNode),
                        Some(FlatNode::Leaf { group }) => {
                            if !groups.insert(*group) {
                                return Err(SplitError::RepeatedGroup(*group));
                            }
                            if !known(*group) {
                                return Err(SplitError::UnknownGroup(*group));
                            }
                        }
                        Some(FlatNode::Split { children, .. }) => {
                            if children.len() < 2 {
                                return Err(SplitError::Arity);
                            }
                            if children.iter().any(|child| !(child.weight.is_finite() && child.weight > 0.)) {
                                return Err(SplitError::Weight);
                            }
                            open.insert(index);
                            stack.push(Step::Leave(index));
                            for child in children.iter().rev() {
                                stack.push(Step::Enter(child.node));
                            }
                        }
                    }
                }
            }
        }
        if visited.len() != flat.nodes.len() {
            return Err(SplitError::Unused);
        }
        if !groups.contains(&flat.focused) {
            return Err(SplitError::Focus);
        }
        let mut nodes = Vec::with_capacity(flat.nodes.len());
        for node in &flat.nodes {
            let slot = match node {
                FlatNode::Leaf { group } => Slot::Leaf(GroupId(*group)),
                FlatNode::Split { axis, children } => Slot::Split(Split {
                    axis: *axis,
                    children: children.iter().map(|child| Child { weight: child.weight, node: child.node }).collect(),
                }),
            };
            nodes.push(slot);
        }
        Ok(Self { nodes, root: flat.root, focused: GroupId(flat.focused) })
    }
}

/// One column of the workspace as it stands today: its share of the width and its groups, each with
/// its share of the height, top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Column {
    pub share: f32,
    pub groups: Vec<(GroupId, f32)>,
}

struct Choice {
    group: GroupId,
    distance: f32,
    overlap: f32,
}

impl Choice {
    fn better_than(&self, other: &Self) -> bool {
        if (self.distance - other.distance).abs() > TOLERANCE {
            return self.distance < other.distance;
        }
        self.overlap > other.overlap
    }
}

/// How far `other` lies past `current` in `direction` and how much room the two share across it.
fn side_gap(current: Area, other: Area, direction: Direction) -> Option<(f32, f32)> {
    let (distance, overlap) = match direction {
        Direction::Left => (current.x - other.right(), overlap_of(current.y, current.height, other.y, other.height)),
        Direction::Right => (other.x - current.right(), overlap_of(current.y, current.height, other.y, other.height)),
        Direction::Up => (current.y - other.bottom(), overlap_of(current.x, current.width, other.x, other.width)),
        Direction::Down => (other.y - current.bottom(), overlap_of(current.x, current.width, other.x, other.width)),
    };
    (overlap > TOLERANCE && distance >= -TOLERANCE).then_some((distance.max(0.), overlap))
}

fn overlap_of(start: f32, size: f32, other_start: f32, other_size: f32) -> f32 {
    (start + size).min(other_start + other_size) - start.max(other_start)
}

/// A tree as plain records: one node per entry, a root index, and the focused group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Flat {
    pub root: usize,
    pub focused: usize,
    pub nodes: Vec<FlatNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum FlatNode {
    Leaf { group: usize },
    Split { axis: Axis, children: Vec<FlatChild> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct FlatChild {
    pub node: usize,
    pub weight: f32,
}

/// What is wrong with a flat tree, so the caller can say so rather than guess.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SplitError {
    /// There are no nodes at all.
    Empty,
    /// The tree points at a node that is not there.
    MissingNode,
    /// A node is its own ancestor.
    Cycle,
    /// Two parents share one node, so it is not a tree.
    RepeatedNode(usize),
    /// Two leaves hold the same group.
    RepeatedGroup(usize),
    /// A leaf holds a group the vault does not have.
    UnknownGroup(usize),
    /// A node belongs to no parent, or to nothing the root reaches.
    Unused,
    /// A split with fewer than two children, or a leaf with children of its own.
    Arity,
    /// A weight that is not a positive number.
    Weight,
    /// The focused group is not one of the leaves.
    Focus,
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAP: f32 = 0.;

    fn id(number: usize) -> GroupId {
        GroupId(number)
    }

    fn frame() -> Area {
        Area::new(0., 0., 800., 600.)
    }

    fn area(splits: &Splits, group: GroupId) -> Area {
        splits.area_of(frame(), GAP, group).expect("the group is in the tree")
    }

    fn grid() -> Splits {
        // Two rows of two columns: a c / b d, in visual order.
        let mut splits = Splits::new(id(0));
        splits.split(id(0), Direction::Down, id(1));
        splits.split(id(0), Direction::Right, id(2));
        splits.split(id(1), Direction::Right, id(3));
        splits
    }

    #[test]
    fn first_split_keeps_both_leaves_and_reordering_preserves_focus() {
        let mut tree = Splits::new(id(0));
        assert!(tree.split(id(0), Direction::Right, id(1)));
        assert_eq!(tree.nodes.len(), 3);
        assert!(tree.children(tree.root).iter().all(|child| child.node != tree.root));
        assert_eq!(tree.ids(), [id(0), id(1)]);
        assert!(tree.focus(id(1)));
        assert!(tree.move_beside(id(1), id(0), Direction::Left));
        assert_eq!(tree.ids(), [id(1), id(0)]);
        assert_eq!(tree.focused(), id(1));
    }

    #[test]
    fn a_grid_tiles_the_frame_in_reading_order() {
        let splits = grid();
        assert_eq!(splits.ids(), [id(0), id(2), id(1), id(3)]);
        assert_eq!(area(&splits, id(0)), Area::new(0., 0., 400., 300.));
        assert_eq!(area(&splits, id(2)), Area::new(400., 0., 400., 300.));
        assert_eq!(area(&splits, id(1)), Area::new(0., 300., 400., 300.));
        assert_eq!(area(&splits, id(3)), Area::new(400., 300., 400., 300.));
        let covered: f32 = splits.areas(frame(), GAP).iter().map(|(_, area)| area.width * area.height).sum();
        assert_eq!(covered, 800. * 600.);
    }

    #[test]
    fn a_gap_is_taken_out_of_the_room_the_children_share() {
        let splits = grid();
        let areas = splits.areas(frame(), 20.);
        let left = splits.area_of(frame(), 20., id(0)).expect("a is in the tree");
        let right = splits.area_of(frame(), 20., id(2)).expect("c is in the tree");
        assert_eq!(areas.len(), 4);
        // The gap comes out of the room the two children share, not out of the frame.
        assert_eq!(left.width + right.width + 20., 800.);
        assert_eq!(right.x - left.right(), 20.);
        assert_eq!(left.height, (600. - 20.) / 2.);
    }

    #[test]
    fn a_split_puts_the_new_group_on_the_side_asked_for() {
        let mut splits = Splits::new(id(0));
        assert!(splits.split(id(0), Direction::Left, id(1)));
        assert_eq!(splits.ids(), [id(1), id(0)]);
        assert_eq!(area(&splits, id(1)), Area::new(0., 0., 400., 600.));
        assert_eq!(area(&splits, id(0)), Area::new(400., 0., 400., 600.));
        assert!(!splits.split(id(0), Direction::Right, id(0)), "a group cannot be in the tree twice");
        assert!(!splits.split(id(9), Direction::Right, id(4)), "an unknown group cannot be split");
    }

    #[test]
    fn splitting_along_the_same_axis_keeps_one_row() {
        let mut splits = Splits::new(id(0));
        splits.split(id(0), Direction::Right, id(1));
        splits.split(id(1), Direction::Right, id(2));
        assert_eq!(splits.ids(), [id(0), id(1), id(2)]);
        // One split and three leaves: no split nested inside a split of the same direction.
        assert_eq!(splits.encode().nodes.len(), 4);
        assert_eq!(splits.dividers().len(), 2);
        assert_eq!(area(&splits, id(0)), Area::new(0., 0., 400., 600.));
        assert_eq!(area(&splits, id(1)), Area::new(400., 0., 200., 600.));
        assert_eq!(area(&splits, id(2)), Area::new(600., 0., 200., 600.));
    }

    #[test]
    fn splitting_across_the_axis_nests_a_split_beside_the_neighbours() {
        let mut splits = Splits::new(id(0));
        splits.split(id(0), Direction::Right, id(1));
        splits.split(id(0), Direction::Down, id(2));
        assert_eq!(splits.ids(), [id(0), id(2), id(1)]);
        assert_eq!(area(&splits, id(0)), Area::new(0., 0., 400., 300.));
        assert_eq!(area(&splits, id(2)), Area::new(0., 300., 400., 300.));
        assert_eq!(area(&splits, id(1)), Area::new(400., 0., 400., 600.));
    }

    #[test]
    fn arbitrary_nesting_keeps_every_group_inside_the_one_it_sits_in() {
        let mut splits = Splits::new(id(0));
        splits.split(id(0), Direction::Right, id(1));
        splits.split(id(0), Direction::Down, id(2));
        splits.split(id(1), Direction::Down, id(3));
        splits.split(id(2), Direction::Right, id(4));
        splits.split(id(1), Direction::Right, id(5));
        let areas = splits.areas(frame(), GAP);
        assert_eq!(areas.len(), 6);
        assert_eq!(splits.ids().len(), 6);
        for (group, area) in &areas {
            assert!(area.width >= 0. && area.height >= 0., "{group:?} has room");
            assert!(area.x >= 0. && area.y >= 0., "{group:?} starts inside the frame");
            assert!(area.right() <= 800. + TOLERANCE && area.bottom() <= 600. + TOLERANCE, "{group:?} ends inside it");
        }
        let covered: f32 = areas.iter().map(|(_, area)| area.width * area.height).sum();
        assert!((covered - 800. * 600.).abs() < 1., "every pixel belongs to exactly one group");
        // The deepest group keeps the row of the group it was split from, inside that column.
        let inner = area(&splits, id(4));
        let row = area(&splits, id(2));
        assert_eq!(inner.y, row.y);
        assert_eq!(inner.height, row.height);
        assert!(inner.x >= row.right() - TOLERANCE, "it lands beside the group it was split from");
        assert!(inner.right() <= 400. + TOLERANCE, "inside the column the two of them live in");
    }

    #[test]
    fn removing_a_group_gives_its_room_to_the_groups_it_shared_a_split_with() {
        let mut splits = Splits::new(id(0));
        splits.split(id(0), Direction::Right, id(1));
        splits.split(id(0), Direction::Right, id(2));
        assert_eq!(area(&splits, id(1)), Area::new(400., 0., 400., 600.));
        assert!(splits.remove(id(1)));
        assert_eq!(splits.ids(), [id(0), id(2)]);
        assert_eq!(area(&splits, id(0)), Area::new(0., 0., 400., 600.));
        assert_eq!(area(&splits, id(2)), Area::new(400., 0., 400., 600.));
    }

    #[test]
    fn removing_the_last_group_of_a_split_collapses_it() {
        let mut splits = grid();
        assert_eq!(splits.encode().nodes.len(), 7);
        assert!(splits.remove(id(0)));
        assert_eq!(splits.ids(), [id(2), id(1), id(3)]);
        // The split that held a and c is gone; the one that held b and d still stands.
        assert_eq!(splits.encode().nodes.len(), 5);
        assert_eq!(area(&splits, id(2)), Area::new(0., 0., 800., 300.), "c takes the whole top row");
        assert_eq!(area(&splits, id(1)), Area::new(0., 300., 400., 300.));
        assert_eq!(area(&splits, id(3)), Area::new(400., 300., 400., 300.));
    }

    #[test]
    fn the_last_group_never_leaves() {
        let mut splits = Splits::new(id(0));
        assert!(!splits.remove(id(0)));
        assert!(!splits.remove(id(9)));
        assert_eq!(splits.ids(), [id(0)]);
    }

    #[test]
    fn a_move_takes_its_group_beside_another_and_leaves_the_other_branches_alone() {
        let mut splits = grid();
        let before = splits.areas(frame(), GAP);
        let untouched = |group: GroupId| {
            before.iter().find(|(id, _)| *id == group).map(|(_, area)| *area).expect("the group was there")
        };
        let (b, d, a) = (untouched(id(1)), untouched(id(3)), untouched(id(0)));
        assert!(splits.move_beside(id(2), id(0), Direction::Up));
        assert_eq!(splits.ids(), [id(2), id(0), id(1), id(3)]);
        assert_eq!(area(&splits, id(1)), b, "the row below keeps its room");
        assert_eq!(area(&splits, id(3)), d, "the other column keeps its room");
        assert_eq!(area(&splits, id(0)).height, a.height / 2., "the group it went above gives half its room");
        assert_eq!(area(&splits, id(2)).height, a.height / 2.);
    }

    #[test]
    fn a_move_that_changes_nothing_reports_so() {
        // Two groups side by side: b already is where a move would put it.
        let mut splits = Splits::new(id(0));
        splits.split(id(0), Direction::Right, id(1));
        let before = splits.encode();
        assert!(!splits.move_beside(id(1), id(0), Direction::Right), "already to its right");
        assert!(!splits.move_beside(id(0), id(1), Direction::Left), "already to its left");
        assert!(!splits.move_beside(id(0), id(0), Direction::Right), "a group cannot move beside itself");
        assert!(!splits.move_beside(id(0), id(9), Direction::Right), "an unknown target cannot be moved beside");
        assert_eq!(splits.encode(), before, "nothing moved and nothing changed");
        // One step further is a real move.
        assert!(splits.move_beside(id(0), id(1), Direction::Right));
        assert_eq!(splits.ids(), [id(1), id(0)]);
    }

    #[test]
    fn a_move_onto_a_group_in_another_column_wraps_it() {
        let mut splits = grid();
        // Above b means a new vertical split inside the row b lives in, beside b.
        assert!(splits.move_beside(id(2), id(1), Direction::Up));
        assert_eq!(splits.ids(), [id(0), id(2), id(1), id(3)]);
        assert_eq!(area(&splits, id(2)), Area::new(0., 300., 400., 150.));
        assert_eq!(area(&splits, id(1)), Area::new(0., 450., 400., 150.));
        assert_eq!(area(&splits, id(3)), Area::new(400., 300., 400., 300.), "the other column keeps its room");
        assert_eq!(area(&splits, id(0)), Area::new(0., 0., 800., 300.), "the column c left closes up");
    }

    #[test]
    fn a_move_of_the_only_group_of_a_column_closes_that_column() {
        // a above b in one column, c alone in the next one.
        let columns = [
            Column { share: 0.5, groups: vec![(id(0), 0.5), (id(1), 0.5)] },
            Column { share: 0.5, groups: vec![(id(2), 1.)] },
        ];
        let mut splits = Splits::from_columns(&columns, id(0)).expect("two columns of groups");
        assert_eq!(area(&splits, id(2)), Area::new(400., 0., 400., 600.));
        // Take c out of the second column; the column goes with it and the first one widens.
        assert!(splits.move_beside(id(2), id(0), Direction::Down));
        assert_eq!(splits.ids(), [id(0), id(2), id(1)]);
        assert_eq!(splits.encode().nodes.len(), 4, "one split, three groups");
        assert_eq!(area(&splits, id(0)), Area::new(0., 0., 800., 150.));
        assert_eq!(area(&splits, id(2)), Area::new(0., 150., 800., 150.));
        assert_eq!(area(&splits, id(1)), Area::new(0., 300., 800., 300.), "b keeps the room left below it");
    }

    #[test]
    fn a_divider_moves_the_boundary_between_its_two_children() {
        let mut splits = Splits::new(id(0));
        splits.split(id(0), Direction::Right, id(1));
        let dividers = splits.dividers();
        assert_eq!(dividers.len(), 1);
        assert!(splits.resize(&dividers[0], 0.3));
        assert_eq!(area(&splits, id(0)), Area::new(0., 0., 240., 600.));
        assert_eq!(area(&splits, id(1)), Area::new(240., 0., 560., 600.));
        // A divider never takes all of a child's room.
        assert!(splits.resize(&dividers[0], 1.));
        assert!(area(&splits, id(0)).width > 0.);
        assert!(area(&splits, id(1)).width > 0.);
    }

    #[test]
    fn every_split_of_a_nested_tree_has_its_own_divider() {
        let mut splits = grid();
        assert_eq!(splits.dividers().len(), 3);
        let dividers = splits.dividers();
        // Dividers come in reading order: the window's first, then the left column's, then the right's.
        assert!(splits.resize(&dividers[0], 0.75));
        assert_eq!(area(&splits, id(0)), Area::new(0., 0., 400., 450.));
        assert_eq!(area(&splits, id(2)), Area::new(400., 0., 400., 450.));
        assert_eq!(area(&splits, id(1)), Area::new(0., 450., 400., 150.));
        assert_eq!(area(&splits, id(3)), Area::new(400., 450., 400., 150.));
        // The left column's divider only moves the boundary inside that column.
        assert!(splits.resize(&dividers[1], 0.25));
        assert_eq!(area(&splits, id(0)), Area::new(0., 0., 200., 450.));
        assert_eq!(area(&splits, id(2)), Area::new(200., 0., 600., 450.));
        assert_eq!(area(&splits, id(1)), Area::new(0., 450., 400., 150.), "the other column is untouched");
        assert_eq!(area(&splits, id(3)), Area::new(400., 450., 400., 150.));
    }

    #[test]
    fn neighbours_are_the_groups_touching_the_side_asked_for() {
        let splits = grid();
        assert_eq!(splits.neighbour(frame(), GAP, id(0), Direction::Right), Some(id(2)));
        assert_eq!(splits.neighbour(frame(), GAP, id(0), Direction::Down), Some(id(1)));
        assert_eq!(splits.neighbour(frame(), GAP, id(3), Direction::Left), Some(id(1)));
        assert_eq!(splits.neighbour(frame(), GAP, id(3), Direction::Up), Some(id(2)));
        assert_eq!(splits.neighbour(frame(), GAP, id(0), Direction::Left), None);
        assert_eq!(splits.neighbour(frame(), GAP, id(0), Direction::Up), None);
        assert_eq!(splits.neighbour(frame(), GAP, id(9), Direction::Up), None);
    }

    #[test]
    fn a_neighbour_in_a_column_of_three_is_the_one_the_eye_reaches_first() {
        let mut splits = Splits::new(id(0));
        splits.split(id(0), Direction::Down, id(1));
        splits.split(id(1), Direction::Down, id(2));
        assert_eq!(splits.neighbour(frame(), GAP, id(0), Direction::Down), Some(id(1)));
        assert_eq!(splits.neighbour(frame(), GAP, id(2), Direction::Up), Some(id(1)));
        assert_eq!(splits.neighbour(frame(), GAP, id(1), Direction::Down), Some(id(2)));
    }

    #[test]
    fn focus_follows_the_group_and_falls_to_the_first_one_left() {
        let mut splits = grid();
        assert!(splits.focus(id(3)));
        assert_eq!(splits.focused(), id(3));
        assert!(!splits.focus(id(9)));
        assert_eq!(splits.focused(), id(3));
        assert!(splits.remove(id(3)));
        assert_eq!(splits.focused(), id(0));
        assert_eq!(splits.ids().first(), Some(&id(0)));
    }

    #[test]
    fn a_tree_survives_being_written_down_and_read_back() {
        let mut splits = grid();
        splits.focus(id(3));
        let dividers = splits.dividers();
        splits.resize(&dividers[0], 0.4);
        let flat = splits.encode();
        let restored = Splits::decode(&flat, |_| true).expect("the tree it wrote");
        assert_eq!(restored.ids(), splits.ids());
        assert_eq!(restored.focused(), id(3));
        assert_eq!(restored.encode(), flat);
        for group in splits.ids() {
            assert_eq!(area(&restored, group), area(&splits, group));
        }
    }

    #[test]
    fn a_flat_tree_that_points_at_itself_is_refused() {
        let flat = Flat {
            root: 0,
            focused: 0,
            nodes: vec![
                FlatNode::Split { axis: Axis::Horizontal, children: vec![child(0, 1.), child(1, 1.)] },
                FlatNode::Leaf { group: 0 },
            ],
        };
        assert_eq!(Splits::decode(&flat, |_| true).unwrap_err(), SplitError::Cycle);
    }

    #[test]
    fn a_flat_tree_that_shares_a_node_between_two_parents_is_refused() {
        let flat = Flat {
            root: 0,
            focused: 0,
            nodes: vec![
                FlatNode::Split { axis: Axis::Horizontal, children: vec![child(1, 1.), child(2, 1.)] },
                FlatNode::Leaf { group: 0 },
                FlatNode::Split { axis: Axis::Vertical, children: vec![child(1, 1.), child(3, 1.)] },
                FlatNode::Leaf { group: 1 },
            ],
        };
        assert_eq!(Splits::decode(&flat, |_| true).unwrap_err(), SplitError::RepeatedNode(1));
    }

    #[test]
    fn a_flat_tree_with_a_group_twice_or_an_unknown_group_is_refused() {
        let twice = Flat {
            root: 0,
            focused: 0,
            nodes: vec![
                FlatNode::Split { axis: Axis::Horizontal, children: vec![child(1, 1.), child(2, 1.)] },
                FlatNode::Leaf { group: 0 },
                FlatNode::Leaf { group: 0 },
            ],
        };
        assert_eq!(Splits::decode(&twice, |_| true).unwrap_err(), SplitError::RepeatedGroup(0));
        let unknown = Flat {
            root: 0,
            focused: 0,
            nodes: vec![
                FlatNode::Split { axis: Axis::Horizontal, children: vec![child(1, 1.), child(2, 1.)] },
                FlatNode::Leaf { group: 0 },
                FlatNode::Leaf { group: 7 },
            ],
        };
        assert_eq!(Splits::decode(&unknown, |group| group != 7).unwrap_err(), SplitError::UnknownGroup(7));
    }

    #[test]
    fn a_flat_tree_that_is_not_a_tree_is_refused() {
        assert_eq!(Splits::decode(&Flat { root: 0, focused: 0, nodes: Vec::new() }, |_| true), Err(SplitError::Empty));
        let missing = Flat { root: 4, focused: 0, nodes: vec![FlatNode::Leaf { group: 0 }] };
        assert_eq!(Splits::decode(&missing, |_| true).unwrap_err(), SplitError::MissingNode);
        let alone = Flat {
            root: 0,
            focused: 0,
            nodes: vec![
                FlatNode::Split { axis: Axis::Horizontal, children: vec![child(1, 1.)] },
                FlatNode::Leaf { group: 0 },
            ],
        };
        assert_eq!(Splits::decode(&alone, |_| true).unwrap_err(), SplitError::Arity);
        let weightless = Flat {
            root: 0,
            focused: 0,
            nodes: vec![
                FlatNode::Split { axis: Axis::Horizontal, children: vec![child(1, 0.), child(2, 1.)] },
                FlatNode::Leaf { group: 0 },
                FlatNode::Leaf { group: 1 },
            ],
        };
        assert_eq!(Splits::decode(&weightless, |_| true).unwrap_err(), SplitError::Weight);
        let unused =
            Flat { root: 0, focused: 0, nodes: vec![FlatNode::Leaf { group: 0 }, FlatNode::Leaf { group: 1 }] };
        assert_eq!(Splits::decode(&unused, |_| true).unwrap_err(), SplitError::Unused);
        // A tree whose groups are all there but which points at a group that is not one of them.
        let unfocused = Flat {
            root: 0,
            focused: 7,
            nodes: vec![
                FlatNode::Split { axis: Axis::Horizontal, children: vec![child(1, 1.), child(2, 1.)] },
                FlatNode::Leaf { group: 0 },
                FlatNode::Leaf { group: 1 },
            ],
        };
        assert_eq!(Splits::decode(&unfocused, |group| group < 2).unwrap_err(), SplitError::Focus);
    }

    fn child(node: usize, weight: f32) -> FlatChild {
        FlatChild { node, weight }
    }

    #[test]
    fn the_columns_of_the_workspace_become_a_tree_of_the_same_geometry() {
        let columns = [
            Column { share: 0.5, groups: vec![(id(0), 0.5), (id(1), 0.5)] },
            Column { share: 0.5, groups: vec![(id(2), 1.)] },
        ];
        let splits = Splits::from_columns(&columns, id(2)).expect("two columns of groups");
        assert_eq!(splits.ids(), [id(0), id(1), id(2)]);
        assert_eq!(splits.focused(), id(2));
        assert_eq!(area(&splits, id(0)), Area::new(0., 0., 400., 300.));
        assert_eq!(area(&splits, id(1)), Area::new(0., 300., 400., 300.));
        assert_eq!(area(&splits, id(2)), Area::new(400., 0., 400., 600.));
        // The same arrangement comes back from the layout file it writes.
        let restored = Splits::decode(&splits.encode(), |_| true).expect("its own flat form");
        assert_eq!(restored.encode(), splits.encode());
        for group in splits.ids() {
            assert_eq!(area(&restored, group), area(&splits, group));
        }
    }

    #[test]
    fn the_columns_model_that_cannot_be_a_tree_is_refused() {
        assert!(Splits::from_columns(&[], id(0)).is_none());
        assert!(Splits::from_columns(&[Column { share: 0.5, groups: Vec::new() }], id(0)).is_none());
        assert!(Splits::from_columns(&[Column { share: 0., groups: vec![(id(0), 1.)] }], id(0)).is_none());
        assert!(Splits::from_columns(&[Column { share: 0.5, groups: vec![(id(0), 0.)] }], id(0)).is_none());
        let twice =
            [Column { share: 0.5, groups: vec![(id(0), 1.)] }, Column { share: 0.5, groups: vec![(id(0), 1.)] }];
        assert!(Splits::from_columns(&twice, id(0)).is_none());
        assert!(Splits::from_columns(&[Column { share: 0.5, groups: vec![(id(0), 1.)] }], id(9)).is_none());
    }

    #[test]
    fn a_single_group_needs_no_split_at_all() {
        let splits =
            Splits::from_columns(&[Column { share: 1., groups: vec![(id(4), 1.)] }], id(4)).expect("one group");
        assert!(!splits.is_split());
        assert!(splits.dividers().is_empty());
        assert_eq!(area(&splits, id(4)), frame());
    }

    /// The depth the flat tree is proven at: far past the 64 levels the nested tree used to allow.
    const LEVELS: usize = 512;

    /// Nests one split per level by splitting the last group again, alternating the axis, so every
    /// level holds a split inside the deepest child of the level above it.
    fn ladder(levels: usize) -> Splits {
        let mut splits = Splits::new(id(0));
        let mut at = id(0);
        for level in 0..levels {
            let next = id(level + 1);
            let direction = if level % 2 == 0 { Direction::Right } else { Direction::Down };
            assert!(splits.split(at, direction, next), "level {level}");
            at = next;
        }
        splits
    }

    #[test]
    fn a_ladder_of_512_levels_lays_out_round_trips_moves_resizes_and_removes() {
        let mut splits = ladder(LEVELS);
        assert_eq!(splits.ids().len(), LEVELS + 1);
        assert!(splits.is_split());

        // Laying out: every level has a rectangle inside the frame, and together they still tile it.
        let areas = splits.areas(frame(), GAP);
        assert_eq!(areas.len(), LEVELS + 1);
        for (_, area) in &areas {
            assert!(area.x >= 0. && area.y >= 0. && area.width >= 0. && area.height >= 0.);
            assert!(area.right() <= 800. + TOLERANCE && area.bottom() <= 600. + TOLERANCE);
        }
        let covered: f32 = areas.iter().map(|(_, area)| area.width * area.height).sum();
        let whole = 800. * 600.;
        assert!((covered - whole).abs() <= whole * 0.001, "the levels still tile the frame: {covered}");

        // Serializing: one split and one group per level, and what is written reads back the same.
        let flat = splits.encode();
        assert_eq!(flat.nodes.len(), LEVELS * 2 + 1);
        let restored = Splits::decode(&flat, |group| group <= LEVELS).expect("its own flat form");
        assert_eq!(restored.ids(), splits.ids());
        assert_eq!(restored.encode(), flat, "reading a written tree writes the same tree");
        for group in splits.ids() {
            assert_eq!(area(&restored, group), area(&splits, group));
        }

        // Resizing: the window's own divider moves against the whole frame, and the deepest divider,
        // 511 levels down, still reaches its two groups without the read or the write recursing.
        let dividers = splits.dividers();
        assert_eq!(dividers.len(), LEVELS);
        assert!(splits.resize(&dividers[0], 0.75));
        assert_eq!(area(&splits, id(0)).width, 600.);
        let deepest = dividers.last().cloned().expect("the deepest divider");
        assert_eq!(deepest.depth, LEVELS - 1, "the last divider belongs to the deepest branch");
        assert!(splits.resize(&deepest, 0.9));

        // Moving: the deepest group lands above the first one, and the tree is still one tree.
        assert!(splits.move_beside(id(LEVELS), id(0), Direction::Up));
        assert_eq!(splits.ids().len(), LEVELS + 1);
        assert_eq!(splits.neighbour(frame(), GAP, id(0), Direction::Up), Some(id(LEVELS)));
        assert_eq!(splits.neighbour(frame(), GAP, id(LEVELS), Direction::Down), Some(id(0)));
        let flat = splits.encode();
        let moved = Splits::decode(&flat, |group| group <= LEVELS).expect("the moved tree");
        assert_eq!(moved.encode(), flat);
        assert_eq!(area(&moved, id(LEVELS)), area(&splits, id(LEVELS)));

        // Removing: the group that moved leaves, then the first group, and the rest stays one tree.
        assert!(splits.remove(id(LEVELS)));
        assert!(!splits.has(id(LEVELS)));
        assert_eq!(splits.ids().len(), LEVELS);
        assert!(splits.remove(id(0)));
        assert!(!splits.has(id(0)));
        assert_eq!(splits.ids().len(), LEVELS - 1);
        // Nothing of the removed branches is left in the arena: one slot per split and per group.
        let flat = splits.encode();
        assert_eq!(flat.nodes.len(), 2 * (LEVELS - 1) - 1);
        assert_eq!(Splits::decode(&flat, |group| group <= LEVELS).expect("the pruned tree").encode(), flat);
    }

    #[test]
    fn a_deep_ladder_is_dropped_without_a_recursive_drop() {
        // A block scope drops the tree where it was built; four times the depth shows that neither
        // building nor dropping it walks a call stack that grows with the levels.
        for levels in [LEVELS, LEVELS * 4] {
            let groups = {
                let splits = ladder(levels);
                splits.ids().len()
            };
            assert_eq!(groups, levels + 1);
        }
    }

    #[test]
    fn a_flat_tree_512_levels_deep_is_validated_without_recursing() {
        let flat = ladder(LEVELS).encode();
        assert!(Splits::decode(&flat, |_| true).is_ok(), "no depth is too deep to read");

        // A cycle at the bottom is reported rather than followed: the deepest split points past
        // the tree's root, which is still open on the way down.
        let mut cycle = flat.clone();
        let deepest = cycle.nodes.len().saturating_sub(3);
        if let Some(FlatNode::Split { children, .. }) = cycle.nodes.get_mut(deepest) {
            if let Some(child) = children.last_mut() {
                child.node = 0;
            }
        }
        assert_eq!(Splits::decode(&cycle, |_| true), Err(SplitError::Cycle));

        // Two parents at the bottom sharing a leaf that was read long ago is not a tree either.
        let mut shared = flat.clone();
        if let Some(FlatNode::Split { children, .. }) = shared.nodes.get_mut(deepest) {
            if let Some(child) = children.last_mut() {
                child.node = 1;
            }
        }
        assert_eq!(Splits::decode(&shared, |_| true), Err(SplitError::RepeatedNode(1)));
    }
}
