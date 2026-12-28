//! The alerts of widgets: the bell in the window header, its list, and the file that keeps them.
//! Contract: `docs/contracts.md`, "Stage 24", "The alerts". Look: `docs/design.md`, "The bell".

use std::cell::OnceCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, TimeZone};
use gpui::{
    ClickEvent, Context, Div, FocusHandle, FontWeight, KeyDownEvent, ListAlignment, ListState, MouseDownEvent, Pixels,
    Point, SharedString, Stateful, Window, deferred, div, list, prelude::*, px, relative,
};
use olivin_core::VaultPath;
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_M, RADIUS_S, Theme, icon, icon_button};
use olivin_widgets::{Alert, DEFAULT_STATE};
use serde::{Deserialize, Serialize};

use super::Workspace;
use super::widget_net::write_whole;
use crate::title_bar::content_opacity;
use crate::{chrome_icon_button, named};

/// From this many alerts on only the rows in view are drawn. So many fill the list: a row is at least 40 high.
const DRAWN_WHOLE: usize = 12;
const WIDTH: f32 = 360.;
const HEIGHT: f32 = 480.;
const HEAD: f32 = 32.;
pub(super) const NO_TEXT: &str = "An alert needs a text";

/// One alert as the file keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Entry {
    pub(super) widget: String,
    pub(super) state: String,
    #[serde(default)]
    pub(super) title: Option<String>,
    pub(super) text: String,
    pub(super) key: String,
    /// Milliseconds since 1970.
    pub(super) at: i64,
    #[serde(default)]
    pub(super) seen: bool,
}

/// What an alert is known by: the widget, its state and the key.
type Id = (String, String, String);

impl Entry {
    fn id(&self) -> Id {
        (self.widget.clone(), self.state.clone(), self.key.clone())
    }
}

#[derive(Default)]
struct Store {
    /// Newest first.
    entries: Vec<Entry>,
    /// The file held something that could not be read: writing over it comes with a notice.
    unreadable: bool,
}

struct Open {
    focus: FocusHandle,
    /// When the list opened: the times of its rows count from here.
    now: DateTime<Local>,
    /// The rows that were not seen when the list opened.
    fresh: Vec<Id>,
    /// The place in a long list.
    rows: ListState,
}

#[derive(Default)]
pub(super) struct Alerts {
    /// Read from the file at the first use.
    store: OnceCell<Store>,
    open: Option<Open>,
    /// Where a press outside closed the list: a click on the bell there leaves it closed.
    closed_at: Option<Point<Pixels>>,
}

impl Alerts {
    /// Whether the list lies over the content.
    pub(super) fn covers_content(&self) -> bool {
        self.open.is_some()
    }

    fn store(&self, root: &Path) -> &Store {
        self.store.get_or_init(|| load(root))
    }

    fn store_mut(&mut self, root: &Path) -> Option<&mut Store> {
        self.store(root);
        self.store.get_mut()
    }

    /// The alerts, newest first.
    pub(super) fn entries(&self, root: &Path) -> &[Entry] {
        &self.store(root).entries
    }
}

/// `<data folder>/olivin/widget-alerts/<vault id>.json`, beside the versions; in tests beside the vault.
fn alerts_file(root: &Path) -> Option<PathBuf> {
    if cfg!(test) {
        return Some(root.parent()?.join("widget-alerts.json"));
    }
    let snapshots = super::recovery::snapshot_folder(root)?;
    let id = snapshots.file_name()?.to_str()?;
    Some(snapshots.parent()?.parent()?.join("widget-alerts").join(format!("{id}.json")))
}

fn load(root: &Path) -> Store {
    let read = match alerts_file(root).map(fs::read_to_string) {
        None => Ok(Vec::new()),
        Some(Err(error)) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Some(Err(_)) => Err(()),
        Some(Ok(text)) => serde_json::from_str(&text).map_err(|_| ()),
    };
    Store { unreadable: read.is_err(), entries: read.unwrap_or_default() }
}

/// The name of the widget at `widget`.
fn name(widget: &str) -> String {
    VaultPath::new(widget).map_or_else(|| widget.to_owned(), |path| path.stem().to_owned())
}

/// The number on the bell.
pub(super) fn badge(unseen: usize) -> String {
    unseen.to_string()
}

