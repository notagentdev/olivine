//! Changing the file itself (W1–W6): markup, links, pages, the outline and the page labels.
//!
//! The view reads and shows; it writes nothing. Every row asks the host with [`PdfEvent::Change`], or with
//! [`PdfEvent::PickFile`] for a row that needs the bytes of another file of the vault. While `Options::can_change` is
//! off there is not one such row: the reader is read only.

use std::collections::BTreeSet;

use gpui::{
    AnyElement, Context, Div, FocusHandle, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    Point, Stateful, Window, anchored, deferred, div, prelude::*, px,
};
use olivin_pdf::model::{Destination, LabelRange, LinkTarget, OutlineItem, PdfRect};
use olivin_pdf_edit::{Change, Markup, Place};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_M, RADIUS_S, theme, tooltip};

use crate::{FileRequest, LinkPlace, PdfEvent, PdfView, chrome, surface};

/// A key handler of one of the fields of this module.
type Keys = fn(&mut PdfView, &KeyDownEvent, &mut Window, &mut Context<PdfView>);

/// A line of text that is being typed, with the focus it gets.
pub(crate) struct Input {
    focus: FocusHandle,
    value: String,
}

impl Input {
    fn new(focus: FocusHandle, value: &str) -> Self {
        Self { focus, value: value.to_owned() }
    }
}

/// One range of the page labels dialog.
#[derive(Clone)]
struct Label {
    /// The page the range starts on, counted from 1; 0 while the field is empty.
    page: usize,
    style: Option<char>,
    prefix: String,
    first: usize,
}

/// The six kinds of page labels of a range (ISO 32000-1, 12.4.2).
const STYLES: [Option<char>; 6] = [Some('D'), Some('r'), Some('R'), Some('a'), Some('A'), None];

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Page,
    Prefix,
    First,
}

/// The state of the rows, the drags and the dialog that change the file.
#[derive(Default)]
pub struct State {
    /// The thumbnail a page is dragged from, while the button is down.
    page_drag: Option<usize>,
    /// The chosen thumbnails, and the one `shift` chooses from.
    pub(crate) pages: BTreeSet<usize>,
    anchor: usize,
    /// The menu of a thumbnail, at a point of the window.
    page_menu: Option<(usize, Point<Pixels>)>,
    /// The outline entry a drag comes from, while the button is down.
    outline_drag: Option<Vec<usize>>,
    /// The menu of an outline entry, at a point of the window.
    outline_menu: Option<(Vec<usize>, Point<Pixels>)>,
    /// The new title of an outline entry while it is typed.
    rename: Option<(Vec<usize>, Input)>,
    /// The ranges of the page labels dialog; the dialog is open while this is `Some`.
    labels: Option<Vec<Label>>,
    /// The field of a label range that has the focus.
    label_input: Option<(usize, Part)>,
}

/// A drag ends with the release of the button, wherever that happens. The places that take a drop come first.
pub fn release(view: &mut PdfView) {
    view.edit.page_drag = None;
    view.edit.outline_drag = None;
}

/// Drops the menus and the drags, but not a dialog that is open.
pub fn dismiss_menus(view: &mut PdfView) {
    view.edit.page_menu = None;
    view.edit.outline_menu = None;
    view.edit.page_drag = None;
    view.edit.outline_drag = None;
}

/// The annotation and the link of `page` under `point` (page points).
pub fn under(view: &PdfView, page: usize, point: (f32, f32)) -> (Option<u32>, Option<u32>) {
    let inside = |r: &PdfRect| point.0 >= r.x0 && point.0 <= r.x1 && point.1 >= r.y0 && point.1 <= r.y1;
    let annotation = view
        .session
        .annotations(page)
        .iter()
        // Form fields and pop-ups are no annotations of this menu.
        .filter(|mark| !matches!(mark.kind.as_str(), "Widget" | "Popup"))
        .find(|mark| inside(&mark.rect) || mark.quads.iter().any(inside))
        .map(|mark| mark.id);
    let link = view.session.links(page).iter().find(|link| inside(&link.rect)).map(|link| link.id);
    (annotation, link)
}

fn color(hex: &str) -> Option<[f32; 3]> {
    let rgba = gpui::Rgba::try_from(hex).ok()?;
    Some([rgba.r, rgba.g, rgba.b])
}

