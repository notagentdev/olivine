use super::*;

#[gpui::test]
fn the_selection_can_be_inspected_without_changing_the_request(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(cx, "one two", configured(true, true), vec![Ok("ONE TWO".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    bounds(cx, "assistant");
    bounds(cx, "assistant-context-counts");

    // The selection is inspectable on demand, without adding it to or removing it from the request.
    click_on(cx, "assistant-selection-preview-show");
    bounds(cx, "assistant-selection-preview");
    click_on(cx, "assistant-selection-preview-hide");
    bounds(cx, "assistant-selection-preview-show");

    assert!(asked(&offline).is_empty());
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one two"));
    click_on(cx, "assistant-send");
    repaint(cx);
    let question = asked(&offline).first().cloned().unwrap_or_default();
    assert!(question.contains("The selection:\none two"), "{question}");
}
