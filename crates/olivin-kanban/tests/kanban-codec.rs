#![cfg(test)]

use olivin_kanban::codec::{Indent, is_board, new_board, parse, write};
use olivin_kanban::{Board, BoardFormat};
use serde_json::json;

const HEADER: &str = "---\n\nkanban-plugin: board\n\n---\n\n";
const FOOTER: &str =
    "\n\n%% kanban:settings\n```\n{\"kanban-plugin\":\"board\",\"list-collapse\":[false,true]}\n```\n%%";

fn round_trip(note: &str, indent: Indent) -> Board {
    let board = parse(note).unwrap();
    let saved = write(&board, indent);
    assert_eq!(parse(&saved).unwrap(), board, "{saved}");
    board
}

#[test]
fn archive_named_lane_and_unicode_titles_stay_distinct_from_the_archive() {
    let note = format!(
        "{HEADER}## Archive\n\n- [ ] Active\n\n## #计划 🧭<br>Über v.2 (β) (4) ^lane\n\n- [/] Doing\n\n***\n\n## Archive\n\n- [x] Old ^old{FOOTER}"
    );
    let board = round_trip(&note.replace('\n', "\r\n"), Indent::Tab);
    assert_eq!(board.lanes.len(), 2);
    assert_eq!(board.lanes[0].title, "Archive");
    assert_eq!(board.lanes[0].cards[0].text, "Active");
    assert_eq!(board.lanes[1].title, "#计划 🧭\nÜber v.2 (β)");
    assert_eq!(board.lanes[1].wip_limit, Some(4));
    assert_eq!(board.archive.len(), 1);
    assert_eq!(board.archive[0].block_id.as_deref(), Some("old"));
    assert_eq!(board.settings["list-collapse"], json!([false, true]));
}

#[test]
fn f01_f02_new_board_and_yaml_truthiness() {
    assert_eq!(new_board(), HEADER);
    assert!(!is_board("# Example\nkanban-plugin: board"));
    for value in ["false", "null", "0", "''", ""] {
        let note = format!("---\nkanban-plugin: {value}\n---");
        assert!(!is_board(&note));
        assert!(parse(&note).is_err());
    }
    for value in ["board", "true", "'false'", "other", "42"] {
        let note = format!("---\nkanban-plugin: {value}\n---");
        assert!(is_board(&note));
        assert_eq!(round_trip(&note, Indent::Spaces).format, BoardFormat::Board);
    }
}

#[test]
fn f03_f04_yaml_overrides_footer_without_losing_other_keys() {
    let note = "  ---\nkanban-plugin: basic\nproject: 'a: b'\nshow-checkboxes: true\nmetadata-keys:\n  - metadataKey: score\n---end\n\n%% kanban:settings\n```\n{\"show-checkboxes\":false,\"kanban-plugin\":\"list\",\"custom\":{\"n\":1}}\n```\n%%\n";
    let mut board = round_trip(&note.replace('\n', "\r\n"), Indent::Spaces);
    assert_eq!(board.settings["kanban-plugin"], "board");
    assert_eq!(board.settings["show-checkboxes"], true);
    assert_eq!(board.settings["metadata-keys"], json!([{"metadataKey":"score"}]));
    assert_eq!(board.settings["custom"], json!({"n":1}));
    assert!(board.front_matter.contains("project:"));
    assert!(!board.front_matter.contains("show-checkboxes"));
    for (mode, name) in [(BoardFormat::List, "list"), (BoardFormat::Table, "table")] {
        board.format = mode;
        let saved = write(&board, Indent::Spaces);
        assert!(saved.contains(&format!("kanban-plugin: {name}")));
        assert_eq!(parse(&saved).unwrap().format, mode);
    }
}

#[test]
fn f05_keep_prose_after_cards_and_extra_lists() {
    let note = format!(
        "{HEADER}Intro\n\n> # not a lane\n\n# First\n\nBefore cards\n\n- one\n\nAfter cards\n\n+ other list\n\n###### Empty\n\n```md\n## not a lane\n```\n\nEnd"
    );
    let board = round_trip(&note, Indent::Spaces);
    assert_eq!(board.lanes.len(), 2);
    assert_eq!(board.lanes[0].cards.len(), 1);
    assert!(board.lanes[1].cards.is_empty());
    let saved = write(&board, Indent::Spaces);
    assert!(saved.contains("- [ ] one\n\n\nBefore cards\n\nAfter cards\n\n+ other list"));
    assert!(saved.contains("Intro\n\n> # not a lane"));
    assert!(saved.contains("```md\n## not a lane\n```"));
    assert_eq!(write(&parse(&saved).unwrap(), Indent::Spaces), saved);
}

