//! Controls shared by all layouts of an open base.

use gpui::{ClickEvent, EntityId, KeyDownEvent, Pixels, Point};
use olivin_ui::{icon, tooltip};

use super::base_menus::{Page, field, input};
use super::base_tab::BaseTab;
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Bar {
    Views,
    Results,
    Sort,
    Group,
    Filter,
    Properties,
}

fn beneath(click: &ClickEvent) -> Point<Pixels> {
    let mut point = click.position();
    point.y += px(18.);
    point
}

impl Workspace {
    pub(super) fn base_toolbar(base: &BaseTab, embedded: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let owner = base.view.entity_id();
        let colors = theme(cx).clone();
        let view = base.current();
        let kind = view.and_then(|view| view.kind.as_deref());
        let view_name = view.and_then(|view| view.name.as_deref()).unwrap_or("Untitled view");
        let switch = named(
            div()
                .flex()
                .items_center()
                .gap_1()
                .px_1()
                .rounded(RADIUS_S)
                .cursor_pointer()
                .hover(|style| style.bg(colors.surface_hover))
                .child(icon(layout_icon(kind)).size(px(16.)))
                .child(view_name.to_owned())
                .child(icon(IconName::ChevronDown).size(px(12.))),
            "base-toolbar-views",
        )
        .on_click(cx.listener(move |this, click, window, cx| {
            this.open_base_bar(owner, Bar::Views, beneath(click), window, cx);
        }));
        let filter = view.is_some_and(|view| view.filters.is_some())
            || base.file.as_ref().is_ok_and(|file| file.filters.is_some());
        let buttons = [
            (Bar::Results, "results", "Results", IconName::Ellipsis, false),
            (Bar::Sort, "sort", "Sort", IconName::SortPrecedence, view.is_some_and(|view| !view.sort.is_empty())),
            (Bar::Group, "group", "Group", IconName::GroupByRefType, view.is_some_and(|view| view.group_by.is_some())),
            (Bar::Filter, "filter", "Filter", IconName::Filter, filter),
            (Bar::Properties, "properties", "Properties", IconName::ListFlat, false),
        ];
        let search = base.search.clone();
        let search_control = if base.search_open {
            div()
                .w(px(200.))
                .child(field("base-search-field", &search, &colors).capture_key_down(cx.listener(
                    move |this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" && search.read(cx).text().is_empty() {
                            if let Some(base) = this.base_mut(owner) {
                                base.search_open = false;
                                window.focus(&base.view.focus_handle(cx));
                                cx.notify();
                            }
                            cx.stop_propagation();
                        }
                    },
                )))
                .into_any_element()
        } else {
            let color = if search.read(cx).text().is_empty() { colors.text_muted } else { colors.accent_text };
            chrome_icon_button("base-toolbar-search", IconName::Search, &colors, color, colors.text)
                .debug_selector(|| "base-toolbar-search".to_owned())
                .tooltip(tooltip("Search"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(base) = this.base_mut(owner) {
                        base.search_open = true;
                        window.focus(&base.search.focus_handle(cx));
                        cx.notify();
                    }
                }))
                .into_any_element()
        };
        named(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .h(px(36.))
                .px(px(8.))
                .bg(colors.background)
                .border_b_1()
                .border_color(colors.border)
                .text_size(FONT_UI_SMALL),
            "base-toolbar",
        )
        .child(switch)
        .child(div().flex_1())
        .children(buttons.into_iter().filter(|_| !embedded).map(|(bar, key, label, icon, active)| {
            let id = format!("base-toolbar-{key}");
            let color = if active { colors.accent_text } else { colors.text_muted };
            chrome_icon_button(id.clone(), icon, &colors, color, colors.text)
                .debug_selector(move || id.clone())
                .tooltip(tooltip(label))
                .on_click(cx.listener(move |this, click, window, cx| {
                    this.open_base_bar(owner, bar, beneath(click), window, cx);
                }))
        }))
        .child(search_control)
        .when(!embedded, |toolbar| {
            toolbar.child(
                named(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_1()
                        .rounded(RADIUS_S)
                        .cursor_pointer()
                        .hover(|style| style.bg(colors.surface_hover))
                        .child(icon(IconName::Add).size(px(16.)))
                        .child("New"),
                    "base-toolbar-new",
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    let folder = this
                        .base_index(owner)
                        .and_then(|i| this.tabs.get(i))
                        .and_then(Tab::path)
                        .and_then(VaultPath::parent);
                    this.new_base_note(owner, folder.as_ref(), &[], window, cx);
                })),
            )
        })
    }

    fn open_base_bar(
        &mut self,
        owner: EntityId,
        bar: Bar,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = match bar {
            Bar::Filter => Page::Filters(self.base_filter_editors(owner, cx)),
            Bar::Properties => {
                let field = input(String::new(), "Search properties", cx);
                cx.observe(&field, |_, _, cx| cx.notify()).detach();
                Page::Properties(field)
            }
            _ => Page::Toolbar(bar),
        };
        self.open_base_menu(owner, page, position, window, cx);
    }
}

pub(super) fn layout_icon(kind: Option<&str>) -> IconName {
    match kind {
        Some("cards") => IconName::Layout,
        Some("list") => IconName::ListUnordered,
        Some("kanban") => IconName::SplitHorizontal,
        _ => IconName::Table,
    }
}
