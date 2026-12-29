//! The work of the web viewer beyond showing a page: the reader view, saving a page into the vault, and the history
//! of the pages it has shown. Contract: `docs/contracts.md`, "Web viewer: reader view, saving, ad blocking, history".

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{AnyElement, Entity, FocusHandle, KeyDownEvent, Pixels, Point, Task, Window, anchored, deferred, point};
use olivin_core::VaultPath;
use olivin_vault::VaultEvent;
use olivin_web_view::article::{self, Article};
use olivin_web_view::{PageSource, WebView, normalize_address};

use super::note_menu::{menu_item, menu_surface};
use super::web_downloads::{self, Download, State};
use super::web_history_view::{HistoryEvent, WebHistoryView};
use super::web_save;
use super::web_tab::Reader;
use super::*;
use crate::settings_view::SettingsEvent;
use crate::{web_adblock, web_history};

/// Only the most recent disclosed rows of this exact page and address are addressable.
fn page_download_entries<'a>(
    downloads: &'a [Download],
    page: gpui::EntityId,
    address: &'a str,
) -> impl Iterator<Item = &'a Download> {
    downloads
        .iter()
        .rev()
        .filter(move |download| download.origin.as_ref().is_some_and(|(id, shown)| *id == page && shown == address))
        .take(100)
}

/// Return only in-memory, non-sensitive fields for downloads of one page at one address.
fn page_download_rows(downloads: &[Download], page: gpui::EntityId, address: &str) -> serde_json::Value {
    let rows: Vec<_> = page_download_entries(downloads, page, address)
        .map(|download| {
            let state = match download.state() {
                State::Running => "running",
                State::Done => "finished",
                State::Stopped => "stopped",
                State::Failed(_) => "failed",
            };
            let name = std::path::Path::new(&download.name)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            serde_json::json!({"id": download.id, "name": name, "state": state, "bytes": download.reported_bytes(), "cancellable": download.cancellable()})
        })
        .collect();
    serde_json::json!({"downloads": rows})
}

fn cancel_download_entry(
    downloads: &[Download],
    page: gpui::EntityId,
    address: &str,
    id: &str,
) -> Result<bool, olivin_agent_api::ApiError> {
    let download = page_download_entries(downloads, page, address)
        .find(|download| download.id == id)
        .ok_or_else(|| olivin_agent_api::ApiError::new(olivin_agent_api::ErrorCode::NotFound, "Download not found"))?;
    Ok(download.request_stop())
}

#[cfg(test)]
#[path = "web_viewer_tests.rs"]
mod web_viewer_tests;

/// What the reader view says of a page that is not an article.
const NO_ARTICLE: &str = "This page has no article to read.";
/// What saving says when the vault has no free name left for the page.
const NO_FREE_NAME: &str = "Cannot save the page: the vault has no free name for it.";

/// What the web viewer keeps in the window beside its tabs.
#[derive(Default)]
pub(super) struct Extras {
    pub(super) downloads: Vec<Download>,
    /// Completions without a unique file, held until all matching transfers have answered.
    unassigned: HashMap<(gpui::EntityId, String), Vec<bool>>,
    watching: Option<Task<()>>,
    pub(super) menu: Option<WebMenu>,
    /// The wait of a long press on back or forward.
    pub(super) press: Option<Task<()>>,
    pub(super) long_pressed: bool,
}

impl Extras {
    pub(super) fn finish_native(
        &mut self,
        page: gpui::EntityId,
        address: &str,
        path: Option<&std::path::Path>,
        success: bool,
    ) {
        let mut active: Vec<_> = self
            .downloads
            .iter()
            .filter(|d| {
                d.running()
                    && d.by_view.as_deref() == Some(address)
                    && d.origin.as_ref().is_some_and(|(id, _)| *id == page)
            })
            .collect();
        if active.is_empty() {
            return;
        }
        let key = (page, address.to_owned());
        if let Some(path) = path {
            let mut matching = active.iter().filter(|d| d.path == path);
            let Some(found) = matching.next() else { return };
            if matching.next().is_none() {
                found.finished(success);
                active.retain(|d| d.running());
            } else {
                self.unassigned.entry(key.clone()).or_default().push(success);
            }
        } else {
            self.unassigned.entry(key.clone()).or_default().push(success);
        }
        let Some(results) = self.unassigned.get(&key) else { return };
        if results.len() < active.len() {
            return;
        }
        // A shared outcome can be applied to all remaining rows. Mixed results cannot be assigned by order.
        for download in active {
            if results.iter().all(|result| *result) {
                download.finished(true);
            } else if results.iter().all(|result| !*result) {
                download.finished(false);
            } else {
                download.unconfirmed();
            }
        }
        self.unassigned.remove(&key);
    }
}

