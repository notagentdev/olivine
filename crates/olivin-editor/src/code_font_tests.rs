use gpui::{TestAppContext, VisualTestContext};

use super::*;

fn paint(cx: &mut VisualTestContext) {
    cx.update(|_, _| {});
    cx.run_until_parked();
}

#[gpui::test]
fn mono_runs_use_the_configured_family_and_reshape_once(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new("plain `inline`\n```\nblock\n```".into(), cx));
    cx.simulate_resize(size(px(1000.), px(600.)));
    paint(cx);

    let check = |cx: &mut TestAppContext, mono: &'static str| {
        view.read_with(cx, |editor, _| {
            let plain = editor.shaped_text_family().unwrap();
            assert_ne!(plain.as_ref(), mono);
            let layout = editor.layout.borrow();
            let first = layout.run_families(0).unwrap();
            assert_eq!(first, &[plain, mono.into()]);
            assert_eq!(layout.run_families(2).unwrap(), &[SharedString::from(mono)]);
        });
    };
    check(cx, layout::MONOSPACE);

    let family = Some(SharedString::from("Olivine Code Test"));
    timing::take();
    view.update(cx, |editor, cx| editor.set_code_font(family.clone(), cx));
    paint(cx);
    check(cx, "Olivine Code Test");
    let shapes = timing::count("shape");
    assert!(shapes >= 2);

    timing::take();
    view.update(cx, |editor, cx| editor.set_code_font(family, cx));
    paint(cx);
    assert_eq!(timing::count("shape"), 0);

    view.update(cx, |editor, cx| editor.set_code_font(None, cx));
    paint(cx);
    check(cx, layout::MONOSPACE);
    assert_eq!(timing::count("shape"), shapes);
}
