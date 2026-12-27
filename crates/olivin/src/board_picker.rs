//! The pickers of a board: the file a card takes, the heading it narrows to, the
//! address of a web card and the name of the note a text card becomes.
//! Contract: `docs/contracts.md`.

use gpui::{Context, Div, Entity, EventEmitter, IntoElement, Render, Stateful, Window, prelude::*};
use olivin_core::{FileKind, VaultPath, Vec2};
use olivin_ui::Theme;
use olivin_whiteboard::{PickKind, WhiteboardView};

use super::{TabKind, Workspace};
use crate::modal::Modal;
use crate::switcher::{DismissSwitcher, OpenMarked, SelectNext, SelectPrevious};

/// What the status line says when "Jump to group" finds no group to jump to.
const NO_GROUP: &str = "No group here";

/// What the status line says when a card cannot become a note.
const CANNOT_CONVERT: &str = "cannot convert the card";

/// Which picker is open, and so what a taken row or the typed text does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Pick {
    Note,
    Media,
    Swap,
    Heading,
    Address,
    EditAddress,
    Convert,
    Jump,
    /// The background picture of a group.
    Background,
}

impl Pick {
    /// The line the field says above what the user types.
    fn placeholder(self) -> &'static str {
        match self {
            Self::Note => "Add note to board…",
            Self::Media => "Add media to board…",
            Self::Swap => "Swap file…",
            Self::Heading => "Narrow to heading…",
            Self::Address | Self::EditAddress => "Address of the web page…",
            Self::Convert => "Name of the new note…",
            Self::Jump => "Jump to group…",
            Self::Background => "Set background picture…",
        }
    }

    /// Whether the picker offers rows of the vault rather than only typed text.
    fn has_rows(self) -> bool {
        matches!(self, Self::Note | Self::Media | Self::Swap | Self::Heading | Self::Jump | Self::Background)
    }
}

/// A row of a picker: what it says, and what it takes when it is chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) value: String,
    pub(super) label: String,
}

impl Row {
    fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self { value: value.into(), label: label.into() }
    }
}

pub(super) enum PickEvent {
    /// The text of the field changed: the rows are filtered again.
    Query,
    /// What was taken: the value of a row, or the typed text.
    Take(String),
    Dismiss,
}

/// One picker of a board, with the rows it offers and what it does with them.
pub(super) struct BoardPicker {
    pub(super) modal: Modal<Row>,
    pick: Pick,
    /// Where a card the picker adds goes, in board units.
    at: Vec2,
    /// The card the picker works on, when it works on one.
    card: Option<String>,
    /// The folder of the board, where "Convert to file" makes its note.
    folder: Option<VaultPath>,
    rows: Vec<Row>,
}

impl EventEmitter<PickEvent> for BoardPicker {}

impl BoardPicker {
    fn new(
        pick: Pick,
        at: Vec2,
        card: Option<String>,
        folder: Option<VaultPath>,
        rows: Vec<Row>,
        text: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let modal = Modal::with_text(text, pick.placeholder(), |_| PickEvent::Query, cx);
        if !modal.query(cx).is_empty() {
            // A prefilled answer is replaced by what the user types.
            modal.select_all(cx);
        }
        cx.subscribe(&cx.entity(), |this, _, _: &PickEvent, cx| this.set_rows(cx)).detach();
        Self { modal, pick, at, card, folder, rows }
    }

    fn set_rows(&mut self, cx: &mut Context<Self>) {
        let query = self.modal.query(cx).trim().to_lowercase();
        let rows = self.rows.iter().filter(|row| row.label.to_lowercase().contains(&query)).cloned();
        self.modal.set_rows(rows.collect(), cx);
    }

    fn choose_marked(&mut self, cx: &mut Context<Self>) {
        if !self.pick.has_rows() {
            let text = self.modal.query(cx).trim().to_owned();
            return cx.emit(PickEvent::Take(text));
        }
        if let Some(row) = self.modal.selected() {
            cx.emit(PickEvent::Take(row.value.clone()));
        }
    }
}

fn row_line(line: Stateful<Div>, row: &Row, _: &Theme) -> Stateful<Div> {
    line.child(row.label.clone())
}

fn chosen(row: &Row) -> PickEvent {
    PickEvent::Take(row.value.clone())
}

impl Render for BoardPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.modal.first_query(|_| PickEvent::Query, cx);
        self.modal
            .render("board-picker", "↵ to choose", chosen, row_line, window, cx)
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.modal.navigate(true, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.modal.navigate(false, cx)))
            .on_action(cx.listener(|this, _: &OpenMarked, _, cx| this.choose_marked(cx)))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(PickEvent::Dismiss)))
    }
}

