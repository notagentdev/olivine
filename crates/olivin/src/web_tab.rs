//! The browser tab, and the workspace's ownership of native page visibility.

use gpui::ClipboardItem;
use olivin_web_view::automation::RefMap;
use olivin_web_view::{WebView, WebViewEvent, normalize_address};
use reqwest::Url;

use super::*;
use crate::commands::actions;

const ADDRESS_HEIGHT: f32 = 26.;

pub(super) struct WebTab {
    pub(super) page: Entity<WebView>,
    pub(super) input: Entity<Editor>,
    title: Option<String>,
    /// The refs of the agent API's snapshots of this page.
    pub(super) refs: RefMap,
}

impl WebTab {
    pub(super) fn new(address: &str, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let page = cx.new(|cx| WebView::new(address, window, cx));
        let address = page.read(cx).address().to_owned();
        let input = cx.new(|cx| Editor::single_line(address, "Enter an address", cx));
        Self { page, input, title: None, refs: RefMap::default() }
    }

    pub(super) fn connect(&self, cx: &mut Context<Workspace>) {
        cx.subscribe(&self.page, Workspace::web_event).detach();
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
        .child(self.input.clone())
        .capture_key_down(cx.listener({
            let page = self.page.clone();
            move |this, event: &gpui::KeyDownEvent, window, cx| match event.keystroke.key.as_str() {
                "enter" => {
                    cx.stop_propagation();
                    this.navigate_web(&page, window, cx);
                }
                "escape" => {
                    cx.stop_propagation();
                    if let Some(web) = this.web_tab(&page) {
                        set_address_field(&web.input, page.read(cx).address().to_owned(), cx);
                    }
                }
                _ => {}
            }
        }));
        let navigation = [
            ("web-back", IconName::ArrowLeft, "Go back", WebView::back as fn(&mut WebView, &mut Context<WebView>)),
            ("web-forward", IconName::ArrowRight, "Go forward", WebView::forward),
            ("web-reload", IconName::Refresh, "Reload", WebView::reload),
        ];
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
        .children(navigation.map(|(id, icon, label, action)| {
            let page = self.page.clone();
            ribbon_button(id, icon, label, &theme).on_click(move |_, _, cx| page.update(cx, action))
        }))
        .child(field)
        .child(ribbon_button("web-browser", IconName::LinkExternal, "Open in default browser", &theme).on_click({
            let page = self.page.clone();
            move |_, _, cx| open_in_browser(&page, cx)
        }))
        .when(self.page.read(cx).loading(), |header| {
            header.child(div().absolute().bottom(px(0.)).left(px(0.)).w_full().h(px(2.)).bg(theme.accent))
        })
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

    fn active_web(&self) -> Option<&WebTab> {
        let TabKind::Web(web) = &self.tabs.get(self.active?)?.kind else { return None };
        Some(web)
    }

    fn web_tab(&mut self, page: &Entity<WebView>) -> Option<&mut WebTab> {
        self.tabs.iter_mut().find_map(|tab| match &mut tab.kind {
            TabKind::Web(web) if &web.page == page => Some(web),
            _ => None,
        })
    }

    fn navigate_web(&mut self, page: &Entity<WebView>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(web) = self.web_tab(page) else { return };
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

    fn web_address_changed(&mut self, page: &Entity<WebView>, address: &str, cx: &mut Context<Self>) {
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
            WebViewEvent::Address(address) => self.web_address_changed(&page, address, cx),
            WebViewEvent::Title(title) => {
                if let Some(web) = self.web_tab(&page) {
                    web.title = Some(title.clone());
                    self.refresh_group_bars(cx);
                }
            }
            WebViewEvent::Loading(_) => {}
        }
        cx.notify();
    }

    pub(super) fn web_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &actions::OpenWebViewer, window, cx| {
            this.push_web("", window, cx);
            this.focus_web_address(window, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::WebViewerBack, _, cx| this.web_navigation(WebView::back, cx)))
        .on_action(cx.listener(|this, _: &actions::WebViewerForward, _, cx| this.web_navigation(WebView::forward, cx)))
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
    }

    pub(super) fn focus_web_address(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(web) = self.active_web() {
            window.focus(&web.input.focus_handle(cx));
        }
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
            || self.move_file.is_some()
            || self.delete_file.is_some()
            || self.board_picker.is_some()
            || self.recovery.view.is_some()
            || self.layouts.picker.is_some()
            || self.property_rename.dialog.is_some()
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

    pub(super) fn sync_web_address_fields(&self, window: &Window, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let TabKind::Web(web) = &tab.kind
                && !web.input.focus_handle(cx).is_focused(window)
            {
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
                let placed = self.tab_is_shown(index, tab);
                web.page.update(cx, |page, cx| page.set_placed(placed, covered, cx));
            }
        }
    }
}
