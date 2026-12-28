//! The workspace's ordered groups. Tabs stay in one list so their views and saves move with them.

#[path = "groups/nested.rs"]
mod nested;
#[path = "groups/splits.rs"]
mod splits;

use gpui::{Pixels, Point, ScrollHandle, anchored, deferred};
use olivin_ui::icon;

use super::layouts::GroupLayout;
use super::note_menu::{menu_item, menu_surface};
use super::*;
use crate::tabs::{TabBar, TabBarEvent, TabLabel, TabMenuEvent};

/// What is left of a group the user makes small: enough to grab it again.
const MIN_WIDTH: f32 = 40.;
pub(super) const MIN_HEIGHT: f32 = 40.;
const TAB_MENU_WIDTH: f32 = 240.;
/// The narrowest column of a group whose tabs stand side by side, strip and document together.
const STACK_WIDTH: f32 = 360.;
/// The width of the vertical strip that names one such tab.
const STACK_STRIP_WIDTH: f32 = 28.;
/// The width of the grip that moves a whole group.
const GROUP_HANDLE_WIDTH: f32 = 20.;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(super) struct GroupId(usize);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl GroupId {
    /// The group of a tab that is shown in a window of its own (`detached.rs`). No group has this id: the
    /// strips, the layout and the tab list of the window leave the tab out while its text stays loaded.
    pub(super) const DETACHED: Self = Self(usize::MAX);
}

#[cfg(test)]
impl GroupId {
    pub(super) fn default_for_test() -> Self {
        Self(0)
    }
}

impl Direction {
    fn vertical(self) -> bool {
        matches!(self, Self::Up | Self::Down)
    }

    fn next(self, index: usize) -> Option<usize> {
        match self {
            Self::Right | Self::Down => Some(index + 1),
            Self::Left | Self::Up => index.checked_sub(1),
        }
    }
}

struct Group {
    id: GroupId,
    bar: Entity<TabBar>,
    /// A position in this group's tabs, not an index into the workspace list.
    active: Option<usize>,
    column: usize,
    height: f32,
    /// The group shows its tabs side by side, a vertical strip and a document each; off: one tab bar.
    side_by_side: bool,
    /// The row of stacked tabs, scrolled to the active one.
    stack: ScrollHandle,
    /// The row of stacked tabs must be brought to the active tab in the next frame.
    reveal_stack: bool,
}

struct Column {
    /// Weight in the space left after each column has its minimum width.
    share: f32,
    scroll: ScrollHandle,
}

impl Column {
    fn new(share: f32) -> Self {
        Self { share, scroll: ScrollHandle::new() }
    }
}

pub(super) struct Groups {
    ordered: Vec<Group>,
    columns: Vec<Column>,
    focused: GroupId,
    next_id: usize,
    menu: Option<(GroupId, usize, Point<Pixels>)>,
    scroll: ScrollHandle,
    reveal: bool,
    viewport: (f32, f32),
    nested: Option<splits::Splits>,
    nested_scroll: ScrollHandle,
}

impl Group {
    fn new(id: GroupId, column: usize, height: f32, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let bar = cx.new(TabBar::new);
        cx.subscribe_in(&bar, window, move |workspace, _, event, window, cx| {
            workspace.tab_bar_event(id, *event, window, cx);
        })
        .detach();
        cx.subscribe_in(&bar, window, move |workspace, _, event: &TabMenuEvent, window, cx| {
            workspace.open_tab_menu(id, event, window, cx);
        })
        .detach();
        Self {
            id,
            bar,
            active: None,
            column,
            height,
            side_by_side: false,
            stack: ScrollHandle::new(),
            reveal_stack: false,
        }
    }
}