impl Workspace {
    /// The board in the active tab, when a board is what the user looks at.
    pub(super) fn board_in_front(&self) -> Option<Entity<WhiteboardView>> {
        let tab = self.active.and_then(|index| self.tabs.get(index))?;
        match &tab.kind {
            TabKind::Canvas(view) => Some(view.clone()),
            TabKind::Note(_)
            | TabKind::File(_)
            | TabKind::Base(_)
            | TabKind::Graph(_)
            | TabKind::Web(_)
            | TabKind::Widget(_)
            | TabKind::Terminal(_)
            | TabKind::Agent(_)
            | TabKind::Kanban(_)
            | TabKind::Tasks(_)
            | TabKind::Git(_)
            | TabKind::Panel(_)
            | TabKind::Empty
            | TabKind::Parked => None,
        }
    }

    /// Opens the picker a right click on the board asked for.
    pub(super) fn pick_board_file(&mut self, kind: PickKind, at: Vec2, window: &mut Window, cx: &mut Context<Self>) {
        let pick = match kind {
            PickKind::Note => Pick::Note,
            PickKind::Media => Pick::Media,
        };
        self.pick_board(pick, at, None, window, cx);
    }

    /// Opens a picker of the board: the rows it offers and the text it starts
    /// with come from the pick and from the card it works on.
    pub(super) fn pick_board(
        &mut self,
        pick: Pick,
        at: Vec2,
        card: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.board_in_front() else { return };
        let folder =
            self.active.and_then(|index| self.tabs.get(index)).and_then(|tab| tab.path()).and_then(VaultPath::parent);
        let node = card.and_then(|card| view.read(cx).doc().node(card).cloned());
        let rows = match pick {
            Pick::Note | Pick::Media | Pick::Swap | Pick::Background => self.file_rows(pick),
            Pick::Heading => node
                .as_ref()
                .and_then(|node| node.file.as_deref())
                .and_then(VaultPath::new)
                .map(|file| self.heading_rows(&file))
                .unwrap_or_default(),
            Pick::Jump => group_rows(view.read(cx)),
            Pick::Address | Pick::EditAddress | Pick::Convert => Vec::new(),
        };
        let text = match pick {
            Pick::EditAddress => node.as_ref().and_then(|node| node.url.clone()),
            Pick::Convert => node
                .as_ref()
                .and_then(|node| node.text.as_deref())
                .and_then(|text| text.lines().next())
                .map(str::to_owned),
            _ => None,
        }
        .unwrap_or_default();
        self.dismiss_modal(window, cx);
        let picker = cx.new(|cx| BoardPicker::new(pick, at, card.map(str::to_owned), folder, rows, text, cx));
        cx.subscribe_in(&picker, window, |this, _, event: &PickEvent, window, cx| {
            this.board_picker_event(event, window, cx);
        })
        .detach();
        window.focus(&picker.read(cx).modal.focus_handle(cx));
        self.board_picker = Some(picker);
        cx.notify();
    }

    /// The rows of files a card can take: notes, other files, or both.
    fn file_rows(&self, pick: Pick) -> Vec<Row> {
        self.session
            .entries()
            .iter()
            .filter(|entry| !entry.is_dir)
            .filter(|entry| match pick {
                Pick::Media => entry.path.kind() == FileKind::Other,
                Pick::Note => entry.path.kind() == FileKind::Note,
                Pick::Background => super::file_view::is_picture(&entry.path),
                _ => matches!(entry.path.kind(), FileKind::Note | FileKind::Other),
            })
            .map(|entry| Row::new(entry.path.as_str(), entry.path.as_str()))
            .collect()
    }

    /// The headings of `file`, in the order the note writes them.
    fn heading_rows(&self, file: &VaultPath) -> Vec<Row> {
        self.session
            .index()
            .headings(file)
            .iter()
            .map(|heading| Row::new(format!("#{}", heading.text), heading.text.clone()))
            .collect()
    }

