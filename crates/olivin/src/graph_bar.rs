//! The bar above the graph: its filters, what it shows and how far. Contract: `docs/contracts.md`.
//!
//! It shows what the workspace gives it and emits what the user picked; the
//! workspace decides what that means for the graph.

use gpui::{AnyElement, Context, EventEmitter, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use olivin_index::GraphOptions;
use olivin_ui::theme;

use crate::named;

/// The height of the bar, in pixels.
const HEIGHT: f32 = 30.;
/// The deepest local graph the bar offers.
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

/// What the user picked in the bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GraphBarEvent {
    Toggle(GraphSwitch),
    Mode(GraphMode),
    Depth(u32),
}

pub struct GraphBar {
    options: GraphOptions,
    mode: GraphMode,
    depth: u32,
    /// The note in the centre, as its name; `None` when no note is open.
    centre: Option<String>,
}

impl EventEmitter<GraphBarEvent> for GraphBar {}

impl GraphBar {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self { options: GraphOptions::default(), mode: GraphMode::Vault, depth: 1, centre: None }
    }

    /// Shows what the workspace last decided; nothing is redrawn when it is unchanged.
    pub fn set_state(
        &mut self,
        options: GraphOptions,
        mode: GraphMode,
        depth: u32,
        centre: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.options == options && self.mode == mode && self.depth == depth && self.centre == centre {
            return;
        }
        self.options = options;
        self.mode = mode;
        self.depth = depth;
        self.centre = centre;
        cx.notify();
    }

    /// What the bar says in the centre: the note's name, or that there is none.
    #[cfg(test)]
    pub(crate) fn centre_for_test(&self) -> String {
        self.centre.clone().unwrap_or_else(|| "No note".to_string())
    }
}

/// One choice: its label, in the accent colour while it is the active one.
fn chip(
    key: &str,
    label: &str,
    active: bool,
    cx: &mut Context<GraphBar>,
    action: impl Fn(&mut Context<GraphBar>) + 'static,
) -> AnyElement {
    let theme = theme(cx).clone();
    let color = if active { theme.accent } else { theme.text_muted };
    let hover = theme.surface_hover;
    named(div().px_2().py_1().rounded_md().cursor_pointer().text_color(color), key.to_string())
        .hover(move |style| style.bg(hover))
        .child(SharedString::from(label.to_string()))
        .on_click(cx.listener(move |_, _, _, cx| action(cx)))
        .into_any_element()
}

impl Render for GraphBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let options = self.options;
        let switches = [
            (GraphSwitch::Tags, "Tags", "graph-tags"),
            (GraphSwitch::Unresolved, "Unresolved", "graph-unresolved"),
            (GraphSwitch::Orphans, "Orphans", "graph-orphans"),
            (GraphSwitch::Attachments, "Attachments", "graph-attachments"),
        ];
        let mut bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .h(px(HEIGHT))
            .w_full()
            .px_2()
            .bg(theme.surface)
            .border_b_1()
            .border_color(theme.border)
            .text_sm();
        for (switch, label, key) in switches {
            bar = bar.child(chip(key, label, switch.on(&options), cx, move |cx| {
                cx.emit(GraphBarEvent::Toggle(switch));
            }));
        }

        bar = bar.child(if self.mode == GraphMode::Note {
            let label = self.centre.clone().unwrap_or_else(|| "No note".to_string());
            named(div().flex_1().px_2().text_center().truncate().text_color(theme.text_muted), "graph-centre")
                .child(SharedString::from(label))
                .into_any_element()
        } else {
            div().flex_1().into_any_element()
        });

        for (mode, label, key) in [(GraphMode::Vault, "Vault", "graph-vault"), (GraphMode::Note, "Note", "graph-note")]
        {
            bar = bar.child(chip(key, label, self.mode == mode, cx, move |cx| {
                cx.emit(GraphBarEvent::Mode(mode));
            }));
        }
        if self.mode == GraphMode::Note {
            for depth in 1..=DEPTH_MAX {
                bar = bar.child(chip(
                    &format!("graph-depth-{depth}"),
                    &depth.to_string(),
                    self.depth == depth,
                    cx,
                    move |cx| cx.emit(GraphBarEvent::Depth(depth)),
                ));
            }
        }
        bar
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_reads_the_options() {
        let options = GraphOptions::default();
        assert!(GraphSwitch::Unresolved.on(&options));
        assert!(!GraphSwitch::Tags.on(&options));
        assert!(!GraphSwitch::Attachments.on(&options));
        assert!(GraphSwitch::Orphans.on(&options));
    }
}
