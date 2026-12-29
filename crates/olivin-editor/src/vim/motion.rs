//! The motions of the Vim keys that need more than the text: the screen, the
//! marks, the folds, the links and the searches.

use std::ops::Range;

use gpui::{Context, point, px};

use super::pattern::Pattern;
use super::session;
use super::text::*;
use super::{Editor, EditorEvent, Motion, Operator, Span, VimHost, VimMode};

impl Editor {
    /// `g` and the key after it.
    pub(super) fn vim_goto(&mut self, c: char, cx: &mut Context<Self>) {
        let count = self.vim.count.take().unwrap_or(1);
        match c {
            'g' | 'e' | 'E' | '0' | '^' | '$' | 'm' | '_' => {
                let motion = match c {
                    'g' => Motion::Top,
                    'e' => Motion::BackEnd,
                    'E' => Motion::BackEndBig,
                    '0' => Motion::Zero,
                    '^' => Motion::First,
                    '$' => Motion::End,
                    'm' => Motion::Column,
                    _ => Motion::Under,
                };
                self.vim_jump_to(motion, count, cx);
            }
            'j' | 'k' => self.vim_screen_lines(c == 'j', count, cx),
            'o' => self.vim_jump_to(Motion::Byte(count.saturating_sub(1)), 1, cx),
            'v' => self.vim_restore_visual(cx),
            'J' => self.vim_join(count, false, cx),
            'f' | 'd' | 'x' => self.vim_open_link(c, cx),
            'i' => {
                let at = self.vim.last_insert.unwrap_or_else(|| self.vim_from());
                self.vim_insert(super::Insert::Here, at, count, cx);
            }
            'I' => {
                let from = self.vim_from();
                let start = line_start(self.text(), from);
                self.vim_insert(super::Insert::Here, start, count, cx);
            }
            'n' | 'N' => self.vim_search_match(c == 'n', count, cx),
            'p' | 'P' => {
                let from = self.vim_from();
                self.vim_put(from, c == 'p', count, None, cx);
            }
            '~' | 'u' | 'U' | 'q' | 'w' => {
                let op = match c {
                    '~' => Operator::Toggle,
                    'u' => Operator::Case { upper: false },
                    'U' => Operator::Case { upper: true },
                    _ => Operator::Wrap,
                };
                self.vim.operator = Some(super::Pending { op, count: Some(count), register: self.vim.register.take() });
            }
            '*' | '#' => self.vim_search_word(false, c == '*', count, cx),
            _ => self.vim.cancel(),
        }
    }

    /// `z` and the key after it: the screen and the folds.
    pub(super) fn vim_zee(&mut self, c: char, cx: &mut Context<Self>) {
        let count = self.vim.count.take().unwrap_or(1);
        match c {
            'z' | '.' => return self.vim_center(0.5, cx),
            't' | '-' | '\n' | '\r' => return self.vim_center(0.0, cx),
            'b' => return self.vim_center(1.0, cx),
            'j' | 'k' => return self.vim_fold_step(c == 'j', count, cx),
            _ => {}
        }
        self.vim_fold(c, cx);
    }

    /// `zz`, `zt` and `zb`: the caret's line at `fraction` of the screen.
    fn vim_center(&mut self, fraction: f32, cx: &mut Context<Self>) {
        let height = self.column.get().size.height;
        let at = self.buffer.cursor();
        let layout = self.layout.borrow();
        if height <= px(0.) {
            return;
        }
        let top = layout.caret(at).y;
        let line = layout.line_height_at(at);
        let scroll = (top - (height - line) * fraction).max(px(0.));
        drop(layout);
        self.scroll.set(scroll);
        self.reveal.set(false);
        cx.notify();
    }