pub(super) struct WebMenu {
    page: Entity<WebView>,
    at: Point<Pixels>,
    focus: FocusHandle,
    rows: MenuRows,
}

enum MenuRows {
    /// The pages of the tab in one direction: the steps to each, its title and address.
    Trail(Vec<(isize, String, String)>),
    Adblock {
        enabled: bool,
        host: Option<String>,
        allowed: bool,
    },
}

const LONG_PRESS: Duration = Duration::from_millis(500);
const MENU_WIDE: f32 = 340.;

impl Workspace {
    pub(super) fn press_history_button(
        &mut self,
        page: &Entity<WebView>,
        back: bool,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.web.long_pressed = false;
        let page = page.clone();
        self.web.press = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(LONG_PRESS).await;
            this.update_in(cx, |this, window, cx| {
                this.web.long_pressed = true;
                this.open_trail_menu(&page, back, at, window, cx);
            })
            .ok();
        }));
    }

    pub(super) fn open_trail_menu(
        &mut self,
        page: &Entity<WebView>,
        back: bool,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(web) = self.web_tab(page) else { return };
        let rows = web.trail.list(back);
        if !rows.is_empty() {
            self.open_web_menu(page, at, MenuRows::Trail(rows), window, cx);
        }
    }

    pub(super) fn open_adblock_menu(
        &mut self,
        page: &Entity<WebView>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = reqwest::Url::parse(page.read(cx).address()).ok().and_then(|url| url.host_str().map(str::to_owned));
        let allowed = self.web_setting(|settings| settings.web_adblock_allowed.clone(), String::new());
        let allowed = host.as_deref().is_some_and(|host| allowed.lines().any(|line| line.trim() == host));
        let enabled = self.web_setting(|settings| settings.web_adblock, true);
        self.open_web_menu(page, at, MenuRows::Adblock { enabled, host, allowed }, window, cx);
    }

    fn open_web_menu(
        &mut self,
        page: &Entity<WebView>,
        at: Point<Pixels>,
        rows: MenuRows,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.web.menu = Some(WebMenu { page: page.clone(), at, focus, rows });
        self.sync_web_visibility(cx);
        cx.notify();
    }

    pub(super) fn close_web_menu(&mut self, cx: &mut Context<Self>) {
        if self.web.menu.take().is_some() {
            self.sync_web_visibility(cx);
            cx.notify();
        }
    }

    /// "Allow ads on <host>", or blocks them again; the page is loaded anew.
    fn allow_ads(
        &mut self,
        page: &Entity<WebView>,
        host: &str,
        allow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let old = self.web_setting(|settings| settings.web_adblock_allowed.clone(), String::new());
        let mut hosts: Vec<&str> =
            old.lines().map(str::trim).filter(|line| !line.is_empty() && *line != host).collect();
        if allow {
            hosts.push(host);
        }
        let hosts = hosts.join("\n");
        self.settings_event(&SettingsEvent::WebAdblockAllowed(hosts), window, cx);
        page.update(cx, WebView::reload);
    }

    /// The menu of the web viewer, when it belongs to `page`: at the mouse, over the page.
    pub(super) fn web_menu(&self, page: &Entity<WebView>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.web.menu.as_ref().filter(|menu| &menu.page == page)?;
        let theme = theme(cx).clone();
        let surface = named(menu_surface(&theme), "web-menu")
            .w(px(MENU_WIDE))
            .max_h(px(360.))
            .overflow_y_scroll()
            .text_size(FONT_UI_SMALL)
            .track_focus(&menu.focus)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_web_menu(cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close_web_menu(cx);
                }
            }));
        let surface = match &menu.rows {
            MenuRows::Trail(rows) => surface.children(rows.iter().enumerate().map(|(at, (steps, title, address))| {
                let (page, steps) = (page.clone(), *steps);
                let name = if title.trim().is_empty() { address } else { title };
                menu_item(format!("web-menu-item-{at}"), name.clone(), theme.text, &theme)
                    .gap(px(8.))
                    .child(div().flex_1().min_w(px(0.)).truncate().text_color(theme.text_muted).child(address.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| this.step_web(&page, steps, cx)))
            })),
            MenuRows::Adblock { enabled, host, allowed } => {
                let (enabled, allowed) = (*enabled, *allowed);
                let label = if enabled { "Turn ad blocking off" } else { "Turn ad blocking on" };
                let reload = page.clone();
                let switch = menu_item("web-menu-item-0".to_owned(), label, theme.text, &theme).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.close_web_menu(cx);
                        this.settings_event(&SettingsEvent::WebAdblock(!enabled), window, cx);
                        reload.update(cx, WebView::reload);
                    },
                ));
                let allow = host.clone().filter(|_| enabled).map(|host| {
                    let page = page.clone();
                    let label = if allowed { "Block ads on" } else { "Allow ads on" };
                    menu_item("web-menu-item-1".to_owned(), format!("{label} {host}"), theme.text, &theme).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.close_web_menu(cx);
                            this.allow_ads(&page, &host, !allowed, window, cx);
                        }),
                    )
                });
                surface.child(switch).children(allow)
            }
        };
        let at = point(menu.at.x, menu.at.y + px(12.));
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(surface)).into_any_element())
    }

    /// Hands the settings of the blocking to it; `force` loads every list now.
    pub(super) fn apply_web_adblock(&mut self, force: bool, cx: &mut Context<Self>) {
        let lines =
            |text: &str| text.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect();
        let folder = self.app_data_folder().map(|folder| folder.join("adblock"));
        let wanted = self.web_setting(
            |settings| web_adblock::Wanted {
                enabled: settings.web_adblock,
                lists: lines(&settings.web_adblock_lists),
                rules: lines(&settings.web_adblock_rules),
                allowed: lines(&settings.web_adblock_allowed),
                folder: folder.clone(),
            },
            web_adblock::Wanted { enabled: true, folder: folder.clone(), ..Default::default() },
        );
        web_adblock::apply(wanted, force, cx);
    }

    /// Looks every hour, as pages load, whether a list has expired.
    pub(super) fn apply_web_adblock_when_due(&mut self, cx: &mut Context<Self>) {
        if web_adblock::due(cx) {
            self.apply_web_adblock(false, cx);
        }
    }

    /// The folder for downloads of the system.
    fn download_folder(&self) -> Option<PathBuf> {
        #[cfg(not(test))]
        {
            dirs::download_dir()
        }
        #[cfg(test)]
        {
            self.settings.as_ref().and_then(|(file, _)| file.parent()).map(|folder| folder.join("Downloads"))
        }
    }

    pub(super) fn start_download(
        &mut self,
        page: &Entity<WebView>,
        address: &str,
        path: &std::path::Path,
        by_view: bool,
        cx: &mut Context<Self>,
    ) {
        let origin = (page.entity_id(), page.read(cx).address().to_owned());
        if by_view {
            let mut download = Download::watched(address.to_owned(), path.to_path_buf());
            download.origin = Some(origin);
            self.web.downloads.push(download);
            self.watch_downloads(cx);
            return;
        }
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let Some(folder) = self.download_folder() else {
            self.report("Cannot download: the system has no folder for downloads.", cx);
            return;
        };
        let cookies = page.read(cx).cookie_reader(address);
        let shown = page.read(cx).address().to_owned();
        let agent = page.update(cx, |page, cx| page.run("({agent: navigator.userAgent})", cx));
        let address = address.to_owned();
        cx.spawn(async move |this, cx| {
            let answer = agent.await.ok();
            let agent = answer.as_ref().and_then(|value| value.get("agent")?.as_str()).unwrap_or_default().to_owned();
            // Outside any update: the system may run its own loop while it answers.
            let request = web_downloads::Request { address, page: shown, agent, cookies: cookies() };
            this.update(cx, |this, cx| {
                let mut download = Download::start(request, &folder, &name);
                download.origin = Some(origin);
                this.web.downloads.push(download);
                this.watch_downloads(cx);
            })
            .ok();
        })
        .detach();
    }

    fn attached_download_page(&self, page: &Entity<WebView>) -> bool {
        self.tabs
            .iter()
            .any(|tab| tab.detached.is_none() && matches!(&tab.kind, TabKind::Web(web) if &web.page == page))
    }

    /// Privacy-limited download status for the current page and exact shown address.
    pub(super) fn page_downloads(&self, page: &Entity<WebView>, cx: &gpui::App) -> serde_json::Value {
        if !self.attached_download_page(page) {
            return serde_json::json!({"downloads": []});
        }
        page_download_rows(&self.web.downloads, page.entity_id(), page.read(cx).address())
    }

    /// Request cancellation only for a currently disclosed transfer belonging to this attached page.
    pub(super) fn cancel_page_download(
        &self,
        page: &Entity<WebView>,
        id: &str,
        cx: &gpui::App,
    ) -> Result<bool, olivin_agent_api::ApiError> {
        let not_found = || olivin_agent_api::ApiError::new(olivin_agent_api::ErrorCode::NotFound, "Download not found");
        if !self.attached_download_page(page) {
            return Err(not_found());
        }
        cancel_download_entry(&self.web.downloads, page.entity_id(), page.read(cx).address(), id)
    }

    #[cfg(test)]
    pub(crate) fn trail_menu_for_test(&self) -> Vec<&str> {
        match self.web.menu.as_ref().map(|menu| &menu.rows) {
            Some(MenuRows::Trail(rows)) => rows.iter().map(|(_, _, address)| address.as_str()).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether a menu, a list of suggestions, and how many download rows, of which running: what a test cannot see,
    /// since gpui keeps the bounds of elements that are gone.
    #[cfg(test)]
    pub(crate) fn web_state_for_test(&self) -> (bool, bool, usize, usize) {
        let suggests = self.tabs.iter().any(|tab| matches!(&tab.kind, TabKind::Web(web) if web.suggest.is_some()));
        let running = self.web.downloads.iter().filter(|one| one.running()).count();
        (self.web.menu.is_some(), suggests, self.web.downloads.len(), running)
    }

    /// Draws the rows anew while a download runs.
    fn watch_downloads(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.web.watching = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let running = this.update(cx, |this, cx| {
                    cx.notify();
                    this.web.downloads.iter().any(Download::running)
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// One row a download: name, how far it is, "Show", "Stop".
    pub(super) fn download_rows(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.web.downloads.is_empty() {
            return None;
        }
        let theme = theme(cx).clone();
        let button = |id: String, label: &'static str| {
            named(div(), id)
                .flex_none()
                .px(px(8.))
                .rounded(RADIUS_S)
                .cursor_pointer()
                .text_color(theme.text_muted)
                .hover(|style| style.bg(theme.control_hover))
                .child(label)
        };
        let rows = self.web.downloads.iter().enumerate().map(|(at, download)| {
            let state = download.state();
            let running = state == State::Running;
            let path = download.path.clone();
            named(div(), format!("web-download-{at}"))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(28.))
                .child(div().flex_1().min_w(px(0.)).truncate().child(download.name.clone()))
                .child(
                    named(div(), format!("web-download-{at}-progress"))
                        .flex_none()
                        .text_color(theme.text_muted)
                        .child(download.progress()),
                )
                .when(matches!(state, State::Running | State::Done), |row| {
                    row.child(
                        button(format!("web-download-{at}-show"), "Show")
                            .on_click(move |_, _, cx| cx.reveal_path(&path)),
                    )
                })
                // Only the app's own download can be stopped: the web view gives no way for its own.
                .when(running && download.by_view.is_none(), |row| {
                    row.child(button(format!("web-download-{at}-stop"), "Stop").on_click(cx.listener(
                        move |this, _, _, cx| {
                            if let Some(download) = this.web.downloads.get(at) {
                                download.stop();
                            }
                            cx.notify();
                        },
                    )))
                })
                .when(!running, |row| {
                    row.child(button(format!("web-download-{at}-close"), "Close").on_click(cx.listener(
                        move |this, _, _, cx| {
                            if at < this.web.downloads.len() {
                                this.web.downloads.remove(at);
                            }
                            cx.notify();
                        },
                    )))
                })
        });
        let rows: Vec<_> = rows.collect();
        Some(
            named(div(), "web-downloads")
                .id("web-downloads-list")
                .flex()
                .flex_col()
                .flex_none()
                .max_h(px(140.))
                .overflow_y_scroll()
                .px(px(12.))
                .py(px(4.))
                .bg(theme.surface)
                .border_t_1()
                .border_color(theme.border)
                .text_size(FONT_UI_SMALL)
                .text_color(theme.text)
                .children(rows)
                .into_any_element(),
        )
    }

    /// The folder the app keeps its own files in, the history among them: `data_dir()/olivin`.
    fn app_data_folder(&self) -> Option<PathBuf> {
        #[cfg(not(test))]
        {
            dirs::data_dir().map(|folder| folder.join("olivin"))
        }
        #[cfg(test)]
        {
            self.settings.as_ref().and_then(|(file, _)| file.parent()).map(|folder| folder.join("olivin"))
        }
    }

    pub(super) fn web_setting<T>(&self, read: impl Fn(&settings::Settings) -> T, fallback: T) -> T {
        self.settings.as_ref().map(|(_, settings)| read(settings)).unwrap_or(fallback)
    }

    /// Whether the pages shown are kept, in the data folder of the app.
    pub(super) fn history_kept(&self) -> bool {
        self.web_setting(|settings| settings.web_history, false)
    }

    /// Whether "Save pictures too" is on.
    pub(super) fn save_pictures_too(&self) -> bool {
        self.web_setting(|settings| settings.web_save_pictures, false)
    }

    /// Whether the history is forgotten when the app ends.
    pub(super) fn history_forgotten_at_end(&self) -> bool {
        self.web_setting(|settings| settings.web_history_clear_end, false)
    }

    /// The folder of the setting "Save pages to"; nothing means the root of the vault.
    pub(super) fn save_folder(&self) -> Option<VaultPath> {
        let folder = self.web_setting(|settings| settings.web_save_folder.clone(), String::new());
        web_save::folder(self.session.vault(), &folder)
    }

    /// Reads the history again: the setting "Keep history" may have changed, and so may the folder.
    pub(super) fn reload_web_history(&mut self, cx: &mut Context<Self>) {
        let folder = self.app_data_folder();
        let keep = self.history_kept();
        let snapshot = web_history::sync(cx, folder.as_deref(), keep);
        self.write_history(snapshot, cx);
        self.refresh_web_history_rows(cx);
    }

    /// Keeps the page `page` shows now, when the history is kept.
    pub(super) fn record_web_visit(&mut self, page: &Entity<WebView>, cx: &mut Context<Self>) {
        let address = page.read(cx).address().to_owned();
        let (visit, snapshot) =
            if self.history_kept() { web_history::record(cx, "", &address, web_history::now()) } else { (None, None) };
        if let Some(web) = self.web_tab(page) {
            web.visit = visit;
        }
        self.write_history(snapshot, cx);
        self.refresh_web_history_rows(cx);
    }

    pub(super) fn update_web_visit_title(&mut self, page: &Entity<WebView>, title: &str, cx: &mut Context<Self>) {
        let Some(id) = self.web_tab(page).and_then(|web| web.visit) else { return };
        let snapshot = web_history::title(cx, id, title);
        self.write_history(snapshot, cx);
        self.refresh_web_history_rows(cx);
    }

    /// Writes what the history now holds, away from the window: no keystroke waits for a file.
    fn write_history(&self, snapshot: Option<web_history::Snapshot>, cx: &mut Context<Self>) {
        let Some(snapshot) = snapshot else { return };
        cx.background_executor().spawn(async move { snapshot.write() }).detach();
    }

    /// Forgets every page when the app ends, as the setting says.
    pub(crate) fn clear_web_history_at_end(&mut self, cx: &mut Context<Self>) {
        if !self.history_forgotten_at_end() {
            return;
        }
        web_history::forget_at_end(cx);
        self.refresh_web_history_rows(cx);
    }

    fn refresh_web_history_rows(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.web_history_view.clone() else { return };
        let now = web_history::now();
        let pages = web_history::pages(cx);
        dialog.update(cx, |dialog, cx| dialog.set_pages(&pages, now, cx));
    }

    /// Opens the list of the pages shown, by day.
    pub(super) fn open_web_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_modal(window, cx);
        let dialog = cx.new(WebHistoryView::new);
        let now = web_history::now();
        let pages = web_history::pages(cx);
        dialog.update(cx, |dialog, cx| dialog.set_pages(&pages, now, cx));
        cx.subscribe_in(&dialog, window, |this, _, event: &HistoryEvent, window, cx| {
            this.history_event(event, window, cx);
        })
        .detach();
        window.focus(&dialog.read(cx).focus_handle_in(cx));
        self.web_history_view = Some(dialog);
        self.sync_web_visibility(cx);
        cx.notify();
    }

    fn history_event(&mut self, event: &HistoryEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            HistoryEvent::Query(_) => self.refresh_web_history_rows(cx),
            HistoryEvent::Open(page) => {
                let address = page.address.clone();
                self.dismiss_modal(window, cx);
                self.show_web(&address, window, cx);
            }
            HistoryEvent::Remove(page) => {
                let snapshot = web_history::remove(cx, page.id);
                self.write_history(snapshot, cx);
                self.refresh_web_history_rows(cx);
            }
            HistoryEvent::Clear => {
                let snapshot = web_history::clear(cx);
                self.write_history(snapshot, cx);
                self.refresh_web_history_rows(cx);
            }
            HistoryEvent::Nothing => {}
            HistoryEvent::Dismiss => self.dismiss_modal(window, cx),
        }
    }

    /// Shows the article of the page instead of the page, or the page again when the article is shown.
    pub(super) fn toggle_web_reader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(web) = self.active_web() else { return };
        let page = web.page.clone();
        if web.reader.is_some() {
            self.set_web_reader(&page, None, cx);
            return;
        }
        let source = page.update(cx, |page, cx| page.source(cx));
        cx.spawn_in(window, async move |this, cx| {
            let article = match source.await {
                Ok(source) => article::read(&source.html, &source.address),
                Err(_) => None,
            };
            this.update_in(cx, |this, window, cx| match article {
                Some(article) => {
                    let reader = this.reader_for(&page, article, window, cx);
                    this.set_web_reader(&page, Some(reader), cx);
                }
                None => this.report(NO_ARTICLE, cx),
            })
            .ok();
        })
        .detach();
    }

    /// The article as a note of the reading view. A link followed there opens in the same tab.
    fn reader_for(
        &mut self,
        page: &Entity<WebView>,
        article: Article,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Reader {
        let family = self.code_family();
        let text = article.reader_markdown();
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(text, cx);
            editor.set_mode(Mode::Reading, cx);
            editor.set_bare(true, cx);
            editor.set_code_font(family, cx);
            editor
        });
        let owner = page.clone();
        cx.subscribe_in(&editor, window, move |this, _, event: &EditorEvent, window, cx| match event {
            EditorEvent::OpenUrl(url) => this.open_reader_link(&owner, url, window, cx),
            EditorEvent::OpenLink(link) => this.open_reader_link(&owner, &link.target, window, cx),
            _ => {}
        })
        .detach();
        Reader::new(article, editor)
    }

    /// Follows a link of the reader view into the page it names, in the tab the article was read from.
    fn open_reader_link(&mut self, page: &Entity<WebView>, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.web_tab(page).is_none() {
            return;
        }
        let Some(address) = normalize_address(address) else { return };
        self.set_web_reader(page, None, cx);
        page.update(cx, |page, cx| page.load(&address, cx));
        let address = page.read(cx).address().to_owned();
        self.web_address_changed(page, &address, cx);
        window.focus(&self.chrome);
        page.update(cx, WebView::focus);
    }

    fn set_web_reader(&mut self, page: &Entity<WebView>, reader: Option<Reader>, cx: &mut Context<Self>) {
        if let Some(web) = self.web_tab(page) {
            web.reader = reader;
        }
        self.sync_web_visibility(cx);
        cx.notify();
    }

    /// "Save page to vault": the article of the page as a note in the folder of the setting.
    pub(super) fn save_web_page(&mut self, cx: &mut Context<Self>) {
        let Some(web) = self.active_web() else { return };
        let page = web.page.clone();
        let source = page.update(cx, |page, cx| page.source(cx));
        let pictures = self.save_pictures_too();
        cx.spawn(async move |this, cx| {
            let source = match source.await {
                Ok(source) => source,
                Err(error) => {
                    this.update(cx, |this, cx| this.report(error, cx)).ok();
                    return;
                }
            };
            let Some(article) = article::read(&source.html, &source.address) else {
                this.update(cx, |this, cx| this.report(NO_ARTICLE, cx)).ok();
                return;
            };
            let shown = if pictures { fetch_pictures(&article).await } else { HashMap::new() };
            let created = web_history::day(web_history::now());
            this.update(cx, |this, cx| this.store_web_page(&source, &article, &created, &shown, cx)).ok();
        })
        .detach();
    }

    /// "Save selection to vault": the words the user picked, quoted, with the properties of the page.
    pub(super) fn save_web_selection(&mut self, cx: &mut Context<Self>) {
        let Some(web) = self.active_web() else { return };
        let page = web.page.clone();
        let selection = page.update(cx, |page, cx| page.selection(cx));
        let source = page.update(cx, |page, cx| page.source(cx));
        let title = web.title().map(str::to_owned).unwrap_or_default();
        let address = page.read(cx).address().to_owned();
        cx.spawn(async move |this, cx| {
            let selection = selection.await.unwrap_or_default();
            if selection.trim().is_empty() {
                this.update(cx, |this, cx| this.report("Select the words of the page to save first.", cx)).ok();
                return;
            }
            let source = source.await.ok();
            let article = source.as_ref().and_then(|source| article::read(&source.html, &source.address));
            let address = source.as_ref().map(|source| source.address.clone()).unwrap_or(address);
            let created = web_history::day(web_history::now());
            let text = match &article {
                Some(article) => article.selection_note(&selection, &created),
                None => article::quoted_note(&title, &address, &selection, &created),
            };
            let name = article.as_ref().map(|article| article.title.clone()).unwrap_or(title);
            this.update(cx, |this, cx| this.store_web_note(&name, &address, &text, cx)).ok();
        })
        .detach();
    }

    /// Writes `text` as a new note named after `title`, never over a note of that name.
    fn store_web_note(&mut self, title: &str, address: &str, text: &str, cx: &mut Context<Self>) {
        let folder = self.save_folder();
        let name = web_save::note_name(title, address);
        let Some(path) = web_save::free_path(self.session.vault(), folder.as_ref(), &name) else {
            self.report(NO_FREE_NAME, cx);
            return;
        };
        match self.session.create_new(&path, text) {
            Ok(change) => {
                self.changed(change, cx);
                self.report(format!("Saved {path}"), cx);
            }
            Err(error) => self.report(format!("Cannot save the page: {error}"), cx),
        }
    }

    /// Writes the article of a page as a note, with the pictures it shows when the setting asks for them.
    fn store_web_page(
        &mut self,
        source: &PageSource,
        article: &Article,
        created: &str,
        pictures: &HashMap<String, Option<Vec<u8>>>,
        cx: &mut Context<Self>,
    ) {
        let folder = self.save_folder();
        let name = web_save::note_name(&article.title, &source.address);
        // The name is free before anything is written, so the note is written once with its whole text and no empty
        // note is ever left behind.
        let Some(note) = web_save::free_path(self.session.vault(), folder.as_ref(), &name) else {
            self.report(NO_FREE_NAME, cx);
            return;
        };
        let mut links: HashMap<String, String> = HashMap::new();
        let mut unsaved = 0usize;
        for (address, bytes) in pictures {
            let written = bytes.as_ref().and_then(|bytes| self.write_web_picture(&note, address, bytes, cx));
            match written {
                Some(link) => {
                    links.insert(address.clone(), link);
                }
                // The note keeps the address of the picture, and says that it could not be saved.
                None => unsaved += 1,
            }
        }
        let text = article.note_with(created, &|address| links.get(address).cloned());
        match self.session.create_new(&note, &text) {
            Ok(change) => self.changed(change, cx),
            Err(error) => {
                self.report(format!("Cannot save the page: {error}"), cx);
                return;
            }
        }
        let mut message = format!("Saved {note}");
        if unsaved > 0 {
            message.push_str(&format!("; {unsaved} of the pictures could not be saved"));
        }
        self.report(message, cx);
    }

    /// Puts a picture of a saved page in the attachment folder, and answers the markup that shows it in `note`.
    fn write_web_picture(
        &mut self,
        note: &VaultPath,
        address: &str,
        bytes: &[u8],
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let name = web_save::picture_name(address, bytes);
        let vault = self.session.vault();
        let written = save_picture(vault, note, &name, &self.session.config().attachments, |path| {
            vault.create_new_bytes(path, bytes)
        });
        let path = match written {
            Ok(path) => path,
            Err(error) => {
                self.report(format!("Cannot save a picture of the page: {error}"), cx);
                return None;
            }
        };
        self.index_written(&path, cx);
        let link = NewLink { embed: crate::embeds::picture(&path), ..self.new_link() };
        Some(self.session.index().link_markup(&path, note, &link))
    }

    /// Tells the vault of a file written here, so the tree, the search and the links know it.
    fn index_written(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        if let Ok(change) = self.session.apply(&VaultEvent::Changed(path.clone())) {
            self.changed(change, cx);
        }
    }
}