/// A panel of rows, as the copy menu of a page.
fn panel(cx: &Context<PdfView>) -> Div {
    let t = theme(cx);
    div()
        .w(px(190.))
        .p(px(6.))
        .occlude()
        .bg(t.surface)
        .border_1()
        .border_color(t.border)
        .rounded(RADIUS_M)
        .text_size(FONT_UI_SMALL)
        .text_color(t.text)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn heading(label: &str, cx: &Context<PdfView>) -> Div {
    let t = theme(cx);
    div()
        .h(px(22.))
        .px(px(6.))
        .flex()
        .items_center()
        .text_size(FONT_UI_SMALLER)
        .text_color(t.text_faint)
        .child(label.to_owned())
}

fn item(label: String, cx: &Context<PdfView>) -> Stateful<Div> {
    let t = theme(cx);
    let hover = t.surface_hover;
    let name = label.clone();
    div()
        .id(gpui::SharedString::from(label.clone()))
        .debug_selector(move || name.clone())
        .h(px(28.))
        .px(px(6.))
        .flex_none()
        .flex()
        .items_center()
        .whitespace_nowrap()
        .truncate()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(label)
}

/// Gives a row its action; the row closes the menu and asks the host.
fn act(
    row: Stateful<Div>,
    cx: &Context<PdfView>,
    action: impl Fn(&mut PdfView, &gpui::ClickEvent, &mut Window, &mut Context<PdfView>) + 'static,
) -> Stateful<Div> {
    row.on_click(cx.listener(action))
}

/// A line of text that is typed into, with the keys of `keys`.
fn field(input: &Input, id: String, placeholder: String, keys: Keys, cx: &Context<PdfView>) -> Stateful<Div> {
    let t = theme(cx);
    let focus = input.focus.clone();
    let selector = id.clone();
    let empty = input.value.is_empty();
    div()
        .id(gpui::SharedString::from(id))
        .debug_selector(move || selector.clone())
        .track_focus(&input.focus)
        .cursor_text()
        .h(px(26.))
        .px(px(6.))
        .flex()
        .items_center()
        .rounded(RADIUS_S)
        .bg(t.control)
        .border_1()
        .border_color(t.accent)
        .text_color(if empty { t.text_faint } else { t.text })
        .whitespace_nowrap()
        .child(if empty { placeholder } else { input.value.clone() })
        .on_mouse_down(MouseButton::Left, move |_, window, _| window.focus(&focus))
        .on_key_down(cx.listener(keys))
}

/// The text of a field after one key, as the find and page fields of the toolbar do it.
fn type_key(value: &mut String, event: &KeyDownEvent, cx: &mut Context<PdfView>) {
    let key = &event.keystroke;
    match key.key.as_str() {
        "backspace" => {
            value.pop();
        }
        "v" if key.modifiers.secondary() => {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                value.push_str(&text);
            }
        }
        _ if key.modifiers.secondary() => {}
        _ => {
            let Some(text) = key.key_char.as_ref().filter(|text| !text.chars().any(char::is_control)) else {
                return;
            };
            value.push_str(text);
        }
    }
}

fn swatches(view: &PdfView, areas: &Areas, kind: Markup, prefix: &str, cx: &Context<PdfView>) -> Div {
    let t = theme(cx);
    let mut line = div().flex().flex_wrap().gap(px(4.)).px(px(6.)).pb(px(6.));
    for (name, hex) in &view.options.palette {
        let Some(rgb @ [r, g, b]) = color(hex) else { continue };
        let id = format!("{prefix}-{name}");
        let selector = id.clone();
        let label = name.clone();
        let areas = areas.to_vec();
        line = line.child(
            div()
                .id(gpui::SharedString::from(id))
                .debug_selector(move || selector.clone())
                .w(px(18.))
                .h(px(18.))
                .rounded(RADIUS_S)
                .border_1()
                .border_color(t.border)
                .bg(gpui::Rgba { r, g, b, a: 1. })
                .cursor_pointer()
                .hover(move |s| s.border_color(t.accent))
                .tooltip(tooltip(label))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.surface.close_menu();
                    // One annotation a page, all of them one step of undo.
                    let mut marks: Vec<_> = areas
                        .iter()
                        .map(|(page, quads)| Change::AddMarkup {
                            page: *page,
                            kind,
                            quads: quads.clone(),
                            color: rgb,
                            contents: None,
                        })
                        .collect();
                    let one = (marks.len() == 1).then(|| marks.pop()).flatten();
                    cx.emit(PdfEvent::Change(one.unwrap_or(Change::Together(marks))));
                    cx.notify();
                })),
        );
    }
    line
}

