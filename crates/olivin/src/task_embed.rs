//! Task note views in Markdown fences. The editor rebuilds hosts when the task index changes.
use super::*;
use gpui::{WeakEntity, px};
use olivin_editor::HostView;

struct Block {
    kind: Kind,
    filters: Vec<(Field, String)>,
    errors: Vec<String>,
}

fn parse(source: &str) -> Block {
    let mut block = Block { kind: Kind::Kanban, filters: vec![], errors: vec![] };
    for (i, line) in source.lines().map(str::trim).filter(|line| !line.is_empty()).enumerate() {
        let Some((key, value)) = line.split_once(':') else {
            block.errors.push(line.into());
            continue;
        };
        let value = value.trim();
        let field = match key.trim() {
            "view" if i == 0 => {
                match value {
                    "board" => block.kind = Kind::Kanban,
                    "calendar" => block.kind = Kind::Calendar,
                    "agenda" => block.kind = Kind::Agenda,
                    "matrix" => block.kind = Kind::Matrix,
                    _ => block.errors.push(line.into()),
                }
                continue;
            }
            "status" => Field::Status,
            "priority" => Field::Priority,
            "project" => Field::Projects,
            "context" => Field::Contexts,
            "tag" => Field::Tags,
            "due" => Field::Due,
            _ => {
                block.errors.push(line.into());
                continue;
            }
        };
        block.filters.push((field, value.into()));
    }
    block
}

struct TaskEmbed {
    scroll: gpui::ScrollHandle,
    workspace: WeakEntity<Workspace>,
    block: Block,
    tab: Option<TaskTab>,
}

impl Workspace {
    pub(in crate::workspace) fn task_embed(source: &str, cx: &mut Context<Self>) -> HostView {
        let workspace = cx.weak_entity();
        let view =
            cx.new(|_| TaskEmbed { workspace, block: parse(source), tab: None, scroll: gpui::ScrollHandle::new() });
        HostView { view: view.into(), height: px(360.), fit: Some(px(0.)) }
    }
}

impl Render for TaskEmbed {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The host is built without a Window. Connect once when the editor first displays it.
        if self.tab.is_none() {
            self.tab = self
                .workspace
                .update(cx, |ws, cx| {
                    let tab = ws.task_view(self.block.kind, Some(&self.block.filters), window, cx);
                    ws.connect_task_tab(&tab, window, cx);
                    tab
                })
                .ok();
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .debug_selector(|| "tasknotes-view".into())
            .child(div().flex_1().min_h_0().children(self.tab.as_ref().map(|tab| document(tab, cx))))
            .when(!self.block.errors.is_empty(), |d| {
                d.relative()
                    .child(
                        div()
                            .id("tasknotes-errors")
                            .max_h(px(90.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .debug_selector(|| "tasknotes-errors".into())
                            .text_color(olivin_ui::theme(cx).error)
                            .children(
                                self.block
                                    .errors
                                    .iter()
                                    .map(|line| div().child(format!("Unknown tasknotes line: {line}"))),
                            ),
                    )
                    .child(olivin_ui::scrollbar("tasknotes-errors-bar", gpui::Axis::Vertical, &self.scroll))
            })
    }
}

#[cfg(test)]
#[path = "task_embed_tests.rs"]
mod tests;
