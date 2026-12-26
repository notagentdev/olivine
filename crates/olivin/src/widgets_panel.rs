//! The panel "Widgets": the library of the vault, and what is done with a widget: new, open, insert, duplicate, delete.
//! Contract: `docs/contracts.md`, "Stage 22", "olivin (the app): the library". Look: `docs/design.md`, "Widgets".

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, Entity, EntityId, MouseButton, MouseDownEvent, Pixels, Point,
    SharedString, Stateful, Window, canvas, div, prelude::*, px,
};
use olivin_core::{Edit, VaultPath};
use olivin_editor::{Editor, EditorEvent};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, Theme, icon, icon_button, theme, tooltip};

use super::note_menu::{menu_item, menu_surface};
use super::{Tab, TabKind, Target, Workspace};
use crate::commands::actions;
use crate::named;
use crate::sidebar::menu_at;

/// What the notice says when a widget is asked for and no agent is ready.
pub(super) const NO_AGENT: &str =
    "An agent makes the widgets: install Claude Code, Codex or notagent-lite and turn it on here";

const HEAD_HEIGHT: f32 = 40.;
const FIELD_HEIGHT: f32 = 28.;
const ROW_HEIGHT: f32 = 28.;
const PADDING: f32 = 8.;
const MENU: [&str; 4] = ["Open", "Insert into note", "Duplicate", "Delete"];

#[derive(Default)]
pub(super) struct Library {
    /// The filter field, made with the first frame of the panel.
    field: RefCell<Option<Entity<Editor>>>,
    /// The widget whose menu is open, and where the menu sits in the panel.
    menu: Option<(VaultPath, Point<Pixels>)>,
    /// Where the panel was last drawn, in window coordinates.
    area: Rc<RefCell<Bounds<Pixels>>>,
    /// The widgets a conversation made and `show_new_widgets` has shown.
    pub(super) shown: HashSet<(EntityId, VaultPath)>,
}

impl Library {
    /// Whether a menu of the panel lies over the content.
    pub(super) fn covers_content(&self) -> bool {
        self.menu.is_some()
    }
}

impl Workspace {
    /// The widgets of the vault, by name.
    pub(super) fn widget_files(&self) -> Vec<VaultPath> {
        self.session
            .entries()
            .iter()
            .filter(|entry| !entry.is_dir && olivin_widgets::is_widget(&entry.path))
            .map(|entry| entry.path.clone())
            .collect()
    }

    fn widget_filter(&self, cx: &mut Context<Self>) -> Entity<Editor> {
        let mut slot = self.library.field.borrow_mut();
        slot.get_or_insert_with(|| {
            let field = cx.new(|cx| Editor::single_line(String::new(), "Filter widgets", cx));
            cx.subscribe(&field, |_, _, event: &EditorEvent, cx| {
                if matches!(event, EditorEvent::Changed) {
                    cx.notify();
                }
            })
            .detach();
            field
        })
        .clone()
    }

    /// The rows of the list: the widgets whose name holds what the field says, by name.
    fn shown_widgets(&self, cx: &mut Context<Self>) -> Vec<VaultPath> {
        let filter = self.widget_filter(cx).read(cx).text().trim().to_lowercase();
        let mut shown: Vec<_> = self
            .widget_files()
            .into_iter()
            .filter(|path| filter.is_empty() || path.stem().to_lowercase().contains(&filter))
            .collect();
        shown.sort_by_key(|path| (path.stem().to_lowercase(), path.as_str().to_owned()));
        shown
    }

