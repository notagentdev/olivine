//! The focused overlay shared by base toolbar and layout menus.

use gpui::{EntityId, KeyDownEvent, Pixels, Point, anchored, deferred};
use olivin_base_view::BaseMenu;
use olivin_bases::map::LatLng;
use olivin_bases::model::{Direction, Sort, View};
use olivin_ui::icon;

use super::base_config::{Form, Pick};
use super::base_filters::Filters;
use super::base_toolbar::Bar;
use super::note_menu::{menu_item, menu_surface};
use super::*;
use crate::sidebar::MenuAction;

const SUMMARIES: [&str; 14] = [
    "Average",
    "Min",
    "Max",
    "Sum",
    "Range",
    "Median",
    "Stddev",
    "Earliest",
    "Latest",
    "Checked",
    "Unchecked",
    "Empty",
    "Filled",
    "Unique",
];

pub(super) enum Page {
    Context(BaseMenu),
    Summaries(String),
    Header { property: String, field: Entity<Editor> },
    Toolbar(Bar),
    Pick(Pick),
    Form(Form),
    Properties(Entity<Editor>),
    Filters(Filters),
}

pub(super) struct Menu {
    scroll: gpui::ScrollHandle,
    pub(super) owner: EntityId,
    pub(super) page: Page,
    position: Point<Pixels>,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
    _blur: Subscription,
}

