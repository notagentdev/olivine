//! The edits to note texts that keep links working when files move. See `docs/contracts.md`.

use std::ops::Range;

use olivin_core::{FileKind, Link, LinkKind, VaultPath};

use super::{LinkIndex, Moves, normalize};

/// One change to a note's text: replace `range` with `text`, which is a complete link.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkEdit {
    /// Byte range in the note's text as it was last given to
    /// [`LinkIndex::set_note`].
    pub range: Range<usize>,
    /// What stands there afterwards: a whole link, of the same kind as the old one.
    pub text: String,
}

/// How [`LinkIndex::link_text_as`] writes the target of a link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkFormat {
    /// The file name when that is enough, else the path from the vault root.
    #[default]
    Shortest,
    /// The path from the folder of the linking note.
    Relative,
    /// The path from the vault root, always.
    Absolute,
}

/// The syntax of a link the app writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkStyle {
    /// `[[target]]`
    #[default]
    Wiki,
    /// `[text](target.md)`
    Markdown,
}

/// What a new link is made of, besides the two files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NewLink<'a> {
    pub format: LinkFormat,
    pub style: LinkStyle,
    /// The part after `#`: a heading, or `^id` for a block.
    pub heading: Option<&'a str>,
    /// The display text.
    pub alias: Option<&'a str>,
    pub embed: bool,
}

impl LinkIndex {
    /// The edits each note needs so that links survive `moves`, as (old path, edits).
    ///
    /// `moves` lists files as (old path, new path); a moved folder is given as
    /// its files. A link is edited only when it would otherwise resolve
    /// differently, and then it keeps its kind, heading, alias, embed and
    /// whether its target was a bare name or a path. The index is not changed.
    pub fn rename_edits(&self, moves: &[(VaultPath, VaultPath)]) -> Vec<(VaultPath, Vec<LinkEdit>)> {
        let plan = Moves::new(self, moves);
        if plan.by_path.is_empty() {
            return Vec::new();
        }

        let mut out = Vec::new();
        for (path, note) in &self.notes {
            let edits = self.edits_for(path, &note.links, &plan);
            if !edits.is_empty() {
                out.push((path.clone(), edits));
            }
        }
        out
    }

    /// The edits `links`, read from `from`, need so that they survive `moves`.
    ///
    /// For a text that is not a note, such as a whiteboard's text card: `from`
    /// is where the text lives and `links` are the links parsed from it.
    pub fn rename_edits_in(&self, from: &VaultPath, links: &[Link], moves: &[(VaultPath, VaultPath)]) -> Vec<LinkEdit> {
        let plan = Moves::new(self, moves);
        if plan.by_path.is_empty() {
            return Vec::new();
        }
        self.edits_for(from, links, &plan)
    }

    /// The edits `links`, read from `from`, need so that they survive `plan`,
    /// in the order of the text.
    fn edits_for(&self, from: &VaultPath, links: &[Link], plan: &Moves) -> Vec<LinkEdit> {
        let moved_note = plan.contains(from);
        let mut edits = Vec::new();
        for link in links {
            let target = normalize(&link.target);
            if target.is_empty() || (!moved_note && !plan.may_change(&link.target)) {
                continue;
            }
            let Some(before) = self.resolve(&link.target, from) else {
                continue;
            };
            let expected = plan.apply(before);
            if self.resolve_with(&link.target, from, Some(plan)) == Some(expected) {
                continue;
            }
            edits.push(LinkEdit { range: link.range.clone(), text: self.rewrite(link, &target, expected, from, plan) });
        }
        edits.sort_by_key(|edit| edit.range.start);
        edits
    }

    /// The shortest target that `resolve(target, from)` takes to `to`: the file
    /// name without `.md` when that is enough, else the path from the vault
    /// root. Other files keep their extension.
    pub fn link_text(&self, to: &VaultPath, from: &VaultPath) -> String {
        self.link_text_as(to, from, LinkFormat::Shortest)
    }

    /// Writes a link target in `format`, leaving out a note's `.md` extension.
    pub fn link_text_as(&self, to: &VaultPath, from: &VaultPath, format: LinkFormat) -> String {
        let (bare, full) = link_targets(to, "");
        match format {
            LinkFormat::Shortest if self.resolve(&bare, from) == Some(to) => bare,
            LinkFormat::Shortest | LinkFormat::Absolute => full,
            LinkFormat::Relative => {
                let relative = relative_target(&full, from);
                if self.resolve(&relative, from) == Some(to) { relative } else { format!("./{relative}") }
            }
        }
    }

