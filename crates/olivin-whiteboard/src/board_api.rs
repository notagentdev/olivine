//! What the menus of the host and the cards ask of the board beyond stage 5: the background picture of a group,
//! paste, select all and the in-place edit of a note card. Contract: `docs/contracts.md`, "Whiteboards: Markdown
//! in cards, group pictures, menus".

pub(crate) mod ai;

use gpui::{Context, Window};
use olivin_canvas::{BackgroundStyle, Node, NodeType};
use olivin_core::{Rect, Vec2};

use crate::interact::{self, NEW_CARD};
use crate::{WhiteboardEvent, WhiteboardView, cards, links};

impl WhiteboardView {
    /// Gives the group `id` this background picture (a path of the vault), or takes it away: one undo step.
    pub fn set_group_background(&mut self, id: &str, picture: Option<String>, cx: &mut Context<Self>) {
        let before = self.doc.clone();
        if !self.locked() && self.doc.set_background(id, picture.as_deref()) {
            self.changed(before, cx);
        }
    }

    /// How the picture of the group `id` fills it: one undo step.
    pub fn set_group_background_style(&mut self, id: &str, style: BackgroundStyle, cx: &mut Context<Self>) {
        let before = self.doc.clone();
        if !self.locked() && self.doc.set_background_style(id, style) {
            self.changed(before, cx);
        }
    }

    /// Puts the camera of the board where the host wants it.
    pub fn set_camera(&mut self, camera: olivin_core::Camera, cx: &mut Context<Self>) {
        self.camera.set(Some(camera));
        cx.notify();
    }

    /// Selects every card, as `secondary-a` does.
    pub fn select_all_cards(&mut self, cx: &mut Context<Self>) {
        self.links.clear();
        interact::select_all(&self.doc, &mut self.selected);
        cx.notify();
    }

    /// What the clipboard held, as a card with its middle at `at`: an address makes a web card, any other text a
    /// text card. The card is the selection; one undo step.
    pub fn paste_at(&mut self, at: Vec2, text: &str, cx: &mut Context<Self>) {
        let text = text.trim();
        if self.locked() || text.is_empty() {
            return;
        }
        let web = !text.contains(char::is_whitespace) && (text.starts_with("http://") || text.starts_with("https://"));
        if web {
            return self.add_web_card(text, at, cx);
        }
        let before = self.doc.clone();
        let id = self.doc.add_text_node(Rect::from_center_size(at, NEW_CARD), text);
        self.selected = vec![id];
        self.links.clear();
        self.changed(before, cx);
    }

    /// The text of the note a file card shows, if it is a note the board was given.
    pub(crate) fn note_text(&self, node: &Node) -> Option<String> {
        if node.kind != NodeType::File {
            return None;
        }
        let file = node.file.as_deref()?;
        let key = cards::text_key(file, node.subpath.as_deref());
        if self.file_images.contains_key(key.as_ref()) {
            return None;
        }
        self.file_texts.borrow().get(key.as_ref()).cloned()
    }

    /// Opens the editor over the note card `node` with the text of its note, or of the part it shows.
    pub(crate) fn begin_note_edit(&mut self, node: &Node, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(text), Some(file)) = (self.note_text(node), node.file.clone()) else { return };
        self.selected = vec![node.id.clone()];
        self.readers.remove(&node.id);
        let edit = interact::Edit { id: node.id.clone(), before: text };
        self.begin_edit(edit, window, cx);
        if let Some(editing) = self.edit.as_mut() {
            editing.note = Some((file, node.subpath.clone()));
        }
    }

    /// The edit of the open note card that is not saved yet: its file, its part, the text the card showed before
    /// this change and the text now. The text becomes the new `before`; the edit stays open.
    pub fn unsaved_note_edit(&mut self, cx: &gpui::App) -> Option<(String, Option<String>, String, String)> {
        let editing = self.edit.as_mut()?;
        let (file, subpath) = editing.note.clone()?;
        let text = editing.editor.read(cx).text().to_owned();
        if text == editing.edit.before {
            return None;
        }
        let before = std::mem::replace(&mut editing.edit.before, text.clone());
        Some((file, subpath, before, text))
    }

    /// The text of the open note card could not be saved: its `before` stays what it was.
    pub fn keep_note_edit_before(&mut self, before: String) {
        if let Some(editing) = self.edit.as_mut() {
            editing.edit.before = before;
        }
    }

    /// Opens the note card of `file` and `subpath` again with `text`, still counted from `before`, after the host
    /// could not save it. An edit that was opened meanwhile ends first. Does nothing when the card is gone.
    pub fn resume_note_edit(
        &mut self,
        file: &str,
        subpath: Option<&str>,
        before: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self
            .doc
            .nodes
            .iter()
            .find(|node| {
                node.kind == NodeType::File && node.file.as_deref() == Some(file) && node.subpath.as_deref() == subpath
            })
            .map(|node| node.id.clone())
        else {
            return;
        };
        // Two note cards that both cannot be saved must not take turns for ever.
        let typed = |editing: &crate::Editing| {
            editing.note.is_some() && editing.editor.read(cx).text() != editing.edit.before.as_str()
        };
        if self.edit.as_ref().is_some_and(typed) {
            return;
        }
        self.end_edit(window, cx);
        self.selected = vec![id.clone()];
        self.readers.remove(&id);
        self.begin_edit(interact::Edit { id, before: text.to_owned() }, window, cx);
        if let Some(editing) = self.edit.as_mut() {
            editing.edit.before = before.to_owned();
            editing.note = Some((file.to_owned(), subpath.map(str::to_owned)));
        }
    }

    /// Records `before` as one undo step and tells the host.
    fn changed(&mut self, before: olivin_canvas::CanvasDoc, cx: &mut Context<Self>) {
        links::record(&mut self.history, &self.doc, before);
        cx.emit(WhiteboardEvent::Changed);
        cx.notify();
    }
}
