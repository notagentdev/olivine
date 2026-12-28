//! What a Vim command of a note asks of the app. Contract: `docs/contracts.md`, "Stage 26".

use std::collections::BTreeMap;

use gpui::{App, Context, Entity, Global, Window};
use olivin_core::{Link, LinkKind, VaultPath};
use olivin_editor::{Editor, VimHost};

use super::{LinkAction, Workspace, keys, link_action};

/// The marks `mA` to `mZ` of the window: a mark outlives the note it was set in,
/// so the window keeps it and not the note.
#[derive(Default)]
struct WindowMarks(BTreeMap<char, (VaultPath, usize)>);

impl Global for WindowMarks {}

fn marks(cx: &mut App) -> &mut BTreeMap<char, (VaultPath, usize)> {
    &mut cx.default_global::<WindowMarks>().0
}

#[cfg(test)]
#[path = "vim_host_tests.rs"]
mod tests;

impl Workspace {
    pub(super) fn vim_host(
        &mut self,
        index: usize,
        view: &Entity<Editor>,
        request: &VimHost,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.tabs.get(index).and_then(|tab| tab.path()).cloned();
        match request {
            VimHost::Save => self.save_from_editor(index, cx),
            VimHost::SaveAll => self.save_all(cx),
            VimHost::SaveAndQuit => {
                self.save_from_editor(index, cx);
                self.close_tab(index, window, cx);
            }
            VimHost::Quit => self.close_tab(index, window, cx),
            VimHost::QuitAll { .. } => keys::quit(cx),
            VimHost::WriteQuit { all } => {
                if *all {
                    self.save_all(cx);
                    self.close_many(index, super::pins::Many::All, window, cx);
                } else {
                    self.save_from_editor(index, cx);
                    self.close_tab(index, window, cx);
                }
            }
            VimHost::Edit(None) => {
                if let Some(tab) = self.tabs.get(index) {
                    self.new_tab(tab.group, window, cx);
                }
            }
            VimHost::Edit(Some(name)) => self.vim_open(name, path.as_ref(), window, cx),
            VimHost::Buffer { forward } => self.step_tab(*forward, window, cx),
            VimHost::Split { vertical } => {
                let direction =
                    if *vertical { super::groups::Direction::Right } else { super::groups::Direction::Down };
                self.move_active_to_group(direction, true, window, cx);
            }
            VimHost::Read(name) => {
                let Some(target) = self.vim_target(name, path.as_ref()) else {
                    self.report(format!("No note called {name}"), cx);
                    return;
                };
                let Ok(text) = self.session.read_note(&target) else {
                    self.report(format!("Cannot read {}", target.to_string()), cx);
                    return;
                };
                view.update(cx, |editor, cx| editor.vim_read_note(&text, cx));
            }
            VimHost::SetMark { name, offset } => {
                // The lower case marks stay in the note that set them.
                let Some(path) = path else {
                    self.report("This tab is not a note", cx);
                    return;
                };
                marks(cx).insert(*name, (path, *offset));
            }
            VimHost::JumpMark(name) => self.vim_jump_mark(*name, path.as_ref(), view, window, cx),
            VimHost::FileName => {
                let name = path.map(|path| path.to_string());
                view.update(cx, |editor, cx| editor.set_vim_name(name, cx));
            }
        }
    }

    /// The note `name` stands for, opened the way a link to it would be.
    fn vim_target(&self, name: &str, from: Option<&VaultPath>) -> Option<VaultPath> {
        let from = from?;
        let link = Link {
            kind: LinkKind::Wiki,
            target: name.trim().to_string(),
            heading: None,
            alias: None,
            embed: false,
            range: 0..0,
        };
        match link_action(self.session.index(), from, &link) {
            LinkAction::Open(path) => Some(path),
            LinkAction::Nothing | LinkAction::Create(_) => None,
        }
    }

    /// `:e note`: the note `name` names, made when it does not exist yet.
    fn vim_open(&mut self, name: &str, from: Option<&VaultPath>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = from.cloned() else {
            self.report("This tab is not a note", cx);
            return;
        };
        let link = Link {
            kind: LinkKind::Wiki,
            target: name.trim().to_string(),
            heading: None,
            alias: None,
            embed: false,
            range: 0..0,
        };
        self.follow_note_link(&from, &link, window, cx);
    }

    /// `'A`: the note a mark of the window was set in, at the offset it was set on.
    fn vim_jump_mark(
        &mut self,
        name: char,
        path: Option<&VaultPath>,
        view: &Entity<Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((mark, offset)) = marks(cx).get(&name).cloned() else {
            self.report(format!("Mark {name} is not set"), cx);
            return;
        };
        if path == Some(&mark) {
            view.update(cx, |editor, cx| editor.vim_jump_to_offset(offset, cx));
            return;
        }
        self.open_path(&mark, window, cx);
        if let Some(view) = self.open_editor(&mark).cloned() {
            view.update(cx, |editor, cx| editor.vim_jump_to_offset(offset, cx));
        }
    }
}