    /// The whole text of a new link to `to`, written in the note `from`.
    pub fn link_markup(&self, to: &VaultPath, from: &VaultPath, link: &NewLink) -> String {
        let markdown = link.style == LinkStyle::Markdown;
        // A Markdown destination names a note with its `.md` extension; a
        // wikilink leaves it out.
        let suffix = if markdown && to.kind() == FileKind::Note { ".md" } else { "" };
        let form = Link {
            kind: if markdown { LinkKind::Markdown } else { LinkKind::Wiki },
            // `link_text` writes the target it is given, so the form needs none.
            target: String::new(),
            heading: link.heading.map(str::to_string),
            // A Markdown link without an alias shows the bare file name.
            alias: match (markdown, link.alias) {
                (true, None) => Some(link_targets(to, "").0),
                _ => link.alias.map(str::to_string),
            },
            embed: link.embed,
            range: 0..0,
        };
        link_text(&form, &format!("{}{suffix}", self.link_text_as(to, from, link.format)))
    }

    /// The whole text of `link`, rewritten to reach `expected` from `from`.
    fn rewrite(&self, link: &Link, target: &str, expected: &VaultPath, from: &VaultPath, plan: &Moves) -> String {
        let suffix = if target.ends_with(".md") { ".md" } else { "" };
        let (bare, full) = link_targets(expected, suffix);
        // A bare name stays a bare name where it still means the same file.
        let was_path = target.contains('/');
        let rewritten =
            if !was_path && self.resolve_with(&bare, from, Some(plan)) == Some(expected) { bare } else { full };
        link_text(link, &rewritten)
    }
}

/// A path from the folder of `from` to the vault-root target `full`.
fn relative_target(mut full: &str, from: &VaultPath) -> String {
    let mut parents = from.as_str().rsplit_once('/').into_iter().flat_map(|(folder, _)| folder.split('/')).peekable();
    while let Some((folder, rest)) = full.split_once('/') {
        if parents.next_if_eq(&folder).is_none() {
            break;
        }
        full = rest;
    }
    format!("{}{full}", "../".repeat(parents.count()))
}

/// The two targets a link to `to` can be written as: its bare name and its path
/// from the vault root, both keeping `suffix` (`.md` for a note linked with it).
fn link_targets(to: &VaultPath, suffix: &str) -> (String, String) {
    match to.kind() {
        FileKind::Note => (format!("{}{suffix}", to.stem()), format!("{}{suffix}", without_extension(to))),
        _ => (to.file_name().to_string(), to.as_str().to_string()),
    }
}

/// `path` without its extension, e.g. `folder/Note` for `folder/Note.md`.
fn without_extension(path: &VaultPath) -> &str {
    let Some(extension) = path.extension() else { return path.as_str() };
    path.as_str().strip_suffix(extension).and_then(|rest| rest.strip_suffix('.')).unwrap_or_else(|| path.as_str())
}

/// The text of `link` with `target` in place of its target, keeping its form.
fn link_text(link: &Link, target: &str) -> String {
    let mut text = String::with_capacity(target.len() + 16);
    if link.embed {
        text.push('!');
    }
    match link.kind {
        LinkKind::Wiki => {
            text.push_str("[[");
            text.push_str(target);
            if let Some(heading) = &link.heading {
                text.push('#');
                text.push_str(heading);
            }
            // For a wikilink the alias is the `|display text` after the target.
            if let Some(alias) = &link.alias {
                // In a table the bar is written `\|`, and the backslash was read as the end of the target. A heading
                // still has it.
                if link.heading.is_none() && link.target.ends_with('\\') {
                    text.push('\\');
                }
                text.push('|');
                text.push_str(alias);
            }
            text.push_str("]]");
        }
        LinkKind::Markdown => {
            // For a Markdown link the alias is the link text itself.
            text.push('[');
            if let Some(alias) = &link.alias {
                text.push_str(alias);
            }
            text.push_str("](");
            let mut destination = escape_destination(target);
            if let Some(heading) = &link.heading {
                destination.push('#');
                destination.push_str(heading);
            }
            // `olivin_markdown::parse` cuts an unquoted destination at the first
            // space, so a heading with one needs the angle bracket form.
            if destination.chars().any(char::is_whitespace) {
                text.push('<');
                text.push_str(&destination);
                text.push('>');
            } else {
                text.push_str(&destination);
            }
            text.push(')');
        }
    }
    text
}

/// A Markdown link destination, percent-encoded wherever
/// `olivin_markdown::parse` would otherwise read the link differently.
fn escape_destination(target: &str) -> String {
    let mut out = String::with_capacity(target.len());
    for ch in target.chars() {
        let needs_escape =
            matches!(ch, ' ' | '%' | '(' | ')' | '<' | '>' | '[' | ']' | '#' | ':' | '\\' | '?') || ch.is_control();
        if !needs_escape {
            out.push(ch);
            continue;
        }
        let mut bytes = [0u8; 4];
        for byte in ch.encode_utf8(&mut bytes).bytes() {
            push_percent(&mut out, byte);
        }
    }
    out
}

fn push_percent(out: &mut String, byte: u8) {
    const HEX: [u8; 16] = *b"0123456789ABCDEF";
    out.push('%');
    for nibble in [byte >> 4, byte & 0x0F] {
        if let Some(digit) = HEX.get(usize::from(nibble)) {
            out.push(char::from(*digit));
        }
    }
}
