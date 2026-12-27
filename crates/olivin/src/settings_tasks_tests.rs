use super::*;

#[gpui::test]
fn clearing_a_loaded_filter_preserves_unknown_task_settings(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"tasks":{"filter":"#old","extra":42}})));
    open_settings(cx, &setup);
    scroll_settings(cx, "settings-sections", -400.);
    section(cx, "tasks");
    click_on(cx, "tasks-filter");
    press(cx, "secondary-s");
    assert_eq!(saved(&setup)["tasks"], json!({"filter":"#old","extra":42}));
    press(cx, "secondary-a backspace");
    assert_eq!(saved(&setup)["tasks"], json!({"filter":"","extra":42}));
}

fn fill(cx: &mut VisualTestContext, setup: &Setup, page: &str, values: &[(&str, &str)]) {
    for &(key, value) in values {
        let field = format!("tasks-{key}");
        reveal(cx, &field);
        click_on(cx, &field);
        cx.simulate_input(&format!(" {value} "));
        repaint(cx);
        assert_eq!(saved(setup)[page][key], value, "{key}");
    }
}

#[gpui::test]
fn tasks_save_trimmed_defaults_and_each_switch(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    scroll_settings(cx, "settings-sections", -400.);
    section(cx, "tasks");
    fill(
        cx,
        &setup,
        "tasks",
        &[("filter", "#待办"), ("query", "not done"), ("archive_target", "## Done"), ("date_format", "[[YYYY-MM-DD]]")],
    );
    for key in [
        "dataview",
        "count_at_top",
        "stamp_created",
        "stamp_done",
        "stamp_time",
        "stamp_cancelled",
        "successor_below",
        "remove_scheduled",
        "fuzzy",
    ] {
        let id = format!("tasks-{key}");
        reveal(cx, &id);
        let default = matches!(key, "stamp_done" | "stamp_cancelled" | "fuzzy");
        for expected in [!default, default] {
            click_on(cx, &id);
            assert_eq!(saved(&setup)["tasks"][key], expected, "{key}");
        }
    }
}

#[gpui::test]
fn task_note_fields_save_without_overwriting_task_search(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"tasks":{"filter":"#keep"}})));
    open_settings(cx, &setup);
    scroll_settings(cx, "settings-sections", -400.);
    section(cx, "task-notes");
    fill(
        cx,
        &setup,
        "task_notes",
        &[
            ("folder", "Work notes"),
            ("tag", "todo"),
            ("property", "kind"),
            ("value", "task"),
            ("timezone", "UTC"),
            ("week_start", "sunday"),
            ("custom_days", "14"),
            ("hour_height", "120"),
            ("column_width", "700"),
            ("lane_height", "1500"),
            ("color_by", "project"),
            ("caldav_url", "invalid"),
            ("caldav_user", "Renée"),
            ("caldav_minutes", "0"),
            ("subscriptions", "Missing.ics"),
            ("meeting_folder", "Meetings"),
            ("meeting_name", "{{icsEventTitle}}"),
            ("meeting_template", "Template.md"),
            ("export_path", "Work.ics"),
            ("export_minutes", "0"),
            ("export_exclude", "completed, archived"),
        ],
    );
    assert_eq!(saved(&setup)["tasks"]["filter"], "#keep");
}

#[gpui::test]
fn time_blocks_are_switched_on_and_their_first_visibility_off(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    scroll_settings(cx, "settings-sections", -400.);
    section(cx, "task-notes");
    for (key, default) in [("timeblocks", false), ("timeblocks_shown", true)] {
        let id = format!("tasks-{key}");
        reveal(cx, &id);
        click_on(cx, &id);
        assert_eq!(saved(&setup)["task_notes"][key], !default, "{key}");
    }
}
