use std::hint::black_box;
use std::time::{Duration, Instant};

use crate::{PropertyFact, PropertyKind};

use super::*;

fn path(name: &str) -> VaultPath {
    VaultPath::new(name).unwrap()
}

fn build(notes: &[(&str, &str)]) -> SearchIndex {
    let mut index = SearchIndex::new();
    for (name, text) in notes {
        index.set(path(name), text);
    }
    index
}

fn order(index: &SearchIndex, query: &str) -> Vec<String> {
    index.search(query, usize::MAX).into_iter().map(|result| result.path.as_str().into()).collect()
}

fn scores(index: &SearchIndex, query: &Query, weights: FieldWeights) -> Vec<f64> {
    index
        .data
        .ranked
        .scores(&query.text_terms(), &mut VocabularyMatches::default(), &[], &index.data, weights, &Budget::new())
        .scores
}

fn set_aliases(index: &mut SearchIndex, path: &VaultPath, values: &[&str]) {
    index.set_properties(
        path,
        vec![PropertyFact {
            key: "Aliases".into(),
            kind: PropertyKind::List,
            values: values.iter().map(|value| (*value).into()).collect(),
        }],
    );
}

/// The pre-index scan, including the former sort and the deferred line hits.
fn full_scan(index: &SearchIndex, query: &str, match_case: bool, limit: usize) -> SearchOutcome {
    let query = Query::parse_with(query, match_case);
    let terms = query.text_terms();
    let budget = Budget::new();
    let mut found = Vec::new();
    for (path, note) in &index.data.notes {
        if query.matches_viewed(&index.viewed(path, note, &budget)) {
            let name_match = terms.iter().all(|term| term.in_path(path.as_str(), &note.lower_path, &budget));
            let count = terms
                .iter()
                .fold(0u32, |count, term| count.saturating_add(term.count(&note.text, &note.lower, &budget)));
            found.push((path, note, name_match, count));
        }
    }
    found.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.3.cmp(&a.3)));
    let results = found
        .into_iter()
        .take(limit)
        .map(|(path, note, name_match, count)| SearchResult {
            path: path.clone(),
            name_match,
            count,
            lines: hits(note, &terms, &budget),
        })
        .collect();
    SearchOutcome { results, cut_short: budget.cut_short() }
}

