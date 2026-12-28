//! Draws a base result and reports interactions to the host without changing the vault.

mod cards;
mod kanban;
mod list;
mod map;
mod map_draw;
mod selection;
mod table;
mod values;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Pixels, Point, Render, Styled, Window, div, px,
};
use olivin_bases::map::LatLng;
use olivin_bases::model::View;
use olivin_bases::query::ViewResult;
use olivin_core::VaultPath;
use olivin_editor::WebPicture;
use olivin_markdown::PropertyValue;
use olivin_ui::{FONT_UI_SMALL, theme};

pub use map::MapCamera;

#[derive(Clone, Debug)]
pub enum BaseViewEvent {
    Open {
        path: VaultPath,
        new_tab: bool,
    },
    OpenLink {
        target: String,
        from: VaultPath,
    },
    OpenUrl(String),
    SetProperty {
        path: VaultPath,
        key: String,
        value: Option<PropertyValue>,
    },
    MoveFile {
        path: VaultPath,
        folder: Option<VaultPath>,
    },
    NewNote {
        properties: Vec<(String, PropertyValue)>,
        place: NotePlace,
    },
    ViewChanged(View),
    Menu {
        menu: BaseMenu,
        position: Point<Pixels>,
    },
    /// Addresses a map needs; the host answers with `set_map_resources`.
    Fetch(Vec<String>),
    /// The user said yes to loading map tiles.
    MapConsent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotePlace {
    Host,
    Folder(Option<VaultPath>),
}

#[derive(Clone, Debug)]
pub enum BaseMenu {
    Column(String),
    Files(Vec<VaultPath>),
    Summary(String),
    /// A place on a map where no marker is.
    Place {
        at: LatLng,
        zoom: f64,
    },
    /// A marker of a map.
    Marker {
        path: VaultPath,
        at: LatLng,
    },
}

pub struct BaseView {
    root: PathBuf,
    focus: FocusHandle,
    view: View,
    result: Rc<ViewResult>,
    shown: Vec<usize>,
    cover_column: Option<usize>,
    sources: Vec<String>,
    pictures: HashMap<String, WebPicture>,
    table: table::Table,
    cards: cards::Cards,
    list: list::Lines,
    board: kanban::Board,
    map: map::MapState,
    /// The view is as high as its content: the note around it scrolls.
    fit: bool,
}

/// A view as high as its content draws this many rows of a list whole.
const FIT_ROWS: usize = 200;
/// A longer list scrolls in this room.
const FIT_HEIGHT: gpui::Pixels = px(6000.);

impl BaseView {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            root,
            focus: cx.focus_handle(),
            view: View::default(),
            result: Rc::default(),
            shown: Vec::new(),
            cover_column: None,
            sources: Vec::new(),
            pictures: HashMap::new(),
            table: table::Table::default(),
            cards: cards::Cards::default(),
            list: list::Lines::default(),
            board: kanban::Board::default(),
            map: map::MapState::default(),
            fit: false,
        }
    }

    /// Makes the view as high as its content, for a note that scrolls around it.
    pub fn set_fit(&mut self) {
        self.fit = true;
    }

    /// The rows of a list: only the ones near the viewport, or all of them in a view as high as its content.
    fn rows(
        &self,
        state: &gpui::ListState,
        cx: &Context<Self>,
        row: impl Fn(&Self, usize, &Context<Self>) -> gpui::AnyElement + 'static,
    ) -> gpui::AnyElement {
        let count = state.item_count();
        if self.fit && count <= FIT_ROWS {
            return div().children((0..count).map(|index| row(self, index, cx))).into_any_element();
        }
        let rows = gpui::list(state.clone(), cx.processor(move |this: &mut Self, index, _, cx| row(this, index, cx)));
        if self.fit {
            div().h(FIT_HEIGHT).occlude().child(rows.size_full()).into_any_element()
        } else {
            rows.size_full().into_any_element()
        }
    }

    pub fn set(&mut self, view: View, result: ViewResult, cx: &mut Context<Self>) {
        let same_view = self.view.kind == view.kind && self.view.name == view.name;
        if !same_view {
            self.cards = cards::Cards::default();
            self.list = list::Lines::default();
            self.map = map::MapState::default();
        }
        self.shown = result.columns.iter().enumerate().filter_map(|(i, column)| column.shown.then_some(i)).collect();
        self.view = view;
        self.result = Rc::new(result);
        self.cover_column = Self::image_property(&self.view)
            .and_then(|property| self.result.columns.iter().position(|column| column.property == property));
        match self.view.kind.as_deref() {
            Some("cards") => self.cards.set(&self.result),
            Some("list") => self.list.set(&self.result),
            Some("kanban") => self.board.reset(&self.result),
            Some("map") => {
                let result = self.result.clone();
                self.map.resources.borrow_mut().retry();
                self.set_markers(&result);
            }
            Some("table") | None => self.table.reset(&self.view, &self.result, &self.shown, same_view),
            Some(_) => {}
        }
        let mut seen = HashSet::new();
        self.sources = self
            .result
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .flat_map(|row| {
                self.shown
                    .iter()
                    .filter_map(|index| row.cells.get(*index))
                    .filter_map(values::image_address)
                    .chain(self.cover(row).and_then(cards::Cover::address))
            })
            .filter(|address| seen.insert(*address))
            .map(str::to_owned)
            .collect();
        self.pictures.retain(|address, _| seen.contains(address.as_str()));
        cx.notify();
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn extra(view: &View) -> Vec<String> {
        let map = (view.kind.as_deref() == Some("map")).then(|| Self::map_columns(view));
        let mut extra: Vec<String> = Vec::new();
        for property in Self::image_property(view).into_iter().chain(map.into_iter().flatten()) {
            if !view.order.iter().chain(&extra).any(|shown| shown == property) {
                extra.push(property.to_owned());
            }
        }
        extra
    }

    fn image_property(view: &View) -> Option<&str> {
        match view.kind.as_deref() {
            Some("cards" | "kanban") => view.option_text("image").filter(|property| !property.is_empty()),
            _ => None,
        }
    }

    pub fn web_pictures(&self) -> Vec<String> {
        self.sources.clone()
    }

    pub fn set_web_pictures(&mut self, answers: Vec<(String, WebPicture)>, cx: &mut Context<Self>) {
        let answers = answers.into_iter().collect();
        if self.pictures != answers {
            self.pictures = answers;
            cx.notify();
        }
    }

    fn kind(&self) -> &str {
        self.view.kind.as_deref().unwrap_or("table")
    }
}