    /// `H`, `M`, `L`, `gj`, `gk`, `|` and `go`: the motions that go by the screen.
    pub(super) fn vim_screen_motion(&self, motion: Motion, from: usize, count: usize) -> Option<usize> {
        let height = self.column.get().size.height;
        let layout = self.layout.borrow();
        let source = self.text();
        if height <= px(0.) {
            return None;
        }
        let row = line_start(source, from);
        let offset_for = |y| {
            let at = layout.index_for_point(point(px(0.), y));
            let row = line_start(source, at);
            first_nonblank(source, row, line_end(source, row))
        };
        let scroll = self.scroll.get();
        let line = layout.line_height_at(from);
        match motion {
            Motion::ScreenTop => Some(offset_for(scroll)),
            Motion::ScreenMiddle => Some(offset_for(scroll + height / 2.)),
            Motion::ScreenBottom => Some(offset_for((scroll + height - line).max(scroll))),
            Motion::Column => Some(advance(source, row, line_end(source, row), count.saturating_sub(1))),
            Motion::ScreenDown | Motion::ScreenUp => {
                let down = motion == Motion::ScreenDown;
                let row = layout.index_for_point(point(px(0.), layout.caret(from).y));
                let at = line_start(source, row);
                let at = self.vim_text(&layout).line_steps(at, count, down);
                let at = line_start(source, at);
                Some(first_nonblank(source, at, line_end(source, at)))
            }
            Motion::Byte(at) => Some(at.min(source.len())),
            _ => None,
        }
    }

    /// `gj` and `gk`.
    fn vim_screen_lines(&mut self, down: bool, count: usize, cx: &mut Context<Self>) {
        let from = self.vim_from();
        let Some(to) = self.vim_screen_motion(if down { Motion::ScreenDown } else { Motion::ScreenUp }, from, count)
        else {
            return;
        };
        let mode = self.vim.mode.unwrap_or(VimMode::Normal);
        self.vim_move(from, to, mode, cx);
    }

    /// `f`, `F`, `t` and `T`: the character `c` on the caret's line.
    pub(super) fn vim_find_char(&mut self, c: char, forward: bool, until: bool, count: usize, cx: &mut Context<Self>) {
        self.vim.find = Some((c, forward, until));
        self.repeat_find(forward, count, cx);
    }

    /// `;` and `,`: the last `f`, `F`, `t` or `T` again.
    pub(super) fn vim_find_repeat(&mut self, same: bool, count: usize, cx: &mut Context<Self>) {
        let Some((c, forward, until)) = self.vim.find else { return };
        self.vim.find = Some((c, forward == same, until));
        self.repeat_find(forward == same, count, cx);
    }

    fn repeat_find(&mut self, forward: bool, count: usize, cx: &mut Context<Self>) {
        let Some((c, _, until)) = self.vim.find else { return };
        let source = self.text().to_owned();
        let from = self.vim_from();
        let row = line_start(&source, from);
        let end = line_end(&source, from);
        let mut at = from;
        let mut found = None;
        for _ in 0..count.max(1) {
            let next = if forward {
                let start = next(&source, at).max(row);
                source.get(start..end).and_then(|value| value.find(c)).map(|index| start + index)
            } else {
                source.get(row..at).and_then(|value| value.rfind(c)).map(|index| row + index)
            };
            let Some(next) = next else { break };
            at = next;
            found = Some(next);
        }
        let Some(mut at) = found else {
            self.vim.message = Some(format!("{c} not found"));
            cx.notify();
            return;
        };
        if until {
            at = if forward { prev(&source, at) } else { next(&source, at) };
        }
        let at = at.min(source.len());
        let to = at;
        let end = next(&source, to).min(line_end(&source, to));
        self.vim_yield(to, Some(Span::chars(from.min(end)..end)), from, cx);
    }

    /// `m`: a mark of this note, or one the window remembers.
    pub(super) fn vim_set_mark(&mut self, c: char, cx: &mut Context<Self>) {
        let at = self.buffer.cursor();
        if c.is_ascii_lowercase() {
            self.vim.marks.insert(c, at);
            self.vim.message = Some(format!("mark {c} set"));
        } else if c.is_ascii_uppercase() {
            cx.emit(EditorEvent::Vim(VimHost::SetMark { name: c, offset: at }));
        } else {
            self.vim.cancel();
            return;
        }
        cx.notify();
    }

    /// `'` and `` ` ``: go to a mark.
    pub(super) fn vim_jump_mark(&mut self, c: char, line: bool, cx: &mut Context<Self>) {
        let from = self.buffer.cursor();
        let at = match c {
            '\'' | '`' => self.vim.last_jump,
            '^' => self.vim.last_insert,
            '[' | ']' => self.vim.last_change.map(|(a, b)| if c == '[' { a } else { b }),
            '<' | '>' => self.vim.last_visual.map(|(a, b)| if c == '<' { a } else { b }),
            'a'..='z' => self.vim.marks.get(&c).copied(),
            'A'..='Z' => {
                cx.emit(EditorEvent::Vim(VimHost::JumpMark(c)));
                return;
            }
            _ => None,
        };
        let Some(mut at) = at else {
            self.vim.message = Some(format!("mark {c} not set"));
            cx.notify();
            return;
        };
        let source = self.text().to_owned();
        at = at.min(source.len());
        if line {
            let row = line_start(&source, at);
            at = first_nonblank(&source, row, line_end(&source, row));
        }
        self.vim.last_jump = Some(from);
        self.vim_place(at, cx);
    }