/// When `at` was, seen at `now`: "now", "5 min", "14:20" the same day, else "Dec 24".
pub(super) fn when<Tz: TimeZone>(at: &DateTime<Tz>, now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let minutes = now.clone().signed_duration_since(at.clone()).num_minutes();
    if minutes < 1 {
        "now".to_owned()
    } else if minutes < 60 {
        format!("{minutes} min")
    } else if at.date_naive() == now.date_naive() {
        at.format("%H:%M").to_string()
    } else {
        at.format("%b %-d").to_string()
    }
}

/// `link` shows the widget with this state: its heading, without one the default state.
fn shows_state(link: &olivin_core::Link, state: &str) -> bool {
    link.heading.as_deref().map(str::trim).filter(|name| !name.is_empty()).unwrap_or(DEFAULT_STATE) == state
}

impl Workspace {
    /// The bell in the window header, with its count and, while it is open, its list.
    pub(super) fn alerts_button(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let entries = self.alerts.entries(self.session.vault().root());
        let unseen = entries.iter().filter(|entry| !entry.seen).count();
        let open = self.alerts.open.as_ref();
        let color = if open.is_some() { theme.accent_text } else { theme.text_muted };
        let count = (unseen > 0).then(|| {
            named(
                div()
                    .absolute()
                    .top(px(2.))
                    .right(px(1.))
                    .h(px(14.))
                    .min_w(px(14.))
                    .px(px(3.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(theme.accent)
                    .text_color(theme.on_accent)
                    .text_size(px(9.))
                    .font_weight(FontWeight::SEMIBOLD)
                    // The header dims while another window is active: the number takes that back, for it is read then.
                    .opacity(1. / content_opacity(window.is_window_active())),
                "alerts-count",
            )
            .child(badge(unseen))
        });
        let bell = chrome_icon_button("alerts-toggle", IconName::Bell, theme, color, theme.text)
            .relative()
            .tooltip(olivin_ui::tooltip("Alerts"))
            .children(count)
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                let pressed = match event {
                    ClickEvent::Mouse(click) => Some(click.down.position),
                    ClickEvent::Keyboard(_) => None,
                };
                if this.alerts.closed_at.take().is_some_and(|at| Some(at) == pressed) {
                    return;
                }
                if this.alerts.open.is_some() {
                    this.close_alerts(window, cx);
                } else {
                    this.open_alerts(window, cx);
                }
            }));
        named(div().relative().flex_none(), "alerts")
            .child(bell)
            .when_some(open, |button, open| button.child(deferred(self.alerts_list(entries, open, theme, cx))))
    }

    fn alerts_list(&self, entries: &[Entry], open: &Open, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(HEAD))
            .pl(px(10.))
            .pr(px(6.))
            .border_b_1()
            .border_color(theme.border)
            .child(div().text_color(theme.text).font_weight(FontWeight::SEMIBOLD).child("Alerts"))
            .child(
                named(
                    div()
                        .flex()
                        .items_center()
                        .h(px(22.))
                        .px(px(6.))
                        .rounded(RADIUS_S)
                        .cursor_pointer()
                        .text_color(theme.text_muted)
                        .hover(|style| style.bg(theme.surface_hover)),
                    "alerts-clear",
                )
                .child("Clear all")
                .on_click(cx.listener(|this, _, _, cx| this.change_alerts(Vec::clear, cx))),
            );
        let rows = named(div().flex().flex_col(), "alerts-rows");
        let rows = if entries.len() < DRAWN_WHOLE {
            rows.max_h(px(HEIGHT - HEAD - 3.)).overflow_y_scroll().children(
                entries.iter().enumerate().map(|(index, entry)| self.alert_row(index, entry, open, theme, cx)),
            )
        } else {
            let row = cx.processor(|this, index: usize, _, cx| {
                let theme = olivin_ui::theme(cx).clone();
                let entry = this.alerts.entries(this.session.vault().root()).get(index);
                let row = entry.zip(this.alerts.open.as_ref());
                div()
                    .children(row.map(|(entry, open)| this.alert_row(index, entry, open, &theme, cx)))
                    .into_any_element()
            });
            rows.h(px(HEIGHT - HEAD - 3.)).child(list(open.rows.clone(), row).size_full())
        };
        let rows = rows.when(entries.is_empty(), |rows| {
            rows.child(
                named(
                    div().h(px(80.)).flex().items_center().justify_center().text_color(theme.text_faint),
                    "alerts-empty",
                )
                .child("No alerts"),
            )
        });
        named(
            div()
                .absolute()
                .top(relative(1.))
                .right_0()
                .w(px(WIDTH))
                .flex()
                .flex_col()
                .bg(theme.surface)
                .rounded(RADIUS_M)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .occlude()
                .text_size(FONT_UI_SMALL),
            "alerts-list",
        )
        .track_focus(&open.focus)
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                this.close_alerts(window, cx);
            }
        }))
        .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, window, cx| {
            this.alerts.closed_at = Some(event.position);
            this.close_alerts(window, cx);
        }))
        .child(head)
        .child(rows)
    }

    fn alert_row(&self, index: usize, entry: &Entry, open: &Open, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let new = !entry.seen || open.fresh.contains(&entry.id());
        let at = Local.timestamp_millis_opt(entry.at).single().unwrap_or(open.now);
        let time = when(&at, &open.now);
        let group = SharedString::from(format!("alerts-group-{index}"));
        // By what it is and not by its place: an alert may come in between the drawing and the click.
        let (opened, removed) = (entry.id(), entry.id());
        let hover = theme.surface_hover;
        let widget = name(&entry.widget);
        let other_title = entry.title.as_ref().filter(|title| **title != widget).is_some();
        let title = entry.title.clone().unwrap_or_else(|| widget.clone());
        named(
            div().relative().flex().gap(px(8.)).px(px(10.)).py(px(8.)).cursor_pointer(),
            format!("alerts-row-{index}"),
        )
        .group(group.clone())
        .hover(move |style| style.bg(hover))
        .child(icon(IconName::Extensions).size(px(14.)).flex_none().mt(px(2.)).text_color(if new {
            theme.accent_text
        } else {
            theme.text_muted
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_1().min_w_0().truncate().text_color(theme.text).child(title))
                        .child(
                            div()
                                .flex_none()
                                .text_color(theme.text_faint)
                                .group_hover(group.clone(), |style| style.opacity(0.))
                                .child(time),
                        ),
                )
                // A stranger's text: plain, no link, no picture.
                .child(div().text_color(theme.text_muted).child(entry.text.clone()))
                .when(other_title, |column| {
                    column.child(div().text_size(FONT_UI_SMALLER).text_color(theme.text_faint).child(widget))
                }),
        )
        .child(
            div()
                .absolute()
                .top(px(4.))
                .right(px(6.))
                .bg(hover)
                .opacity(0.)
                .group_hover(group, |style| style.opacity(1.))
                .child(
                    icon_button(("alerts-remove", index), IconName::Close, cx)
                        .debug_selector(move || format!("alerts-remove-{index}"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.change_alerts(|entries| entries.retain(|entry| entry.id() != removed), cx);
                        })),
                ),
        )
        .on_click(cx.listener(move |this, _, window, cx| this.open_alert(&opened, window, cx)))
    }

    /// Opening the list counts as seen; the rows that were new keep their mark until it closes.
    pub(super) fn open_alerts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.alerts.open.is_some() {
            return;
        }
        let root = self.session.vault().root().to_owned();
        let Some(store) = self.alerts.store_mut(&root) else { return };
        let fresh: Vec<Id> = store
            .entries
            .iter_mut()
            .filter(|entry| !entry.seen)
            .map(|entry| {
                entry.seen = true;
                entry.id()
            })
            .collect();
        let rows = ListState::new(store.entries.len(), ListAlignment::Top, px(HEIGHT));
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.alerts.open = Some(Open { focus, now: Local::now(), fresh: fresh.clone(), rows });
        if !fresh.is_empty() {
            self.write_alerts(cx);
        }
        cx.notify();
    }

    fn close_alerts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.alerts.open.take() {
            if open.focus.is_focused(window) {
                self.focus_active(window, cx);
            }
            cx.notify();
        }
    }

    /// A click on a row: the widget opens (a state of its own: the first note that shows it) and the list closes.
    fn open_alert(&mut self, id: &Id, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.alerts.entries(self.session.vault().root());
        let Some(entry) = entries.iter().find(|entry| entry.id() == *id).cloned() else { return };
        self.close_alerts(window, cx);
        let widget =
            VaultPath::new(&entry.widget).filter(|widget| self.session.entries().iter().any(|e| e.path == *widget));
        let Some(widget) = widget else {
            return self.report(format!("{} is no longer there", entry.widget), cx);
        };
        let index = self.session.index();
        let note = (entry.state != DEFAULT_STATE)
            .then(|| {
                index.backlinks(&widget).into_iter().find(|note| {
                    index.links(note).iter().any(|link| {
                        link.embed
                            && index.resolve(link.target.trim(), note) == Some(&widget)
                            && shows_state(link, &entry.state)
                    })
                })
            })
            .flatten()
            .cloned();
        self.open_path(note.as_ref().unwrap_or(&widget), window, cx);
    }

    /// Changes the alerts with `change`, writes them and draws the bell anew.
    fn change_alerts(&mut self, change: impl FnOnce(&mut Vec<Entry>), cx: &mut Context<Self>) {
        let root = self.session.vault().root().to_owned();
        let Some(store) = self.alerts.store_mut(&root) else { return };
        change(&mut store.entries);
        self.write_alerts(cx);
        cx.notify();
    }

    fn write_alerts(&mut self, cx: &mut Context<Self>) {
        let root = self.session.vault().root().to_owned();
        let (Some(file), Some(store)) = (alerts_file(&root), self.alerts.store.get_mut()) else { return };
        if let Some(open) = &self.alerts.open {
            let place = open.rows.logical_scroll_top();
            open.rows.reset(store.entries.len());
            open.rows.scroll_to(place);
        }
        let text = serde_json::to_string_pretty(&store.entries).unwrap_or_default();
        match write_whole(&file, &text) {
            Err(error) => self.report(format!("cannot save {}: {error}", file.display()), cx),
            Ok(()) if std::mem::take(&mut store.unreadable) => {
                self.report(format!("{} could not be read: the alerts start anew", file.display()), cx);
            }
            Ok(()) => {}
        }
    }

    /// The widget `path` with the state `state` tells the user something. `Err`: a sentence for the widget.
    pub(super) fn widget_alert(
        &mut self,
        path: &VaultPath,
        state: &str,
        alert: &Alert,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if alert.text.trim().is_empty() {
            return Err(NO_TEXT.to_owned());
        }
        let key = alert.key.clone().filter(|key| !key.is_empty()).unwrap_or_else(|| alert.text.clone());
        let widget = path.as_str().to_owned();
        let at = Local::now().timestamp_millis();
        // The notice about a file that could not be read is not hidden by the alert.
        let mut told = !self.alerts.store(self.session.vault().root()).unreadable;
        self.change_alerts(
            |entries| {
                let older =
                    entries.iter().position(|entry| entry.widget == widget && entry.state == state && entry.key == key);
                let older = older.map(|index| entries.remove(index));
                let entry = match older {
                    // The same alert again while it is not seen: only its time changes.
                    Some(older) if !older.seen && older.text == alert.text => {
                        told = false;
                        Entry { at, ..older }
                    }
                    _ => Entry {
                        widget: widget.clone(),
                        state: state.to_owned(),
                        title: alert.title.clone().filter(|title| !title.trim().is_empty()),
                        text: alert.text.clone(),
                        key,
                        at,
                        seen: false,
                    },
                };
                entries.insert(0, entry);
            },
            cx,
        );
        if told {
            self.report(format!("{}: {}", path.stem(), alert.text), cx);
            self.notify_widget_alert(path, cx);
        }
        Ok(())
    }

    /// Widgets moved, one entry per file: their alerts go along.
    pub(super) fn widget_alerts_moved(&mut self, moves: &[(VaultPath, VaultPath)], cx: &mut Context<Self>) {
        let root = self.session.vault().root().to_owned();
        let Some(store) = self.alerts.store_mut(&root) else { return };
        let mut changed = false;
        for entry in &mut store.entries {
            if let Some((_, to)) = moves.iter().find(|(from, _)| from.as_str() == entry.widget) {
                entry.widget = to.as_str().to_owned();
                changed = true;
            }
        }
        if changed {
            self.write_alerts(cx);
            cx.notify();
        }
    }

    /// `path` was deleted, a widget or a folder: the alerts of the widgets in it go.
    pub(super) fn widget_alerts_deleted(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        let root = self.session.vault().root().to_owned();
        let Some(store) = self.alerts.store_mut(&root) else { return };
        let before = store.entries.len();
        store.entries.retain(|entry| {
            entry.widget.strip_prefix(path.as_str()).is_none_or(|rest| !(rest.is_empty() || rest.starts_with('/')))
        });
        if store.entries.len() != before {
            self.write_alerts(cx);
            cx.notify();
        }
    }
}

#[cfg(test)]
#[path = "widget_alerts_tests.rs"]
mod tests;
