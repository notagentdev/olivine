//! A line diff of two texts, for the cards and the approval bar.

use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffLine {
    Same(String),
    Added(String),
    Removed(String),
    /// So many unchanged lines left out.
    Gap(usize),
}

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
    middle(&a, &b)
}

/// A part of both texts that is still to be walked.
type Part<'a, 'b> = (&'a [&'b str], &'a [&'b str]);

/// The common lines of both texts, in order, with the lines only one of them has between.
///
/// Myers' walk: the search from the start meets the search from the end on the shortest way
/// through, and both halves are walked in turn. It costs the length of both texts in memory
/// instead of their product, and it gives up nothing: every line both texts share is found.
fn middle(a: &[&str], b: &[&str]) -> Vec<DiffLine> {
    let mut out = Vec::with_capacity(a.len().saturating_add(b.len()));
    let mut search = Search::new(a.len().saturating_add(b.len()));
    // The parts still to walk, the newest last: one part is walked to its end before the next.
    let mut pending: Vec<Part> = vec![(a, b)];
    while let Some((mut a, mut b)) = pending.pop() {
        loop {
            // A common start and a common end of the part are no work at all.
            let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
            for line in a.get(..prefix).unwrap_or_default() {
                out.push(DiffLine::Same((*line).to_owned()));
            }
            a = a.get(prefix..).unwrap_or_default();
            b = b.get(prefix..).unwrap_or_default();
            let suffix = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
            if suffix > 0 {
                let (a_mid, a_end) = cut(a, a.len().saturating_sub(suffix));
                let (b_mid, b_end) = cut(b, b.len().saturating_sub(suffix));
                pending.push((a_end, b_end));
                a = a_mid;
                b = b_mid;
            }
            if a.is_empty() || b.is_empty() || no_line_in_common(a, b) {
                replaced(&mut out, a, b);
                break;
            }
            let (x, y) = search.split(a, b);
            if (x == 0 && y == 0) || (x >= a.len() && y >= b.len()) {
                replaced(&mut out, a, b);
                break;
            }
            let (a_start, a_rest) = cut(a, x);
            let (b_start, b_rest) = cut(b, y);
            pending.push((a_rest, b_rest));
            a = a_start;
            b = b_start;
        }
    }
    out
}

/// The part before `at` and the part from it.
fn cut<'a, 'b>(lines: &'a [&'b str], at: usize) -> (&'a [&'b str], &'a [&'b str]) {
    (lines.get(..at).unwrap_or_default(), lines.get(at..).unwrap_or_default())
}

/// A part with nothing unchanged in it: every line of it is removed, then every line added.
fn replaced(out: &mut Vec<DiffLine>, a: &[&str], b: &[&str]) {
    out.extend(a.iter().map(|line| DiffLine::Removed((*line).to_owned())));
    out.extend(b.iter().map(|line| DiffLine::Added((*line).to_owned())));
}

/// No line of one part is a line of the other, so there is nothing for the walk to find.
fn no_line_in_common(a: &[&str], b: &[&str]) -> bool {
    let lines: HashSet<&str> = b.iter().copied().collect();
    !a.iter().any(|line| lines.contains(line))
}

/// The diagonals both searches of Myers' walk have reached, kept between splits.
struct Search {
    forward: Vec<isize>,
    backward: Vec<isize>,
    offset: usize,
    /// How wide the band of diagonals the last split reached was.
    used: usize,
}

impl Search {
    fn new(lines: usize) -> Self {
        let half = lines.div_ceil(2).saturating_add(2);
        let cells = half.saturating_mul(2).saturating_add(3);
        Self { forward: vec![-1; cells], backward: vec![-1; cells], offset: half.saturating_add(1), used: 0 }
    }

    /// A diagonal a split did not reach keeps the `-1` that says so.
    fn clear(&mut self) {
        let band = self.offset.saturating_sub(self.used)..self.offset.saturating_add(self.used).saturating_add(1);
        if let Some(cells) = self.forward.get_mut(band.clone()) {
            cells.fill(-1);
        }
        if let Some(cells) = self.backward.get_mut(band) {
            cells.fill(-1);
        }
        self.used = 0;
    }

    fn front(&self, k: isize) -> isize {
        reach(&self.forward, self.offset, k)
    }

    fn back(&self, k: isize) -> isize {
        reach(&self.backward, self.offset, k)
    }

