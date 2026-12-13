use super::Workspace;
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Window, div, prelude::*, px,
};
use olivin_editor::Editor;
use olivin_task_view::TaskEvent;
use olivin_tasks::query::{self, TaskItem};

pub(super) struct Search {
    field: Entity<Editor>,
    items: Vec<TaskItem>,
    query: query::Query,
    context: query::Context<'static>,
    fuzzy: bool,
    selected: usize,
}
impl EventEmitter<TaskEvent> for Search {}
impl EventEmitter<DismissEvent> for Search {}
impl Focusable for Search {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}
impl Search {
    pub fn new(workspace: &Workspace, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| Editor::single_line(String::new(), "Search open tasks…", cx));
        cx.observe(&field, |_, _, cx| cx.notify()).detach();
        let state = &workspace.tasks;
        let fuzzy = workspace
            .settings
            .as_ref()
            .and_then(|(_, s)| s.tasks.get("fuzzy"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        Self {
            field,
            items: state.index.items.clone(),
            query: query::parse("", &state.defaults).unwrap_or_default(),
            context: state.query_context(),
            fuzzy,
            selected: 0,
        }
    }
    fn hits(&self, cx: &App) -> Vec<&TaskItem> {
        self.query.quick_search(&self.items, &self.context, self.field.read(cx).text(), self.fuzzy)
    }
    fn open(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(item) = self.hits(cx).get(index) {
            cx.emit(TaskEvent::Open { path: item.path.clone(), line: Some(item.line), new_tab: false });
        }
    }
}
impl Render for Search {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = olivin_ui::theme(cx);
        let count = self.hits(cx).len();
        self.selected = self.selected.min(count.saturating_sub(1));
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .pt(px(80.))
            .occlude()
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => cx.emit(DismissEvent),
                    "enter" => this.open(this.selected, cx),
                    "up" => this.selected = this.selected.saturating_sub(1),
                    "down" => this.selected = (this.selected + 1).min(count.saturating_sub(1)),
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                div()
                    .w(px(560.))
                    .h_auto()
                    .flex_none()
                    .bg(colors.background)
                    .text_color(colors.text)
                    .p_3()
                    .rounded_lg()
                    .child(self.field.clone())
                    .children(self.hits(cx).into_iter().enumerate().skip(self.selected.saturating_sub(7)).take(8).map(
                        |(i, item)| {
                            div()
                                .id(i)
                                .p_1()
                                .cursor_pointer()
                                .when(i == self.selected, |row| row.bg(colors.surface_hover))
                                .child(item.markdown.clone())
                                .child(div().text_xs().text_color(colors.text_faint).child(format!(
                                    "{} · {}",
                                    item.path,
                                    item.heading.as_deref().unwrap_or_default()
                                )))
                                .on_click(cx.listener(move |this, _, _, cx| this.open(i, cx)))
                        },
                    )),
            )
    }
}