impl Groups {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let focused = GroupId(0);
        Self {
            ordered: vec![Group::new(focused, 0, 1., window, cx)],
            columns: vec![Column::new(1.)],
            focused,
            next_id: 1,
            menu: None,
            scroll: ScrollHandle::new(),
            reveal: false,
            viewport: (0., 0.),
            nested: None,
            nested_scroll: ScrollHandle::new(),
        }
    }

    pub(super) fn ids(&self) -> Vec<GroupId> {
        self.ordered.iter().map(|group| group.id).collect()
    }

    pub(super) fn focused(&self) -> GroupId {
        self.focused
    }

    /// Whether `id` is a group of the window.
    pub(super) fn has(&self, id: GroupId) -> bool {
        self.position(id).is_some()
    }

    pub(super) fn is_split(&self) -> bool {
        self.ordered.len() > 1
    }

    fn has_columns(&self) -> bool {
        self.columns.len() > 1
    }

    pub(super) fn minimum_width(&self) -> f32 {
        if let Some(tree) = &self.nested {
            return tree.minimum_width(MIN_WIDTH, SPLITTER_WIDTH);
        }
        let count = self.columns.len();
        MIN_WIDTH * count as f32 + SPLITTER_WIDTH * count.saturating_sub(1) as f32
    }

    pub(super) fn position(&self, id: GroupId) -> Option<usize> {
        self.ordered.iter().position(|group| group.id == id)
    }

    /// The column a group stands in.
    pub(super) fn column_of(&self, id: GroupId) -> Option<usize> {
        self.ordered.iter().find(|group| group.id == id).map(|group| group.column)
    }

    pub(super) fn active(&self, id: GroupId) -> Option<usize> {
        self.ordered.iter().find(|group| group.id == id)?.active
    }

    pub(super) fn set_active(&mut self, id: GroupId, active: Option<usize>) {
        if let Some(group) = self.ordered.iter_mut().find(|group| group.id == id) {
            group.active = active;
            group.reveal_stack = true;
        }
    }

    /// Whether the tabs of `id` stand side by side, each with a vertical strip, instead of in one bar.
    pub(super) fn side_by_side(&self, id: GroupId) -> bool {
        self.ordered.iter().find(|group| group.id == id).is_some_and(|group| group.side_by_side)
    }

    pub(super) fn set_side_by_side(&mut self, id: GroupId, side_by_side: bool) {
        if let Some(group) = self.ordered.iter_mut().find(|group| group.id == id)
            && group.side_by_side != side_by_side
        {
            group.side_by_side = side_by_side;
            group.reveal_stack = true;
        }
    }

    fn column_range(&self, column: usize) -> std::ops::Range<usize> {
        self.ordered.partition_point(|group| group.column < column)
            ..self.ordered.partition_point(|group| group.column <= column)
    }

    fn column(&self, column: usize) -> &[Group] {
        self.ordered.get(self.column_range(column)).unwrap_or_default()
    }

    fn vertical_neighbour(&self, index: usize, column: usize, direction: Direction) -> Option<&Group> {
        self.ordered.get(direction.next(index)?).filter(|group| group.column == column)
    }

    fn neighbour(&self, id: GroupId, direction: Direction, window: &Window) -> Option<GroupId> {
        if let Some(tree) = &self.nested {
            let frame = self.geometry(self.viewport.0, centre_height(window))?;
            return tree.neighbour_in(&frame.leaves, id, direction);
        }
        let index = self.position(id)?;
        let column = self.ordered.get(index)?.column;
        if direction.vertical() {
            return Some(self.vertical_neighbour(index, column, direction)?.id);
        }
        let adjacent_column = direction.next(column)?;
        let adjacent = self.column(adjacent_column);
        if adjacent.len() <= 1 {
            return Some(adjacent.first()?.id);
        }
        let origin = self.column(column);
        let height = centre_height(window);
        let mut y = f32::from(self.columns.get(column)?.scroll.offset().y);
        for (group, size) in origin.iter().zip(group_heights(origin, height)) {
            if group.id == id {
                y += size / 2.;
                break;
            }
            y += size + SPLITTER_WIDTH;
        }
        let mut bottom = f32::from(self.columns.get(adjacent_column)?.scroll.offset().y) - SPLITTER_WIDTH / 2.;
        for (group, size) in adjacent.iter().zip(group_heights(adjacent, height)) {
            bottom += size + SPLITTER_WIDTH;
            if y <= bottom {
                return Some(group.id);
            }
        }
        Some(adjacent.last()?.id)
    }

    pub(super) fn insert(
        &mut self,
        beside: GroupId,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> GroupId {
        self.start_nesting(beside, direction);
        if let Some(tree) = self.nested.as_mut() {
            let id = GroupId(self.next_id);
            if !tree.split(beside, direction, id) {
                return self.focused;
            }
            self.next_id += 1;
            self.ordered.push(Group::new(id, 0, 1., window, cx));
            self.order_nested();
            return id;
        }
        let Some(index) = self.position(beside) else { return self.focused };
        let Some(group) = self.ordered.get(index) else { return self.focused };
        let column = group.column;
        let (index, column, height) = if direction.vertical() {
            let height = self.split_row(column, index, centre_height(window));
            (index + usize::from(direction == Direction::Down), column, height)
        } else {
            let Some(source) = self.columns.get_mut(column) else { return self.focused };
            source.share /= 2.;
            let width = source.share;
            let new_column = column + usize::from(direction == Direction::Right);
            let index = self.column_range(new_column).start;
            self.columns.insert(new_column, Column::new(width));
            for group in self.ordered.iter_mut().skip(index) {
                group.column += 1;
            }
            (index, new_column, 1.)
        };
        let id = GroupId(self.next_id);
        self.next_id += 1;
        self.ordered.insert(index, Group::new(id, column, height, window, cx));
        id
    }

    fn split_row(&mut self, column: usize, index: usize, viewport: f32) -> f32 {
        let range = self.column_range(column);
        let local = index - range.start;
        let mut heights = group_heights(self.column(column), viewport);
        if let Some(height) = heights.get_mut(local)
            && *height >= 2. * MIN_HEIGHT + SPLITTER_WIDTH
        {
            let half = (*height - SPLITTER_WIDTH) / 2.;
            *height = half;
            let room = heights.iter().sum::<f32>() + half;
            self.set_row_heights(column, heights, room);
            return half / room;
        }
        self.ordered.get_mut(index).map_or(0.5, |group| {
            group.height /= 2.;
            group.height
        })
    }

    fn set_row_heights(&mut self, column: usize, heights: Vec<f32>, room: f32) {
        let range = self.column_range(column);
        if let Some(groups) = self.ordered.get_mut(range) {
            for (group, height) in groups.iter_mut().zip(heights) {
                group.height = height / room;
            }
        }
    }

    pub(super) fn remove_empty(&mut self, id: GroupId) {
        if self.ordered.len() == 1 || self.active(id).is_some() {
            return;
        }
        if let Some(tree) = self.nested.as_mut() {
            if tree.remove(id) {
                self.order_nested();
            }
            return;
        }
        let Some(index) = self.position(id) else { return };
        let Some(group) = self.ordered.get(index) else { return };
        let column = group.column;
        let vertical = self
            .vertical_neighbour(index, column, Direction::Down)
            .or_else(|| self.vertical_neighbour(index, column, Direction::Up));
        let Some(next) =
            vertical.or_else(|| self.ordered.get(index + 1)).or_else(|| self.ordered.get(index.checked_sub(1)?))
        else {
            return;
        };
        let (next_id, next_column) = (next.id, next.column);
        let removed = self.ordered.remove(index);
        if next_column == column {
            if let Some(group) = self.ordered.iter_mut().find(|group| group.id == next_id) {
                group.height = (group.height + removed.height).min(1.);
            }
        } else {
            let width = self.columns.get(column).map_or(0., |column| column.share);
            if let Some(next) = self.columns.get_mut(next_column) {
                next.share = (next.share + width).min(1.);
            }
            self.columns.remove(column);
            for group in self.ordered.iter_mut().filter(|group| group.column > column) {
                group.column -= 1;
            }
        }
        if self.focused == id {
            self.focused = next_id;
        }
    }

    /// Moves the group `id` beside the group `target`: next to its column, or above or below it in
    /// the same column. The group keeps its tabs; nothing is merged.
    pub(super) fn move_beside(&mut self, id: GroupId, target: GroupId, direction: Direction) -> bool {
        if id == target {
            return false;
        }
        self.start_nesting(target, direction);
        if let Some(tree) = self.nested.as_mut() {
            let changed = tree.move_beside(id, target, direction);
            self.order_nested();
            return changed;
        }
        let (Some(column), Some(destination)) = (self.column_of(id), self.column_of(target)) else {
            return false;
        };
        if direction.vertical() {
            self.move_row(id, target, direction)
        } else {
            self.move_column(column, destination, direction)
        }
    }

    /// Moves a whole column, with its groups and its share of the width, before or after another.
    fn move_column(&mut self, from: usize, to: usize, direction: Direction) -> bool {
        let count = self.columns.len();
        if from == to || from >= count || count != self.column_count() {
            return false;
        }
        let mut rows: Vec<Vec<Group>> = (0..count).map(|_| Vec::new()).collect();
        let mut loose = Vec::new();
        for group in std::mem::take(&mut self.ordered) {
            match rows.get_mut(group.column) {
                Some(row) => row.push(group),
                None => loose.push(group),
            }
        }
        let column = self.columns.remove(from);
        let row = rows.remove(from);
        // Where the column lands once it has left its old place.
        let mut at = to - usize::from(from < to);
        at += usize::from(direction == Direction::Right);
        let at = at.min(rows.len());
        rows.insert(at, row);
        self.columns.insert(at, column);
        self.renumber(rows, loose);
        true
    }

    /// Moves one group into the column of `target`, above or below it.
    fn move_row(&mut self, id: GroupId, target: GroupId, direction: Direction) -> bool {
        let Some(index) = self.position(id) else { return false };
        let Some(anchor) = self.position(target) else { return false };
        let step = usize::from(direction == Direction::Down);
        // Already above or below it: a row that stays where it is needs no frame.
        if index + step == anchor && self.column_of(id) == self.column_of(target) {
            return false;
        }
        let Some(mut group) = self.detach(id) else { return false };
        match (self.position(target), self.column_of(target)) {
            (Some(anchor), Some(column)) => {
                group.column = column;
                self.ordered.insert(anchor + step, group);
                self.even_rows(column);
                true
            }
            _ => {
                // The target left with the column, which cannot happen; keep the group regardless.
                self.ordered.push(group);
                false
            }
        }
    }

    /// How many columns the groups spell out: the count the column vector must have.
    fn column_count(&self) -> usize {
        self.ordered.iter().map(|group| group.column + 1).max().unwrap_or(0)
    }

    /// Takes a group out, closing its column when it was alone there.
    fn detach(&mut self, id: GroupId) -> Option<Group> {
        let index = self.position(id)?;
        let group = self.ordered.remove(index);
        let column = group.column;
        if self.column_range(column).is_empty() {
            if column < self.columns.len() {
                self.columns.remove(column);
                for other in self.ordered.iter_mut().filter(|other| other.column > column) {
                    other.column -= 1;
                }
            }
        } else {
            self.even_rows(column);
        }
        Some(group)
    }

    /// Gives every group of a column the same share of its height.
    fn even_rows(&mut self, column: usize) {
        let range = self.column_range(column);
        let count = range.len();
        if count == 0 {
            return;
        }
        let height = 1. / count as f32;
        if let Some(groups) = self.ordered.get_mut(range) {
            for group in groups {
                group.height = height;
            }
        }
    }

    /// Numbers the groups column by column again, after the columns have moved.
    fn renumber(&mut self, rows: Vec<Vec<Group>>, loose: Vec<Group>) {
        let mut ordered = Vec::new();
        for (column, row) in rows.into_iter().enumerate() {
            for mut group in row {
                group.column = column;
                ordered.push(group);
            }
        }
        ordered.extend(loose);
        self.ordered = ordered;
    }

    pub(super) fn focus(&mut self, id: GroupId) {
        if self.focused != id && self.position(id).is_some() {
            let previous = std::mem::replace(&mut self.focused, id);
            if let Some(tree) = self.nested.as_mut() {
                tree.focus(id);
            }
            self.remove_empty(previous);
        }
    }

    fn resize_columns(&mut self, column: usize, fraction: f32) -> bool {
        let Some((left, after)) = self.columns.get_mut(column..).and_then(|columns| columns.split_first_mut()) else {
            return false;
        };
        let Some(right) = after.first_mut() else { return false };
        let total = left.share + right.share;
        let share = total * fraction;
        if share == left.share {
            return false;
        }
        left.share = share;
        right.share = total - share;
        true
    }
}

