//! Scrolling pages. Layout coordinates grow down; page points grow up from the crop box.

use std::time::Duration;

use gpui::{
    AnyElement, Bounds, BoxShadow, Context, Div, Hsla, ImageSource, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, ObjectFit, Pixels, Rgba, ScrollWheelEvent, Task, Window, anchored, canvas, deferred, div, img,
    point, prelude::*, px, rgb,
};
use olivin_core::{Rect, VaultPath, Vec2};
use olivin_pdf::layout::{Layout, Position, Spread, Zoom};
use olivin_pdf::links::{CopyText, Fragment};
use olivin_pdf::model::{Destination, LinkTarget, PdfRect};
use olivin_pdf::text::Selection;
use olivin_ui::{FONT_UI_SMALL, RADIUS_M, Theme, theme, to_vec2, tooltip};

use crate::{PdfEvent, PdfView, session};

/// The open menu of a page. What it holds ends with it.
pub(crate) struct Menu {
    /// Where it was opened, in the window.
    at: gpui::Point<Pixels>,
    /// The annotation and the link of the page under it, when it was opened over one.
    pub(crate) annotation: Option<u32>,
    pub(crate) link: Option<u32>,
    /// The comment of the annotation while it is typed.
    pub(crate) comment: Option<crate::edit::Input>,
}

#[derive(Default)]
pub struct State {
    bounds: Bounds<Pixels>,
    highlights: std::collections::HashMap<usize, Vec<usize>>,
    #[cfg(test)]
    computed: std::cell::RefCell<std::collections::BTreeSet<usize>>,
    drag: Option<(usize, (f32, f32))>,
    drawing: bool,
    region: Option<(usize, PdfRect)>,
    selection: Vec<(usize, Selection)>,
    pub(crate) menu: Option<Menu>,
    target: Option<Fragment>,
    restore: Option<Position>,
    settled: Option<Task<()>>,
    password: String,
    /// Space around a cropped selection embed, in pixels (default 12).
    pub crop_margin: Option<f32>,
}

impl State {
    /// Closes the menu of a page, once a row of it was taken.
    pub(crate) fn close_menu(&mut self) {
        self.menu = None;
    }

    pub(crate) fn index_highlights(&mut self, highlights: &[crate::Highlight]) {
        self.highlights.clear();
        for (index, highlight) in highlights.iter().enumerate() {
            if let Some(page) = highlight.fragment.page.and_then(|n| n.checked_sub(1)) {
                self.highlights.entry(page).or_default().push(index);
            }
        }
    }

    fn viewport(&self) -> Vec2 {
        Vec2::new(self.bounds.size.width.into(), self.bounds.size.height.into())
    }
}

pub fn current_page(view: &PdfView) -> Option<usize> {
    view.layout.as_ref()?.page_at(view.scroll)
}

fn position(view: &PdfView) -> Position {
    Position { page: current_page(view).unwrap_or_default(), zoom: view.zoom, scroll: view.scroll }
}

fn scroll(view: &mut PdfView, to: Vec2, cx: &mut Context<PdfView>) {
    let Some(layout) = &view.layout else { return };
    view.scroll = layout.clamp_scroll(to);
    view.surface.menu = None;
    let timer = cx.background_executor().timer(Duration::from_millis(150));
    view.surface.settled = Some(cx.spawn(async move |this, cx| {
        timer.await;
        let _ = this.update(cx, |view, cx| cx.emit(PdfEvent::PositionChanged(position(view))));
    }));
    cx.notify();
}

fn rebuild(view: &mut PdfView, zoom: Zoom) {
    view.zoom = zoom;
    view.layout = Some(Layout::new(view.session.pages(), view.surface.viewport(), view.spread, zoom));
}

fn zoom_at(view: &mut PdfView, zoom: Zoom, anchor: Vec2, cx: &mut Context<PdfView>) {
    let Some(layout) = &view.layout else { return };
    let point = view.scroll + anchor;
    let Some(page) = layout
        .visible_pages(view.scroll)
        .find(|&p| layout.page(p).is_some_and(|r| r.contains(point)))
        .or_else(|| current_page(view))
    else {
        return;
    };
    let Some(old) = layout.page(page) else { return };
    let offset = (point - old.min) / layout.scale;
    rebuild(view, zoom);
    if let Some(layout) = &view.layout
        && let Some(new) = layout.page(page)
    {
        scroll(view, new.min + offset * layout.scale - anchor, cx);
    }
}

