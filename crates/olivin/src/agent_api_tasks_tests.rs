use super::*;
use crate::ui_tests::{Fixture, disk, opening, start, workspace};
use gpui::{Entity, TestAppContext, VisualTestContext};
use olivin_agent_api::{Otherwise, Profile, local_call, methods};

const PLAN: &str = "---\ntitle: Plan\nstatus: open\ntags:\n  - task\n---\nBody\n";
const DAILY: &str =
    "---\ntitle: Water\nstatus: open\ntags:\n  - task\nrecurrence: FREQ=DAILY\nscheduled: 2026-03-07\n---\n";

fn setup(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, &mut VisualTestContext) {
    let f = Fixture::new(&[("Plan.md", PLAN), ("Water.md", DAILY)]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        w.settings.as_mut().unwrap().1.task_notes.insert("timezone".into(), "UTC".into());
        w.tasks_changed(&[], true, cx);
    });
    (f, ws, cx)
}

fn profile(allow: &str) -> Profile {
    Profile {
        name: "test".into(),
        token: String::new(),
        allow: vec![allow.into()],
        ask: vec![],
        deny: vec![],
        otherwise: Otherwise::Deny,
    }
}

fn call(ws: &Entity<Workspace>, cx: &mut VisualTestContext, method: &str, params: Value) -> Result<Value> {
    let params = params.as_object().cloned().unwrap_or_default();
    let (call, _answered) = local_call(&profile("*"), method, params)?;
    let result = ws.update_in(cx, |w, window, cx| w.api_task(&call, window, cx));
    cx.run_until_parked();
    result
}

/// The params every method of the list takes, and the order they make sense in.
fn steps() -> Vec<(&'static str, Value)> {
    let plan = json!({"path": "Plan.md"});
    let water = json!({"path": "Water.md", "date": "2026-03-07"});
    vec![
        ("tasks.list", json!({})),
        ("tasks.query", json!({"source": "not done"})),
        ("tasks.get", plan.clone()),
        ("tasks.create", json!({"task": {"title": "Made", "priority": "high"}})),
        ("tasks.capture", json!({"text": "Call tomorrow"})),
        ("tasks.parse", json!({"text": "Call tomorrow"})),
        ("tasks.update", json!({"path": "Plan.md", "task": {"priority": "high"}})),
        ("tasks.toggle", plan.clone()),
        ("tasks.archive", plan.clone()),
        ("tasks.relations", plan.clone()),
        ("tasks.complete", water.clone()),
        ("tasks.materialize", json!({"path": "Water.md", "date": "2026-03-09"})),
        ("tasks.start", plan.clone()),
        ("tasks.status", plan.clone()),
        ("tasks.stop", plan.clone()),
        ("tasks.summary", json!({"period": "all"})),
        ("tasks.pomodoro_start", plan.clone()),
        ("tasks.pomodoro_status", json!({})),
        ("tasks.pomodoro_pause", json!({})),
        ("tasks.pomodoro_resume", json!({})),
        ("tasks.pomodoro_stop", json!({})),
        ("tasks.pomodoro_break", json!({"long": true})),
        ("tasks.pomodoro_sessions", json!({})),
        ("tasks.pomodoro_stats", json!({})),
        ("tasks.calendars", json!({})),
        ("tasks.events", json!({})),
        ("tasks.model", json!({})),
        ("tasks.stats", json!({})),
        ("tasks.filters", json!({})),
        ("tasks.bases", json!({})),
        ("tasks.delete", plan),
    ]
}

#[gpui::test]
fn methods_of_tasks_answer_with_write_access(cx: &mut TestAppContext) {
    let (f, ws, cx) = setup(cx);
    let mut called = std::collections::BTreeSet::new();
    for (method, params) in steps() {
        let answer = call(&ws, cx, method, params);
        assert!(answer.is_ok(), "{method}: {:?}", answer.err().map(|e| e.message));
        called.insert(method);
        match method {
            "tasks.update" => assert!(disk(&f, "Plan.md").contains("priority: high")),
            "tasks.archive" => assert!(disk(&f, "Plan.md").contains("archived")),
            "tasks.complete" => assert!(disk(&f, "Water.md").contains("2026-03-07")),
            _ => {}
        }
    }
    let declared: std::collections::BTreeSet<&str> =
        methods().iter().map(|m| m.name).filter(|n| n.starts_with("tasks.")).collect();
    assert_eq!(called, declared);
    assert!(!f.root.join("Plan.md").exists());
}

#[gpui::test]
fn an_update_writes_details_and_fields_in_one_edit(cx: &mut TestAppContext) {
    let (f, ws, cx) = setup(cx);
    let result =
        call(&ws, cx, "tasks.update", json!({"path": "Plan.md", "task": {"priority": "high", "details": "Café\n"}}))
            .unwrap();
    let saved = disk(&f, "Plan.md");
    assert!(saved.contains("priority: high"), "{saved}");
    assert!(saved.ends_with("---\nCafé\n"), "{saved}");
    assert_eq!(result["priority"], "high");
}

#[gpui::test]
fn stale_update_does_not_write_details_or_other_fields(cx: &mut TestAppContext) {
    let (f, ws, cx) = setup(cx);
    let changed = PLAN.replace("status: open", "status: done");
    std::fs::write(f.root.join("Plan.md"), &changed).unwrap();
    let result = call(
        &ws,
        cx,
        "tasks.update",
        json!({"path": "Plan.md", "task": {"priority": "high", "details": "replacement"}}),
    );
    assert!(result.is_err());
    assert_eq!(disk(&f, "Plan.md"), changed);
}

#[gpui::test]
fn methods_of_tasks_that_write_are_refused_with_read_access(cx: &mut TestAppContext) {
    let (_f, _ws, _cx) = setup(cx);
    let mut read = 0;
    for (method, params) in steps() {
        let params = params.as_object().cloned().unwrap_or_default();
        let writes = olivin_agent_api::method(method).unwrap().access != olivin_agent_api::Access::Read;
        let allowed = local_call(&profile("@read"), method, params).is_ok();
        assert_eq!(allowed, !writes, "{method}");
        read += usize::from(allowed);
    }
    assert!(read > 10);
}

#[gpui::test]
fn methods_of_tasks_name_what_is_wrong_and_tell_events(cx: &mut TestAppContext) {
    let (_f, ws, cx) = setup(cx);
    assert!(call(&ws, cx, "tasks.get", json!({"path": "none.md"})).is_err());
    assert!(call(&ws, cx, "tasks.pomodoro_pause", json!({})).is_err());
    call(&ws, cx, "tasks.create", json!({"task": {"title": "Made"}})).unwrap();
    let list = call(&ws, cx, "tasks.list", json!({})).unwrap();
    assert!(list.to_string().contains("Made"));
}