#[test]
fn inverted_candidates_preserve_the_full_scan() {
    let mut index = SearchIndex::new();
    for n in 0..320 {
        let folder = ["quiet", "東京/Yellow", "Alpha", "a/b"][n % 4];
        let name = ["séquoia", "HARBOR", "needle", "Résumé", "x.y", "a--b", "prefix", "café"][n % 8];
        let path = path(&format!("{folder}/{name} {n}.md"));
        let keyword = ["quiet Harbor", "narrow harbour", "黄昏 東京", "ALPHA BETA", "café noir"][n % 5];
        let middle = ["one two", "beta\nGamma", "prefix-suffix", "a--b", "#masked"][n % 5];
        let tag = ["work/now", "work", "play"][n % 3];
        let state = ["DRAFT", "Draft and more", "Published"][n % 3];
        index.set(path.clone(), &format!(
            "---\nfixture: true\n---\r\n\n## {keyword}\r\n{middle}\n\n- [ ] buy milk {keyword}\n  todo line\n- [x] sell café\n\n```rs\n# Hidden heading\nquiet beta\n```\n    ## Later\n2026-04-04 here\n#{tag}\n"
        ));
        index.set_tags(&path, vec![tag.into()]);
        index.set_properties(
            &path,
            vec![
                PropertyFact { key: "status".into(), kind: PropertyKind::Text, values: vec![state.into()] },
                PropertyFact { key: "score".into(), kind: PropertyKind::Number, values: vec![(n % 10).to_string()] },
                PropertyFact { key: "empty".into(), kind: PropertyKind::Text, values: vec![] },
                PropertyFact {
                    key: "aliases".into(),
                    kind: PropertyKind::List,
                    values: vec!["alternate label".into()],
                },
                PropertyFact {
                    key: "detached".into(),
                    kind: PropertyKind::Text,
                    values: vec!["not in the note".into()],
                },
            ],
        );
    }
    let queries = [
        "",
        "Harbor",
        "harb",
        "é",
        "東京",
        "BETA",
        "later",
        "masked",
        "missing",
        "Harbor quiet",
        "quiet東京",
        "x.y",
        "a--b",
        "---",
        "#",
        "2026-04",
        "harb .md",
        r#""narrow harbour""#,
        r#""yellow/""#,
        r#""Gamma\n""#,
        "harbor OR café",
        "café or harbor",
        "missing OR quiet -café",
        "alternate OR quiet",
        "alternate quiet",
        "-alternate",
        "now OR quiet",
        "-Harbor",
        "-(quiet harbor)",
        "café (Tokyo OR harbor OR café)",
        "(Beta (Harbor OR café))",
        "quiet -(x.y OR 東京)",
        "file:harbor",
        "file:(résumé OR séquoia)",
        "file:.md",
        r#"file:"x.y""#,
        "path:東京",
        r#"path:"a/b""#,
        "path:(Alpha -prefix)",
        "content:harbor",
        "content:résumé",
        "content:\"## \"",
        "tag:work",
        "tag:#WORK/now",
        "\"Later\n2026\"",
        "tag:play -tag:work",
        "tag:(work OR play)",
        "line:(quiet harbor)",
        "line:(beta gamma)",
        "block:(beta gamma)",
        "block:(todo line)",
        "section:(Later cafe)",
        "section:(Harbor beta)",
        "section:(Hidden beta)",
        "task:buy",
        "task:(milk OR café)",
        "task-todo:(buy line)",
        "task-done:café",
        "task-done:buy",
        "match-case:Harbor",
        "match-case:harbor",
        "match-case:(ALPHA BETA)",
        "match-case:ignore-case:café",
        "ignore-case:(quiet Harbor)",
        r"/\d{4}-\d{2}-\d{2}/",
        r"match-case:/[A-Z]{4}/",
        r"/Harbor(?=\r?\n)/",
        r"file:/^harbor/",
        r"path:/a\/b/",
        "line:(/quiet/ harbor)",
        "quiet /Harbor/",
        "-/harbor/ (café OR beta)",
        "[STATUS]",
        "[status:draft]",
        r#"[status:"Draft"]"#,
        "match-case:[status:DRAFT]",
        "[status:-draft]",
        "[status:draft OR published]",
        "[score:>5]",
        "[score:<3] café",
        "[empty:null]",
        "[/^sta/:/lish/]",
        r#"[detached:"not in the note"] harb"#,
        "[status:(Draft more)]",
        "[status:café] OR 東京",
    ];
    for query in queries {
        for match_case in [false, true] {
            let mut expected = full_scan(&index, query, match_case, usize::MAX);
            let mut ranked = index.search_with(
                query,
                SearchOptions { match_case, sort: SearchSort::Relevance, ..SearchOptions::default() },
                usize::MAX,
            );
            // A candidate search can finish the work a timed-out reference could not.
            if expected.cut_short && !ranked.cut_short {
                continue;
            }
            expected.results.sort_by(|a, b| a.path.cmp(&b.path));
            ranked.results.sort_by(|a, b| a.path.cmp(&b.path));
            assert_eq!(ranked, expected, "query {query:?}, match_case={match_case}");
            assert_eq!(
                index.matching(&Query::parse_with(query, match_case)),
                expected.results.into_iter().map(|result| result.path).collect::<Vec<_>>(),
                "matching {query:?}, match_case={match_case}",
            );
        }
    }
}

#[test]
fn exact_stem_beats_a_folder_and_more_occurrences() {
    let a = "Common Vellum/Wanderer Modest Anvil.md";
    let b = "Lighthouse Draft/Wanderer/Loose Tessera/Terrace Modest Anvil.md";
    let index = build(&[(b, &"wanderer modest anvil ".repeat(20)), (a, &"wanderer modest anvil ".repeat(15))]);
    assert_eq!(order(&index, "wanderer modest anvil"), [a, b]);
    assert_eq!(order(&index, "\"wanderer modest\" anvil"), [a, b]);
}

#[test]
fn bm25f_uses_length_and_field_weights_and_breaks_ties_by_path() {
    let index = build(&[
        ("a long.md", "## about\ntarget plus seven other words in body here"),
        ("b short.md", "## about\ntarget here"),
        ("z short.md", "## about\ntarget here"),
        ("y target.md", "## about\nbody here"),
        ("w heading.md", "   ## target\nbody here"),
        ("c fence.md", "## about\n```\n## target\n```\nbody here"),
    ]);
    assert_eq!(
        order(&index, "target"),
        ["y target.md", "w heading.md", "b short.md", "z short.md", "c fence.md", "a long.md"],
    );
    assert_eq!(order(&index, "/target/"), order(&index, "target"));
}

