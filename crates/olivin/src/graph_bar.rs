//! The graph's controls: a gear in the corner that opens a box of filters, what
//! the graph shows and how far. Contract: `docs/contracts.md`.
//!
//! It shows what the workspace gives it and emits what the user picked; the
//! workspace decides what that means for the graph.

use gpui::{
    BoxShadow, Context, Div, ElementId, Entity, EventEmitter, IntoElement, Render, SharedString, Stateful,
    Subscription, Window, div, point, prelude::*, px,
};
use olivin_editor::{Editor, EditorEvent};
use olivin_index::GraphOptions;
use olivin_ui::{FONT_UI_SMALL, Hue, IconName, RADIUS_M, RADIUS_S, Theme, icon_button, theme};

use crate::graph_groups::GraphGroup;
use crate::named;

/// The width of the box, open.
const WIDTH: f32 = 240.0;
/// The height of a row, of the title row and of a switch row.
const ROW_HEIGHT: f32 = 28.0;
/// How far the contents are kept from the edges of the box.
const PADDING: f32 = 8.0;
/// The size of a toggle, and of its knob.
const TOGGLE: (f32, f32) = (34.0, 18.0);
const KNOB: f32 = 14.0;
/// The side of a group's colour dot.
const DOT: f32 = 14.0;
/// What a group's field says while it has no term.
const GROUP_PLACEHOLDER: &str = "Search term…";
/// The deepest local graph the box offers.
pub(crate) const DEPTH_MAX: u32 = 3;

/// One of the options a graph can be drawn with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GraphSwitch {
    Tags,
    Unresolved,
    Orphans,
    Attachments,
}

impl GraphSwitch {
    /// Whether this switch is on in `options`.
    fn on(self, options: &GraphOptions) -> bool {
        match self {
            Self::Tags => options.tags,
            Self::Unresolved => options.unresolved,
            Self::Orphans => options.orphans,
            Self::Attachments => options.attachments,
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
#[derive(Clone, PartialEq, Eq, Debug)]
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
}

pub struct GraphBar {
    options: GraphOptions,
    mode: GraphMode,
    depth: u32,
    /// The note in the centre, as its name; `None` when no note is open.
    centre: Option<String>,
    /// Whether the box of filters is unfolded.
    open: bool,
    /// The groups the workspace keeps, in the order they are drawn.
    groups: Vec<GraphGroup>,
    /// One field per group, and the subscription that reports its typing.
    rows: Vec<GroupRow>,
    /// The group whose row of colours is unfolded.
    hues: Option<usize>,
}

struct GroupRow {
    field: Entity<Editor>,
    _changed: Subscription,
}

impl EventEmitter<GraphBarEvent> for GraphBar {}

impl GraphBar {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            options: GraphOptions::default(),
            mode: GraphMode::Vault,
            depth: 1,
            centre: None,
            open: false,
            groups: Vec::new(),
            rows: Vec::new(),
            hues: None,
        }
    }

    /// Shows what the workspace last decided; nothing is redrawn when it is unchanged.
    pub fn set_state(
        &mut self,
        options: GraphOptions,
        mode: GraphMode,
        depth: u32,
        centre: Option<String>,
        groups: Vec<GraphGroup>,
        cx: &mut Context<Self>,
    ) {
        if self.options == options
            && self.mode == mode
            && self.depth == depth
            && self.centre == centre
            && self.groups == groups
        {
            return;
        }
        self.options = options;
        self.mode = mode;
        self.depth = depth;
        self.centre = centre;
        self.set_groups(groups, cx);
        cx.notify();
    }

    /// Takes the groups in; their fields are rebuilt only when a group appears or goes.
    fn set_groups(&mut self, groups: Vec<GraphGroup>, cx: &mut Context<Self>) {
        let rebuild = self.groups.len() != groups.len();
        self.groups = groups;
        if rebuild {
            self.rows = self
                .groups
                .iter()
                .enumerate()
                .map(|(index, group)| group_row(index, group.query.clone(), cx))
                .collect();
        } else {
            for (row, group) in self.rows.iter().zip(&self.groups) {
                if row.field.read(cx).text() != group.query {
                    let query = group.query.clone();
                    row.field.clone().update(cx, |field, cx| field.set_text(query, cx));
                }
            }
        }
        if self.hues.is_some_and(|index| index >= self.groups.len()) {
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

impl Render for GraphBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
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

        let mut box_ = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(WIDTH))
            .overflow_hidden()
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
                    .child(
                        icon_button("graph-controls-close", IconName::Close, cx)
                            .debug_selector(|| "graph-controls-close".to_string())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open = false;
                                cx.notify();
                            })),
                    ),
            );

        let options = self.options;
        for (switch, label, key) in [
            (GraphSwitch::Tags, "Tags", "graph-tags"),
            (GraphSwitch::Unresolved, "Unresolved", "graph-unresolved"),
            (GraphSwitch::Orphans, "Orphans", "graph-orphans"),
            (GraphSwitch::Attachments, "Attachments", "graph-attachments"),
        ] {
            let hover = theme.surface_hover;
            box_ = box_.child(
                named(div().flex().items_center().gap_2().h(px(ROW_HEIGHT)).px(px(PADDING)), key)
                    .cursor_pointer()
                    .hover(move |this| this.bg(hover))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(GraphBarEvent::Toggle(switch))))
                    .child(div().flex_1().truncate().child(label))
                    .child(toggle(switch.on(&options), &theme)),
            );
        }

        let mut modes = row();
        for (key, label, mode) in [("graph-vault", "Vault", GraphMode::Vault), ("graph-note", "Note", GraphMode::Note)]
        {
            let chosen = self.mode == mode;
            modes = modes.child(segment(key, label, chosen, &theme, move |cx| cx.emit(GraphBarEvent::Mode(mode)), cx));
        }
        box_ = box_.child(modes);
        if self.mode == GraphMode::Note {
            let mut depths = row();
            for depth in 1..=DEPTH_MAX {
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
            box_ = box_.child(depths);
            let label = self.centre.clone().unwrap_or_else(|| "No note".to_string());
            box_ = box_.child(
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
        }
        box_ = box_.child(
            div()
                .flex()
                .items_center()
                .h(px(ROW_HEIGHT))
                .pl(px(PADDING))
                .child(div().flex_1().truncate().child("Groups")),
        );
        let groups = self.groups.clone();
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
            box_ = box_.child(line);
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
                box_ = box_.child(hues);
            }
        }
        let hover = theme.control_hover;
        box_ = box_.child(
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
        named(box_, "graph-controls-box").into_any_element()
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
    fn the_centre_is_there_only_for_a_note(cx: &mut TestAppContext) {
        let (bar, cx) = open(cx);
        click(cx, "graph-controls");
        draw(&bar, cx);
        assert!(!drawn(cx, "graph-centre"), "the vault graph has no centre");
        assert!(!drawn(cx, "graph-depth-1"), "and no depth");

        bar.update(cx, |bar, cx| {
            bar.set_state(GraphOptions::default(), GraphMode::Note, 2, Some("alpha".to_owned()), Vec::new(), cx);
        });
        draw(&bar, cx);
        assert!(drawn(cx, "graph-centre"), "the note graph names its centre");
        assert!(drawn(cx, "graph-depth-2"), "and offers a depth");
    }
}
