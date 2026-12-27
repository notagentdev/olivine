//! Tests of the search terms: groups, quotes, case rules, scopes, regular
//! expressions, properties and `explain`.

use olivin_core::VaultPath;

use crate::{FileFacts, PropertyFact, PropertyKind, Query, SearchIndex, SearchOptions};

fn vault_path(path: &str) -> VaultPath {
    VaultPath::new(path).unwrap()
}

/// Whether `query` matches a file with `path` and `text`.
fn matches(query: &str, path: &str, text: Option<&str>, tags: &[&str]) -> bool {
    let path = vault_path(path);
    let tags: Vec<String> = tags.iter().map(|tag| (*tag).to_string()).collect();
    Query::parse(query).matches(&FileFacts { path: &path, text, tags: &tags })
}

/// Whether `query` matches `text`, in a file that is not matched by its path.
fn query_hits(query: &str, text: &str) -> bool {
    matches(query, "note.md", Some(text), &[])
}

/// The notes of `notes` that `query` matches, by path.
fn matched(query: &str, notes: &[(&str, &str)]) -> Vec<String> {
    let mut index = SearchIndex::new();
    for (path, text) in notes {
        index.set(vault_path(path), text);
    }
    index.matching(&Query::parse(query)).iter().map(|path| path.as_str().to_string()).collect()
}

/// Whether `query` matches a note with the property `key` and `values`.
fn property_matches(query: &str, key: &str, values: &[&str]) -> bool {
    let mut index = SearchIndex::new();
    let path = vault_path("a.md");
    index.set(path.clone(), "plain text");
    index.set_properties(
        &path,
        vec![PropertyFact {
            key: key.to_string(),
            kind: PropertyKind::Text,
            values: values.iter().map(|value| (*value).to_string()).collect(),
        }],
    );
    index.matching(&Query::parse(query)) == [path]
}

#[test]
fn accent_folding_matches_the_same_files_with_and_without_candidates() {
    let notes = [
        ("café/quiet.md", "folder only"),
        ("plain.md", "cafe with angstrom"),
        ("accented.md", "café and Ångström"),
        ("decomposed.md", "cafe\u{301}teria"),
        ("other.md", "no match"),
    ];
    for (term, expected) in [
        ("cafe", &["accented.md", "café/quiet.md", "decomposed.md", "plain.md"][..]),
        ("café", &["accented.md", "café/quiet.md", "decomposed.md", "plain.md"][..]),
        ("cafeteria", &["decomposed.md"][..]),
        ("Ångström", &["accented.md", "plain.md"][..]),
        ("path:cafe/quiet.md", &["café/quiet.md"][..]),
    ] {
        let mut scanned: Vec<_> =
            notes.iter().filter(|(path, text)| matches(term, path, Some(text), &[])).map(|(path, _)| *path).collect();
        scanned.sort_unstable();
        assert_eq!(scanned, expected, "{term}");
        assert_eq!(matched(term, &notes), scanned, "{term}");
    }
}

#[test]
fn accent_folding_keeps_non_decomposing_letters_distinct() {
    let notes = [("123.txt", "æ ø ß đ ł")];
    for (letter, replacement) in [("æ", "ae"), ("ø", "o"), ("ß", "ss"), ("đ", "d"), ("ł", "l")] {
        assert_eq!(matched(letter, &notes), ["123.txt"]);
        assert!(matched(replacement, &notes).is_empty(), "{replacement}");
    }
}

#[test]
fn accent_folding_highlights_original_bytes_and_counts_occurrences() {
    let mut index = SearchIndex::new();
    index.set(vault_path("note.md"), "first line\nTry a café, or a cafe\u{301}.\n가");
    let found = index.search("cafe", 10);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].count, 2);
    let line = &found[0].lines[0];
    assert_eq!(line.offset, "first line\n".len());
    assert_eq!(
        line.matches.iter().map(|range| line.text.get(range.clone())).collect::<Vec<_>>(),
        [Some("café"), Some("cafe\u{301}")]
    );
    let found = index.search("e", 10);
    let line = &found[0].lines[1];
    assert_eq!(
        line.matches.iter().map(|range| line.text.get(range.clone())).collect::<Vec<_>>(),
        [Some("é"), Some("e\u{301}")]
    );
    let found = index.search("ᅡ", 10);
    let line = &found[0].lines[0];
    assert_eq!(line.text.get(line.matches[0].clone()), Some("가"));
}