pub(super) fn row(
    id: impl Into<String>,
    label: impl Into<SharedString>,
    checked: bool,
    cx: &mut Context<Workspace>,
    click: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div> {
    let colors = theme(cx);
    menu_item(id.into(), label, colors.text, colors)
        .when(checked, |item| {
            item.child(div().flex_1()).child(icon(IconName::Check).size(px(14.)).text_color(colors.accent_text))
        })
        .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
}

pub(super) fn heading(label: impl Into<SharedString>, colors: &Theme) -> Div {
    div().px_2().py_1().text_size(FONT_UI_SMALLER).text_color(colors.text_muted).child(label.into())
}

pub(super) fn field(id: impl Into<String>, editor: &Entity<Editor>, colors: &Theme) -> Stateful<Div> {
    named(
        div()
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .bg(colors.background)
            .border_1()
            .border_color(colors.border)
            .rounded(RADIUS_S),
        id.into(),
    )
    .child(editor.clone())
}

pub(super) fn input(text: String, placeholder: &'static str, cx: &mut Context<Workspace>) -> Entity<Editor> {
    cx.new(|cx| Editor::single_line(text, placeholder, cx))
}

impl Workspace {
    pub(super) fn open_base_menu(
        &mut self,
        owner: EntityId,
        page: Page,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        let blur = cx.on_focus_out(&focus, window, |this, _, _, cx| this.dismiss_base_menu(cx));
        let previous_focus = match self.base_menu.take() {
            Some(menu) => menu.previous_focus,
            None => window.focused(cx),
        };
        self.base_menu = Some(Menu {
            owner,
            page,
            position,
            focus: focus.clone(),
            previous_focus,
            _blur: blur,
            scroll: gpui::ScrollHandle::new(),
        });
        window.focus(&focus);
        cx.notify();
    }

    pub(super) fn base_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.base_menu {
            menu.page = page;
            cx.notify();
        }
    }

    pub(super) fn focus_base_menu(&self, window: &mut Window) {
        if let Some(menu) = &self.base_menu {
            window.focus(&menu.focus);
        }
    }

    pub(super) fn dismiss_base_menu(&mut self, cx: &mut Context<Self>) {
        if self.base_menu.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn base_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.base_menu.as_ref()?;
        let base = self.base(menu.owner)?;
        let colors = theme(cx).clone();
        let items = match &menu.page {
            Page::Toolbar(bar) => self.base_config_rows(menu.owner, base, *bar, cx),
            Page::Pick(pick) => self.base_pick_rows(menu.owner, base, *pick, cx),
            Page::Form(form) => Self::base_form_rows(menu.owner, form, cx),
            Page::Properties(search) => self.base_property_rows(menu.owner, base, search, cx),
            Page::Filters(filters) => self.base_filter_rows(filters, cx),
            Page::Context(BaseMenu::Column(property)) => Self::base_column_rows(menu.owner, property, cx),
            Page::Context(BaseMenu::Files(paths)) => self.base_file_rows(menu.owner, paths, cx),
            Page::Context(BaseMenu::Summary(property)) | Page::Summaries(property) => {
                Self::base_summary_rows(menu.owner, base, property, cx)
            }
            Page::Context(BaseMenu::Place { at, zoom }) => Self::base_place_rows(menu.owner, *at, *zoom, cx),
            Page::Context(BaseMenu::Marker { path, at }) => {
                let at = *at;
                let mut rows = self.base_file_rows(menu.owner, std::slice::from_ref(path), cx);
                rows.push(
                    row("base-map-copy", "Copy coordinates", false, cx, move |this, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(at.text()));
                        this.dismiss_base_menu(cx);
                    })
                    .into_any_element(),
                );
                rows
            }
            Page::Header { property, field: editor } => {
                let (owner, property, editor) = (menu.owner, property.clone(), editor.clone());
                vec![
                    heading("Rename header", &colors).into_any_element(),
                    field("base-header-name", &editor, &colors).into_any_element(),
                    row("base-header-save", "Save", false, cx, move |this, _, cx| {
                        let name = editor.read(cx).text().trim().to_owned();
                        this.edit_base(
                            owner,
                            |file, _| {
                                file.set_display_name(&property, &name);
                                Ok(())
                            },
                            cx,
                        );
                        this.dismiss_base_menu(cx);
                    })
                    .into_any_element(),
                ]
            }
        };
        let owner = menu.owner;
        let width = if matches!(menu.page, Page::Context(_) | Page::Summaries(_)) { 250. } else { 260. };
        let panel = named(menu_surface(&colors).w(px(width)).max_h(px(420.)).text_size(FONT_UI_SMALL), "base-menu")
            .track_focus(&menu.focus)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if this.base_undo_key(owner, event, window, cx) {
                    this.dismiss_base_menu(cx);
                    cx.stop_propagation();
                } else if event.keystroke.key == "escape" {
                    this.dismiss_base_menu(cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.dismiss_base_menu(cx)))
            .overflow_y_scroll()
            .track_scroll(&menu.scroll)
            .children(items);
        let panel = div().relative().child(panel).child(olivin_ui::scrollbar(
            "base-menu-bar",
            gpui::Axis::Vertical,
            &menu.scroll,
        ));
        Some(deferred(anchored().position(menu.position).snap_to_window().child(panel)).into_any_element())
    }

    pub(super) fn edit_base_view(&mut self, owner: EntityId, edit: impl FnOnce(&mut View), cx: &mut Context<Self>) {
        self.edit_base(
            owner,
            |file, shown| {
                if let Some(view) = file.views.get_mut(*shown) {
                    edit(view);
                }
                Ok(())
            },
            cx,
        );
    }

    pub(super) fn base_rename_header(&mut self, owner: EntityId, property: String, cx: &mut Context<Self>) {
        let name = self
            .base(owner)
            .and_then(|base| base.file.as_ref().ok())
            .and_then(|file| file.display_name(&property))
            .unwrap_or_else(|| property.strip_prefix("note.").unwrap_or(&property));
        let field = input(name.to_owned(), "Header", cx);
        self.base_page(Page::Header { property, field }, cx);
    }

    fn base_column_rows(owner: EntityId, property: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![];
        for (key, label, direction) in
            [("asc", "Sort ascending", Direction::Asc), ("desc", "Sort descending", Direction::Desc)]
        {
            let property = property.to_owned();
            rows.push(
                row(format!("base-column-{key}"), label, false, cx, move |this, _, cx| {
                    this.edit_base_view(
                        owner,
                        |view| {
                            view.sort.retain(|sort| sort.property != property);
                            view.sort.insert(0, Sort { property: property.clone(), direction });
                        },
                        cx,
                    );
                    this.dismiss_base_menu(cx);
                })
                .into_any_element(),
            );
        }
        let (summary, rename, hide) = (property.to_owned(), property.to_owned(), property.to_owned());
        rows.extend([
            row("base-column-summarize", "Summarize…", false, cx, move |this, _, cx| {
                this.base_page(Page::Summaries(summary.clone()), cx);
            })
            .into_any_element(),
            row("base-column-rename", "Rename header…", false, cx, move |this, _, cx| {
                this.base_rename_header(owner, rename.clone(), cx);
            })
            .into_any_element(),
            row("base-column-hide", "Hide", false, cx, move |this, _, cx| {
                this.edit_base_view(owner, |view| view.order.retain(|item| item != &hide), cx);
                this.dismiss_base_menu(cx);
            })
            .into_any_element(),
        ]);
        rows
    }

    fn base_place_rows(owner: EntityId, at: LatLng, zoom: f64, cx: &mut Context<Self>) -> Vec<AnyElement> {
        [
            row("base-map-new", "New note here", false, cx, move |this, window, cx| {
                this.dismiss_base_menu(cx);
                this.new_note_at(owner, at, window, cx);
            }),
            row("base-map-copy", "Copy coordinates", false, cx, move |this, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(at.text()));
                this.dismiss_base_menu(cx);
            }),
            row("base-map-center", "Set as centre", false, cx, move |this, _, cx| {
                this.edit_base_view(owner, |view| view.set_option_text("center", &format!("[{}]", at.text())), cx);
                this.dismiss_base_menu(cx);
            }),
            row("base-map-zoom", "Set as first zoom", false, cx, move |this, _, cx| {
                let zoom = (zoom * 10.).round() / 10.;
                this.edit_base_view(owner, |view| view.set_option_number("defaultZoom", zoom), cx);
                this.dismiss_base_menu(cx);
            }),
        ]
        .into_iter()
        .map(IntoElement::into_any_element)
        .collect()
    }

    fn base_summary_rows(
        owner: EntityId,
        base: &base_tab::BaseTab,
        property: &str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let selected = base
            .current()
            .and_then(|view| view.summaries.iter().find(|(key, _)| key == property))
            .map(|(_, name)| name.as_str());
        let custom =
            base.file.as_ref().ok().into_iter().flat_map(|file| file.summaries.iter().map(|(name, _)| name.as_str()));
        std::iter::once(None)
            .chain(SUMMARIES.into_iter().chain(custom).map(Some))
            .enumerate()
            .map(|(index, summary)| {
                let (property, choice) = (property.to_owned(), summary.map(str::to_owned));
                row(
                    format!("base-summary-{index}"),
                    summary.unwrap_or("None").to_owned(),
                    summary == selected,
                    cx,
                    move |this, _, cx| {
                        this.edit_base_view(
                            owner,
                            |view| {
                                view.summaries.retain(|(key, _)| key != &property);
                                if let Some(choice) = &choice {
                                    view.summaries.push((property.clone(), choice.clone()));
                                }
                            },
                            cx,
                        );
                        this.dismiss_base_menu(cx);
                    },
                )
                .into_any_element()
            })
            .collect()
    }

    fn base_file_rows(&self, owner: EntityId, paths: &[VaultPath], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let colors = theme(cx).clone();
        let mut rows = vec![];
        for (index, path) in paths.iter().enumerate() {
            if paths.len() > 1 {
                rows.push(heading(path.to_string(), &colors).into_any_element());
            }
            for (label, new_tab) in [("Open", false), ("Open in a new tab", true)] {
                let path = path.clone();
                rows.push(
                    row(format!("base-file-open-{index}-{new_tab}"), label, false, cx, move |this, window, cx| {
                        if new_tab {
                            if let Some(menu) = this.base_menu.take() {
                                if let Some(previous) = menu.previous_focus {
                                    window.focus(&previous);
                                } else {
                                    window.blur();
                                }
                            }
                            this.open_menu_tab(&path, window, cx);
                            cx.notify();
                        } else {
                            this.dismiss_base_menu(cx);
                            this.open_from_base(owner, &path, false, window, cx);
                        }
                    })
                    .into_any_element(),
                );
            }
            let actions = self.sidebar.read(cx).file_menu_actions(path);
            for (action_index, action) in actions.into_iter().enumerate() {
                if matches!(action, MenuAction::OpenNewTab(_)) {
                    continue;
                }
                let text = if matches!(action, MenuAction::Delete(_)) { colors.error } else { colors.text };
                rows.push(
                    menu_item(format!("base-file-item-{index}-{action_index}"), action.label(), text, &colors)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.dismiss_base_menu(cx);
                            this.sidebar.update(cx, |sidebar, cx| sidebar.choose(&action, window, cx));
                        }))
                        .into_any_element(),
                );
            }
        }
        rows
    }
}
