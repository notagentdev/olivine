//! Terminal tabs that come back after a restart, the sessions that go on, and the agent in a terminal.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{App, Context, Entity, Window, prelude::*};
use olivin_terminal::agent::{Agent, AgentState};
use olivin_terminal::{Keep, Session, SessionKind, SessionProgram, SpawnOptions, Terminal, forget_output};
use olivin_terminal_view::TerminalView;
use serde_json::{Value, json};

use super::{SaveState, Tab, TabKind, Target, Workspace};

/// How often the agent in a terminal is looked at.
const LOOK: Duration = Duration::from_secs(1);

/// A terminal of this window. It lives here, so a tab built anew from a layout finds it again.
pub(super) struct Kept {
    view: Entity<TerminalView>,
    agent: Option<Agent>,
    /// The agent began to wait while the tab was not in front.
    marked: bool,
}

/// The terminals of a window, by the number of their tab.
pub(super) type Terminals = RefCell<HashMap<u32, Kept>>;

/// Whether a layout keeps terminal tabs. Which of them come back is decided when the layout is read.
pub(super) fn saves_tabs() -> bool {
    true
}

/// A terminal tab in the layout file.
pub(super) fn encode_tab(id: u32) -> Option<Value> {
    Some(json!({ "terminal": id }))
}

/// Where the output of a vault's terminals lies and what its sessions are named after.
struct Place {
    file: PathBuf,
    session: String,
}

impl Workspace {
    /// In the data folder of the app, by vault and tab, never in the vault: a terminal can show secrets.
    fn terminal_place(&self, id: u32) -> Option<Place> {
        let snapshots = super::recovery::snapshot_folder(self.vault_root())?;
        let vault = snapshots.file_name()?.to_str()?;
        #[cfg(not(test))]
        let data = dirs::data_dir()?;
        // A test keeps it next to its vault.
        #[cfg(test)]
        let data = self.vault_root().parent()?.join("data");
        Some(Place {
            file: data.join("olivin").join("terminals").join(vault).join(format!("{id}.snap")),
            session: format!("olv-{}-{id}", vault.get(..16).unwrap_or(vault)),
        })
    }