    /// `/` and `?`, or the pattern of a `:` command: move to the `count`th match.
    pub(super) fn vim_search(&mut self, pattern: &str, forward: bool, count: usize, cx: &mut Context<Self>) {
        let from = self.vim_from();
        let Some(range) = self.vim_search_hit(pattern, forward, count, from, false, cx) else { return };
        self.vim.last_jump = Some(from);
        let span = Some(Span::chars(range.clone()));
        self.vim_yield(range.start, span, from, cx);
    }

    /// `n` and `N`: the last search again, the same direction or the other.
    pub(super) fn vim_search_repeat(&mut self, same: bool, count: usize, cx: &mut Context<Self>) {
        let (pattern, forward) = {
            let session = session::of(cx);
            (session.search.clone(), session.search_forward)
        };
        let forward = forward == same;
        let from = self.vim_from();
        if pattern.is_empty() {
            // No Vim search yet: the matches of the find bar, if it found any.
            let mode = self.vim.mode.unwrap_or(VimMode::Normal);
            match self.vim_find(from, forward, count, cx) {
                Some(at) => {
                    self.vim.last_jump = Some(from);
                    self.vim_move(from, at, mode, cx);
                }
                None => {
                    self.vim.message = Some("no previous search".to_owned());
                    cx.notify();
                }
            }
            return;
        }
        let Some(range) = self.vim_search_hit(&pattern, forward, count, from, true, cx) else { return };
        self.vim.last_jump = Some(from);
        let span = Some(Span::chars(range.clone()));
        self.vim_yield(range.start, span, from, cx);
    }

    /// `gn` and `gN`: the next or the previous match of the last search, selected.
    pub(super) fn vim_search_match(&mut self, forward: bool, count: usize, cx: &mut Context<Self>) {
        let pattern = session::get(cx).search.clone();
        if pattern.is_empty() {
            self.vim.cancel();
            self.vim.message = Some("no previous search".to_owned());
            cx.notify();
            return;
        }
        let from = self.vim_from();
        let Some(range) = self.vim_search_hit(&pattern, forward, count, from, true, cx) else {
            // A failed cgn must not leave the operator pending for the next repeat or key.
            self.vim.cancel();
            return;
        };
        let source = self.text().to_owned();
        self.vim.last_jump = Some(from);
        let span = Span::chars(range.clone());
        if self.vim.operator.is_some() {
            self.vim_yield(range.start, Some(span), from, cx);
        } else if self.vim_visual().is_some() {
            self.vim_yield(prev(&source, range.end), None, from, cx);
        } else {
            self.vim_select_span(span, cx);
        }
    }

    /// The `count`th match of `pattern` from `from` on, counting from the match after
    /// the caret when `after` is set, as `n`, `N`, `gn` and `gN` do.
    fn vim_search_hit(
        &mut self,
        pattern: &str,
        forward: bool,
        count: usize,
        from: usize,
        after: bool,
        cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let caseless = session::of(cx).caseless(pattern);
        let parsed = match Pattern::new(pattern, caseless) {
            Ok(parsed) => parsed,
            Err(error) => {
                self.vim.message = Some(error);
                cx.notify();
                return None;
            }
        };
        let source = self.text().to_owned();
        let hidden = self.layout.borrow().fold.hidden().to_vec();
        let mut at = if after && forward { next(&source, from) } else { from };
        let mut found = None;
        for index in 0..count.max(1) {
            let start = if index == 0 || !forward { at } else { next(&source, at) };
            let Some(range) = parsed.find(&source, start, forward, &hidden) else { break };
            at = range.start;
            found = Some(range);
        }
        if found.is_none() {
            self.vim.message = Some(format!("pattern not found: {pattern}"));
            cx.notify();
        }
        found
    }

