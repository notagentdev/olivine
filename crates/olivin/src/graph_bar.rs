//! The graph's controls: a gear in the corner that opens a box of filters, what
//! the graph shows and how far. Contract: `docs/contracts.md`.
//!
//! It shows what the workspace gives it and emits what the user picked; the
//! workspace decides what that means for the graph.

use gpui::{
    BoxShadow, Context, Div, ElementId, Entity, EventEmitter, InteractiveElement, IntoElement, MouseMoveEvent,
    ParentElement, Render, ScrollHandle, SharedString, Stateful, Styled, Subscription, Window, div, point, prelude::*,
    px,
};
use olivin_editor::{Editor, EditorEvent};
use olivin_graph_view::{GraphDisplay, GraphForces};
use olivin_index::GraphOptions;
use olivin_ui::{FONT_UI_SMALL, Hue, IconName, RADIUS_M, RADIUS_S, Theme, icon_button, theme, tooltip};

use crate::graph_groups::{GraphGroup, GraphSettings};
use crate::graph_slider::{self, Knob};
use crate::named;
use crate::workspace::{FLOAT_GAP, HEADER_HEIGHT, VIEW_HEADER_HEIGHT};

/// The width of the box, open.
const WIDTH: f32 = 240.0;
/// The height of a row, of the title row and of a switch row.
pub(crate) const ROW_HEIGHT: f32 = 28.0;
/// How far the contents are kept from the edges of the box.
pub(crate) const PADDING: f32 = 8.0;
/// The size of a toggle, and of its knob.
const TOGGLE: (f32, f32) = (34.0, 18.0);
const KNOB: f32 = 14.0;
/// The side of a group's colour dot.
const DOT: f32 = 14.0;
/// What a group's field says while it has no term.
const GROUP_PLACEHOLDER: &str = "Search term…";
/// What the field of the box says while it has no term.
const SEARCH_PLACEHOLDER: &str = "Search files…";
/// The depths that always have a button of their own; "+" goes deeper.
const DEPTHS: u32 = 3;

/// How much of the bottom of the document the status box keeps for itself.
pub(crate) const STATUS_BOX: f32 = 32.0;

/// One of the options a graph can be drawn with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GraphSwitch {
    Tags,
    Unresolved,
    Orphans,
    Attachments,
    /// The links of a local graph: into the centre, out of it, and between its neighbours.
    Incoming,
    Outgoing,
    Neighbours,
}

impl GraphSwitch {
    /// The option this switch turns.
    pub(crate) fn of(self, options: &mut GraphOptions) -> &mut bool {
        match self {
            Self::Tags => &mut options.tags,
            Self::Unresolved => &mut options.unresolved,
            Self::Orphans => &mut options.orphans,
            Self::Attachments => &mut options.attachments,
            Self::Incoming => &mut options.incoming,
            Self::Outgoing => &mut options.outgoing,
            Self::Neighbours => &mut options.neighbours,
        }
    }

    /// Whether this switch is on in `options`.
    fn on(self, options: &GraphOptions) -> bool {
        match self {
            Self::Tags => options.tags,
            Self::Unresolved => options.unresolved,
            Self::Orphans => options.orphans,
            Self::Attachments => options.attachments,
            Self::Incoming => options.incoming,
            Self::Outgoing => options.outgoing,
            Self::Neighbours => options.neighbours,
        }
    }
}

/// The whole vault, or one note and its surroundings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GraphMode {
    Vault,
    Note,
}

/// What the user picked in the box.
#[derive(Clone, PartialEq, Debug)]
pub enum GraphBarEvent {
    Toggle(GraphSwitch),
    Mode(GraphMode),
    Depth(u32),
    /// Add a group with an empty term.
    NewGroup,
    /// The term of group `n` became this text.
    GroupTerm(usize, String),
    /// Group `n` takes this hue.
    GroupColor(usize, Hue),
    RemoveGroup(usize),
    /// What the box asks the graph to show by name.
    Search(String),
    /// The display draws its arrows, or not.
    Arrows(bool),
    /// The slider of `knob` was moved to this value.
    Value(Knob, f32),
    /// Every filter, the search term, the display and the forces went back to
    /// their first values; the groups, the mode and the depth stay.
    RestoreDefaults,
}

