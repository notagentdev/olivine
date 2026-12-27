//! Toolbar, sidebar and find bar (`docs/contracts.md`, "Stage 16", `chrome.rs`).

use gpui::{
    AnyElement, Context, Div, FocusHandle, ImageSource, KeyDownEvent, MouseButton, ObjectFit, Pixels, Point,
    ScrollStrategy, Stateful, UniformListScrollHandle, Window, anchored, deferred, div, img, prelude::*, px,
    uniform_list,
};
use olivin_core::VaultPath;
use olivin_pdf::{
    layout::{Spread, Zoom},
    links::Fragment,
    model::{Destination, LinkTarget},
    text::{SearchOptions, current_outline},
};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_S, icon, icon_button, theme, tooltip};

use crate::{PdfEvent, PdfView, surface};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
enum Tab {
    #[default]
    Thumbnails,
    Outline,
    Annotations,
}

#[derive(Default)]
pub struct State {
    sidebar: bool,
    tab: Tab,
    kind: Option<String>,
    thumbnails: UniformListScrollHandle,
    outline: gpui::ScrollHandle,
    annotations: gpui::ScrollHandle,
    shown_page: Option<usize>,
    display: bool,
    copy: Option<(Point<Pixels>, Fragment, String, &'static str)>,
    page: Field,
    query: Field,
    finding: bool,
    options: SearchOptions,
    searched_pages: usize,
}

#[derive(Default)]
struct Field {
    focus: Option<FocusHandle>,
    value: String,
}

impl Field {
    fn handle(&mut self, cx: &mut Context<PdfView>) -> FocusHandle {
        self.focus.get_or_insert_with(|| cx.focus_handle()).clone()
    }

    fn focused(&self, window: &Window) -> bool {
        self.focus.as_ref().is_some_and(|handle| handle.is_focused(window))
    }
}

impl State {
    /// Drops the popup of a copied link, which a right click of an edit row replaces.
    pub(crate) fn clear_copy(&mut self) {
        self.copy = None;
    }

    /// The sidebar, its tab and its scroll places, for the reader that shows the file again after a change.
    pub(crate) fn take_over(&mut self, old: &State) {
        self.sidebar = old.sidebar;
        self.tab = old.tab;
        self.kind.clone_from(&old.kind);
        self.thumbnails = old.thumbnails.clone();
        self.outline = old.outline.clone();
        self.annotations = old.annotations.clone();
        self.shown_page = old.shown_page;
    }