pub fn set_zoom(view: &mut PdfView, zoom: Zoom, cx: &mut Context<PdfView>) {
    zoom_at(view, zoom, view.surface.viewport() / 2., cx);
}

pub fn set_spread(view: &mut PdfView, spread: Spread, cx: &mut Context<PdfView>) {
    view.spread = spread;
    set_zoom(view, view.zoom, cx);
}

pub fn set_position(view: &mut PdfView, position: Position, cx: &mut Context<PdfView>) {
    if view.layout.is_none() || view.surface.viewport() == Vec2::ZERO {
        view.surface.restore = Some(position);
        return;
    }
    rebuild(view, position.zoom);
    // A changed viewport can put the saved pixel offset on a different page at fit zoom.
    let mut to = position.scroll;
    if let Some(layout) = &view.layout
        && !layout.visible_pages(layout.clamp_scroll(to)).any(|page| page == position.page)
        && let Some(start) = layout.scroll_to_page(position.page)
    {
        to = start;
    }
    scroll(view, to, cx);
}

pub fn back(view: &mut PdfView, cx: &mut Context<PdfView>) {
    if let Some(previous) = view.history.back(position(view)) {
        set_position(view, previous, cx);
    }
}

pub fn forward(view: &mut PdfView, cx: &mut Context<PdfView>) {
    if let Some(next) = view.history.forward(position(view)) {
        set_position(view, next, cx);
    }
}

pub fn go_to_page(view: &mut PdfView, page: usize, cx: &mut Context<PdfView>) {
    go_to(view, &Destination { page, left: None, top: None, zoom: None }, cx);
}

pub fn go_to(view: &mut PdfView, target: &Destination, cx: &mut Context<PdfView>) {
    if view.layout.as_ref().and_then(|l| l.page(target.page)).is_none() {
        return;
    }
    view.history.record(position(view));
    view.surface.target = None;
    view.surface.region = None;
    view.surface.selection.clear();
    let zoom = view.zoom.for_destination(target);
    if zoom != view.zoom {
        rebuild(view, zoom);
    }
    if let Some(to) = view.layout.as_ref().and_then(|l| l.scroll_to_destination(target)) {
        scroll(view, to, cx);
    }
}

fn passage(view: &PdfView, page: usize, fragment: &Fragment) -> Vec<PdfRect> {
    if fragment.page != Some(page + 1) {
        return Vec::new();
    }
    if let Some(selection) = fragment.selection {
        return view.session.text(page).map(|t| t.rects(selection)).unwrap_or_default();
    }
    if let Some(id) = fragment.annotation
        && let Some(annotation) = view.session.annotations(page).iter().find(|a| a.id == id)
    {
        return if annotation.quads.is_empty() { vec![annotation.rect] } else { annotation.quads.clone() };
    }
    if let Some(raw) = fragment.rect
        && let Some(space) = view.session.page_space(page)
        && let Some(info) = view.session.pages().get(page)
    {
        let r = space.display(raw);
        let rect = PdfRect { x0: r.x0.max(0.), y0: r.y0.max(0.), x1: r.x1.min(info.width), y1: r.y1.min(info.height) };
        if rect.x1 > rect.x0 && rect.y1 > rect.y0 {
            return vec![rect];
        }
    }
    Vec::new()
}

fn local(r: PdfRect, height: f32, scale: f32) -> Rect {
    Rect::new(Vec2::new(r.x0 * scale, height - r.y1 * scale), Vec2::new(r.x1 * scale, height - r.y0 * scale))
}

fn reveal(view: &mut PdfView, page: usize, rect: PdfRect, cx: &mut Context<PdfView>) {
    if let Some(layout) = &view.layout
        && let Some(bounds) = layout.page(page)
    {
        let top = bounds.min + local(rect, bounds.height(), layout.scale).min;
        scroll(view, top - view.surface.viewport() * 0.2, cx);
    }
}

pub fn reveal_match(view: &mut PdfView, cx: &mut Context<PdfView>) {
    if let Some((page, found)) = view.find.current()
        && let Some(rect) = found.rects.first()
    {
        reveal(view, *page, *rect, cx);
    }
}

