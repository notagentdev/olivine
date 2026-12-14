#![cfg(test)]
use olivin_kanban::{Board, Card, ops::*};
use serde_json::json;

fn board() -> Board {
    let mut b = Board::default();
    add_lane(&mut b, "Queue".into(), false);
    add_lane(&mut b, "Doing".into(), false);
    add_lane(&mut b, "Done".into(), true);
    b
}

fn card(b: &Board, (i, j): Address) -> &Card {
    b.lanes.get(i).unwrap().cards.get(j).unwrap()
}

fn texts(cards: &[Card]) -> Vec<&str> {
    cards.iter().map(|c| c.text.as_str()).collect()
}

#[test]
fn moving_back_from_complete_restores_the_original_note_byte_for_byte() {
    use olivin_kanban::codec::{Indent, new_board, parse, write};
    let mut b = parse(&format!(
        "{}## Queue\n\n- [ ] First\n- [ ] Über ^id\n\t- [x] nested\n\n## Done\n\n**Complete**\n- [x] Last",
        new_board()
    ))
    .unwrap();
    let before = write(&b, Indent::Tab);
    move_card(&mut b, (0, 1), (1, 0)).unwrap();
    let mut moved = parse(&write(&b, Indent::Tab)).unwrap();
    assert_eq!(card(&moved, (1, 0)).status, 'x');
    assert_eq!(card(&moved, (1, 0)).block_id.as_deref(), Some("id"));
    move_card(&mut moved, (1, 0), (0, 1)).unwrap();
    assert_eq!(write(&moved, Indent::Tab), before);
}

#[test]
fn archive_lane_snapshot_restores_evicted_cards_collapse_flags_and_prose() {
    use olivin_kanban::codec::{Indent, new_board, parse, write};
    let mut b = parse(&format!(
        "{}## Queue\n\n- [ ] New\n\nContext 🧭\n\n## Later\n\n***\n\n## Archive\n\n- [x] Old",
        new_board()
    ))
    .unwrap();
    set_collapsed(&mut b, 0, true).unwrap();
    let before = write(&b, Indent::Spaces);
    archive_lane(&mut b, 0, Some("Today —".into()), 1).unwrap();
    let saved = parse(&write(&b, Indent::Spaces)).unwrap();
    assert_eq!(texts(&saved.archive), ["Today — New"]);
    assert_eq!(saved.lanes[0].title, "Later");
    assert!(!collapsed(&saved, 0).unwrap());
    let restored = parse(&before).unwrap();
    assert_eq!(texts(&restored.archive), ["Old"]);
    assert_eq!(texts(&restored.lanes[0].cards), ["New"]);
    assert!(collapsed(&restored, 0).unwrap());
    assert_eq!(restored.kept, [(Some(0), "Context 🧭".into())]);
}

#[test]
fn prose_and_collapse_flags_follow_a_lane_in_both_directions() {
    let mut b = board();
    b.kept = vec![(Some(0), "Queue notes".into()), (Some(1), "Doing notes".into())];
    set_collapsed(&mut b, 0, true).unwrap();
    let before = b.clone();
    move_lane(&mut b, 0, 2).unwrap();
    assert_eq!(b.kept[0].0, Some(2));
    assert_eq!(b.kept[1].0, Some(0));
    assert!(collapsed(&b, 2).unwrap());
    move_lane(&mut b, 2, 0).unwrap();
    assert_eq!(b, before);
}

#[test]
fn malformed_nested_checkboxes_report_the_line_without_editing() {
    let mut b = board();
    add_card(&mut b, 0, "outer\n- [ ]missing space".into(), false).unwrap();
    let before = b.clone();
    assert_eq!(toggle_nested(&mut b, (0, 0), 1).unwrap_err().to_string(), "No task on line 1");
    assert_eq!(b, before);
    assert_eq!(set_complete(&mut b, 3, true).unwrap_err().to_string(), "Invalid lane position 3");
    assert_eq!(toggle_card(&mut b, (0, 1)).unwrap_err().to_string(), "Invalid card position 1 in lane 0");
    assert_eq!(OpError::NoBlockIds.to_string(), "No six-character block IDs left");
}

