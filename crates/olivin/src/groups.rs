//! The workspace's ordered groups. Tabs stay in one list so their views and saves move with them.

use gpui::{Pixels, Point, ScrollHandle, anchored, deferred};

use super::layouts::GroupLayout;
use super::note_menu::{menu_item, menu_surface};
use super::*;
use crate::tabs::{TabBar, TabBarEvent, TabLabel, TabMenuEvent};

const MIN_WIDTH: f32 = 240.;
const TAB_MENU_WIDTH: f32 = 240.;
const LINKS_TOGGLE_SPACE: f32 = 36.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct GroupId(usize);

struct Group {
    id: GroupId,
    bar: Entity<TabBar>,
    /// A position in this group's tabs, not an index into the workspace list.
    active: Option<usize>,
    /// Weight in the space left after each group has its minimum width.
    share: f32,
}

pub(super) struct Groups {
    ordered: Vec<Group>,
    focused: GroupId,
    next_id: usize,
    menu: Option<(Target, Point<Pixels>)>,
    scroll: ScrollHandle,
    reveal: bool,
    viewport: f32,
}

impl Group {
    fn new(id: GroupId, share: f32, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let bar = cx.new(TabBar::new);
        cx.subscribe_in(&bar, window, move |workspace, _, event, window, cx| {
            workspace.tab_bar_event(id, *event, window, cx);
        })
        .detach();
        cx.subscribe_in(&bar, window, move |workspace, _, event: &TabMenuEvent, window, cx| {
            workspace.open_tab_menu(id, event, window, cx);
        })
        .detach();
        Self { id, bar, active: None, share }
    }
}

impl Groups {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let focused = GroupId(0);
        Self {
            ordered: vec![Group::new(focused, 1., window, cx)],
            focused,
            next_id: 1,
            menu: None,
            scroll: ScrollHandle::new(),
            reveal: false,
            viewport: 0.,
        }
    }

    pub(super) fn focused(&self) -> GroupId {
        self.focused
    }

    pub(super) fn is_split(&self) -> bool {
        self.ordered.len() > 1
    }

    pub(super) fn minimum_width(&self) -> f32 {
        let count = self.ordered.len();
        MIN_WIDTH * count as f32 + SPLITTER_WIDTH * count.saturating_sub(1) as f32
    }

    fn position(&self, id: GroupId) -> Option<usize> {
        self.ordered.iter().position(|group| group.id == id)
    }

    pub(super) fn active(&self, id: GroupId) -> Option<usize> {
        self.ordered.iter().find(|group| group.id == id)?.active
    }

    pub(super) fn set_active(&mut self, id: GroupId, active: Option<usize>) {
        if let Some(group) = self.ordered.iter_mut().find(|group| group.id == id) {
            group.active = active;
        }
    }

    fn neighbour(&self, id: GroupId, right: bool) -> Option<GroupId> {
        let index = self.position(id)?;
        let next = if right { index + 1 } else { index.checked_sub(1)? };
        self.ordered.get(next).map(|group| group.id)
    }

    fn insert(&mut self, beside: GroupId, right: bool, window: &mut Window, cx: &mut Context<Workspace>) -> GroupId {
        let Some(index) = self.position(beside) else { return self.focused };
        let Some(group) = self.ordered.get_mut(index) else { return self.focused };
        group.share /= 2.;
        let id = GroupId(self.next_id);
        self.next_id += 1;
        let new = Group::new(id, group.share, window, cx);
        self.ordered.insert(index + usize::from(right), new);
        id
    }

    pub(super) fn remove_empty(&mut self, id: GroupId) {
        if self.active(id).is_some() {
            return;
        }
        let neighbour = self.neighbour(id, true).or_else(|| self.neighbour(id, false));
        if let (Some(index), Some(neighbour)) = (self.position(id), neighbour) {
            let removed = self.ordered.remove(index);
            if let Some(group) = self.ordered.iter_mut().find(|group| group.id == neighbour) {
                group.share += removed.share;
            }
            if self.focused == id {
                self.focused = neighbour;
            }
        }
    }

    pub(super) fn focus(&mut self, id: GroupId) {
        if self.focused != id && self.position(id).is_some() {
            let previous = std::mem::replace(&mut self.focused, id);
            self.remove_empty(previous);
        }
    }

    fn resize_pair(&mut self, left: GroupId, fraction: f32) -> bool {
        let Some(index) = self.position(left) else { return false };
        let (before, after) = self.ordered.split_at_mut(index + 1);
        if let (Some(left), Some(right)) = (before.last_mut(), after.first_mut()) {
            let total = left.share + right.share;
            let share = total * fraction;
            if share != left.share {
                left.share = share;
                right.share = total - share;
                return true;
            }
        }
        false
    }
}

