use super::*;
use gpui::{AnyView, ClipboardItem, Keystroke, Modifiers, TestAppContext, VisualTestContext, point, size};
use olivin_core::VaultPath;
use std::{cell::RefCell, rc::Rc};

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 13).unwrap()
}
fn reference(line: usize) -> TaskRef {
    TaskRef { path: VaultPath::new("Tasks.md").unwrap(), line, text: format!("- [ ] {line}") }
}
fn open(cx: &mut TestAppContext, source: Option<TaskRef>) -> (Entity<TaskDialog>, &mut VisualTestContext) {
    cx.update(|cx| {
        olivin_ui::init(cx);
        olivin_editor::init(cx);
    });
    let (view, cx) =
        cx.add_window_view(|_, cx| TaskDialog::new(source, TaskLine::default(), &StatusSet::default(), today(), cx));
    cx.simulate_resize(size(px(900.), px(800.)));
    cx.update(|window, cx| view.read(cx).focus_handle(cx).focus(window));
    paint(&view, cx);
    (view, cx)
}
fn paint(view: &Entity<TaskDialog>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(900.), px(800.)), |_, _| AnyView::from(view.clone()));
    cx.update(|window, _| window.refresh());
}
fn click(view: &Entity<TaskDialog>, cx: &mut VisualTestContext, name: &'static str) {
    let p = cx.debug_bounds(name).unwrap().center();
    cx.simulate_click(p, Modifiers::none());
    paint(view, cx);
}
fn events(view: &Entity<TaskDialog>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<TaskEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, cx| cx.subscribe(view, move |_, e: &TaskEvent, _| sink.borrow_mut().push(e.clone())).detach());
    log
}

#[gpui::test]
fn create_preserves_markup_and_flattens_paste(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, None);
    let log = events(&view, cx);
    click(&view, cx, "resize");
    assert!(cx.debug_bounds("input-Description").unwrap().size.height > px(100.));
    click(&view, cx, "resize");
    click(&view, cx, "input-Description");
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("#task\n[[Book]]".into())));
    cx.simulate_keystrokes("secondary-v");
    paint(&view, cx);
    click(&view, cx, "Priority");
    cx.simulate_keystrokes("left right tab");
    paint(&view, cx);
    cx.simulate_input("every week");
    paint(&view, cx);
    click(&view, cx, "input-Estimate");
    cx.simulate_input("1h30m");
    paint(&view, cx);
    cx.simulate_keystrokes("enter");
    paint(&view, cx);
    let [TaskEvent::Create(task)] = &log.borrow()[..] else { panic!("no create") };
    assert_eq!(task.description, "#task [[Book]]");
    assert_eq!(task.priority, Level::Low);
    assert_eq!(task.estimate, Some(90));
    assert_eq!(task.recurrence.as_deref(), Some("every week"));
}

struct DragHost(Entity<TaskDialog>);

impl Render for DragHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone()).child(
            div()
                .absolute()
                .top(px(100.))
                .left(px(200.))
                .size(px(44.))
                .id("drag-text")
                .debug_selector(|| "drag-text".into())
                .on_drag(String::from("[[Read]]\r\n#book"), |_, _, _, cx| cx.new(|_| Description)),
        )
    }
}

#[gpui::test]
fn drop_flattens_multiline_description(cx: &mut TestAppContext) {
    cx.update(olivin_editor::init);
    let (host, cx) = cx.add_window_view(|_, cx| {
        DragHost(cx.new(|cx| TaskDialog::new(None, TaskLine::default(), &StatusSet::default(), today(), cx)))
    });
    let view = host.read_with(cx, |host, _| host.0.clone());
    cx.simulate_resize(size(px(900.), px(800.)));
    cx.draw(point(px(0.), px(0.)), size(px(900.), px(800.)), |_, _| AnyView::from(host.clone()));
    cx.update(|window, _| window.refresh());
    drag(cx, "drag-text", "input-Description");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, cx| v.text(Description, cx).to_owned()), "[[Read]] #book");
}

fn drag(cx: &mut VisualTestContext, source: &'static str, target: &'static str) {
    let from = cx.debug_bounds(source).unwrap().center();
    let to = cx.debug_bounds(target).unwrap().center();
    let mods = Modifiers::none();
    cx.simulate_mouse_move(from, None, mods);
    cx.simulate_mouse_down(from, MouseButton::Left, mods);
    cx.simulate_mouse_move(point(from.x + px(12.), from.y), MouseButton::Left, mods);
    cx.simulate_mouse_move(to, MouseButton::Left, mods);
    cx.simulate_mouse_up(to, MouseButton::Left, mods);
}