    /// Closes the display menu, after a row of it opened a dialog.
    pub(crate) fn hide_display(&mut self) {
        self.display = false;
    }
}

pub fn show_outline(view: &mut PdfView, _: &mut Window, cx: &mut Context<PdfView>) {
    // An empty outline is shown where an entry can be added to it.
    if !view.options.embedded && (view.options.can_change || !view.session.outline().is_empty()) {
        view.chrome.sidebar = true;
        view.chrome.tab = Tab::Outline;
        cx.notify();
    }
}

pub fn show_thumbnails(view: &mut PdfView, _: &mut Window, cx: &mut Context<PdfView>) {
    if !view.options.embedded {
        view.chrome.sidebar = true;
        view.chrome.tab = Tab::Thumbnails;
        view.chrome.shown_page = None;
        cx.notify();
    }
}

pub fn close_sidebar(view: &mut PdfView, _: &mut Window, cx: &mut Context<PdfView>) {
    view.chrome.sidebar = false;
    view.chrome.copy = None;
    cx.notify();
}

pub fn fit_height(view: &mut PdfView, _: &mut Window, cx: &mut Context<PdfView>) {
    surface::set_zoom(view, Zoom::FitHeight, cx);
}

pub fn focus_page_field(view: &mut PdfView, window: &mut Window, cx: &mut Context<PdfView>) {
    view.chrome.page.value.clear();
    window.focus(&view.chrome.page.handle(cx));
    cx.notify();
}

fn find(view: &mut PdfView, cx: &mut Context<PdfView>) {
    view.chrome.searched_pages = view.session.pages().len();
    view.find.search(view.session.texts(), &view.chrome.query.value, view.chrome.options);
    if !view.find.is_empty() {
        surface::reveal_match(view, cx);
    }
    cx.notify();
}

fn step(view: &mut PdfView, backwards: bool, cx: &mut Context<PdfView>) {
    if view.find.step(backwards).is_some() {
        surface::reveal_match(view, cx);
        cx.notify();
    }
}

fn open_find(view: &mut PdfView, window: &mut Window, cx: &mut Context<PdfView>) {
    if !view.chrome.finding {
        view.chrome.finding = true;
        view.find.highlight_all = view.options.highlight_all;
        find(view, cx);
    }
    window.focus(&view.chrome.query.handle(cx));
    cx.notify();
}

fn close_find(view: &mut PdfView, window: &mut Window, cx: &mut Context<PdfView>) {
    view.chrome.finding = false;
    view.find.close();
    window.focus(&view.focus);
    cx.notify();
}

pub fn key_down(view: &mut PdfView, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<PdfView>) {
    let key = &event.keystroke;
    match key.key.as_str() {
        "f" if key.modifiers.secondary() && !key.modifiers.shift => open_find(view, window, cx),
        "escape" if view.chrome.display || view.chrome.copy.is_some() => {
            view.chrome.display = false;
            view.chrome.copy = None;
        }
        "escape" if view.chrome.page.focused(window) => window.focus(&view.focus),
        "enter" if view.chrome.page.focused(window) => {
            if let Ok(number) = view.chrome.page.value.parse::<usize>()
                && (1..=view.session.pages().len()).contains(&number)
            {
                surface::go_to_page(view, number - 1, cx);
            }
            window.focus(&view.focus);
        }
        "escape" if view.chrome.finding => close_find(view, window, cx),
        "enter" if view.chrome.finding => step(view, key.modifiers.shift, cx),
        _ => return,
    }
    cx.stop_propagation();
    cx.notify();
}

fn edit(view: &mut PdfView, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<PdfView>) {
    let page = view.chrome.page.focused(window);
    let value = if page { &mut view.chrome.page.value } else { &mut view.chrome.query.value };
    let key = &event.keystroke;
    let text = match key.key.as_str() {
        "backspace" => {
            value.pop();
            None
        }
        "v" if key.modifiers.secondary() => cx.read_from_clipboard().and_then(|item| item.text()),
        _ if key.modifiers.secondary() => return,
        _ => {
            let Some(text) = key.key_char.as_ref().filter(|s| !s.chars().any(char::is_control)) else {
                return;
            };
            Some(text.clone())
        }
    };
    if let Some(text) = text {
        value.extend(text.chars().filter(|c| !c.is_control() && (!page || c.is_ascii_digit())));
    }
    if !page {
        find(view, cx);
    }
    cx.stop_propagation();
    cx.notify();
}

fn field(
    field: &mut Field,
    page: bool,
    placeholder: String,
    window: &Window,
    cx: &mut Context<PdfView>,
) -> Stateful<Div> {
    let handle = field.handle(cx);
    let focused = handle.is_focused(window);
    let id = if page { "page-field" } else { "query" };
    let t = theme(cx);
    let empty = field.value.is_empty() || (page && !focused);
    div()
        .id(id)
        .debug_selector(|| id.into())
        .track_focus(&handle)
        .cursor_text()
        .flex()
        .items_center()
        .w(px(if page { 48. } else { 240. }))
        .h(px(26.))
        .rounded(RADIUS_S)
        .px(px(8.))
        .bg(t.control)
        .border_1()
        .border_color(if focused { t.accent } else { t.border })
        .overflow_hidden()
        .text_color(if empty && !page { t.text_faint } else { t.text })
        .whitespace_nowrap()
        .when(!empty && focused, |d| d.justify_end())
        .child(div().flex_none().min_w_full().child(if empty { placeholder } else { field.value.clone() }))
        .when(focused, |d| d.child(div().flex_none().w(px(1.)).h(px(16.)).bg(t.accent)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _, window, cx| {
                window.prevent_default();
                if page {
                    focus_page_field(view, window, cx);
                } else {
                    open_find(view, window, cx);
                }
            }),
        )
        .on_key_down(cx.listener(edit))
}

fn bar(cx: &Context<PdfView>) -> Div {
    let t = theme(cx);
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(8.))
        .h(px(36.))
        .w_full()
        .bg(t.background)
        .border_b_1()
        .border_color(t.border)
        .text_size(FONT_UI_SMALL)
        .text_color(t.text_muted)
}

fn button(
    label: &'static str,
    name: IconName,
    cx: &Context<PdfView>,
    action: impl Fn(&mut PdfView, &mut Window, &mut Context<PdfView>) + 'static,
) -> Stateful<Div> {
    icon_button(label, name, cx)
        .debug_selector(|| label.into())
        .tooltip(tooltip(label))
        .cursor_pointer()
        .on_click(cx.listener(move |v, _, w, cx| action(v, w, cx)))
}

