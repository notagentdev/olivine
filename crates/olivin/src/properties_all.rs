//! The vault-wide list in the Properties tab.

use std::cmp::Reverse;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, EventEmitter, Focusable, MouseButton, Pixels, Point, Stateful, WeakEntity, anchored,
    deferred, div, prelude::*, px, relative, uniform_list,
};
use olivin_index::{PropertyCount, PropertyFact, PropertyKind, SearchIndex};
use olivin_markdown::{PropertyValue, properties};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_S, Theme, icon, icon_button, tooltip};

use crate::named;
use crate::properties::PropertiesPanel;
use crate::workspace::note_menu::{menu_item, menu_surface};
use crate::workspace::property_kind::{self, Kind};

pub(crate) enum AllPropertiesEvent {
    ModeChanged,
    Search(String),
    Rename(String, u32),
    RenameValue { key: String, from: String },
    ChangeKind { key: String, to: Kind },
    Undo,
}

impl EventEmitter<AllPropertiesEvent> for PropertiesPanel {}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Sort {
    #[default]
    Name,
    Count,
}

#[derive(Default)]
pub(crate) struct AllProperties {
    scroll: gpui::UniformListScrollHandle,
    pub(crate) shown: bool,
    sort: Sort,
    sort_menu: bool,
    row_menu: Option<(Point<Pixels>, String, u32)>,
    kind_menu: bool,
    revision: Option<u64>,
    rows: Rc<Vec<PropertyCount>>,
    #[cfg(test)]
    pub(crate) reads: usize,
    #[cfg(test)]
    pub(crate) drawn: Rc<std::cell::Cell<usize>>,
}

pub(crate) fn facts(text: &str) -> Vec<PropertyFact> {
    properties(text)
        .into_iter()
        .map(|property| {
            let (kind, values) = match property.value {
                PropertyValue::Text(value) => (PropertyKind::Text, vec![value]),
                PropertyValue::List(items) => (PropertyKind::List, items),
                PropertyValue::Number(value) => (PropertyKind::Number, vec![value.to_string()]),
                PropertyValue::Checkbox(value) => (PropertyKind::Checkbox, vec![value.to_string()]),
                PropertyValue::Date(value) => (PropertyKind::Date, vec![value]),
                PropertyValue::DateTime(value) => (PropertyKind::DateTime, vec![value]),
                PropertyValue::Other(_) => (PropertyKind::Other, Vec::new()),
            };
            PropertyFact { key: property.key, kind, values }
        })
        .collect()
}

impl AllProperties {
    pub(crate) fn menu_open(&self) -> bool {
        self.shown && (self.sort_menu || self.row_menu.is_some())
    }

    pub(crate) fn set_index(&mut self, index: &SearchIndex) -> bool {
        let revision = Some(index.property_revision());
        if self.revision == revision {
            return false;
        }
        self.revision = revision;
        #[cfg(test)]
        {
            self.reads += 1;
        }
        let mut rows = index.properties();
        if self.sort == Sort::Count {
            rows.sort_by_key(|row| Reverse(row.notes));
        }
        self.rows = Rc::new(rows);
        true
    }

    fn sort(&mut self, sort: Sort) {
        self.sort_menu = false;
        if self.sort != sort {
            self.sort = sort;
            let rows = Rc::make_mut(&mut self.rows);
            match sort {
                Sort::Name => rows.sort_by_cached_key(|row| row.key.to_lowercase()),
                Sort::Count => rows.sort_by_key(|row| Reverse(row.notes)),
            }
        }
    }