/// The places of a selection, by page.
type Areas = [(usize, Vec<PdfRect>)];

/// The rows that mark the selection, added to the menu of a page.
pub fn markup(view: &PdfView, div: Stateful<Div>, areas: &Areas, cx: &Context<PdfView>) -> Stateful<Div> {
    div.child(heading("Highlight", cx))
        .child(swatches(view, areas, Markup::Highlight, "highlight", cx))
        .child(heading("Underline", cx))
        .child(swatches(view, areas, Markup::Underline, "underline", cx))
}

/// The row that pastes a copied link over the selection.
pub fn paste_link(div: Stateful<Div>, areas: &Areas, cx: &Context<PdfView>) -> Stateful<Div> {
    let areas = areas.to_vec();
    div.child(act(item("Paste link here".into(), cx), cx, move |view, _, _, cx| {
        paste(view, LinkPlace::New(areas.clone()), cx);
    }))
}

/// Hands the text of the clipboard to the host as a link for `at`.
fn paste(view: &mut PdfView, at: LinkPlace, cx: &mut Context<PdfView>) {
    let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    view.surface.close_menu();
    cx.emit(PdfEvent::PasteLink { at, text });
    cx.notify();
}

fn annotation_contents(view: &PdfView, id: u32) -> String {
    let count = view.session.pages().len();
    (0..count)
        .find_map(|page| {
            view.session.annotations(page).iter().find(|mark| mark.id == id).map(|mark| mark.contents.clone())
        })
        .flatten()
        .unwrap_or_default()
}

/// The rows of an annotation: its colour, its comment and Delete.
pub fn annotation_menu(view: &PdfView, menu: Stateful<Div>, id: u32, cx: &Context<PdfView>) -> Stateful<Div> {
    let t = theme(cx);
    let recolor = (0..view.session.pages().len())
        .any(|page| view.session.annotations(page).iter().any(|mark| mark.id == id && mark.recolor));
    let mut rows = menu;
    if recolor {
        rows = rows.child(heading("Colour", cx));
        let mut line = div().flex().flex_wrap().flex_none().gap(px(4.)).px(px(6.)).pb(px(6.));
        for (name, hex) in &view.options.palette {
            let Some(rgb @ [r, g, b]) = color(hex) else { continue };
            let selector = format!("annotation-{name}");
            let name = name.clone();
            line = line.child(
                div()
                    .id(gpui::SharedString::from(selector.clone()))
                    .debug_selector(move || selector.clone())
                    .w(px(18.))
                    .h(px(18.))
                    .rounded(RADIUS_S)
                    .border_1()
                    .border_color(t.border)
                    .bg(gpui::Rgba { r, g, b, a: 1. })
                    .cursor_pointer()
                    .hover(move |s| s.border_color(t.accent))
                    .tooltip(tooltip(name))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.surface.close_menu();
                        cx.emit(PdfEvent::Change(Change::SetColor { annotation: id, color: rgb }));
                        cx.notify();
                    })),
            );
        }
        rows = rows.child(line);
    }
    let contents = annotation_contents(view, id);
    rows = rows.child(act(item("Edit comment".into(), cx), cx, move |view, _, window, cx| {
        let input = Input::new(cx.focus_handle(), &contents);
        window.focus(&input.focus);
        if let Some(menu) = view.surface.menu.as_mut() {
            menu.comment = Some(input);
        }
        cx.notify();
    }));
    if let Some(input) = view.surface.menu.as_ref().and_then(|menu| menu.comment.as_ref()) {
        rows = rows.child(field(input, "comment-field".into(), "Comment".into(), comment_key, cx)).child(act(
            item("Save comment".into(), cx),
            cx,
            move |view, _, _, cx| {
                let Some(input) = view.surface.menu.take().and_then(|menu| menu.comment) else { return };
                cx.emit(PdfEvent::Change(Change::SetContents { annotation: id, contents: input.value }));
                cx.notify();
            },
        ));
    }
    rows.child(act(item("Delete".into(), cx), cx, move |view, _, _, cx| {
        view.surface.close_menu();
        cx.emit(PdfEvent::Change(Change::DeleteAnnotation { annotation: id }));
        cx.notify();
    }))
}

