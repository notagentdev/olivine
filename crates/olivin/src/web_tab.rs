//! The browser tab, and the workspace's ownership of native page visibility.

use gpui::{
    ClickEvent, ClipboardItem, MouseButton, MouseDownEvent, ScrollStrategy, UniformListScrollHandle, deferred,
    uniform_list,
};
use olivin_ui::theme as theme_of;
use olivin_web_view::article::Article;
use olivin_web_view::automation::RefMap;
use olivin_web_view::{WebView, WebViewEvent, normalize_address};
use reqwest::Url;

use super::*;
use crate::commands::actions;
use crate::web_history::{self, Trail};

struct SelectionLabel;

impl gpui::Render for SelectionLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let theme = theme_of(cx);
        div().px(px(8.)).py(px(4.)).bg(theme.background).text_color(theme.text).child("Web selection")
    }
}

const ADDRESS_HEIGHT: f32 = 26.;
const SUGGESTION_HEIGHT: f32 = 28.;
const SUGGESTIONS_SHOWN: usize = 8;
/// The width of the column the reader view draws an article in.
const READING_WIDTH: f32 = 720.;
const READING_PADDING: f32 = 28.;

pub(super) struct WebTab {
    pub(super) page: Entity<WebView>,
    pub(super) input: Entity<Editor>,
    title: Option<String>,
    pub(super) visit: Option<u64>,
    /// The refs of the agent API's snapshots of this page.
    pub(super) refs: RefMap,
    /// The article of the page, when the reader view shows it instead of the page.
    pub(super) reader: Option<Reader>,
    pub(super) trail: Trail,
    /// The pages the address field offers while the user types.
    pub(super) suggest: Option<Suggest>,
}

pub(super) struct Suggest {
    pages: Vec<web_history::Page>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
}

/// A page read as an article: what the reader view shows, as a note in the reading view.
pub(super) struct Reader {
    pub(super) article: Article,
    pub(super) editor: Entity<Editor>,
}

impl Reader {
    pub(super) fn new(article: Article, editor: Entity<Editor>) -> Self {
        Self { article, editor }
    }
}

impl WebTab {
    pub(super) fn new(address: &str, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let page = cx.new(|cx| WebView::new(address, window, cx));
        let address = page.read(cx).address().to_owned();
        let input = cx.new(|cx| Editor::single_line(address, "Enter an address", cx));
        let trail = Trail::default();
        Self { page, input, title: None, visit: None, refs: RefMap::default(), reader: None, trail, suggest: None }
    }