    pub(crate) fn header(&self, theme: &Theme, cx: &mut Context<PropertiesPanel>) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(32.))
            .px(px(8.))
            .children([(false, "File", "properties-file"), (true, "All", "properties-all")].map(
                |(show_all, label, id)| {
                    let selected = show_all == self.shown;
                    named(div().px(px(10.)).py(px(4.)).rounded(RADIUS_S).cursor_pointer(), id)
                        .text_size(FONT_UI_SMALL)
                        .text_color(if selected { theme.text } else { theme.text_muted })
                        .when(selected, |this| this.bg(theme.control))
                        .hover(|style| style.bg(theme.control_hover))
                        .child(label)
                        .on_click(cx.listener(move |panel, _, window, cx| {
                            if panel.all.shown != show_all {
                                window.focus(&panel.focus_handle(cx));
                                panel.all.shown = show_all;
                                panel.all.sort_menu = false;
                                panel.all.row_menu = None;
                                panel.all.kind_menu = false;
                                cx.emit(AllPropertiesEvent::ModeChanged);
                                cx.notify();
                            }
                        }))
                },
            ))
            .when(self.shown, |row| row.child(div().flex_1()).child(self.sort_button(theme, cx)))
    }

    fn sort_button(&self, theme: &Theme, cx: &mut Context<PropertiesPanel>) -> Div {
        let button = icon_button("properties-sort", IconName::SortPrecedence, cx)
            .debug_selector(|| "properties-sort".to_owned())
            .size(px(22.))
            .tooltip(tooltip("Change sort order"))
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.all.sort_menu = !panel.all.sort_menu;
                cx.notify();
            }));
        div().relative().flex_none().child(button).when(self.sort_menu, |button| {
            let items = [(Sort::Name, "name", "Name (A to Z)"), (Sort::Count, "count", "Count (highest first)")].map(
                |(sort, key, label)| {
                    menu_item(format!("properties-sort-{key}"), label, theme.text, theme)
                        .justify_between()
                        .when(sort == self.sort, |item| {
                            item.child(named(
                                div().child(icon(IconName::Check).size(px(14.)).text_color(theme.accent_text)),
                                format!("properties-sort-check-{key}"),
                            ))
                        })
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.all.sort(sort);
                            cx.notify();
                        }))
                },
            );
            button.child(deferred(
                named(menu_surface(theme).w(px(200.)).absolute().top(relative(1.)).right_0(), "properties-sort-menu")
                    .on_mouse_down_out(cx.listener(|panel, _, _, cx| {
                        panel.all.sort_menu = false;
                        cx.notify();
                    }))
                    .children(items),
            ))
        })
    }

    pub(crate) fn body(&self, theme: Theme, cx: &mut Context<PropertiesPanel>) -> AnyElement {
        if self.rows.is_empty() {
            return named(div().p(px(12.)), "properties-all-none")
                .text_color(theme.text_faint)
                .child("No properties")
                .into_any_element();
        }
        let rows = self.rows.clone();
        let row_theme = theme.clone();
        let panel = cx.entity().downgrade();
        #[cfg(test)]
        let drawn = self.drawn.clone();
        named(div().relative().flex_1().overflow_hidden(), "properties-all-list")
            .child(
                uniform_list("properties-all-rows", rows.len(), move |range: Range<usize>, _, _| {
                    let elements: Vec<_> =
                        range.filter_map(|i| rows.get(i).map(|property| row(property, &panel, &row_theme))).collect();
                    #[cfg(test)]
                    drawn.set(drawn.get() + elements.len());
                    elements
                })
                .track_scroll(self.scroll.clone())
                .h_full(),
            )
            .child(olivin_ui::scrollbar("properties-all-bar", gpui::Axis::Vertical, &self.scroll))
            .children(self.row_menu.as_ref().map(|(position, key, notes)| {
                let (key, notes) = (key.clone(), *notes);
                let items = if self.kind_menu { kinds(&key, &theme, cx) } else { actions(&key, notes, &theme, cx) };
                deferred(
                    anchored().position(*position).snap_to_window().child(
                        menu_surface(&theme)
                            .w(px(184.))
                            .on_mouse_down_out(cx.listener(|panel, _, _, cx| {
                                panel.all.row_menu = None;
                                panel.all.kind_menu = false;
                                cx.notify();
                            }))
                            .children(items),
                    ),
                )
            }))
            .into_any_element()
    }

    #[cfg(test)]
    pub(crate) fn rows_for_test(&self) -> Vec<(&str, u32, IconName)> {
        self.rows.iter().map(|row| (row.key.as_str(), row.notes, kind_icon(row.kind))).collect()
    }
}