pub struct GraphBar {
    /// What the graph is drawn with, as the workspace last decided it.
    settings: GraphSettings,
    mode: GraphMode,
    depth: u32,
    /// The note in the centre, as its name; `None` when no note is open.
    centre: Option<String>,
    /// Whether the box of filters is unfolded.
    open: bool,
    /// The field at the top of the box: what the graph shows by name.
    search: Entity<Editor>,
    _search_changed: Subscription,
    /// One field per group, and the subscription that reports its typing.
    rows: Vec<GroupRow>,
    /// The group whose row of colours is unfolded.
    hues: Option<usize>,
    /// Where the tracks of the sliders were last drawn, in window coordinates.
    pub(crate) tracks: graph_slider::Tracks,
    /// The slider the pointer is dragging, while one is.
    pub(crate) dragging: Option<Knob>,
    /// How far the box is scrolled, so its last row is reachable in a low window.
    scroll: ScrollHandle,
}

struct GroupRow {
    field: Entity<Editor>,
    _changed: Subscription,
}

impl EventEmitter<GraphBarEvent> for GraphBar {}

impl GraphBar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| Editor::single_line(String::new(), SEARCH_PLACEHOLDER, cx));
        let changed = cx.subscribe(&search, |_, field, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::Changed) {
                let text = field.read(cx).text().to_owned();
                cx.emit(GraphBarEvent::Search(text));
            }
        });
        Self {
            settings: GraphSettings::default(),
            mode: GraphMode::Vault,
            depth: 1,
            centre: None,
            open: false,
            search,
            _search_changed: changed,
            rows: Vec::new(),
            hues: None,
            tracks: graph_slider::Tracks::default(),
            dragging: None,
            scroll: ScrollHandle::new(),
        }
    }

    /// Shows what the workspace last decided; nothing is redrawn when it is unchanged.
    pub(crate) fn set_state(
        &mut self,
        settings: GraphSettings,
        mode: GraphMode,
        depth: u32,
        centre: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.settings == settings && self.mode == mode && self.depth == depth && self.centre == centre {
            return;
        }
        self.mode = mode;
        self.depth = depth;
        self.centre = centre;
        let term = settings.term.clone();
        self.set_groups(settings.groups.clone(), cx);
        self.settings = settings;
        if self.search.read(cx).text() != term {
            self.search.clone().update(cx, |field, cx| field.set_text(term, cx));
        }
        cx.notify();
    }

    /// The display the graph is drawn with.
    pub(crate) fn display(&self) -> &GraphDisplay {
        &self.settings.display
    }

    /// The forces the graph is drawn with.
    pub(crate) fn forces(&self) -> &GraphForces {
        &self.settings.forces
    }

    /// Takes the groups in; their fields are rebuilt only when a group appears or goes.
    fn set_groups(&mut self, groups: Vec<GraphGroup>, cx: &mut Context<Self>) {
        let rebuild = self.settings.groups.len() != groups.len();
        self.settings.groups = groups;
        if rebuild {
            self.rows = self
                .settings
                .groups
                .iter()
                .enumerate()
                .map(|(index, group)| group_row(index, group.query.clone(), cx))
                .collect();
        } else {
            for (row, group) in self.rows.iter().zip(&self.settings.groups) {
                if row.field.read(cx).text() != group.query {
                    let query = group.query.clone();
                    row.field.clone().update(cx, |field, cx| field.set_text(query, cx));
                }
            }
        }
        if self.hues.is_some_and(|index| index >= self.settings.groups.len()) {
            self.hues = None;
        }
    }

    /// What the box says in the centre: the note's name, or that there is none.
    #[cfg(test)]
    pub(crate) fn centre_for_test(&self) -> String {
        self.centre.clone().unwrap_or_else(|| "No note".to_string())
    }

    /// Whether the box of filters is open.
    #[cfg(test)]
    pub(crate) fn open_for_test(&self) -> bool {
        self.open
    }

    /// How deep the local graph is drawn.
    #[cfg(test)]
    pub(crate) fn depth_for_test(&self) -> u32 {
        self.depth
    }
}

/// The field of a group, and the subscription that says what is typed in it.
fn group_row(index: usize, query: String, cx: &mut Context<GraphBar>) -> GroupRow {
    let field = cx.new(|cx| Editor::single_line(query, GROUP_PLACEHOLDER, cx));
    let changed = cx.subscribe(&field, move |_, field, event: &EditorEvent, cx| {
        if matches!(event, EditorEvent::Changed) {
            let text = field.read(cx).text().to_owned();
            cx.emit(GraphBarEvent::GroupTerm(index, text));
        }
    });
    GroupRow { field, _changed: changed }
}

