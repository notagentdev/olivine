//! The `:` commands of the Vim keys: their ranges, and what each one does.

use std::ops::Range;

use gpui::{App, ClipboardItem, Context, Window};

use super::change::Change;
use super::pattern::{Pattern, expand};
use super::session::{self, Clip};
use super::text::*;
use super::{Editor, EditorEvent, Operator, Span, VimHost};

/// Runs one `:` command: a range, and the command on it.
pub(super) fn run(
    editor: &mut Editor,
    line: &str,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Result<(), String> {
    let line = line.trim();
    let line = line.strip_prefix(':').unwrap_or(line);
    let line = line.trim_start();
    if line.is_empty() {
        return Err("not an editor command".to_owned());
    }
    let (range, rest) = split(editor, line, cx)?;
    let rest = rest.trim_start();
    execute(editor, range, rest, window, cx)?;
    editor.vim.change = Some(Change { keys: Vec::new(), text: String::new(), command: Some(line.to_owned()) });
    Ok(())
}

/// The range of the command and what is left of the line after it.
fn split<'a>(editor: &Editor, text: &'a str, cx: &App) -> Result<(Option<Range<usize>>, &'a str), String> {
    let mut rest = text;
    let source = editor.text().to_owned();
    let lines = line_count(&source).max(1);
    let mut first;
    let mut last = None;
    if let Some(after) = rest.strip_prefix('%') {
        first = Some(0);
        last = Some(lines.saturating_sub(1));
        rest = after;
    } else {
        first = address(editor, &mut rest, cx)?;
        if rest.chars().next().is_some_and(|c| c == ',' || c == ';') {
            rest = rest.get(1..).unwrap_or_default();
            last = address(editor, &mut rest, cx)?;
            if first.is_none() {
                first = Some(0);
            }
            if last.is_none() {
                last = Some(lines.saturating_sub(1));
            }
        }
    }
    let Some(first) = first else { return Ok((None, rest)) };
    let last = last.unwrap_or(first);
    let start = start_of(&source, first.min(last));
    let end = after_line(&source, start_of(&source, first.max(last)));
    Ok((Some(start..end), rest))
}

/// One address: a line number, `.`, `$`, a mark or a pattern, with `+n` and `-n`.
fn address(editor: &Editor, text: &mut &str, cx: &App) -> Result<Option<usize>, String> {
    let source = editor.text().to_owned();
    let lines = line_count(&source).max(1);
    let current = line_of(&source, editor.buffer.cursor());
    let mut found = match text.chars().next() {
        Some('.') => {
            *text = text.get(1..).unwrap_or_default();
            Some(current)
        }
        Some('$') => {
            *text = text.get(1..).unwrap_or_default();
            Some(lines.saturating_sub(1))
        }
        Some('\'') | Some('`') => {
            let mark = text.chars().nth(1).ok_or_else(|| "a mark is missing".to_owned())?;
            *text = text.get(2..).unwrap_or_default();
            mark_line(editor, &source, mark)
        }
        Some(delim @ ('/' | '?')) => {
            let mut escaped = false;
            let mut end = None;
            for (index, c) in text.char_indices().skip(1) {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == delim {
                    end = Some(index);
                    break;
                }
            }
            let end = end.ok_or_else(|| format!("missing {delim}"))?;
            let pattern = text.get(1..end).unwrap_or_default().to_owned();
            *text = text.get(end + 1..).unwrap_or_default();
            let caseless = session::get(cx).caseless(&pattern);
            let parsed = Pattern::new(&pattern, caseless)?;
            let from = editor.buffer.cursor();
            let hidden = editor.layout.borrow().fold.hidden().to_vec();
            parsed.find(&source, from, delim == '/', &hidden).map(|range| line_of(&source, range.start))
        }
        Some(c) if c.is_ascii_digit() => {
            let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
            *text = text.get(digits.len()..).unwrap_or_default();
            digits.parse::<usize>().ok().map(|number| number.saturating_sub(1).min(lines - 1))
        }
        _ => None,
    };
    loop {
        let Some(sign) = text.chars().next().filter(|c| *c == '+' || *c == '-') else { break };
        *text = text.get(1..).unwrap_or_default();
        let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
        *text = text.get(digits.len()..).unwrap_or_default();
        let step: usize = if digits.is_empty() { 1 } else { digits.parse().unwrap_or(1) };
        let base = found.unwrap_or(current);
        found = Some(if sign == '+' { (base + step).min(lines.saturating_sub(1)) } else { base.saturating_sub(step) });
    }
    Ok(found)
}

