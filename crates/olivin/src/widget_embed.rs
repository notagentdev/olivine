//! Widgets inside a note: `![[Trip.widget]]` and `![[Trip.widget#Name of a state]]`.
//! Contract: `docs/contracts.md`, "Stage 22", "olivin (the app): in a note".

use gpui::{App, Context, Entity, WeakEntity, Window, div, prelude::*, px};
use olivin_core::{Link, VaultPath};
use olivin_editor::{Embed, HostView};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_M, icon, theme};
use olivin_web_view::WidgetFrame;
use olivin_widgets::DEFAULT_STATE;

use super::widget_background::{Question, question_of, question_view};
use super::widget_net::QUESTION;
use super::{TabKind, Workspace};
use crate::named;

const BAR: f32 = 28.;
const BORDER: f32 = 2.;
const MIN: f32 = 60.;
const MAX: f32 = 900.;
const UNKNOWN: f32 = 240.;

/// The widgets one note shows, in the order of their links.
#[derive(Default)]
pub(super) struct NoteWidgets {
    hosts: Vec<HostedWidget>,
}

impl NoteWidgets {
    pub(super) fn frames(&self) -> impl Iterator<Item = &Entity<WidgetFrame>> {
        self.hosts.iter().filter_map(|host| host.frame.as_ref())
    }
}

struct HostedWidget {
    path: VaultPath,
    state: String,
    view: Entity<EmbeddedWidget>,
    /// Made after the refresh that found the link: a frame needs the window.
    frame: Option<Entity<WidgetFrame>>,
    /// The height of the frame, without the bar and the border.
    height: f32,
    /// The question of the widget, while it is asked.
    question: Option<Question>,
}

impl HostedWidget {
    fn answer(&self) -> HostView {
        let question = if self.question.is_some() { QUESTION } else { 0. };
        HostView { view: self.view.clone().into(), height: px(BAR + question + self.height + BORDER) }
    }
}

struct EmbeddedWidget {
    workspace: WeakEntity<Workspace>,
    path: VaultPath,
    state: String,
    frame: Option<WeakEntity<WidgetFrame>>,
    question: Option<Question>,
}

impl Render for EmbeddedWidget {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx);
        let (surface, border, text, muted) = (colors.surface, colors.border, colors.text, colors.text_muted);
        let workspace = self.workspace.clone();
        let path = self.path.clone();
        let name =
            named(div().text_color(text).cursor_pointer().child(self.path.stem().to_owned()), "widget-embed-name")
                .on_click(move |_, window, cx| {
                    let _ = workspace.update(cx, |ws, cx| ws.open_path(&path, window, cx));
                });
        let state = (self.state != DEFAULT_STATE).then(|| div().text_color(muted).child(self.state.clone()));
        let bar = div()
            .h(px(BAR))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .bg(surface)
            .text_size(FONT_UI_SMALL)
            .child(icon(IconName::Extensions).size(px(14.)).text_color(muted))
            .child(name)
            .children(state);
        let question = self.question.clone().map(|question| {
            question_view("widget-embed", question, self.workspace.clone(), &self.path, &self.state, colors)
        });
        let frame = self.frame.as_ref().and_then(WeakEntity::upgrade);
        named(div(), "widget-embed")
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .border_1()
            .border_color(border)
            .rounded(RADIUS_M)
            .child(bar)
            .children(question)
            .child(div().flex_1().min_h_0().children(frame))
    }
}

/// The state a link names: its heading, without one the state of the tab.
fn state_of(link: &Link) -> String {
    link.heading.as_deref().map(str::trim).filter(|name| !name.is_empty()).unwrap_or(DEFAULT_STATE).to_owned()
}

impl Workspace {
    /// The wheel over a widget: scrolls the note `frame` stands in; nothing for a frame in a tab.
    pub(super) fn scroll_widget_host(
        &mut self,
        frame: &Entity<WidgetFrame>,
        _dx: f32,
        dy: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.tabs.iter().find_map(|tab| match &tab.kind {
            TabKind::Note(editor) if tab.note_widgets.frames().any(|shown| shown == frame) => Some(editor.clone()),
            _ => None,
        }) else {
            return;
        };
        editor.update(cx, |editor, cx| {
            let top = editor.scroll_top() + dy;
            editor.set_scroll_top(top, cx);
        });
    }