pub(super) fn centre_height(window: &Window) -> f32 {
    (f32::from(window.viewport_size().height) - HEADER_HEIGHT).max(0.)
}

fn minimum_column_height(count: usize) -> f32 {
    MIN_HEIGHT * count as f32 + SPLITTER_WIDTH * count.saturating_sub(1) as f32
}

fn group_heights(column: &[Group], height: f32) -> Vec<f32> {
    weighted_heights(&column.iter().map(|group| group.height).collect::<Vec<_>>(), height)
}

pub(super) fn weighted_heights(column: &[f32], height: f32) -> Vec<f32> {
    let room = height - SPLITTER_WIDTH * column.len().saturating_sub(1) as f32;
    if room <= MIN_HEIGHT * column.len() as f32 {
        return vec![MIN_HEIGHT; column.len()];
    }
    if column.len() == 1 {
        return vec![room];
    }
    let mut weights = column.to_vec();
    weights.sort_unstable_by(f32::total_cmp);
    let mut available = room;
    let mut total: f32 = weights.iter().sum();
    // Reserve room for groups at the minimum before dividing the rest proportionally.
    for weight in weights {
        if total <= 0. {
            return vec![room / column.len() as f32; column.len()];
        }
        if weight * available >= MIN_HEIGHT * total {
            break;
        }
        available -= MIN_HEIGHT;
        total -= weight;
    }
    column.iter().map(|weight| (available * weight / total).max(MIN_HEIGHT)).collect()
}

#[test]
fn stacked_groups_reserve_the_minimum_before_sharing_remaining_height() {
    assert_eq!(weighted_heights(&[0., 0.], 600. + SPLITTER_WIDTH), [300., 300.]);
    let height = 600. + MIN_HEIGHT + 2. * SPLITTER_WIDTH;
    assert_eq!(weighted_heights(&[1., 0., 2.], height), [200., MIN_HEIGHT, 400.]);
}

fn normalize<T>(items: &mut [T], weight: impl Fn(&mut T) -> &mut f32) {
    let total: f32 = items.iter_mut().map(|item| *weight(item)).sum();
    if (total - 1.).abs() > f32::EPSILON {
        let equal = 1. / items.len() as f32;
        for item in items {
            let weight = weight(item);
            *weight = if total > 0. { *weight / total } else { equal };
        }
    }
}

#[derive(Clone, Copy)]
enum TabMenuAction {
    DuplicateNote,
    LinkScroll,
    DuplicateView,
    Split(Direction),
    Move(Direction),
    Pin,
    Present,
    Close,
    CloseMany(Many),
}

const TAB_MENU_ITEMS: [(&str, TabMenuAction); 11] = [
    ("Split right", TabMenuAction::Split(Direction::Right)),
    ("Split down", TabMenuAction::Split(Direction::Down)),
    ("Move to the group on the right", TabMenuAction::Move(Direction::Right)),
    ("Move to the group on the left", TabMenuAction::Move(Direction::Left)),
    ("Pin", TabMenuAction::Pin),
    ("Start presentation", TabMenuAction::Present),
    ("Close", TabMenuAction::Close),
    ("Close others", TabMenuAction::CloseMany(Many::Others)),
    ("Close tabs to the right", TabMenuAction::CloseMany(Many::ToTheRight)),
    ("Close all", TabMenuAction::CloseMany(Many::All)),
    ("Duplicate tab", TabMenuAction::DuplicateNote),
];

/// The rows of the menu of a tab that shows `target`: an empty tab has no pin, no split and no presentation.
fn tab_menu_items(target: &Target, pinned: bool) -> impl Iterator<Item = (&'static str, TabMenuAction)> {
    let note = matches!(target, Target::File(path) if path.kind() == FileKind::Note);
    let empty = *target == Target::Empty;
    TAB_MENU_ITEMS
        .into_iter()
        .filter(move |(_, action)| match action {
            TabMenuAction::Present | TabMenuAction::DuplicateNote => note,
            TabMenuAction::Pin | TabMenuAction::Split(_) => !empty,
            _ => true,
        })
        .map(move |(label, action)| (if pinned && label == "Pin" { "Unpin" } else { label }, action))
}

impl Workspace {
    pub(super) fn group_layout(&self) -> (Vec<GroupLayout>, usize) {
        let groups = self.groups.ordered.iter().map(|group| {
            let tabs: Vec<_> = self.tabs.iter().filter(|tab| tab.group == group.id).collect();
            // Indexes count only the tabs that are saved.
            let saved = Target::saved;
            let real: Vec<_> = tabs.iter().filter(|tab| saved(&tab.target)).collect();
            let before = |local: usize| tabs.iter().take(local).filter(|tab| saved(&tab.target)).count();
            let mut notes = std::collections::HashSet::new();
            let repeated_notes = real
                .iter()
                .filter_map(|tab| tab.path())
                .any(|path| path.kind() == FileKind::Note && !notes.insert(path));
            GroupLayout {
                id: Some(group.id),
                repeated_notes,
                share: self.groups.columns.get(group.column).map_or(0., |column| column.share),
                column: group.column,
                height: group.height,
                pinned: real.iter().filter(|tab| tab.pinned).count(),
                side_by_side: group.side_by_side,
                active: group
                    .active
                    .map(before)
                    .map(|at| at.min(real.len().saturating_sub(1)))
                    .filter(|_| !real.is_empty()),
                tabs: real.iter().map(|tab| tab.target.clone()).collect(),
            }
        });
        (groups.collect(), self.groups.position(self.groups.focused).unwrap_or_default())
    }