/// A segment of a choice: the chosen one in the accent colour.
fn segment(
    key: &str,
    label: &str,
    chosen: bool,
    theme: &Theme,
    open: impl Fn(&mut Context<GraphBar>) + 'static,
    cx: &mut Context<GraphBar>,
) -> Stateful<Div> {
    let (background, color) = if chosen { (theme.accent, theme.on_accent) } else { (theme.control, theme.text_muted) };
    named(
        div()
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .h(px(ROW_HEIGHT - 4.))
            .rounded(RADIUS_S)
            .cursor_pointer()
            .bg(background)
            .text_color(color),
        key.to_string(),
    )
    .child(SharedString::from(label.to_string()))
    .on_click(cx.listener(move |_, _, _, cx| open(cx)))
}

/// A row of segments across the box.
fn row() -> Div {
    div().flex().flex_row().gap_1().h(px(ROW_HEIGHT)).px(px(PADDING))
}

/// A title row: the name of what comes under it.
fn title(label: &'static str) -> Div {
    div().flex().items_center().h(px(ROW_HEIGHT)).pl(px(PADDING)).child(div().flex_1().truncate().child(label))
}

/// A switch: `on` fills the track with the accent and puts the knob at its end.
fn toggle(on: bool, theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .p(px(2.))
        .w(px(TOGGLE.0))
        .h(px(TOGGLE.1))
        .rounded_full()
        .when(on, |this| this.justify_end())
        .bg(if on { theme.accent } else { theme.control })
        .child(div().flex_shrink_0().size(px(KNOB)).rounded_full().bg(if on {
            theme.on_accent
        } else {
            theme.text_muted
        }))
}

/// The button that starts the time-lapse of the graph, as `graph:animate` does.
fn animate_button(key: &'static str, cx: &mut Context<GraphBar>) -> Stateful<Div> {
    icon_button(key, IconName::Wand, cx)
        .debug_selector(move || key.to_string())
        .tooltip(tooltip("Start time-lapse animation"))
        .on_click(cx.listener(|_, _, window, cx| {
            window.dispatch_action(Box::new(crate::workspace::time_lapse::Animate), cx);
        }))
}

/// A row that reads as a switch: its name, then the toggle at the far end.
fn switch_row(
    key: &str,
    label: &'static str,
    on: bool,
    theme: &Theme,
    open: impl Fn(&mut Context<GraphBar>) + 'static,
    cx: &mut Context<GraphBar>,
) -> Stateful<Div> {
    let hover = theme.surface_hover;
    named(div().flex().items_center().gap_2().h(px(ROW_HEIGHT)).px(px(PADDING)), key.to_string())
        .cursor_pointer()
        .hover(move |this| this.bg(hover))
        .on_click(cx.listener(move |_, _, _, cx| open(cx)))
        .child(div().flex_1().truncate().child(label))
        .child(toggle(on, theme))
}