    pub(super) fn connect(&self, cx: &mut Context<Workspace>) {
        cx.subscribe(&self.page, Workspace::web_event).detach();
        let page = self.page.clone();
        cx.subscribe(&self.input, move |this, _, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::Changed) {
                this.suggest_addresses(&page, cx);
            }
        })
        .detach();
        // The lists are loaded when the blocking is first used: with the first page.
        let workspace = cx.entity();
        cx.defer(move |cx| workspace.update(cx, |this, cx| this.apply_web_adblock(false, cx)));
    }

    pub(super) fn title(&self) -> Option<&str> {
        self.title.as_deref().filter(|title| !title.trim().is_empty())
    }

    pub(super) fn header(&self, window: &Window, cx: &mut Context<Workspace>) -> AnyElement {
        let theme = theme(cx).clone();
        let focused = self.input.focus_handle(cx).is_focused(window);
        let field = named(
            div()
                .flex()
                .items_center()
                .flex_1()
                .min_w(px(0.))
                .h(px(ADDRESS_HEIGHT))
                .px(px(8.))
                .rounded(RADIUS_S)
                .bg(theme.control)
                .border_1()
                .border_color(if focused { theme.accent } else { theme.border }),
            "web-address",
        )
        .relative()
        .child(self.input.clone())
        .children(self.suggest.as_ref().filter(|_| focused).map(|suggest| suggestion_list(&self.page, suggest, cx)))
        .capture_key_down(cx.listener({
            let page = self.page.clone();
            move |this, event: &gpui::KeyDownEvent, window, cx| match event.keystroke.key.as_str() {
                key @ ("up" | "down") => {
                    if this.select_suggestion(&page, key == "down", cx) {
                        cx.stop_propagation();
                    }
                }
                "enter" => {
                    cx.stop_propagation();
                    let chosen = this.web_tab(&page).and_then(|web| {
                        let suggest = web.suggest.as_ref()?;
                        Some(suggest.pages.get(suggest.selected?)?.address.clone())
                    });
                    if let Some(address) = chosen
                        && let Some(web) = this.web_tab(&page)
                    {
                        set_address_field(&web.input, address, cx);
                    }
                    this.navigate_web(&page, window, cx);
                }
                "escape" => {
                    cx.stop_propagation();
                    if let Some(web) = this.web_tab(&page) {
                        // The first press closes the list, the next puts the address of the page back.
                        if web.suggest.take().is_none() {
                            set_address_field(&web.input, page.read(cx).address().to_owned(), cx);
                        }
                        cx.notify();
                        this.sync_web_visibility(cx);
                    }
                }
                _ => {}
            }
        }));
        let history =
            [("web-back", IconName::ArrowLeft, "Go back", -1), ("web-forward", IconName::ArrowRight, "Go forward", 1)];
        named(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .flex_none()
                .h(px(VIEW_HEADER_HEIGHT))
                .bg(theme.background)
                .text_size(FONT_UI_SMALL)
                .text_color(theme.text),
            "web-header",
        )
        .children(history.map(|(id, icon, label, step)| {
            let page = self.page.clone();
            let (press, list, click) = (page.clone(), page.clone(), page);
            ribbon_button(id, icon, label, &theme)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.press_history_button(&press, step < 0, event.position, window, cx);
                    }),
                )
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.web.press = None))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_trail_menu(&list, step < 0, event.position, window, cx);
                    }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    // A long press has shown the list instead.
                    if !std::mem::take(&mut this.web.long_pressed) {
                        this.step_web(&click, step, cx);
                    }
                }))
        }))
        .child(ribbon_button("web-reload", IconName::Refresh, "Reload", &theme).on_click({
            let page = self.page.clone();
            move |_, _, cx| page.update(cx, WebView::reload)
        }))
        .child(field)
        .child(
            ribbon_button("web-reader", IconName::Book, "Reader view", &theme)
                .on_click(cx.listener(|this, _, window, cx| this.toggle_web_reader(window, cx))),
        )
        .when(self.reader.is_none(), |header| {
            let page = self.page.clone();
            header.child(
                ribbon_button("web-drag-selection", IconName::Gripper, "Drag selected text into a note", &theme)
                    .cursor(gpui::CursorStyle::OpenHand)
                    .on_drag(olivin_editor::HtmlDrag::default(), move |drag, _, _, cx| {
                        drag.capture(page.update(cx, WebView::selection_fragment));
                        cx.new(|_| SelectionLabel)
                    }),
            )
        })
        .child(self.adblock_button(&theme, cx))
        .child(ribbon_button("web-browser", IconName::LinkExternal, "Open in default browser", &theme).on_click({
            let page = self.page.clone();
            move |_, _, cx| open_in_browser(&page, cx)
        }))
        .when(self.page.read(cx).loading(), |header| {
            header.child(div().absolute().bottom(px(0.)).left(px(0.)).w_full().h(px(2.)).bg(theme.accent))
        })
        .into_any_element()
    }

    /// Whether requests of this page were stopped, and the menu of the blocking.
    fn adblock_button(&self, theme: &Theme, cx: &mut Context<Workspace>) -> AnyElement {
        let stopped = self.page.read(cx).stopped();
        let page = self.page.clone();
        ribbon_button("web-adblock", IconName::EyeClosed, "Ad blocking", theme)
            .relative()
            .when(stopped > 0, |button| {
                button.child(
                    named(div(), format!("web-adblock-count-{stopped}"))
                        .absolute()
                        .bottom(px(0.))
                        .right(px(0.))
                        .text_size(FONT_UI_SMALLER)
                        .text_color(theme.accent_text)
                        .child(stopped.to_string()),
                )
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.open_adblock_menu(&page, event.position(), window, cx);
            }))
            .into_any_element()
    }
}