pub fn show_pending(view: &mut PdfView, cx: &mut Context<PdfView>) {
    if view.layout.is_none() || view.surface.viewport() == Vec2::ZERO {
        return;
    }
    if let Some(position) = view.surface.restore.take() {
        set_position(view, position, cx);
    }
    let Some(fragment) = view.pending.take() else { return };
    let Some(mut dest) = fragment.destination() else { return };
    // A point in a remote PDF travels as a zero-area rectangle in PDF coordinates.
    // Wait for this file's transform. It can differ from the link's source file.
    if let Some([x, y, right, bottom]) = fragment.rect
        && x == right
        && y == bottom
        && fragment.offset.is_none()
        && let Some(space) = view.session.page_space(dest.page)
    {
        let point = space.display([x, y, x, y]);
        dest.left = Some(point.x0);
        dest.top = Some(point.y0);
    }
    go_to(view, &dest, cx);
    if let Some(&rect) = passage(view, dest.page, &fragment).first()
        && fragment.offset.is_none()
    {
        if view.options.embedded && fragment.rect.is_some() && fragment.selection.is_none() {
            let viewport = view.surface.viewport();
            let scale = (viewport.x / (rect.x1 - rect.x0)).min(viewport.y / (rect.y1 - rect.y0));
            let scale = scale.clamp(Layout::MIN_SCALE, Layout::MAX_SCALE);
            rebuild(view, Zoom::Scale(scale));
            if let Some(bounds) = view.layout.as_ref().and_then(|l| l.page(dest.page)) {
                scroll(view, bounds.min + local(rect, bounds.height(), scale).center() - viewport / 2., cx);
            }
        } else {
            reveal(view, dest.page, rect, cx);
        }
    }
    view.surface.target = Some(fragment);
}

fn wheel(view: &mut PdfView, event: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<PdfView>) {
    let Some(layout) = &view.layout else { return };
    let delta = to_vec2(event.delta.pixel_delta(px(20.)));
    if event.modifiers.secondary() {
        let zoom = Zoom::Scale((layout.scale * (delta.y * 0.0025).exp()).clamp(Layout::MIN_SCALE, Layout::MAX_SCALE));
        zoom_at(view, zoom, to_vec2(event.position - view.surface.bounds.origin), cx);
    } else {
        scroll(view, view.scroll - delta, cx);
    }
    cx.stop_propagation();
}

fn unlock(view: &mut PdfView, cx: &mut Context<PdfView>) {
    let password = std::mem::take(&mut view.surface.password);
    session::unlock(view, password, cx);
    cx.notify();
}

pub fn key_down(view: &mut PdfView, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<PdfView>) {
    if crate::edit::key_down(view, event, cx) {
        cx.stop_propagation();
        return;
    }
    if !view.focus.is_focused(window) {
        return;
    }
    let stroke = &event.keystroke;
    let key = stroke.key.as_str();
    if view.session.needs_password() {
        match key {
            "enter" => unlock(view, cx),
            "backspace" => {
                view.surface.password.pop();
            }
            "v" if stroke.modifiers.secondary() => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    view.surface.password.push_str(&text);
                }
            }
            _ => {
                let Some(text) = &stroke.key_char else { return };
                view.surface.password.push_str(text);
            }
        }
        cx.notify();
    } else if let Some(layout) = &view.layout {
        if stroke.modifiers.secondary() {
            let zoom = match key {
                "=" | "+" => layout.zoom_in(),
                "-" => layout.zoom_out(),
                "0" => Zoom::FitWidth,
                _ => return,
            };
            set_zoom(view, zoom, cx);
        } else if !stroke.modifiers.modified() {
            let height = view.surface.viewport().y;
            let to = match key {
                "left" => view.scroll - Vec2::new(40., 0.),
                "right" => view.scroll + Vec2::new(40., 0.),
                "up" => view.scroll - Vec2::new(0., 40.),
                "down" => view.scroll + Vec2::new(0., 40.),
                "pageup" => view.scroll - Vec2::new(0., height),
                "pagedown" => view.scroll + Vec2::new(0., height),
                "home" => Vec2::ZERO,
                "end" => Vec2::new(view.scroll.x, layout.size.y),
                "escape" if view.surface.menu.is_some() => view.scroll,
                _ => return,
            };
            scroll(view, to, cx);
        } else {
            return;
        }
    } else {
        return;
    }
    cx.stop_propagation();
}

