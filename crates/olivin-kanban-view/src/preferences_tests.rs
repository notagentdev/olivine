use super::*;
use gpui::{AnyView, Modifiers, TestAppContext, VisualTestContext, point, size};
use olivin_kanban::Board;
use std::{cell::RefCell, rc::Rc};

fn setup(cx: &mut TestAppContext) -> (Entity<PreferencesForm>, &mut VisualTestContext) {
    cx.update(|app| {
        olivin_ui::init(app);
        olivin_editor::init(app);
    });
    let (form, cx) = cx.add_window_view(|_, cx| PreferencesForm::new(Map::new(), cx));
    cx.simulate_resize(size(px(800.), px(2400.)));
    paint(&form, cx);
    (form, cx)
}

fn paint(form: &Entity<impl Render>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(800.), px(2400.)), |_, _| AnyView::from(form.clone()));
    cx.update(|w, _| w.refresh());
}

fn click(form: &Entity<impl Render>, cx: &mut VisualTestContext, name: &'static str) {
    let at = cx.debug_bounds(name).unwrap_or_else(|| panic!("missing {name}")).center();
    cx.simulate_click(at, Modifiers::none());
    paint(form, cx);
}

fn input(form: &Entity<PreferencesForm>, cx: &mut VisualTestContext, s: &str) {
    cx.simulate_input(s);
    paint(form, cx);
}

fn key(form: &Entity<PreferencesForm>, cx: &mut VisualTestContext, s: &str) {
    cx.simulate_keystrokes(s);
    paint(form, cx);
}

#[gpui::test]
fn board_inherits_and_emits_only_overrides(cx: &mut TestAppContext) {
    // Mount the overlay inside the same relative parent as the board layout.
    struct Host(Entity<KanbanView>);
    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().relative().size_full().children(self.0.read(cx).preferences.clone())
        }
    }
    cx.update(olivin_ui::init);
    let events = Rc::new(RefCell::new(Vec::new()));
    let (form, cx) = cx.add_window_view(|window, app| {
        let board = app.new(|cx| KanbanView::new(Board::default(), Settings::default(), cx));
        let log = events.clone();
        app.subscribe(&board, move |_, _, event: &KanbanEvent, _| log.borrow_mut().push(event.clone())).detach();
        board.update(app, |view, cx| {
            view.global.insert("show-checkboxes".into(), true.into());
            view.board.settings.insert("future".into(), 1.into());
            view.board.settings.insert("show-checkboxes".into(), false.into());
            open(view, window, cx);
        });
        Host(board)
    });
    cx.simulate_resize(size(px(800.), px(2400.)));
    let board = form.read_with(cx, |host, _| host.0.clone());
    paint(&form, cx);
    click(&form, cx, "show-checkboxes-reset");
    assert!(board.read_with(cx, |b, _| b.settings.show_checkboxes));
    assert_eq!(*events.borrow(), vec![KanbanEvent::SettingsChanged(Map::from_iter([("future".into(), 1.into())]))]);
    click(&form, cx, "show-checkboxes");
    assert!(!board.read_with(cx, |b, _| b.settings.show_checkboxes));
    click(&form, cx, "olivin-completed-date");
    assert!(board.read_with(cx, |b, _| b.settings.completed_date));
    click(&form, cx, "olivin-card-colors");
    assert!(board.read_with(cx, |b, _| b.settings.card_colors));
    click(&form, cx, "olivin-lane-wrap");
    assert!(board.read_with(cx, |b, _| b.settings.lane_wrap));
    click(&form, cx, "olivin-swimlanes-tag");
    assert_eq!(board.read_with(cx, |b, _| b.settings.swimlanes), settings::Swimlanes::Tag);
    board.update(cx, |v, cx| v.set_preference_templates(vec!["project.md".into()], cx));
    let old = board.read_with(cx, |v, _| v.preferences.clone().unwrap());
    assert_eq!(old.read_with(cx, |f, _| f.templates.clone()), ["project.md"]);
    cx.simulate_keystrokes("escape");
    assert!(board.read_with(cx, |b, _| b.preferences.is_none()));
    cx.update(|window, app| board.update(app, |v, cx| open(v, window, cx)));
    old.update(cx, |_, cx| cx.emit(PreferencesEvent::Close));
    paint(&form, cx);
    assert!(board.read_with(cx, |b, _| b.preferences.is_some()));
    click(&form, cx, "close");
    assert!(board.read_with(cx, |b, _| b.preferences.is_none()));
}