fn menu(cx: &Context<PdfView>) -> Div {
    let t = theme(cx);
    div()
        .occlude()
        .bg(t.surface)
        .border_1()
        .border_color(t.border)
        .rounded(RADIUS_S)
        .p(px(4.))
        .shadow_md()
        .text_size(FONT_UI_SMALL)
        .text_color(t.text)
        .on_mouse_down_out(cx.listener(|v, _, _, cx| {
            v.chrome.display = false;
            v.chrome.copy = None;
            cx.notify();
        }))
}

fn row(label: &'static str, active: bool, cx: &Context<PdfView>) -> Stateful<Div> {
    let t = theme(cx);
    div()
        .id(label)
        .debug_selector(|| label.into())
        .cursor_pointer()
        .flex()
        .items_center()
        .h(px(26.))
        .px(px(8.))
        .rounded(RADIUS_S)
        .hover(|s| s.bg(t.surface_hover))
        .when(active, |d| d.text_color(t.accent_text))
        .child(label)
}

/// The display menu. `defer`: drawn after the rest; false inside the embed toolbar, which is deferred itself and
/// gpui cannot defer inside a deferred draw.
fn display(view: &PdfView, defer: bool, cx: &Context<PdfView>) -> AnyElement {
    let mut panel = menu(cx).absolute().top(px(34.)).right(px(8.)).w(px(210.));
    for (label, zoom) in [("Fit width", Zoom::FitWidth), ("Fit height", Zoom::FitHeight)] {
        panel = panel.child(row(label, view.zoom == zoom, cx).on_click(cx.listener(move |v, _, _, cx| {
            v.chrome.display = false;
            surface::set_zoom(v, zoom, cx);
            cx.notify();
        })));
    }
    for (label, spread) in [
        ("Single page", Spread::Single),
        ("Two pages, odd left", Spread::OddLeft),
        ("Two pages, even left", Spread::EvenLeft),
    ] {
        panel = panel.child(row(label, view.spread == spread, cx).on_click(cx.listener(move |v, _, _, cx| {
            v.chrome.display = false;
            surface::set_spread(v, spread, cx);
            cx.notify();
        })));
    }
    let panel = panel
        .child(row("Adapt to theme", view.options.adapt_to_theme, cx).on_click(cx.listener(|v, _, _, cx| {
            v.chrome.display = false;
            v.options.adapt_to_theme = !v.options.adapt_to_theme;
            cx.notify();
        })))
        .children(crate::edit::labels_row(view, cx));
    if defer { deferred(panel).into_any_element() } else { panel.into_any_element() }
}

pub fn toolbar(view: &mut PdfView, window: &mut Window, cx: &mut Context<PdfView>) -> AnyElement {
    let pages = view.session.pages();
    let current = surface::current_page(view).unwrap_or_default();
    let number = if pages.is_empty() { 0 } else { current + 1 };
    let count = format!("of {}", pages.len());
    let label = pages.get(current).and_then(|info| info.label.clone()).filter(|s| *s != number.to_string());
    let zoom = view.layout.as_ref().map_or_else(String::new, |layout| format!("{:.0}%", layout.scale * 100.));
    let left = div()
        .flex()
        .flex_1()
        .gap(px(4.))
        .when(!view.options.embedded, |d| {
            d.child(button("Sidebar", IconName::LayoutSidebarLeft, cx, |v, w, cx| {
                if v.chrome.sidebar {
                    close_sidebar(v, w, cx);
                } else if v.chrome.tab != Tab::Thumbnails {
                    v.chrome.sidebar = true;
                    cx.notify();
                } else {
                    show_thumbnails(v, w, cx);
                }
            }))
        })
        .child(button("Back", IconName::ArrowLeft, cx, |v, _, cx| surface::back(v, cx)))
        .child(button("Forward", IconName::ArrowRight, cx, |v, _, cx| surface::forward(v, cx)));
    let right = div()
        .flex()
        .items_center()
        .justify_end()
        .flex_1()
        .gap(px(4.))
        .child(button("Zoom out", IconName::Remove, cx, |v, _, cx| {
            if let Some(layout) = &v.layout {
                surface::set_zoom(v, layout.zoom_out(), cx);
            }
        }))
        .child(zoom)
        .child(button("Zoom in", IconName::Add, cx, |v, _, cx| {
            if let Some(layout) = &v.layout {
                surface::set_zoom(v, layout.zoom_in(), cx);
            }
        }))
        .child(button("Display", IconName::Settings, cx, |v, _, cx| {
            v.chrome.display = !v.chrome.display;
            cx.notify();
        }))
        .child(button("Search", IconName::Search, cx, open_find));
    let toolbar = bar(cx)
        .relative()
        .child(left)
        .child(field(&mut view.chrome.page, true, number.to_string(), window, cx))
        .children(label)
        .child(count)
        .child(right)
        .when(view.chrome.display, |d| d.child(display(view, !view.options.embedded, cx)));
    if view.options.embedded {
        div()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .when(!view.chrome.finding, |d| d.invisible().group_hover("pdf-reader", |s| s.visible()))
            .child(deferred(toolbar.occlude().bg(theme(cx).surface.opacity(0.9))))
            .into_any_element()
    } else {
        toolbar.into_any_element()
    }
}