/// The line of a mark, when the editor knows it.
fn mark_line(editor: &Editor, source: &str, mark: char) -> Option<usize> {
    let at = match mark {
        '\'' | '`' => editor.vim.last_jump,
        '^' => editor.vim.last_insert,
        '[' | ']' => editor.vim.last_change.map(|(a, b)| if mark == '[' { a } else { b }),
        '<' | '>' => editor.vim.last_visual.map(|(a, b)| if mark == '<' { a } else { b }),
        'a'..='z' => editor.vim.marks.get(&mark).copied(),
        _ => None,
    }?;
    Some(line_of(source, at.min(source.len())))
}

fn execute(
    editor: &mut Editor,
    range: Option<Range<usize>>,
    rest: &str,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Result<(), String> {
    let source = editor.text().to_owned();
    let cursor = editor.buffer.cursor();
    let range = range.unwrap_or_else(|| {
        let row = line_start(&source, cursor);
        row..after_line(&source, row)
    });
    let lines = line_count(&source);
    let first = line_of(&source, range.start);
    let last = line_of(&source, range.end.saturating_sub(1).max(range.start)).min(lines.saturating_sub(1));
    let count = last.saturating_sub(first) + 1;
    let (bang, rest) = match rest.strip_prefix('!') {
        Some(after) => (true, after.trim_start()),
        None => (false, rest),
    };
    if rest.is_empty() {
        let row = start_of(&source, first);
        editor.vim.last_jump = Some(cursor);
        editor.vim_place(row, cx);
        return Ok(());
    }
    if let Some(command) = rest.strip_prefix('>') {
        let _ = command;
        return indent(editor, range, true, cx);
    }
    if let Some(command) = rest.strip_prefix('<') {
        let _ = command;
        return indent(editor, range, false, cx);
    }
    if let Some(command) = rest.strip_prefix('=') {
        let _ = command;
        editor.vim_filter(Operator::Equal, Span { bytes: range, lines: true }, cx);
        return Ok(());
    }
    if rest.starts_with('&') {
        return repeat_substitute(editor, range, cx);
    }
    let name: String = rest.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    let raw = rest.get(name.len()..).unwrap_or_default();
    let args = raw.trim();
    match name.as_str() {
        "s" | "substitute" => substitute_command(editor, range, raw, cx),
        "g" | "global" => global(editor, range, raw, false, window, cx),
        "v" | "vglobal" => global(editor, range, raw, true, window, cx),
        "d" | "delete" => {
            let value = source.get(range.clone()).unwrap_or_default().to_owned();
            yank_line(editor, value, false, cx);
            delete_lines(editor, range, cx);
            Ok(())
        }
        "y" | "yank" => {
            let value = source.get(range.clone()).unwrap_or_default().to_owned();
            yank_line(editor, value, true, cx);
            Ok(())
        }
        "m" | "move" => {
            let destination = destination(editor, args, cx)?;
            let value = source.get(range.clone()).unwrap_or_default().to_owned();
            delete_lines(editor, range.clone(), cx);
            let at = after_line(editor.text(), start_of(editor.text(), destination));
            insert_lines(editor, at, value, cx);
            Ok(())
        }
        "t" | "co" | "copy" => {
            let destination = destination(editor, args, cx)?;
            let value = source.get(range.clone()).unwrap_or_default().to_owned();
            let at = after_line(&source, start_of(&source, destination));
            insert_lines(editor, at, value, cx);
            Ok(())
        }
        "j" | "join" => {
            let target = start_of(&source, first);
            editor.vim_place(target, cx);
            editor.vim_join(count, !bang, cx);
            Ok(())
        }
        "norm" | "normal" => {
            let keys: Vec<super::Key> = args.chars().map(super::Key::Char).collect();
            editor.vim_replay(&keys, window, cx);
            Ok(())
        }
        "sort" => sort(editor, range, raw, cx),
        "pu" | "put" => {
            let at = after_line(&source, start_of(&source, last));
            editor.vim_put(at, true, 1, None, cx);
            Ok(())
        }
        "k" => {
            let name = args.chars().next().ok_or_else(|| ":k needs a mark".to_owned())?;
            if !name.is_ascii_alphabetic() {
                return Err(format!("{name} is not a mark"));
            }
            editor.vim.marks.insert(name.to_ascii_lowercase(), start_of(&source, first));
            if name.is_ascii_uppercase() {
                cx.emit(EditorEvent::Vim(VimHost::SetMark { name, offset: start_of(&source, first) }));
            }
            Ok(())
        }
        "delm" | "delmarks" => {
            for name in args.chars().filter(char::is_ascii_alphabetic) {
                editor.vim.marks.remove(&name.to_ascii_lowercase());
            }
            Ok(())
        }
        "marks" => {
            let marks: Vec<String> = editor.vim.marks.keys().map(|name| format!("{name}: set")).collect();
            editor.vim.message = Some(if marks.is_empty() { "no marks".to_owned() } else { marks.join(" ") });
            cx.notify();
            Ok(())
        }
        "reg" | "display" | "di" => {
            let text = session::get(cx).describe();
            editor.vim.message = Some(text);
            cx.notify();
            Ok(())
        }
        "u" | "undo" => {
            editor.buffer.undo();
            editor.after_edit(true, cx);
            Ok(())
        }
        "red" | "redo" => {
            editor.buffer.redo();
            editor.after_edit(true, cx);
            Ok(())
        }
        "noh" | "nohlsearch" => {
            session::of(cx).search.clear();
            Ok(())
        }
        "w" | "write" => {
            if args.is_empty() {
                cx.emit(EditorEvent::Vim(VimHost::Save));
            } else {
                return Err(":w to a name is not supported".to_owned());
            }
            Ok(())
        }
        "wa" | "wall" => {
            cx.emit(EditorEvent::Vim(VimHost::SaveAll));
            Ok(())
        }
        "q" | "quit" => {
            cx.emit(EditorEvent::Vim(VimHost::Quit));
            Ok(())
        }
        "qa" | "qall" => {
            cx.emit(EditorEvent::Vim(VimHost::QuitAll { force: bang }));
            Ok(())
        }
        "wq" | "x" | "xit" | "xa" | "xall" => {
            let all = matches!(name.as_str(), "xa" | "xall");
            cx.emit(EditorEvent::Vim(VimHost::WriteQuit { all }));
            Ok(())
        }
        "e" | "edit" => {
            if args.is_empty() {
                match editor.vim.name.clone() {
                    Some(name) => cx.emit(EditorEvent::Vim(VimHost::Edit(Some(name)))),
                    None => return Err("the note has no name yet".to_owned()),
                }
            } else {
                cx.emit(EditorEvent::Vim(VimHost::Edit(Some(args.to_owned()))));
            }
            Ok(())
        }
        "enew" => {
            cx.emit(EditorEvent::Vim(VimHost::Edit(None)));
            Ok(())
        }
        "r" | "read" => {
            if args.is_empty() {
                return Err(":r needs a note".to_owned());
            }
            cx.emit(EditorEvent::Vim(VimHost::Read(args.to_owned())));
            Ok(())
        }
        "bn" | "bnext" => {
            cx.emit(EditorEvent::Vim(VimHost::Buffer { forward: true }));
            Ok(())
        }
        "bp" | "bprevious" | "bprev" => {
            cx.emit(EditorEvent::Vim(VimHost::Buffer { forward: false }));
            Ok(())
        }
        "sp" | "split" => {
            cx.emit(EditorEvent::Vim(VimHost::Split { vertical: false }));
            Ok(())
        }
        "vs" | "vsp" | "vsplit" => {
            cx.emit(EditorEvent::Vim(VimHost::Split { vertical: true }));
            Ok(())
        }
        "set" => set(editor, args, cx),
        "" => Err(format!("not an editor command: {rest}")),
        other => Err(format!("not an editor command: {other}")),
    }
}

/// The line `:m` and `:t` take, counted as the addresses are.
fn destination(editor: &Editor, args: &str, cx: &App) -> Result<usize, String> {
    let source = editor.text().to_owned();
    let mut rest = args.trim_start();
    let line = address(editor, &mut rest, cx)?.unwrap_or_else(|| line_of(&source, editor.buffer.cursor()));
    Ok(line.min(line_count(&source).saturating_sub(1)))
}

fn indent(editor: &mut Editor, range: Range<usize>, more: bool, cx: &mut Context<Editor>) -> Result<(), String> {
    editor.vim_filter(Operator::Indent(more), Span { bytes: range, lines: true }, cx);
    Ok(())
}

fn yank_line(editor: &mut Editor, value: String, yank: bool, cx: &mut Context<Editor>) {
    let clip = Clip::new(value, true);
    cx.write_to_clipboard(ClipboardItem::new_string(clip.text.clone()));
    let session = session::of(cx);
    if yank {
        session.yanked(clip);
    } else {
        session.deleted(clip);
    }
    editor.buffer.move_to(editor.buffer.cursor(), false);
}

fn delete_lines(editor: &mut Editor, range: Range<usize>, cx: &mut Context<Editor>) {
    let changed = editor.buffer.replace_range(range.clone(), "");
    let at = range.start.min(editor.text().len());
    editor.vim_place(at, cx);
    if changed {
        editor.after_edit(true, cx);
    }
}

fn insert_lines(editor: &mut Editor, at: usize, mut value: String, cx: &mut Context<Editor>) {
    let source = editor.text().to_owned();
    if value.is_empty() {
        return;
    }
    if !value.ends_with('\n') {
        value.push('\n');
    }
    if at >= source.len() && !source.is_empty() && !source.ends_with('\n') {
        value.insert(0, '\n');
    }
    let changed = editor.buffer.replace_range(at..at, &value);
    if changed {
        editor.after_edit(true, cx);
    }
}

fn repeat_substitute(editor: &mut Editor, range: Range<usize>, cx: &mut Context<Editor>) -> Result<(), String> {
    let Some((pattern, replacement)) = session::get(cx).substitute else {
        return Err("no previous substitute".to_owned());
    };
    substitute(editor, range, &pattern, &replacement, "g", cx)?;
    Ok(())
}

fn substitute_command(
    editor: &mut Editor,
    range: Range<usize>,
    raw: &str,
    cx: &mut Context<Editor>,
) -> Result<(), String> {
    let Some(delim) = raw.chars().next() else { return repeat_substitute(editor, range, cx) };
    let mut parts = raw.split(delim).skip(1);
    let pattern = parts.next().map(str::to_owned);
    let replacement = parts.next().map(str::to_owned).unwrap_or_default();
    let flags = parts.next().unwrap_or_default().to_owned();
    let (pattern, replacement) = match pattern {
        Some(pattern) => (pattern, replacement),
        None => {
            let Some((pattern, replacement)) = session::get(cx).substitute else {
                return Err("no previous substitute".to_owned());
            };
            (pattern, replacement)
        }
    };
    session::of(cx).substitute = Some((pattern.clone(), replacement.clone()));
    substitute(editor, range, &pattern, &replacement, &flags, cx)?;
    Ok(())
}

/// `:s`: the pattern of each line of the range, replaced.
pub(super) fn substitute(
    editor: &mut Editor,
    range: Range<usize>,
    pattern: &str,
    replacement: &str,
    flags: &str,
    cx: &mut Context<Editor>,
) -> Result<usize, String> {
    let source = editor.text().to_owned();
    let Some(value) = source.get(range.clone()).map(str::to_owned) else {
        return Err("the range is outside the note".to_owned());
    };
    let caseless = if flags.contains('i') {
        true
    } else if flags.contains('I') {
        false
    } else {
        session::get(cx).caseless(pattern)
    };
    let parsed = Pattern::new(pattern, caseless)?;
    let all = flags.contains('g') || flags.contains('c');
    let count_only = flags.contains('n');
    let mut lines: Vec<String> = value.split('\n').map(str::to_owned).collect();
    let first_row = line_of(&source, range.start);
    let mut last_changed = None;
    let mut replaced = 0;
    for (row, line) in lines.iter_mut().enumerate() {
        let matches = parsed.ranges(line);
        let take = if all { matches.len() } else { matches.len().min(1) };
        if take == 0 {
            continue;
        }
        let mut out = String::with_capacity(line.len());
        let mut cursor = 0;
        for found in matches.iter().take(take) {
            let Some(before) = line.get(cursor..found.start) else { continue };
            out.push_str(before);
            let text = match parsed.captures(line, found.start) {
                Some(captures) => expand(replacement, &captures, line.get(found.clone())),
                None => line.get(found.clone()).unwrap_or_default().to_owned(),
            };
            out.push_str(&text);
            cursor = found.end;
        }
        out.push_str(line.get(cursor..).unwrap_or_default());
        *line = out;
        replaced += take;
        last_changed = Some(row);
    }
    if count_only || replaced == 0 {
        if replaced > 0 {
            editor.vim.message = Some(format!("{replaced} substitution{}", if replaced == 1 { "" } else { "s" }));
            cx.notify();
        }
        return Ok(replaced);
    }
    let next = lines.join("\n");
    editor.buffer.begin_batch(false);
    let changed = editor.buffer.replace_range(range, &next);
    editor.buffer.finish_batch();
    if changed {
        editor.after_edit(true, cx);
    }
    // Vim leaves the caret on the first character that changed.
    if let Some(row) = last_changed {
        let text = editor.text().to_owned();
        editor.vim_place(start_of(&text, first_row + row), cx);
    }
    Ok(replaced)
}

/// `:g` and `:v`: a command on every line of the range that matches, or does not.
fn global(
    editor: &mut Editor,
    range: Range<usize>,
    raw: &str,
    invert: bool,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Result<(), String> {
    let Some(delim) = raw.chars().next() else { return Err(":g needs a pattern".to_owned()) };
    let mut parts = raw.split(delim).skip(1);
    let pattern = parts.next().ok_or_else(|| ":g needs a pattern".to_owned())?.to_owned();
    let command = parts.next().unwrap_or_default().to_owned();
    let source = editor.text().to_owned();
    let Some(value) = source.get(range.clone()) else { return Err("the range is outside the note".to_owned()) };
    let caseless = session::get(cx).caseless(&pattern);
    let parsed = Pattern::new(&pattern, caseless)?;
    let first = line_of(&source, range.start);
    let mut rows = Vec::new();
    for (index, line) in value.split('\n').enumerate() {
        let matched = !parsed.ranges(line).is_empty();
        if matched != invert {
            rows.push(first + index);
        }
    }
    if rows.is_empty() {
        return Err(format!("pattern not found: {pattern}"));
    }
    if editor.vim.replay >= 8 {
        return Err(":g is too deep".to_owned());
    }
    editor.buffer.begin_batch(false);
    editor.vim.replay += 1;
    let result = (|| {
        for row in rows.iter().rev() {
            if command.is_empty() {
                continue;
            }
            let line = format!("{},{}{}", row + 1, row + 1, command);
            run(editor, &line, window, cx)?;
        }
        Ok(())
    })();
    editor.vim.replay = editor.vim.replay.saturating_sub(1);
    editor.buffer.finish_batch();
    result
}

fn sort(editor: &mut Editor, range: Range<usize>, raw: &str, cx: &mut Context<Editor>) -> Result<(), String> {
    let mut reverse = false;
    let mut caseless = false;
    let mut numeric = false;
    let mut unique = false;
    for flag in raw.trim().chars() {
        match flag {
            '!' => reverse = true,
            'i' => caseless = true,
            'n' => numeric = true,
            'u' => unique = true,
            'r' => {}
            _ => return Err(format!(":sort does not know {flag}")),
        }
    }
    let source = editor.text().to_owned();
    let Some(value) = source.get(range.clone()) else { return Err("the range is outside the note".to_owned()) };
    let mut lines: Vec<String> = value.split('\n').map(str::to_owned).collect();
    lines.sort_by(|a, b| {
        let order = if numeric {
            let a = a.trim().parse::<f64>().unwrap_or(0.);
            let b = b.trim().parse::<f64>().unwrap_or(0.);
            a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
        } else if caseless {
            a.to_lowercase().cmp(&b.to_lowercase())
        } else {
            a.cmp(b)
        };
        if reverse { order.reverse() } else { order }
    });
    if unique {
        lines.dedup();
    }
    let next = lines.join("\n");
    editor.buffer.begin_batch(false);
    let changed = editor.buffer.replace_range(range, &next);
    editor.buffer.finish_batch();
    if changed {
        editor.after_edit(true, cx);
    }
    Ok(())
}

fn set(editor: &mut Editor, args: &str, cx: &mut Context<Editor>) -> Result<(), String> {
    let mut options = editor.options();
    let mut wrap = !editor.nowrap();
    for argument in args.split_whitespace() {
        let (off, name) = match argument.strip_prefix("no") {
            Some(name) => (true, name),
            None => (false, argument),
        };
        let (name, value) = match name.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (name, None),
        };
        match name {
            "number" | "nu" => options.line_numbers = !off,
            "wrap" if off => wrap = false,
            "wrap" => wrap = true,
            "ignorecase" | "ic" => session::of(cx).ignorecase = !off,
            "smartcase" | "scs" => session::of(cx).smartcase = !off,
            "tabstop" | "ts" => {
                let width: u8 =
                    value.unwrap_or_default().parse().map_err(|_| ":set tabstop needs a number".to_owned())?;
                editor.set_tab_width(width.max(1), cx);
            }
            other => return Err(format!(":set does not know {other}")),
        }
    }
    editor.set_options(options, cx);
    editor.set_nowrap(wrap, cx);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_destination_is_a_line_number() {
        assert_eq!(line_of("a\nb\nc\n", 0), 0);
        assert_eq!(line_of("a\nb\nc\n", 4), 2);
    }

    #[test]
    fn the_line_of_the_last_byte_is_its_own() {
        assert_eq!(line_of("a\n", 2), 1);
        assert_eq!(line_count("a\n"), 1);
    }
}