#[gpui::test]
fn edit_dates_status_history_and_invalid_input(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, Some(reference(2)));
    let log = events(&view, cx);
    click(&view, cx, "Status");
    assert_eq!(view.read_with(cx, |v, cx| v.text(Done, cx).to_string()), today().to_string());
    click(&view, cx, "today-Start");
    click(&view, cx, "next-Start");
    click(&view, cx, "previous-Start");
    click(&view, cx, "input-Scheduled");
    cx.simulate_input("jan 2 14:30");
    paint(&view, cx);
    click(&view, cx, "input-Due");
    cx.simulate_input("invalid");
    paint(&view, cx);
    click(&view, cx, "apply");
    assert!(log.borrow().is_empty());
    assert!(view.read_with(cx, |v, _| v.error.is_some()));
    click(&view, cx, "input-Due");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("tm ");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, cx| v.text(Due, cx).to_string()), "2026-12-14");
    click(&view, cx, "input-Done");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("yd ");
    paint(&view, cx);
    click(&view, cx, "apply");
    let [TaskEvent::Edit(r, t)] = &log.borrow()[..] else { panic!("no edit") };
    assert_eq!(r, &reference(2));
    assert_eq!(t.status, 'x');
    assert_eq!(t.done, today().pred_opt());
    assert_eq!(t.start, Some(today()));
    assert_eq!(t.scheduled, NaiveDate::from_ymd_opt(2027, 1, 2));
    assert_eq!(t.times.get(&line::DateField::Scheduled).unwrap().to_string(), "14:30:00");
    assert_eq!(t.due, today().succ_opt());
}

#[gpui::test]
fn cancel_close_escape_and_outside_do_not_save(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, None);
    let log = events(&view, cx);
    let dismissed = Rc::new(RefCell::new(0));
    let sink = dismissed.clone();
    cx.update(|_, cx| cx.subscribe(&view, move |_, _: &DismissEvent, _| *sink.borrow_mut() += 1).detach());
    cx.simulate_keystrokes("escape");
    paint(&view, cx);
    click(&view, cx, "cancel");
    click(&view, cx, "close");
    cx.simulate_click(point(px(10.), px(10.)), Modifiers::none());
    paint(&view, cx);
    assert_eq!(*dismissed.borrow(), 4);
    assert!(log.borrow().is_empty());
}

fn shortcut(cx: &mut VisualTestContext) {
    let mut keystroke = Keystroke::parse("alt-u").unwrap();
    keystroke.modifiers.control = cfg!(target_os = "macos");
    cx.simulate_event(KeyDownEvent { keystroke, is_held: false });
}

#[gpui::test]
fn customize_drag_keyboard_groups_shortcuts_and_reset(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, None);
    shortcut(cx);
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.active), Due);
    click(&view, cx, "gear");
    shortcut(cx);
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.active), Due);
    drag(cx, "move-Start", "move-Task");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.layout.order.clone()), Layout::default().order);
    click(&view, cx, "shortcuts");
    click(&view, cx, "move-Task");
    cx.simulate_keystrokes("down");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.layout.order.first().copied()), Some(Dates));
    click(&view, cx, "move-Start");
    cx.simulate_keystrokes("down tab shift-tab");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.active), Start);
    drag(cx, "move-Start", "move-Due");
    paint(&view, cx);
    assert!(cx.debug_bounds("move-Start").unwrap().center().y > cx.debug_bounds("move-Due").unwrap().center().y);
    click(&view, cx, "gear");
    shortcut(cx);
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.active), Start);
    cx.simulate_keystrokes("shift-tab");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.active), Due);
    click(&view, cx, "gear");
    click(&view, cx, "reset");
    assert_eq!(view.read_with(cx, |v, _| v.layout.order.clone()), Layout::default().order);
}

#[gpui::test]
fn create_cannot_mutate_another_line(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, None);
    let log = events(&view, cx);
    view.update(cx, |v, cx| {
        v.set_candidates(vec![(reference(1), line::create("Other", "", today(), &line::Settings::default()))], cx)
    });
    paint(&view, cx);
    click(&view, cx, "input-Description");
    cx.simulate_input("First");
    paint(&view, cx);
    click(&view, cx, "input-After");
    cx.simulate_input("Other");
    paint(&view, cx);
    click(&view, cx, "After-0");
    click(&view, cx, "apply");
    assert!(log.borrow().is_empty());
    assert!(view.read_with(cx, |v, _| v.error.as_ref().unwrap().contains("Create this task first")));
}

#[gpui::test]
fn picker_sorts_nearby_and_commits_both_edges_atomically(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, Some(reference(5)));
    let log = events(&view, cx);
    let tasks = [1, 5, 6]
        .map(|n| (reference(n), line::create(&format!("Choose books {n}"), "", today(), &line::Settings::default())));
    view.update(cx, |v, cx| v.set_candidates(tasks.to_vec(), cx));
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.candidates.first().unwrap().0.clone()), reference(6));
    click(&view, cx, "input-Before");
    cx.simulate_input("BOO ch");
    paint(&view, cx);
    click(&view, cx, "Before-0");
    click(&view, cx, "Before-0");
    assert!(view.read_with(cx, |v, _| v.changes.is_empty()));
    click(&view, cx, "input-Before");
    cx.simulate_input("6");
    paint(&view, cx);
    click(&view, cx, "Before-0");
    cx.simulate_keystrokes("tab");
    paint(&view, cx);
    cx.simulate_input("1");
    paint(&view, cx);
    click(&view, cx, "After-1");
    click(&view, cx, "apply");
    let [TaskEvent::EditLines(edits)] = &log.borrow()[..] else { panic!("no batch: {:?}", log.borrow()) };
    let [(r, own), (_, before), (_, after)] = &edits[..] else { panic!("wrong edits") };
    assert_eq!(r, &reference(5));
    assert_eq!(own.depends_on.first(), before.id.as_ref());
    assert_eq!(after.depends_on.first(), own.id.as_ref());
    assert!(own.id.is_some() && before.id.is_some());
}
