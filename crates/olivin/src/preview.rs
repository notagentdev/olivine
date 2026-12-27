//! Page preview: a popover with what a hovered link leads to. Contract: `docs/contracts.md`,
//! "olivin (the app): page preview"; look: `docs/design.md`, "Page preview".
//!
//! The editor reports the link under the pointer (`EditorEvent::LinkHovered`); this decides when
//! that shows a popover, reads the text of the target (off the main thread when it is on disk),
//! and draws it. One popover at a time; it belongs to the tab it was opened in.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    AnyElement, Context, Entity, Focusable, FontWeight, ObjectFit, Pixels, Point, StyledImage, Subscription, Task,
    Window, deferred, div, img, point, prelude::*, px,
};
use olivin_core::{FileKind, Link, LinkKind, VaultPath};
use olivin_editor::{Editor, EditorEvent, HoveredLink, Mode, PassageSource};
use olivin_ui::{FONT_UI_SMALL, theme};

use super::file_view::{FileView, is_pdf};
use super::note_menu::menu_surface;
use super::{LinkAction, TabKind, Workspace, link_action};
use crate::{embeds, named};

/// How long the pointer rests on a link before the popover opens, and how long a popover stays after the pointer left.
const OPEN_AFTER: Duration = Duration::from_millis(300);
const CLOSE_AFTER: Duration = Duration::from_millis(200);
const WIDTH: f32 = 440.;
/// The least a popover is given for its content, also where the pointer leaves less room.
const LEAST_HEIGHT: f32 = 320.;
const TITLE_HEIGHT: f32 = 32.;
/// The distance from the pointer and from the edge of the window.
const GAP: f32 = 8.;
/// What the text takes: a line, and the padding of the editor around it.
const LINE: f32 = 24.;
const PADDING: f32 = 64.;
const PICTURE_PADDING: f32 = 12.;

pub(crate) struct RowHover {
    path: VaultPath,
    at: Option<Point<Pixels>>,
}

impl gpui::EventEmitter<RowHover> for crate::sidebar::Sidebar {}
impl gpui::EventEmitter<RowHover> for crate::links::LinksPanel {}
impl gpui::EventEmitter<RowHover> for crate::search_panel::SearchPanel {}

pub(crate) fn file_hover<T: gpui::EventEmitter<RowHover>>(
    panel: &gpui::WeakEntity<T>,
    path: &VaultPath,
) -> impl Fn(&bool, &mut Window, &mut gpui::App) + use<T> {
    let path = path.clone();
    let panel = panel.clone();
    move |inside, window, cx| {
        let at = inside.then(|| window.mouse_position());
        let _ = panel.update(cx, |_, cx| cx.emit(RowHover { path: path.clone(), at }));
    }
}

#[derive(Clone, PartialEq)]
enum Host {
    Editor(Entity<Editor>),
    Row(VaultPath),
}

/// A link under the pointer or a file row with an already resolved path.
#[derive(Clone, PartialEq)]
struct Key {
    host: Host,
    link: Link,
    from: Option<PassageSource>,
}

enum Body {
    Note(Entity<Editor>),
    Image(PathBuf),
    Pdf(Entity<FileView>),
}

struct Shown {
    key: Key,
    /// The note shown, and so the note its links are written in.
    path: VaultPath,
    name: String,
    /// `# Heading` or `^block`.
    part: Option<String>,
    body: Body,
    /// The top left corner and the height.
    place: (Point<Pixels>, Pixels),
    /// The active tab it was opened in: another one closes it.
    tab: Option<usize>,
    _keys: Subscription,
    _events: Option<Subscription>,
}

#[derive(Default)]
pub(super) struct Preview {
    disabled: bool,
    /// Changes whenever what is hovered changes, so a late answer for another link is dropped.
    job: u64,
    pending: Option<(Key, Point<Pixels>)>,
    shown: Option<Shown>,
    /// The pointer is over the popover.
    over: bool,
    open_task: Option<Task<()>>,
    close_task: Option<Task<()>>,
    read_task: Option<Task<()>>,
    #[cfg(test)]
    read_delay: Duration,
}