#[test]
fn lane_edits_and_soft_limit() {
    let mut b = board();
    rename_lane(&mut b, 0, "**Inbox**".into()).unwrap();
    set_wip(&mut b, 0, Some(1)).unwrap();
    add_card(&mut b, 0, "a".into(), false).unwrap();
    set_complete(&mut b, 0, true).unwrap();
    add_card(&mut b, 0, "b".into(), false).unwrap();
    let lane = b.lanes.first().unwrap();
    assert_eq!(lane.title, "**Inbox**");
    assert_eq!(lane.wip_limit, Some(1));
    assert_eq!(card(&b, (0, 0)).status, ' ');
    assert_eq!(card(&b, (0, 1)).status, 'x');
    set_wip(&mut b, 0, Some(0)).unwrap();
    assert_eq!(delete_lane(&mut b, 0).unwrap().wip_limit, None);
    assert_eq!(b.lanes.len(), 2);
    assert!(b.archive.is_empty());
}

#[test]
fn insert_reorder_transfer_and_delete_preserve_positions() {
    let mut b = board();
    b.kept.push((Some(1), "extra".into()));
    b.settings.insert("list-collapse".into(), json!([true]));
    set_collapsed(&mut b, 1, true).unwrap();
    insert_lane(&mut b, 1, Side::Before, "A".into(), false).unwrap();
    insert_lane(&mut b, 2, Side::After, "B".into(), true).unwrap();
    assert_eq!(b.settings.get("list-collapse"), Some(&json!([true, false, true, false, false])));
    assert_eq!(b.kept.first().unwrap().0, Some(2));
    move_lane(&mut b, 2, 4).unwrap();
    assert_eq!(b.kept.first().unwrap().0, Some(4));
    move_lane(&mut b, 4, 0).unwrap();
    assert!(collapsed(&b, 0).unwrap());
    assert_eq!(b.kept.first().unwrap().0, Some(0));
    let mut other = Board::default();
    transfer_lane(&mut b, 0, &mut other, 0).unwrap();
    assert_eq!(other.lanes.first().unwrap().title, "Doing");
    assert!(collapsed(&other, 0).unwrap());
    set_collapsed(&mut other, 0, false).unwrap();
    assert!(!collapsed(&other, 0).unwrap());
    assert_eq!(b.kept, vec![(None, "extra".into())]);
    assert_eq!(b.settings.get("list-collapse"), Some(&json!([true, false, false, false])));
}

#[test]
fn add_insert_edit_duplicate_and_delete() {
    let mut b = board();
    add_card(&mut b, 2, "last".into(), false).unwrap();
    let at = add_card(&mut b, 2, "first".into(), true).unwrap();
    ensure_block_id(&mut b, at).unwrap();
    let copy = duplicate_card(&mut b, at).unwrap();
    assert_eq!(card(&b, copy).block_id, None);
    assert_eq!(card(&b, copy).status, 'x');
    let blank = insert_card(&mut b, copy, Side::Before).unwrap();
    assert_eq!(card(&b, blank).status, 'x');
    edit_card(&mut b, blank, "second".into()).unwrap();
    insert_card(&mut b, blank, Side::After).unwrap();
    assert_eq!(delete_card(&mut b, (2, 3)).unwrap().text, "first");
    assert_eq!(texts(&b.lanes.last().unwrap().cards), ["first", "second", "", "last"]);
}

#[test]
fn split_replaces_in_place_and_keeps_one_anchor() {
    let mut b = board();
    let at = add_card(&mut b, 2, " one\n\n  \n two \r\n three".into(), false).unwrap();
    let id = ensure_block_id(&mut b, at).unwrap();
    add_card(&mut b, 2, "end".into(), false).unwrap();
    split_card(&mut b, at).unwrap();
    let cards = &b.lanes.last().unwrap().cards;
    assert_eq!(texts(cards), ["one", "two", "three", "end"]);
    assert!(cards.iter().take(3).all(|c| c.status == ' '));
    assert_eq!(card(&b, at).block_id.as_ref(), Some(&id));
    assert!(cards.iter().skip(1).all(|c| c.block_id.is_none()));
}

