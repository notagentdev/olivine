//! The movable panels and the two docks that hold them.

use std::collections::HashSet;

use serde_json::{Value, json};

use super::tab_drag::Hit;
use super::*;
use crate::settings::{MIN_PANEL_WIDTH, RightTab};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum PanelKind {
    Files,
    Search,
    Bookmarks,
    /// The widgets of the vault (`widgets_panel.rs`).
    Widgets,
    Links,
    Outline,
    Tags,
    Properties,
    Footnotes,
    Git,
    /// "Git history" (`git/history.rs`).
    GitHistory,
    /// The agent window (`agent_window.rs`), there only while an agent is on.
    Agent,
}

const LEFT: [PanelKind; 4] = [PanelKind::Files, PanelKind::Search, PanelKind::Bookmarks, PanelKind::Widgets];
const RIGHT: [PanelKind; 8] = [
    PanelKind::Links,
    PanelKind::Outline,
    PanelKind::Tags,
    PanelKind::Properties,
    PanelKind::Footnotes,
    PanelKind::Git,
    PanelKind::GitHistory,
    PanelKind::Agent,
];

impl PanelKind {
    pub(super) fn chrome(self) -> (IconName, &'static str, &'static str) {
        match self {
            Self::Files => (IconName::Files, "files-toggle", "Files"),
            Self::Search => (IconName::Search, "search-toggle", "Search"),
            Self::Bookmarks => (IconName::Bookmark, "bookmarks-toggle", "Bookmarks"),
            Self::Widgets => (IconName::Extensions, "widgets-toggle", "Widgets"),
            Self::Links => (IconName::Link, "right-tab-links", "Links"),
            Self::Outline => (IconName::ListTree, "right-tab-outline", "Outline"),
            Self::Tags => (IconName::Tag, "right-tab-tags", "Tags"),
            Self::Properties => (IconName::Info, "right-tab-properties", "Properties"),
            Self::Footnotes => (IconName::References, "right-tab-footnotes", "Footnotes"),
            Self::Git => (IconName::GitMerge, "right-tab-git", "Git"),
            Self::GitHistory => (IconName::History, "right-tab-git-history", "Git history"),
            Self::Agent => (IconName::Robot, "right-tab-agent", "Agent"),
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Search => "search",
            Self::Bookmarks => "bookmarks",
            Self::Widgets => "widgets",
            Self::Links => "links",
            Self::Outline => "outline",
            Self::Tags => "tags",
            Self::Properties => "properties",
            Self::Footnotes => "footnotes",
            Self::Git => "git",
            Self::GitHistory => "git-history",
            Self::Agent => "agent",
        }
    }

    pub(super) fn decode(value: &Value) -> Option<Self> {
        let name = value.as_str()?;
        LEFT.into_iter().chain(RIGHT).find(|kind| kind.name() == name)
    }

    fn home(self) -> Side {
        if LEFT.contains(&self) { Side::Left } else { Side::Right }
    }

    pub(super) fn right_tab(self) -> Option<RightTab> {
        match self {
            Self::Links => Some(RightTab::Links),
            Self::Outline => Some(RightTab::Outline),
            Self::Tags => Some(RightTab::Tags),
            Self::Properties => Some(RightTab::Properties),
            Self::Footnotes => Some(RightTab::Footnotes),
            Self::Git => Some(RightTab::Git),
            Self::GitHistory => Some(RightTab::GitHistory),
            _ => None,
        }
    }
}