/// `# Heading` or `^block`, as the title names the part a link leads to.
fn part_label(heading: &str) -> String {
    if heading.starts_with('^') { heading.to_owned() } else { format!("# {heading}") }
}

/// The text a link shows: the part it names, else the whole note.
fn shown_text(text: String, heading: Option<&str>) -> String {
    embeds::part(&text, heading).and_then(|part| part.shown(&text)).unwrap_or(text)
}

/// About how high the text is, for placing the popover before it is drawn.
fn height_of(text: &str) -> Pixels {
    let lines: usize = text.lines().map(|line| line.chars().count().div_ceil(56).max(1)).sum();
    px(TITLE_HEIGHT + PADDING + LINE * lines.max(1) as f32)
}

/// How high the picture `file` is in the width of the popover; one that does not tell its size gets the usual height.
fn picture_height(file: &std::path::Path) -> Pixels {
    let room = WIDTH - 2. * PICTURE_PADDING;
    let height = image::ImageReader::open(file)
        .and_then(image::ImageReader::with_guessed_format)
        .ok()
        .and_then(|picture| picture.into_dimensions().ok())
        .map_or(0., |(width, height)| height as f32 * (room / width.max(1) as f32).min(1.));
    px((TITLE_HEIGHT + 2. * PICTURE_PADDING + height).max(LEAST_HEIGHT))
}

impl Workspace {
    pub(super) fn preview_shown(&self) -> bool {
        self.preview.shown.is_some()
    }

    pub(super) fn preview_enabled(&self) -> bool {
        self.settings.as_ref().map_or(!self.preview.disabled, |(_, settings)| settings.page_preview)
    }

    /// Turns the popover on or off. The caller saves the settings.
    pub(super) fn set_page_preview(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.preview.disabled = !enabled;
        if let Some((_, settings)) = &mut self.settings {
            settings.page_preview = enabled;
        }
        self.preview_close(cx);
    }

    /// Whether something that takes the whole window's attention is open.
    fn preview_modal(&self) -> bool {
        self.switcher.is_some()
            || self.palette.is_some()
            || self.settings_view.is_some()
            || self.recovery.view.is_some()
            || self.note_menu.is_some()
    }

    /// The link under the pointer in `view` changed.
    pub(super) fn preview_hovered(
        &mut self,
        view: &Entity<Editor>,
        hovered: Option<&HoveredLink>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Reading follows the pointer; Live Preview and Source only while `secondary` is down.
        let hovered = hovered.filter(|hovered| {
            self.preview_enabled()
                && !self.preview_modal()
                && (hovered.secondary || view.read(cx).mode() == Mode::Reading)
        });
        let hover = hovered.map(|hovered| {
            (
                Key { host: Host::Editor(view.clone()), link: hovered.link.clone(), from: hovered.from.clone() },
                hovered.at,
            )
        });
        self.preview_schedule(hover, window, cx);
    }

    pub(super) fn observe_preview_rows<T: gpui::EventEmitter<RowHover>>(
        panel: &Entity<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(panel, window, |this, _, hover: &RowHover, window, cx| {
            if !this.preview_enabled() || this.preview_modal() {
                return;
            }
            let host = Host::Row(hover.path.clone());
            // A previous row can report leave after the next one has already reported enter.
            if hover.at.is_none()
                && !this
                    .preview
                    .pending
                    .as_ref()
                    .map(|(key, _)| key)
                    .or_else(|| this.preview.shown.as_ref().map(|shown| &shown.key))
                    .is_some_and(|key| key.host == host)
            {
                return;
            }
            let link = Link {
                kind: LinkKind::Wiki,
                target: hover.path.as_str().to_owned(),
                heading: None,
                alias: None,
                embed: false,
                range: 0..0,
            };
            this.preview_schedule(hover.at.map(|at| (Key { host, link, from: None }, at)), window, cx);
        })
        .detach();
    }