impl EventEmitter<BaseViewEvent> for BaseView {}

impl Focusable for BaseView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for BaseView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx);
        let body = div()
            .size_full()
            .overflow_hidden()
            .bg(colors.background)
            .text_color(colors.text)
            .text_size(FONT_UI_SMALL)
            .track_focus(&self.focus);
        if self.kind() == "table" {
            return body
                .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.table_key(e, window, cx)))
                .child(self.render_table(window, cx));
        }
        if matches!(self.kind(), "list" | "cards") {
            let (rows, state) = if self.kind() == "list" {
                (self.render_list(cx).into_any_element(), &self.list.state)
            } else {
                (self.render_cards(window, cx).into_any_element(), &self.cards.state)
            };
            return body.relative().child(rows).child(olivin_ui::scrollbar(
                "base-rows-bar",
                gpui::Axis::Vertical,
                state,
            ));
        }
        if self.kind() == "map" {
            return body
                .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.map_key(e, cx)))
                .child(self.render_map(cx));
        }
        if self.kind() == "kanban" {
            return body
                .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.board_key(e, window, cx)))
                .child(self.render_board(window, cx));
        }
        body.child(
            div()
                .px(px(16.))
                .py(px(8.))
                .text_color(colors.text_faint)
                .debug_selector(|| "base-unsupported".to_owned())
                .child(format!("This layout is not supported: {}", self.kind())),
        )
    }
}

#[cfg(test)]
mod cards_tests;
#[cfg(test)]
mod kanban_tests;
#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod table_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod values_tests;