    /// `*`, `#`, `g*` and `g#`: the word under the caret is the pattern.
    pub(super) fn vim_search_word(&mut self, whole: bool, forward: bool, count: usize, cx: &mut Context<Self>) {
        let source = self.text().to_owned();
        let at = self.vim_from();
        let Some(word) = word_at(&source, at) else {
            self.vim.message = Some("no word under the cursor".to_owned());
            cx.notify();
            return;
        };
        let pattern = if whole { format!("\\<{word}\\>") } else { word };
        {
            let session = session::of(cx);
            session.search = pattern.clone();
            session.search_forward = forward;
        }
        self.vim_search(&pattern, forward, count, cx);
    }

    /// `i` and `a` with a text object, and the Visual mode alternative.
    pub(super) fn vim_text_object(&mut self, around: bool, c: char, cx: &mut Context<Self>) {
        let object = match c {
            'w' => Object::Word,
            'W' => Object::BigWord,
            's' => Object::Sentence,
            'p' => Object::Paragraph,
            '(' | ')' | 'b' => Object::Block('(', ')'),
            '[' | ']' => Object::Block('[', ']'),
            '{' | '}' | 'B' => Object::Block('{', '}'),
            '<' | '>' => Object::Block('<', '>'),
            '"' | '\'' | '`' => Object::Quote(c),
            't' => Object::Tag,
            _ => {
                self.vim.cancel();
                return;
            }
        };
        let source = self.text().to_owned();
        let from = self.vim_from();
        let count = self.vim.count.take().unwrap_or(1);
        let Some((range, lines)) = object_at(&source, from, object, around, count) else {
            self.vim.message = Some(format!("no {around} object for {c}"));
            cx.notify();
            return;
        };
        let span = Span { bytes: range, lines };
        if self.vim.operator.is_none() {
            self.vim_select_span(span, cx);
            return;
        }
        self.vim_yield(span.bytes.start, Some(span), from, cx);
    }

    /// The Visual mode selection over `span`, as a text object and `gn` make it.
    pub(super) fn vim_select_span(&mut self, span: Span, cx: &mut Context<Self>) {
        let source = self.text();
        let start = span.bytes.start.min(source.len());
        let end = span.bytes.end.min(source.len());
        let head = prev(source, end).max(start);
        self.vim_set_mode(VimMode::Visual, cx);
        self.buffer.move_to(start, false);
        self.buffer.select(start..end);
        self.vim.visual =
            Some(super::Visual { anchor: start, head, displayed: (self.buffer.anchor(), self.buffer.cursor()) });
        self.finish_move(cx);
    }

    /// `%`: the matching bracket, or `count` percent of the note.
    pub(super) fn vim_percent(&mut self, from: usize, count: usize, cx: &mut Context<Self>) {
        let source = self.text().to_owned();
        let to = if count > 1 {
            let line = (line_count(&source) * count / 100).max(1);
            let row = start_of(&source, line.saturating_sub(1));
            first_nonblank(&source, row, line_end(&source, row))
        } else {
            matching(&source, from).unwrap_or(from)
        };
        let span = {
            let (lo, hi) = (from.min(to), from.max(to));
            let hi = next(&source, hi).min(line_end(&source, hi));
            Some(Span::chars(lo..hi))
        };
        self.vim_yield(to, span, from, cx);
    }

    /// `gf`, `gd` and `gx`: the link under the caret.
    pub(super) fn vim_open_link(&mut self, c: char, cx: &mut Context<Self>) {
        let at = self.buffer.cursor();
        let text = self.text().to_owned();
        let layout = self.layout.borrow();
        let url = layout.url_at(&text, at);
        let link = layout.link_at(&text, at);
        drop(layout);
        match c {
            'x' => {
                cx.emit(EditorEvent::OpenUrl(url.unwrap_or_else(|| link.map_or_else(String::new, |link| link.target))))
            }
            _ => {
                if let Some(link) = link {
                    cx.emit(EditorEvent::OpenLink(link));
                } else if let Some(url) = url {
                    cx.emit(EditorEvent::OpenUrl(url));
                } else {
                    self.vim.message = Some("no link under the cursor".to_owned());
                    cx.notify();
                }
            }
        }
    }

    /// `ZZ` and `ZQ`.
    pub(super) fn vim_close(&mut self, c: char, cx: &mut Context<Self>) {
        match c {
            'Z' => cx.emit(EditorEvent::Vim(VimHost::SaveAndQuit)),
            'Q' => cx.emit(EditorEvent::Vim(VimHost::Quit)),
            _ => self.vim.cancel(),
        }
    }

