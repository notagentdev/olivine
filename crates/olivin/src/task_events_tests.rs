use super::replace_lines;

#[test]
fn guarded_batch_keeps_intervening_text_and_line_endings() {
    let source = "a\r\nβ\r\nc\r\n";
    let changes = [(0, ("a".into(), "A\nNext".into())), (2, ("c".into(), String::new()))].into();
    let edit = replace_lines(source, &changes).unwrap();
    assert_eq!(edit.text, "A\r\nNext\r\nβ\r\n");
    assert!(replace_lines("a\nβ\nnew", &changes).is_none());
    assert!(replace_lines("a\n", &changes).is_none());
}