#[test]
fn each_new_field_adds_its_own_score() {
    let mut index = build(&[("folder/note.md", "   # first\r\n## second\n### third\n###### sixth\nbody")]);
    let note = path("folder/note.md");
    set_aliases(&mut index, &note, &["alias"]);
    index.set_tags(&note, vec!["work/play".into()]);
    let defaults = FieldWeights::default();
    for (word, weight) in [
        ("folder", defaults.directory),
        ("alias", defaults.aliases),
        ("play", defaults.tags),
        ("first", defaults.heading1),
        ("second", defaults.heading2),
        ("third", defaults.heading3),
        ("sixth", defaults.heading3),
    ] {
        let weight = f64::from(weight);
        let score = scores(&index, &Query::parse(word), defaults)[0];
        assert!((score - (0.5f64 / 1.5).ln_1p() * weight / (1.2 + weight)).abs() < 1e-12, "{word}");
    }
}

#[test]
fn heading_weights_change_the_order_but_not_the_matches() {
    let index = build(&[("a.md", "target"), ("b.md", "### target"), ("c.md", "# target")]);
    assert_eq!(order(&index, "target"), ["c.md", "b.md", "a.md"]);

    let weights = FieldWeights { heading1: 0, ..FieldWeights::default() };
    assert_eq!(scores(&index, &Query::parse("target"), weights)[2], 0.0);
    let options = SearchOptions { weights, ..SearchOptions::default() };
    let default = index.search("target", 10);
    assert_eq!(
        index.search_with("target", options, 10).results,
        [default[1].clone(), default[2].clone(), default[0].clone()]
    );
}

#[test]
fn changing_metadata_updates_word_and_phrase_scores() {
    let note = path("z.md");
    let mut index = build(&[("a.md", "anchor"), ("z.md", "anchor")]);
    for (query, expected) in [("anchor OR target", ["a.md", "z.md"]), (r#"anchor OR "target label""#, ["a.md", "z.md"])]
    {
        assert_eq!(order(&index, query), expected);
    }
    index.set_tags(&note, vec!["target/label".into()]);
    assert_eq!(order(&index, "anchor OR target"), ["z.md", "a.md"]);
    assert!(order(&index, "target").is_empty());

    set_aliases(&mut index, &note, &["target label"]);
    index.set_tags(&note, Vec::new());
    for query in ["anchor OR target", r#"anchor OR "target label""#] {
        assert_eq!(order(&index, query), ["z.md", "a.md"]);
    }
    set_aliases(&mut index, &note, &["other"]);
    assert_eq!(order(&index, "anchor OR target"), ["a.md", "z.md"]);
}

#[test]
fn replacing_and_removing_a_note_maintains_its_indexed_metadata() {
    let note = path("z.md");
    let mut index = build(&[("a.md", "anchor")]);
    index.set_tags(&note, vec!["project".into()]);
    set_aliases(&mut index, &note, &["target"]);
    for text in ["anchor project target", "anchor"] {
        index.set(note.clone(), text);
        for word in ["project", "target"] {
            assert_eq!(order(&index, &format!("anchor OR {word}")), ["z.md", "a.md"]);
            let results = index.search(word, 10);
            assert_eq!(results.len(), usize::from(text.contains(word)));
        }
    }
    index.remove(&note);
    index.set(note, "anchor");
    for query in ["anchor OR project", "anchor OR target"] {
        assert_eq!(order(&index, query), ["a.md", "z.md"]);
    }
}

#[test]
fn exact_alias_precedes_scores_even_with_zero_alias_weight() {
    let weights = FieldWeights { aliases: 0, ..FieldWeights::default() };
    let options = SearchOptions { weights, ..SearchOptions::default() };
    for (query, alias) in [("blue harbor", "BLUE Harbor"), ("οσ", "ΟΣ")] {
        let title = format!("a {query}.md");
        let mut index = build(&[(&title, ""), ("z.md", query), ("detached.md", "quiet")]);
        let before = index.search_with(query, options, 10).results;
        assert_eq!(before[0].path, path(&title));
        for name in ["z.md", "detached.md"] {
            set_aliases(&mut index, &path(name), &[alias]);
        }
        assert_eq!(index.search_with(query, options, 10).results, [before[1].clone(), before[0].clone()]);
    }
}

#[test]
fn bm25f_uses_document_frequency_even_outside_candidates() {
    let index = build(&[("a.md", "shared common"), ("z.md", "shared rare"), ("other.md", "common common")]);
    assert_eq!(order(&index, "shared (common OR rare)"), ["z.md", "a.md"]);
    assert_eq!(order(&index, "common OR rare"), ["z.md", "other.md", "a.md"]);

    let scores = scores(&index, &Query::parse("common"), FieldWeights::default());
    let n: f64 = 3.0;
    let df: f64 = 2.0;
    let idf = ((n - df + 0.5) / (df + 0.5)).ln_1p();
    for (name, count) in [("a.md", 1.0), ("other.md", 2.0), ("z.md", 0.0)] {
        let id = index.data.notes[&path(name)].id;
        assert!((scores[id] - idf * count / (1.2 + count)).abs() < 1e-12);
    }
}

#[test]
fn regex_document_frequency_is_the_number_of_query_matches() {
    let index = build(&[("a.md", "shared common"), ("z.md", "shared rare"), ("other.md", "unrelated common")]);
    assert_eq!(order(&index, "shared (/common/ OR /rare/)"), ["a.md", "z.md"]);
}

#[test]
fn regex_only_tests_each_rejected_note_once() {
    const REJECTED: &str = "No date in this note.";
    let index = build(&[("a.md", REJECTED), ("b.md", "Date: 2026-04-04"), ("c.md", REJECTED)]);
    let evaluations = crate::query::regex_evaluations(REJECTED, || {
        let results = index.search(r"/\d{4}-\d{2}-\d{2}/", 10);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].path, path("b.md"));
    });
    assert_eq!(evaluations, 2);
}

