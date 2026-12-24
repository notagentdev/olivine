//! A line diff of two texts, for the cards and the approval bar.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffLine {
    Same(String),
    Added(String),
    Removed(String),
    /// So many unchanged lines left out.
    Gap(usize),
}

/// Past this many cells the middle part is shown as removed and added whole.
const LIMIT: usize = 4_000_000;

/// The changed lines with `context` unchanged lines around each change; the rest as `Gap`s.
/// Line endings (`\n`, `\r\n`) and a missing newline at the end do not count as changes.
pub fn diff(before: &str, after: &str, context: usize) -> Vec<DiffLine> {
    let all = lines(before, after);
    // Distance of every line to the nearest change, from both sides.
    let mut near = vec![usize::MAX; all.len()];
    let mut last = None;
    for (index, line) in all.iter().enumerate() {
        if !matches!(line, DiffLine::Same(_)) {
            last = Some(index);
        }
        if let (Some(last), Some(slot)) = (last, near.get_mut(index)) {
            *slot = index - last;
        }
    }
    let mut last = None;
    for (index, line) in all.iter().enumerate().rev() {
        if !matches!(line, DiffLine::Same(_)) {
            last = Some(index);
        }
        if let (Some(last), Some(slot)) = (last, near.get_mut(index)) {
            *slot = (*slot).min(last - index);
        }
    }
    let mut out = Vec::new();
    for (line, distance) in all.into_iter().zip(near) {
        if distance <= context {
            out.push(line);
        } else if let Some(DiffLine::Gap(count)) = out.last_mut() {
            *count += 1;
        } else {
            out.push(DiffLine::Gap(1));
        }
    }
    out
}

/// Added, removed.
pub fn counts(before: &str, after: &str) -> (usize, usize) {
    lines(before, after).iter().fold((0, 0), |(added, removed), line| match line {
        DiffLine::Added(_) => (added + 1, removed),
        DiffLine::Removed(_) => (added, removed + 1),
        _ => (added, removed),
    })
}

/// Every line of both texts, in order, removed lines before the added ones that replace them.
fn lines(before: &str, after: &str) -> Vec<DiffLine> {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let rest_a = a.get(prefix..).unwrap_or_default();
    let rest_b = b.get(prefix..).unwrap_or_default();
    let suffix = rest_a.iter().rev().zip(rest_b.iter().rev()).take_while(|(x, y)| x == y).count();
    let mid_a = rest_a.get(..rest_a.len() - suffix).unwrap_or_default();
    let mid_b = rest_b.get(..rest_b.len() - suffix).unwrap_or_default();

    let same = |lines: &[&str]| lines.iter().map(|line| DiffLine::Same((*line).to_owned())).collect::<Vec<_>>();
    let mut out = same(a.get(..prefix).unwrap_or_default());
    out.extend(middle(mid_a, mid_b));
    out.extend(same(rest_a.get(rest_a.len() - suffix..).unwrap_or_default()));
    out
}

/// The longest common subsequence of the lines, walked from the start.
fn middle(a: &[&str], b: &[&str]) -> Vec<DiffLine> {
    let (n, m) = (a.len(), b.len());
    let width = m + 1;
    if (n + 1).saturating_mul(width) > LIMIT {
        let mut out: Vec<DiffLine> = a.iter().map(|line| DiffLine::Removed((*line).to_owned())).collect();
        out.extend(b.iter().map(|line| DiffLine::Added((*line).to_owned())));
        return out;
    }
    let mut table = vec![0u32; (n + 1) * width];
    let at = |table: &[u32], i: usize, j: usize| table.get(i * width + j).copied().unwrap_or(0);
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let value = if a.get(i) == b.get(j) {
                at(&table, i + 1, j + 1) + 1
            } else {
                at(&table, i + 1, j).max(at(&table, i, j + 1))
            };
            if let Some(cell) = table.get_mut(i * width + j) {
                *cell = value;
            }
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < n || j < m {
        match (a.get(i), b.get(j)) {
            (Some(x), Some(y)) if x == y => {
                out.push(DiffLine::Same((*x).to_owned()));
                i += 1;
                j += 1;
            }
            (Some(x), y) if y.is_none() || at(&table, i + 1, j) >= at(&table, i, j + 1) => {
                out.push(DiffLine::Removed((*x).to_owned()));
                i += 1;
            }
            (_, Some(y)) => {
                out.push(DiffLine::Added((*y).to_owned()));
                j += 1;
            }
            (_, None) => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use DiffLine::*;

    fn s(text: &str) -> String {
        text.to_owned()
    }

    #[test]
    fn a_changed_line_with_context_and_gaps() {
        let before = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let after = "1\n2\n3\n4\nfive\n6\n7\n8\n9\n";
        assert_eq!(
            diff(before, after, 1),
            vec![Gap(3), Same(s("4")), Removed(s("5")), Added(s("five")), Same(s("6")), Gap(3)]
        );
        assert_eq!(counts(before, after), (1, 1));
    }

    #[test]
    fn an_empty_side() {
        assert_eq!(diff("", "a\nb\n", 3), vec![Added(s("a")), Added(s("b"))]);
        assert_eq!(diff("a\n", "", 3), vec![Removed(s("a"))]);
        assert_eq!(counts("", ""), (0, 0));
    }

    #[test]
    fn no_newline_at_the_end_and_crlf() {
        assert_eq!(diff("a\nb", "a\nb\n", 3), vec![Gap(2)], "nothing changed");
        assert_eq!(counts("a\r\nb\r\n", "a\nb\n"), (0, 0));
        assert_eq!(diff("a\nb", "a\nc", 3), vec![Same(s("a")), Removed(s("b")), Added(s("c"))]);
        assert_eq!(diff("a\r\nb", "a\r\nc", 0), vec![Gap(1), Removed(s("b")), Added(s("c"))]);
    }

    #[test]
    fn insertions_in_the_middle() {
        assert_eq!(counts("a\nb\nc\n", "a\nx\nb\ny\nc\n"), (2, 0));
    }
}