    fn preview_schedule(&mut self, hover: Option<(Key, Point<Pixels>)>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, at)) = hover else {
            self.preview.job += 1;
            self.preview.pending = None;
            self.preview.open_task = None;
            self.preview.read_task = None;
            if self.preview.shown.is_some() {
                self.preview_close_soon(cx);
            }
            return;
        };
        if self.preview.shown.as_ref().is_some_and(|shown| shown.key == key) {
            self.preview.close_task = None;
            return;
        }
        if self.preview.pending.as_ref().is_some_and(|(pending, _)| *pending == key) {
            return;
        }
        self.preview.job += 1;
        self.preview.pending = Some((key, at));
        self.preview.read_task = None;
        if self.preview.shown.is_some() {
            self.preview_close_soon(cx);
        }
        let job = self.preview.job;
        self.preview.open_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(OPEN_AFTER).await;
            this.update_in(cx, |this, window, cx| this.preview_open(job, window, cx)).ok();
        }));
    }

    fn preview_close_soon(&mut self, cx: &mut Context<Self>) {
        if self.preview.over {
            return;
        }
        self.preview.close_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSE_AFTER).await;
            this.update(cx, |this, cx| {
                if !this.preview.over {
                    this.preview_close(cx);
                }
            })
            .ok();
        }));
    }

    pub(super) fn preview_close(&mut self, cx: &mut Context<Self>) {
        if self.preview_clear() {
            cx.notify();
        }
    }

    /// Drops the popover and whatever is on the way to one. Whether there was a popover.
    fn preview_clear(&mut self) -> bool {
        self.preview.job += 1;
        self.preview.pending = None;
        self.preview.over = false;
        self.preview.open_task = None;
        self.preview.close_task = None;
        self.preview.read_task = None;
        self.preview.shown.take().is_some()
    }

    /// Run in every frame: a popover does not outlive its tab or a modal.
    pub(super) fn preview_check(&mut self) {
        let Some(shown) = &self.preview.shown else { return };
        let hosted = match &shown.key.host {
            Host::Editor(host) => self.tabs.iter().any(|tab| matches!(&tab.kind, TabKind::Note(view) if view == host)),
            Host::Row(_) => true,
        };
        if !hosted || self.active != shown.tab || self.preview_modal() || !self.preview_enabled() {
            self.preview_clear();
        }
    }

    /// The pointer rested on the link long enough: find what it leads to.
    fn preview_open(&mut self, job: u64, window: &mut Window, cx: &mut Context<Self>) {
        if job != self.preview.job {
            return;
        }
        let Some((key, at)) = self.preview.pending.take() else { return };
        let path = match &key.host {
            Host::Row(path) => path.clone(),
            Host::Editor(host) => {
                let Some(index) =
                    self.tabs.iter().position(|tab| matches!(&tab.kind, TabKind::Note(view) if view == host))
                else {
                    return;
                };
                let Some(origin) = self.link_origin(index, host, key.from.as_ref(), cx) else { return };
                let target = key.link.target.trim();
                let path = if target.is_empty() {
                    key.link.heading.is_some().then_some(origin)
                } else {
                    self.session.index().resolve(target, &origin).cloned()
                };
                let Some(path) = path else { return };
                path
            }
        };
        let heading = key.link.heading.clone();
        let root = self.session.vault().root().to_owned();
        if path.kind() != FileKind::Note {
            if is_pdf(&path) {
                let height = px(embeds::pdf_height(heading.as_deref()) + TITLE_HEIGHT);
                let file = self.hosted_pdf(path.clone(), heading.as_deref(), None, cx);
                self.preview_show(Opening { key, at, path }, Body::Pdf(file), height, window, cx);
            } else if embeds::picture(&path) {
                let file = path.to_fs(&root);
                let height = picture_height(&file);
                self.preview_show(Opening { key, at, path }, Body::Image(file), height, window, cx);
            }
            return;
        }
        if let Some(text) = self.note_memory(&path, cx).map(str::to_owned) {
            return self.preview_note(Opening { key, at, path }, shown_text(text, heading.as_deref()), window, cx);
        }
        #[cfg(test)]
        let (delay, executor) = (self.preview.read_delay, cx.background_executor().clone());
        let file = path.to_fs(&root);
        self.preview.read_task = Some(cx.spawn_in(window, async move |this, cx| {
            let text = cx
                .background_executor()
                .spawn(async move {
                    #[cfg(test)]
                    executor.timer(delay).await;
                    std::fs::read_to_string(file).ok().map(|text| shown_text(text, heading.as_deref()))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                if let Some(text) = text.filter(|_| this.preview.job == job) {
                    this.preview_note(Opening { key, at, path }, text, window, cx);
                }
            })
            .ok();
        }));
    }

    fn preview_note(&mut self, opening: Opening, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let height = height_of(&text);
        let tables = super::folds::table_widths::of(&self.tables, &opening.path);
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(text, cx);
            editor.set_code_font(self.code_family(), cx);
            editor.set_mode(Mode::Reading, cx);
            editor.set_table_widths(tables, cx);
            editor
        });
        self.preview_show(opening, Body::Note(editor), height, window, cx);
    }

    /// The widths the note of the open preview has.
    #[cfg(test)]
    pub(crate) fn preview_widths_for_test(&self, cx: &gpui::App) -> Option<Vec<olivin_editor::TableWidths>> {
        match &self.preview.shown.as_ref()?.body {
            Body::Note(editor) => Some(editor.read(cx).table_widths()),
            _ => None,
        }
    }

    fn preview_show(
        &mut self,
        opening: Opening,
        body: Body,
        height: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Opening { key, at, path } = opening;
        let events = match &body {
            Body::Note(editor) => Some(cx.subscribe_in(editor, window, |this, _, event: &EditorEvent, window, cx| {
                this.preview_editor_event(event, window, cx);
            })),
            Body::Pdf(_) | Body::Image(_) => None,
        };
        // Any key closes it, unless the user clicked into it to select and copy.
        let this = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |_, window, cx| {
            this.update(cx, |this, cx| {
                if !this.preview_focused(window, cx) {
                    this.preview_close(cx);
                }
            })
            .ok();
        });
        let view = window.viewport_size();
        let width = px(WIDTH).min(view.width - px(GAP * 2.));
        let x = at.x.min(view.width - width - px(GAP)).max(px(GAP));
        // As high as the content, up to the larger side of the pointer: the popover never covers it.
        let (below, above) = (view.height - at.y - px(2. * GAP), at.y - px(2. * GAP));
        let least = px(LEAST_HEIGHT).min(view.height - px(2. * GAP));
        let height = height.min(below.max(above).max(least));
        let y = if height <= below { at.y + px(GAP) } else { at.y - px(GAP) - height };
        self.preview.close_task = None;
        self.preview.shown = Some(Shown {
            name: path.stem().to_owned(),
            part: key.link.heading.as_deref().map(part_label),
            place: (point(x, y.max(px(GAP))), height),
            tab: self.active,
            key,
            path,
            body,
            _keys: keys,
            _events: events,
        });
        cx.notify();
    }

    fn preview_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        match self.preview.shown.as_ref().map(|shown| &shown.body) {
            Some(Body::Note(editor)) => editor.read(cx).focus_handle(cx).contains_focused(window, cx),
            Some(Body::Pdf(file)) => {
                file.read(cx).pdf().is_some_and(|reader| reader.read(cx).focus_handle(cx).contains_focused(window, cx))
            }
            _ => false,
        }
    }

    /// A link in the popover is followed from the note shown.
    fn preview_editor_event(&mut self, event: &EditorEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (EditorEvent::OpenLink(link) | EditorEvent::OpenLinkFrom { link, .. }) = event else {
            if let EditorEvent::OpenUrl(url) = event {
                if self.open_web_link(url, window, cx) {
                    self.preview_close(cx);
                } else {
                    cx.open_url(url);
                }
            }
            return;
        };
        let Some(origin) = self.preview.shown.as_ref().map(|shown| shown.path.clone()) else { return };
        self.preview_close(cx);
        match link_action(self.session.index(), &origin, link) {
            LinkAction::Open(path) => self.open_at_part(&path, link, false, window, cx),
            LinkAction::Create(target) => {
                let folder = self.configured_note_folder();
                self.create_named(folder.as_ref(), &target, false, window, cx);
            }
            LinkAction::Nothing => {}
        }
    }

    /// A click on the title opens the note, at the part the link names.
    fn preview_open_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, link)) = self.preview.shown.as_ref().map(|shown| (shown.path.clone(), shown.key.link.clone()))
        else {
            return;
        };
        self.preview_close(cx);
        self.open_at_part(&path, &link, false, window, cx);
    }

    /// The visible note preview, if any.
    pub(crate) fn preview_editor(&self) -> Option<&Entity<Editor>> {
        match &self.preview.shown.as_ref()?.body {
            Body::Note(editor) => Some(editor),
            Body::Pdf(_) | Body::Image(_) => None,
        }
    }

    /// The popover, drawn over the window as a menu is.
    pub(super) fn preview_element(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.preview.shown.as_ref()?;
        let theme = theme(cx).clone();
        let (origin, height) = shown.place;
        let title = named(div(), "page-preview-title")
            .h(px(TITLE_HEIGHT))
            .px(px(12.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .border_b_1()
            .border_color(theme.border)
            .text_size(FONT_UI_SMALL)
            .text_color(theme.text)
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| this.preview_open_note(window, cx)),
            )
            .child(shown.name.clone())
            .children(
                shown
                    .part
                    .clone()
                    .map(|part| div().font_weight(FontWeight::NORMAL).text_color(theme.text_muted).child(part)),
            );
        let body = match &shown.body {
            Body::Note(editor) => div()
                .flex_1()
                .min_h(px(0.))
                .when_some(self.text_family(), |body, family| body.font_family(family))
                .child(editor.clone()),
            Body::Pdf(file) => div().flex_1().min_h(px(0.)).child(file.clone()),
            Body::Image(file) => div()
                .flex_1()
                .min_h(px(0.))
                .p(px(PICTURE_PADDING))
                .child(img(file.clone()).size_full().object_fit(ObjectFit::Contain)),
        };
        let panel = named(menu_surface(&theme), "page-preview")
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(px(WIDTH))
            .h(height)
            .p_0()
            .flex_col()
            .overflow_hidden()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.preview.over = *hovered;
                if *hovered {
                    this.preview.close_task = None;
                } else {
                    this.preview_close_soon(cx);
                }
            }))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.preview_close(cx)))
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(title)
            .child(body);
        // The reader defers its own menus; gpui cannot nest deferred draws.
        Some(if matches!(shown.body, Body::Pdf(_)) {
            panel.into_any_element()
        } else {
            deferred(panel).into_any_element()
        })
    }

    /// What the popover shows, for the tests: the name, the part named, the text.
    #[cfg(test)]
    pub(crate) fn preview_for_test(&self, cx: &gpui::App) -> Option<(String, Option<String>, Option<String>)> {
        let shown = self.preview.shown.as_ref()?;
        let text = match &shown.body {
            Body::Note(editor) => Some(editor.read(cx).text().to_owned()),
            Body::Pdf(_) | Body::Image(_) => None,
        };
        Some((shown.name.clone(), shown.part.clone(), text))
    }

    /// The editor in the popover, when it shows a note.
    #[cfg(test)]
    pub(crate) fn preview_editor_for_test(&self) -> Option<Entity<Editor>> {
        self.preview_editor().cloned()
    }

    /// Makes the read of a note from disk take `delay` on the background thread.
    #[cfg(test)]
    pub(crate) fn preview_read_delay_for_test(&mut self, delay: Duration) {
        self.preview.read_delay = delay;
    }
}

/// What is about to be shown: the link, where the pointer was, the note it leads to.
struct Opening {
    key: Key,
    at: Point<Pixels>,
    path: VaultPath,
}