pub(super) fn address_title(address: &str) -> String {
    Url::parse(address)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| "Web viewer".to_owned())
}

fn set_address_field(input: &Entity<Editor>, address: String, cx: &mut App) {
    if input.read(cx).text() != address {
        input.update(cx, |input, cx| input.set_text(address, cx));
    }
}

/// The pages under the address field, best match first.
fn suggestion_list(page: &Entity<WebView>, suggest: &Suggest, cx: &mut Context<Workspace>) -> AnyElement {
    let theme = theme(cx).clone();
    let (pages, selected, page) = (suggest.pages.clone(), suggest.selected, page.clone());
    let count = pages.len();
    let rows = uniform_list(
        "web-suggestions-rows",
        count,
        cx.processor(move |_, range: std::ops::Range<usize>, _, cx: &mut Context<Workspace>| {
            let theme = theme_of(cx);
            range
                .filter_map(|at| {
                    let found = pages.get(at)?;
                    let (page, address) = (page.clone(), found.address.clone());
                    let row = named(div(), format!("web-suggestion-{at}"))
                        .w_full()
                        .h(px(SUGGESTION_HEIGHT))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .cursor_pointer()
                        .when(selected == Some(at), |row| row.bg(theme.surface_hover))
                        .hover(|row| row.bg(theme.surface_hover))
                        .child(div().flex_1().min_w(px(0.)).truncate().child(found.name().to_owned()))
                        .child(
                            div().flex_1().min_w(px(0.)).truncate().text_color(theme.text_muted).child(address.clone()),
                        )
                        // On the press: the field loses the keyboard before a click would end.
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                if let Some(web) = this.web_tab(&page) {
                                    set_address_field(&web.input, address.clone(), cx);
                                }
                                this.navigate_web(&page, window, cx);
                            }),
                        );
                    Some(row)
                })
                .collect()
        }),
    )
    .track_scroll(suggest.scroll.clone())
    .h(px(SUGGESTION_HEIGHT * count.min(SUGGESTIONS_SHOWN) as f32));
    deferred(
        named(div(), "web-suggestions")
            .absolute()
            .top(px(ADDRESS_HEIGHT))
            .left(px(0.))
            .w_full()
            .occlude()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .rounded(RADIUS_S)
            .child(rows),
    )
    .into_any_element()
}

fn open_in_browser(page: &Entity<WebView>, cx: &App) {
    let address = page.read(cx).address();
    if !address.is_empty() {
        cx.open_url(address);
    }
}

impl Workspace {
    pub(super) fn web_links_enabled(&self) -> bool {
        self.settings.as_ref().is_some_and(|(_, settings)| settings.web_viewer_links)
    }

    pub(super) fn open_note_url(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open_web_link(address, window, cx) {
            cx.open_url(address);
        }
    }

    /// Returns true only for links routed into the workspace. Other schemes keep their existing handling.
    pub(super) fn open_web_link(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let address = address.trim();
        let http = address
            .split_once("://")
            .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"));
        if !self.web_links_enabled() || !http {
            return false;
        }
        self.show_web(address, window, cx);
        true
    }

    pub(super) fn show_web(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self.tab_of(&Target::Web(address.to_owned())).or_else(|| {
            // Native navigation can report the same URL with a trailing slash or a canonical host.
            let url = Url::parse(address).ok()?;
            self.tabs.iter().position(
                |tab| matches!(&tab.target, Target::Web(other) if Url::parse(other).is_ok_and(|other| other == url)),
            )
        });
        if let Some(index) = existing {
            self.activate(index, window, cx);
        } else {
            self.push_web(address, window, cx);
        }
    }

    pub(super) fn push_web(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        let web = WebTab::new(address, window, cx);
        let target = Target::Web(web.page.read(cx).address().to_owned());
        self.push_tab(target, TabKind::Web(web), SaveState::default(), self.groups.focused(), window, cx);
    }

    pub(super) fn active_web(&self) -> Option<&WebTab> {
        let TabKind::Web(web) = &self.tabs.get(self.active?)?.kind else { return None };
        Some(web)
    }