/// The fragment and the alias of a copied link to a page, or to the section of an outline entry.
fn link_of(view: &PdfView, dest: &Destination, section: Option<&str>) -> (Fragment, String) {
    let page = dest.page + 1;
    let alias = section.map_or_else(|| format!("{}, page {page}", view.file), str::to_owned);
    (Fragment::from(dest), alias)
}

/// Copies such a link, for a row of a menu.
pub(crate) fn copy_link(view: &mut PdfView, dest: &Destination, section: Option<&str>, cx: &mut Context<PdfView>) {
    let (fragment, alias) = link_of(view, dest, section);
    if let Some(file) = VaultPath::new(&format!("{}.pdf", view.file)) {
        cx.emit(PdfEvent::Copy(fragment.link(&file, &alias, view.options.use_wikilinks)));
    }
    cx.notify();
}

fn target(row: Stateful<Div>, dest: Destination, section: Option<String>, cx: &Context<PdfView>) -> Stateful<Div> {
    let jump = dest.clone();
    let outline = section.is_some();
    row.cursor_pointer()
        .on_click(cx.listener(move |v, _, _, cx| {
            if outline {
                surface::go_to(v, &jump, cx);
            } else {
                surface::go_to_page(v, jump.page, cx);
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |v, e: &gpui::MouseDownEvent, _, cx| {
                // A right click of a row that changes the file opens the menu of the row instead.
                if v.options.can_change {
                    return;
                }
                let (fragment, alias) = link_of(v, &dest, section.as_deref());
                let label = if outline { "Copy section link" } else { "Copy page link" };
                v.chrome.copy = Some((e.position, fragment, alias, label));
                cx.stop_propagation();
                cx.notify();
            }),
        )
}

fn outline(view: &PdfView, current: usize, cx: &Context<PdfView>) -> AnyElement {
    let items = view.session.outline();
    let selected = current_outline(items, current);
    let mut pending: Vec<_> = items.iter().enumerate().rev().map(|(index, item)| (item, 0, vec![index])).collect();
    let mut list = div().id("outline-list").size_full().overflow_y_scroll().track_scroll(&view.chrome.outline);
    let mut i = 0usize;
    while let Some((item, depth, path)) = pending.pop() {
        pending.extend(item.children.iter().enumerate().rev().map(|(index, child)| {
            let mut path = path.clone();
            path.push(index);
            (child, depth + 1, path)
        }));
        let t = theme(cx);
        let mut line = div()
            .id(("section", i))
            .debug_selector(|| format!("section-{i}"))
            .h(px(26.))
            .pl(px(8. + 16. * depth as f32))
            .flex()
            .items_center()
            .hover(|s| s.bg(t.surface_hover))
            .when(selected.is_some_and(|s| std::ptr::eq(s, item)), |d| d.text_color(t.accent_text))
            .child(div().truncate().child(item.title.clone()));
        if let Some(LinkTarget::Internal(dest)) = &item.target {
            line = target(line, dest.clone(), Some(item.title.clone()), cx);
        }
        line = crate::edit::outline_row(view, &path, line, cx);
        list = list.child(line);
        i += 1;
    }
    div()
        .id("outline-panel")
        .relative()
        .flex_1()
        .min_h_0()
        .children(crate::edit::add_place_row(view, cx))
        .child(list)
        .child(olivin_ui::scrollbar("outline-bar", gpui::Axis::Vertical, &view.chrome.outline))
        .into_any_element()
}

fn thumbnails(view: &mut PdfView, current: usize, cx: &Context<PdfView>) -> AnyElement {
    let handle = view.chrome.thumbnails.clone();
    if view.chrome.shown_page != Some(current) {
        handle.scroll_to_item(current, ScrollStrategy::Center);
        view.chrome.shown_page = Some(current);
    }
    let entity = cx.entity();
    let list = uniform_list("thumbnails", view.session.pages().len(), move |range, _, app| {
        entity.update(app, |view, cx| {
            range
                .map(|page| {
                    let image = view.session.thumbnail(page, cx);
                    let t = theme(cx);
                    let preview =
                        div()
                            .w(px(120.))
                            .h(px(160.))
                            .bg(t.control)
                            .when(page == current, |d| d.border_2().border_color(t.accent))
                            .children(image.map(|image| {
                                img(ImageSource::Render(image)).size_full().object_fit(ObjectFit::Contain)
                            }));
                    let row = div()
                        .id(("thumb", page))
                        .debug_selector(|| format!("thumb-{page}"))
                        .flex()
                        .flex_col()
                        .items_center()
                        .h(px(188.))
                        .when(view.edit.pages.contains(&page), |d| d.bg(t.selection))
                        .text_size(FONT_UI_SMALLER)
                        .text_color(t.text_faint)
                        .child(preview)
                        .child((page + 1).to_string());
                    let row = target(row, Destination { page, left: None, top: None, zoom: None }, None, cx);
                    crate::edit::thumb(view, page, row, cx)
                })
                .collect()
        })
    })
    .track_scroll(handle)
    .size_full();
    div()
        .id("thumbnails-panel")
        .relative()
        .flex_1()
        .min_h_0()
        .child(list)
        .child(olivin_ui::scrollbar("thumbnails-bar", gpui::Axis::Vertical, &view.chrome.thumbnails))
        .into_any_element()
}

fn annotations(view: &PdfView, cx: &Context<PdfView>) -> AnyElement {
    let t = theme(cx);
    let mut list =
        div().id("annotations").flex_1().min_h_0().overflow_y_scroll().track_scroll(&view.chrome.annotations);
    let mut kinds = std::collections::BTreeSet::new();
    for page in 0..view.session.pages().len() {
        for mark in view.session.annotations(page) {
            kinds.insert(&mark.kind);
            if view.chrome.kind.as_ref().is_some_and(|kind| kind != &mark.kind) {
                continue;
            }
            let id = mark.id;
            let number = page + 1;
            let fragment = Fragment { page: Some(number), annotation: Some(id), ..Default::default() };
            let link = fragment.clone();
            list = list.child(
                div()
                    .id(("annotation", id as usize))
                    .debug_selector(|| format!("annotation-{id}"))
                    .p_2()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.surface_hover))
                    .child(format!("{} · Page {number}", mark.kind))
                    .children(mark.contents.clone().map(|text| div().text_color(t.text).child(text)))
                    .children(mark.author.clone().map(|author| div().child(author)))
                    .on_click(cx.listener(move |v, _, _, cx| v.open_fragment(fragment.clone(), cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |v, e: &gpui::MouseDownEvent, _, cx| {
                            v.chrome.copy =
                                Some((e.position, link.clone(), format!("{}, page {number}", v.file), "Copy link"));
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            );
        }
    }
    let mut filters = div().flex().flex_wrap();
    for kind in kinds {
        let active = view.chrome.kind.as_ref() == Some(kind);
        let kind = kind.clone();
        filters = filters.child(
            div()
                .id(gpui::SharedString::from(kind.clone()))
                .debug_selector(|| format!("filter-{kind}"))
                .cursor_pointer()
                .p_1()
                .hover(|s| s.bg(t.surface_hover))
                .when(active, |d| d.text_color(t.accent_text))
                .child(kind.clone())
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.chrome.kind = (!active).then(|| kind.clone());
                    cx.notify();
                })),
        );
    }
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(filters)
        .child(list)
        .child(olivin_ui::scrollbar("annotations-bar", gpui::Axis::Vertical, &view.chrome.annotations))
        .into_any_element()
}

pub fn sidebar(view: &mut PdfView, _: &mut Window, cx: &mut Context<PdfView>) -> Option<AnyElement> {
    if !view.chrome.sidebar || view.options.embedded {
        return None;
    }
    let current = surface::current_page(view).unwrap_or_default();
    let list = match view.chrome.tab {
        _ if view.session.pages().is_empty() => div().flex_1().into_any_element(),
        Tab::Outline => outline(view, current, cx),
        Tab::Thumbnails => thumbnails(view, current, cx),
        Tab::Annotations => annotations(view, cx),
    };
    let t = theme(cx);
    let tabs = div()
        .flex()
        .flex_wrap()
        .flex_none()
        .justify_center()
        .py(px(4.))
        .child(
            row("Thumbnails", false, cx)
                .when(view.chrome.tab == Tab::Thumbnails, |d| d.text_color(t.text))
                .on_click(cx.listener(|v, _, w, cx| show_thumbnails(v, w, cx))),
        )
        .child(
            row("Outline", false, cx)
                .when(view.chrome.tab == Tab::Outline, |d| d.text_color(t.text))
                .on_click(cx.listener(|v, _, w, cx| show_outline(v, w, cx))),
        )
        .child(
            row("Annotations", false, cx).when(view.chrome.tab == Tab::Annotations, |d| d.text_color(t.text)).on_click(
                cx.listener(|v, _, _, cx| {
                    v.chrome.tab = Tab::Annotations;
                    cx.notify();
                }),
            ),
        );
    let panel = div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(200.))
        .bg(t.surface)
        .border_r_1()
        .border_color(t.border)
        .text_size(FONT_UI_SMALL)
        .text_color(t.text_muted)
        .child(tabs)
        .child(list)
        .children(crate::edit::page_menu_panel(view, cx))
        .children(crate::edit::outline_menu_panel(view, cx));
    Some(
        panel
            .when_some(view.chrome.copy.as_ref(), |d, (position, _, _, label)| {
                let popup = menu(cx).child(row(label, false, cx).on_click(cx.listener(|v, _, _, cx| {
                    if let Some((_, fragment, alias, _)) = v.chrome.copy.take()
                        && let Some(file) = VaultPath::new(&format!("{}.pdf", v.file))
                    {
                        cx.emit(PdfEvent::Copy(fragment.link(&file, &alias, v.options.use_wikilinks)));
                    }
                    cx.notify();
                })));
                d.child(deferred(anchored().position(*position).snap_to_window().child(popup)))
            })
            .into_any_element(),
    )
}

