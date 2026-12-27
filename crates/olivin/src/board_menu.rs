//! The menu of a board: what a right click on the board, on a card or on a link
//! offers. It is the panel of the note menu, with the rows of what it stands for.
//! Contract: `docs/contracts.md`.

use gpui::{
    AnyElement, Context, FocusHandle, KeyDownEvent, Pixels, Point, Subscription, Window, anchored, deferred, div,
    prelude::*, px,
};
use olivin_canvas::{BackgroundStyle, NodeType};
use olivin_core::{FileKind, VaultPath};
use olivin_ui::{IconName, theme};
use olivin_whiteboard::{CardInfo, LinkDirection, MenuTarget, WhiteboardView};

use super::Workspace;
use super::board_picker::Pick;
use super::note_menu::{menu_item, menu_surface};
use crate::named;

/// The width of the menu of a board, wider than the tab menu for its longest row.
const MENU_WIDTH: f32 = 200.;

/// The side of the check mark of a row that is the one in use.
const CHECK_SIZE: f32 = 14.;

/// What a row of the menu of a board does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum MenuAction {
    AddCard,
    AddNote,
    AddMedia,
    AddWebPage,
    CreateGroup,
    Open,
    SwapFile,
    Narrow,
    Whole,
    Edit,
    Convert,
    OpenBrowser,
    EditAddress,
    RenameGroup,
    SetBackground,
    /// Opens the rows of the three styles in place of the menu.
    BackgroundStyles,
    Style(BackgroundStyle),
    RemoveBackground,
    SelectAll,
    Undo,
    Redo,
    Paste,
    Shortcuts,
    Duplicate,
    Group,
    Zoom,
    Remove,
    EditLabel,
    RemoveLabel,
    Direction(LinkDirection),
}

/// The rows of the menu, part by part: a line runs between two parts.
type Parts = Vec<Vec<(&'static str, MenuAction)>>;

/// The menu of a board, while it is on screen.
pub(super) struct BoardMenu {
    parts: Parts,
    /// Where the rows that make a card put it, in board units.
    at: olivin_core::Vec2,
    /// The one card the menu was opened for, when it was.
    card: Option<CardInfo>,
    /// The row that carries the check mark: the direction of the links it was opened for.
    checked: Option<&'static str>,
    position: Point<Pixels>,
    focus: FocusHandle,
    _blur: Subscription,
}

impl BoardMenu {
    #[cfg(test)]
    pub(super) fn rows(&self) -> Vec<&'static str> {
        self.parts.iter().flatten().map(|(label, _)| *label).collect()
    }

    #[cfg(test)]
    pub(super) fn checked(&self) -> Option<&'static str> {
        self.checked
    }
}

/// The rows of the menu of what a right click found.
fn menu_parts(view: &WhiteboardView, target: &MenuTarget) -> Parts {
    match target {
        MenuTarget::Board(_) => board_parts(view),
        MenuTarget::Cards => card_parts(view),
        MenuTarget::Link => link_parts(view),
    }
}

/// The rows of a right click on the board itself: what it can make where the
/// pointer was. A board that is only read offers nothing.
fn board_parts(view: &WhiteboardView) -> Parts {
    let help = vec![("Select all", MenuAction::SelectAll), ("Shortcuts", MenuAction::Shortcuts)];
    if view.settings().read_only {
        return vec![help];
    }
    vec![
        vec![("Add card", MenuAction::AddCard)],
        vec![
            ("Add note from vault", MenuAction::AddNote),
            ("Add media from vault", MenuAction::AddMedia),
            ("Add web page", MenuAction::AddWebPage),
        ],
        vec![("Create group", MenuAction::CreateGroup)],
        vec![("Undo", MenuAction::Undo), ("Redo", MenuAction::Redo), ("Paste", MenuAction::Paste)],
        help,
    ]
}