    pub(super) fn web_tab(&mut self, page: &Entity<WebView>) -> Option<&mut WebTab> {
        self.tabs.iter_mut().find_map(|tab| match &mut tab.kind {
            TabKind::Web(web) if &web.page == page => Some(web),
            _ => None,
        })
    }

    fn navigate_web(&mut self, page: &Entity<WebView>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(web) = self.web_tab(page) else { return };
        web.suggest = None;
        let input = web.input.clone();
        let previous = page.read(cx).address().to_owned();
        if let Some(address) = normalize_address(input.read(cx).text()) {
            page.update(cx, |page, cx| page.load(&address, cx));
        }
        let address = page.read(cx).address().to_owned();
        if address != previous
            && let Some(web) = self.web_tab(page)
        {
            web.title = None;
        }
        set_address_field(&input, address.clone(), cx);
        self.web_address_changed(page, &address, cx);
        window.focus(&self.chrome);
        page.update(cx, WebView::focus);
    }

    pub(super) fn web_address_changed(&mut self, page: &Entity<WebView>, address: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter_mut().find(|tab| matches!(&tab.kind, TabKind::Web(web) if &web.page == page))
        else {
            return;
        };
        let target = Target::Web(address.to_owned());
        if tab.target != target {
            tab.target = target;
            self.refresh_group_bars(cx);
            self.layout_changed(cx);
        }
    }

    fn web_event(&mut self, page: Entity<WebView>, event: &WebViewEvent, cx: &mut Context<Self>) {
        match event {
            WebViewEvent::Address(address) => {
                self.follow_trail(&page, address, cx);
                self.web_address_changed(&page, address, cx);
                self.record_web_visit(&page, cx);
            }
            WebViewEvent::Title(title) => {
                if let Some(web) = self.web_tab(&page) {
                    web.title = Some(title.clone());
                    web.trail.title(title);
                    self.refresh_group_bars(cx);
                }
                self.update_web_visit_title(&page, title, cx);
            }
            WebViewEvent::Loading(loading) => {
                if *loading {
                    self.apply_web_adblock_when_due(cx);
                }
            }
            WebViewEvent::Stopped => {}
            WebViewEvent::Download { address, path, by_view } => {
                self.start_download(&page, address, path, *by_view, cx);
            }
            WebViewEvent::DownloadDone { address, path, success } => {
                self.web.finish_native(page.entity_id(), address, path.as_deref(), *success);
            }
        }
        cx.notify();
    }