fn field_bytes(index: &SearchIndex) -> usize {
    index
        .data
        .notes
        .values()
        .map(|note| {
            size_of::<usize>()
                + size_of::<Option<Arc<Fields>>>()
                + note.fields.as_ref().map_or(0, |fields| size_of::<[usize; 2]>() + fields.bytes())
        })
        .sum()
}

#[test]
fn field_ranges_cost_less_than_the_text() {
    let text = format!("## Über den Wolken\r\n{}\n## Café\n{}", "harbor ".repeat(100), "lantern ".repeat(100));
    let index = build(&[("a.md", &text), ("b.md", &text)]);
    assert!(index.data.notes.values().all(|note| note.fields.is_some()));
    assert!(field_bytes(&index) < 2 * text.len());
}

#[test]
fn replaced_removed_and_inserted_postings_match_a_rebuild() {
    let mut index = build(&[("a.md", "## Harbor\nold"), ("b-old.md", "old and new"), ("c.md", "new")]);
    index.set(path("a.md"), "new new");
    let replaced = build(&[("a.md", "new new"), ("b-old.md", "old and new"), ("c.md", "new")]);
    assert_eq!(index.search("old OR new OR harbor", 10), replaced.search("old OR new OR harbor", 10));
    index.remove(&path("b-old.md"));
    index.set(path("d.md"), "old pearl");
    let fresh = build(&[("a.md", "new new"), ("c.md", "new"), ("d.md", "old pearl")]);
    for query in ["old", "new", "old OR new", "harbor", "pearl", "new -old", "section:new", "\"old and new\"", "/new/"]
    {
        assert_eq!(index.search(query, 10), fresh.search(query, 10), "{query}");
        let query = Query::parse(query);
        assert_eq!(index.matching(&query), fresh.matching(&query), "{query:?}");
    }
}

#[test]
fn clone_keeps_ranked_results_and_candidates_on_update() {
    let mut index = build(&[("a.md", "## harbor"), ("b.md", "near a harbor")]);
    let before = index.search("harbor", 10);
    let snapshot = index.clone();
    assert!(Arc::ptr_eq(&index.data, &snapshot.data));
    index.set(path("a.md"), "a lake now");
    index.set(path("Harbor.md"), "new note");
    assert_eq!(snapshot.search("harbor", 10), before);
    assert!(snapshot.matching(&Query::parse("lake")).is_empty());
    assert_eq!(order(&index, "harbor"), ["Harbor.md", "b.md"]);
}

fn typo_search(index: &SearchIndex, query: &str) -> Vec<SearchResult> {
    index.search_with(query, SearchOptions { typos: true, ..SearchOptions::default() }, usize::MAX).results
}

