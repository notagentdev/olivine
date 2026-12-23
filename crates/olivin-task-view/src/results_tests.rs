use std::cell::RefCell;

use gpui::{AnyView, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point, size};
use olivin_core::VaultPath;
use olivin_tasks::Dialect;

use super::*;

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 13).unwrap()
}

fn item(line: usize, text: &str) -> TaskItem {
    let mut item =
        TaskItem::new(line::parse(text, Dialect::Emoji, "").unwrap(), VaultPath::new("Tasks.md").unwrap(), line);
    item.markdown = text.into();
    item.heading = Some("Work".into());
    item
}

struct Ui<'a> {
    view: Entity<ResultsView>,
    cx: &'a mut VisualTestContext,
    log: Rc<RefCell<Vec<TaskEvent>>>,
}

fn open<'a>(cx: &'a mut TestAppContext, source: &str, tasks: &[TaskItem]) -> Ui<'a> {
    cx.update(|app| {
        olivin_ui::init(app);
        olivin_editor::init(app);
    });
    let query = query::parse(source, &query::Defaults { today: today(), ..Default::default() }).unwrap();
    let results = query.run(tasks, &query::Context::default());
    let (view, cx) = cx.add_window_view(|_, cx| ResultsView::new(results, query.layout, today(), cx));
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| {
        app.subscribe(&view, move |_, event: &TaskEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    cx.simulate_resize(size(px(960.), px(500.)));
    let mut ui = Ui { view, cx, log };
    ui.draw();
    ui
}

impl Ui<'_> {
    fn draw(&mut self) {
        self.cx.draw(point(px(0.), px(0.)), size(px(960.), px(500.)), |_, _| AnyView::from(self.view.clone()));
        self.cx.update(|window, _| window.refresh());
    }
    fn at(&mut self, selector: &'static str) -> Point<Pixels> {
        self.cx.debug_bounds(selector).unwrap_or_else(|| panic!("missing {selector}")).center()
    }
    fn click(&mut self, selector: &'static str) {
        let at = self.at(selector);
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.cx.simulate_click(at, Modifiers::none());
        self.draw();
    }
    fn right(&mut self, selector: &'static str) {
        let at = self.at(selector);
        self.cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        self.cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        self.draw();
    }
    fn copy(&mut self) -> String {
        self.click("copy");
        self.cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap())
    }
    fn drag(&mut self) {
        let from = self.at("task:1");
        let to = self.at("column:1");
        let mods = Modifiers::none();
        self.cx.simulate_mouse_move(from, None, mods);
        self.cx.simulate_mouse_down(from, MouseButton::Left, mods);
        self.cx.simulate_mouse_move(point(from.x + px(12.), from.y), MouseButton::Left, mods);
        self.cx.simulate_mouse_move(to, MouseButton::Left, mods);
        self.draw();
        self.cx.simulate_mouse_up(to, MouseButton::Left, mods);
        self.draw();
    }
}

#[gpui::test]
fn fold_and_expand_indented_lines(cx: &mut TestAppContext) {
    let mut task = item(7, "- [ ] Review");
    task.continuation = vec!["  notes".into(), "  - detail".into()];
    let mut ui = open(cx, "", &[task]);
    assert!(ui.cx.debug_bounds("continuation").is_none());
    ui.click("fold");
    assert!(ui.cx.debug_bounds("continuation").is_some());
    ui.click("fold");
    ui.cx.read(|app| assert!(ui.view.read(app).expanded.is_empty()));
    assert!(ui.log.borrow().is_empty());
}

#[gpui::test]
fn checkbox_status_edit_and_backlink_keep_source(cx: &mut TestAppContext) {
    let task = item(7, "* [/] Review #work");
    let source = TaskRef { path: task.path.clone(), line: 7, text: task.markdown.clone() };
    let mut ui = open(cx, "", std::slice::from_ref(&task));
    ui.click("box");
    ui.right("box");
    ui.click("choice:[-] Cancelled");
    ui.click("edit");
    let at = ui.at("backlink");
    ui.cx.simulate_click(at, Modifiers::secondary_key());
    ui.draw();
    assert_eq!(
        *ui.log.borrow(),
        vec![
            TaskEvent::Toggle(source.clone()),
            TaskEvent::SetStatus(source.clone(), '-'),
            TaskEvent::Edit(source, task.task),
            TaskEvent::Open { path: task.path, line: Some(7), new_tab: true }
        ]
    );
}

#[gpui::test]
fn filter_and_copy_grouped_tree_or_diagnostics(cx: &mut TestAppContext) {
    let mut note = item(2, "- [ ] Details");
    note.list_item = true;
    note.markdown = "  - Details".into();
    note.parent = Some(1);
    let mut child = item(3, "    - [x] Child");
    child.parent = Some(2);
    let mut ui = open(
        cx,
        "not done\nshow tree\ngroup by heading\ngroup by tags\nshow group count\nhide nested backlink",
        &[item(1, "- [ ] Alpha #one #two"), note, child, item(4, "- [ ] Beta #one")],
    );
    assert!(ui.copy().contains("Beta"));
    ui.click("filter");
    ui.cx.simulate_input("LpH");
    ui.draw();
    let tree = "- [ ] Alpha #one #two\n    - Details\n        - [x] Child";
    assert_eq!(ui.copy(), format!("# Work\n## #one\n{tree}\n## #two\n{tree}"));
    assert_eq!(ui.view.read_with(ui.cx, |view, cx| view.visible(cx).total), 1);
    let errors = query::parse("bad instruction", &Default::default()).unwrap_err();
    ui.view.update(ui.cx, |view, cx| view.set_errors(&errors, cx));
    ui.draw();
    assert_eq!(ui.copy(), query::diagnostics(&errors));
}

