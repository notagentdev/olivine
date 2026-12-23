// Ported from NotTerm (MIT), crates/notterm-terminal/src/terminal.rs.

use std::sync::OnceLock;

use alacritty_terminal::grid::{Dimensions, Grid};
use alacritty_terminal::term::cell::{Cell, Flags, Hyperlink};
use regex::Regex;

/// One visible segment of a URL or file path. Rows and columns are zero-based.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedLink {
    pub line: i32,
    pub col: usize,
    pub len: usize,
    pub text: String,
    pub file_line: Option<u32>,
    pub file_col: Option<u32>,
    pub is_url: bool,
    /// Segments of the same wrapped link share this group within one detection pass.
    pub wrap_group: usize,
}

#[derive(Default)]
struct Row {
    text: String,
    cells: Vec<(usize, usize)>, // byte offset to column, excluding wide spacers
    wrapped: bool,
    width: usize,
}

impl Row {
    fn column(&self, byte: usize) -> usize {
        let at = self.cells.partition_point(|(offset, _)| *offset < byte);
        self.cells.get(at).map_or(self.width, |(_, col)| *col)
    }

    fn suffix(&self, col: usize) -> &str {
        let at = self.cells.partition_point(|(_, cell)| *cell < col);
        self.cells.get(at).and_then(|(byte, _)| self.text.get(*byte..)).unwrap_or_default()
    }
}

pub(crate) fn detect(grid: &Grid<Cell>) -> Vec<DetectedLink> {
    let mut rows: Vec<_> = (0..grid.screen_lines()).map(|_| Row::default()).collect();
    let mut explicit = Vec::<DetectedLink>::new();
    let mut previous: Option<(Hyperlink, usize)> = None;
    for item in grid.display_iter() {
        let line = item.point.line.0 + grid.display_offset() as i32;
        let col = item.point.column.0;
        let Some(row) = usize::try_from(line).ok().and_then(|line| rows.get_mut(line)) else { continue };
        row.width = col + 1;
        row.wrapped = item.cell.flags.contains(Flags::WRAPLINE);
        if !item.cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            row.cells.push((row.text.len(), col));
            row.text.push(item.cell.c);
        }

        let Some(link) = item.cell.hyperlink() else {
            previous = None;
            continue;
        };
        if let Some((last, group)) = &previous
            && link == *last
        {
            if let Some(segment) = explicit.last_mut()
                && segment.line == line
            {
                segment.len += 1;
            } else {
                explicit.push(explicit_link(&link, line, col, *group));
            }
        } else {
            let group = explicit.len();
            explicit.push(explicit_link(&link, line, col, group));
            previous = Some((link, group));
        }
    }

    let mut found = infer(&rows, explicit.len());
    // OSC 8 provides the actual target and wins over guesses on those cells.
    found.retain(|guess| {
        let start = explicit.partition_point(|link| link.line < guess.line);
        !explicit
            .iter()
            .skip(start)
            .take_while(|link| link.line == guess.line)
            .any(|link| guess.col < link.col + link.len && link.col < guess.col + guess.len)
    });
    found.extend(explicit);
    found
}

fn explicit_link(link: &Hyperlink, line: i32, col: usize, wrap_group: usize) -> DetectedLink {
    DetectedLink {
        line,
        col,
        len: 1,
        text: link.uri().to_string(),
        file_line: None,
        file_col: None,
        is_url: true,
        wrap_group,
    }
}