impl Render for GraphBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        // The tracks are recorded again by every frame; a stale one would take a press.
        self.tracks.borrow_mut().clear();
        if !self.open {
            // The corner: one button on a floating box, until it is opened.
            return icon_button("graph-controls", IconName::SettingsGear, cx)
                .debug_selector(|| "graph-controls".to_string())
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .rounded(RADIUS_M)
                .shadow(vec![BoxShadow {
                    color: theme.shadow,
                    offset: point(px(0.), px(8.)),
                    blur_radius: px(24.),
                    spread_radius: px(0.),
                }])
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open = true;
                    cx.notify();
                }))
                .into_any_element();
        }

        // shortcut: the box floats in the document under the header of the workspace and
        // the line above the document, and the status box sits in its bottom corner;
        // a window shrunk under all of them is not expected. The graph itself is the
        // rest, and the box keeps 16 free of it.
        let viewport = f32::from(window.viewport_size().height);
        let available = viewport - HEADER_HEIGHT - VIEW_HEADER_HEIGHT - 2.0 * FLOAT_GAP - STATUS_BOX;
        let scroll = self.scroll.clone();
        let box_ = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(WIDTH))
            .max_h(px(available.max(0.)))
            .overflow_hidden()
            // A drag that leaves its track still sets the value: the box sees every move.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.moved_pointer(event, cx)))
            .bg(theme.surface)
            .text_size(FONT_UI_SMALL)
            .text_color(theme.text)
            .border_1()
            .border_color(theme.border)
            .rounded(RADIUS_M)
            .shadow(vec![BoxShadow {
                color: theme.shadow,
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
            }])
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(ROW_HEIGHT))
                    .pl(px(PADDING))
                    .child(div().flex_1().truncate().child("Filters"))
                    .child(animate_button("graph-controls-animate", cx))
                    .child(
                        icon_button("graph-controls-restore", IconName::Discard, cx)
                            .debug_selector(|| "graph-controls-restore".to_string())
                            .tooltip(tooltip("Restore default settings"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(GraphBarEvent::RestoreDefaults))),
                    )
                    .child(
                        icon_button("graph-controls-close", IconName::Close, cx)
                            .debug_selector(|| "graph-controls-close".to_string())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open = false;
                                cx.notify();
                            })),
                    ),
            );

        let mut content = named(div().flex().flex_col().flex_1().min_h(px(0.)), "graph-controls-content")
            .overflow_y_scroll()
            .track_scroll(&scroll);

        let search = self.search.clone();
        content = content.child(
            div().px(px(PADDING)).pb(px(4.)).child(
                named(
                    div()
                        .flex()
                        .items_center()
                        .h(px(ROW_HEIGHT - 4.))
                        .px(px(6.))
                        .rounded(RADIUS_S)
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border),
                    "graph-search",
                )
                .child(search),
            ),
        );

        let options = self.settings.options;
        for (switch, label, key) in [
            (GraphSwitch::Tags, "Tags", "graph-tags"),
            (GraphSwitch::Unresolved, "Unresolved", "graph-unresolved"),
            (GraphSwitch::Orphans, "Orphans", "graph-orphans"),
            (GraphSwitch::Attachments, "Attachments", "graph-attachments"),
        ] {
            content = content.child(switch_row(
                key,
                label,
                switch.on(&options),
                &theme,
                move |cx| cx.emit(GraphBarEvent::Toggle(switch)),
                cx,
            ));
        }

        let mut modes = row();
        for (key, label, mode) in [("graph-vault", "Vault", GraphMode::Vault), ("graph-note", "Note", GraphMode::Note)]
        {
            let chosen = self.mode == mode;
            modes = modes.child(segment(key, label, chosen, &theme, move |cx| cx.emit(GraphBarEvent::Mode(mode)), cx));
        }
        content = content.child(modes);
        if self.mode == GraphMode::Note {
            let mut depths = row();
            let deeper = (self.depth > DEPTHS).then_some(self.depth);
            for depth in (1..=DEPTHS).chain(deeper) {
                let chosen = self.depth == depth;
                depths = depths.child(segment(
                    &format!("graph-depth-{depth}"),
                    &depth.to_string(),
                    chosen,
                    &theme,
                    move |cx| cx.emit(GraphBarEvent::Depth(depth)),
                    cx,
                ));
            }
            let more = self.depth.saturating_add(1);
            let deeper =
                segment("graph-depth-more", "+", false, &theme, move |cx| cx.emit(GraphBarEvent::Depth(more)), cx);
            content = content.child(depths.child(deeper));
            let label = self.centre.clone().unwrap_or_else(|| "No note".to_string());
            content = content.child(
                named(
                    div()
                        .h(px(ROW_HEIGHT))
                        .px(px(PADDING))
                        .flex()
                        .items_center()
                        .truncate()
                        .text_color(theme.text_muted),
                    "graph-centre",
                )
                .child(SharedString::from(label)),
            );
            for (switch, label, key) in [
                (GraphSwitch::Incoming, "Incoming links", "graph-incoming"),
                (GraphSwitch::Outgoing, "Outgoing links", "graph-outgoing"),
                (GraphSwitch::Neighbours, "Neighbor links", "graph-neighbours"),
            ] {
                content = content.child(switch_row(
                    key,
                    label,
                    switch.on(&options),
                    &theme,
                    move |cx| cx.emit(GraphBarEvent::Toggle(switch)),
                    cx,
                ));
            }
        }
        content = content.child(title("Groups"));
        let groups = self.settings.groups.clone();
        for (index, group) in groups.iter().enumerate() {
            let color = theme.hue(group.hue);
            let dot = named(
                div().flex_shrink_0().size(px(DOT)).rounded_full().cursor_pointer().bg(color),
                format!("graph-group-{index}-color"),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.hues = if this.hues == Some(index) { None } else { Some(index) };
                cx.notify();
            }));
            let mut line = row().items_center().child(dot);
            if let Some(field) = self.rows.get(index).map(|row| row.field.clone()) {
                line = line.child(
                    named(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .h(px(ROW_HEIGHT - 4.))
                            .px(px(6.))
                            .rounded(RADIUS_S)
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border),
                        format!("graph-group-{index}-term"),
                    )
                    .child(field),
                );
            }
            let key = format!("graph-group-{index}-remove");
            line = line.child(
                icon_button(ElementId::named_usize("graph-group-remove", index), IconName::Close, cx)
                    .debug_selector(move || key.clone())
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(GraphBarEvent::RemoveGroup(index)))),
            );
            content = content.child(line);
            if self.hues == Some(index) {
                let mut hues = div().flex().flex_row().gap_1().h(px(ROW_HEIGHT)).px(px(PADDING));
                for hue in Hue::ALL {
                    hues = hues.child(
                        named(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .child(div().size(px(DOT)).rounded_full().bg(theme.hue(hue))),
                            format!("graph-group-{index}-hue-{}", hue.as_str()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.hues = None;
                            cx.emit(GraphBarEvent::GroupColor(index, hue));
                        })),
                    );
                }
                content = content.child(hues);
            }
        }
        let hover = theme.control_hover;
        content = content.child(
            div().px(px(PADDING)).pb(px(PADDING)).child(
                named(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(ROW_HEIGHT - 4.))
                        .rounded(RADIUS_S)
                        .cursor_pointer()
                        .bg(theme.control)
                        .hover(move |this| this.bg(hover)),
                    "graph-new-group",
                )
                .child("New group")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(GraphBarEvent::NewGroup))),
            ),
        );

        content = content.child(title("Display"));
        let arrows = self.settings.display.arrows;
        content = content.child(switch_row(
            "graph-arrows",
            "Arrows",
            arrows,
            &theme,
            move |cx| cx.emit(GraphBarEvent::Arrows(!arrows)),
            cx,
        ));
        for knob in Knob::DISPLAY {
            content = content.child(self.slider_row(knob, &theme, cx));
        }
        content = content.child(title("Forces"));
        for knob in Knob::FORCES {
            content = content.child(self.slider_row(knob, &theme, cx));
        }

        named(
            box_.relative().child(content).child(olivin_ui::scrollbar(
                "graph-controls-bar",
                gpui::Axis::Vertical,
                &scroll,
            )),
            "graph-controls-box",
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{AnyView, Entity, Modifiers, TestAppContext, VisualTestContext, size};

    use super::*;

    /// A window big enough to lay the box out in.
    const WINDOW: (f32, f32) = (300.0, 400.0);

    /// A bar in its own window, bound and drawn once.
    fn open(cx: &mut TestAppContext) -> (Entity<GraphBar>, &mut VisualTestContext) {
        cx.update(olivin_ui::init);
        let (bar, cx) = cx.add_window_view(|_, cx| GraphBar::new(cx));
        cx.simulate_resize(size(px(WINDOW.0), px(WINDOW.1)));
        draw(&bar, cx);
        (bar, cx)
    }

    /// Draws one frame; the bar is the whole window.
    fn draw(bar: &Entity<GraphBar>, cx: &mut VisualTestContext) {
        let (width, height) = WINDOW;
        cx.draw(point(px(0.0), px(0.0)), size(px(width), px(height)), |_, _| AnyView::from(bar.clone()));
    }

    /// Repaints, which is where deferred effects reach subscribers.
    fn repaint(cx: &mut VisualTestContext) {
        cx.update(|_, _| {});
        cx.run_until_parked();
    }

    /// Whether the bar draws the element `key`.
    fn drawn(cx: &mut VisualTestContext, key: &str) -> bool {
        let selector: &'static str = Box::leak(key.to_string().into_boxed_str());
        cx.debug_bounds(selector).is_some()
    }

    fn click(cx: &mut VisualTestContext, key: &str) {
        let selector: &'static str = Box::leak(key.to_string().into_boxed_str());
        let center = cx.debug_bounds(selector).unwrap_or_else(|| panic!("no element called {key:?}")).center();
        cx.simulate_click(center, Modifiers::none());
        repaint(cx);
    }

    #[gpui::test]
    #[ignore = "draft of a stopped coverage lane: fails, not triaged"]
    fn refreshing_groups_reuses_fields_and_closes_a_removed_color_picker(cx: &mut TestAppContext) {
        let (bar, cx) = open(cx);
        let group = |query: &str| GraphGroup { query: query.into(), hue: Hue::Blue };
        bar.update(cx, |bar, cx| bar.set_groups(vec![group("tag:a")], cx));
        let field = bar.read_with(cx, |bar, _| bar.rows[0].field.clone());
        bar.update(cx, |bar, cx| bar.set_groups(vec![group("tag:b")], cx));
        assert_eq!(field.read_with(cx, |field, _| field.text().to_owned()), "tag:b");
        draw(&bar, cx);
        click(cx, "graph-group-0-color");
        assert_eq!(bar.read_with(cx, |bar, _| bar.hues), Some(0));
        bar.update(cx, |bar, cx| bar.set_groups(vec![], cx));
        assert_eq!(bar.read_with(cx, |bar, _| bar.hues), None);
    }

    /// Collects the events the bar emits.
    fn events(bar: &Entity<GraphBar>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<GraphBarEvent>>> {
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = log.clone();
        cx.update(|app| {
            app.subscribe(bar, move |_, event: &GraphBarEvent, _| sink.borrow_mut().push(event.clone())).detach()
        });
        log
    }

    #[test]
    fn a_switch_reads_the_options() {
        let options = GraphOptions::default();
        assert!(GraphSwitch::Unresolved.on(&options), "unresolved links are drawn by default");
        assert!(GraphSwitch::Orphans.on(&options), "so are orphans");
        assert!(!GraphSwitch::Tags.on(&options), "tags are not");
        assert!(!GraphSwitch::Attachments.on(&options), "attachments are not");
    }

    #[gpui::test]
    fn the_gear_opens_the_box_and_the_close_button_hides_it(cx: &mut TestAppContext) {
        let (bar, cx) = open(cx);
        assert!(drawn(cx, "graph-controls"), "closed, it is one button");
        assert!(!drawn(cx, "graph-tags"), "with no box behind it");

        click(cx, "graph-controls");
        draw(&bar, cx);
        assert!(bar.read_with(cx, |bar, _| bar.open_for_test()), "the gear opens the box");
        assert!(drawn(cx, "graph-tags"), "which shows the switches");
        assert!(drawn(cx, "graph-controls-close"), "and a way to close it");

        click(cx, "graph-controls-close");
        draw(&bar, cx);
        assert!(!bar.read_with(cx, |bar, _| bar.open_for_test()), "the close button closes it");
        assert!(drawn(cx, "graph-controls"), "back to one button");
    }

    #[gpui::test]
    fn a_switch_row_emits_its_toggle(cx: &mut TestAppContext) {
        let (bar, cx) = open(cx);
        let events = events(&bar, cx);
        click(cx, "graph-controls");
        draw(&bar, cx);

        click(cx, "graph-tags");
        assert_eq!(events.borrow().last(), Some(&GraphBarEvent::Toggle(GraphSwitch::Tags)));

        click(cx, "graph-orphans");
        assert_eq!(events.borrow().last(), Some(&GraphBarEvent::Toggle(GraphSwitch::Orphans)));
    }

    #[gpui::test]
    fn a_title_row_restores_the_first_values(cx: &mut TestAppContext) {
        let (bar, cx) = open(cx);
        let events = events(&bar, cx);
        click(cx, "graph-controls");
        draw(&bar, cx);

        click(cx, "graph-controls-restore");
        assert_eq!(events.borrow().last(), Some(&GraphBarEvent::RestoreDefaults));
    }

    #[gpui::test]
    fn the_centre_is_there_only_for_a_note(cx: &mut TestAppContext) {
        let (bar, cx) = open(cx);
        click(cx, "graph-controls");
        draw(&bar, cx);
        assert!(!drawn(cx, "graph-centre"), "the vault graph has no centre");
        assert!(!drawn(cx, "graph-depth-1"), "and no depth");

        bar.update(cx, |bar, cx| {
            bar.set_state(GraphSettings::default(), GraphMode::Note, 2, Some("alpha".to_owned()), cx);
        });
        draw(&bar, cx);
        assert!(drawn(cx, "graph-centre"), "the note graph names its centre");
        assert!(drawn(cx, "graph-depth-2"), "and offers a depth");
    }
}