    pub(super) fn build_groups(
        &mut self,
        saved: Vec<GroupLayout>,
        focused: usize,
        startup: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Vec<Option<GroupId>>> {
        let old_tabs = std::mem::take(&mut self.tabs);
        let old_active = self.active.take();
        let old_focus = self.groups.focused;
        let mut ordered = Vec::new();
        let mut columns = Vec::new();
        let mut previous_column = None;
        let mut selected = None;
        let count = saved.len();
        let mut ids = vec![None; count];
        let column_count = saved.last().map_or(0, |group| group.column + 1);
        for (index, group) in saved.into_iter().enumerate() {
            let id = GroupId(self.groups.next_id);
            self.groups.next_id += 1;
            self.groups.focused = id;
            let start = self.tabs.len();
            let mut active = None;
            for (local, target) in group.tabs.into_iter().enumerate() {
                // Agent tabs use their own history lookup here. Back and forward only visit open tabs.
                if !matches!(target, Target::Agent(_)) && !self.target_exists(&target) {
                    continue;
                }
                let web = matches!(target, Target::Web(_));
                let repeat =
                    web || (group.repeated_notes && target.path().is_some_and(|path| path.kind() == FileKind::Note));
                let index = if let Some(index) = (!repeat).then(|| self.index_in_group(id, &target)).flatten() {
                    index
                } else {
                    if !web
                        && target != Target::Graph
                        && !target.path().is_some_and(|path| matches!(path.kind(), FileKind::Note | FileKind::Canvas))
                        && position(&self.tabs, &target).is_some()
                    {
                        continue;
                    }
                    let index = self.tabs.len();
                    let mut tab = Tab::new(id, target);
                    if let Target::Agent(conversation) = &tab.target {
                        let Some((kind, title)) = self.restore_agent_tab(conversation, window, cx) else { continue };
                        tab.kind = kind;
                        tab.terminal_title = Some(title);
                    }
                    self.tabs.push(tab);
                    index
                };
                if group.active == Some(local) {
                    active = Some(index);
                }
                if local < group.pinned
                    && let Some(tab) = self.tabs.get_mut(index)
                {
                    tab.pinned = true;
                }
            }
            let mut active = active.filter(|&index| self.tab_available(index));
            loop {
                active = active.or_else(|| self.available_tab_indexes(id).next());
                let Some(index) = active else { break };
                if self.load_tab(index, window, cx) {
                    break;
                }
                self.tabs.remove(index);
                active = None;
            }
            if self.tabs.len() > start {
                if previous_column != Some(group.column) {
                    previous_column = Some(group.column);
                    columns.push(Column::new(group.share));
                }
                let mut built = Group::new(id, columns.len() - 1, group.height, window, cx);
                built.active = active.map(|index| index - start);
                built.side_by_side = group.side_by_side;
                ordered.push(built);
                if let Some(slot) = ids.get_mut(index) {
                    *slot = Some(id);
                }
                if index == focused {
                    selected = Some(id);
                }
            }
        }
        if ordered.is_empty() && startup {
            self.tabs = old_tabs;
            self.active = old_active;
            self.groups.focused = old_focus;
            return None;
        }
        let tabs = std::mem::replace(&mut self.tabs, old_tabs);
        for index in 0..self.tabs.len() {
            self.forget_passage_tab(index);
        }
        for tab in &self.tabs {
            if position(&tabs, &tab.target).is_none() {
                self.discard_terminal(tab, cx);
                if let TabKind::Agent(view) = &tab.kind {
                    view.update(cx, |view, cx| view.set_tab(false, cx));
                }
            }
        }
        self.tabs = tabs;
        if let Some(first) = ordered.first() {
            let focused = selected.unwrap_or(first.id);
            if columns.len() != column_count {
                normalize(&mut columns, |column| &mut column.share);
            }
            if ordered.len() != count {
                for column in ordered.chunk_by_mut(|a, b| a.column == b.column) {
                    normalize(column, |group| &mut group.height);
                }
            }
            self.groups.ordered = ordered;
            self.groups.columns = columns;
            self.groups.focused = focused;
            self.groups.menu = None;
        } else {
            let id = GroupId(self.groups.next_id);
            self.groups.ordered = vec![Group::new(id, 0, 1., window, cx)];
            self.groups.columns = vec![Column::new(1.)];
            self.groups.focused = id;
            self.groups.next_id += 1;
            self.groups.menu = None;
        }
        Some(ids)
    }

    pub(super) fn tab_indexes(&self, group: GroupId) -> impl Iterator<Item = usize> + '_ {
        self.tabs.iter().enumerate().filter_map(move |(index, tab)| (tab.group == group).then_some(index))
    }

    pub(super) fn tab_available(&self, index: usize) -> bool {
        self.tabs
            .get(index)
            .is_some_and(|tab| !matches!(tab.target, Target::Panel(panel) if !self.panel_available(panel)))
    }