fn comment_key(view: &mut PdfView, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<PdfView>) {
    let Some(menu) = view.surface.menu.as_mut() else { return };
    let (Some(id), Some(mut input)) = (menu.annotation, menu.comment.take()) else { return };
    let key = event.keystroke.key.as_str();
    if key == "enter" {
        view.surface.close_menu();
        cx.emit(PdfEvent::Change(Change::SetContents { annotation: id, contents: input.value }));
    } else if key != "escape" {
        type_key(&mut input.value, event, cx);
        menu.comment = Some(input);
    }
    cx.stop_propagation();
    cx.notify();
}

/// The rows of a link: a new target from the clipboard, and Remove.
pub fn link_menu(_: &PdfView, div: Stateful<Div>, link: u32, selected: bool, cx: &Context<PdfView>) -> Stateful<Div> {
    // With a selection the menu has a "Paste link here" of its own.
    let label = if selected { "Change link to copied" } else { "Paste link here" };
    div.child(heading("Link", cx))
        .child(act(item(label.into(), cx), cx, move |view, _, _, cx| {
            paste(view, LinkPlace::Existing(link), cx);
        }))
        .child(act(item("Remove link".into(), cx), cx, move |view, _, _, cx| {
            view.surface.close_menu();
            cx.emit(PdfEvent::Change(Change::DeleteLink { link }));
            cx.notify();
        }))
}

/// The drag and the menu of a thumbnail.
pub fn thumb(view: &PdfView, page: usize, row: Stateful<Div>, cx: &Context<PdfView>) -> Stateful<Div> {
    if !view.options.can_change {
        return row;
    }
    let mut row = row
        .relative()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                choose(&mut view.edit, page, event.modifiers);
                view.edit.page_drag = view.edit.pages.contains(&page).then_some(page);
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                if !view.edit.pages.contains(&page) {
                    choose(&mut view.edit, page, Modifiers::default());
                }
                view.edit.page_menu = Some((page, event.position));
                view.chrome.clear_copy();
                cx.stop_propagation();
                cx.notify();
            }),
        );
    for (below, top, height) in [(false, 0., 94.), (true, 94., 94.)] {
        row = row.child(div().absolute().left(px(0.)).top(px(top)).w_full().h(px(height)).on_mouse_up(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseUpEvent, _, cx| {
                // A click moves nothing; a plain one on one of several chosen pages chooses it alone.
                if view.edit.page_drag == Some(page) {
                    view.edit.page_drag = None;
                    if !event.modifiers.modified() {
                        view.edit.pages = BTreeSet::from([page]);
                    }
                    cx.notify();
                } else {
                    drop_page(view, page + usize::from(below), cx);
                }
            }),
        ));
    }
    row
}

/// What a press on a thumbnail chooses: it alone, all from the last one with `shift`, one more or less with
/// `secondary`. A press on a chosen one keeps the choice, for a drag of all of them.
fn choose(state: &mut State, page: usize, modifiers: Modifiers) {
    if modifiers.shift {
        state.pages = (state.anchor.min(page)..=state.anchor.max(page)).collect();
        return;
    }
    if modifiers.secondary() {
        if !state.pages.remove(&page) {
            state.pages.insert(page);
        }
    } else if !state.pages.contains(&page) {
        state.pages = BTreeSet::from([page]);
    }
    state.anchor = page;
}

/// The pages an action on the thumbnail of `page` works on.
fn chosen(state: &State, page: usize) -> Vec<usize> {
    if state.pages.contains(&page) { state.pages.iter().copied().collect() } else { vec![page] }
}

/// Moves the pages of a drag that ended before page `to`.
fn drop_page(view: &mut PdfView, to: usize, cx: &mut Context<PdfView>) {
    let Some(from) = view.edit.page_drag.take() else { return };
    let pages = chosen(&view.edit, from);
    // Pages next to each other that are dropped among themselves stay where they are.
    let together = pages.iter().zip(pages.iter().skip(1)).all(|(a, b)| a + 1 == *b);
    let range = pages.first().copied().unwrap_or(from)..=pages.last().map_or(from, |last| last + 1);
    if together && range.contains(&to) {
        return;
    }
    view.edit.page_menu = None;
    view.edit.pages.clear();
    cx.emit(PdfEvent::Change(Change::MovePages { pages, to }));
    cx.notify();
}

