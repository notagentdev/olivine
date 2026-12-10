use std::cell::RefCell;
use std::rc::Rc;

use gpui::{AnyView, Entity, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};
use olivin_bases::expr::Value;
use olivin_bases::model::View;
use olivin_bases::query::{Column, Group, Row, ViewResult};
use olivin_core::VaultPath;

use crate::{BaseView, BaseViewEvent};

pub(crate) fn path(text: &str) -> VaultPath {
    VaultPath::new(text).unwrap()
}

pub(crate) fn column(property: &str) -> Column {
    Column { property: property.into(), name: property.into(), shown: true }
}

pub(crate) fn row(name: &str, cells: Vec<Value>) -> Row {
    Row { path: path(name), cells }
}

pub(crate) fn result(properties: &[&str], rows: Vec<Row>) -> ViewResult {
    let total = rows.len();
    ViewResult {
        columns: properties.iter().copied().map(column).collect(),
        groups: vec![Group { key: Value::Null, rows, summaries: Vec::new() }],
        total,
        ..ViewResult::default()
    }
}

pub(crate) fn open(
    view: View,
    result: ViewResult,
    cx: &mut TestAppContext,
) -> (Entity<BaseView>, &mut VisualTestContext) {
    cx.update(|app| {
        olivin_ui::init(app);
        olivin_editor::init(app);
    });
    let (base, cx) = cx.add_window_view(|_, cx| {
        let mut base = BaseView::new("vault".into(), cx);
        base.set(view, result, cx);
        base
    });
    cx.simulate_resize(size(px(960.), px(500.)));
    paint(&base, cx);
    (base, cx)
}

pub(crate) fn paint(base: &Entity<BaseView>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(960.), px(500.)), |_, _| AnyView::from(base.clone()));
    cx.update(|window, _| window.refresh());
}

pub(crate) fn center(cx: &mut VisualTestContext, selector: &'static str) -> Point<Pixels> {
    cx.debug_bounds(selector).unwrap_or_else(|| panic!("No element named {selector}")).center()
}

pub(crate) fn events(base: &Entity<BaseView>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<BaseViewEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| {
        app.subscribe(base, move |_, event: &BaseViewEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    log
}