    /// `[p`, `]p`, `[P` and `]P`: put above or below, the caret's line first.
    pub(super) fn vim_bracket(&mut self, close: bool, c: char, cx: &mut Context<Self>) {
        match c {
            'p' | 'P' => {
                let from = self.vim_from();
                let register = self.vim.register.take();
                let count = self.vim.count.take().unwrap_or(1);
                self.vim_put(from, !close, count, register, cx);
            }
            _ => self.vim.cancel(),
        }
    }

    /// `zo`, `zc`, `za`, `zR`, `zM`, `zj`, `zk` and their upper case forms.
    fn vim_fold(&mut self, c: char, cx: &mut Context<Self>) {
        let from = self.buffer.cursor();
        let line = line_start(self.text(), from);
        let foldable = self.foldable();
        let mut active = self.folds();
        let at =
            foldable.iter().find(|(start, hidden)| *start == line || hidden.contains(&from)).map(|(start, _)| *start);
        match c {
            'o' | 'O' => {
                if let Some(at) = at {
                    active.retain(|start| *start != at);
                    self.set_folds(&active, cx);
                }
            }
            'c' | 'C' => {
                if let Some(at) = at.filter(|at| !active.contains(at)) {
                    active.push(at);
                    self.set_folds(&active, cx);
                }
            }
            'a' | 'A' => {
                if let Some(at) = at {
                    if let Some(index) = active.iter().position(|start| *start == at) {
                        active.remove(index);
                    } else {
                        active.push(at);
                    }
                    self.set_folds(&active, cx);
                }
            }
            'R' => self.set_folds(&[], cx),
            'M' => {
                let all: Vec<usize> = foldable.iter().map(|(start, _)| *start).collect();
                self.set_folds(&all, cx);
            }
            _ => {}
        }
    }

    /// `zj` and `zk`: the next and the previous fold.
    fn vim_fold_step(&mut self, forward: bool, count: usize, cx: &mut Context<Self>) {
        let from = self.buffer.cursor();
        let line = line_start(self.text(), from);
        let foldable = self.foldable();
        let target = if forward {
            foldable.iter().map(|(start, _)| *start).filter(|start| *start > line).nth(count - 1)
        } else {
            foldable.iter().map(|(start, _)| *start).filter(|start| *start < line).rev().nth(count - 1)
        };
        if let Some(to) = target {
            self.vim_place(to, cx);
        }
    }

    /// Move to `to`, or apply the operator that waits for the motion.
    pub(super) fn vim_yield(&mut self, to: usize, span: Option<Span>, from: usize, cx: &mut Context<Self>) {
        let mode = self.vim.mode.unwrap_or(VimMode::Normal);
        if let Some(pending) = self.vim.operator.take() {
            if let Some(span) = span {
                self.vim_apply(pending.op, span, from, pending.register, cx);
            }
        } else {
            self.vim_move(from, to, mode, cx);
        }
    }

    pub(super) fn vim_jump_to(&mut self, motion: Motion, count: usize, cx: &mut Context<Self>) {
        let from = self.vim_from();
        let (to, span) = self.vim_motion(from, motion, count, true, self.vim.operator.map(|pending| pending.op));
        self.vim_yield(to, span, from, cx);
    }

    pub(super) fn vim_from(&self) -> usize {
        let at = if self.vim_visual().is_some() { self.vim_endpoints().1 } else { self.buffer.cursor() };
        let layout = self.layout.borrow();
        self.vim_text(&layout).normal(at)
    }
}

fn word_at(source: &str, at: usize) -> Option<String> {
    if !source.get(at..).is_some_and(|rest| rest.chars().next().is_some_and(keyword)) {
        return None;
    }
    let mut start = at;
    while let Some(c) = source.get(..start).and_then(|value| value.chars().next_back()) {
        if !keyword(c) {
            break;
        }
        start -= c.len_utf8();
    }
    let mut end = at;
    while let Some(c) = source.get(end..).and_then(|value| value.chars().next()) {
        if !keyword(c) {
            break;
        }
        end += c.len_utf8();
    }
    (start < end).then(|| source.get(start..end).unwrap_or_default().to_owned())
}

fn object_at(source: &str, at: usize, kind: Object, around: bool, count: usize) -> Option<(Range<usize>, bool)> {
    object(source, at, kind, around, count)
}