#[gpui::test]
fn hiding_toolbar_keeps_tasks_visible(cx: &mut TestAppContext) {
    let ui = open(cx, "hide toolbar", &[item(1, "- [ ] Review")]);
    assert!(ui.cx.debug_bounds("filter").is_none());
    assert!(ui.cx.debug_bounds("copy").is_none());
    assert!(ui.cx.debug_bounds("box").is_some());
}

#[gpui::test]
fn explained_results_keep_mixed_dialects_and_hide_edit_controls(cx: &mut TestAppContext) {
    let tasks = [
        item(1, "- [ ] A 🔺 🆔 a"),
        item(2, "- [ ] B ⏬ ⛔ a"),
        item(
            3,
            "- [ ] C [priority:: medium] [id:: c] [dependsOn:: a] [repeat:: every day] [onCompletion:: keep] [due:: 2026-12-13]",
        ),
    ];
    let mut ui = open(cx, "explain\nhide edit button", &tasks);
    assert!(ui.cx.debug_bounds("edit").is_none());
    let markdown = ui.copy();
    for t in tasks {
        assert!(markdown.contains(&t.markdown), "{markdown}");
    }
    ui.click("due date");
    ui.click("date-input");
    ui.cx.simulate_input("today");
    ui.draw();
    ui.click("choice:Set 2026-12-13");
    assert!(ui.log.borrow().is_empty());
}

#[gpui::test]
fn date_picker_history_and_removal_emit_changed_edits(cx: &mut TestAppContext) {
    let mut ui =
        open(cx, "short mode\nshow urgency", &[item(1, "- [ ] Work ⏫ 🔁 every week ➕ 2026-12-11 📅 2026-12-12")]);
    ui.click("due date");
    ui.click("date-input");
    ui.cx.simulate_input("tomorrow");
    ui.draw();
    ui.click("choice:Set 2026-12-14");
    ui.right("created date");
    ui.click("choice:2026-12-10");
    ui.right("due date");
    ui.click("choice:Remove");
    let log = ui.log.borrow();
    let [TaskEvent::Edit(_, pick), TaskEvent::Edit(_, history), TaskEvent::Edit(_, removed)] = log.as_slice() else {
        panic!("{log:?}")
    };
    assert_eq!(pick.due, today().succ_opt());
    assert_eq!(history.created, today().checked_sub_signed(TimeDelta::days(3)));
    assert_eq!(removed.due, None);
}

#[gpui::test]
fn postpone_click_right_click_and_hold(cx: &mut TestAppContext) {
    let mut ui = open(cx, "", &[item(1, "- [ ] Work ⏳ 2026-12-18 📅 2026-12-09")]);
    ui.click("postpone");
    ui.view.update(ui.cx, |view, cx| view.configure(StatusSet::default(), Postpone::ScheduledFirst, cx));
    ui.draw();
    ui.right("postpone");
    ui.click("choice:2026-12-24");
    let at = ui.at("postpone");
    ui.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    ui.cx.run_until_parked();
    ui.cx.executor().advance_clock(Duration::from_millis(550));
    ui.cx.run_until_parked();
    ui.draw();
    ui.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    ui.draw();
    ui.click("choice:Other date…");
    ui.click("close");
    assert!(ui.view.read_with(ui.cx, |view, _| view.menu.is_none()));
    assert!(
        matches!(ui.log.borrow().as_slice(), [TaskEvent::Postpone(_,a),TaskEvent::Postpone(_,b)] if Some(*a)==today().succ_opt() && Some(*b)==today().checked_add_signed(TimeDelta::days(11)))
    );
}

#[gpui::test]
fn priority_columns_drag_across_nested_groups(cx: &mut TestAppContext) {
    let mut ui =
        open(cx, "view columns by priority\ngroup by heading", &[item(1, "- [ ] A ⏫"), item(2, "- [ ] B 🔽")]);
    ui.drag();
    assert!(
        matches!(ui.log.borrow().as_slice(),[TaskEvent::Edit(source,task)] if source.line==1 && task.priority == Priority::Low)
    );
}

#[gpui::test]
fn date_column_drop_can_clear_date(cx: &mut TestAppContext) {
    let mut ui = open(cx, "view columns by due", &[item(1, "- [ ] A 📅 2026-12-01"), item(2, "- [ ] B")]);
    ui.drag();
    assert!(
        matches!(ui.log.borrow().as_slice(),[TaskEvent::Edit(source,task)] if source.line==1 && task.due.is_none())
    );
}

#[gpui::test]
fn computed_columns_are_read_only(cx: &mut TestAppContext) {
    let mut ui = open(cx, "view columns by status", &[item(1, "- [ ] A"), item(2, "- [x] B")]);
    ui.drag();
    assert!(ui.log.borrow().is_empty());
}
