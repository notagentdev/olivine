use std::path::Path;

use gpui::{Modifiers, MouseButton, ScrollDelta, ScrollWheelEvent, TestAppContext, point, px};
use olivin_bases::expr::{LinkValue, Value};
use olivin_bases::model::View;
use olivin_editor::WebPicture;

use crate::tests::{center, events, open, paint, path, result, row};
use crate::{BaseMenu, BaseView, BaseViewEvent};

#[gpui::test]
fn cards_have_width_title_properties_covers_and_open(cx: &mut TestAppContext) {
    let mut view = View { kind: Some("cards".into()), order: vec!["title".into(), "year".into()], ..View::default() };
    view.set_option_number("cardSize", 160.);
    view.set_option_number("imageAspectRatio", 0.5);
    view.set_option_text("imageFit", "contain");
    view.set_option_text("image", "cover");
    assert_eq!(BaseView::extra(&view), ["cover"]);
    let address = "https://example.com/picture.png";
    let mut result = result(
        &["title", "year", "cover"],
        vec![
            row(
                "Vase.md",
                vec![
                    Value::Text("Vase".into()),
                    Value::Number(1920.),
                    Value::Link(LinkValue {
                        target: "vase.png".into(),
                        heading: None,
                        path: Some(path("Pictures/vase.png")),
                        display: None,
                    }),
                ],
            ),
            row("Plate.md", vec![Value::Text("Plate".into()), Value::Number(1980.), Value::Text("#abcdef".into())]),
            row("Bowl.md", vec![Value::Text("Bowl".into()), Value::Number(1970.), Value::Null]),
            row("Cup.md", vec![Value::Text("Cup".into()), Value::Number(1960.), Value::Text(address.into())]),
        ],
    );
    result.columns.last_mut().unwrap().shown = false;
    let (base, cx) = open(view, result, cx);
    for (name, cover) in [("Vase.md", true), ("Plate.md", true), ("Bowl.md", false), ("Cup.md", true)] {
        let card = cx.debug_bounds(format!("base-card:{name}").leak()).unwrap();
        assert_eq!(card.size.width, px(160.));
        let image = cx.debug_bounds(format!("base-cover:{name}").leak());
        assert_eq!(image.map(|bounds| bounds.size.height), cover.then_some(px(80.)));
        let title = cx.debug_bounds(format!("base-card-title:{name}").leak()).unwrap();
        let property = cx.debug_bounds(format!("base-card-property:{name}:year").leak()).unwrap();
        assert!(title.bottom() < property.top());
        assert!(cx.debug_bounds(format!("base-card-property:{name}:cover").leak()).is_none());
    }
    let vase = path("Pictures/vase.png").to_fs(Path::new("vault"));
    assert!(cx.debug_bounds(format!("base-cover-picture:{}", vase.display()).leak()).is_some());
    cx.update(|_, cx| assert_eq!(base.read(cx).web_pictures(), [address]));
    assert!(cx.debug_bounds("base-cover-picture:host.png").is_none());
    cx.update(|_, cx| {
        base.update(cx, |base, cx| {
            base.set_web_pictures(vec![(address.into(), WebPicture::File("host.png".into()))], cx);
        })
    });
    paint(&base, cx);
    assert!(cx.debug_bounds("base-cover-picture:host.png").is_some());

    let log = events(&base, cx);
    let at = center(cx, "base-card-title:Vase.md");
    cx.simulate_click(at, Modifiers::none());
    let at = center(cx, "base-card-title:Plate.md");
    cx.simulate_click(at, Modifiers::secondary_key());
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    assert!(matches!(log.borrow().as_slice(), [
        BaseViewEvent::Open { path: vase, new_tab: false },
        BaseViewEvent::Open { path: plate, new_tab: true },
        BaseViewEvent::Menu { menu: BaseMenu::Files(files), .. },
    ] if vase == &path("Vase.md") && plate == &path("Plate.md") && files == &[path("Plate.md")]));
}

#[gpui::test]
fn grouped_cards_use_file_and_image_covers_but_not_invalid_hex(cx: &mut TestAppContext) {
    let mut view = View { kind: Some("cards".into()), ..View::default() };
    view.set_option_number("cardSize", 160.);
    view.set_option_text("image", "cover");
    let mut data = result(
        &["cover"],
        vec![
            row("A.md", vec![Value::File(path("A.PNG"))]),
            row("B.md", vec![Value::Image("https://example.org/b.png".into())]),
            row("C.md", vec![Value::Text("#xyz".into())]),
        ],
    );
    data.grouped = true;
    let (_base, cx) = open(view, data, cx);
    assert!(cx.debug_bounds("base-cover:A.md").unwrap().top() >= px(32.));
    assert!(cx.debug_bounds("base-cover:B.md").is_some());
    assert!(cx.debug_bounds("base-card:C.md").is_some());
    assert!(cx.debug_bounds("base-cover:C.md").is_none());
}

#[gpui::test]
fn frame_builds_only_visible_cards(cx: &mut TestAppContext) {
    let view = View { kind: Some("cards".into()), ..View::default() };
    let rows = (0..10_000).map(|i| row(&format!("{i}.md"), vec![Value::Text(format!("Card {i}"))])).collect();
    let (base, cx) = open(view, result(&["title"], rows), cx);
    assert!(cx.debug_bounds("base-card:0.md").is_some());
    assert!(cx.debug_bounds("base-card:9999.md").is_none());
    assert!(cx.update(|_, cx| base.read(cx).cards.drawn.get()) < 60);
    let position = point(px(450.), px(250.));
    for _ in 0..12 {
        cx.simulate_event(ScrollWheelEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-3000.))),
            ..Default::default()
        });
        paint(&base, cx);
    }
    assert!(cx.debug_bounds("base-card:100.md").is_some());
    assert!(cx.debug_bounds("base-card:9999.md").is_none());
    assert!(cx.update(|_, cx| base.read(cx).cards.drawn.get()) < 60);
}
