//! Selection transforms. The host resolves the scope and commits the results together.

use std::collections::HashSet;
use std::ops::Range;

use olivin_markdown::syntax::{SpanKind, Table, syntax};
use regex::Regex;

use super::TextTool;
use crate::blocks::table_source;

pub(crate) fn plain(input: &str) -> String {
    let mut text = input.to_owned();
    // Remove block prefixes before parsing inline Markdown, including in HTML paragraphs.
    for (pattern, replacement) in [
        (r"(?m)^\s*?> ?(?:\[![^\]\n]+\][+-]? ?)?", ""),
        (r"(?m)^[ \t]*(?:[-+*]|\d+[.)])\s+(?:\[[xX ]\] )?", ""),
        (r"(?m)^```[^\n]*\n?|^\$\$\s*$", ""),
        (r"</?[a-zA-Z][\w-]*(?:\s+[^>\n]*)?/?>", ""),
        (r"[🔴🟠🟡🟢🔵🟣🟤⚫⚪🟥🟧🟨🟩🟦🟪🟫⬛⬜]\u{FE0F}?", ""),
        (r"!?\[\[(?:[^\]|\n]*\|)?([^\]\n]*)\]\]", "$1"),
    ] {
        if let Ok(re) = Regex::new(pattern) {
            text = re.replace_all(&text, replacement).into_owned();
        }
    }
    let mut clean = String::new();
    let mut start = 0;
    for span in syntax(&text).spans {
        if span.kind == SpanKind::Markup {
            clean.push_str(text.get(start..span.range.start).unwrap_or_default());
            start = start.max(span.range.end);
        }
    }
    clean.push_str(text.get(start..).unwrap_or_default());
    clean
}

fn chinese(c: char) -> bool {
    matches!(c, '一'..='鿿' | '㐀'..='䶿')
}

fn smart_symbols(text: &str) -> Result<String, String> {
    let full = text.chars().filter(|c| chinese(*c)).count() * 10 > text.chars().count();
    let protect =
        Regex::new(r"https?://\S+|\S+@\S+|`[^`\n]*`|\[\[.*?\]\]|\d+(?:[.,:]\d+)+").map_err(|e| e.to_string())?;
    let mut out = String::new();
    let mut start = 0;
    let mut convert = |part: &str, protected: &str| {
        let mut previous = ' ';
        let mut double = false;
        let mut single = false;
        for c in part.chars() {
            let pairs = ",.;:!?()[]".chars().zip("，。；：！？（）【】".chars());
            let mapped =
                pairs.map(|(a, b)| if full { (a, b) } else { (b, a) }).find(|(from, _)| *from == c).map(|(_, to)| to);
            let symbol = mapped.unwrap_or_else(|| match (full, c) {
                (true, '"') => {
                    double = !double;
                    if double { '“' } else { '”' }
                }
                (true, '\'') if !previous.is_ascii_alphanumeric() || single => {
                    single = !single;
                    if single { '‘' } else { '’' }
                }
                (false, '“' | '”') => '"',
                (false, '‘' | '’') => '\'',
                (false, '、') => ',',
                _ => c,
            });
            if full
                && (chinese(previous) && c.is_ascii_alphanumeric() || previous.is_ascii_alphanumeric() && chinese(c))
            {
                out.push(' ');
            }
            out.push(symbol);
            previous = c;
        }
        out.push_str(protected);
    };
    for found in protect.find_iter(text) {
        convert(text.get(start..found.start()).unwrap_or_default(), found.as_str());
        start = found.end();
    }
    convert(text.get(start..).unwrap_or_default(), "");
    Ok(out)
}

fn split(text: &str) -> Result<String, String> {
    let tokens =
        Regex::new(r#""[^"]*"|'[^']*'|“[^”]*”|‘[^’]*’|\d+[.)、]\s+|->|[→⇒、，,;；|·\n]"#).map_err(|e| e.to_string())?;
    let mut parts = Vec::new();
    let mut start = 0;
    for m in tokens.find_iter(text) {
        if m.as_str().starts_with(['"', '\'', '“', '‘']) {
            continue;
        }
        let part = text.get(start..m.start()).unwrap_or_default().trim();
        if !part.is_empty() {
            parts.push(part);
        }
        start = m.end();
    }
    let last = text.get(start..).unwrap_or_default().trim();
    if !last.is_empty() {
        parts.push(last);
    }
    Ok(parts.join("\n"))
}

fn merge(text: &str, separator: &str) -> String {
    let mut out = String::new();
    let mut paragraph = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            paragraph = true;
            continue;
        }
        if !out.is_empty() {
            if paragraph {
                out.push_str("\n\n");
            } else if separator.is_empty()
                && out.ends_with(|c: char| c.is_ascii_alphanumeric())
                && line.starts_with(|c: char| c.is_ascii_alphanumeric())
            {
                out.push(' ');
            } else {
                out.push_str(separator);
            }
        }
        out.push_str(line);
        paragraph = false;
    }
    out
}

