//! Widgets and the agent window: asking for one, showing a new one, what goes along, what a widget sends.
//! Contract: `docs/contracts.md`, "Stage 22", "olivin (the app): with the agent".

use gpui::{Context, Entity, Window};
use olivin_agent_view::AgentView;
use olivin_core::VaultPath;
use olivin_vault::VaultEvent;

use super::widgets_panel::NO_AGENT;
use super::{FileOpen, TabKind, Workspace};

impl Workspace {
    /// Shows the agent panel and puts `text` into its message field, after what is written there; the user sends it.
    pub(super) fn ask_agent(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agents_ready() {
            return self.report(NO_AGENT, cx);
        }
        self.open_agent(window, cx);
        let Some(view) = self.panel_agent() else { return };
        view.read(cx).input().clone().update(cx, |input, cx| {
            let mut full = input.text().to_owned();
            if !full.is_empty() && !full.ends_with('\n') {
                full.push('\n');
            }
            full.push_str(text);
            input.set_text(full, cx);
            input.move_to_end(cx);
        });
        self.focus_agent(&view, window, cx);
    }

    /// The conversation changed: a widget its running turn made is shown, once.
    pub(super) fn show_new_widgets(&mut self, view: &Entity<AgentView>, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.vault_root().to_owned();
        let id = view.entity_id();
        let made: Vec<VaultPath> = view
            .read(cx)
            .conversation()
            .turns
            .last()
            .into_iter()
            .flat_map(|turn| &turn.changes)
            .filter(|change| change.before.is_none())
            .filter_map(|change| {
                let inside = olivin_agents::relative(&change.path, &root).ok()?;
                VaultPath::from_fs(&root, &root.join(inside))
            })
            .filter(olivin_widgets::is_widget)
            .collect();
        for path in made {
            if self.library.shown.contains(&(id, path.clone())) || !path.to_fs(&root).is_file() {
                continue;
            }
            self.library.shown.insert((id, path.clone()));
            // The watcher may not have told the session of the file yet.
            if !self.widget_files().contains(&path) {
                self.apply_events(vec![VaultEvent::Changed(path.clone())], cx);
            }
            // The keys stay where they are; a widget next to the conversation opens in a group of its own.
            let keys = window.focused(cx);
            let in_tab = |this: &Self| {
                this.tabs.iter().position(|tab| matches!(&tab.kind, TabKind::Agent(other) if other == view))
            };
            let active = self.active.filter(|index| Some(*index) == in_tab(self));
            self.open_file_with(&path, if active.is_some() { FileOpen::Right } else { FileOpen::Focused }, window, cx);
            if active.is_some()
                && let Some(index) = in_tab(self)
            {
                self.activate(index, window, cx);
            }
            if let Some(keys) = keys {
                window.focus(&keys);
            }
        }
    }
}

#[cfg(test)]
#[path = "widget_agent_tests.rs"]
pub(crate) mod tests;