    /// Where the walk of both texts divides, in the lines of each.
    fn split(&mut self, a: &[&str], b: &[&str]) -> (usize, usize) {
        let (n, m) = (a.len(), b.len());
        let (Ok(n_length), Ok(m_length)) = (isize::try_from(n), isize::try_from(m)) else {
            return (n, m);
        };
        let delta = n_length - m_length;
        // The two searches meet on an odd step of the forward one only when the ends start out of line.
        let odd = delta % 2 != 0;
        self.clear();
        set(&mut self.forward, self.offset, 1, 0);
        set(&mut self.backward, self.offset, 1, 0);
        // The diagonals still worth trying, given up when a search runs off the end of a text.
        let (mut front_low, mut front_high, mut back_low, mut back_high) = (0, 0, 0, 0);
        for step in 0..n.div_ceil(2).saturating_add(m.div_ceil(2)) {
            let Ok(step) = isize::try_from(step) else { break };
            self.used = usize::try_from(step).unwrap_or_default();
            let mut k = front_low - step;
            while k <= step - front_high {
                let start = if k == -step || (k != step && self.front(k - 1) < self.front(k + 1)) {
                    self.front(k + 1)
                } else {
                    self.front(k - 1) + 1
                };
                let (mut x, mut y) = (start.max(0), start.max(0) - k);
                while let (Some(left), Some(right)) = (line(a, x), line(b, y)) {
                    if left != right {
                        break;
                    }
                    x += 1;
                    y += 1;
                }
                set(&mut self.forward, self.offset, k, x);
                if x > n_length {
                    front_high += 2;
                } else if y > m_length {
                    front_low += 2;
                } else if odd {
                    // The search from the end has already come through this diagonal.
                    let across = delta - k;
                    if let Some(back) = placed(&self.backward, self.offset, across)
                        && back != -1
                        && x >= n_length - back
                    {
                        return (index(x, n), index(y, m));
                    }
                }
                k += 2;
            }
            let mut k = back_low - step;
            while k <= step - back_high {
                let start = if k == -step || (k != step && self.back(k - 1) < self.back(k + 1)) {
                    self.back(k + 1)
                } else {
                    self.back(k - 1) + 1
                };
                let (mut x, mut y) = (start.max(0), start.max(0) - k);
                while let (Some(left), Some(right)) = (from_end(a, x), from_end(b, y)) {
                    if left != right {
                        break;
                    }
                    x += 1;
                    y += 1;
                }
                set(&mut self.backward, self.offset, k, x);
                if x > n_length {
                    back_high += 2;
                } else if y > m_length {
                    back_low += 2;
                } else if !odd {
                    let across = delta - k;
                    if let Some(front) = placed(&self.forward, self.offset, across)
                        && front != -1
                        && front >= n_length - x
                    {
                        return (index(front, n), index(front - across, m));
                    }
                }
                k += 2;
            }
        }
        (n, m)
    }
}

/// The line `at`, or `None` past either end.
fn line<'a>(lines: &[&'a str], at: isize) -> Option<&'a str> {
    usize::try_from(at).ok().and_then(|at| lines.get(at)).copied()
}

/// The line `at` counted from the end, or `None` past either end.
fn from_end<'a>(lines: &[&'a str], at: isize) -> Option<&'a str> {
    let at = usize::try_from(at).ok()?;
    lines.get(lines.len().checked_sub(at.checked_add(1)?)?).copied()
}

/// A line number the walk reached, kept inside the text.
fn index(value: isize, limit: usize) -> usize {
    usize::try_from(value).map(|value| value.min(limit)).unwrap_or(0)
}

/// The reach on diagonal `k`, or `None` where neither search has been.
fn placed(cells: &[isize], offset: usize, k: isize) -> Option<isize> {
    offset.checked_add_signed(k).and_then(|at| cells.get(at)).copied()
}

fn reach(cells: &[isize], offset: usize, k: isize) -> isize {
    placed(cells, offset, k).unwrap_or(-1)
}