    pub(super) fn web_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &actions::OpenWebViewer, window, cx| {
            this.push_web("", window, cx);
            this.focus_web_address(window, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::WebViewerBack, _, cx| this.step_active_web(-1, cx)))
        .on_action(cx.listener(|this, _: &actions::WebViewerForward, _, cx| this.step_active_web(1, cx)))
        .on_action(cx.listener(|this, _: &actions::WebViewerReload, _, cx| this.web_navigation(WebView::reload, cx)))
        .on_action(
            cx.listener(|this, _: &actions::WebViewerFocusAddress, window, cx| this.focus_web_address(window, cx)),
        )
        .on_action(cx.listener(|this, _: &actions::WebViewerCopyAddress, _, cx| {
            if let Some(web) = this.active_web() {
                cx.write_to_clipboard(ClipboardItem::new_string(web.page.read(cx).address().to_owned()));
            }
        }))
        .on_action(cx.listener(|this, _: &actions::WebViewerOpenInBrowser, _, cx| {
            if let Some(web) = this.active_web() {
                open_in_browser(&web.page, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &actions::WebViewerReader, window, cx| this.toggle_web_reader(window, cx)))
        .on_action(cx.listener(|this, _: &actions::WebViewerSavePage, _, cx| this.save_web_page(cx)))
        .on_action(cx.listener(|this, _: &actions::WebViewerSaveSelection, _, cx| this.save_web_selection(cx)))
        .on_action(cx.listener(|this, _: &actions::WebViewerHistory, window, cx| this.open_web_history(window, cx)))
    }

    pub(super) fn focus_web_address(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(web) = self.active_web() {
            window.focus(&web.input.focus_handle(cx));
        }
    }

    fn step_active_web(&mut self, steps: isize, cx: &mut Context<Self>) {
        if let Some(page) = self.active_web().map(|web| web.page.clone()) {
            self.step_web(&page, steps, cx);
        }
    }

    pub(super) fn step_web(&mut self, page: &Entity<WebView>, steps: isize, cx: &mut Context<Self>) {
        self.close_web_menu(cx);
        let Some(web) = self.web_tab(page) else { return };
        web.trail.step(steps);
        page.update(cx, |page, cx| match steps {
            -1 => page.back(cx),
            1 => page.forward(cx),
            _ => page.go(steps, cx),
        });
    }

    /// Keeps the list of the tab's pages. A neighbor's address may be the web view going back by itself, from the
    /// menu of the page: the page knows.
    fn follow_trail(&mut self, page: &Entity<WebView>, address: &str, cx: &mut Context<Self>) {
        let Some(web) = self.web_tab(page) else { return };
        let Some(step) = web.trail.neighbor(address) else { return web.trail.visit(address) };
        let kind =
            page.update(cx, |page, cx| page.run("({type: performance.getEntriesByType('navigation')[0]?.type})", cx));
        let (page, address) = (page.clone(), address.to_owned());
        cx.spawn(async move |this, cx| {
            let answer = kind.await.ok();
            let back = answer.as_ref().and_then(|value| value.get("type")?.as_str()) == Some("back_forward");
            this.update(cx, |this, _| {
                let Some(web) = this.web_tab(&page) else { return };
                if back {
                    web.trail.step(step);
                }
                web.trail.visit(&address);
            })
            .ok();
        })
        .detach();
    }

    fn suggest_addresses(&mut self, page: &Entity<WebView>, cx: &mut Context<Self>) {
        let pages = web_history::pages(cx);
        let shown = page.read(cx).address().to_owned();
        let Some(web) = self.web_tab(page) else { return };
        let text = web.input.read(cx).text().to_owned();
        let pages = if text == shown { Vec::new() } else { web_history::suggestions(&pages, &text) };
        web.suggest =
            (!pages.is_empty()).then(|| Suggest { pages, selected: None, scroll: UniformListScrollHandle::new() });
        self.sync_web_visibility(cx);
        cx.notify();
    }

    /// False when there is no list to go through.
    fn select_suggestion(&mut self, page: &Entity<WebView>, down: bool, cx: &mut Context<Self>) -> bool {
        let Some(suggest) = self.web_tab(page).and_then(|web| web.suggest.as_mut()) else { return false };
        let last = suggest.pages.len().saturating_sub(1);
        let next = match suggest.selected {
            None if down => 0,
            None => last,
            Some(at) if down => {
                if at == last {
                    0
                } else {
                    at + 1
                }
            }
            Some(at) => at.checked_sub(1).unwrap_or(last),
        };
        suggest.selected = Some(next);
        suggest.scroll.scroll_to_item(next, ScrollStrategy::Center);
        cx.notify();
        true
    }

    fn web_navigation(&self, action: fn(&mut WebView, &mut Context<WebView>), cx: &mut Context<Self>) {
        if let Some(web) = self.active_web() {
            web.page.update(cx, action);
        }
    }

    /// The native page lives above gpui, so every content overlay and drag belongs here: a picture of the page takes its
    /// place meanwhile.
    pub(super) fn content_covered(&self, cx: &App) -> bool {
        self.agent_asks.dialog().is_some()
            || self.palette.is_some()
            || self.switcher.is_some()
            || self.about.is_some()
            || self.settings_view.is_some()
            || self.web_history_view.is_some()
            || self.web.menu.is_some()
            || self.tabs.iter().enumerate().any(|(index, tab)| {
                matches!(&tab.kind, TabKind::Web(web) if web.suggest.is_some() && self.tab_is_shown(index, tab))
            })
            || self.move_file.is_some()
            || self.delete_file.is_some()
            || self.board_picker.is_some()
            || self.recovery.view.is_some()
            || self.layouts.picker.is_some()
            || self.property_rename.dialog.is_some()
            || self.spelling.dialog.is_some()
            || self.toolbar.assistant.dialog.is_some()
            || self.slides.is_some()
            || self.note_menu.is_some()
            || self.graph_menu.is_some()
            || self.board_menu.is_some()
            || self.base_menu.as_ref().is_some_and(|menu| self.base(menu.owner).is_some())
            || self.tab_menu_open()
            || (self.panel_shown(PanelKind::Search) && self.search.as_ref().is_some_and(|panel| panel.read(cx).menu_open()))
            || (self.panel_shown(PanelKind::Bookmarks) && self.bookmarks.read(cx).covers_content())
            || (self.panel_shown(PanelKind::Widgets) && self.library.covers_content())
            || self.widgets.covers_content()
            || self.alerts.covers_content()
            || (self.panel_shown(PanelKind::Files) && self.sidebar.read(cx).covers_content())
            || (self.panel_shown(PanelKind::Properties) && self.properties.read(cx).all.menu_open())
            || self.preview_shown()
            || self.tabs.iter().enumerate().any(|(index, tab)| {
                matches!(&tab.kind, TabKind::Note(editor) if editor.read(cx).suggestions_shown() && self.tab_is_shown(index, tab))
            })
            || self.tab_drag.dragging()
            || self.tab_drag.pressed(cx)
            || self.splitter_drag.is_some()
            || cx.has_active_drag()
    }

    /// These child views can open or dismiss an overlay without rendering the workspace.
    pub(super) fn observe_web_cover<T: 'static>(entity: &Entity<T>, cx: &mut Context<Self>) {
        cx.observe(entity, |this, _, cx| this.sync_web_visibility(cx)).detach();
    }

    pub(super) fn tab_is_shown(&self, index: usize, tab: &Tab) -> bool {
        self.groups.active(tab.group).and_then(|local| self.tab_index(tab.group, local)) == Some(index)
    }

    /// What the document of a web tab shows: the page, or the article the reader view read out of it.
    pub(super) fn web_document(&self, web: &WebTab, cx: &mut Context<Self>) -> AnyElement {
        let content = self.web_content(web, cx);
        let menu = self.web_menu(&web.page, cx);
        let rows = self.download_rows(cx);
        if menu.is_none() && rows.is_none() {
            return content;
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h(px(0.)).child(content))
            .children(rows)
            .children(menu)
            .into_any_element()
    }

    fn web_content(&self, web: &WebTab, cx: &mut Context<Self>) -> AnyElement {
        let Some(reader) = web.reader.as_ref() else {
            return web.page.clone().into_any_element();
        };
        let subject = &reader.article;
        let heading = named(div(), "web-reader-address")
            .w_full()
            .max_w(px(READING_WIDTH))
            .px(px(READING_PADDING))
            .pt(px(18.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .text_size(FONT_UI_SMALL)
            .text_color(theme(cx).text_muted)
            .child(SharedString::from(subject.site.clone().unwrap_or_else(|| subject.url.clone())));
        named(div(), "web-reader")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .child(heading)
            .child(
                div().w_full().max_w(px(READING_WIDTH)).flex_1().px(px(READING_PADDING)).child(reader.editor.clone()),
            )
            .into_any_element()
    }

    pub(super) fn sync_web_address_fields(&mut self, window: &Window, cx: &mut Context<Self>) {
        for tab in &mut self.tabs {
            if let TabKind::Web(web) = &mut tab.kind
                && !web.input.focus_handle(cx).is_focused(window)
            {
                web.suggest = None;
                set_address_field(&web.input, web.page.read(cx).address().to_owned(), cx);
            }
        }
    }

    pub(super) fn sync_web_visibility(&self, cx: &mut Context<Self>) {
        self.sync_board_pages(cx);
        let native = |tab: &Tab| {
            matches!(tab.kind, TabKind::Web(_) | TabKind::Widget(_)) || tab.note_widgets.frames().next().is_some()
        };
        if !self.tabs.iter().any(native) {
            return;
        }
        let covered = self.content_covered(cx);
        self.sync_widget_visibility(covered, cx);
        for (index, tab) in self.tabs.iter().enumerate() {
            if let TabKind::Web(web) = &tab.kind {
                let placed = self.tab_is_shown(index, tab) && web.reader.is_none();
                web.page.update(cx, |page, cx| page.set_placed(placed, covered, cx));
            }
        }
    }
}