    pub(super) fn widgets_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme(cx).clone();
        let field = self.widget_filter(cx);
        let all = self.widget_files();
        let shown = self.shown_widgets(cx);
        let body = if all.is_empty() {
            self.empty_widgets(&colors, cx)
        } else if shown.is_empty() {
            named(div().p(px(12.)), "widgets-none")
                .text_color(colors.text_faint)
                .child("No widgets match")
                .into_any_element()
        } else {
            let active = self.active_file();
            let rows = shown.iter().enumerate().map(|(index, path)| {
                let runs = self.background_widgets.runs_any(path);
                widget_row(index, path, active.as_ref() == Some(path), runs, &colors, cx)
            });
            named(div().flex_1().min_h(px(0.)).px(px(PADDING)), "widgets-list")
                .overflow_y_scroll()
                .children(rows)
                .into_any_element()
        };
        let area = self.library.area.clone();
        named(div(), "widgets-panel")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(colors.surface)
            .text_color(colors.text)
            .text_size(FONT_UI_SMALL)
            .overflow_hidden()
            .child(
                canvas(move |bounds, _, _| *area.borrow_mut() = bounds, |_, _, _, _: &mut App| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                named(div(), "widgets-head")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .h(px(HEAD_HEIGHT))
                    .px(px(PADDING))
                    .child(
                        icon_button("widgets-add", IconName::Add, cx)
                            .debug_selector(|| "widgets-add".to_owned())
                            .tooltip(tooltip("New widget"))
                            .on_click(cx.listener(|this, _, window, cx| this.new_widget(window, cx))),
                    ),
            )
            .when(!all.is_empty(), |panel| {
                panel.child(
                    div().flex_none().px(px(PADDING)).pb(px(PADDING)).child(
                        named(div(), "widgets-field")
                            .flex()
                            .items_center()
                            .h(px(FIELD_HEIGHT))
                            .px(px(PADDING))
                            .rounded(RADIUS_S)
                            .bg(colors.background)
                            .border_1()
                            .border_color(colors.border)
                            .child(field),
                    ),
                )
            })
            .child(body)
            .children(self.library_menu(&colors, cx))
            .into_any_element()
    }

    /// No widgets in the vault: what they are for, and the way to the first one.
    fn empty_widgets(&self, colors: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let ready = self.agents_ready();
        let (sentence, label) = if ready {
            (
                "An agent builds small tools for your vault: a habit tracker, a packing list, a chart of your notes.",
                "New widget",
            )
        } else {
            ("An agent makes the widgets. Install Claude Code, Codex or notagent-lite and turn it on.", "Open settings")
        };
        let button = named(div(), "widgets-empty-button")
            .flex()
            .items_center()
            .justify_center()
            .h(px(FIELD_HEIGHT))
            .px(px(12.))
            .rounded(RADIUS_S)
            .bg(colors.accent)
            .text_color(colors.on_accent)
            .cursor_pointer()
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| {
                if ready { this.new_widget(window, cx) } else { this.open_agent_settings(window, cx) }
            }));
        named(div(), "widgets-empty")
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .p(px(16.))
            .text_center()
            .child(icon(IconName::Extensions).size(px(32.)).text_color(colors.text_faint))
            .child(div().text_color(colors.text_muted).child("No widgets yet"))
            .child(div().text_color(colors.text_muted).child(sentence))
            .child(button)
            .into_any_element()
    }

    /// The menu of a row, over the panel.
    fn library_menu(&self, colors: &Theme, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (_, at) = self.library.menu.as_ref()?;
        let items = MENU.iter().enumerate().map(|(item, label)| {
            menu_item(format!("library-menu-{item}"), *label, colors.text, colors)
                .on_click(cx.listener(move |this, _, window, cx| this.choose_widget_menu(item, window, cx)))
        });
        Some(
            named(menu_surface(colors).absolute().left(at.x).top(at.y), "library-menu")
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.library.menu = None;
                    cx.notify();
                }))
                .children(items),
        )
    }

    fn open_widget_menu(&mut self, path: &VaultPath, position: Point<Pixels>, cx: &mut Context<Self>) {
        let at = menu_at(position, *self.library.area.borrow(), MENU.len());
        self.library.menu = Some((path.clone(), at));
        cx.notify();
    }

    fn choose_widget_menu(&mut self, item: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, _)) = self.library.menu.take() else { return };
        match item {
            0 => self.open_path(&path, window, cx),
            1 => self.insert_widget(&path, window, cx),
            2 => self.duplicate_widget(&path, window, cx),
            _ => self.delete_path(&path, window, cx),
        }
        cx.notify();
    }

    /// `widget:new`: a new conversation that starts "Make a widget: "; without an agent that is ready, the settings.
    pub(super) fn new_widget(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agents_ready() {
            self.open_agent_settings(window, cx);
            return self.report(NO_AGENT, cx);
        }
        self.new_agent(window, cx);
        self.ask_agent("Make a widget: ", window, cx);
    }

    /// The note the link goes into: the one in the active tab, else the one that was active last.
    fn widget_note(&self) -> Option<(VaultPath, Entity<Editor>)> {
        let editor = |path: &VaultPath| {
            self.tabs.iter().find_map(|tab| match tab {
                Tab { target: Target::File(file), kind: TabKind::Note(editor), .. } if file == path => {
                    Some(editor.clone())
                }
                _ => None,
            })
        };
        self.active_note()
            .into_iter()
            .chain(self.history.recent().filter_map(Target::path).cloned())
            .find_map(|path| editor(&path).map(|editor| (path, editor)))
    }

    /// Puts `![[Name.widget]]` on a line of its own at the caret of the note that is active or was active last.
    pub(super) fn insert_widget(&mut self, path: &VaultPath, _window: &mut Window, cx: &mut Context<Self>) {
        let Some((from, editor)) = self.widget_note() else {
            return self.report("Open a note to put the widget into", cx);
        };
        let link = if self.use_wikilinks {
            format!("![[{}]]", path.file_name())
        } else {
            let link = olivin_index::NewLink { embed: true, ..self.new_link() };
            self.session.index().link_markup(path, &from, &link)
        };
        editor.update(cx, |editor, cx| {
            let at = editor.cursor();
            let text = editor.text();
            let before = text.get(..at).unwrap_or_default();
            let after = text.get(at..).unwrap_or_default();
            let lead = if before.is_empty() || before.ends_with('\n') { "" } else { "\n" };
            let trail = if after.is_empty() || after.starts_with('\n') { "" } else { "\n" };
            let text = format!("{lead}{link}{trail}");
            editor.edit(&Edit { range: at..at, text }, cx);
        });
    }

    /// Makes a copy with an empty state and opens it: only the HTML is copied.
    pub(super) fn duplicate_widget(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>) {
        self.duplicate_file(path, window, cx);
    }

    pub(super) fn widget_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &actions::ShowAlerts, window, cx| this.open_alerts(window, cx)))
            .on_action(cx.listener(|this, _: &actions::NewWidget, window, cx| this.new_widget(window, cx)))
            .on_action(cx.listener(|this, _: &actions::ShowWidgets, window, cx| {
                this.show_panel(super::panels::PanelKind::Widgets, window, cx);
            }))
    }
}