/// What a right click on the row of `key` offers.
fn actions(key: &str, notes: u32, theme: &Theme, cx: &mut Context<PropertiesPanel>) -> Vec<Stateful<Div>> {
    let rename = key.to_owned();
    vec![
        menu_item("properties-all-rename".to_owned(), "Rename…", theme.text, theme).on_click(cx.listener(
            move |panel, _, _, cx| {
                panel.all.row_menu = None;
                cx.emit(AllPropertiesEvent::Rename(rename.clone(), notes));
                cx.notify();
            },
        )),
        menu_item("properties-all-kind".to_owned(), "Change kind…", theme.text, theme).on_click(cx.listener(
            |panel, _, _, cx| {
                panel.all.kind_menu = true;
                cx.notify();
            },
        )),
        menu_item("properties-all-undo".to_owned(), "Undo last change", theme.text, theme).on_click(cx.listener(
            |panel, _, _, cx| {
                panel.all.row_menu = None;
                panel.all.kind_menu = false;
                cx.emit(AllPropertiesEvent::Undo);
                cx.notify();
            },
        )),
    ]
}

/// The kinds the row of `key` can be changed to.
fn kinds(key: &str, theme: &Theme, cx: &mut Context<PropertiesPanel>) -> Vec<Stateful<Div>> {
    property_kind::ALL
        .iter()
        .map(|kind| {
            let key = key.to_owned();
            let to = *kind;
            menu_item(format!("properties-all-kind-{}", to.slug()), to.label(), theme.text, theme).on_click(
                cx.listener(move |panel, _, _, cx| {
                    panel.all.row_menu = None;
                    panel.all.kind_menu = false;
                    cx.emit(AllPropertiesEvent::ChangeKind { key: key.clone(), to });
                    cx.notify();
                }),
            )
        })
        .collect()
}

fn kind_icon(kind: Option<PropertyKind>) -> IconName {
    match kind {
        Some(PropertyKind::Text) => IconName::CaseSensitive,
        Some(PropertyKind::List) => IconName::ListUnordered,
        Some(PropertyKind::Number) => IconName::ListOrdered,
        Some(PropertyKind::Checkbox) => IconName::Checklist,
        Some(PropertyKind::Date | PropertyKind::DateTime) => IconName::Calendar,
        Some(PropertyKind::Other) => IconName::Code,
        None => IconName::Question,
    }
}

fn query(key: &str) -> String {
    if key.is_empty() || key.chars().any(|c| c.is_whitespace() || matches!(c, ':' | ']' | '"')) {
        format!(r#"["{}"]"#, key.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        format!("[{key}]")
    }
}

fn row(property: &PropertyCount, panel: &WeakEntity<PropertiesPanel>, theme: &Theme) -> Stateful<Div> {
    let panel = panel.clone();
    let menu_panel = panel.clone();
    let key = property.key.clone();
    let (menu_key, notes) = (key.clone(), property.notes);
    let hover = theme.surface_hover;
    named(
        div().flex().items_center().gap_1().w_full().h(px(26.)).pl(px(8.)).pr(px(12.)).rounded(RADIUS_S),
        format!("properties-all-row-{key}"),
    )
    .cursor_pointer()
    .hover(move |style| style.bg(hover))
    .child(icon(kind_icon(property.kind)).size(px(14.)).text_color(theme.text_faint))
    .child(div().flex_1().min_w_0().truncate().text_color(theme.text_muted).child(key.clone()))
    .child(div().flex_none().text_size(FONT_UI_SMALLER).text_color(theme.text_faint).child(property.notes.to_string()))
    .on_click(move |_, _, cx| {
        panel.update(cx, |_, cx| cx.emit(AllPropertiesEvent::Search(query(&key)))).ok();
    })
    .on_mouse_down(MouseButton::Right, move |event, _, cx| {
        cx.stop_propagation();
        menu_panel
            .update(cx, |panel, cx| {
                panel.all.row_menu = Some((event.position, menu_key.clone(), notes));
                panel.all.kind_menu = false;
                cx.notify();
            })
            .ok();
    })
}