#[derive(Clone, Copy)]
enum TabMenuAction {
    Split,
    Move(bool),
    Present,
    Close,
}

const TAB_MENU_ITEMS: [(&str, TabMenuAction); 5] = [
    ("Split right", TabMenuAction::Split),
    ("Move to the group on the right", TabMenuAction::Move(true)),
    ("Move to the group on the left", TabMenuAction::Move(false)),
    ("Start presentation", TabMenuAction::Present),
    ("Close", TabMenuAction::Close),
];

fn tab_menu_items(target: &Target) -> impl Iterator<Item = (&'static str, TabMenuAction)> {
    let note = matches!(target, Target::File(path) if path.kind() == FileKind::Note);
    TAB_MENU_ITEMS.into_iter().filter(move |(_, action)| note || !matches!(action, TabMenuAction::Present))
}

impl Workspace {
    pub(super) fn group_layout(&self) -> (Vec<GroupLayout>, usize) {
        let groups = self.groups.ordered.iter().map(|group| GroupLayout {
            share: group.share,
            tabs: self.tabs.iter().filter(|tab| tab.group == group.id).map(|tab| tab.target.clone()).collect(),
            active: group.active,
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
    ) -> bool {
        let old_tabs = std::mem::take(&mut self.tabs);
        let old_active = self.active.take();
        let old_focus = self.groups.focused;
        let mut ordered = Vec::new();
        let mut selected = None;
        let count = saved.len();
        for (index, group) in saved.into_iter().enumerate() {
            let id = GroupId(self.groups.next_id);
            self.groups.next_id += 1;
            self.groups.focused = id;
            let start = self.tabs.len();
            let mut active = None;
            for (local, target) in group.tabs.into_iter().enumerate() {
                if self.index_of(&target).is_some() {
                    continue;
                }
                let before = self.tabs.len();
                self.show_target(target, window, cx);
                if self.tabs.len() != before && group.active == Some(local) {
                    active = Some(before - start);
                }
            }
            if self.tabs.len() > start {
                let mut built = Group::new(id, group.share, window, cx);
                built.active = active.or(Some(0));
                ordered.push(built);
                if index == focused {
                    selected = Some(id);
                }
            }
        }
        if ordered.is_empty() && startup {
            self.tabs = old_tabs;
            self.active = old_active;
            self.groups.focused = old_focus;
            return false;
        }
        let tabs = std::mem::replace(&mut self.tabs, old_tabs);
        for index in 0..self.tabs.len() {
            self.forget_passage_tab(index);
        }
        self.tabs = tabs;
        if let Some(first) = ordered.first() {
            let focused = selected.unwrap_or(first.id);
            if ordered.len() != count {
                let total: f32 = ordered.iter().map(|group| group.share).sum();
                let equal = 1. / ordered.len() as f32;
                for group in &mut ordered {
                    group.share = if total > 0. { group.share / total } else { equal };
                }
            }
            self.groups.ordered = ordered;
            self.groups.focused = focused;
            self.groups.menu = None;
        } else {
            self.groups = Groups::new(window, cx);
        }
        true
    }

    pub(super) fn tab_indexes(&self, group: GroupId) -> impl Iterator<Item = usize> + '_ {
        self.tabs.iter().enumerate().filter_map(move |(index, tab)| (tab.group == group).then_some(index))
    }

    pub(super) fn tab_index(&self, group: GroupId, local: usize) -> Option<usize> {
        self.tab_indexes(group).nth(local)
    }

    pub(super) fn sync_active_index(&mut self) {
        let group = self.groups.focused;
        self.active = self.groups.active(group).and_then(|local| self.tab_index(group, local));
    }

    pub(super) fn update_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_active_index();
        self.groups.reveal = true;
        if !self.history_hold
            && let Some(tab) = self.active.and_then(|index| self.tabs.get(index))
        {
            self.history.push(tab.target.clone());
        }
        self.focus_active(window, cx);
        self.refresh(cx);
        self.set_links(cx);
        self.set_outline(cx);
        self.set_footnotes(cx);
        self.set_properties(cx);
        if let Some(index) = self.active {
            self.show_embeds(index, cx);
        }
        self.show_mentions(cx);
        self.refresh_unlinked(false, cx);
    }