fn hit(view: &PdfView, at: gpui::Point<Pixels>) -> Option<(usize, (f32, f32))> {
    let layout = view.layout.as_ref()?;
    let point = to_vec2(at - view.surface.bounds.origin) + view.scroll;
    layout.visible_pages(view.scroll).find_map(|page| {
        let r = layout.page(page)?;
        r.contains(point).then_some((page, ((point.x - r.min.x) / layout.scale, (r.max.y - point.y) / layout.scale)))
    })
}

/// The screen point of a point of a page, in the display space of the page (x from the left, y from the top).
#[cfg(test)]
pub(crate) fn point_at(view: &PdfView, page: usize, at: Vec2) -> Option<gpui::Point<Pixels>> {
    let layout = view.layout.as_ref()?;
    let bounds = layout.page(page)?;
    Some(view.surface.bounds.origin + olivin_ui::to_point(bounds.min + at * layout.scale - view.scroll))
}

fn press(view: &mut PdfView, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<PdfView>) {
    window.focus(&view.focus);
    if event.button == MouseButton::Right {
        let (annotation, link) = match (view.options.can_change, hit(view, event.position)) {
            (true, Some((page, point))) => crate::edit::under(view, page, point),
            _ => (None, None),
        };
        view.surface.menu = (annotation.is_some()
            || link.is_some()
            || view.surface.region.is_some()
            || !view.surface.selection.is_empty())
        .then(|| Menu { at: event.position, annotation, link, comment: None });
    } else {
        view.surface.menu = None;
        view.surface.selection.clear();
        view.surface.region = None;
        view.surface.drawing = event.modifiers.alt;
        view.surface.drag = hit(view, event.position);
        crate::edit::dismiss_menus(view);
    }
    cx.notify();
}

fn drag(view: &mut PdfView, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<PdfView>) {
    if let Some((page, from)) = view.surface.drag
        && event.pressed_button == Some(MouseButton::Left)
        && let Some((to_page, to)) = hit(view, event.position)
    {
        if view.surface.drawing {
            if page == to_page {
                let rect =
                    PdfRect { x0: from.0.min(to.0), y0: from.1.min(to.1), x1: from.0.max(to.0), y1: from.1.max(to.1) };
                view.surface.region = (rect.x1 - rect.x0 >= 1. && rect.y1 - rect.y0 >= 1.).then_some((page, rect));
                cx.notify();
            }
            return;
        }
        let Some(a) = view.session.text(page).and_then(|t| t.hit(from)) else { return };
        let Some(b) = view.session.text(to_page).and_then(|t| t.hit(to)) else { return };
        let (first, [i, j, _, _]) = (page, a).min((to_page, b));
        let (last, [_, _, k, l]) = (page, a).max((to_page, b));
        view.surface.selection = (first..=last)
            .filter_map(|p| {
                let [a, b, c, d] = view.session.text(p)?.full_selection()?;
                let (start, offset) = if p == first { (i, j) } else { (a, b) };
                let (end, limit) = if p == last { (k, l) } else { (c, d) };
                Some((p, [start, offset, end, limit]))
            })
            .collect();
        cx.notify();
    }
}

/// The values of the copy rows of the selection.
fn copy_rows(view: &PdfView) -> Option<Vec<(&'static str, String)>> {
    let file = VaultPath::new(&format!("{}.pdf", view.file))?;
    let mut texts = Vec::new();
    let mut quotes = Vec::new();
    let mut links = Vec::new();
    for &(page, selection) in &view.surface.selection {
        let text = view.session.text(page)?.copy(selection)?;
        let fragment = Fragment { page: Some(page + 1), selection: Some(selection), ..Fragment::default() };
        let copy = CopyText {
            file: &file,
            fragment: &fragment,
            text: &text,
            page_label: view.session.pages().get(page)?.label.as_deref(),
            use_wikilinks: view.options.use_wikilinks,
        };
        quotes.push(copy.quote());
        links.push(copy.link());
        texts.push(text);
    }
    Some(if let Some((page, rect)) = view.surface.region {
        let fragment = Fragment {
            page: Some(page + 1),
            rect: Some(view.session.page_space(page)?.pdf(rect)),
            ..Default::default()
        };
        let alias = format!("{}, page {}", view.file, page + 1);
        vec![
            ("Copy link", fragment.link(&file, &alias, view.options.use_wikilinks)),
            ("Copy embed", fragment.embed(&file, view.options.use_wikilinks)),
        ]
    } else {
        vec![
            ("Copy", texts.join("\n")),
            ("Copy as quote", quotes.join("\n\n")),
            ("Copy link to selection", links.join(" ")),
        ]
    })
}