#[test]
fn swimlane_edits_replace_only_projected_values() {
    use olivin_kanban::settings::Swimlanes::{Priority, Tag};
    let mut b = board();
    let at = add_card(&mut b, 0, "Job #red #blue `#red` 🔼".into(), false).unwrap();
    change_swimlane(&mut b, at, Tag, "red", "green").unwrap();
    change_swimlane(&mut b, at, Priority, "🔼", "🔽").unwrap();
    assert_eq!(card(&b, at).text, "Job #green #blue `#red` 🔽");
    change_swimlane(&mut b, at, Tag, "green", "blue").unwrap();
    assert_eq!(card(&b, at).text, "Job #blue `#red` 🔽");
    change_swimlane(&mut b, at, Tag, "blue", "").unwrap();
    change_swimlane(&mut b, at, Priority, "🔽", "").unwrap();
    change_swimlane(&mut b, at, Tag, "", "new").unwrap();
    assert_eq!(card(&b, at).text, "Job `#red` #new");
}

#[test]
fn completion_dates_follow_checks_and_transfers_without_touching_nested_tasks() {
    let mut b = board();
    let today = chrono::NaiveDate::from_ymd_opt(2026, 1, 5);
    let text = "Ship\n- [x] Test ✅ 2025-11-02";
    let at = add_card(&mut b, 0, text.into(), false).unwrap();
    toggle_card_dated(&mut b, at, today).unwrap();
    assert_eq!(card(&b, at).text, "Ship ✅ 2026-01-05\n- [x] Test ✅ 2025-11-02");
    toggle_card_dated(&mut b, at, today).unwrap();
    assert_eq!(card(&b, at).text, text);
    move_card_dated(&mut b, at, (2, 0), today).unwrap();
    assert!(card(&b, (2, 0)).text.starts_with("Ship ✅ 2026-01-05"));
    let mut target = board();
    transfer_card_dated(&mut b, (2, 0), &mut target, at, today).unwrap();
    assert_eq!(card(&target, at).text, text);
}

#[test]
fn moves_apply_completion_across_lanes_and_boards() {
    let mut b = board();
    let mut other = board();
    add_card(&mut b, 0, "a".into(), false).unwrap();
    add_card(&mut b, 0, "b".into(), false).unwrap();
    b.lanes.first_mut().unwrap().cards.first_mut().unwrap().status = '?';
    move_card(&mut b, (0, 0), (0, 2)).unwrap();
    assert_eq!(card(&b, (0, 1)).status, '?');
    move_card(&mut b, (0, 1), (0, 0)).unwrap();
    move_card(&mut b, (0, 0), (1, 0)).unwrap();
    assert_eq!(card(&b, (1, 0)).status, '?');
    move_card(&mut b, (1, 0), (2, 0)).unwrap();
    assert_eq!(card(&b, (2, 0)).status, 'x');
    move_card(&mut b, (2, 0), (0, 0)).unwrap();
    assert_eq!(card(&b, (0, 0)).status, ' ');
    transfer_card(&mut b, (0, 0), &mut other, (2, 0)).unwrap();
    assert_eq!(card(&other, (2, 0)).status, 'x');
    transfer_card(&mut other, (2, 0), &mut b, (0, 1)).unwrap();
    assert_eq!(card(&b, (0, 1)).status, ' ');
}

#[test]
fn toggle_main_and_nested_tasks_independently() {
    let mut b = board();
    let at = add_card(&mut b, 0, "🍏\n- [ ] one\n  2. [✓] two".into(), false).unwrap();
    toggle_card(&mut b, at).unwrap();
    assert_eq!(card(&b, at).status, 'x');
    toggle_nested(&mut b, at, 1).unwrap();
    toggle_nested(&mut b, at, 2).unwrap();
    assert_eq!(card(&b, at).text, "🍏\n- [x] one\n  2. [ ] two");
    toggle_card(&mut b, at).unwrap();
    assert_eq!(card(&b, at).status, ' ');
    assert!(toggle_nested(&mut b, at, 0).is_err());
    assert!(toggle_nested(&mut b, at, usize::MAX).is_err());
}

#[test]
fn archive_completed_selects_exact_done_or_complete_lane_in_board_order() {
    let mut b = board();
    add_card(&mut b, 0, "custom".into(), false).unwrap();
    b.lanes.first_mut().unwrap().cards.first_mut().unwrap().status = '-';
    let at = add_card(&mut b, 0, "checked".into(), false).unwrap();
    toggle_card(&mut b, at).unwrap();
    add_card(&mut b, 1, "open".into(), false).unwrap();
    let open = add_card(&mut b, 2, "unchecked".into(), false).unwrap();
    toggle_card(&mut b, open).unwrap();
    add_card(&mut b, 2, "done".into(), false).unwrap();
    archive_completed(&mut b, Some("now —".into()), 0);
    assert_eq!(texts(&b.archive), ["now — checked", "now — unchecked", "now — done"]);
    assert_eq!(card(&b, (0, 0)).status, '-');
    assert_eq!(card(&b, (1, 0)).text, "open");
    assert!(b.lanes.last().unwrap().cards.is_empty());
}