/// The menu of a thumbnail: the pages, and the file another PDF comes from.
pub fn page_menu_panel(view: &PdfView, cx: &Context<PdfView>) -> Option<AnyElement> {
    let (page, at) = view.edit.page_menu?;
    let count = view.session.pages().len();
    let pages = chosen(&view.edit, page);
    let last = pages.last().copied().unwrap_or(page);
    let title = if pages.len() == 1 { format!("Page {}", page + 1) } else { format!("{} pages", pages.len()) };
    let mut div = panel(cx).child(heading(&title, cx));
    div = div
        .child(act(item("Insert blank page".into(), cx), cx, move |view, _, _, cx| {
            view.edit.page_menu = None;
            cx.emit(PdfEvent::Change(Change::InsertBlankPage { at: page }));
            cx.notify();
        }))
        .child(act(item("Insert blank page after".into(), cx), cx, move |view, _, _, cx| {
            view.edit.page_menu = None;
            cx.emit(PdfEvent::Change(Change::InsertBlankPage { at: last + 1 }));
            cx.notify();
        }))
        .child(act(item("Insert pages from file".into(), cx), cx, move |view, _, _, cx| {
            view.edit.page_menu = None;
            cx.emit(PdfEvent::PickFile(FileRequest::InsertPages { at: page }));
            cx.notify();
        }))
        .child(act(item("Append a file".into(), cx), cx, move |view, _, _, cx| {
            view.edit.page_menu = None;
            cx.emit(PdfEvent::PickFile(FileRequest::Append));
            cx.notify();
        }))
        .child(act(item("Turn left".into(), cx), cx, move |view, _, _, cx| {
            view.edit.page_menu = None;
            let pages = chosen(&view.edit, page);
            cx.emit(PdfEvent::Change(Change::RotatePages { pages, degrees: -90 }));
            cx.notify();
        }))
        .child(act(item("Turn right".into(), cx), cx, move |view, _, _, cx| {
            view.edit.page_menu = None;
            let pages = chosen(&view.edit, page);
            cx.emit(PdfEvent::Change(Change::RotatePages { pages, degrees: 90 }));
            cx.notify();
        }))
        .child(act(item("Extract page".into(), cx), cx, move |view, _, _, cx| {
            view.edit.page_menu = None;
            let pages = chosen(&view.edit, page);
            cx.emit(PdfEvent::Change(Change::ExtractPages { pages }));
            cx.notify();
        }));
    div = div.child(act(item("Copy page link".into(), cx), cx, move |view, _, _, cx| {
        view.edit.page_menu = None;
        let destination = Destination { page, left: None, top: None, zoom: None };
        chrome::copy_link(view, &destination, None, cx);
    }));
    if pages.len() < count {
        div = div.child(act(item("Delete page".into(), cx), cx, move |view, _, _, cx| {
            view.edit.page_menu = None;
            let pages = chosen(&view.edit, page);
            cx.emit(PdfEvent::Change(Change::DeletePages { pages }));
            cx.notify();
        }));
    }
    Some(deferred(anchored().position(at).snap_to_window().child(div)).into_any_element())
}

/// The row above the outline that adds the page shown now.
pub fn add_place_row(view: &PdfView, cx: &Context<PdfView>) -> Option<Stateful<Div>> {
    if !view.options.can_change {
        return None;
    }
    let page = surface::current_page(view).unwrap_or_default();
    let title = view
        .session
        .pages()
        .get(page)
        .and_then(|info| info.label.clone())
        .unwrap_or_else(|| format!("Page {}", page + 1));
    Some(item("Add current place".into(), cx).text_color(theme(cx).accent_text).on_click(cx.listener(
        move |_, _, _, cx| {
            let destination = Destination { page, left: None, top: None, zoom: None };
            cx.emit(PdfEvent::Change(Change::AddOutline {
                at: Vec::new(),
                place: Place::After,
                title: title.clone(),
                destination,
            }));
            cx.notify();
        },
    )))
}

