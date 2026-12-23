//! Pinned tabs, closing many tabs at once, the tabs closed lately and the new tab.
//! Contract: `docs/contracts.md`, "pinned tabs, closing many tabs, a closed tab again, a new tab".

use std::collections::VecDeque;

use super::*;

/// How many closed tabs are remembered.
const CLOSED: usize = 20;

/// Which tabs of a group a command closes, besides the pinned ones.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Many {
    Others,
    ToTheRight,
    All,
}

/// A tab that was closed: what it showed, its group and its place in the strip.
struct Closed {
    target: Target,
    group: GroupId,
    place: usize,
}

/// The last tabs closed, the newest at the back.
#[derive(Default)]
pub(super) struct ClosedTabs(VecDeque<Closed>);

impl ClosedTabs {
    fn push(&mut self, closed: Closed) {
        if self.0.len() == CLOSED {
            self.0.pop_front();
        }
        self.0.push_back(closed);
    }

    /// A file that is gone is not brought back.
    pub(super) fn forget(&mut self, path: &VaultPath) {
        self.0.retain(|closed| !closed.target.path().is_some_and(|tab| below(tab, path)));
    }
}

/// The place, among the tabs of a group, where a tab is put that comes from outside the group (`local`:
/// the place asked for, none for the end): the pinned tabs stay in front.
pub(super) fn insert_place(pinned_tab: bool, pinned: usize, count: usize, local: Option<usize>) -> usize {
    let local = local.unwrap_or(count);
    if pinned_tab { local.min(pinned) } else { local.max(pinned).min(count) }
}

impl Workspace {
    pub(super) fn pinned_count(&self, group: GroupId) -> usize {
        self.tabs.iter().filter(|tab| tab.group == group && tab.pinned).count()
    }

    /// The place `to` of the tab at place `from` of a group, moved to the border of the pinned tabs
    /// when it is on the wrong side of it.
    pub(super) fn pin_border(&self, group: GroupId, from: usize, to: usize) -> usize {
        let pinned = self.pinned_count(group);
        if self.tab_index(group, from).and_then(|index| self.tabs.get(index)).is_some_and(|tab| tab.pinned) {
            to.min(pinned.saturating_sub(1))
        } else {
            to.max(pinned)
        }
    }

    /// Pins or unpins the tab: it goes behind the last pinned tab of its group.
    pub(super) fn set_pinned(&mut self, index: usize, pinned: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        if tab.target == Target::Empty || tab.pinned == pinned {
            return;
        }
        tab.pinned = pinned;
        let group = tab.group;
        let Some(from) = self.tab_indexes(group).position(|other| other == index) else { return };
        // Pinned: the last place of the pinned tabs. Unpinned: the first place behind them.
        self.move_tab(group, from, self.pinned_count(group) - usize::from(pinned), cx);
        self.refresh(cx);
        self.layout_changed(cx);
    }

    pub(super) fn toggle_pin(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.active
            && let Some(pinned) = self.tabs.get(index).map(|tab| tab.pinned)
        {
            self.set_pinned(index, !pinned, cx);
        }
    }