pub fn find_bar(view: &mut PdfView, window: &mut Window, cx: &mut Context<PdfView>) -> Option<AnyElement> {
    if !view.chrome.finding {
        return None;
    }
    if view.chrome.searched_pages != view.session.pages().len() {
        find(view, cx);
    }
    let count = if view.find.is_empty() {
        "0 of 0".into()
    } else {
        format!("{} of {}", view.find.index() + 1, view.find.len())
    };
    let mut line = bar(cx)
        .when(view.options.embedded, |d| d.mt(px(36.)))
        .child(field(&mut view.chrome.query, false, "Find in document".into(), window, cx))
        .child(button("Previous", IconName::ArrowUp, cx, |v, _, cx| step(v, true, cx)))
        .child(button("Next", IconName::ArrowDown, cx, |v, _, cx| step(v, false, cx)))
        .child(count);
    let options = view.chrome.options;
    for (label, name, active) in [
        ("Match case", IconName::CaseSensitive, options.case_sensitive),
        ("Highlight all", IconName::Eye, view.find.highlight_all),
        ("Match accents", IconName::Globe, options.accent_sensitive),
        ("Whole words", IconName::WholeWord, options.whole_words),
    ] {
        let control = if active {
            div()
                .id(label)
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(RADIUS_S)
                .hover(|s| s.bg(theme(cx).surface_hover))
                .child(icon(name).text_color(theme(cx).accent_text))
        } else {
            icon_button(label, name, cx)
        };
        line = line.child(control.cursor_pointer().tooltip(tooltip(label)).debug_selector(|| label.into()).on_click(
            cx.listener(move |v, _, w, cx| {
                w.focus(&v.chrome.query.handle(cx));
                let options = &mut v.chrome.options;
                match name {
                    IconName::CaseSensitive => options.case_sensitive = !active,
                    IconName::Globe => options.accent_sensitive = !active,
                    IconName::WholeWord => options.whole_words = !active,
                    _ => {
                        v.find.highlight_all = !active;
                        cx.notify();
                        return;
                    }
                }
                find(v, cx);
            }),
        ));
    }
    Some(line.child(button("Close find", IconName::Close, cx, close_find)).into_any_element())
}

#[cfg(test)]
#[path = "chrome_tests.rs"]
mod chrome_tests;