fn outline_item<'a>(view: &'a PdfView, path: &[usize]) -> Option<&'a OutlineItem> {
    let (last, parents) = path.split_last()?;
    let mut items: &[OutlineItem] = view.session.outline();
    for &index in parents {
        items = &items.get(index)?.children;
    }
    items.get(*last)
}

/// The drag, the drop places, the menu and the new title of one outline entry.
pub fn outline_row(view: &PdfView, path: &[usize], row: Stateful<Div>, cx: &Context<PdfView>) -> Stateful<Div> {
    if !view.options.can_change {
        return row;
    }
    if let Some((_, input)) = view.edit.rename.as_ref().filter(|(at, _)| at == path) {
        return row.child(field(input, "rename-field".into(), "Title".into(), rename_key, cx));
    }
    let from = path.to_vec();
    let menu = path.to_vec();
    let mut row = row
        .relative()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                view.edit.outline_drag = Some(from.clone());
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                view.edit.outline_menu = Some((menu.clone(), event.position));
                cx.stop_propagation();
                cx.notify();
            }),
        );
    for (place, top) in [(Place::Before, 0.), (Place::Into, 9.), (Place::After, 17.)] {
        let to = path.to_vec();
        let selector =
            format!("outline-{}-{}", path.iter().map(usize::to_string).collect::<Vec<_>>().join("."), zone(place));
        row = row.child(
            div()
                .id(gpui::SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone())
                .absolute()
                .left(px(0.))
                .top(px(top))
                .w_full()
                .h(px(9.))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |view, _: &MouseUpEvent, _, cx| drop_outline(view, to.clone(), place, cx)),
                ),
        );
    }
    row
}

fn zone(place: Place) -> &'static str {
    match place {
        Place::Before => "before",
        Place::Into => "into",
        Place::After => "after",
    }
}

/// Moves the outline entry of a drag that ended.
fn drop_outline(view: &mut PdfView, to: Vec<usize>, place: Place, cx: &mut Context<PdfView>) {
    let Some(from) = view.edit.outline_drag.take() else { return };
    if from == to {
        return;
    }
    view.edit.outline_menu = None;
    cx.emit(PdfEvent::Change(Change::MoveOutline { from, to, place }));
    cx.notify();
}

fn rename_key(view: &mut PdfView, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<PdfView>) {
    let Some((path, mut input)) = view.edit.rename.take() else { return };
    let key = event.keystroke.key.as_str();
    if key == "enter" {
        view.edit.outline_menu = None;
        cx.emit(PdfEvent::Change(Change::RenameOutline { at: path, title: input.value }));
    } else if key != "escape" {
        type_key(&mut input.value, event, cx);
        view.edit.rename = Some((path, input));
    }
    cx.stop_propagation();
    cx.notify();
}

/// The menu of an outline entry: its link, its new title, and Delete.
pub fn outline_menu_panel(view: &PdfView, cx: &Context<PdfView>) -> Option<AnyElement> {
    let (path, at) = view.edit.outline_menu.clone()?;
    let entry = outline_item(view, &path)?;
    let title = entry.title.clone();
    let removed = path.clone();
    let mut div = panel(cx).child(heading(&title, cx));
    if let Some(LinkTarget::Internal(destination)) = &entry.target {
        let (destination, section) = (destination.clone(), title.clone());
        div = div.child(act(item("Copy section link".into(), cx), cx, move |view, _, _, cx| {
            view.edit.outline_menu = None;
            chrome::copy_link(view, &destination, Some(&section), cx);
        }));
    }
    let div = div
        .child(act(item("Rename".into(), cx), cx, move |view, _, window, cx| {
            let Some(title) = outline_item(view, &path).map(|entry| entry.title.clone()) else { return };
            let input = Input::new(cx.focus_handle(), &title);
            window.focus(&input.focus);
            view.edit.rename = Some((path.clone(), input));
            cx.notify();
        }))
        .child(act(item("Delete".into(), cx), cx, move |view, _, _, cx| {
            view.edit.outline_menu = None;
            cx.emit(PdfEvent::Change(Change::DeleteOutline { at: removed.clone() }));
            cx.notify();
        }));
    Some(deferred(anchored().position(at).snap_to_window().child(div)).into_any_element())
}