fn set(cells: &mut [isize], offset: usize, k: isize, reach: isize) {
    if let Some(cell) = offset.checked_add_signed(k).and_then(|at| cells.get_mut(at)) {
        *cell = reach;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DiffLine::*;

    fn s(text: &str) -> String {
        text.to_owned()
    }

    #[test]
    fn bisect_keeps_an_optimal_subsequence_and_reproduces_both_inputs() {
        // Every pair of texts of up to five lines from a two-line alphabet.
        let texts: Vec<Vec<&str>> = (1..64u32)
            .map(|code| (0..code.ilog2()).map(|i| if code >> i & 1 == 0 { "x" } else { "y" }).collect())
            .collect();
        for a in &texts {
            for b in &texts {
                let mut lengths = vec![vec![0; b.len() + 1]; a.len() + 1];
                for (i, x) in a.iter().enumerate() {
                    for (j, y) in b.iter().enumerate() {
                        lengths[i + 1][j + 1] =
                            if x == y { lengths[i][j] + 1 } else { lengths[i + 1][j].max(lengths[i][j + 1]) };
                    }
                }
                let changes = middle(a, b);
                let mut before = Vec::new();
                let mut after = Vec::new();
                let mut kept = 0;
                for change in &changes {
                    match change {
                        Same(text) => {
                            before.push(text.as_str());
                            after.push(text.as_str());
                            kept += 1;
                        }
                        Added(text) => after.push(text.as_str()),
                        Removed(text) => before.push(text.as_str()),
                        Gap(_) => panic!("a gap in a complete diff"),
                    }
                }
                assert_eq!((&before, &after), (a, b));
                assert_eq!(kept, lengths[a.len()][b.len()], "{a:?} -> {b:?}");
            }
        }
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
    fn distant_edits_keep_the_unchanged_middle_and_context() {
        let middle = (1..=12_000).map(|i| i.to_string()).collect::<Vec<_>>();
        let before = format!("old start\r\n{}\r\nold end\r\n", middle.join("\r\n"));
        let after = format!("new start\n{}\nnew end", middle.join("\n"));

        assert_eq!(counts(&before, &after), (2, 2));
        assert_eq!(
            diff(&before, &after, 1),
            vec![
                Removed(s("old start")),
                Added(s("new start")),
                Same(s("1")),
                Gap(11_998),
                Same(s("12000")),
                Removed(s("old end")),
                Added(s("new end")),
            ]
        );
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

    #[test]
    fn many_changes_keep_every_unchanged_line_in_order() {
        let line = |i: usize| format!("line {i}");
        let before = (0..20_000).map(line).collect::<Vec<_>>().join("\n");
        let after = (0..20_000)
            .map(|i| if i % 500 == 0 { format!("changed {i}") } else { line(i) })
            .collect::<Vec<_>>()
            .join("\n");

        assert_eq!(counts(&before, &after), (40, 40));
        let all = diff(&before, &after, usize::MAX);
        let kept: Vec<String> = all
            .iter()
            .filter_map(|line| match line {
                Same(text) => Some(text.clone()),
                _ => None,
            })
            .collect();
        let expected: Vec<String> = (0..20_000).filter(|i| i % 500 != 0).map(line).collect();
        assert_eq!(kept, expected, "every unchanged line is kept, in order");
        assert!(!all.iter().any(|line| matches!(line, Gap(_))), "no context, no gap");
    }

    #[test]
    fn texts_with_no_line_in_common_are_removed_and_added_whole() {
        let before = (0..5_000).map(|i| format!("left {i}")).collect::<Vec<_>>().join("\n");
        let after = (0..6_000).map(|i| format!("right {i}")).collect::<Vec<_>>().join("\n");

        assert_eq!(counts(&before, &after), (6_000, 5_000));
        let all = diff(&before, &after, 0);
        assert_eq!(all.iter().filter(|line| matches!(line, Same(_))).count(), 0);
        assert_eq!(all.iter().filter(|line| matches!(line, Removed(_))).count(), 5_000);
        assert_eq!(all.iter().filter(|line| matches!(line, Added(_))).count(), 6_000);
    }

    #[test]
    fn a_line_inserted_among_identical_lines() {
        let before = format!("head\n{}tail\n", "x\n".repeat(1_000));
        let after = format!("head\n{}x\ntail\n", "x\n".repeat(1_000));

        assert_eq!(counts(&before, &after), (1, 0));
        let all = diff(&before, &after, usize::MAX);
        assert_eq!(all.first(), Some(&Same(s("head"))));
        assert_eq!(all.last(), Some(&Same(s("tail"))));
        assert_eq!(all.iter().filter(|line| matches!(line, Added(_))).count(), 1);
        let changes_only: Vec<DiffLine> =
            diff(&before, &after, 0).into_iter().filter(|line| !matches!(line, Gap(_))).collect();
        assert_eq!(changes_only, vec![Added(s("x"))]);
    }

    #[test]
    fn distant_edits_among_identical_lines() {
        let repeated = "}\n{\n".repeat(2_000);
        let before = format!("one\n{repeated}two\n");
        let after = format!("ONE\n{repeated}TWO\n");

        assert_eq!(counts(&before, &after), (2, 2));
        let all = diff(&before, &after, usize::MAX);
        assert_eq!(all.iter().filter(|line| matches!(line, Same(_))).count(), 4_000);
        assert_eq!(all.first(), Some(&Removed(s("one"))));
        assert_eq!(all.get(1), Some(&Added(s("ONE"))));
        assert_eq!(all.get(all.len().saturating_sub(2)), Some(&Removed(s("two"))));
        assert_eq!(all.last(), Some(&Added(s("TWO"))));
    }
}