fn infer(rows: &[Row], mut wrap_group: usize) -> Vec<DetectedLink> {
    static LINK_REGEX: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(regex) = LINK_REGEX.get_or_init(|| {
        Regex::new(r#"(?:(?:https?|ftp|file|ssh|git|mailto|tel|magnet|ipfs|gemini|gopher|news)://[^\s<>"'`{}\[\]|\\^]+|(?:~?/|\.{1,2}/|\.[a-zA-Z][\w.-]*/)[^\s<>"'`{}\[\]|\\^()]+|(?:[a-zA-Z]:[\\/]|(?:\.{1,2}|~)\\)[^\s<>"'`{}\[\]|^()]+)"#).ok()
    }) else { return Vec::new() };

    let mut found = Vec::new();
    let mut input = rows.iter().enumerate();
    while let Some((line, first)) = input.next() {
        let mut text = String::new();
        let mut parts = Vec::new();
        let mut current = (line, first);
        loop {
            let (line, row) = current;
            let end_trimmed = row.text.trim_end_matches(' ');
            let part = if parts.is_empty() { end_trimmed } else { end_trimmed.trim_start_matches(' ') };
            let start = text.len();
            text.push_str(part);
            parts.push((line, row, start..text.len(), end_trimmed.len() - part.len()));
            if !row.wrapped {
                break;
            }
            let Some(next) = input.next() else { break };
            current = next;
        }

        for matched in regex.find_iter(&text) {
            let start = matched.start();
            // A slash inside a relative token such as `src/lib.rs` is not
            // the start of an absolute path.
            if text
                .get(..start)
                .and_then(|prefix| prefix.chars().next_back())
                .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\' | '~'))
            {
                continue;
            }
            let link = trim_url_trailing(matched.as_str());
            let is_url = link.contains("://");
            let (file_line, file_col) = if is_url { (None, None) } else { path_line_col(link) };
            let end = start + link.len();
            let group = wrap_group;
            wrap_group += 1;
            for (line, row, range, indent) in &parts {
                let from = range.start.max(start);
                let to = range.end.min(end);
                if from < to {
                    let col = row.column(indent + (from - range.start));
                    let len = row.column(indent + (to - range.start)).saturating_sub(col);
                    found.push(DetectedLink {
                        line: *line as i32,
                        col,
                        len,
                        text: link.to_string(),
                        file_line,
                        file_col,
                        is_url,
                        wrap_group: group,
                    });
                }
            }
        }
    }

    // Real terminal wraps were joined above. TUIs can also wrap a URL using
    // separate cursor-addressed rows; extend a link over plausible fragments.
    let mut continuations = Vec::new();
    for group in found.chunk_by_mut(|left, right| left.wrap_group == right.wrap_group) {
        if let Some((first, last)) = group.first().zip(group.last())
            && first.col != 0
            && last.is_url
        {
            let (text, segments) = extend_tui_link(rows, last);
            if !segments.is_empty() {
                for segment in group.iter_mut() {
                    segment.text.clone_from(&text);
                }
                continuations.extend(segments);
            }
        }
    }
    found.extend(continuations);
    found
}

fn extend_tui_link(rows: &[Row], link: &DetectedLink) -> (String, Vec<DetectedLink>) {
    let mut text = link.text.clone();
    let mut segments: Vec<DetectedLink> = Vec::new();
    let line = link.line as usize;
    let Some(start) = rows.get(line) else { return (text, segments) };
    let suffix = start.suffix(link.col + link.len).trim_end();
    if start.wrapped || suffix.chars().count() > 3 || suffix.chars().any(char::is_alphabetic) {
        return (text, segments);
    }
    for (line, row) in rows.iter().enumerate().skip(line + 1) {
        let trimmed = row.text.trim_end();
        let content = trimmed.trim_start_matches(' ');
        let indent = trimmed.len() - content.len();
        if content.contains("://") {
            break;
        }
        let end = content.char_indices().find(|(_, ch)| !url_char(*ch)).map_or(content.len(), |(idx, _)| idx);
        let Some((raw, remaining)) = content.split_at_checked(end) else { break };
        let candidate = format!("{text}{raw}");
        let Some(extension) = trim_url_trailing(&candidate).get(text.len()..) else { break };
        if !extension.chars().any(char::is_alphanumeric)
            || extension.chars().all(char::is_alphabetic)
            || (!extension.contains('/') && !extension.chars().any(|ch| ch.is_ascii_digit()) && content.contains(' '))
        {
            break;
        }
        let col = row.column(indent);
        let len = row.column(indent + extension.len()).saturating_sub(col);
        text.push_str(extension);
        segments.push(DetectedLink {
            line: line as i32,
            col,
            len,
            text: String::new(),
            file_line: None,
            file_col: None,
            is_url: true,
            wrap_group: link.wrap_group,
        });
        if extension.len() < raw.len()
            || remaining.trim_end().chars().count() > 3
            || remaining.chars().any(char::is_alphanumeric)
        {
            break;
        }
    }
    for segment in &mut segments {
        segment.text.clone_from(&text);
    }
    (text, segments)
}

fn url_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%".contains(c)
}