#[test]
fn accent_folding_is_not_used_for_match_case_regex_or_tag() {
    let notes = [("note.md", "café")];
    assert!(matched("match-case:cafe", &notes).is_empty());
    assert_eq!(matched("match-case:café", &notes), ["note.md"]);
    let decomposed = [("note.md", "cafe\u{301}")];
    assert!(matched("\u{301}", &decomposed).is_empty());
    assert_eq!(matched("match-case:\u{301}", &decomposed), ["note.md"]);
    assert!(matched("/cafe/", &notes).is_empty());
    assert_eq!(matched("/CAFÉ/", &notes), ["note.md"]);
    assert!(!matches("tag:cafe", "note.md", None, &["café"]));
    assert!(matches("tag:CAFÉ", "note.md", None, &["café"]));

    let mut index = SearchIndex::new();
    index.set(vault_path("note.md"), "café");
    let options = SearchOptions { match_case: true, ..SearchOptions::default() };
    assert!(index.search_with("cafe", options, 10).results.is_empty());
    assert_eq!(index.search_with("café", options, 10).results.len(), 1);
    assert_eq!(index.search_with("ignore-case:CAFE", options, 10).results.len(), 1);
}

#[test]
fn accent_folding_applies_to_property_keys_and_insensitive_values() {
    assert!(property_matches(r#"[cafe:"angstrom"]"#, "Café", &["Ångström"]));
    assert!(!property_matches(r#"[cafe:"angstrom"]"#, "Café", &["Ångström is longer"]));
    assert!(!property_matches(r#"match-case:[cafe:"angstrom"]"#, "Café", &["ångström"]));
}

#[test]
fn terms_in_parentheses_are_one_term() {
    // Inside the group one of the two words is enough, as `OR` says.
    assert!(query_hits("meeting (work OR meetup) personal", "a meeting about work, personal"));
    assert!(query_hits("meeting (work OR meetup) personal", "meeting meetup personal"));
    assert!(!query_hits("meeting (work OR meetup) personal", "meeting personal"));
    assert!(!query_hits("meeting (work OR meetup) personal", "a work personal"));
    // Side by side in a group, every term must hold, and groups nest.
    assert!(query_hits("(work meetup)", "work and meetup"));
    assert!(!query_hits("(work meetup)", "work"));
    assert!(query_hits("((work OR play) (meetup OR party))", "play and party"));
    assert!(!query_hits("((work OR play) (meetup OR party))", "play"));
    // A group may hold operators and negated terms.
    assert!(query_hits("(work -meetup)", "work alone"));
    assert!(query_hits("(content:work OR tag:x)", "work"));
    // The index finds the same notes through a group.
    let notes = [("a.md", "work"), ("b.md", "meetup"), ("c.md", "other")];
    assert_eq!(matched("(work OR meetup)", &notes), ["a.md", "b.md"]);
    assert_eq!(matched("-(work OR meetup)", &notes), ["c.md"]);
}

#[test]
fn deeply_nested_groups_preserve_operators_and_alternatives() {
    let depth = 100_000;
    let text = format!("{}line:(match-case:Harbor -closed OR /open/){}", "(".repeat(depth), ")".repeat(depth));
    let query = Query::parse(&text);
    assert!(query.has_expression());
    assert_eq!(query, query.clone());
    let path = vault_path("Harbor.md");
    let hits = |text| query.matches(&FileFacts { path: &path, text: Some(text), tags: &[] });
    assert!(hits("closed\nHarbor"));
    assert!(hits("harbor\nOPEN"));
    assert!(!hits("harbor\nHarbor closed"));
}

#[test]
fn deeply_nested_property_terms_keep_their_explanation_and_match_one_value() {
    let depth = 1024;
    let text = format!("[status:{}draft ready{}]", "(".repeat(depth), ")".repeat(depth));
    assert_eq!(Query::parse(&text).explain(), [text.clone()]);
    assert!(property_matches(&text, "status", &["other", "ready draft"]));
    assert!(!property_matches(&text, "status", &["draft", "ready"]));
}

#[test]
fn deeply_nested_malformed_groups_fall_back_to_words() {
    let token = format!("line:{}harbor", "(".repeat(100_000));
    let text = format!("{token} (open OR closed)");
    assert_eq!(Query::parse(&text).explain(), [token.as_str(), "group", "  open", "  or", "  closed"]);
    assert!(query_hits(&text, &format!("{token} open")));
    assert!(!query_hits(&text, "harbor open"));
}

#[test]
fn a_negated_group_matches_what_the_group_does_not() {
    assert!(query_hits("-(work meetup)", "only work here"));
    assert!(!query_hits("-(work meetup)", "work and meetup"));
    assert!(!query_hits("-(work OR meetup)", "work"));
    assert!(query_hits("-(work OR meetup)", "neither"));
}

#[test]
fn a_parenthesis_that_does_not_pair_up_is_part_of_a_word() {
    // Not closed: the token is a word, with its parenthesis.
    assert!(query_hits("(meeting", "a (meeting here"));
    assert!(!query_hits("(meeting", "a meeting here"));
    assert!(matches("path:(harbor", "harbor.md", Some("x"), &[]).eq(&false));
    assert!(query_hits("path:(harbor", "the path:(harbor"));
    assert!(query_hits("tag:(harbor", "the tag:(harbor"));
    assert!(!query_hits("tag:(harbor", "#harbor"));
    assert!(query_hits("line:(mix flour", "line:(mix and flour"));
    // Alone: the closing parenthesis is part of the word.
    assert!(query_hits("meeting)", "a meeting) here"));
    assert!(!query_hits("meeting)", "a meeting here"));
    assert!(query_hits("a OR (b", "a"));
    assert!(query_hits("a OR (b", "the (b"));
    // Nothing at all in the parentheses.
    assert!(Query::parse("()").is_empty());
    assert!(Query::parse("( )").is_empty());
    assert!(Query::parse("(OR)").is_empty());
    // A group is one term, so a query of one group is not empty.
    assert!(!Query::parse("(meeting)").is_empty());
}

#[test]
fn a_quoted_part_may_hold_quotes_and_backslashes() {
    assert!(query_hits(r#""a \"quote\"""#, "an a \"quote\" here"));
    assert!(!query_hits(r#""a \"quote\"""#, "an a quote here"));
    assert!(query_hits(r#""C:\\dir""#, r"the C:\dir at last"));
    assert!(query_hits(r#""back\\slash""#, r"a back\slash"));
    // A quote that is not closed runs to the end of the query.
    assert!(query_hits("\"narrow harbor", "a narrow harbor here"));
    // The spaces in a quoted part stay in it.
    assert!(query_hits("\"narrow harbor\"", "a narrow harbor here"));
    assert!(!query_hits("\"harbor narrow\"", "a narrow harbor here"));
    // A quoted part may be the value of an operator.
    assert!(matches("file:\"quiet harbor\"", "a quiet harbor.md", Some("x"), &[]));
    assert!(!matches("file:\"quiet harbor\"", "quiet.md", Some("quiet harbor"), &[]));
    // Empty quotes ask for nothing.
    assert!(Query::parse("\"\"").is_empty());
    assert!(Query::parse("a \"\"").explain() == ["a"]);
}

#[test]
fn a_case_rule_holds_for_its_whole_value() {
    assert!(query_hits("HARBOR", "a Harbor here"));
    assert!(!query_hits("match-case:HARBOR", "a Harbor here"));
    assert!(query_hits("match-case:Harbor", "a Harbor here"));
    assert!(query_hits("ignore-case:HARBOR", "a Harbor here"));
    // A group and a scope as the value.
    assert!(query_hits("match-case:(Harbor Compass)", "a Harbor and a Compass"));
    assert!(!query_hits("match-case:(Harbor Compass)", "a Harbor and a compass"));
    assert!(query_hits("match-case:content:Harbor", "a Harbor"));
    assert!(!query_hits("match-case:file:quiet", "Quiet.md"));
    // A case rule inside another one wins.
    assert!(query_hits("match-case:ignore-case:HARBOR", "a Harbor"));
    // The argument of a search is the rule the query starts with.
    let path = vault_path("a.md");
    let facts = FileFacts { path: &path, text: Some("a Harbor here"), tags: &[] };
    assert!(!Query::parse_with("harbor", true).matches(&facts));
    assert!(Query::parse_with("Harbor", true).matches(&facts));
    assert!(Query::parse_with("ignore-case:harbor", true).matches(&facts));
    assert!(Query::parse("harbor").matches(&facts));
}

#[test]
fn file_path_and_content_look_at_one_part_only() {
    // The file name, not the folders and not the text.
    assert!(matches("file:harbor", "notes/harbor.md", Some("nothing"), &[]));
    assert!(!matches("file:notes", "notes/harbor.md", Some("nothing"), &[]));
    assert!(!matches("file:quiet", "notes/harbor.md", Some("a quiet note"), &[]));
    assert!(matches("file:(harbor OR compass)", "notes/compass.md", Some("x"), &[]));
    // The whole path, not the text.
    assert!(matches("path:notes", "notes/harbor.md", Some("nothing"), &[]));
    assert!(!matches("path:quiet", "notes/harbor.md", Some("a quiet note"), &[]));
    // The text, not the path.
    assert!(matches("content:quiet", "quiet.md", Some("x"), &[]).eq(&false));
    assert!(matches("content:quiet", "a.md", Some("a quiet note"), &[]));
}

#[test]
fn a_line_scope_looks_in_one_line() {
    assert!(query_hits("line:(quiet harbor)", "a quiet harbor"));
    assert!(!query_hits("line:(quiet harbor)", "a quiet\nharbor"));
    assert!(query_hits("line:(quiet OR harbor)", "a quiet"));
    // The line must hold every term, and a negated one must not be in it.
    assert!(query_hits("line:(quiet -harbor)", "a quiet\nharbor elsewhere"));
    assert!(!query_hits("line:(quiet -harbor)", "a quiet harbor"));
}

#[test]
fn a_block_scope_looks_in_one_run_of_lines() {
    assert!(query_hits("block:(quiet harbor)", "a quiet\nharbor"));
    assert!(!query_hits("block:(quiet harbor)", "a quiet\n\nharbor"));
    // A heading line is a block of its own.
    assert!(!query_hits("block:(Background body)", "## Background\nbody"));
    assert!(query_hits("block:Background", "## Background\nbody"));
    assert!(query_hits("block:body", "## Background\nbody"));
    // A list item begins a block.
    assert!(!query_hits("block:(intro second)", "intro\n- second line"));
    assert!(query_hits("block:(item second)", "intro\n- item\nsecond line"));
    // A fenced code block is one block, with its empty lines.
    assert!(query_hits("block:(first second)", "```\nfirst\n\nsecond\n```"));
    // A block without an empty line after the fence stays whole.
    assert!(query_hits("block:(notes body)", "```\nnotes\n```\nbody").eq(&false));
    assert!(query_hits("block:(notes body)", "```\nnotes\n\nbody\n```"));
}

#[test]
fn a_section_scope_looks_from_one_heading_to_the_next() {
    let text = "intro\nalpha\n## One\nbeta\n### Two\ngamma\n";
    // The lines before the first heading are a section.
    assert!(query_hits("section:(intro alpha)", text));
    assert!(!query_hits("section:(intro beta)", text));
    assert!(query_hits("section:(beta gamma)", text).eq(&false));
    assert!(query_hits("section:(Two gamma)", text));
    assert!(query_hits("section:beta", text));
    // A heading needs at most three spaces before it.
    assert!(query_hits("section:(beta gamma)", "## One\nbeta\n### Two\ngamma").eq(&false));
    assert!(query_hits("section:(beta gamma)", "## One\nbeta\n   ### Two\ngamma").eq(&false));
    assert!(query_hits("section:(beta gamma)", "## One\nbeta\n    ### Two\ngamma"));
    assert!(!query_hits("section:(beta gamma)", "   ### Two\ntext\ngamma"));
    // A heading needs a space or its end after its hashes.
    assert!(query_hits("section:(a b)", "a\n#One\nb"));
    assert!(!query_hits("section:(a b)", "a\n# One\nb"));
    assert!(!query_hits("section:(a b)", "a\n#\nb"));
    // A line in a fenced code block is no heading line.
    assert!(query_hits("section:(x alpha)", "```\n# x\nalpha\n```"));
    assert!(query_hits("section:(x alpha)", "```\n# x\nalpha\n```\n# y\n"));
    assert!(query_hits("section:(alpha y)", "# y\n```\n# x\nalpha\n```"));
    // Underlined headings are not read.
    assert!(query_hits("section:(alpha beta)", "Title\n=====\nalpha\nbeta"));
}

#[test]
fn task_scopes_look_at_blocks_that_begin_a_task() {
    let text = "- [ ] todo one\n- [x] done two\n\nplain three\n";
    assert!(query_hits("task:todo", text));
    assert!(query_hits("task:done", text));
    assert!(query_hits("task:plain", text).eq(&false));
    assert!(query_hits("task-todo:todo", text));
    assert!(query_hits("task-todo:todo", "12) [ ] todo"));
    assert!(query_hits("task-done:done", "3. [x] done"));
    assert!(!query_hits("task-todo:done", text));
    assert!(query_hits("task-done:done", text));
    assert!(!query_hits("task-done:todo", text));
    assert!(query_hits("task:todo OR task:done", text));
    // Any other character than a space is a task done.
    assert!(query_hits("task-done:sent", "- [/] sent"));
    assert!(query_hits("task-done:sent", "- [X] sent"));
    // The brackets need a list item and a space after them.
    assert!(!query_hits("task-done:done", "text [x] done"));
    assert!(!query_hits("task-done:done", "- [x]done"));
    assert!(!query_hits("task-todo:later", "- [ ]later"));
    // A mark in front of the item is allowed.
    assert!(query_hits("task-todo:marked", "> - [ ] marked"));
    // The task is a block, so the lines after the item belong to it.
    assert!(query_hits("task-todo:line", "- [ ] item\nline"));
    assert!(!query_hits("task-todo:other", "- [ ] item\n\nother"));
}

#[test]
fn a_regular_expression_is_a_term_of_its_own() {
    assert!(query_hits(r"/\d{4}-\d{2}-\d{2}/", "on 2026-03-04 ok"));
    assert!(!query_hits(r"/\d{4}-\d{2}-\d{2}/", "on 2026-3-4 ok"));
    // Case is ignored unless the rule says otherwise.
    assert!(query_hits("/harbor/", "a Harbor"));
    assert!(!query_hits("match-case:/harbor/", "a Harbor"));
    assert!(query_hits("match-case:/Harbor/", "a Harbor"));
    // A slash in the expression is written `\/`.
    assert!(query_hits(r"/a\/b/", "an a/b here"));
    // Look-ahead and back-references, as the help of Obsidian has them.
    assert!(query_hits(r"/harbor(?= here)/", "a harbor here"));
    assert!(query_hits(r"/(qu)iet \1/", "quiet qu"));
    // An expression that does not compile is a word with its slashes.
    assert!(query_hits("/(/", "a /(/ here"));
    assert!(!query_hits("/(/", "a ( here"));
    // An expression with no closing slash is a word too.
    assert!(query_hits("/harbor", "a /harbor here"));
    // It may be the value of an operator, or of a group in one.
    assert!(matches("file:/^harbor/", "notes/harbor.md", Some("x"), &[]));
    assert!(matches("path:/notes\\//", "notes/harbor.md", Some("x"), &[]));
    assert!(query_hits("line:(/quiet/ harbor)", "a quiet harbor"));
    assert!(!query_hits("line:(/quiet/ harbor)", "a quiet\nharbor"));
    assert!(query_hits("(/(a|b) c/)", "an a c"));
}

#[test]
fn properties_read_values_that_are_numbers_or_empty() {
    assert!(property_matches("[key]", "key", &["anything"]));
    assert!(property_matches("[key:null]", "key", &[]));
    assert!(property_matches("[key:null]", "key", &["  "]));
    assert!(!property_matches("[key:null]", "key", &["x"]));
    assert!(property_matches("[key:>5]", "key", &["5.5"]));
    assert!(!property_matches("[key:>5]", "key", &["5"]));
    assert!(!property_matches("[key:>5]", "key", &["four"]));
    assert!(property_matches("[key:>5]", "key", &["four", "6"]));
    assert!(property_matches("[key:<5]", "key", &["4.5"]));
    assert!(!property_matches("[key:<5]", "key", &["5"]));
    // The key ignores case, and may be a regular expression.
    assert!(property_matches("[KEY:done]", "key", &["done"]));
    assert!(property_matches("[/^ke/:done]", "key", &["done"]));
    assert!(!property_matches("[/^ey/:done]", "key", &["done"]));
}

#[test]
fn property_terms_are_terms_of_one_value() {
    // A plain value is part of one.
    assert!(property_matches("[key:Draft]", "key", &["Draft and more"]));
    assert!(property_matches("[key:draft]", "key", &["DRAFT"]));
    // A quoted one is the whole of one, by the case rule.
    assert!(property_matches(r#"[key:"Draft and more"]"#, "key", &["Draft and more"]));
    assert!(property_matches(r#"[key:"draft and more"]"#, "key", &["DRAFT AND MORE"]));
    assert!(!property_matches(r#"[key:"Draft"]"#, "key", &["Draft and more"]));
    assert!(property_matches(r#"[key:"Draft"]"#, "key", &["Draft"]));
    assert!(!property_matches("match-case:[key:\"Draft\"]", "key", &["DRAFT"]));
    // Terms with `OR`, `-` and parentheses, and a regular expression.
    assert!(property_matches("[key:Draft OR Published]", "key", &["Published"]));
    assert!(property_matches("[key:Draft OR Published]", "key", &["a draft"]));
    assert!(!property_matches("[key:Draft OR Published]", "key", &["Private"]));
    assert!(property_matches("[key:-Draft]", "key", &["Published"]));
    assert!(!property_matches("[key:-Draft]", "key", &["Draft"]));
    assert!(property_matches("[key:(draft published)]", "key", &["a draft published"]));
    assert!(!property_matches("[key:(draft published)]", "key", &["a draft"]));
    assert!(property_matches(r"[/^ke/:draft OR published]", "key", &["published"]));
    // One value holds the terms; another does not add to them.
    assert!(!property_matches("[key:(draft published)]", "key", &["draft", "published"]));
    // A property that a note does not have does not match.
    assert!(!property_matches("[other:done]", "key", &["done"]));
}

#[test]
fn query_equality_compares_regex_patterns_and_property_keys() {
    for text in ["/boat/", "[port:boat]", "[/^port/:boat]"] {
        assert_eq!(Query::parse(text), Query::parse(text));
    }
    assert_ne!(Query::parse("/boat/"), Query::parse("boat"));
    assert_ne!(Query::parse("[port]"), Query::parse("[/port/]"));
    assert_ne!(Query::parse("[/port/]"), Query::parse("[/dock/]"));
}

#[test]
fn explain_names_every_term_at_its_depth() {
    let query = Query::parse(
        "meeting (work OR meetup) -tag:x \"quoted part\" /re/ match-case:Harbor section:(a b) [status:Draft OR \
         Published]",
    );
    let expected = [
        "meeting",
        "group",
        "  work",
        "  or",
        "  meetup",
        "not tag: x",
        "\"quoted part\"",
        "/re/",
        "match-case:",
        "  Harbor",
        "section:",
        "  a",
        "  b",
        "[status:Draft or Published]",
    ];
    assert_eq!(query.explain(), expected);
    assert_eq!(Query::parse("a OR b c").explain(), ["a", "or", "b", "c"]);
    assert_eq!(Query::parse("-(a b)").explain(), ["not group", "  a", "  b"]);
    assert_eq!(Query::parse("line:(a -b)").explain(), ["line:", "  a", "  not b"]);
    assert_eq!(Query::parse("[key:null]").explain(), ["[key:null]"]);
    assert_eq!(Query::parse("[key:>5]").explain(), ["[key:>5]"]);
    assert_eq!(Query::parse("[key:<5]").explain(), ["[key:<5]"]);
    for name in ["file", "path", "content", "block", "task", "task-todo", "task-done"] {
        assert_eq!(Query::parse(&format!("{name}:boat")).explain(), [format!("{name}:"), "  boat".to_owned()]);
    }
    assert_eq!(Query::parse("[/^k/:draft]").explain(), ["[/^k/:draft]"]);
    assert_eq!(Query::parse("(a (b OR c))").explain(), ["group", "  a", "  group", "    b", "    or", "    c"]);
    assert!(Query::parse("").explain().is_empty());
}