#[gpui::test]
fn global_choices_validation_and_templates(cx: &mut TestAppContext) {
    let (form, cx) = setup(cx);
    cx.update(|_, app| form.update(app, |f, cx| f.set_templates(vec!["Alpha".into(), "Beta".into()], cx)));
    for id in [
        "show-search",
        "new-line-trigger-enter",
        "new-card-insertion-method-prepend",
        "tag-action-kanban",
        "inline-metadata-position-footer",
        "date-picker-week-start-1",
        TEMPLATE,
    ] {
        click(&form, cx, id);
    }
    input(&form, cx, "bet");
    click(&form, cx, "template-0");
    click(&form, cx, "save");
    click(&form, cx, "lane-width");
    input(&form, cx, "x");
    key(&form, cx, "enter");
    assert!(form.read_with(cx, |f, _| f.edit.as_ref().unwrap().error.is_some()));
    click(&form, cx, "cancel");
    form.read_with(cx, |f, _| {
        assert_eq!(json!(f.values), json!({"show-search":false,"new-line-trigger":"enter", "new-card-insertion-method":"prepend", "tag-action":"kanban", "inline-metadata-position":"footer", "date-picker-week-start":1, "new-note-template":"Beta"}));
    });
    click(&form, cx, "show-search-reset");
    assert!(form.read_with(cx, |f, _| f.effective().show_search));
}

#[gpui::test]
fn every_template_is_offered(cx: &mut TestAppContext) {
    let (form, cx) = setup(cx);
    let names = (0..30).map(|n| format!("Template {n}")).collect();
    cx.update(|_, app| form.update(app, |f, cx| f.set_templates(names, cx)));
    click(&form, cx, TEMPLATE);
    paint(&form, cx);
    assert!(cx.debug_bounds("template-29").is_some());
}

#[gpui::test]
fn priorities_reorder_edit_remove_and_cancel(cx: &mut TestAppContext) {
    let (form, cx) = setup(cx);
    for tag in ["a", "b"] {
        click(&form, cx, SORT);
        input(&form, cx, tag);
        key(&form, cx, "enter");
    }
    click(&form, cx, "tag-sort-Up-1");
    assert_eq!(form.read_with(cx, |f, _| f.effective().tag_sort_key("b").0), 0);
    click(&form, cx, "tag-sort-Down-0");
    click(&form, cx, "tag-sort-Remove-0");
    for finish in ["escape", "enter"] {
        click(&form, cx, "tag-sort-edit-0");
        input(&form, cx, "c");
        key(&form, cx, finish);
    }
    assert_eq!(form.read_with(cx, |f, _| f.rules(SORT)), vec![json!({"tag":"bc"})]);
}

#[gpui::test]
fn linked_metadata_is_additive(cx: &mut TestAppContext) {
    let (form, cx) = setup(cx);
    click(&form, cx, META);
    key(&form, cx, "escape");
    click(&form, cx, META);
    input(&form, cx, "status");
    click(&form, cx, "field-label");
    input(&form, cx, "State");
    click(&form, cx, "shouldHideLabel-toggle");
    click(&form, cx, "containsMarkdown-toggle");
    key(&form, cx, "enter");
    cx.update(|_, app| {
        form.update(app, |f, _| {
            f.global = Some(Map::from_iter([(META.into(), json!([{"metadataKey":"author"}]))]));
            assert_eq!(f.effective().metadata_keys.len(), 2);
            assert_eq!(
                f.rules(META),
                vec![json!({"metadataKey":"status", "label":"State", "shouldHideLabel":true,"containsMarkdown":true})]
            );
        })
    });
    paint(&form, cx);
}

#[gpui::test]
fn fixed_date_rules_do_not_keep_range_options(cx: &mut TestAppContext) {
    let (form, cx) = setup(cx);
    for id in [DATES, "kind-isToday", "color-0", "save"] {
        click(&form, cx, id);
    }
    let rules = form.read_with(cx, |f, _| f.rules(DATES));
    assert_eq!(rules[0]["isToday"], true);
    for key in ["unit", "direction", "distance"] {
        assert!(rules[0].get(key).is_none());
    }
    assert_eq!(text(&Value::Null), "");
}

#[gpui::test]
fn colour_pickers_and_relative_windows(cx: &mut TestAppContext) {
    let (form, cx) = setup(cx);
    click(&form, cx, TAGS);
    input(&form, cx, "urgent");
    for id in [
        "color-0",
        "backgroundColor-1",
        "save",
        DATES,
        "kind-isBefore",
        "kind-isAfter",
        "kind-isToday",
        "kind-range",
        "unit-weeks",
        "direction-after",
    ] {
        click(&form, cx, id);
    }
    click(&form, cx, "field-distance");
    input(&form, cx, "3");
    click(&form, cx, "color-2");
    click(&form, cx, "save");
    form.read_with(cx, |f, _| {
        let s = f.effective();
        let tag = s.tag_color("urgent").unwrap();
        assert_ne!(tag.color, tag.background_color);
        let date = s.date_colors.first().unwrap();
        assert_eq!(date.distance, Some(3));
        assert_eq!(date.direction, Some(settings::Direction::After));
        assert_eq!(date.unit, Some(settings::Unit::Weeks));
        assert!(date.color.is_some());
    });
}

#[test]
fn dimensions_and_archive_limits_are_validated() {
    assert!(scalar("lane-width", "NaN").is_err());
    assert!(scalar("max-archive-size", "-2").is_err());
    assert_eq!(scalar("max-archive-size", "0").unwrap(), 0);
    assert!(scalar("table-sizing", r#"{"Title": -7}"#).is_err());
    assert_eq!(scalar("list-collapse", "[true,false]").unwrap(), json!([true, false]));
}