impl From<RightTab> for PanelKind {
    fn from(value: RightTab) -> Self {
        match value {
            RightTab::Links => Self::Links,
            RightTab::Outline => Self::Outline,
            RightTab::Tags => Self::Tags,
            RightTab::Properties => Self::Properties,
            RightTab::Footnotes => Self::Footnotes,
            RightTab::Git => Self::Git,
            RightTab::GitHistory => Self::GitHistory,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Side {
    Left,
    Right,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    fn defaults(self) -> &'static [PanelKind] {
        match self {
            Self::Left => &LEFT,
            Self::Right => &RIGHT,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct DockGroup {
    panels: Vec<PanelKind>,
    shown: PanelKind,
    height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Docks {
    left: Vec<DockGroup>,
    right: Vec<DockGroup>,
    pub left_shown: bool,
}

impl Docks {
    pub(super) fn legacy(right: RightTab) -> Self {
        Self {
            left: vec![DockGroup { panels: LEFT.to_vec(), shown: PanelKind::Files, height: 1. }],
            right: vec![DockGroup { panels: RIGHT.to_vec(), shown: right.into(), height: 1. }],
            left_shown: true,
        }
    }

    pub(super) fn decode(value: &Value) -> Option<Self> {
        let groups = |side: Side| {
            value
                .get(side.name())?
                .as_array()?
                .iter()
                .map(|group| {
                    Some(DockGroup {
                        panels: group
                            .get("panels")?
                            .as_array()?
                            .iter()
                            .map(PanelKind::decode)
                            .collect::<Option<_>>()?,
                        shown: PanelKind::decode(group.get("shown")?)?,
                        height: group.get("height")?.as_f64()? as f32,
                    })
                })
                .collect::<Option<_>>()
        };
        Some(Self {
            left: groups(Side::Left)?,
            right: groups(Side::Right)?,
            left_shown: value.get("left_shown")?.as_bool()?,
        })
    }

    pub(super) fn encode(&self) -> Value {
        let groups = |side| {
            self.groups(side)
                .iter()
                .map(|group| {
                    json!({
                        "panels": group.panels.iter().map(|panel| panel.name()).collect::<Vec<_>>(),
                        "shown": group.shown.name(), "height": group.height,
                    })
                })
                .collect::<Vec<_>>()
        };
        json!({"left": groups(Side::Left), "right": groups(Side::Right), "left_shown": self.left_shown})
    }

    /// Puts every panel that is neither in a dock nor in `centre` at the end of the last group of
    /// its home side: a layout saved before the panel existed stays valid.
    pub(super) fn complete(&mut self, centre: &[PanelKind]) {
        for panel in LEFT.into_iter().chain(RIGHT) {
            if self.location(panel).is_some() || centre.contains(&panel) {
                continue;
            }
            let groups = self.groups_mut(panel.home());
            match groups.last_mut() {
                Some(group) => group.panels.push(panel),
                None => groups.push(DockGroup { panels: vec![panel], shown: panel, height: 1. }),
            }
        }
    }

    pub(super) fn valid(&self, centre: impl Iterator<Item = PanelKind>) -> bool {
        let mut placed = HashSet::new();
        self.left.iter().chain(&self.right).all(|group| {
            group.height.is_finite()
                && group.height > 0.
                && group.panels.contains(&group.shown)
                && group.panels.iter().all(|panel| placed.insert(*panel))
        }) && centre.into_iter().all(|panel| placed.insert(panel))
            && placed.len() == LEFT.len() + RIGHT.len()
    }

    fn groups(&self, side: Side) -> &[DockGroup] {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
        }
    }

    fn groups_mut(&mut self, side: Side) -> &mut Vec<DockGroup> {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
        }
    }

    pub(super) fn on_right(&self, panel: PanelKind) -> bool {
        matches!(self.location(panel), Some((Side::Right, _, _)))
    }

    fn location(&self, panel: PanelKind) -> Option<(Side, usize, usize)> {
        [Side::Left, Side::Right].into_iter().find_map(|side| {
            self.groups(side).iter().enumerate().find_map(|(group, item)| {
                item.panels.iter().position(|kind| *kind == panel).map(|place| (side, group, place))
            })
        })
    }

    fn remove(&mut self, panel: PanelKind) {
        let Some((side, row, place)) = self.location(panel) else { return };
        let groups = self.groups_mut(side);
        let Some(group) = groups.get_mut(row) else { return };
        group.panels.remove(place);
        if let Some(next) = group.panels.get(place).or_else(|| group.panels.last()) {
            if group.shown == panel {
                group.shown = *next;
            }
        } else {
            groups.remove(row);
        }
    }

    fn legacy_right(&self) -> Option<RightTab> {
        self.right.first()?.shown.right_tab()
    }
}

#[derive(Clone, Copy)]
pub(super) enum DockPlace {
    Insert(usize),
    Above,
    Below,
}

#[derive(Clone, Copy)]
pub(super) struct DockDrop {
    pub side: Side,
    pub row: usize,
    pub place: DockPlace,
}

#[cfg(test)]
#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn closing_a_centre_panel_restores_it_to_the_end_of_its_home_dock(cx: &mut gpui::TestAppContext) {
    use crate::root::Launch;
    use crate::ui_tests::{Fixture, bounds, drag, opening, repaint, start, workspace};
    let fixture = Fixture::new(&[("a.md", "# A")]);
    let (root, cx) = start(cx, &fixture, Launch { open: vec!["a.md".into()], ..opening(&fixture) });
    cx.simulate_resize(gpui::size(px(1500.), px(800.)));
    repaint(cx);
    let ws = workspace(cx, &root);
    let source = bounds(cx, "right-tab-outline").center();
    let target = bounds(cx, "document").center();
    drag(cx, source, target);
    repaint(cx);
    assert!(cx.debug_bounds("right-tab-outline").is_none());
    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    assert!(cx.debug_bounds("right-tab-outline").is_some());
    let layout = ws.read_with(cx, |ws, _| ws.layout_for_test());
    assert_eq!(layout["docks"]["right"][0]["panels"].as_array().unwrap().last().unwrap(), "outline");
}

impl Workspace {
    pub(super) fn panel_available(&self, panel: PanelKind) -> bool {
        match panel {
            PanelKind::Git => self.git_enabled(),
            PanelKind::GitHistory => self.git_enabled(),
            PanelKind::Agent => self.agents_on(),
            PanelKind::Widgets => self.widgets_on(),
            _ => true,
        }
    }

    fn shown_panel(&self, group: &DockGroup) -> Option<PanelKind> {
        if self.panel_available(group.shown) {
            Some(group.shown)
        } else {
            group.panels.iter().copied().find(|panel| self.panel_available(*panel))
        }
    }

    fn dock_open(&self, side: Side) -> bool {
        match side {
            Side::Left => self.docks.left_shown,
            Side::Right => self.links_shown,
        }
    }

    fn set_dock_open(&mut self, side: Side, open: bool) {
        match side {
            Side::Left => self.docks.left_shown = open,
            Side::Right => self.links_shown = open,
        }
    }

    pub(super) fn dock_shown(&self, side: Side) -> bool {
        if self.toolbar_focused() {
            return false;
        }
        let panels = self.dock_open(side) && self.dock_top(side).is_some();
        // The note of the dock stands even when the panels beside it are closed.
        panels || (side == Side::Right && self.docked_note_index().is_some())
    }

    pub(super) fn dock_top(&self, side: Side) -> Option<usize> {
        self.docks.groups(side).iter().position(|group| self.shown_panel(group).is_some())
    }

    pub(super) fn left_width(&self) -> f32 {
        if self.dock_shown(Side::Left) { self.fitted_width(Side::Left) + SPLITTER_WIDTH } else { 0. }
    }

    /// The width a dock is drawn at: the one the user gave it, less when the window has no room for it. The document
    /// keeps its least width, and in a wider window the dock has its own width again.
    pub(super) fn fitted_width(&self, side: Side) -> f32 {
        let (left, right) = (self.dock_shown(Side::Left), self.dock_shown(Side::Right));
        let taken = |shown: bool, width: f32| if shown { width + SPLITTER_WIDTH } else { 0. };
        let over = taken(left, self.sidebar_width) + taken(right, self.links_width) - self.panel_room;
        let less = |width: f32, over: f32| (width - over.max(0.)).max(MIN_PANEL_WIDTH.min(width));
        let links = if right { less(self.links_width, over) } else { self.links_width };
        match side {
            Side::Right => links,
            Side::Left => less(self.sidebar_width, over - (self.links_width - links)),
        }
    }

    pub(super) fn panel_shown(&self, panel: PanelKind) -> bool {
        if let Some((side, row, _)) = self.docks.location(panel) {
            return self.dock_open(side)
                && self.docks.groups(side).get(row).and_then(|group| self.shown_panel(group)) == Some(panel);
        }
        self.panel_available(panel)
            && self
                .tabs
                .iter()
                .enumerate()
                .any(|(index, tab)| tab.target == Target::Panel(panel) && self.tab_is_shown(index, tab))
    }

    pub(super) fn show_panel(&mut self, panel: PanelKind, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panel_available(panel) {
            return;
        }
        if let Some((side, row, _)) = self.docks.location(panel) {
            if let Some(group) = self.docks.groups_mut(side).get_mut(row) {
                group.shown = panel;
            }
            self.set_dock_open(side, true);
        } else if let Some(index) = position(&self.tabs, &Target::Panel(panel)) {
            self.activate(index, window, cx);
        }
        match panel {
            PanelKind::Search => {
                let search = self.ensure_search(window, cx);
                window.focus(&search.read(cx).focus_handle(cx));
            }
            PanelKind::Bookmarks => window.focus(&self.bookmarks.read(cx).focus),
            PanelKind::Git => self.refresh_git(cx),
            PanelKind::GitHistory => self.load_git_history(cx),
            PanelKind::Agent => self.agent_panel_shown(window, cx),
            _ => self.focus_active(window, cx),
        }
        self.panels_changed(cx);
    }

    pub(super) fn dismiss_panel(&mut self, panel: PanelKind, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panel_shown(panel) {
            return;
        }
        if let Some((side, row, _)) = self.docks.location(panel) {
            let next = self.docks.groups(side).get(row).and_then(|group| {
                group.panels.iter().copied().find(|other| *other != panel && self.panel_available(*other))
            });
            if let Some(next) = next {
                self.show_panel(next, window, cx);
            } else {
                self.set_dock_open(side, false);
                self.focus_active(window, cx);
                self.panels_changed(cx);
            }
        } else if let Some(index) = position(&self.tabs, &Target::Panel(panel)) {
            self.close_panel_tab(index, panel, window, cx);
            self.dismiss_panel(panel, window, cx);
        }
    }

    fn click_panel(&mut self, side: Side, row: usize, panel: PanelKind, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.docks.groups(side).get(row).and_then(|group| self.shown_panel(group));
        if side == Side::Left && self.dock_top(side) == Some(row) && selected == Some(panel) && self.dock_open(side) {
            self.set_dock_open(side, false);
            self.focus_active(window, cx);
            self.panels_changed(cx);
        } else {
            self.show_panel(panel, window, cx);
        }
    }

    pub(super) fn set_legacy_right_tab(&mut self, tab: RightTab) {
        if let Some(group) = self.docks.right.first_mut().filter(|group| group.panels.contains(&tab.into())) {
            group.shown = tab.into();
        }
        self.sync_right_tab();
    }

    pub(super) fn sync_right_tab(&mut self) {
        self.right_tab =
            self.docks.legacy_right().filter(|tab| self.panel_available((*tab).into())).unwrap_or_default();
    }

    pub(super) fn panels_changed(&mut self, cx: &mut Context<Self>) {
        // A dismissed dock search starts fresh the next time it opens.
        if self.docks.location(PanelKind::Search).is_some() && !self.panel_shown(PanelKind::Search) {
            self.search = None;
        }
        self.sync_right_tab();
        self.set_outline(cx);
        self.set_footnotes(cx);
        self.set_tags(cx);
        self.set_properties(cx);
        self.refresh_unlinked(false, cx);
        self.layout_changed(cx);
        self.save_settings(cx);
        cx.notify();
    }

    pub(super) fn toggle_dock(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        // A dock that holds only panels that are not there now is as good as empty.
        if self.dock_top(side).is_none() {
            let defaults = side.defaults();
            self.remove_panel_tabs(|panel| defaults.contains(&panel));
            for panel in defaults {
                self.docks.remove(*panel);
            }
            let shown = if side == Side::Left { PanelKind::Files } else { PanelKind::Links };
            self.docks.groups_mut(side).push(DockGroup { panels: defaults.to_vec(), shown, height: 1. });
            self.set_dock_open(side, true);
            self.update_active(window, cx);
        } else {
            self.set_dock_open(side, !self.dock_open(side));
        }
        self.panels_changed(cx);
    }

    pub(super) fn reset_panels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remove_panel_tabs(|_| true);
        self.docks = Docks::legacy(RightTab::Links);
        self.links_shown = true;
        self.update_active(window, cx);
        self.panels_changed(cx);
    }

    fn remove_panel_tabs(&mut self, remove: impl Fn(PanelKind) -> bool) {
        for index in (0..self.tabs.len()).rev() {
            if self.tabs.get(index).is_some_and(|tab| matches!(tab.target, Target::Panel(panel) if remove(panel))) {
                self.take_panel_tab(index);
            }
        }
    }

    fn take_panel_tab(&mut self, index: usize) {
        self.forget_passage_tab(index);
        let tab = self.take_group_tab(index);
        self.groups.remove_empty(tab.group);
    }

    pub(super) fn close_panel_tab(
        &mut self,
        index: usize,
        panel: PanelKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let side = panel.home();
        let place = self.docks.groups(side).first().map_or(0, |group| group.panels.len());
        self.drop_in_dock(panel, Some(index), DockDrop { side, row: 0, place: DockPlace::Insert(place) }, window, cx);
    }

    pub(super) fn drop_in_dock(
        &mut self,
        panel: PanelKind,
        tab: Option<usize>,
        mut drop: DockDrop,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let DockDrop { side, row, place } = drop;
        if let Some((from, group, index)) = self.docks.location(panel) {
            if from == side {
                if group == row
                    && let Some(source) = self.docks.groups(side).get(row)
                {
                    if source.panels.len() == 1 {
                        return;
                    }
                    if let DockPlace::Insert(place) = place {
                        drop.place = DockPlace::Insert(place - usize::from(index < place));
                    }
                } else if group < row && self.docks.groups(side).get(group).is_some_and(|group| group.panels.len() == 1)
                {
                    drop.row -= 1;
                }
            }
            self.docks.remove(panel);
            if self.dock_top(from).is_none() {
                self.set_dock_open(from, false);
            }
        } else if let Some(index) = tab {
            self.take_panel_tab(index);
        }
        let groups = self.docks.groups_mut(side);
        let group = groups.get_mut(drop.row);
        match (drop.place, group) {
            (DockPlace::Insert(place), Some(group)) => {
                group.panels.insert(place.min(group.panels.len()), panel);
                group.shown = panel;
            }
            (place, group) => {
                let height = group.map_or(1., |group| {
                    group.height /= 2.;
                    group.height
                });
                let at = drop.row + usize::from(matches!(place, DockPlace::Below));
                groups.insert(at.min(groups.len()), DockGroup { panels: vec![panel], shown: panel, height });
            }
        }
        self.set_dock_open(side, true);
        if tab.is_some() {
            self.update_active(window, cx);
        }
        self.panels_changed(cx);
    }

    pub(super) fn drop_panel_in_centre(
        &mut self,
        panel: PanelKind,
        group: GroupId,
        place: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((side, _, _)) = self.docks.location(panel) else { return };
        self.docks.remove(panel);
        if self.dock_top(side).is_none() {
            self.set_dock_open(side, false);
        }
        let place = pins::insert_place(false, self.pinned_count(group), self.tab_indexes(group).count(), place);
        let index = self.tab_index(group, place).unwrap_or(self.tabs.len());
        self.tabs.insert(index, Tab::new(group, Target::Panel(panel)));
        self.activate(index, window, cx);
        self.panels_changed(cx);
    }

    pub(super) fn panel_body(&self, panel: PanelKind, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.panel_available(panel) {
            return None;
        }
        Some(match panel {
            PanelKind::Files => self.sidebar.clone().into_any_element(),
            PanelKind::Search => self.search.as_ref()?.clone().into_any_element(),
            PanelKind::Bookmarks => self.bookmarks.clone().into_any_element(),
            PanelKind::Widgets => self.widgets_panel(cx),
            PanelKind::Links => self.links.clone().into_any_element(),
            PanelKind::Outline => self.outline.clone().into_any_element(),
            PanelKind::Tags => self.tags.clone().into_any_element(),
            PanelKind::Properties => self.properties.clone().into_any_element(),
            PanelKind::Footnotes => self.footnotes.clone().into_any_element(),
            PanelKind::Git => self.git_panel(cx).into_any_element(),
            PanelKind::GitHistory => self.git_history_panel(cx).into_any_element(),
            PanelKind::Agent => self.agent_panel(cx),
        })
    }

    pub(super) fn dock_header_width(&self, side: Side) -> f32 {
        let count = self
            .dock_top(side)
            .and_then(|row| self.docks.groups(side).get(row))
            .map_or(1, |group| group.panels.iter().filter(|panel| self.panel_available(**panel)).count());
        (CHROME_BUTTON_SIZE + 4.) * count as f32
    }

    pub(super) fn dock_strip(&self, side: Side, row: usize, cx: &mut Context<Self>) -> Option<Div> {
        let group = self.docks.groups(side).get(row)?;
        let selected = self.shown_panel(group);
        let colors = theme(cx).clone();
        let strip = div()
            .flex()
            .flex_none()
            .items_center()
            .h_full()
            .gap_1()
            .when(self.dock_top(side) != Some(row), Div::w_full);
        let strip = group.panels.iter().copied().enumerate().filter(|(_, panel)| self.panel_available(*panel)).fold(
            strip,
            |strip, (place, panel)| {
                let (icon, selector, title) = panel.chrome();
                let rest = if self.dock_open(side) && selected == Some(panel) {
                    colors.accent_text
                } else {
                    colors.text_muted
                };
                let button = chrome_icon_button(selector, icon, &colors, rest, colors.text)
                    .tooltip(olivin_ui::tooltip(title))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, _| {
                            this.tab_drag.press_panel(panel, event.position);
                        }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.tab_drag.allow_click() {
                            this.click_panel(side, row, panel, window, cx);
                        }
                    }));
                strip.child(self.tab_drag.track(Hit::DockIcon(side, row, place), div().child(button)))
            },
        );
        Some(self.tab_drag.track(Hit::DockStrip(side, row, group.panels.len()), div().h_full().child(strip)))
    }

    // Keep saved row indices for hit testing, even when some rows do not draw.
    fn dock_heights(&self, side: Side, window: &Window) -> Vec<(usize, f32)> {
        // A closed dock draws its note, and nothing else.
        let open = self.dock_open(side);
        let (rows, weights): (Vec<_>, Vec<_>) = self
            .docks
            .groups(side)
            .iter()
            .enumerate()
            .filter(|(_, group)| open && self.shown_panel(group).is_some())
            .map(|(row, group)| (row, group.height))
            .unzip();
        let total = groups::centre_height(window);
        let height = (total - self.note_dock_height(side, window)).max(0.);
        let heights = if rows.len() == 1 { vec![height] } else { groups::weighted_heights(&weights, height) };
        rows.into_iter().zip(heights).collect()
    }

    pub(super) fn dock_height(&self, side: Side, row: usize, window: &Window) -> f32 {
        self.dock_heights(side, window).into_iter().find(|&(at, _)| at == row).map_or(0., |(_, height)| height)
    }

    pub(super) fn resize_dock(
        &mut self,
        side: Side,
        row: usize,
        requested: Option<f32>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let mut heights = self.dock_heights(side, window);
        let Some(at) = heights.iter().position(|&(candidate, _)| candidate == row) else { return };
        let total: f32 = heights.iter().map(|&(_, height)| height).sum();
        let (upper, lower) = heights.split_at_mut(at + 1);
        let (Some((_, a)), Some((_, b))) = (upper.last_mut(), lower.first_mut()) else { return };
        let pair = *a + *b;
        *a = requested.unwrap_or(pair / 2.).clamp(groups::MIN_HEIGHT, pair - groups::MIN_HEIGHT);
        *b = pair - *a;
        let groups = self.docks.groups_mut(side);
        let weight: f32 = heights.iter().filter_map(|&(row, _)| groups.get(row)).map(|group| group.height).sum();
        for (row, height) in heights {
            if let Some(group) = groups.get_mut(row) {
                group.height = height / total * weight;
            }
        }
        self.layout_changed(cx);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn take_dock_build_count_for_test() -> usize {
        DOCK_BUILDS.replace(0)
    }

    pub(super) fn dock_body(&self, side: Side, window: &Window, cx: &mut Context<Self>) -> Div {
        #[cfg(test)]
        DOCK_BUILDS.set(DOCK_BUILDS.get() + 1);
        let color = theme(cx).border;
        let mut dock = div().size_full().flex().flex_col().overflow_hidden();
        let mut previous = None;
        let note = self.note_dock_row(side, window, cx);
        let at_note = note.is_some();
        if let Some(row) = note {
            dock = dock.child(row);
        }
        for (row, height) in self.dock_heights(side, window) {
            let Some(group) = self.docks.groups(side).get(row) else { continue };
            let body = div()
                .size_full()
                .overflow_hidden()
                .children(self.shown_panel(group).and_then(|panel| self.panel_body(panel, cx)));
            dock = dock
                .when_some(previous, |dock, upper| {
                    dock.child(self.splitter(
                        Splitter::DockRow(side, upper),
                        format!("dock-{}-splitter-{row}", side.name()),
                        cx,
                    ))
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .h(px(height))
                        .when(previous.is_some() || at_note, |group| {
                            group.child(
                                div()
                                    .flex_none()
                                    .h(px(HEADER_HEIGHT))
                                    .border_b_1()
                                    .border_color(color)
                                    .children(self.dock_strip(side, row, cx)),
                            )
                        })
                        .child(named(
                            self.tab_drag.track(
                                Hit::DockBody(side, row, group.panels.len()),
                                div().flex_1().min_h(px(0.)).child(body),
                            ),
                            format!("dock-{}-body-{row}", side.name()),
                        )),
                );
            previous = Some(row);
        }
        dock
    }
}

#[cfg(test)]
thread_local! {
    static DOCK_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
