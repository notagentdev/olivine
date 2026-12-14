use gpui::{ScrollDelta, ScrollWheelEvent, TestAppContext, point, px};
use olivin_bases::expr::Value;
use olivin_bases::model::View;

use crate::tests::{open, paint, result, row};

#[gpui::test]
fn markers_separator_and_indented_properties(cx: &mut TestAppContext) {
    let mut view = View { kind: Some("list".into()), ..View::default() };
    let result = result(
        &["title", "material"],
        vec![row("Vase.md", vec![Value::Text("Vase".into()), Value::Text("Clay".into())])],
    );
    let (base, cx) = open(view.clone(), result.clone(), cx);
    let marker = cx.debug_bounds("base-list-marker:•").unwrap();
    let title = cx.debug_bounds("base-value:string:Vase").unwrap();
    let separator = cx.debug_bounds("base-list-separator:, ").unwrap();
    let material = cx.debug_bounds("base-value:string:Clay").unwrap();
    assert_eq!(marker.size.width, px(20.));
    assert!(
        marker.right() <= title.left() && title.right() <= separator.left() && separator.right() <= material.left()
    );

    view.set_option_text("markers", "number");
    view.set_option_text("separator", " / ");
    cx.update(|_, cx| base.update(cx, |base, cx| base.set(view.clone(), result.clone(), cx)));
    paint(&base, cx);
    assert!(cx.debug_bounds("base-list-marker:1.").is_some());
    assert!(cx.debug_bounds("base-list-separator: / ").is_some());

    view.set_option_text("markers", "none");
    view.set_option_bool("indentProperties", true);
    cx.update(|_, cx| base.update(cx, |base, cx| base.set(view, result, cx)));
    paint(&base, cx);
    let entry = cx.debug_bounds("base-list-row:0").unwrap();
    let title = cx.debug_bounds("base-value:string:Vase").unwrap();
    let indent = cx.debug_bounds("base-list-indent:material").unwrap();
    let material = cx.debug_bounds("base-value:string:Clay").unwrap();
    assert_eq!(entry.left(), title.left());
    assert_eq!(indent.size.height, px(24.));
    assert_eq!(indent.top() - entry.top(), px(28.));
    assert!(material.left() > title.left() + px(24.));
}

#[gpui::test]
fn grouped_list_reserves_heading_space_above_first_row(cx: &mut TestAppContext) {
    let mut data = result(&["title"], vec![row("A.md", vec![Value::Text("A".into())])]);
    data.grouped = true;
    let (_base, cx) = open(View { kind: Some("list".into()), ..View::default() }, data, cx);
    assert!(cx.debug_bounds("base-list-row:0").unwrap().top() >= px(32.));
}

#[gpui::test]
fn frame_builds_only_visible_rows(cx: &mut TestAppContext) {
    let view = View { kind: Some("list".into()), ..View::default() };
    let rows = (0..10_000).map(|i| row(&format!("{i}.md"), vec![Value::Text(format!("Line {i}"))])).collect();
    let (base, cx) = open(view, result(&["title"], rows), cx);
    assert!(cx.debug_bounds("base-list-row:0").is_some());
    assert!(cx.debug_bounds("base-list-row:9999").is_none());
    assert!(cx.update(|_, cx| base.read(cx).list.drawn.get()) < 60);
    let position = point(px(450.), px(250.));
    for _ in 0..12 {
        cx.simulate_event(ScrollWheelEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-3000.))),
            ..Default::default()
        });
        paint(&base, cx);
    }
    assert!(cx.debug_bounds("base-list-row:100").is_some());
    assert!(cx.debug_bounds("base-list-row:9999").is_none());
    assert!(cx.update(|_, cx| base.read(cx).list.drawn.get()) < 60);
}