#[test]
fn archive_actions_prepend_limit_and_keep_or_remove_lane() {
    let mut b = board();
    b.settings.insert("append-archive-date".into(), json!(true));
    let at = add_card(&mut b, 0, "oldest".into(), false).unwrap();
    archive_card(&mut b, at, None, -1).unwrap();
    add_card(&mut b, 1, "middle".into(), false).unwrap();
    archive_lane_cards(&mut b, 1, Some("— today".into()), 0).unwrap();
    assert_eq!(texts(&b.archive), ["middle — today", "oldest"]);
    assert!(b.lanes.get(1).unwrap().cards.is_empty());
    add_card(&mut b, 2, "newest".into(), false).unwrap();
    archive_lane(&mut b, 2, None, 2).unwrap();
    assert_eq!(b.lanes.len(), 2);
    assert_eq!(texts(&b.archive), ["newest", "middle — today"]);
}

#[test]
fn sort_by_projected_keys_is_stable_in_both_directions() {
    let mut b = board();
    for name in ["bbb", "cc", "aa"] {
        add_card(&mut b, 0, name.into(), false).unwrap();
    }
    sort_lane(&mut b, 0, |c| c.text.clone(), false).unwrap();
    assert_eq!(texts(&b.lanes.first().unwrap().cards), ["aa", "bbb", "cc"]);
    sort_lane(&mut b, 0, |c| c.text.len(), true).unwrap();
    assert_eq!(texts(&b.lanes.first().unwrap().cards), ["bbb", "aa", "cc"]);
}

#[test]
fn block_ids_avoid_lane_archive_and_active_ids_and_are_reused() {
    let mut b = board();
    b.lanes.first_mut().unwrap().block_id = Some("000000".into());
    let at = add_card(&mut b, 0, "archived".into(), false).unwrap();
    let archived = ensure_block_id(&mut b, at).unwrap();
    archive_card(&mut b, at, None, -1).unwrap();
    add_card(&mut b, 0, "active".into(), false).unwrap();
    let active = ensure_block_id(&mut b, at).unwrap();
    let next = add_card(&mut b, 1, "next".into(), false).unwrap();
    let id = ensure_block_id(&mut b, next).unwrap();
    assert_eq!(ensure_block_id(&mut b, next).unwrap(), id);
    assert_eq!(id.len(), 6);
    assert!(id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
    assert!(!["000000", &archived, &active].contains(&id.as_str()));
}

#[test]
fn title_uses_visible_labels_and_link_replaces_only_first_line() {
    let mut b = board();
    let at =
        add_card(&mut b, 0, "Read:  [[path/Page|Alias]] #tag   [label](https://a) ?\n- [ ] sub".into(), false).unwrap();
    assert_eq!(note_title(card(&b, at)), "Read Alias label");
    link_note(&mut b, at, "[[Read Alias label]]").unwrap();
    assert_eq!(card(&b, at).text, "[[Read Alias label]]\n- [ ] sub");
}

#[test]
fn invalid_addresses_do_not_mutate_either_board() {
    let mut b = board();
    let at = add_card(&mut b, 0, "safe".into(), false).unwrap();
    let original = b.clone();
    let mut other = original.clone();
    let bad = (0, usize::MAX);
    assert!(move_lane(&mut b, 0, usize::MAX).is_err());
    assert!(insert_lane(&mut b, usize::MAX, Side::After, String::new(), false).is_err());
    assert!(delete_lane(&mut b, 3).is_err());
    assert!(transfer_lane(&mut b, 0, &mut other, 4).is_err());
    assert!(move_card(&mut b, at, bad).is_err());
    assert!(move_card(&mut b, bad, at).is_err());
    assert!(transfer_card(&mut b, at, &mut other, bad).is_err());
    assert!(insert_card(&mut b, bad, Side::After).is_err());
    assert!(archive_card(&mut b, bad, None, 1).is_err());
    assert!(ensure_block_id(&mut b, bad).is_err());
    assert_eq!(b, original);
    assert_eq!(other, original);
}
