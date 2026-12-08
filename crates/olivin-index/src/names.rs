//! Finding a file by typing part of its name: the characters of the query have
//! to appear in the path in order, and the best match comes first.

use std::cmp::Reverse;

/// What each factor of a name match is worth. A match in the file name is worth
/// more than anything that happens in a folder name, then come word starts and
/// characters in a row; the length of the name is a small penalty.
const FILE_NAME: i32 = 1000;
const WORD_START: i32 = 25;
const CONSECUTIVE: i32 = 40;

/// A name the query matches, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct NameMatch {
    /// The position of the name in the list that was searched.
    pub index: usize,
    /// How good the match is; higher is better.
    pub score: i32,
    /// Byte offsets in the name of the matched characters, for highlighting.
    pub positions: Vec<usize>,
}

/// The names `query` matches, best first, at most `limit`.
///
/// The characters of the query must appear in a name in that order, ignoring
/// case; whitespace in the query is ignored. An empty query matches every name,
/// in the order given, with no positions.
pub fn match_names(query: &str, names: &[&str], limit: usize) -> Vec<NameMatch> {
    let mut needle: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).collect();
    if needle.is_empty() {
        return names
            .iter()
            .take(limit)
            .enumerate()
            .map(|(index, _)| NameMatch { index, score: 0, positions: Vec::new() })
            .collect();
    }
    needle.shrink_to_fit();
    // Names are mostly ASCII, and so are queries: a byte loop is much cheaper
    // than decoding every name character by character.
    let ascii: Option<Vec<u8>> =
        needle.iter().all(char::is_ascii).then(|| needle.iter().map(|c| c.to_ascii_lowercase() as u8).collect());

    let mut found: Vec<NameMatch> = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let best = match ascii.as_deref() {
            Some(needle) if name.is_ascii() => best_match_bytes(needle, name),
            _ => best_match(&needle, name),
        };
        if let Some((score, positions)) = best {
            found.push(NameMatch { index, score, positions });
        }
    }
    // Stable, so names of equal score keep the order they were given in.
    found.sort_by_key(|found| Reverse(found.score));
    found.truncate(limit);
    found
}

/// The best placement of `needle` in an ASCII `name`, as a score and byte offsets.
fn best_match_bytes(needle: &[u8], name: &str) -> Option<(i32, Vec<usize>)> {
    let bytes = name.as_bytes();
    let first = *needle.first()?;
    let file_name = name.rfind('/').map_or(0, |slash| slash + 1);
    let mut best: Option<(i32, Vec<usize>)> = None;
    let mut positions: Vec<usize> = Vec::with_capacity(needle.len());
    for (start, byte) in bytes.iter().enumerate() {
        if byte.to_ascii_lowercase() != first {
            continue;
        }
        if let Some(score) = match_bytes(bytes, start, needle, &mut positions)
            && best.as_ref().is_none_or(|(best_score, _)| score > *best_score)
        {
            best = Some((score, positions.clone()));
        }
    }

    let (score, positions) = best?;
    let in_file_name = positions.first().is_some_and(|start| *start >= file_name);
    let bonus = if in_file_name { FILE_NAME } else { 0 };
    Some((score + bonus - name.len() as i32, positions))
}

/// [`match_from`] for ASCII bytes.
fn match_bytes(name: &[u8], start: usize, needle: &[u8], positions: &mut Vec<usize>) -> Option<i32> {
    let mut score = if word_start_bytes(name, start) { WORD_START } else { 0 };
    positions.clear();
    positions.push(start);
    let mut previous_end = start + 1;
    let mut from = start + 1;
    for &want in needle.iter().skip(1) {
        let offset = from + name.get(from..)?.iter().position(|byte| byte.to_ascii_lowercase() == want)?;
        if offset == previous_end {
            score += CONSECUTIVE;
        }
        if word_start_bytes(name, offset) {
            score += WORD_START;
        }
        positions.push(offset);
        previous_end = offset + 1;
        from = offset + 1;
    }
    Some(score)
}

/// Whether the byte at `offset` starts a word in an ASCII `name`.
fn word_start_bytes(name: &[u8], offset: usize) -> bool {
    match offset {
        0 => true,
        _ => name.get(offset - 1).is_none_or(|byte| !byte.is_ascii_alphanumeric()),
    }
}