fn style_name(style: Option<char>) -> &'static str {
    match style {
        Some('D') => "1",
        Some('r') => "i",
        Some('R') => "I",
        Some('a') => "a",
        Some('A') => "A",
        _ => "none",
    }
}

/// The "Page labels" row of the display menu.
pub fn labels_row(view: &PdfView, cx: &Context<PdfView>) -> Option<Stateful<Div>> {
    if !view.options.can_change {
        return None;
    }
    let ranges = view.session.label_ranges();
    Some(act(item("Page labels".into(), cx), cx, move |view, _, _, cx| {
        let mut labels: Vec<Label> = ranges
            .iter()
            .map(|range| Label {
                page: range.start + 1,
                style: range.style,
                prefix: range.prefix.clone(),
                first: range.first,
            })
            .collect();
        if labels.is_empty() {
            labels.push(Label { page: 1, style: Some('D'), prefix: String::new(), first: 1 });
        }
        view.edit.labels = Some(labels);
        view.edit.label_input = None;
        view.chrome.hide_display();
        cx.notify();
    }))
}

fn label_keys(view: &mut PdfView, event: &KeyDownEvent) -> bool {
    let Some((index, part)) = view.edit.label_input else { return false };
    let key = event.keystroke.key.as_str();
    let done = matches!(key, "enter" | "escape");
    if !done && let Some(label) = view.edit.labels.as_mut().and_then(|labels| labels.get_mut(index)) {
        match part {
            Part::Prefix => match key {
                "backspace" => {
                    label.prefix.pop();
                }
                _ => {
                    if let Some(text) =
                        event.keystroke.key_char.as_ref().filter(|text| !text.chars().any(char::is_control))
                    {
                        label.prefix.push_str(text);
                    }
                }
            },
            Part::Page => type_number(&mut label.page, event),
            Part::First => type_number(&mut label.first, event),
        }
    }
    if done {
        view.edit.label_input = None;
    }
    true
}

/// A number after one key; a field that is emptied holds 0, so that every number can be typed.
fn type_number(number: &mut usize, event: &KeyDownEvent) {
    if event.keystroke.key == "backspace" {
        *number /= 10;
    } else if let Some(digit) = event.keystroke.key_char.as_ref().and_then(|text| text.parse::<usize>().ok()) {
        *number = number.saturating_mul(10).saturating_add(digit);
    }
}

/// One field of a range of the dialog.
fn label_field(view: &PdfView, index: usize, part: Part, label: &Label, cx: &Context<PdfView>) -> Stateful<Div> {
    let t = theme(cx);
    let number = |number: usize| if number == 0 { String::new() } else { number.to_string() };
    let (name, width, shown) = match part {
        Part::Page => ("page", 38., number(label.page)),
        Part::Prefix => ("prefix", 60., label.prefix.clone()),
        Part::First => ("first", 38., number(label.first)),
    };
    let id = format!("label-{name}-{index}");
    let selector = id.clone();
    let focused = view.edit.label_input == Some((index, part));
    div()
        .id(gpui::SharedString::from(id))
        .debug_selector(move || selector.clone())
        .cursor_text()
        .w(px(width))
        .h(px(26.))
        .px(px(6.))
        .flex()
        .items_center()
        .rounded(RADIUS_S)
        .bg(t.control)
        .border_1()
        .border_color(if focused { t.accent } else { t.border })
        .when(shown.is_empty(), |d| d.text_color(t.text_faint))
        .child(if shown.is_empty() { "—".to_owned() } else { shown })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _, window, cx| {
                window.focus(&view.focus);
                view.edit.label_input = Some((index, part));
                cx.stop_propagation();
                cx.notify();
            }),
        )
}