fn list_to_table(text: &str) -> Result<String, String> {
    let marker = Regex::new(r"^(?:[-+*]|\d+[.)])\s+").map_err(|e| e.to_string())?;
    let mut ancestors = Vec::new();
    let mut rows = Vec::new();
    let mut width = 0;
    for line in text.lines().filter(|s| !s.trim().is_empty()) {
        let depth =
            line.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>();
        let value = marker.replace(line.trim(), "");
        if value == line.trim() {
            return Err("Select a list".into());
        }
        if ancestors.last().is_some_and(|(indent, _)| *indent >= depth) {
            rows.push(ancestors.iter_mut().map(|(_, value)| std::mem::take(value)).collect::<Vec<String>>());
            ancestors.retain(|(indent, _)| *indent < depth);
        }
        ancestors.push((depth, value.replace('|', "\\|")));
        width = width.max(ancestors.len());
    }
    if width == 0 {
        return Err("Select a list".into());
    }
    rows.push(ancestors.into_iter().map(|(_, value)| value).collect());
    let mut table = vec![format!("|{}", "  |".repeat(width)), format!("|{}", " --- |".repeat(width))];
    for mut row in rows {
        row.resize(width, String::new());
        table.push(format!("| {} |", row.join(" | ")));
    }
    Ok(table.join("\n"))
}

pub(super) fn table_range(text: &str, at: usize) -> Option<Range<usize>> {
    let parsed = syntax(text);
    parsed.tables.iter().find_map(|table| {
        let lines = parsed.lines.get(table.lines.clone())?;
        let range = lines.first()?.range.start..lines.last()?.range.end;
        (range.start <= at && at <= range.end).then_some(range)
    })
}

fn table_to_list(text: &str, table: &Table) -> String {
    let mut lines = Vec::new();
    for row in &table.rows {
        for (depth, cell) in row.iter().enumerate() {
            let value = text.get(cell.clone()).unwrap_or_default().trim();
            if !value.is_empty() {
                lines.push(format!("{}- {}", "  ".repeat(depth), value.replace("\\|", "|")));
            }
        }
    }
    lines.join("\n")
}

pub(super) fn transform(tool: &TextTool, text: &str) -> Result<String, String> {
    use TextTool::*;
    let lines = text.lines();
    let output = match tool {
        CopyPlainText => plain(text)
            .lines()
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned(),
        SmartSymbols => return smart_symbols(text),
        InsertBlankLines => {
            let mut rows = Vec::new();
            let mut previous = false;
            for line in lines {
                let nonblank = !line.trim().is_empty();
                if previous && nonblank {
                    rows.push("");
                }
                rows.push(line);
                previous = nonblank;
            }
            rows.join("\n")
        }
        RemoveBlankLines => {
            return Ok(lines.filter(|s| !s.trim().is_empty()).collect::<Vec<_>>().join("\n").trim().to_owned());
        }
        SplitLines => split(text)?,
        MergeLines { separator } => merge(text, separator),
        DedupeLines => {
            let mut seen = HashSet::new();
            lines.filter(|s| seen.insert(*s)).collect::<Vec<_>>().join("\n")
        }
        AddWrap { prefix, suffix } => lines.map(|s| format!("{prefix}{s}{suffix}")).collect::<Vec<_>>().join("\n"),
        NumberLines { start, step, separator } => {
            let numbering = Regex::new(r"^\s*\d+[.)、]\s*").map_err(|e| e.to_string())?;
            let mut n = *start;
            lines
                .map(|s| {
                    if s.trim().is_empty() {
                        return s.to_owned();
                    }
                    let value = format!("{n}{separator}{}", numbering.replace(s, ""));
                    n = n.saturating_add(*step);
                    value
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        TrimLines => lines.map(str::trim).collect::<Vec<_>>().join("\n"),
        CompressSpaces => {
            return Ok(Regex::new(r"[ \t]{2,}").map_err(|e| e.to_string())?.replace_all(text, " ").into_owned());
        }
        RemoveWhitespace => return Ok(text.split_whitespace().collect()),
        ListToTable => list_to_table(text)?,
        TableToList => {
            let parsed = syntax(text);
            let table = parsed.tables.first().ok_or("Select a table")?;
            if table.lines.start != 0 || table.lines.end < text.lines().count() {
                return Err("Select just one table".into());
            }
            if table_source::read(&parsed, 0).is_some_and(|source| table_source::has_extra_cells(text, &source)) {
                return Err("A row has more cells than the head of the table".into());
            }
            table_to_list(text, table)
        }
        ExtractBetween { open, close } => {
            if open.is_empty() || close.is_empty() {
                return Err("Enter both delimiters".into());
            }
            let mut rest = text;
            let mut found = Vec::new();
            while let Some((_, tail)) = rest.split_once(open)
                && let Some((part, tail)) = tail.split_once(close)
            {
                found.push(part);
                rest = tail;
            }
            if found.is_empty() {
                return Err("No matching text".into());
            }
            return Ok(found.join("\n"));
        }
    };
    let ending = if text.ends_with('\n') { "\n" } else { "" };
    let output = output + ending;
    Ok(if text.contains("\r\n") { output.replace('\n', "\r\n") } else { output })
}