    pub(super) fn available_tab_indexes(&self, group: GroupId) -> impl Iterator<Item = usize> + '_ {
        self.tab_indexes(group).filter(|&index| self.tab_available(index))
    }

    pub(super) fn tab_index(&self, group: GroupId, local: usize) -> Option<usize> {
        self.tab_indexes(group).nth(local)
    }

    pub(super) fn sync_active_index(&mut self) {
        let group = self.groups.focused;
        self.active = self.groups.active(group).and_then(|local| self.tab_index(group, local));
    }

    /// Keep a view in every shown slot, even in a group that does not have focus.
    pub(super) fn load_shown_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut removed = false;
        let mut at = 0;
        while let Some(group) = self.groups.ordered.get(at) {
            let id = group.id;
            let side_by_side = group.side_by_side;
            let shown = group.active.and_then(|local| self.tab_index(id, local));
            let available =
                shown.filter(|&index| self.tab_available(index)).or_else(|| self.available_tab_indexes(id).next());
            if shown != available {
                let local = available.and_then(|index| self.tab_indexes(id).position(|candidate| candidate == index));
                self.groups.set_active(id, local);
            }
            if let Some(index) = available
                && !self.load_tab(index, window, cx)
            {
                self.take_group_tab(index);
                self.groups.remove_empty(id);
                removed = true;
            } else {
                at += 1;
            }
            if side_by_side {
                // Every tab of a side-by-side group shows its document, so each one is built.
                for index in self.tab_indexes(id).collect::<Vec<_>>() {
                    if self.tab_available(index) {
                        self.load_tab(index, window, cx);
                    }
                }
            }
        }
        if removed {
            self.layout_changed(cx);
        }
    }

    pub(super) fn update_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_shown_tabs(window, cx);
        self.sync_active_index();
        self.groups.reveal = true;
        if !self.history_hold
            && let Some(tab) = self
                .active
                .and_then(|index| self.tabs.get(index))
                .filter(|tab| !matches!(tab.target, Target::Empty | Target::Panel(_)))
        {
            self.history.push(tab.target.clone());
        }
        self.focus_active(window, cx);
        self.refresh(cx);
        self.refresh_authorship(cx);
        self.set_links(cx);
        self.set_outline(cx);
        self.set_footnotes(cx);
        self.set_tags(cx);
        self.set_properties(cx);
        if let Some(index) = self.active {
            self.show_embeds(index, cx);
        }
        self.show_mentions(cx);
        self.refresh_unlinked(false, cx);
        self.emit_active_tab_event();
    }

    /// Forgets the menu of the tabs of `group`: the tab it belonged to is gone.
    pub(super) fn forget_tab_menu(&mut self, group: GroupId) {
        if self.groups.menu.is_some_and(|(shown, _, _)| shown == group) {
            self.groups.menu = None;
        }
    }

    pub(super) fn take_group_tab(&mut self, index: usize) -> Tab {
        let tab = self.tabs.remove(index);
        if self.groups.menu.is_some_and(|(group, _, _)| group == tab.group) {
            self.groups.menu = None;
        }
        let len = self.tab_indexes(tab.group).count() + 1;
        let local = self.tabs.iter().take(index).filter(|other| other.group == tab.group).count();
        let active = active_after_close(len, self.groups.active(tab.group), local);
        self.groups.set_active(tab.group, active);
        tab
    }

    pub(super) fn open_group(&mut self, right: bool, window: &mut Window, cx: &mut Context<Self>) -> GroupId {
        let focused = self.groups.focused;
        if !right {
            return focused;
        }
        self.groups
            .neighbour(focused, Direction::Right, window)
            .unwrap_or_else(|| self.groups.insert(focused, Direction::Right, window, cx))
    }

    pub(super) fn focus_group(&mut self, group: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        if group != self.groups.focused {
            self.groups.focus(group);
            self.update_active(window, cx);
            self.layout_changed(cx);
        }
    }

    /// Puts the group `id` beside the group `target`, across or in its column, and keeps it in view.
    pub(super) fn move_group_beside(
        &mut self,
        id: GroupId,
        target: GroupId,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.groups.move_beside(id, target, direction) {
            return;
        }
        self.focus_group(id, window, cx);
        self.refresh_group_bars(cx);
        self.layout_changed(cx);
        cx.notify();
    }

    pub(super) fn focus_neighbour(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(next) = self.groups.neighbour(self.groups.focused, direction, window) {
            self.focus_group(next, window, cx);
        }
    }

    pub(super) fn move_active_to_group(
        &mut self,
        direction: Direction,
        split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.active {
            self.move_to_group(index, direction, split, window, cx);
        }
    }

    fn move_to_group(
        &mut self,
        index: usize,
        direction: Direction,
        split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(index) else { return };
        let (origin, note) = (tab.group, tab.path().is_some_and(|path| path.kind() == FileKind::Note));
        let neighbour = (!split).then(|| self.groups.neighbour(origin, direction, window)).flatten();
        let destination = neighbour.unwrap_or_else(|| self.groups.insert(origin, direction, window, cx));
        if split && note {
            self.duplicate_note(index, destination, window, cx);
            self.groups.remove_empty(destination);
        } else if split && direction == Direction::Right && self.tab_indexes(origin).count() == 1 {
            self.focus_group(destination, window, cx);
        } else {
            self.move_to_existing_group(index, destination, None, window, cx);
        }
    }

    pub(super) fn move_to_existing_group(
        &mut self,
        index: usize,
        destination: GroupId,
        local: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(index) else { return };
        let origin = tab.group;
        if origin == destination {
            return;
        }
        let parked = tab.parked();
        let target = tab.target.clone();
        if !matches!(target, Target::Web(_)) && self.index_in_group(destination, &target).is_some() {
            self.close(index, window, cx);
            if !parked && let Some(existing) = self.index_in_group(destination, &target) {
                self.activate(existing, window, cx);
            }
            return;
        }
        let mut tab = self.take_group_tab(index);
        tab.group = destination;
        // A pinned tab stays in front, and a tab that is not pinned behind the pinned tabs.
        let place = pins::insert_place(
            tab.pinned,
            self.pinned_count(destination),
            self.tab_indexes(destination).count(),
            local,
        );
        let insert = self.tab_index(destination, place).unwrap_or(self.tabs.len());
        self.tabs.insert(insert, tab);
        self.groups.remove_empty(origin);
        if parked && let Some(active) = self.groups.active(destination) {
            self.groups.set_active(destination, Some(active + usize::from(place <= active)));
            self.sync_active_index();
            self.refresh(cx);
        } else {
            self.activate(insert, window, cx);
        }
        self.layout_changed(cx);
    }

    /// Puts the tab at `index` into `destination` at `place`: the place it takes there.
    pub(super) fn move_tab_into(
        &mut self,
        index: usize,
        destination: GroupId,
        place: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_to_existing_group(index, destination, Some(place), window, cx);
    }

    /// Puts the tab at `index` into a new group beside `beside`.
    pub(super) fn move_tab_to_new(
        &mut self,
        index: usize,
        beside: GroupId,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(origin) = self.tabs.get(index).map(|tab| tab.group) else { return };
        let destination = self.groups.insert(beside, direction, window, cx);
        let mut tab = self.take_group_tab(index);
        tab.group = destination;
        self.tabs.push(tab);
        self.groups.remove_empty(origin);
        self.activate(self.tabs.len() - 1, window, cx);
        self.layout_changed(cx);
    }

    fn tab_bar_event(&mut self, group: GroupId, event: TabBarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TabBarEvent::Activate(local) => {
                if let Some(index) = self.tab_index(group, local) {
                    self.activate(index, window, cx);
                }
            }
            TabBarEvent::Close(local) => {
                if let Some(index) = self.tab_index(group, local) {
                    self.close_tab(index, window, cx);
                }
            }
            TabBarEvent::Unpin(local) => {
                if let Some(index) = self.tab_index(group, local) {
                    self.set_pinned(index, false, cx);
                }
            }
            TabBarEvent::Move { from, to } => self.move_tab(group, from, to, cx),
            TabBarEvent::NewTab => self.new_tab(group, window, cx),
        }
    }

    fn open_tab_menu(&mut self, group: GroupId, event: &TabMenuEvent, window: &mut Window, cx: &mut Context<Self>) {
        let TabMenuEvent(local, point) = *event;
        if self.tab_index(group, local).is_some() {
            self.groups.menu = Some((group, local, point));
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub(super) fn refresh_group_bars(&self, cx: &mut Context<Self>) {
        for (index, group) in self.groups.ordered.iter().enumerate() {
            let tabs = self.tabs.iter().filter(|tab| tab.group == group.id);
            let hidden =
                tabs.clone().position(|tab| matches!(tab.target, Target::Panel(panel) if !self.panel_available(panel)));
            let labels = tabs
                .map(|tab| TabLabel {
                    title: tab.title(),
                    dirty: tab.save.dirty,
                    file_name: tab.path().map(|path| path.file_name().to_owned()),
                    icon: tab_icon(&tab.target),
                    pinned: tab.pinned,
                })
                .collect();
            let position = self.groups.is_split().then_some(index);
            let title_bar = (index == 0
                || self.groups.ordered.get(index - 1).is_some_and(|previous| previous.column != group.column))
            .then_some(&self.title_bar);
            group.bar.update(cx, |bar, cx| {
                bar.set_title_bar(title_bar, cx);
                bar.set_hidden(hidden, cx);
                bar.set_group_tabs(labels, group.active, group.id == self.groups.focused, position, cx);
            });
        }
    }

    pub(super) fn dismiss_tab_menu(&mut self, cx: &mut Context<Self>) {
        if self.groups.menu.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn tab_menu_open(&self) -> bool {
        self.groups.menu.is_some()
    }

    fn actions_for_tab(&self, tab: &Tab) -> impl Iterator<Item = (&'static str, TabMenuAction)> {
        let toggle = matches!(&tab.kind, TabKind::Note(_))
            && self.tabs.iter().any(|peer| {
                !std::ptr::eq(peer, tab) && peer.target == tab.target && matches!(&peer.kind, TabKind::Note(_))
            });
        let label = if tab.linked_scroll { "Unlink scrolling" } else { "Link scrolling" };
        tab_menu_items(&tab.target, tab.pinned).chain(toggle.then_some((label, TabMenuAction::LinkScroll))).chain(
            (tab.target == Target::Graph || tab.path().is_some_and(|path| path.kind() == FileKind::Canvas))
                .then_some(("Duplicate to the right", TabMenuAction::DuplicateView)),
        )
    }

    pub(super) fn tab_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (group, local, position) = self.groups.menu?;
        let tab = self.tabs.get(self.tab_index(group, local)?)?;
        let theme = theme(cx).clone();
        let items = self.actions_for_tab(tab).enumerate().map(|(item, (label, action))| {
            menu_item(format!("tab-menu-item-{item}"), label, theme.text, &theme).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.dismiss_tab_menu(cx);
                    let Some(index) = this.tab_index(group, local) else { return };
                    match action {
                        TabMenuAction::Split(direction) => this.move_to_group(index, direction, true, window, cx),
                        TabMenuAction::Move(direction) => this.move_to_group(index, direction, false, window, cx),
                        TabMenuAction::DuplicateView => {
                            let Some(target) = this.tabs.get(index).map(|tab| tab.target.clone()) else { return };
                            if let Some((kind, save)) = this.build_view(&target, false, window, cx) {
                                let destination = this.groups.insert(group, Direction::Right, window, cx);
                                this.push_tab(target, kind, save, destination, window, cx);
                            }
                        }
                        TabMenuAction::LinkScroll => this.toggle_linked_scroll(index, cx),
                        TabMenuAction::DuplicateNote => this.duplicate_note(index, group, window, cx),
                        TabMenuAction::Present => {
                            let path = this.tabs.get(index).and_then(Tab::path).cloned();
                            this.activate(index, window, cx);
                            this.start_slides(path, window, cx);
                        }
                        TabMenuAction::Pin => {
                            let pinned = this.tabs.get(index).is_some_and(|tab| tab.pinned);
                            this.set_pinned(index, !pinned, cx);
                        }
                        TabMenuAction::Close => this.close_tab(index, window, cx),
                        TabMenuAction::CloseMany(many) => this.close_many(index, many, window, cx),
                    }
                },
            ))
        });
        let menu = named(menu_surface(&theme).w(px(TAB_MENU_WIDTH)), "tab-menu")
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.dismiss_tab_menu(cx)))
            .children(items);
        Some(deferred(anchored().position(position).snap_to_window().child(menu)).into_any_element())
    }

    pub(super) fn tab_menu_key(&mut self, event: &gpui::KeyDownEvent, cx: &mut Context<Self>) {
        if self.groups.menu.is_some() && event.keystroke.key == "escape" {
            cx.stop_propagation();
            self.dismiss_tab_menu(cx);
        }
    }

    fn centre_width(&self, window: &Window) -> f32 {
        let right = if self.dock_shown(Side::Right) { self.fitted_width(Side::Right) + SPLITTER_WIDTH } else { 0. };
        let ribbon = if self.ribbon_shown() { RIBBON_WIDTH } else { 0. };
        (f32::from(window.viewport_size().width) - ribbon - self.left_width() - right).max(0.)
    }

    fn group_widths(&self, window: &Window) -> Vec<f32> {
        let extra = (self.centre_width(window) - self.groups.minimum_width()).max(0.);
        self.groups.columns.iter().map(|column| MIN_WIDTH + extra * column.share).collect()
    }

    pub(super) fn layout_groups(&mut self, window: &Window) -> Vec<f32> {
        let widths = self.group_widths(window);
        let (width, height) = (self.centre_width(window), centre_height(window));
        let resized = std::mem::replace(&mut self.groups.viewport, (width, height)) != (width, height);
        if let Some(geometry) = self.groups.geometry(width, height) {
            if std::mem::take(&mut self.groups.reveal) || resized {
                self.groups.reveal_nested(&geometry);
            }
            let widths = geometry.leaves.iter().map(|(_, area)| area.width).collect::<Vec<_>>();
            self.reveal_stacked(&widths);
            return widths;
        }
        if (std::mem::take(&mut self.groups.reveal) || resized)
            && let Some(group) = self.groups.ordered.iter().find(|group| group.id == self.groups.focused)
            && let Some(column_width) = widths.get(group.column)
        {
            let start = widths.iter().take(group.column).sum::<f32>() + SPLITTER_WIDTH * group.column as f32;
            let end = (start + column_width - width).clamp(0., start);
            let position = -f32::from(self.groups.scroll.offset().x);
            self.groups.scroll.set_offset(gpui::point(px(-position.clamp(end, start)), px(0.)));
            self.reveal_group_row(group, height);
        }
        self.reveal_stacked(&widths);
        widths
    }

    fn reveal_group_row(&self, group: &Group, height: f32) {
        let groups = self.groups.column(group.column);
        let Some(column) = self.groups.columns.get(group.column) else { return };
        if minimum_column_height(groups.len()) <= height {
            column.scroll.set_offset(gpui::point(px(0.), px(0.)));
            return;
        }
        let Some(local) = groups.iter().position(|row| row.id == group.id) else { return };
        let start = (MIN_HEIGHT + SPLITTER_WIDTH) * local as f32;
        let end = (start + MIN_HEIGHT - height).clamp(0., start);
        let position = -f32::from(column.scroll.offset().y);
        column.scroll.set_offset(gpui::point(px(0.), px(-position.clamp(end, start))));
    }

    pub(super) fn group_width(&self, id: GroupId, window: &Window) -> Option<f32> {
        if let Some(geometry) = self.groups.geometry(self.centre_width(window), centre_height(window)) {
            return geometry.leaves.iter().find(|(group, _)| *group == id).map(|(_, area)| area.width);
        }
        let column = self.groups.ordered.get(self.groups.position(id)?)?.column;
        self.group_widths(window).get(column).copied()
    }

    pub(super) fn drag_group_splitter(
        &mut self,
        left: GroupId,
        requested: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(column) = self.groups.ordered.iter().find(|group| group.id == left).map(|group| group.column) else {
            return;
        };
        let widths = self.group_widths(window);
        if let (Some(a), Some(b)) = (widths.get(column), widths.get(column + 1)) {
            let extra = a + b - 2. * MIN_WIDTH;
            if extra > 0. && self.groups.resize_columns(column, ((requested - MIN_WIDTH) / extra).clamp(0., 1.)) {
                self.layout_changed(cx);
                cx.notify();
            }
        }
    }

    pub(super) fn equal_group_splitter(&mut self, left: GroupId, cx: &mut Context<Self>) {
        if let Some(column) = self.groups.ordered.iter().find(|group| group.id == left).map(|group| group.column)
            && self.groups.resize_columns(column, 0.5)
        {
            self.layout_changed(cx);
        }
        cx.notify();
    }

    pub(super) fn group_height(&self, id: GroupId, window: &Window) -> Option<f32> {
        if let Some(geometry) = self.groups.geometry(self.centre_width(window), centre_height(window)) {
            return geometry.leaves.iter().find(|(group, _)| *group == id).map(|(_, area)| area.height);
        }
        let column = self.groups.ordered.get(self.groups.position(id)?)?.column;
        let groups = self.groups.column(column);
        let index = groups.iter().position(|group| group.id == id)?;
        group_heights(groups, centre_height(window)).get(index).copied()
    }

    pub(super) fn resize_group_rows(
        &mut self,
        upper: GroupId,
        requested: Option<f32>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.groups.position(upper) else { return };
        let Some(group) = self.groups.ordered.get(index) else { return };
        let column = group.column;
        if self.groups.vertical_neighbour(index, column, Direction::Down).is_none() {
            return;
        }
        let groups = self.groups.column(column);
        let Some(local) = groups.iter().position(|group| group.id == upper) else { return };
        let mut heights = group_heights(groups, centre_height(window));
        let total: f32 = heights.iter().sum();
        let (before, after) = heights.split_at_mut(local + 1);
        let (Some(a), Some(b)) = (before.last_mut(), after.first_mut()) else { return };
        let pair = *a + *b;
        let next = requested.unwrap_or(pair / 2.).clamp(MIN_HEIGHT, pair - MIN_HEIGHT);
        if *a == next {
            return;
        }
        *a = next;
        *b = pair - next;
        self.groups.set_row_heights(column, heights, total);
        self.layout_changed(cx);
        cx.notify();
    }

    fn group_focus_listener(&self, panel: gpui::Stateful<Div>, id: GroupId, cx: &Context<Self>) -> gpui::Stateful<Div> {
        panel.when(self.groups.is_split(), |panel| {
            panel.capture_any_mouse_down(cx.listener(move |this, _, window, cx| {
                this.focus_group(id, window, cx);
            }))
        })
    }

    fn scroll_group_row(&self, row: Div, id: &'static str) -> AnyElement {
        if self.groups.has_columns() {
            // The strips and documents must scroll by the same amount.
            let mut row = row.id(id).overflow_x_scroll().track_scroll(&self.groups.scroll);
            row.style().restrict_scroll_to_axis = Some(true);
            div()
                .relative()
                .flex()
                .flex_1()
                .min_w(px(0.))
                .min_h(px(0.))
                .h_full()
                .child(row)
                .child(olivin_ui::scrollbar(
                    gpui::SharedString::from(format!("{id}-bar")),
                    gpui::Axis::Horizontal,
                    &self.groups.scroll,
                ))
                .into_any_element()
        } else {
            row.overflow_hidden().into_any_element()
        }
    }

    pub(super) fn group_strips(&self, widths: &[f32], right_inset: f32, cx: &mut Context<Self>) -> AnyElement {
        if let Some(geometry) = self.groups.geometry(self.groups.viewport.0, self.groups.viewport.1) {
            return self.nested_strips(geometry, right_inset, cx);
        }
        let mut row = div().flex().h_full().flex_1().min_w(px(0.));
        let mut index = 0;
        for (column, width) in self.groups.ordered.chunk_by(|a, b| a.column == b.column).zip(widths) {
            let Some(group) = column.first() else { continue };
            let last = group.column + 1 == widths.len();
            let width = width - if last { right_inset } else { 0. };
            let strip = self
                .tab_drag
                .strip_bounds(group.id, group.bar.clone(), div().flex().h_full())
                .when(self.groups.has_columns(), |strip| strip.flex_none().w(px(width.max(0.))))
                .when(!self.groups.has_columns(), |strip| strip.flex_1().min_w(px(0.)));
            let strip = named(strip, format!("group-{index}-strip")).child(group.bar.clone());
            row = row.child(self.group_focus_listener(strip, group.id, cx));
            if !last {
                row = row.child(div().flex_none().w(px(SPLITTER_WIDTH)));
            }
            index += column.len();
        }
        self.scroll_group_row(row, "group-strips")
    }

    fn graph_controls_group(&self) -> Option<GroupId> {
        self.groups
            .ordered
            .iter()
            .filter(|group| {
                group
                    .active
                    .and_then(|local| self.tab_index(group.id, local))
                    .and_then(|index| self.tabs.get(index))
                    .is_some_and(|tab| matches!(tab.kind, TabKind::Graph(_)))
            })
            .max_by_key(|group| group.id == self.groups.focused)
            .map(|group| group.id)
    }

    fn group_document(
        &self,
        group: &Group,
        index: usize,
        lower: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let active = group.active.and_then(|local| self.tab_index(group.id, local));
        let tab = active.and_then(|index| self.tabs.get(index));
        // The controls belong to the focused graph when several graphs are visible.
        let graph =
            matches!(tab, Some(Tab { kind: TabKind::Graph(_), .. })) && self.graph_controls_group() == Some(group.id);
        // A group with no tab to show keeps the empty placeholder, stacked or not.
        let body = if group.side_by_side && self.available_tab_indexes(group.id).next().is_some() {
            self.side_by_side_documents(group, index, window, cx)
        } else {
            let document = active.and_then(|index| self.tab_document(index, window, cx));
            let selector =
                if self.groups.is_split() { format!("group-{index}-document") } else { "document".to_string() };
            self.tab_drag.document_bounds(group.id, div().flex_1().relative().overflow_hidden()).child(
                named(div().size_full(), selector).children(document).when(tab.is_none(), |body| {
                    body.flex()
                        .items_center()
                        .justify_center()
                        .text_color(theme(cx).text_faint)
                        .child(named(div().child("No file is open"), "group-empty"))
                }),
            )
        };
        let body = body
            .when(graph, |body| {
                body.child(
                    div()
                        .absolute()
                        .top(px(FLOAT_GAP))
                        .right(px(FLOAT_GAP))
                        .occlude()
                        .track_focus(&self.chrome)
                        .child(self.graph_bar.clone()),
                )
            })
            .when(self.tab_drag.dragging() || self.tab_drag.pressed(cx), |body| {
                // While a tab is dragged the document answers no pointer: no preview, no hover.
                body.child(named(div().absolute().size_full().occlude(), "tab-drag-cover"))
            });
        let pane = self
            .tab_drag
            .pane_bounds(group.id, div().flex().flex_col().overflow_hidden())
            .id(("group", group.id.0))
            .debug_selector(move || format!("group-{index}-pane"))
            .when(lower, |pane| {
                let theme = theme(cx);
                let strip = self.tab_drag.strip_bounds(
                    group.id,
                    group.bar.clone(),
                    div().flex().flex_none().h(px(HEADER_HEIGHT)),
                );
                pane.child(
                    named(strip, format!("group-{index}-strip"))
                        .bg(theme.surface)
                        .border_t_1()
                        .border_color(theme.border)
                        .child(group.bar.clone()),
                )
            })
            .when(!self.tab_header_shown() && !self.groups.is_split(), |pane| {
                // No header carries the chrome's focus, so the pane does.
                pane.track_focus(&self.chrome)
            })
            .child(self.group_header(tab, group.id, index, window, cx))
            .children(tab.and_then(|tab| match &tab.kind {
                TabKind::Base(base) if base.current().is_some() => {
                    Some(Self::base_toolbar(base, false, cx).into_any_element())
                }
                TabKind::Note(view) => self.toolbar_top(group.id, view, window, cx),
                _ => None,
            }))
            .child(body);
        self.group_focus_listener(pane, group.id, cx)
    }

    /// The header of a group's document, with the grip that moves the whole group in front of it.
    fn group_header(
        &self,
        tab: Option<&Tab>,
        id: GroupId,
        index: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let header = self.view_header(tab, id == self.groups.focused, window, cx);
        if !self.groups.is_split() {
            return header;
        }
        div()
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .w_full()
            .child(self.group_handle(id, index, cx))
            .child(div().flex_1().min_w(px(0.)).child(header))
            .into_any_element()
    }

    /// The grip at the left of a group's header: press it and drag to move the whole group.
    fn group_handle(&self, id: GroupId, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx).clone();
        named(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .h_full()
                .w(px(GROUP_HANDLE_WIDTH))
                .text_color(theme.text_faint)
                .hover(|style| style.text_color(theme.text))
                .child(icon(IconName::Gripper))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| this.press_group(id, event.position, cx)),
                ),
            format!("group-{index}-handle"),
        )
        .into_any_element()
    }

    /// The body of one tab, whatever kind of tab it is.
    pub(super) fn tab_document(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = self.tabs.get(index)?;
        Some(match &tab.kind {
            TabKind::Note(view) if tab.detached.is_some() => div()
                .relative()
                .size_full()
                .when_some(self.text_family(), |pane, family| pane.font_family(family))
                .child(view.clone())
                .into_any_element(),
            TabKind::Note(view) => self.toolbar_document(tab.group, view, window, cx).into_any_element(),
            TabKind::Canvas(view) => view.clone().into_any_element(),
            TabKind::Base(base) => self.base_document(base, cx),
            TabKind::Graph(view) => self.graph_document(view, cx),
            TabKind::Web(web) => self.web_document(web, cx),
            TabKind::Widget(tab) => self.widget_document(tab, cx),
            TabKind::Terminal(view) => super::terminal_tab::document(view, cx),
            TabKind::Agent(view) => self.agent_tab_document(view, cx),
            TabKind::Kanban(view) => super::kanban_tab::document(view, cx),
            TabKind::Tasks(tab) => super::task_tab::document(tab, cx),
            TabKind::Git(tab) => self.git_document(tab, cx),
            TabKind::Panel(panel) => self.panel_body(*panel, cx)?,
            TabKind::Empty => self.empty_tab_document(cx),
            TabKind::File(view) => view.clone().into_any_element(),
            TabKind::Parked => return None,
        })
    }

    /// A group whose tabs stand side by side: a vertical strip and a document per tab, in one row
    /// that scrolls from side to side and keeps the active tab in view.
    fn side_by_side_documents(&self, group: &Group, position: usize, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx).clone();
        let (surface_hover, accent, faint) = (theme.surface_hover, theme.accent, theme.text_faint);
        let mut row = div()
            .flex()
            .flex_row()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .h_full()
            .id(("stack", group.id.0))
            .overflow_x_scroll()
            .track_scroll(&group.stack);
        row.style().restrict_scroll_to_axis = Some(true);
        for (local, index) in self.tab_indexes(group.id).enumerate() {
            if !self.tab_available(index) {
                continue;
            }
            let Some(tab) = self.tabs.get(index) else { continue };
            let selected = group.active == Some(local);
            let title = tab.title().replace(['\n', '\r'], " ");
            let dirty = tab.save.dirty;
            let id = group.id;
            let (text, surface) =
                if selected { (theme.text, theme.surface) } else { (theme.text_muted, theme.background) };
            // The title reads down the strip, one character a line: gpui cannot turn text on its side.
            let strip = named(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .flex_none()
                    .gap_1()
                    .w(px(STACK_STRIP_WIDTH))
                    .h_full()
                    .pt(px(6.))
                    .pb(px(4.))
                    .overflow_hidden()
                    .bg(surface)
                    .border_r_1()
                    .border_color(theme.border)
                    .text_color(text)
                    .child(
                        // The title answers the pointer, as the label of a tab in the bar does: the
                        // close button below it stays its own button.
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .flex_1()
                            .w_full()
                            .min_h(px(0.))
                            .overflow_hidden()
                            .text_size(FONT_UI_SMALLER)
                            .cursor_pointer()
                            .hover(move |style| style.bg(surface_hover))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| this.activate(index, window, cx)),
                            )
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(move |this, _, window, cx| this.close_tab(index, window, cx)),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    this.open_tab_menu(id, &TabMenuEvent(local, event.position), window, cx);
                                }),
                            )
                            .children(title.chars().map(|letter| div().child(letter.to_string()))),
                    )
                    .when(dirty, |strip| strip.child(div().flex_none().size(px(4.)).rounded_full().bg(accent)))
                    .child(
                        named(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_none()
                                .size(px(18.))
                                .rounded(RADIUS_S)
                                .cursor_pointer()
                                .hover(move |style| style.bg(surface_hover)),
                            format!("group-{position}-stack-close-{local}"),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| this.close_tab(index, window, cx)))
                        .child(olivin_ui::icon(IconName::Close).size(px(12.)).text_color(faint)),
                    ),
                format!("group-{position}-stack-strip-{local}"),
            );
            let document = named(
                div().flex_1().min_w(px(0.)).h_full().relative().overflow_hidden(),
                format!("group-{position}-stack-document-{local}"),
            )
            // A press on a document makes its tab the one the group shows, before the editor sees it.
            .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                this.focus_group(id, window, cx);
                this.activate(index, window, cx);
            }))
            .children(self.tab_document(index, window, cx));
            let column = named(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_w(px(STACK_WIDTH))
                    .h_full()
                    .overflow_hidden()
                    .child(strip)
                    .child(document),
                format!("group-{position}-stack-tab-{local}"),
            );
            row = row.child(column);
        }
        self.tab_drag.document_bounds(group.id, div().flex_1().relative().overflow_hidden()).child(row)
    }

    /// Switches the focused group between one tab bar and a strip and a document per tab.
    pub(super) fn toggle_stacked_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let group = self.groups.focused();
        let side_by_side = !self.groups.side_by_side(group);
        self.groups.set_side_by_side(group, side_by_side);
        // Every tab of a stacked group shows its document, so each view is built now.
        self.load_shown_tabs(window, cx);
        self.report(if side_by_side { "Stacked tabs" } else { "Standard tabs" }, cx);
        self.layout_changed(cx);
        cx.notify();
    }

    /// Scrolls every stacked group that changed its active tab to that tab's column.
    fn reveal_stacked(&mut self, widths: &[f32]) {
        let reveals: Vec<(GroupId, f32)> = self
            .groups
            .ordered
            .iter()
            .filter(|group| group.side_by_side && group.reveal_stack)
            .map(|group| {
                let count = self.tab_indexes(group.id).count() as f32;
                let at = group.active.unwrap_or_default() as f32;
                let width = widths.get(group.column).copied().unwrap_or(self.groups.viewport.0);
                let limit = (count * STACK_WIDTH - width).max(0.);
                (group.id, (at * STACK_WIDTH).min(limit))
            })
            .collect();
        for (id, offset) in reveals {
            if let Some(group) = self.groups.ordered.iter_mut().find(|group| group.id == id) {
                group.reveal_stack = false;
                group.stack.set_offset(Point { x: px(-offset), y: px(0.) });
            }
        }
    }

    pub(super) fn group_documents(&self, widths: &[f32], window: &Window, cx: &mut Context<Self>) -> Div {
        const STATUS_HEIGHT: f32 = 24.;
        let footer = self.tabs.iter().enumerate().any(|(index, tab)| {
            matches!(tab.kind, TabKind::Web(_) | TabKind::Widget(_) | TabKind::Terminal(_))
                && self.tab_is_shown(index, tab)
        });
        let status = self.status_box(footer, STATUS_HEIGHT, cx);
        let height = (centre_height(window) - if footer && status.is_some() { STATUS_HEIGHT } else { 0. }).max(0.);
        if let Some(geometry) = self.groups.geometry(self.centre_width(window), height) {
            return div()
                .relative()
                .flex()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .flex_col()
                .bg(olivin_ui::theme(cx).background)
                .child(self.nested_documents(geometry, window, cx))
                .children(status);
        }
        let mut row =
            div().relative().flex().flex_1().min_w(px(0.)).min_h(px(0.)).h_full().bg(olivin_ui::theme(cx).background);
        let mut index = 0;
        for (column, width) in self.groups.ordered.chunk_by(|a, b| a.column == b.column).zip(widths) {
            let Some(first) = column.first() else { continue };
            let stacked = column.len() > 1;
            let stack = div()
                .flex()
                .flex_col()
                .h_full()
                .overflow_hidden()
                .when(self.groups.has_columns(), |stack| stack.flex_none().w(px(*width)))
                .when(!self.groups.has_columns(), |stack| stack.flex_1().min_w(px(0.)));
            let mut stack = stack.id(("column", first.id.0));
            let scrolling =
                self.groups.columns.get(first.column).filter(|_| height < minimum_column_height(column.len()));
            if let Some(column) = scrolling {
                stack = stack.overflow_y_scroll().track_scroll(&column.scroll);
                stack.style().restrict_scroll_to_axis = Some(true);
            }
            for (local, (group, h)) in column.iter().zip(group_heights(column, height)).enumerate() {
                let pane = self
                    .group_document(group, index, local > 0, window, cx)
                    .when(stacked, |pane| pane.flex_none().h(px(h)))
                    .when(!stacked, |pane| pane.h_full().min_h(px(MIN_HEIGHT)));
                stack = stack.child(pane);
                if local + 1 < column.len() {
                    stack = stack.child(self.splitter(
                        Splitter::GroupRow(group.id),
                        format!("group-row-splitter-{index}"),
                        cx,
                    ));
                }
                index += 1;
            }
            row = row.child(stack).when_some(scrolling, |row, column| {
                row.child(olivin_ui::scrollbar(("column-bar", first.id.0), gpui::Axis::Vertical, &column.scroll))
            });
            if first.column + 1 < widths.len() {
                let column = first.column;
                row = row.child(self.splitter(Splitter::Group(first.id), format!("group-splitter-{column}"), cx));
            }
        }
        div()
            .flex()
            .relative()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex_col()
            .child(self.scroll_group_row(row, "group-documents"))
            .children(status)
    }

    #[cfg(test)]
    pub(crate) fn tab_menu_labels_for_test(&self) -> Vec<&'static str> {
        self.groups
            .menu
            .and_then(|(group, local, _)| self.tabs.get(self.tab_index(group, local)?))
            .map_or_else(Vec::new, |tab| self.actions_for_tab(tab).map(|(label, _)| label).collect())
    }

    /// The titles of the pinned tabs of each group.
    #[cfg(test)]
    pub(crate) fn pinned_for_test(&self) -> Vec<Vec<String>> {
        let pinned = |group: &Group| {
            self.tabs.iter().filter(|tab| tab.group == group.id && tab.pinned).map(Tab::title).collect()
        };
        self.groups.ordered.iter().map(pinned).collect()
    }

    #[cfg(test)]
    pub(crate) fn groups_for_test(&self) -> (usize, Vec<Vec<String>>) {
        let focused = self.groups.position(self.groups.focused()).unwrap_or_default();
        let groups = self
            .groups
            .ordered
            .iter()
            .map(|group| self.tabs.iter().filter(|tab| tab.group == group.id).map(Tab::title).collect())
            .collect();
        (focused, groups)
    }

    /// Whether each group shows its tabs side by side.
    #[cfg(test)]
    pub(crate) fn side_by_side_for_test(&self) -> Vec<bool> {
        self.groups.ordered.iter().map(|group| group.side_by_side).collect()
    }

    /// How far each group's row of stacked tabs is scrolled, in pixels.
    #[cfg(test)]
    pub(crate) fn stack_offset_for_test(&self) -> Vec<f32> {
        self.groups.ordered.iter().map(|group| f32::from(group.stack.offset().x)).collect()
    }
}
