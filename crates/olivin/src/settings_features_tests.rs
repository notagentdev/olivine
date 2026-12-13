use super::*;

#[gpui::test]
fn terminal_rejects_zero_and_overflow_without_losing_the_shell(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    scroll_settings(cx, "settings-sections", -400.);
    section(cx, "terminal");
    type_in(cx, "terminal-shell", "fish");
    type_in(cx, "terminal-font-size", "17");
    for invalid in ["0", "256", "large"] {
        type_in(cx, "terminal-font-size", invalid);
        assert!(marked(cx, &view, FieldId::TerminalFontSize));
        assert_eq!(saved(&setup)["terminal_font_size"], 17);
    }
    type_in(cx, "terminal-font-size", " 18 ");
    assert!(!marked(cx, &view, FieldId::TerminalFontSize));
    assert_eq!(saved(&setup)["terminal_font_size"], 18);
    assert_eq!(saved(&setup)["terminal_shell"], "fish");
}