    pub(super) fn take_group_tab(&mut self, index: usize) -> Tab {
        let tab = self.tabs.remove(index);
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
        self.groups.neighbour(focused, true).unwrap_or_else(|| self.groups.insert(focused, true, window, cx))
    }

    fn focus_group(&mut self, group: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        if group != self.groups.focused {
            self.groups.focus(group);
            self.update_active(window, cx);
            self.layout_changed(cx);
        }
    }

    pub(super) fn focus_neighbour(&mut self, right: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(next) = self.groups.neighbour(self.groups.focused, right) {
            self.focus_group(next, window, cx);
        }
    }

    pub(super) fn move_active_to_group(
        &mut self,
        right: bool,
        split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.active {
            self.move_to_group(index, right, split, window, cx);
        }
    }

    fn move_to_group(&mut self, index: usize, right: bool, split: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(origin) = self.tabs.get(index).map(|tab| tab.group) else { return };
        let destination = if split {
            self.groups.insert(origin, true, window, cx)
        } else {
            self.groups.neighbour(origin, right).unwrap_or_else(|| self.groups.insert(origin, right, window, cx))
        };
        if split && self.tab_indexes(origin).count() == 1 {
            self.focus_group(destination, window, cx);
            return;
        }
        let mut tab = self.take_group_tab(index);
        tab.group = destination;
        self.tabs.push(tab);
        self.groups.remove_empty(origin);
        self.activate(self.tabs.len() - 1, window, cx);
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
                    self.close(index, window, cx);
                }
            }
            TabBarEvent::Move { from, to } => self.move_tab(group, from, to, cx),
            TabBarEvent::NewNote => {
                self.focus_group(group, window, cx);
                self.create_default_note(window, cx);
            }
        }
    }

    fn open_tab_menu(&mut self, group: GroupId, event: &TabMenuEvent, window: &mut Window, cx: &mut Context<Self>) {
        let TabMenuEvent(local, point) = *event;
        if let Some(tab) = self.tab_index(group, local).and_then(|index| self.tabs.get(index)) {
            self.groups.menu = Some((tab.target.clone(), point));
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub(super) fn refresh_group_bars(&self, cx: &mut Context<Self>) {
        for (index, group) in self.groups.ordered.iter().enumerate() {
            let labels = self
                .tabs
                .iter()
                .filter(|tab| tab.group == group.id)
                .map(|tab| TabLabel { title: title(&tab.target), dirty: tab.save.dirty, icon: tab_icon(&tab.kind) })
                .collect();
            let position = self.groups.is_split().then_some(index);
            group.bar.update(cx, |bar, cx| {
                bar.set_group_tabs(labels, group.active, group.id == self.groups.focused, position, cx)
            });
        }
    }

    fn dismiss_tab_menu(&mut self, cx: &mut Context<Self>) {
        if self.groups.menu.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn tab_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (target, position) = self.groups.menu.clone()?;
        let theme = theme(cx).clone();
        let items = tab_menu_items(&target).enumerate().map(|(item, (label, action))| {
            let target = target.clone();
            menu_item(format!("tab-menu-item-{item}"), label, theme.text, &theme).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.dismiss_tab_menu(cx);
                    let Some(index) = this.index_of(&target) else { return };
                    match action {
                        TabMenuAction::Split => this.move_to_group(index, true, true, window, cx),
                        TabMenuAction::Move(right) => this.move_to_group(index, right, false, window, cx),
                        TabMenuAction::Present => {
                            let path = this.tabs.get(index).and_then(Tab::path).cloned();
                            this.start_slides(path, window, cx);
                        }
                        TabMenuAction::Close => this.close(index, window, cx),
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
        let right = if self.links_shown { self.links_width + SPLITTER_WIDTH } else { 0. };
        (f32::from(window.viewport_size().width) - RIBBON_WIDTH - self.sidebar_width - SPLITTER_WIDTH - right).max(0.)
    }

    fn group_widths(&self, window: &Window) -> Vec<f32> {
        let extra = (self.centre_width(window) - self.groups.minimum_width()).max(0.);
        self.groups.ordered.iter().map(|group| MIN_WIDTH + extra * group.share).collect()
    }

    pub(super) fn layout_groups(&mut self, window: &Window) -> Vec<f32> {
        let widths = self.group_widths(window);
        let viewport = self.centre_width(window);
        let resized = std::mem::replace(&mut self.groups.viewport, viewport) != viewport;
        if (std::mem::take(&mut self.groups.reveal) || resized)
            && let Some(index) = self.groups.position(self.groups.focused)
            && let Some(width) = widths.get(index)
        {
            let start = widths.iter().take(index).sum::<f32>() + SPLITTER_WIDTH * index as f32;
            let end = (start + width - viewport).clamp(0., start);
            let position = -f32::from(self.groups.scroll.offset().x);
            self.groups.scroll.set_offset(gpui::point(px(-position.clamp(end, start)), px(0.)));
        }
        widths
    }

    pub(super) fn group_width(&self, id: GroupId, window: &Window) -> Option<f32> {
        self.group_widths(window).get(self.groups.position(id)?).copied()
    }

    pub(super) fn drag_group_splitter(
        &mut self,
        left: GroupId,
        requested: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(right) = self.groups.neighbour(left, true) else { return };
        if let (Some(a), Some(b)) = (self.group_width(left, window), self.group_width(right, window)) {
            let extra = a + b - 2. * MIN_WIDTH;
            if extra > 0. && self.groups.resize_pair(left, ((requested - MIN_WIDTH) / extra).clamp(0., 1.)) {
                self.layout_changed(cx);
                cx.notify();
            }
        }
    }

    pub(super) fn equal_group_splitter(&mut self, left: GroupId, cx: &mut Context<Self>) {
        if self.groups.resize_pair(left, 0.5) {
            self.layout_changed(cx);
        }
        cx.notify();
    }

    fn group_focus_listener(&self, panel: Div, id: GroupId, cx: &Context<Self>) -> Div {
        panel.when(self.groups.is_split(), |panel| {
            panel.capture_any_mouse_down(cx.listener(move |this, _, window, cx| {
                this.focus_group(id, window, cx);
            }))
        })
    }

    fn scroll_group_row(&self, row: Div, id: &'static str) -> AnyElement {
        if self.groups.is_split() {
            // The strips and documents must scroll by the same amount.
            let mut row = row.id(id).overflow_x_scroll().track_scroll(&self.groups.scroll);
            row.style().restrict_scroll_to_axis = Some(true);
            row.into_any_element()
        } else {
            row.overflow_hidden().into_any_element()
        }
    }

    pub(super) fn group_strips(&self, widths: &[f32], cx: &mut Context<Self>) -> AnyElement {
        let split = self.groups.is_split();
        let mut row = div().flex().h_full().flex_1().min_w(px(0.));
        for (index, (group, width)) in self.groups.ordered.iter().zip(widths).enumerate() {
            let strip = div()
                .flex()
                .h_full()
                .when(split, |strip| strip.flex_none().w(px(*width)))
                .when(!split, |strip| strip.flex_1().min_w(px(0.)))
                .when(split && !self.links_shown && index + 1 == self.groups.ordered.len(), |strip| {
                    strip.pr(px(LINKS_TOGGLE_SPACE))
                })
                .child(group.bar.clone());
            row = row.child(self.group_focus_listener(strip, group.id, cx));
            if index + 1 < self.groups.ordered.len() {
                row = row.child(div().flex_none().w(px(SPLITTER_WIDTH)));
            }
        }
        self.scroll_group_row(row, "group-strips")
    }

    pub(super) fn group_documents(&self, widths: &[f32], cx: &mut Context<Self>) -> Div {
        let split = self.groups.is_split();
        let mut row = div().flex().flex_1().min_w(px(0.)).h_full();
        for (index, (group, width)) in self.groups.ordered.iter().zip(widths).enumerate() {
            let tab = group.active.and_then(|local| self.tab_index(group.id, local)).and_then(|i| self.tabs.get(i));
            let document = tab.map(|tab| match &tab.kind {
                TabKind::Note(view) => view.clone().into_any_element(),
                TabKind::Canvas(view) => view.clone().into_any_element(),
                TabKind::Graph(view) => view.clone().into_any_element(),
            });
            let graph = matches!(tab, Some(Tab { kind: TabKind::Graph(_), .. }));
            let selector = if split { format!("group-{index}-document") } else { "document".to_string() };
            let body = div()
                .flex_1()
                .relative()
                .overflow_hidden()
                .child(named(div().size_full(), selector).children(document).when(tab.is_none(), |body| {
                    body.flex()
                        .items_center()
                        .justify_center()
                        .text_color(theme(cx).text_faint)
                        .child(named(div().child("No file is open"), "group-empty"))
                }))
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
                });
            let column = div()
                .flex()
                .flex_col()
                .h_full()
                .overflow_hidden()
                .when(split, |column| column.flex_none().w(px(*width)))
                .when(!split, |column| column.flex_1().min_w(px(0.)))
                .child(self.view_header(tab, group.id == self.groups.focused, cx))
                .child(body);
            let column = self.group_focus_listener(column, group.id, cx);
            row = if split { row.child(column.id(("group", group.id.0))) } else { row.child(column) };
            if index + 1 < self.groups.ordered.len() {
                row = row.child(self.splitter(Splitter::Group(group.id), format!("group-splitter-{index}"), cx));
            }
        }
        div()
            .flex()
            .relative()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .child(self.scroll_group_row(row, "group-documents"))
            .child(self.status_box(cx))
    }

    #[cfg(test)]
    pub(crate) fn tab_menu_labels_for_test(&self) -> Vec<&'static str> {
        self.groups
            .menu
            .as_ref()
            .map_or_else(Vec::new, |(target, _)| tab_menu_items(target).map(|(label, _)| label).collect())
    }

    #[cfg(test)]
    pub(crate) fn groups_for_test(&self) -> (usize, Vec<Vec<String>>) {
        let focused = self.groups.position(self.groups.focused()).unwrap_or_default();
        let groups = self
            .groups
            .ordered
            .iter()
            .map(|group| self.tabs.iter().filter(|tab| tab.group == group.id).map(|tab| title(&tab.target)).collect())
            .collect();
        (focused, groups)
    }
}