#[test]
fn f06_f07_headings_and_completion_are_independent_of_status() {
    let note = format!(
        "{HEADER}#   In<br>review(03) ^lane-2\n\n_Complete_\n- work\n\nUnbounded (0)\n===\n\n## Empty\n\nComplete"
    );
    let board = round_trip(&note, Indent::Spaces);
    let first = &board.lanes[0];
    assert_eq!(first.title, "In\nreview");
    assert_eq!(first.wip_limit, Some(3));
    assert_eq!(first.block_id.as_deref(), Some("lane-2"));
    assert!(first.complete);
    assert_eq!(first.cards[0].status, ' ');
    assert_eq!(board.lanes[1].wip_limit, None);
    assert!(board.lanes[2].complete);
    assert!(write(&board, Indent::Spaces).contains("## In<br>review (3) ^lane-2\n\n**Complete**\n- [ ] work"));
}

#[test]
fn f08_f09_ordered_items_and_task_marks() {
    let note = format!(
        "{HEADER}## Tasks\n\n1. Plain\n2. [X] Checked\n3. [!] Urgent\n4. [🚧] In progress\n5. [x]literal\n6. [xx] label\n7. [ ]\n8. [x]"
    );
    let board = round_trip(&note, Indent::Tab);
    let cards = &board.lanes[0].cards;
    assert_eq!(cards.iter().map(|c| c.status).collect::<String>(), " X!🚧   x");
    assert_eq!(cards[0].text, "Plain");
    assert_eq!(cards[4].text, "[x]literal");
    assert_eq!(cards[5].text, "[xx] label");
    assert!(cards[6].text.is_empty() && cards[7].text.is_empty());
}

#[test]
fn f10_f11_nested_markdown_indent_and_first_line_id() {
    let note = format!(
        "{HEADER}## Tasks\n\n- [/] Lab ^lab-7\n    - nested\n        - deeper\n\n    > quote ^not-id\n- Next<br>line\n- Invalid ^a_b"
    );
    for indent in [Indent::Tab, Indent::Spaces] {
        let board = round_trip(&note, indent);
        let cards = &board.lanes[0].cards;
        assert_eq!(cards.len(), 3);
        assert_eq!(cards[0].text, "Lab\n- nested\n    - deeper\n\n> quote ^not-id");
        assert_eq!(cards[0].block_id.as_deref(), Some("lab-7"));
        assert_eq!(cards[1].text, "Next\nline");
        assert_eq!(cards[2].text, "Invalid ^a_b");
        assert_eq!(cards[2].block_id, None);
    }
}

#[test]
fn f12_archive_needs_both_rule_and_list_and_merges_in_order() {
    let note = format!(
        "{HEADER}## Archive\n\n- active\n\n***\n\n## Archive\n\n- newer\n\n___\n\n# Archive\n\n- older\n\n***\n\n## Archive"
    );
    let board = round_trip(&note, Indent::Spaces);
    assert_eq!(board.lanes.len(), 2);
    assert_eq!(board.lanes[0].cards[0].text, "active");
    assert!(board.lanes[1].cards.is_empty());
    assert_eq!(board.archive.len(), 2);
    assert_eq!(board.archive[0].text, "newer");
    assert_eq!(board.archive[1].text, "older");
}

#[test]
fn f13_f14_canonical_bytes_including_empty_lanes_and_archive() {
    for (indent, prefix) in [(Indent::Tab, "\t"), (Indent::Spaces, "    ")] {
        for archive in ["", "***\n\n## Archive\n\n- [x] filed"] {
            let note = format!(
                "{HEADER}## Empty\n\n\n\n## Done (2)\n\n**Complete**\n- [-] do ^id-1\n{prefix}next\n- [ ] more\n\n\n{archive}{FOOTER}"
            );
            let board = round_trip(&note, indent);
            assert_eq!(write(&board, indent), note);
            assert_eq!(parse(&note.replace('\n', "\r\n")).unwrap(), board);
        }
    }
}

#[test]
fn archive_prose_survives_without_an_archive_lane() {
    let board = parse(&format!("{HEADER}##\n\n***\n\n## Archive\n\nContext\n\n- [x] old")).unwrap();
    assert_eq!(board.archive.len(), 1);
    assert_eq!(board.kept, [(Some(0), "Context".into())]);
}

#[test]
fn writing_an_unmarked_header_adds_the_marker_and_keeps_other_keys() {
    let board = Board { front_matter: "author: Sam".into(), ..Board::default() };
    let saved = write(&board, Indent::Tab);
    assert!(parse(&saved).unwrap().front_matter.contains("author: Sam"));
}

#[test]
fn f15_f16_loose_footer_and_parse_errors_are_not_empty_boards() {
    let note = format!("{HEADER}%% anything\n```\n {{\"future\":3}} \n```\n%%%\n");
    assert_eq!(round_trip(&note, Indent::Tab).settings["future"], 3);
    assert!(parse("---\nkanban-plugin: [\n---").is_err());
    assert!(parse("---\nkanban-plugin: board").is_err());
    let broken = format!("{HEADER}%% kanban:settings\n```\n{{bad}}\n```\n%%");
    assert!(is_board(&broken));
    assert_eq!(parse(&broken).unwrap_err().line, 9);
    assert!(parse(&format!("{HEADER}%% kanban:settings\n```\n{{")).is_err());
}
