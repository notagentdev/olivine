use super::*;
use crate::picker::PickerEvent;
use crate::ui_tests::{Fixture, opening, repaint, start, workspace};
use gpui::{Entity, TestAppContext, VisualTestContext};

fn second_window(first: AnyWindowHandle, cx: &TestAppContext) -> (AnyWindowHandle, Entity<Root>) {
    cx.read(|app| {
        let windows = app.windows();
        assert_eq!(windows.len(), 2);
        let second = windows.into_iter().find(|window| *window != first).unwrap();
        (second, second.downcast::<Root>().unwrap().entity(app).unwrap())
    })
}

fn activate(cx: &mut VisualTestContext) -> AnyWindowHandle {
    let handle = cx.update(|window, _| {
        window.activate_window();
        window.window_handle()
    });
    repaint(cx);
    handle
}

#[gpui::test]
fn new_window_shows_picker_and_reuses_an_open_vault(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let original = workspace(cx, &root);
    let first = activate(cx);
    let command = commands::find("app:new-window").unwrap();
    assert_eq!(command.key, None);
    cx.update(|window, app| window.dispatch_action((command.action)(), app));
    repaint(cx);
    let (second, other) = second_window(first, cx);
    let picker = cx.read(|app| other.read(app).picker_for_test().unwrap().clone());
    second.update(cx, |_, window, _| window.activate_window()).unwrap();
    repaint(cx);
    assert!(cx.read(|app| app.active_window() == Some(second)));
    picker.update(cx, |_, cx| cx.emit(PickerEvent::Open(fixture.root.join("."))));
    repaint(cx);
    assert_eq!(workspace(cx, &root), original);
    cx.read(|app| {
        assert_eq!(app.windows().len(), 2);
        assert!(app.active_window() == Some(first));
        assert_eq!(other.read(app).picker_for_test(), Some(&picker));
    });
}

#[gpui::test]
fn minimize_and_zoom_target_the_active_window(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, Launch::default());
    activate(cx);
    cx.dispatch_action(Minimize);
    cx.dispatch_action(Zoom);
    repaint(cx);
    cx.read(|app| assert_eq!(*root.read(app).title_bar.requests.borrow(), [Request::Minimize, Request::Zoom]));
}

#[test]
fn dock_lists_ten_recent_vaults_after_new_window() {
    let vaults: Vec<_> =
        (0..12).map(|i| KnownVault { path: PathBuf::from("vaults").join(i.to_string()), last_opened: i }).collect();
    let items = dock_menu(&vaults);
    let [MenuItem::Action { name, action, .. }, MenuItem::Separator, recent @ ..] = items.as_slice() else {
        panic!("missing Dock header")
    };
    assert_eq!(name.as_ref(), "New window");
    assert!(action.partial_eq(&NewWindow));
    assert_eq!(recent.len(), 10);
    for (item, vault) in recent.iter().zip(vaults.iter().rev()) {
        let MenuItem::Action { name, action, .. } = item else { panic!("expected a vault") };
        assert_eq!(name.as_ref(), vault.last_opened.to_string());
        assert!(action.partial_eq(&OpenVault(vault.path.clone())));
    }
}

#[gpui::test]
fn dock_opens_a_vault_once_then_activates_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, Launch::default());
    let first = activate(cx);
    let mut items = dock_menu(&[KnownVault { path: fixture.root.clone(), last_opened: 1 }]);
    let Some(MenuItem::Action { action, .. }) = items.pop() else { panic!("missing vault") };
    cx.update(|window, app| window.dispatch_action(action.boxed_clone(), app));
    repaint(cx);
    let (second, other) = second_window(first, cx);
    let ws = workspace(cx, &other);
    activate(cx);
    cx.update(|window, app| window.dispatch_action(action, app));
    repaint(cx);
    cx.read(|app| {
        assert_eq!(app.windows().len(), 2);
        assert!(app.active_window() == Some(second));
        assert!(root.read(app).picker_for_test().is_some());
        assert_eq!(ws.read(app).vault_root(), fixture.root);
        assert_eq!(other.read(app).workspace_for_test(), Some(&ws));
    });
}