/// The best placement of `needle` in `name`, as a score and byte offsets.
fn best_match(needle: &[char], name: &str) -> Option<(i32, Vec<usize>)> {
    let first = *needle.first()?;
    let file_name = name.rfind('/').map_or(0, |slash| slash + 1);
    let mut best: Option<(i32, Vec<usize>)> = None;
    // One `positions` buffer for every candidate start: a candidate is only
    // copied when it beats the best so far.
    let mut positions: Vec<usize> = Vec::with_capacity(needle.len());
    for (start, c) in name.char_indices() {
        if same_char(c, first)
            && let Some(score) = match_from(name, start, needle, &mut positions)
            && best.as_ref().is_none_or(|(best_score, _)| score > *best_score)
        {
            best = Some((score, positions.clone()));
        }
    }

    let (score, positions) = best?;
    let in_file_name = positions.first().is_some_and(|start| *start >= file_name);
    let bonus = if in_file_name { FILE_NAME } else { 0 };
    let length = name.chars().count() as i32;
    Some((score + bonus - length, positions))
}

/// Matches `needle` from `start` onwards, greedily: the earliest possible
/// character wins, which keeps the matched characters as close as possible.
fn match_from(name: &str, start: usize, needle: &[char], positions: &mut Vec<usize>) -> Option<i32> {
    let mut score = if is_word_start(name, start) { WORD_START } else { 0 };
    positions.clear();
    positions.push(start);
    let mut previous_end = start;
    let mut chars = name.char_indices().skip_while(|(offset, _)| *offset <= start);
    for &want in needle.iter().skip(1) {
        let (offset, len) =
            chars.by_ref().find(|(_, c)| same_char(*c, want)).map(|(offset, c)| (offset, c.len_utf8()))?;
        if offset == previous_end {
            score += CONSECUTIVE;
        }
        if is_word_start(name, offset) {
            score += WORD_START;
        }
        positions.push(offset);
        previous_end = offset + len;
    }
    Some(score)
}

/// Whether the character at `offset` is not inside a word.
fn is_word_start(name: &str, offset: usize) -> bool {
    name.get(..offset).is_some_and(|before| before.chars().next_back().is_none_or(|c| !c.is_alphanumeric()))
}

/// Whether two characters are the same when case is ignored.
fn same_char(a: char, b: char) -> bool {
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(&b);
    }
    a == b || lower(a) == lower(b)
}