fn context_menu(view: &PdfView, window: &Window, cx: &Context<PdfView>) -> Option<AnyElement> {
    let open = view.surface.menu.as_ref()?;
    let theme = theme(cx);
    let hover = theme.surface_hover;
    let mut menu = div()
        .id("pdf-menu")
        .debug_selector(|| "pdf-menu".into())
        .w(px(190.))
        .max_h(window.viewport_size().height - px(8.))
        .overflow_y_scroll()
        .p(px(6.))
        .occlude()
        .bg(theme.surface)
        .border_1()
        .border_color(theme.border)
        .rounded(RADIUS_M)
        .text_size(FONT_UI_SMALL)
        .text_color(theme.text)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    let selected = view.surface.region.is_some() || !view.surface.selection.is_empty();
    for (label, value) in selected.then(|| copy_rows(view)).flatten().into_iter().flatten() {
        menu = menu.child(
            div()
                .id(label)
                .debug_selector(|| label.into())
                .h(px(28.))
                .flex_none()
                .flex()
                .items_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(label)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.surface.menu = None;
                    cx.emit(PdfEvent::Copy(value.clone()));
                    cx.notify();
                })),
        );
    }
    if view.options.can_change {
        let areas: Vec<_> = view
            .surface
            .selection
            .iter()
            .filter_map(|&(page, selection)| {
                let quads = view.session.text(page)?.rects(selection);
                (!quads.is_empty()).then_some((page, quads))
            })
            .collect();
        if !areas.is_empty() {
            menu = crate::edit::markup(view, menu, &areas, cx);
            menu = crate::edit::paste_link(menu, &areas, cx);
        }
        if let Some(annotation) = open.annotation {
            menu = crate::edit::annotation_menu(view, menu, annotation, cx);
        }
        if let Some(link) = open.link {
            menu = crate::edit::link_menu(view, menu, link, selected, cx);
        }
    }
    Some(deferred(anchored().position(open.at).snap_to_window().child(menu)).into_any_element())
}

fn follow(view: &mut PdfView, target: &LinkTarget, cx: &mut Context<PdfView>) {
    if view.surface.region.is_some() || !view.surface.selection.is_empty() {
        return;
    }
    match target {
        LinkTarget::Internal(dest) => go_to(view, dest, cx),
        LinkTarget::Uri(uri)
            if uri.split_once(':').is_some_and(|(scheme, _)| {
                ["http", "https", "mailto"].iter().any(|s| s.eq_ignore_ascii_case(scheme))
            }) =>
        {
            cx.emit(PdfEvent::OpenExternal(uri.clone()))
        }
        // Another file of the vault: the app resolves it, and goes to the page it names.
        LinkTarget::File { path, page, at } => {
            let target = match (page, at) {
                (Some(page), Some((x, y))) => format!("{path}#page={}&rect={x},{y},{x},{y}", page.saturating_add(1)),
                (Some(page), None) => format!("{path}#page={}", page.saturating_add(1)),
                (None, _) => path.clone(),
            };
            cx.emit(PdfEvent::OpenLink { target, new_tab: false });
        }
        _ => {}
    }
}

fn area(rect: Rect) -> Div {
    div().absolute().left(px(rect.min.x)).top(px(rect.min.y)).w(px(rect.width())).h(px(rect.height()))
}

