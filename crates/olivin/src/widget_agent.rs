//! Widgets and the agent window: asking for one, showing a new one, what goes along, what a widget sends.
//! Contract: `docs/contracts.md`, "Stage 22", "olivin (the app): with the agent".

use gpui::{Context, Entity, Window};
use olivin_agent_view::AgentView;

use super::Workspace;

impl Workspace {
    /// Shows the agent panel and puts `text` into its message field, after what is written there; the user sends it.
    pub(super) fn ask_agent(&mut self, _text: &str, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// The conversation changed: a widget its running turn made is shown, once.
    pub(super) fn show_new_widgets(
        &mut self,
        _view: &Entity<AgentView>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }
}