#[test]
fn typos_match_folded_words_and_report_the_original_ranges() {
    let index = build(&[("a.md", "First line\nA Harbor and HARBOR."), ("b.md", "déjeuner")]);
    assert!(index.search("harbour", 10).is_empty());
    let results = typo_search(&index, "HARBOUR");
    let [result] = results.as_slice() else { panic!("expected one result: {results:?}") };
    assert_eq!(result.path, path("a.md"));
    assert_eq!(result.count, 2);
    assert_eq!(
        result.lines,
        [LineHit { line: 1, offset: 11, text: "A Harbor and HARBOR.".into(), matches: vec![2..8, 13..19] }]
    );
    assert_eq!(typo_search(&index, "DEJEUNER")[0].lines[0].matches, std::iter::once(0..9).collect::<Vec<_>>());
}

#[test]
fn typos_respect_character_thresholds_and_query_operators() {
    let index = build(&[("harbor.md", "harbor cat abcdefghijklmno"), ("other.md", "quiet")]);
    for query in [
        "cot",
        "harxr",
        "harbou-r",
        "\"harbour\"",
        "file:(harbour)",
        "content:harbour",
        "match-case:harbour",
        "ignore-case:harbour",
    ] {
        assert!(typo_search(&index, query).is_empty(), "{query}");
    }
    for query in ["harxor", "abcxefghijklmnoz", "harbour (cat OR quiet)", "(harbour OR absent) cat"] {
        let results = typo_search(&index, query);
        assert_eq!(results.len(), 1, "{query}");
        assert_eq!(results[0].path, path("harbor.md"));
    }
    for query in ["-harbour", "-(harbour OR absent)"] {
        assert_eq!(typo_search(&index, query).len(), 2, "{query}");
    }
    assert!(typo_search(&index, "abcxefghijkxmnoz").is_empty());
}

#[test]
fn typos_do_not_expand_case_sensitive_words() {
    let index = build(&[("a.md", "Harbor"), ("b.md", "Harbour"), ("c.md", "harbour")]);
    let options = SearchOptions { typos: true, match_case: true, ..SearchOptions::default() };
    let results = index.search_with("Harbour", options, 10).results;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].path, path("b.md"));
}

#[test]
fn typo_rank_weights_occurrences_before_bm25f_saturation() {
    let index = build(&[("a.md", "harbor"), ("y.md", "harbour"), ("z.md", "harbour")]);
    let results = typo_search(&index, "harbour");
    assert_eq!(results.iter().map(|result| result.path.as_str()).collect::<Vec<_>>(), ["y.md", "z.md", "a.md"]);
    assert!(results.iter().all(|result| result.count == 1));

    let mut query = Query::parse("harbour");
    query.expand_typos(&|word| index.data.ranked.variants(word));
    let scores = scores(&index, &query, FieldWeights::default());
    let idf = (0.5f64 / 3.5).ln_1p();
    for (name, tf) in [("a.md", 0.5), ("z.md", 1.0)] {
        let id = index.data.notes[&path(name)].id;
        assert!((scores[id] - idf * tf / (1.2 + tf)).abs() < 1e-12);
    }
}

#[test]
fn typos_rank_all_spellings_beyond_32_by_distance_and_frequency() {
    let mut index = SearchIndex::new();
    for (i, c) in ('a'..='z').chain('0'..='9').enumerate() {
        index.set(path(&format!("{i}.md")), &format!("{c}bcdefghijklmno"));
    }
    index.set(path("popular.md"), "zbcdefghijklmno");
    // A more popular word at distance two must still come after the closer words.
    for i in 0..3 {
        index.set(path(&format!("popular-{i}.md")), "zzcdefghijklmno");
    }
    let variants = index.data.ranked.variants("abcdefghijklｍno");
    // The fullwidth m is another substitution, so z deserves first place by frequency.
    assert_eq!(variants.len(), 36);
    assert_eq!(variants[0].word.as_ref(), "abcdefghijklmno");
    assert_eq!(variants[1].word.as_ref(), "zbcdefghijklmno");
    let variants = index.data.ranked.variants("abcdefghijklmno");
    assert_eq!(variants.len(), 36);
    assert_eq!(variants[0].word.as_ref(), "zbcdefghijklmno");
    assert!(variants.iter().take(35).all(|variant| variant.distance == 1));
    assert_eq!(variants[35].word.as_ref(), "zzcdefghijklmno");
    assert_eq!(variants[35].distance, 2);

    let results = typo_search(&index, "abcdefghijklmno");
    assert_eq!(results.len(), 40);
    assert_eq!(results[0].path, path("0.md"));
    assert_eq!(results[37].path, path("popular-0.md"));
    assert_eq!(results[39].path, path("popular-2.md"));
    for result in results {
        assert_eq!(result.count, 1);
        assert_eq!(result.lines[0].matches, std::iter::once(0..15).collect::<Vec<_>>());
    }
}