fn page_element(view: &PdfView, page: usize, bounds: Rect, scale: f32, cx: &Context<PdfView>) -> Div {
    let theme = theme(cx);
    let accent = theme.accent;
    let mut element = area(Rect::from_origin_size(bounds.min - view.scroll, bounds.size()))
        .bg(rgb(0xffffff))
        .overflow_hidden()
        .shadow(vec![BoxShadow {
            color: theme.shadow,
            offset: point(px(0.), px(2.)),
            blur_radius: px(6.),
            spread_radius: px(0.),
        }]);
    if let Some(image) = view.session.image(page) {
        element = element.child(img(ImageSource::Render(image)).size_full().object_fit(ObjectFit::Fill));
    }
    let rect = |r| local(r, bounds.height(), scale);
    let mark = |r, color: Hsla| area(rect(r)).bg(color);
    for found in view.find.highlights(page) {
        let current = view.find.current().is_some_and(|(_, m)| std::ptr::eq(m, found));
        let color = if current { accent.opacity(0.4) } else { theme.highlight };
        element = element.children(found.rects.iter().map(|&r| mark(r, color)));
    }
    if let Some(fragment) = &view.surface.target
        && !(view.options.embedded && fragment.rect.is_some())
    {
        let color = target_color(view, fragment, theme);
        element = element.children(passage(view, page, fragment).into_iter().map(|r| mark(r, color)));
    }
    if let Ok(index) = view.surface.selection.binary_search_by_key(&page, |&(p, _)| p)
        && let Some(&(_, selection)) = view.surface.selection.get(index)
        && let Some(text) = view.session.text(page)
    {
        element = element.children(text.rects(selection).into_iter().map(|r| mark(r, theme.selection)));
    }
    let mut id = 0usize;
    for &index in view.surface.highlights.get(&page).into_iter().flatten() {
        let Some(highlight) = view.highlights.get(index) else { continue };
        #[cfg(test)]
        view.surface.computed.borrow_mut().insert(page);
        let [r, g, b] = highlight.color;
        for box_ in passage(view, page, &highlight.fragment) {
            let source = highlight.source.clone();
            element = element.child(
                mark(box_, Rgba { r, g, b, a: 0.35 }.into())
                    .id(("pdf-note", id))
                    .tooltip(tooltip(source.clone()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                            if event.click_count == 2 {
                                cx.emit(PdfEvent::OpenLink {
                                    target: source.clone(),
                                    new_tab: event.modifiers.secondary(),
                                });
                                cx.stop_propagation();
                            }
                        }),
                    ),
            );
            id += 1;
        }
    }
    for (i, link) in view.session.links(page).iter().enumerate() {
        let target = link.target.clone();
        let label = match &target {
            LinkTarget::Internal(dest) => format!("Page {}", dest.page.saturating_add(1)),
            LinkTarget::File { path, page, .. } => match page {
                Some(page) => format!("{path}, page {}", page.saturating_add(1)),
                None => path.clone(),
            },
            LinkTarget::Named(s) | LinkTarget::Uri(s) | LinkTarget::Unsupported(s) => s.clone(),
        };
        element = element.child(
            area(rect(link.rect))
                .id(("pdf-link", i))
                .cursor_pointer()
                .tooltip(tooltip(label))
                .hover(move |s| s.border_b_1().border_color(accent))
                .on_click(cx.listener(move |view, _, _, cx| follow(view, &target, cx))),
        );
    }
    if let Some((index, r)) = view.surface.region
        && index == page
    {
        element = element.child(mark(r, theme.selection).border_1().border_color(accent));
        for (i, (x, y, opposite)) in [
            (r.x0, r.y0, (r.x1, r.y1)),
            (r.x0, r.y1, (r.x1, r.y0)),
            (r.x1, r.y0, (r.x0, r.y1)),
            (r.x1, r.y1, (r.x0, r.y0)),
        ]
        .into_iter()
        .enumerate()
        {
            let center = Vec2::new(x * scale, bounds.height() - y * scale);
            element = element.child(
                area(Rect::from_center_size(center, Vec2::new(10., 10.)))
                    .id(("area-handle", i))
                    .debug_selector(|| format!("area-handle-{i}"))
                    .bg(accent)
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, _, _, cx| {
                            v.surface.drag = Some((page, opposite));
                            v.surface.drawing = true;
                            v.surface.menu = None;
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            );
        }
    }
    element
}

fn target_color(view: &PdfView, fragment: &Fragment, theme: &Theme) -> Hsla {
    fragment
        .color
        .as_ref()
        .and_then(|name| view.options.palette.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)))
        .and_then(|(_, hex)| Rgba::try_from(hex.as_str()).ok())
        .map_or(theme.selection, |color| Hsla::from(color).opacity(0.35))
}