    /// Opens the list of groups to jump to, which is what the "Jump to group"
    /// command runs.
    pub(super) fn jump_to_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.board_in_front() else { return self.report(NO_GROUP, cx) };
        if view.read(cx).groups().is_empty() {
            return self.report(NO_GROUP, cx);
        }
        self.pick_board(Pick::Jump, Vec2::ZERO, None, window, cx);
    }

    fn board_picker_event(&mut self, event: &PickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let taken = self.board_picker.as_ref().map(|picker| {
            let picker = picker.read(cx);
            (picker.pick, picker.at, picker.card.clone(), picker.folder.clone())
        });
        let Some((pick, at, card, folder)) = taken else { return };
        match event {
            PickEvent::Query => {}
            PickEvent::Dismiss => self.dismiss_modal(window, cx),
            PickEvent::Take(value) => {
                let value = value.clone();
                self.dismiss_modal(window, cx);
                self.board_taken(pick, at, card.as_deref(), folder.as_ref(), &value, cx);
            }
        }
    }

    /// Does what the picker `pick` was open for, with the value taken.
    fn board_taken(
        &mut self,
        pick: Pick,
        at: Vec2,
        card: Option<&str>,
        folder: Option<&VaultPath>,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.board_in_front() else { return };
        match pick {
            Pick::Note | Pick::Media | Pick::Swap => match (pick, card) {
                (Pick::Swap, Some(card)) => {
                    view.update(cx, |view, cx| view.set_card_file(card, value.to_owned(), cx));
                }
                _ => view.update(cx, |view, cx| view.add_file_card_at(value.to_owned(), at, cx)),
            },
            Pick::Heading => {
                let Some(card) = card else { return };
                view.update(cx, |view, cx| view.set_card_subpath(card, Some(value.to_owned()), cx));
            }
            Pick::Address => view.update(cx, |view, cx| view.add_web_card(value, at, cx)),
            Pick::EditAddress => {
                let Some(card) = card else { return };
                view.update(cx, |view, cx| view.set_card_url(card, value, cx));
            }
            Pick::Convert => self.convert_card(&view, card, folder, value, cx),
            Pick::Jump => view.update(cx, |view, cx| view.jump_to(value, cx)),
            Pick::Background => {
                let Some(card) = card else { return };
                view.update(cx, |view, cx| view.set_group_background(card, Some(value.to_owned()), cx));
            }
        }
    }

    /// Makes a note of the text of the card `card`, in the folder of the board,
    /// and points the card at it.
    fn convert_card(
        &mut self,
        view: &Entity<WhiteboardView>,
        card: Option<&str>,
        folder: Option<&VaultPath>,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = card else { return };
        let name = name.trim();
        if name.is_empty() {
            return self.report(format!("{CANNOT_CONVERT}: the name is empty"), cx);
        }
        let file = if name.ends_with(".md") { name.to_owned() } else { format!("{name}.md") };
        let Some(path) = folder.map_or_else(|| VaultPath::new(&file), |folder| folder.join(&file)) else {
            return self.report(format!("{CANNOT_CONVERT}: {file} is not a name a note can take"), cx);
        };
        if self.session.entries().iter().any(|entry| entry.path == path) {
            return self.report(format!("{CANNOT_CONVERT}: {} already exists", path.as_str()), cx);
        }
        let text = view.read(cx).doc().node(card).and_then(|node| node.text.clone()).unwrap_or_default();
        match self.session.create_new(&path, &text) {
            Ok(change) => {
                self.wrote_file(&path, &text, cx);
                self.changed(change, cx);
                let file = path.as_str().to_owned();
                view.update(cx, |view, cx| view.set_card_file(card, file, cx));
            }
            Err(error) => self.report(format!("{CANNOT_CONVERT}: {error}"), cx),
        }
    }

    /// Opens an address of a board card or of its menu, or says why it cannot.
    pub(super) fn open_board_address(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        let address = address.trim();
        if self.open_web_link(address, window, cx) {
            return;
        }
        if address.starts_with("http://") || address.starts_with("https://") || address.starts_with("mailto:") {
            #[cfg(not(test))]
            cx.open_url(address);
            #[cfg(test)]
            {
                let _ = cx;
                self.board_urls.push(address.to_owned());
            }
        } else {
            self.report(format!("Cannot open {address}"), cx);
        }
    }
}

/// The groups of a board as rows of the picker, named as the user reads them.
fn group_rows(view: &WhiteboardView) -> Vec<Row> {
    view.groups()
        .into_iter()
        .map(|(id, label)| {
            let label = if label.trim().is_empty() { "Untitled group".to_owned() } else { label };
            Row::new(id, label)
        })
        .collect()
}

#[cfg(test)]
impl BoardPicker {
    /// The line the field says above what the user types.
    pub(super) fn prompt(&self) -> &'static str {
        self.pick.placeholder()
    }

    /// What the field holds, which "Edit address" and "Convert to file" fill in.
    pub(super) fn text(&self, cx: &gpui::App) -> String {
        self.modal.query(cx)
    }
}

#[cfg(test)]
impl Workspace {
    /// The line the field of the picker on screen says above what the user types.
    pub(crate) fn board_picker_prompt_for_test(&self, cx: &gpui::App) -> Option<&'static str> {
        Some(self.board_picker.as_ref()?.read(cx).prompt())
    }

    /// What the field of the picker on screen holds.
    pub(crate) fn board_picker_text_for_test(&self, cx: &gpui::App) -> Option<String> {
        Some(self.board_picker.as_ref()?.read(cx).text(cx))
    }

    /// Whether a picker of a board is on screen.
    pub(crate) fn board_picker_open_for_test(&self) -> bool {
        self.board_picker.is_some()
    }

    /// The rows of the picker on screen, as they say them.
    pub(crate) fn board_picker_rows_for_test(&self, cx: &gpui::App) -> Option<Vec<String>> {
        let picker = self.board_picker.as_ref()?.read(cx);
        Some(picker.modal.rows().iter().map(|row| row.label.clone()).collect())
    }

    /// The addresses the app asked the browser of the system to open.
    pub(crate) fn board_urls_for_test(&self) -> Vec<String> {
        self.board_urls.clone()
    }
}
