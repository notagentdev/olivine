use gpui::{Modifiers, TestAppContext};
use olivin_bases::expr::{DateValue, Duration, LinkValue, UrlValue, Value};
use olivin_bases::model::View;
use olivin_editor::WebPicture;
use olivin_vault::{Date, Moment};

use crate::BaseViewEvent;
use crate::tests::{center, events, open, path, result, row};

#[gpui::test]
fn draws_each_value_and_activates_links(cx: &mut TestAppContext) {
    let date = Date { year: 2026, month: 8, day: 2 };
    let address = "https://example.com/image.png";
    let values = [
        (Value::Null, "null:"),
        (Value::Bool(true), "boolean:true"),
        (Value::Number(12.5), "number:12.5"),
        (Value::Text("Draft".into()), "string:Draft"),
        (Value::Date(DateValue::midnight(date)), "date:2026-08-02"),
        (Value::Date(DateValue::from_moment(Moment { date, hour: 10, minute: 9, second: 8 })), "date:2026-08-02 10:09"),
        (Value::Duration(Duration { months: 0., milliseconds: 3_720_000. }), "duration:1 hour 2 minutes"),
        (Value::list([Value::Text("red".into()), Value::Text("blue".into())]), "list:red, blue"),
        (Value::Object(vec![("key".into(), Value::Bool(true))].into()), "object:{key: true}"),
        (
            Value::Link(LinkValue { target: "Plan".into(), heading: None, path: Some(path("Plan.md")), display: None }),
            "link:Plan",
        ),
        (
            Value::Link(LinkValue {
                target: "Missing".into(),
                heading: Some("Part".into()),
                path: None,
                display: None,
            }),
            "link:Missing#Part",
        ),
        (Value::Url(UrlValue { address: "https://example.com".into(), display: None }), "url:https://example.com"),
        (Value::File(path("Note.md")), "file:Note.md"),
        (Value::Html("<b title='a > b'>Hi</b><!-- hidden --> & bye".into()), "html:Hi & bye"),
        (Value::Image(address.into()), "image:https://example.com/image.png"),
        (Value::Icon("add".into()), "icon:add"),
        (Value::Icon("not-an-icon".into()), "icon:not-an-icon"),
        (Value::Error("Bad formula".into()), "error:Bad formula"),
    ];
    let rows = values
        .chunks(2)
        .map(|cells| row("Source.md", cells.iter().map(|(value, _)| value.clone()).collect()))
        .collect();
    let (base, cx) = open(View::default(), result(&["first", "second"], rows), cx);
    for (_, name) in values {
        assert!(cx.debug_bounds(format!("base-value:{name}").leak()).is_some(), "{name}");
    }
    let log = events(&base, cx);
    for label in ["link:Plan", "file:Note.md", "link:Missing#Part", "url:https://example.com"] {
        let at = center(cx, format!("base-value:{label}").leak());
        cx.simulate_click(at, Modifiers::none());
    }
    assert!(
        matches!(log.borrow().as_slice(), [
        BaseViewEvent::Open { path: plan, new_tab: false },
        BaseViewEvent::Open { path: note, new_tab: false },
        BaseViewEvent::OpenLink { target, from },
        BaseViewEvent::OpenUrl(url),
    ] if plan == &path("Plan.md") && note == &path("Note.md") && target == "Missing#Part" && from == &path("Source.md") && url == "https://example.com"),
        "{:?}",
        log.borrow()
    );
    base.update(cx, |base, cx| {
        assert_eq!(base.web_pictures(), [address]);
        assert!(base.picture(address).is_none());
        base.set_web_pictures(vec![(address.into(), WebPicture::File("picture.png".into()))], cx);
        assert_eq!(base.picture(address), Some("picture.png".into()));
    });
}

#[test]
fn incomplete_tags_keep_the_literal_less_than_sign() {
    assert_eq!(crate::values::visible_text(&Value::Html("<b>α</b> < β".into())), "α < β");
}

#[gpui::test]
fn map_is_unsupported(cx: &mut TestAppContext) {
    let (base, cx) = open(View { kind: Some("map".into()), ..View::default() }, Default::default(), cx);
    assert!(cx.debug_bounds("base-unsupported").is_some());
    cx.update(|_, cx| assert_eq!(base.read(cx).view().kind.as_deref(), Some("map")));
}