fn trim_url_trailing(mut text: &str) -> &str {
    while let Some(last) = text.chars().next_back() {
        if ".,:;!?".contains(last) || (last == ')' && text.matches(')').count() > text.matches('(').count()) {
            text = text.strip_suffix(last).unwrap_or(text);
        } else {
            break;
        }
    }
    text
}

fn path_line_col(path: &str) -> (Option<u32>, Option<u32>) {
    if let Some((base, tail)) = path.rsplit_once(':')
        && let Ok(number) = tail.parse()
    {
        if let Some((_, line)) = base.rsplit_once(':')
            && let Ok(line) = line.parse()
        {
            return (Some(line), Some(number));
        }
        return (Some(number), None);
    }
    (None, None)
}

#[cfg(test)]
mod links_tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::test::TermSize;
    use alacritty_terminal::term::{Config, Term};
    use alacritty_terminal::vte::ansi::Processor;

    use super::*;

    fn links(text: &str, width: usize) -> Vec<DetectedLink> {
        let mut term = Term::new(Config::default(), &TermSize::new(width, 10), VoidListener);
        let mut processor: Processor = Processor::new();
        processor.advance(&mut term, text.as_bytes());
        detect(term.grid())
    }

    #[test]
    fn paths_and_punctuation_after_a_wide_cell() {
        let found = links("界 https://example.test/a_(b)), ./src/lib.rs:3:8 C:\\src\\note.md:2", 100);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].col, 3);
        assert_eq!(found[0].text, "https://example.test/a_(b)");
        assert_eq!((found[1].file_line, found[1].file_col), (Some(3), Some(8)));
        assert_eq!((found[2].is_url, found[2].file_line), (false, Some(2)));
    }

    #[test]
    fn wrapped_links_and_explicit_targets() {
        let wrapped = links("https://example.test/wrapped/path", 16);
        assert_eq!(wrapped.len(), 3);
        assert!(
            wrapped.iter().all(
                |link| link.wrap_group == wrapped[0].wrap_group && link.text == "https://example.test/wrapped/path"
            )
        );
        let found = links("\x1b]8;;https://target.test\x07https://label.test\x1b]8;;\x07", 60);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].text, "https://target.test");
    }

    #[test]
    fn wrapped_explicit_label_keeps_a_single_target() {
        let found = links("\x1b]8;;https://target.test\x07abcdef\x1b]8;;\x07", 4);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].len, found[1].len), (4, 2));
        assert_eq!(found[0].wrap_group, found[1].wrap_group);
        assert!(found.iter().all(|link| link.text == "https://target.test"));
    }

    #[test]
    fn continuation_stops_at_punctuation_and_plain_paths_have_no_location() {
        let found = links("  https://example.test/\r\n  part2.\r\n  part3\r\n./notes.md", 60);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].text, "https://example.test/part2");
        let path = found.iter().find(|link| !link.is_url).unwrap();
        assert_eq!((path.file_line, path.file_col), (None, None));
    }

    #[test]
    fn extends_tui_links_but_not_prose() {
        let found = links("  https://example.test/one/\r\n  two/123\r\n  Next is prose", 60);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|link| link.text == "https://example.test/one/two/123"));
    }
}
