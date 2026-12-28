//! Notifications in a real window on a vault in a temporary folder: the switches, the one plain sentence of a
//! kind, the dedupe of a key and the sentence of a service that refuses. No test reaches a real notification
//! service: every window here sends them into a recorder.

use chrono::{DateTime, Utc};
use gpui::{Entity, TestAppContext};
use olivin_tasks::time::{Delivery, Notice};

use super::Workspace;
use super::notifications::test_support::{Failure, Recorder};
use super::notifications::{Kind, Note, Notifications};
use crate::ui_tests::{Fixture, opening, path, start, status, workspace};

fn open(cx: &mut TestAppContext, fixture: &Fixture) -> Entity<Workspace> {
    let (root, cx) = start(cx, fixture, opening(fixture));
    let workspace = workspace(cx, &root);
    crate::ui_tests::repaint(cx);
    workspace
}

fn alert() -> Note {
    Note::new(Kind::Alert, "A widget has something to tell you".to_owned())
}

#[test]
fn a_key_that_just_went_out_is_not_shown_again() {
    let recorder = Recorder::default();
    let mut notifications = Notifications::with_backend(Box::new(recorder.clone()));
    assert!(notifications.send("a.md", alert()).is_ok());
    assert!(notifications.send("a.md", alert()).is_ok());
    assert_eq!(recorder.shown(), [alert()], "the same key is one notification");
    assert!(notifications.send("b.md", alert()).is_ok());
    assert_eq!(recorder.shown().len(), 2, "another key is another notification");
}

#[test]
fn a_service_that_refuses_keeps_its_sentence() {
    let mut notifications = Notifications::with_backend(Box::new(Failure));
    assert_eq!(notifications.send("a.md", alert()), Err("the notification service is not running".to_owned()));
}

#[gpui::test]
fn a_widget_alert_waits_for_its_switch_and_goes_out_once(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let workspace = open(cx, &fixture);

    let off = workspace.update(cx, |workspace, _| workspace.record_notifications_for_test(false, true, true, true));
    workspace.update(cx, |workspace, cx| workspace.notify_widget_alert(&path("a.md"), cx));
    assert!(off.shown().is_empty(), "off until a person turns it on");

    let on = workspace.update(cx, |workspace, _| workspace.record_notifications_for_test(true, true, true, true));
    workspace.update(cx, |workspace, cx| workspace.notify_widget_alert(&path("a.md"), cx));
    workspace.update(cx, |workspace, cx| workspace.notify_widget_alert(&path("a.md"), cx));
    assert_eq!(on.shown(), [alert()], "the same widget a moment later is the same notification");
    assert_eq!(on.shown()[0].title, "Olivine");
    assert_eq!(on.shown()[0].kind, Kind::Alert);

    let quiet = workspace.update(cx, |workspace, _| workspace.record_notifications_for_test(true, true, false, true));
    workspace.update(cx, |workspace, cx| workspace.notify_widget_alert(&path("a.md"), cx));
    assert!(quiet.shown().is_empty(), "the switch of the alerts is off");
}

#[gpui::test]
fn reminders_are_one_plain_sentence_for_the_whole_delivery(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let workspace = open(cx, &fixture);
    let recorder = workspace.update(cx, |workspace, _| workspace.record_notifications_for_test(true, true, true, true));
    let at = |second: i64| DateTime::<Utc>::from_timestamp(1_760_000_000 + second, 0).expect("a moment");
    let notice =
        |task: &str, second: i64| Notice { task: task.to_owned(), reminder: "today".to_owned(), at: at(second) };
    let delivery = |second: i64, count: usize| Delivery {
        notices: (0..count).map(|index| notice(&format!("Task {index}"), second)).collect(),
        grouped: count > 3,
    };

    workspace.update(cx, |workspace, cx| workspace.notify_reminders(&delivery(0, 5), cx));
    workspace.update(cx, |workspace, cx| workspace.notify_reminders(&delivery(0, 5), cx));
    assert_eq!(
        recorder.shown(),
        [Note::new(Kind::Reminder, "5 task reminders are due".to_owned())],
        "one notification for the delivery, not one for each task, and never the text of a task"
    );

    workspace.update(cx, |workspace, cx| workspace.announce_reminders(&delivery(60, 1), at(60), cx));
    assert_eq!(recorder.shown().len(), 2, "a later reminder is a later notification");
    assert_eq!(recorder.shown()[1].body, "A task reminder is due");

    workspace.update(cx, |workspace, cx| {
        workspace.notify_reminders(&Delivery { notices: Vec::new(), grouped: false }, cx);
    });
    assert_eq!(recorder.shown().len(), 2, "nothing came due, nothing is said");

    let quiet = workspace.update(cx, |workspace, _| workspace.record_notifications_for_test(true, false, true, true));
    workspace.update(cx, |workspace, cx| workspace.notify_reminders(&delivery(120, 1), cx));
    assert!(quiet.shown().is_empty(), "the switch of the reminders is off");
}

#[gpui::test]
fn a_service_that_refuses_says_so_in_the_status(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let workspace = open(cx, &fixture);
    workspace.update(cx, |workspace, _| workspace.break_notifications_for_test());
    workspace.update(cx, |workspace, cx| workspace.notify_widget_alert(&path("a.md"), cx));
    assert_eq!(
        status(cx, &workspace).as_deref(),
        Some("cannot show a system notification: the notification service is not running")
    );
}