fn timed<T>(run: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let result = run();
    (result, start.elapsed())
}

#[test]
#[ignore = "benchmark: typo variants over 10,000 notes of exactly 2,000 bytes"]
fn benchmark_typo_variants() {
    let mut index = SearchIndex::new();
    let filler = "the lantern shaded an old laurel by a modest quiet harbor.\n".repeat(40);
    for i in 0..10_000 {
        let mut text = format!("## quartzite\nkey{i:05}\n{filler}");
        text.truncate(2_000);
        assert_eq!(text.len(), 2_000);
        index.set(path(&format!("note-{i}.md")), &text);
    }
    let (variants, elapsed) = timed(|| black_box(&index.data.ranked).variants(black_box("quartzit")));
    println!("typo variants for an 8-character word over 10,000 notes: {elapsed:?}");
    assert_eq!(variants, vec![crate::query::Variant { word: "quartzite".into(), distance: 1 }]);
    assert!(elapsed <= Duration::from_millis(5), "variant lookup took {elapsed:?}");
}

#[test]
#[ignore = "benchmark: ranked search over 10,000 notes of exactly 2,000 bytes"]
fn benchmark_ranked_search() {
    let mut index = SearchIndex::new();
    let line = "the lantern shaded an old laurel by a modest quiet harbor.\n";
    let notes: Vec<_> = (0..10_000)
        .map(|i| {
            let rare = if i % 200 == 0 { "quartzite " } else { "" };
            let mut text = format!("## A heading {rare}\nReference ID-{}\n{}", 10_000 + i, line.repeat(40));
            text.truncate(2_000);
            assert_eq!(text.len(), 2_000);
            (path(&format!("shelf-{}/note {i}.md", i % 20)), text)
        })
        .collect();
    let (_, built) = timed(|| {
        for (path, text) in notes {
            index.set(path, &text);
        }
    });
    println!("build 10,000 notes: {built:?}");
    for (query, expected) in [("quartzite", 50), ("the", 50), (r"/ID-1\d{4}/", 50), ("lantern OR laurel", 50)] {
        let (before, scan) = timed(|| full_scan(black_box(&index), black_box(query), false, 50));
        let (after, ranked) = timed(|| index.search(black_box(query), 50));
        assert_eq!(before.results.len(), expected);
        assert_eq!(after.len(), expected);
        println!(
            "ranked `{query}`: {ranked:?}; reference scan: {scan:?}, ratio {:.3}",
            ranked.as_secs_f64() / scan.as_secs_f64()
        );
    }
    let posting_bytes = index.data.ranked.bytes();
    let field_bytes = field_bytes(&index);
    let note_bytes = index
        .data
        .notes
        .iter()
        .map(|(path, note)| {
            size_of::<VaultPath>() + path.as_str().len() + size_of::<Note>()
                - size_of::<usize>()
                - size_of::<Option<Arc<Fields>>>()
                + 3 * size_of::<[usize; 2]>()
                + note.text.len()
                + note.lower.len()
                + note.lower_path.len()
        })
        .sum::<usize>();
    println!("additional per-note field metadata: {field_bytes} bytes");
    println!("inverted index: {posting_bytes} bytes (estimated allocation payload)");
    println!("whole search index: {} bytes (estimated allocation payload)", posting_bytes + field_bytes + note_bytes);
    let (snapshot, cloned) = timed(|| black_box(&index).clone());
    println!("clone 10,000 notes: {cloned:?}");
    drop(snapshot);
    let mut text = line.repeat(40);
    text.truncate(2_000);
    let (_, set) = timed(|| index.set(path("shelf-0/note 0.md"), &text));
    println!("replace one 2,000 byte note: {set:?}");
    assert!(cloned <= Duration::from_millis(2));
    assert!(set <= Duration::from_millis(1));
}