/// The lower-case form of `c`, as one character.
fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn indexes(found: &[NameMatch]) -> Vec<usize> {
        found.iter().map(|found| found.index).collect()
    }

    #[test]
    fn matches_characters_in_order() {
        let names = ["axbxc.md", "cbax.md", "ab.md"];
        assert_eq!(indexes(&match_names("abc", &names, 10)), [0]);
    }

    #[test]
    fn ignores_case() {
        let names = ["Harbor.md"];
        assert_eq!(indexes(&match_names("HARBOR", &names, 10)), [0]);
        assert_eq!(indexes(&match_names("harbor", &names, 10)), [0]);
        let names = ["Über.md", "Привет.md"];
        assert_eq!(indexes(&match_names("üb", &names, 10)), [0]);
        assert_eq!(indexes(&match_names("ПРИВ", &names, 10)), [1]);
    }

    #[test]
    fn file_name_beats_folder_name() {
        let names = ["harbor/notes.md", "notes/harbor.md"];
        assert_eq!(indexes(&match_names("harbor", &names, 10)), [1, 0]);
    }

    #[test]
    fn word_start_beats_middle_of_word() {
        let names = ["unharbor notes.md", "harbor notes.md"];
        assert_eq!(indexes(&match_names("harbor", &names, 10)), [1, 0]);
    }

    #[test]
    fn consecutive_beats_scattered() {
        let names = ["h a r b o r notes.md", "harbor notes.md"];
        assert_eq!(indexes(&match_names("harbor", &names, 10)), [1, 0]);
    }

    #[test]
    fn shorter_beats_longer() {
        let names = ["harbor notes and more.md", "harbor notes.md"];
        assert_eq!(indexes(&match_names("harbor", &names, 10)), [1, 0]);
    }

    #[test]
    fn equal_matches_keep_their_order() {
        let names = ["harbor.md", "harbor.md", "harbor.md"];
        let found = match_names("harbor", &names, 10);
        assert_eq!(indexes(&found), [0, 1, 2]);
        assert!(found.windows(2).all(|pair| pair.first().map(|a| a.score) == pair.get(1).map(|b| b.score)));
    }

    #[test]
    fn limit_caps_the_result() {
        let names = ["harbor.md", "harbor notes.md", "a/harbor.md"];
        assert_eq!(match_names("harbor", &names, 2).len(), 2);
        assert_eq!(match_names("harbor", &names, 0), []);
        assert_eq!(match_names("harbor", &names, 99).len(), 3);
    }

    #[test]
    fn empty_query_matches_everything() {
        let names = ["b.md", "a.md"];
        let found = match_names("", &names, 5);
        assert_eq!(indexes(&found), [0, 1]);
        assert!(found.iter().all(|found| found.positions.is_empty()));
        assert_eq!(indexes(&match_names("  \t ", &names, 1)), [0]);
    }

    #[test]
    fn whitespace_in_the_query_is_ignored() {
        let names = ["harbor.md"];
        let found = match_names("h ar\tbo r", &names, 10);
        assert_eq!(indexes(&found), [0]);
        assert_eq!(found.first().map(|found| found.positions.clone()), Some(vec![0, 1, 2, 3, 4, 5]));
    }

    #[test]
    fn positions_are_the_byte_offsets_of_the_matched_characters() {
        let names = ["Harbor.md"];
        assert_eq!(match_names("hb", &names, 1).first().map(|found| found.positions.clone()), Some(vec![0, 3]));

        // `ö` and `Ü` are two bytes each, so the offsets count them twice:
        // `Ü` starts at byte 8 and `b` at byte 10.
        let names = ["Wörter/Über.md"];
        let found = match_names("üb", &names, 1);
        let positions = found.first().map(|found| found.positions.clone()).unwrap_or_default();
        assert_eq!(positions, [8, 10]);
        let name = names.first().copied().unwrap_or_default();
        for position in positions {
            assert!(name.is_char_boundary(position), "{position} is inside a character of {name}");
        }
    }

    #[test]
    fn no_match_for_a_longer_query_or_a_gap() {
        let names = ["harbor.md", "harbor.md"];
        assert!(match_names("harborharbor", &names, 10).is_empty());
        assert!(match_names("harborzz", &names, 10).is_empty());
        assert!(match_names("zzz", &names, 10).is_empty());
        assert!(match_names("zzz", &[], 10).is_empty());
    }

    // ------------------------------------------------------------ benchmarks

    /// xorshift64: the benchmark input is the same on every run.
    fn below(state: &mut u64, limit: usize) -> usize {
        let mut x = *state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *state = x;
        (x % limit as u64) as usize
    }

    #[test]
    #[ignore = "benchmark: prints the time and asserts the target"]
    fn benchmark_five_character_query_over_ten_thousand_names() {
        use std::time::{Duration, Instant};

        const NOUNS: &[&str] = &[
            "Harbor",
            "Meridian",
            "Lighthouse",
            "Orchard",
            "Furnace",
            "Compass",
            "Lantern",
            "Terrace",
            "Wanderer",
            "Bastion",
            "Meadow",
            "Sparrow",
        ];
        const ADJECTIVES: &[&str] =
            &["Quiet", "Hidden", "Golden", "Broken", "Slow", "Bright", "Forgotten", "Narrow", "Distant"];
        const PLACES: &[&str] = &["notes", "journal/daily", "projects/olivin", "archive/2019", "topics"];

        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let names: Vec<String> = (0..10_000)
            .map(|index| {
                let place = PLACES[below(&mut state, PLACES.len())];
                let adjective = ADJECTIVES[below(&mut state, ADJECTIVES.len())];
                let noun = NOUNS[below(&mut state, NOUNS.len())];
                let other = NOUNS[below(&mut state, NOUNS.len())];
                format!("{place}/{adjective} {noun}/{other} {index}.md")
            })
            .collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let bytes = names.iter().map(String::len).sum::<usize>() / names.len();

        let start = Instant::now();
        let found = match_names("harbo", &refs, 20);
        let elapsed = start.elapsed();
        println!("match_names over 10,000 names of about {bytes} bytes: {elapsed:?}, {} matches", found.len());
        assert!(!found.is_empty());
        assert!(elapsed < Duration::from_millis(3), "name search took {elapsed:?}");
    }
}