/// One row: the icon, the name with the mark of the background, the folder; under the pointer the buttons "Insert into
/// note" and the menu.
fn widget_row(
    index: usize,
    path: &VaultPath,
    selected: bool,
    runs: bool,
    colors: &Theme,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let group = SharedString::from(format!("widget-group-{index}"));
    let hover = colors.surface_hover;
    let folder = path.parent().filter(|folder| folder.as_str() != olivin_widgets::FOLDER);
    let (open, insert, more, menu) = (path.clone(), path.clone(), path.clone(), path.clone());
    named(
        div()
            .relative()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .h(px(ROW_HEIGHT))
            .px(px(6.))
            .rounded(RADIUS_S)
            .cursor_pointer(),
        format!("widget-row-{index}"),
    )
    .group(group.clone())
    .when(selected, |row| row.bg(hover))
    .hover(move |style| style.bg(hover))
    .child(icon(IconName::Extensions).size(px(14.)).text_color(colors.text_faint))
    .child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .child(div().min_w_0().truncate().child(path.stem().to_owned()))
            .when(runs, |name| {
                name.child(
                    named(div().flex_none(), format!("widget-background-{index}"))
                        .child(icon(IconName::CircleSmallFilled).size(px(10.)).text_color(colors.accent_text))
                        .tooltip(tooltip("Runs in the background")),
                )
            }),
    )
    .children(folder.map(|folder| {
        div()
            .flex_none()
            .text_color(colors.text_faint)
            .group_hover(group.clone(), |style| style.opacity(0.))
            .child(folder.as_str().to_owned())
    }))
    .child(
        div()
            .absolute()
            .right(px(4.))
            .top_0()
            .h_full()
            .flex()
            .items_center()
            .bg(hover)
            .opacity(0.)
            .group_hover(group, |style| style.opacity(1.))
            .child(
                icon_button(("widget-insert", index), IconName::Note, cx)
                    .debug_selector(move || format!("widget-insert-{index}"))
                    .tooltip(tooltip("Insert into note"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.insert_widget(&insert, window, cx);
                    })),
            )
            .child(
                icon_button(("widget-more", index), IconName::Ellipsis, cx)
                    .debug_selector(move || format!("widget-more-{index}"))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_widget_menu(&more, event.position(), cx);
                    })),
            ),
    )
    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
        if event.modifiers().secondary() {
            this.open_menu_tab(&open, window, cx);
        } else {
            this.open_path(&open, window, cx);
        }
    }))
    .on_mouse_down(
        MouseButton::Right,
        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            this.open_widget_menu(&menu, event.position, cx);
        }),
    )
}

#[cfg(test)]
#[path = "widgets_panel_tests.rs"]
mod tests;
