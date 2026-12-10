//! Draws a base result and reports interactions to the host without changing the vault.

mod list;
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
use olivin_bases::model::View;
use olivin_bases::query::ViewResult;
use olivin_core::VaultPath;
use olivin_editor::WebPicture;
use olivin_markdown::PropertyValue;
use olivin_ui::{FONT_UI_SMALL, theme};

#[derive(Clone, Debug)]
pub enum BaseViewEvent {
    Open { path: VaultPath, new_tab: bool },
    OpenLink { target: String, from: VaultPath },
    OpenUrl(String),
    SetProperty { path: VaultPath, key: String, value: Option<PropertyValue> },
    MoveFile { path: VaultPath, folder: Option<VaultPath> },
    NewNote { properties: Vec<(String, PropertyValue)> },
    ViewChanged(View),
    Menu { menu: BaseMenu, position: Point<Pixels> },
}

#[derive(Clone, Debug)]
pub enum BaseMenu {
    Column(String),
    Files(Vec<VaultPath>),
    Summary(String),
}

pub struct BaseView {
    root: PathBuf,
    focus: FocusHandle,
    view: View,
    result: Rc<ViewResult>,
    shown: Vec<usize>,
    sources: Vec<String>,
    pictures: HashMap<String, WebPicture>,
    table: table::Table,
}

impl BaseView {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            root,
            focus: cx.focus_handle(),
            view: View::default(),
            result: Rc::default(),
            shown: Vec::new(),
            sources: Vec::new(),
            pictures: HashMap::new(),
            table: table::Table::default(),
        }
    }

    pub fn set(&mut self, view: View, result: ViewResult, cx: &mut Context<Self>) {
        let same_view = self.view.kind == view.kind && self.view.name == view.name;
        self.shown = result.columns.iter().enumerate().filter_map(|(i, column)| column.shown.then_some(i)).collect();
        self.view = view;
        self.result = Rc::new(result);
        if self.kind() == "table" {
            self.table.reset(&self.view, &self.result, &self.shown, same_view);
        }
        let mut seen = HashSet::new();
        self.sources = self
            .result
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .flat_map(|row| {
                self.shown.iter().filter_map(|index| row.cells.get(*index)).filter_map(values::image_address)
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

    pub fn extra(_view: &View) -> Vec<String> {
        Vec::new()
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
        if self.kind() == "list" {
            return body.child(self.render_list(cx));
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
mod list_tests;
#[cfg(test)]
mod table_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod values_tests;