/// The page labels dialog: ranges with a style, a prefix and a first number.
pub fn dialog(view: &PdfView, cx: &Context<PdfView>) -> Option<AnyElement> {
    let labels = view.edit.labels.as_ref()?;
    let t = theme(cx);
    let pages = view.session.pages().len();
    let mut dialog = panel(cx)
        .w(px(280.))
        .child(div().h(px(24.)).px(px(6.)).flex().items_center().text_color(t.text).child("Page labels"))
        .child(heading("Page · Style · Prefix · First", cx));
    for (index, label) in labels.iter().enumerate() {
        let style = label.style;
        let mut row = div().flex().items_center().gap(px(4.)).py(px(2.));
        row = row.child(label_field(view, index, Part::Page, label, cx));
        row = row.child(act(
            div()
                .id(gpui::SharedString::from(format!("label-style-{index}")))
                .debug_selector({
                    let selector = format!("label-style-{index}");
                    move || selector.clone()
                })
                .w(px(38.))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(RADIUS_S)
                .bg(t.control)
                .border_1()
                .border_color(t.border)
                .cursor_pointer()
                .child(style_name(style)),
            cx,
            move |view, _, _, cx| {
                if let Some(label) = view.edit.labels.as_mut().and_then(|labels| labels.get_mut(index)) {
                    let next = STYLES
                        .iter()
                        .cycle()
                        .skip_while(|option| **option != label.style)
                        .nth(1)
                        .copied()
                        .unwrap_or(Some('D'));
                    label.style = next;
                }
                cx.notify();
            },
        ));
        for part in [Part::Prefix, Part::First] {
            row = row.child(label_field(view, index, part, label, cx));
        }
        row = row.child(act(
            div()
                .id(gpui::SharedString::from(format!("label-remove-{index}")))
                .debug_selector({
                    let selector = format!("label-remove-{index}");
                    move || selector.clone()
                })
                .h(px(26.))
                .px(px(6.))
                .flex()
                .items_center()
                .rounded(RADIUS_S)
                .cursor_pointer()
                .hover(move |s| s.bg(t.surface_hover))
                .child("Remove"),
            cx,
            move |view, _, _, cx| {
                if let Some(labels) = view.edit.labels.as_mut()
                    && index < labels.len()
                {
                    labels.remove(index);
                }
                view.edit.label_input = None;
                cx.notify();
            },
        ));
        dialog = dialog.child(row);
    }
    let mut footer = div()
        .flex()
        .items_center()
        .gap(px(4.))
        .pt(px(6.))
        .child(act(item("Add range".into(), cx), cx, move |view, _, _, cx| {
            if let Some(labels) = view.edit.labels.as_mut() {
                let page = (1..=pages).find(|page| labels.iter().all(|label| label.page != *page));
                if let Some(page) = page {
                    labels.push(Label { page, style: Some('D'), prefix: String::new(), first: 1 });
                    labels.sort_by_key(|label| label.page);
                }
            }
            cx.notify();
        }))
        .child(act(item("Cancel labels".into(), cx), cx, move |view, _, _, cx| {
            view.edit.labels = None;
            view.edit.label_input = None;
            cx.notify();
        }))
        .child(act(item("Apply labels".into(), cx), cx, move |view, _, _, cx| {
            // A range without a page is not one yet: the dialog stays for it.
            let Some(labels) = view.edit.labels.take_if(|labels| labels.iter().all(|label| label.page > 0)) else {
                return;
            };
            view.edit.label_input = None;
            let ranges: Vec<LabelRange> = labels
                .iter()
                .map(|label| LabelRange {
                    start: label.page - 1,
                    style: label.style,
                    prefix: label.prefix.clone(),
                    first: label.first.max(1),
                })
                .collect();
            cx.emit(PdfEvent::Change(Change::SetPageLabels { ranges }));
            cx.notify();
        }));
    footer = footer.child(div().flex_1());
    Some(
        dialog
            .child(footer)
            .absolute()
            .top(px(80.))
            .left(px(24.))
            .text_size(FONT_UI_SMALL)
            .shadow_md()
            .into_any_element(),
    )
}

/// The keys of this module: the label field that has the focus takes them, else Escape closes the dialog.
pub fn key_down(view: &mut PdfView, event: &KeyDownEvent, cx: &mut Context<PdfView>) -> bool {
    if view.edit.labels.is_none() {
        return false;
    }
    if view.edit.label_input.is_some() {
        let taken = label_keys(view, event);
        cx.notify();
        return taken;
    }
    if event.keystroke.key.as_str() != "escape" {
        return false;
    }
    view.edit.labels = None;
    view.edit.label_input = None;
    cx.notify();
    true
}

/// The dialog of the page labels, drawn after the surface.
pub fn overlay(view: &PdfView, cx: &Context<PdfView>) -> Option<AnyElement> {
    dialog(view, cx)
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod edit_tests;