    pub(super) fn refresh_widget_embeds(&mut self, index: usize, embeds: &mut [(Link, Embed)], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        let (Some(from), TabKind::Note(_)) = (tab.target.path(), &tab.kind) else { return };
        let mut previous = std::mem::take(&mut tab.note_widgets.hosts);
        let mut hosts = Vec::new();
        for (link, answer) in embeds.iter_mut() {
            let Some(path) =
                self.session.index().resolve(link.target.trim(), from).filter(|path| olivin_widgets::is_widget(path))
            else {
                continue;
            };
            let state = state_of(link);
            // The first frame of the same widget and state keeps its place: typing around a link keeps its frame.
            let host = match previous.iter().position(|host| host.path == *path && host.state == state) {
                Some(at) => previous.remove(at),
                None => {
                    let workspace = cx.weak_entity();
                    let question = question_of(&self.widgets.net, &self.background_widgets, path, &state);
                    let view = cx.new(|_| EmbeddedWidget {
                        workspace,
                        path: path.clone(),
                        state: state.clone(),
                        frame: None,
                        question: question.clone(),
                    });
                    HostedWidget { path: path.clone(), state, view, frame: None, height: UNKNOWN, question }
                }
            };
            *answer = Embed::View(host.answer());
            hosts.push(host);
        }
        let waiting = hosts.iter().any(|host| host.frame.is_none());
        tab.note_widgets.hosts = hosts;
        if waiting {
            // refresh_embeds runs inside updates of the window: the frames are made once it is free.
            let window = self.window;
            let workspace = cx.weak_entity();
            App::defer(cx, move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    let _ = workspace.update(cx, |ws, cx| ws.make_widget_frames(window, cx));
                });
            });
        }
    }

    fn make_widget_frames(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted: Vec<(usize, usize, VaultPath, String)> = self
            .tabs
            .iter()
            .enumerate()
            .flat_map(|(at, tab)| {
                tab.note_widgets
                    .hosts
                    .iter()
                    .enumerate()
                    .filter(|(_, host)| host.frame.is_none())
                    .map(move |(rank, host)| (at, rank, host.path.clone(), host.state.clone()))
            })
            .collect();
        for (at, rank, path, state) in wanted {
            let frame = self.widget_frame(&path, &state, window, cx);
            cx.observe(&frame, |ws, frame, cx| ws.widget_height_changed(&frame, cx)).detach();
            let Some(host) = self.tabs.get_mut(at).and_then(|tab| tab.note_widgets.hosts.get_mut(rank)) else {
                continue;
            };
            let weak = frame.downgrade();
            host.view.update(cx, |view, cx| {
                view.frame = Some(weak);
                cx.notify();
            });
            host.frame = Some(frame.clone());
            // A frame that ran in the background told its height before.
            self.widget_height_changed(&frame, cx);
        }
        cx.notify();
    }

    /// Every widget in a note shows its question while it is asked, and its height grows by it.
    pub(super) fn sync_widget_questions(&mut self, cx: &mut Context<Self>) {
        let mut changed = Vec::new();
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            for host in &mut tab.note_widgets.hosts {
                let question = question_of(&self.widgets.net, &self.background_widgets, &host.path, &host.state);
                if host.question != question {
                    host.question.clone_from(&question);
                    host.view.update(cx, |view, cx| {
                        view.question = question;
                        cx.notify();
                    });
                    changed.push(index);
                }
            }
        }
        changed.dedup();
        for index in changed {
            self.refresh_embeds(index, true, cx);
        }
    }

    fn widget_height_changed(&mut self, frame: &Entity<WidgetFrame>, cx: &mut Context<Self>) {
        let height = frame.read(cx).height().filter(|height| height.is_finite()).map_or(UNKNOWN, |h| h.clamp(MIN, MAX));
        let Some((index, host)) = self.tabs.iter_mut().enumerate().find_map(|(index, tab)| {
            Some((index, tab.note_widgets.hosts.iter_mut().find(|host| host.frame.as_ref() == Some(frame))?))
        }) else {
            return;
        };
        if (host.height - height).abs() < 1. {
            return;
        }
        host.height = height;
        self.refresh_embeds(index, true, cx);
    }
}

#[cfg(test)]
#[path = "widget_embed_tests.rs"]
mod widget_embed_tests;