    /// Closes the tab as "Close" does, unless it is pinned; remembers it for "Reopen closed tab".
    pub(super) fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index).filter(|tab| !tab.pinned) else { return };
        let place = self.tab_indexes(tab.group).position(|other| other == index).unwrap_or_default();
        let closed = Closed { target: tab.target.clone(), group: tab.group, place };
        let count = self.tabs.len();
        self.close(index, window, cx);
        if self.tabs.len() < count && !matches!(closed.target, Target::Empty | Target::Panel(_) | Target::Terminal(_)) {
            self.closed.push(closed);
        }
    }

    /// Closes tabs of the group of the tab at `index`: `many` of them, but not the pinned ones.
    pub(super) fn close_many(&mut self, index: usize, many: Many, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.tabs.get(index).map(|tab| tab.group) else { return };
        let Some(anchor) = self.tab_indexes(group).position(|other| other == index) else { return };
        let doomed: Vec<_> = self
            .tab_indexes(group)
            .enumerate()
            .filter(|(local, _)| match many {
                Many::Others => *local != anchor,
                Many::ToTheRight => *local > anchor,
                Many::All => true,
            })
            .map(|(_, other)| other)
            .collect();
        if many == Many::Others {
            self.activate(index, window, cx);
        }
        let count = self.tabs.len();
        for other in doomed {
            if let Some(other) = other.checked_sub(count.saturating_sub(self.tabs.len())) {
                self.close_tab(other, window, cx);
            }
        }
    }

    /// The command form of `close_many`: for the active tab.
    pub(super) fn close_many_of_active(&mut self, many: Many, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.active {
            self.close_many(index, many, window, cx);
        }
    }

    /// Opens the tab closed last again: in its group at its place, else as the last tab of the active group.
    pub(super) fn reopen_closed_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(closed) = self.closed.0.pop_back() {
            let kept = self.groups.has(closed.group);
            let group = if kept { closed.group } else { self.groups.focused() };
            if !self.target_exists(&closed.target)
                || (!matches!(closed.target, Target::Web(_)) && self.index_in_group(group, &closed.target).is_some())
            {
                continue;
            }
            self.focus_group(group, window, cx);
            let count = self.tabs.len();
            if let Target::Web(address) = &closed.target {
                self.push_web(address, window, cx);
            } else {
                match self.tab_of(&closed.target) {
                    // A note that is open in another group is shown here too.
                    Some(source) if closed.target.path().is_some_and(|path| path.kind() == FileKind::Note) => {
                        self.duplicate_note(source, group, window, cx);
                    }
                    Some(_) => continue,
                    None => self.show_target(closed.target, window, cx),
                }
            }
            if self.tabs.len() == count {
                continue;
            }
            let last = self.tab_indexes(group).count() - 1;
            self.move_tab(group, last, if kept { closed.place } else { last }, cx);
            return;
        }
    }

    /// An empty tab in the group, or the one it has.
    pub(super) fn new_tab(&mut self, group: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.index_in_group(group, &Target::Empty) {
            return self.activate(index, window, cx);
        }
        self.push_tab(Target::Empty, TabKind::Empty, SaveState::default(), group, window, cx);
    }

    /// Takes the empty tab out of `group` when it is the active tab and `target` is a file or the graph that
    /// takes its place; returns where in `tabs` the new tab goes.
    pub(super) fn take_empty_tab(&mut self, group: GroupId, target: &Target) -> usize {
        let empty = self.groups.active(group).and_then(|local| self.tab_index(group, local)).filter(|index| {
            *target != Target::Empty && self.tabs.get(*index).is_some_and(|tab| tab.target == Target::Empty)
        });
        let Some(index) = empty else { return self.tabs.len() };
        let local = self.tab_indexes(group).position(|other| other == index).unwrap_or_default();
        self.take_group_tab(index);
        self.tab_index(group, local).unwrap_or(self.tabs.len())
    }
}

#[cfg(test)]
impl Workspace {
    /// How many closed tabs are remembered.
    pub(crate) fn closed_for_test(&self) -> usize {
        self.closed.0.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_from_outside_goes_to_the_right_side_of_the_border() {
        // Two pinned tabs, three tabs in all.
        assert_eq!(insert_place(true, 2, 3, None), 2);
        assert_eq!(insert_place(true, 2, 3, Some(0)), 0);
        assert_eq!(insert_place(true, 2, 3, Some(3)), 2);
        assert_eq!(insert_place(false, 2, 3, None), 3);
        assert_eq!(insert_place(false, 2, 3, Some(0)), 2);
        assert_eq!(insert_place(false, 2, 3, Some(1)), 2);
        assert_eq!(insert_place(false, 2, 3, Some(9)), 3);
        assert_eq!(insert_place(true, 0, 0, None), 0);
    }

    #[test]
    fn the_oldest_closed_tab_is_forgotten_after_twenty() {
        let mut closed = ClosedTabs::default();
        let group = GroupId::default_for_test();
        for place in 0..21 {
            closed.push(Closed { target: Target::Graph, group, place });
        }
        assert_eq!(closed.0.len(), CLOSED);
        assert_eq!(closed.0.front().map(|closed| closed.place), Some(1));
        assert_eq!(closed.0.back().map(|closed| closed.place), Some(20));
    }
}