/// Reserve the chosen name when writing, retrying if another writer took it in the meantime.
fn save_picture(
    vault: &olivin_vault::Vault,
    note: &VaultPath,
    name: &str,
    place: &olivin_vault::AttachmentPlace,
    mut create: impl FnMut(&VaultPath) -> Result<(), olivin_vault::VaultError>,
) -> Result<VaultPath, olivin_vault::VaultError> {
    for _ in 0..100 {
        let path = vault.attachment_path(note, name, place)?;
        match create(&path) {
            Ok(()) => return Ok(path),
            Err(olivin_vault::VaultError::AlreadyExists(_)) => continue,
            Err(error) => return Err(error),
        }
    }
    Err(olivin_vault::VaultError::Io(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "Could not reserve a picture name after 100 attempts",
    )))
}

/// The pictures the article shows, so they can be fetched before the note is written.
fn picture_sources(article: &Article) -> Vec<String> {
    article
        .blocks
        .iter()
        .filter_map(|block| match block {
            article::Block::Picture { source, .. } => Some(source.clone()),
            _ => None,
        })
        .collect()
}

/// Fetches the pictures of an article on a thread of its own: the network never waits on the window.
async fn fetch_pictures(article: &Article) -> HashMap<String, Option<Vec<u8>>> {
    let sources = picture_sources(article);
    if sources.is_empty() {
        return HashMap::new();
    }
    let (send, receive) = async_channel::bounded(1);
    let started = std::thread::Builder::new().name("olivin-web-save".into()).spawn(move || {
        let mut fetched = HashMap::new();
        for source in sources {
            let bytes = web_save::fetch(&source).ok();
            fetched.insert(source, bytes);
        }
        let _ = send.send_blocking(fetched);
    });
    if started.is_err() {
        return HashMap::new();
    }
    receive.recv().await.unwrap_or_default()
}