fn error_panel(view: &PdfView, cx: &Context<PdfView>) -> Div {
    let theme = theme(cx);
    let hover = theme.control_hover;
    let button = |label: &'static str| {
        div()
            .id(label)
            .debug_selector(|| label.into())
            .p_2()
            .rounded(RADIUS_M)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(label)
    };
    let mut panel = div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .text_color(theme.text)
        .child(view.error.clone().unwrap_or_default());
    if view.session.needs_password() {
        let password = &view.surface.password;
        panel = panel
            .child(
                div()
                    .w(px(240.))
                    .overflow_hidden()
                    .p_2()
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .child(if password.is_empty() {
                        "Password".into()
                    } else {
                        "•".repeat(password.chars().count())
                    }),
            )
            .child(button("Unlock").on_click(cx.listener(|view, _, _, cx| unlock(view, cx))));
    }
    panel.child(button("Open in default app").on_click(cx.listener(|_, _, _, cx| cx.emit(PdfEvent::OpenInDefaultApp))))
}

fn page_scroll(axis: gpui::Axis, cx: &Context<PdfView>) -> olivin_ui::ScrollSource {
    use gpui::Along;
    use olivin_ui::to_point;
    let reader = cx.entity();
    let writer = reader.clone();
    olivin_ui::ScrollSource::custom(
        move |cx| {
            let view = reader.read(cx);
            let length = view.layout.as_ref().map_or(px(0.), |layout| to_point(layout.size).along(axis));
            (view.surface.bounds, length, to_point(view.scroll).along(axis))
        },
        move |distance, cx| {
            writer.update(cx, |view, cx| {
                let offset = to_point(view.scroll).apply_along(axis, |_| distance);
                scroll(view, to_vec2(offset), cx);
            })
        },
    )
}

pub fn render(view: &mut PdfView, window: &mut Window, cx: &mut Context<PdfView>) -> AnyElement {
    let viewport = view.surface.viewport();
    session::refresh(view, viewport, cx);
    show_pending(view, cx);
    let entity = cx.entity();
    let measure = canvas(
        move |bounds, _, cx| {
            entity.update(cx, |view, cx| {
                let resized = view.surface.bounds.size != bounds.size;
                view.surface.bounds = bounds;
                if resized {
                    cx.notify();
                }
            });
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0();
    let mut surface = div()
        .id("pdf-surface")
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_hidden()
        .bg(theme(cx).background)
        .child(measure)
        .on_mouse_down(MouseButton::Left, cx.listener(press))
        .on_mouse_down(MouseButton::Right, cx.listener(press))
        .on_mouse_move(cx.listener(drag))
        .on_mouse_up(MouseButton::Left, cx.listener(|view, _, _, _| view.surface.drag = None))
        .on_mouse_up_out(MouseButton::Left, cx.listener(|view, _, _, _| view.surface.drag = None))
        .on_scroll_wheel(cx.listener(wheel));
    if view.error.is_some() || view.session.needs_password() {
        return surface.child(error_panel(view, cx)).into_any_element();
    }
    if let Some(layout) = &view.layout {
        for page in layout.visible_pages(view.scroll) {
            let Some(bounds) = layout.page(page) else { continue };
            let element = page_element(view, page, bounds, layout.scale, cx).id(("pdf-page", page));
            if view.options.embedded
                && let Some(target) = &view.surface.target
                && (target.selection.is_some() || target.rect.is_some())
            {
                if target.page != Some(page + 1) {
                    continue;
                }
                // Clip around the passage without changing coordinates or rendering a second image.
                if let Some(crop) = passage(view, page, target)
                    .into_iter()
                    .map(|r| local(r, bounds.height(), layout.scale))
                    .reduce(|a, b| a.union(b))
                {
                    let clip =
                        if target.rect.is_some() { crop } else { crop.expand(view.surface.crop_margin.unwrap_or(12.)) };
                    let origin = bounds.min - view.scroll + clip.min;
                    surface = surface.child(
                        area(Rect::from_origin_size(origin, clip.size()))
                            .debug_selector(|| "pdf-crop".into())
                            .overflow_hidden()
                            .child(element.left(px(-clip.min.x)).top(px(-clip.min.y))),
                    );
                    continue;
                }
            }
            surface = surface.child(element);
        }
    }
    use gpui::Axis::{Horizontal, Vertical};
    surface
        .child(olivin_ui::scrollbar("pdf-y", Vertical, page_scroll(Vertical, cx)))
        .child(olivin_ui::scrollbar("pdf-x", Horizontal, page_scroll(Horizontal, cx)))
        .children(context_menu(view, window, cx))
        .into_any_element()
}

#[cfg(test)]
#[path = "surface_tests.rs"]
mod surface_tests;