    pub(super) fn start_terminal(
        &mut self,
        id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalView>> {
        let place = self.terminal_place(id);
        let restore = self.terminal_restore();
        let session = self.terminal_sessions().resolve();
        if !restore && let Some(place) = &place {
            forget_output(&place.file);
        }
        let keep = place.map_or_else(Keep::default, |place| Keep {
            file: Some(place.file),
            lines: self.terminal_restore_lines(),
            session: session.map(|kind| Session::new(kind, &place.session)),
        });
        let options = SpawnOptions {
            cwd: olivin_core::plain_path(self.vault_root()),
            program: self.terminal_shell().map(str::to_owned),
            args: Vec::new(),
            env: Vec::new(),
            size: Default::default(),
        };
        let (terminal, events) = match Terminal::spawn_kept(options, keep) {
            Ok(started) => started,
            Err(error) => {
                self.report(format!("Cannot open terminal: {error}"), cx);
                return None;
            }
        };
        terminal.set_saving(restore);
        // Closing the last tab of the window closes the term of a terminal: the snapshot must not keep it alive.
        let quitting = std::sync::Arc::downgrade(&terminal);
        cx.on_app_quit(move |_, _| {
            if let Some(terminal) = quitting.upgrade() {
                terminal.flush();
            }
            async {}
        })
        .detach();
        let view = cx.new(|cx| {
            let mut view = TerminalView::new(terminal, events, window, cx);
            view.set_font(self.terminal_family(), self.terminal_font_size().into(), cx);
            view
        });
        self.terminals.get_mut().insert(id, Kept { view: view.clone(), agent: None, marked: false });
        self.watch_terminal(id, &view, cx);
        Some(view)
    }

    /// The tab of a saved layout: the terminal it already has, else a new one that shows the old output.
    pub(super) fn restore_terminal(
        &mut self,
        id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(TabKind, SaveState)> {
        self.next_terminal = self.next_terminal.max(id.saturating_add(1));
        // At the start of the app the layout is read before the window hands over the settings.
        #[cfg(not(test))]
        if self.settings.is_none() {
            let file = crate::settings::path();
            let settings = crate::settings::load_with_themes(&file, &Default::default());
            self.settings = Some((file, settings));
        }
        let kept = self.terminals.get_mut().get(&id).map(|kept| kept.view.clone());
        let view = match kept {
            Some(view) => view,
            None if self.terminal_exists(id) => self.start_terminal(id, window, cx)?,
            None => return None,
        };
        Some((TabKind::Terminal(view), SaveState::default()))
    }

    pub(super) fn terminal_exists(&self, id: u32) -> bool {
        self.terminals.borrow().contains_key(&id)
            || self.terminal_restore()
            || self.terminal_sessions().resolve().is_some()
    }

    /// Ends what a terminal tab left and deletes its file. Every program is asked, whatever the setting said when
    /// the session started, and before the next tab of this number could join it.
    pub(super) fn forget_terminal(&self, id: u32) {
        let Some(place) = self.terminal_place(id) else { return };
        forget_output(&place.file);
        for kind in SessionKind::ALL {
            if kind.installed() {
                Session::new(kind, &place.session).end();
            }
        }
    }

    /// Looks up the session programs and clears the sockets a crash left, once, out of the way of the window.
    pub(super) fn prepare_sessions(&self, cx: &App) {
        cx.background_executor().spawn(async { olivin_terminal::prepare_sessions() }).detach();
    }

    /// The user closed the tab.
    pub(super) fn discard_terminal(&self, tab: &Tab, cx: &App) {
        let Target::Terminal(id) = tab.target else { return };
        let kept = self.terminals.borrow_mut().remove(&id);
        match kept {
            Some(kept) => kept.view.read(cx).terminal().discard(),
            // A tab that was never shown since the start.
            None => self.forget_terminal(id),
        }
    }

    pub(super) fn terminal_settings_changed(&mut self, cx: &mut Context<Self>) {
        let restore = self.terminal_restore();
        let lines = self.terminal_restore_lines();
        for kept in self.terminals.borrow().values() {
            let view = kept.view.read(cx);
            let terminal = view.terminal();
            terminal.set_saving(restore);
            // What the next start restores also bounds what this one writes.
            terminal.set_restore_lines(lines);
        }
        self.layout_changed(cx);
    }

    pub(super) fn terminal_restore(&self) -> bool {
        self.settings.as_ref().is_none_or(|(_, settings)| settings.terminal_restore)
    }

    pub(super) fn terminal_restore_lines(&self) -> Option<usize> {
        self.settings.as_ref().and_then(|(_, settings)| settings.terminal_restore_lines)
    }

    pub(super) fn terminal_sessions(&self) -> SessionProgram {
        self.settings
            .as_ref()
            .map_or(SessionProgram::Off, |(_, settings)| SessionProgram::from_name(&settings.terminal_sessions))
    }

    /// Looks once a second for an agent and its state, for as long as the terminal is there.
    fn watch_terminal(&self, id: u32, view: &Entity<TerminalView>, cx: &mut Context<Self>) {
        let terminal = std::sync::Arc::downgrade(view.read(cx).terminal());
        let view = view.downgrade();
        cx.spawn(async move |this, cx| {
            let (mut seen, mut agent) = (0, None);
            loop {
                cx.background_executor().timer(LOOK).await;
                if view.upgrade().is_none() {
                    break;
                }
                // Held while it is looked at, never for the second in between: a closed tab frees its terminal at
                // once, and the writer that keeps it alive lets go of the file.
                let Some(terminal) = terminal.upgrade() else { break };
                // The process table is read only when there is something new, or an agent to follow.
                let generation = terminal.content_generation();
                if generation != seen || agent.is_some() {
                    seen = generation;
                    let looked = terminal.clone();
                    agent = cx.background_executor().spawn(async move { looked.agent() }).await;
                }
                if this.update(cx, |this, cx| this.show_terminal_agent(id, agent, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn show_terminal_agent(&mut self, id: u32, agent: Option<Agent>, cx: &mut Context<Self>) {
        let target = Target::Terminal(id);
        let shown =
            self.tabs.iter().enumerate().any(|(index, tab)| tab.target == target && self.tab_is_shown(index, tab));
        let Some(kept) = self.terminals.get_mut().get_mut(&id) else { return };
        let waits = |agent: Option<Agent>| agent.is_some_and(|agent| agent.state == AgentState::Waiting);
        if shown || agent.is_none() {
            kept.marked = false;
        } else if waits(agent) && !waits(kept.agent) {
            kept.marked = true;
        }
        kept.agent = agent;
        self.name_terminal(id, cx);
    }

    /// The label of a terminal tab: the agent in it and its state, else the title of the shell.
    pub(super) fn name_terminal(&mut self, id: u32, cx: &mut Context<Self>) {
        let title = match self.terminals.borrow().get(&id) {
            Some(Kept { agent: Some(agent), marked, .. }) => {
                Some(format!("{}{}", if *marked { "● " } else { "" }, agent.label()))
            }
            Some(kept) => kept.view.read(cx).terminal().title().filter(|title| !title.trim().is_empty()),
            None => return,
        };
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.target == Target::Terminal(id)) else { return };
        if tab.terminal_title != title {
            tab.terminal_title = title;
            self.refresh_group_bars(cx);
            cx.notify();
        }
    }
}