/// The rows of the styles of a group's background picture, which "Background style" opens.
fn style_parts() -> Parts {
    vec![
        BackgroundStyle::ALL
            .into_iter()
            .map(|style| {
                let label = match style {
                    BackgroundStyle::Cover => "Cover",
                    BackgroundStyle::Ratio => "Keep ratio",
                    BackgroundStyle::Repeat => "Repeat",
                };
                (label, MenuAction::Style(style))
            })
            .collect(),
    ]
}

/// The rows of a right click on the cards: those of the one card it was opened
/// for, then those every selection has.
fn card_parts(view: &WhiteboardView) -> Parts {
    let cards = view.selected_cards();
    if cards.is_empty() {
        return Vec::new();
    }
    let read_only = view.settings().read_only;
    let mut parts: Parts = Vec::new();
    if let [card] = cards.as_slice() {
        let mut rows: Vec<(&'static str, MenuAction)> = Vec::new();
        match card.kind {
            NodeType::File if card.file.is_some() => {
                rows.push(("Open", MenuAction::Open));
                if !read_only {
                    rows.push(("Swap file", MenuAction::SwapFile));
                    if card.file.as_deref().and_then(VaultPath::new).is_some_and(|path| path.kind() == FileKind::Note) {
                        rows.push(("Narrow to heading", MenuAction::Narrow));
                    }
                    if card.subpath.is_some() {
                        rows.push(("Show whole file", MenuAction::Whole));
                    }
                }
            }
            NodeType::Text if !read_only => {
                rows.push(("Edit", MenuAction::Edit));
                rows.push(("Convert to file", MenuAction::Convert));
            }
            NodeType::Link if card.url.is_some() => {
                rows.push(("Open in browser", MenuAction::OpenBrowser));
                if !read_only {
                    rows.push(("Edit address", MenuAction::EditAddress));
                }
            }
            NodeType::Group if !read_only => {
                rows.push(("Rename group", MenuAction::RenameGroup));
                rows.push(("Set background picture…", MenuAction::SetBackground));
                if view.doc().node(&card.id).and_then(|node| node.background_picture()).is_some() {
                    rows.push(("Background style", MenuAction::BackgroundStyles));
                    rows.push(("Remove background picture", MenuAction::RemoveBackground));
                }
            }
            NodeType::File | NodeType::Text | NodeType::Link | NodeType::Group => {}
        }
        if !rows.is_empty() {
            parts.push(rows);
        }
    }
    let one_group = matches!(cards.as_slice(), [card] if card.kind == NodeType::Group);
    let mut rows: Vec<(&'static str, MenuAction)> = Vec::new();
    if !read_only {
        rows.push(("Duplicate", MenuAction::Duplicate));
        if !one_group {
            rows.push(("Create group", MenuAction::Group));
        }
    }
    rows.push(("Zoom to selection", MenuAction::Zoom));
    if !read_only {
        rows.push(("Remove", MenuAction::Remove));
    }
    parts.push(rows);
    parts
}

/// The rows of a right click on a link: its label, its direction, and removal.
fn link_parts(view: &WhiteboardView) -> Parts {
    if view.settings().read_only {
        return Vec::new();
    }
    let mut label = vec![("Edit label", MenuAction::EditLabel)];
    if has_label(view) {
        label.push(("Remove label", MenuAction::RemoveLabel));
    }
    vec![
        label,
        vec![
            ("Nondirectional", MenuAction::Direction(LinkDirection::None)),
            ("Unidirectional", MenuAction::Direction(LinkDirection::Forward)),
            ("Bidirectional", MenuAction::Direction(LinkDirection::Both)),
        ],
        vec![("Remove", MenuAction::Remove)],
    ]
}

/// Whether the links the menu was opened for carry a label.
fn has_label(view: &WhiteboardView) -> bool {
    let links = view.selected_links();
    view.doc()
        .edges
        .iter()
        .any(|edge| links.contains(&edge.id) && edge.label.as_ref().is_some_and(|label| !label.trim().is_empty()))
}

/// The row the check mark goes on for the direction the links have.
fn checked_row(direction: Option<LinkDirection>) -> Option<&'static str> {
    match direction? {
        LinkDirection::None => Some("Nondirectional"),
        LinkDirection::Forward => Some("Unidirectional"),
        LinkDirection::Both => Some("Bidirectional"),
    }
}

impl Workspace {
    /// Opens the menu of a board where the pointer was.
    pub(super) fn open_board_menu(
        &mut self,
        target: MenuTarget,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.board_in_front() else { return };
        let (parts, card, checked) = {
            let view = view.read(cx);
            let parts = menu_parts(view, &target);
            let card = match target {
                MenuTarget::Cards => view.selected_cards().into_iter().next(),
                _ => None,
            };
            let checked = match target {
                MenuTarget::Link => checked_row(view.link_direction()),
                _ => None,
            };
            (parts, card, checked)
        };
        if parts.iter().all(Vec::is_empty) {
            return;
        }
        let at = match target {
            MenuTarget::Board(at) => at,
            _ => olivin_core::Vec2::ZERO,
        };
        self.show_board_menu((parts, checked), at, card, position, window, cx);
    }

    /// Puts these rows, with the one that carries the check mark, on screen at `position`.
    fn show_board_menu(
        &mut self,
        (parts, checked): (Parts, Option<&'static str>),
        at: olivin_core::Vec2,
        card: Option<CardInfo>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, window, |this, _, cx| {
            this.board_menu = None;
            cx.notify();
        });
        window.focus(&focus);
        self.board_menu = Some(BoardMenu { parts, at, card, checked, position, focus, _blur: blur });
        cx.notify();
    }

    pub(super) fn dismiss_board_menu(&mut self, cx: &mut Context<Self>) {
        if self.board_menu.take().is_some() {
            cx.notify();
        }
    }

    /// The menu of a board, when one is open.
    pub(super) fn board_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.board_menu.as_ref()?;
        let theme = theme(cx).clone();
        let (position, focus) = (menu.position, menu.focus.clone());
        let (at, card, checked) = (menu.at, menu.card.clone(), menu.checked);
        let mut rows: Vec<AnyElement> = Vec::new();
        for (part, items) in menu.parts.iter().enumerate() {
            if part > 0 {
                rows.push(
                    named(div().h(px(1.)).my(px(4.)).bg(theme.border), format!("board-menu-line-{part}"))
                        .into_any_element(),
                );
            }
            for (index, (label, action)) in items.iter().enumerate() {
                let (label, action) = (*label, *action);
                let card = card.as_ref().map(|card| card.id.clone());
                let mut item = menu_item(format!("board-menu-item-{part}-{index}"), label, theme.text, &theme);
                if checked == Some(label) {
                    item = item
                        .child(div().flex_1())
                        .child(olivin_ui::icon(IconName::Check).size(px(CHECK_SIZE)).text_color(theme.accent));
                }
                rows.push(
                    item.on_click(cx.listener(move |this, _, window, cx| {
                        this.board_menu = None;
                        this.board_menu_action(action, at, card.as_deref(), position, window, cx);
                        cx.notify();
                    }))
                    .into_any_element(),
                );
            }
        }
        let panel = named(menu_surface(&theme).w(px(MENU_WIDTH)), "board-menu")
            .track_focus(&focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.dismiss_board_menu(cx);
                }
            }))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.dismiss_board_menu(cx)))
            .children(rows);
        Some(deferred(anchored().position(position).snap_to_window().child(panel)).into_any_element())
    }

    /// Does what a row of the menu of a board says.
    fn board_menu_action(
        &mut self,
        action: MenuAction,
        at: olivin_core::Vec2,
        card: Option<&str>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.board_in_front() else { return };
        match action {
            MenuAction::AddCard => view.update(cx, |view, cx| view.add_card_at(at, window, cx)),
            MenuAction::AddNote => self.pick_board(Pick::Note, at, None, window, cx),
            MenuAction::AddMedia => self.pick_board(Pick::Media, at, None, window, cx),
            MenuAction::AddWebPage => self.pick_board(Pick::Address, at, None, window, cx),
            MenuAction::CreateGroup | MenuAction::Group => {
                view.update(cx, |view, cx| view.create_group(at, window, cx));
            }
            MenuAction::Open => {
                let file = card.and_then(|card| view.read(cx).doc().node(card)).and_then(|node| node.file.clone());
                let Some(file) = file else { return };
                match VaultPath::new(&file) {
                    Some(path) => self.open_path(&path, window, cx),
                    None => self.report(format!("cannot open {file}"), cx),
                }
            }
            MenuAction::SwapFile => self.pick_board(Pick::Swap, at, card, window, cx),
            MenuAction::Narrow => self.pick_board(Pick::Heading, at, card, window, cx),
            MenuAction::Whole => {
                let Some(card) = card else { return };
                view.update(cx, |view, cx| view.set_card_subpath(card, None, cx));
            }
            MenuAction::Edit => view.update(cx, |view, cx| view.edit_card(window, cx)),
            MenuAction::Convert => self.pick_board(Pick::Convert, at, card, window, cx),
            MenuAction::OpenBrowser => {
                let url = card.and_then(|card| view.read(cx).doc().node(card)).and_then(|node| node.url.clone());
                if let Some(url) = url {
                    self.open_board_address(&url, window, cx);
                }
            }
            MenuAction::EditAddress => self.pick_board(Pick::EditAddress, at, card, window, cx),
            MenuAction::RenameGroup => view.update(cx, |view, cx| view.rename_group(window, cx)),
            MenuAction::SetBackground => self.pick_board(Pick::Background, at, card, window, cx),
            MenuAction::BackgroundStyles => {
                let Some(card) = card else { return };
                let style = view.read(cx).doc().node(card).map(|node| node.background_style());
                let checked = style_parts()
                    .into_iter()
                    .flatten()
                    .find(|(_, action)| style.is_some_and(|style| *action == MenuAction::Style(style)))
                    .map(|(label, _)| label);
                let info = view.read(cx).selected_cards().into_iter().find(|info| info.id == card);
                self.show_board_menu((style_parts(), checked), at, info, position, window, cx);
            }
            MenuAction::Style(style) => {
                let Some(card) = card else { return };
                view.update(cx, |view, cx| view.set_group_background_style(card, style, cx));
            }
            MenuAction::RemoveBackground => {
                let Some(card) = card else { return };
                view.update(cx, |view, cx| view.set_group_background(card, None, cx));
            }
            MenuAction::SelectAll => view.update(cx, |view, cx| view.select_all_cards(cx)),
            MenuAction::Undo => view.update(cx, |view, cx| view.undo_now(cx)),
            MenuAction::Redo => view.update(cx, |view, cx| view.redo_now(cx)),
            MenuAction::Paste => {
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                if let Some(text) = text {
                    view.update(cx, |view, cx| view.paste_at(at, &text, cx));
                }
            }
            MenuAction::Shortcuts => view.update(cx, |view, cx| view.show_shortcuts(cx)),
            MenuAction::Duplicate => view.update(cx, |view, cx| view.duplicate_selection(cx)),
            MenuAction::Zoom => view.update(cx, |view, cx| view.zoom_to_selection(cx)),
            MenuAction::Remove => view.update(cx, |view, cx| view.remove_selection(cx)),
            MenuAction::EditLabel => view.update(cx, |view, cx| view.edit_label(window, cx)),
            MenuAction::RemoveLabel => view.update(cx, |view, cx| view.remove_label(cx)),
            MenuAction::Direction(direction) => {
                view.update(cx, |view, cx| view.set_link_direction(direction, cx));
            }
        }
    }
}

#[cfg(test)]
impl Workspace {
    /// The rows of the menu of a board, while it is open.
    pub(crate) fn board_menu_rows_for_test(&self) -> Vec<&'static str> {
        self.board_menu.as_ref().map(BoardMenu::rows).unwrap_or_default()
    }

    /// The row of the menu of a board that carries the check mark.
    pub(crate) fn board_menu_checked_for_test(&self) -> Option<&'static str> {
        self.board_menu.as_ref()?.checked()
    }
}
