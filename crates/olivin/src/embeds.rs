//! What the embeds of a note show: the picture on disk, the text of another
//! note (or one of its sections) or the name of any other file.
//!
//! Nothing here touches a window, so a whole vault's embeds can be resolved and
//! tested on their own. The editor draws what it is given; this decides it.

use std::ops::Range;
use std::path::Path;

use olivin_core::{FileKind, Link, VaultPath};
use olivin_editor::Embed;
use olivin_markdown::{SpanKind, block_by_id, blocks, blocks_of, id_edit, section_of, syntax};

use crate::Session;

/// The extensions the editor draws as a picture.
const PICTURES: [&str; 8] = ["avif", "bmp", "gif", "jpeg", "jpg", "png", "svg", "webp"];

/// What every one of `links`, written in `from`, shows in the editor.
pub(crate) fn resolve(
    session: &Session,
    from: &VaultPath,
    links: Vec<Link>,
    read: impl Fn(&VaultPath) -> Option<String>,
) -> Vec<(Link, Embed)> {
    let root = session.vault().root();
    links
        .into_iter()
        .map(|link| {
            let embed = embed_of(session, root, from, &link, &read);
            (link, embed)
        })
        .collect()
}

/// What one link shows.
fn embed_of(
    session: &Session,
    root: &Path,
    from: &VaultPath,
    link: &Link,
    read: &impl Fn(&VaultPath) -> Option<String>,
) -> Embed {
    let target = link.target.trim();
    // A link to a note that is not there shows its name, like any other file.
    let Some(path) = session.index().resolve(target, from) else {
        return Embed::File { name: file_name(target) };
    };
    match path.kind() {
        FileKind::Note => match read(path) {
            Some(text) => {
                let text = part(&text, link.heading.as_deref()).and_then(|part| part.shown(&text)).unwrap_or(text);
                Embed::Note { name: path.stem().to_string(), text }
            }
            None => Embed::File { name: path.file_name().to_string() },
        },
        _ if picture(path) => Embed::Image(path.to_fs(root)),
        _ => Embed::File { name: path.file_name().to_string() },
    }
}

/// Height shared by live readers in notes and link previews.
pub(crate) fn pdf_height(heading: Option<&str>) -> f32 {
    heading.and_then(|heading| olivin_pdf::links::Fragment::parse(heading).height).unwrap_or(400) as f32
}

/// Whether the editor can draw this file as a picture.
pub(crate) fn picture(path: &VaultPath) -> bool {
    path.extension().is_some_and(|extension| PICTURES.contains(&extension.to_ascii_lowercase().as_str()))
}

/// The last part of a link target, for a target that names no file at all.
fn file_name(target: &str) -> String {
    let name = target.rsplit('/').next().unwrap_or(target).trim();
    if name.is_empty() { target.to_string() } else { name.to_string() }
}

/// A source range, and the marker (if any) hidden from an editable embed.
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub(crate) range: Range<usize>,
    marker: Option<(Range<usize>, String)>,
}

impl Part {
    pub(crate) fn new(range: Range<usize>) -> Self {
        Self { range, marker: None }
    }

    pub(crate) fn shown(&self, source: &str) -> Option<String> {
        if let Some((marker, _)) = &self.marker {
            let before = source.get(self.range.start..marker.start)?;
            let after = source.get(marker.end..self.range.end)?;
            Some(format!("{before}{after}"))
        } else {
            Some(source.get(self.range.clone())?.to_owned())
        }
    }

    /// The new source bytes, plus their corresponding part for the next key.
    pub(crate) fn replace(&self, source: &str, text: &str) -> Option<(String, Self)> {
        let mut text = if text.is_empty() {
            String::new()
        } else {
            let old = source.get(self.range.clone())?;
            let end = old.trim_end_matches(['\r', '\n']).len();
            format!("{}{}", text.trim_end_matches(['\r', '\n']), old.get(end..)?)
        };
        let mut next = Self::new(self.range.start..self.range.start + text.len());
        if let Some((_, id)) = &self.marker
            && !text.is_empty()
        {
            let parsed = blocks(&text);
            let edit = id_edit(&text, parsed.first()?, id);
            if edit.text.is_empty() {
                return None;
            }
            let start = self.range.start + edit.range.start;
            next.marker = Some((start..start + edit.text.len(), id.clone()));
            next.range.end += edit.text.len();
            text.replace_range(edit.range, &edit.text);
        }
        Some((text, next))
    }
}

/// Missing anchors have no writable range; the embed preview falls back to the note.
pub(crate) fn part(text: &str, heading: Option<&str>) -> Option<Part> {
    let Some(heading) = heading.map(str::trim).filter(|heading| !heading.is_empty()) else {
        return Some(Part::new(0..text.len()));
    };
    let parsed = syntax(text);
    let blocks = blocks_of(text, &parsed);
    let Some(id) = heading.strip_prefix('^') else {
        return blocks.get(section_of(text, &parsed, &blocks, heading)?).map(|block| Part::new(block.whole.clone()));
    };
    let block = blocks.get(block_by_id(&blocks, id)?)?;
    let id = block.id.clone()?;
    let marker = format!("^{id}");
    let trailing = text.get(block.own.end..block.whole.end)?;
    let hidden = if trailing.trim() == marker {
        block.own.end..block.whole.end
    } else {
        let span = parsed.spans.iter().rev().find(|span| {
            span.kind == SpanKind::BlockId
                && span.range.start >= block.own.start
                && span.range.end <= block.own.end
                && text.get(span.range.clone()) == Some(marker.as_str())
        })?;
        let prefix = text.get(block.own.start..span.range.start)?;
        let start = span.range.start - usize::from(prefix.ends_with([' ', '\t']));
        start..span.range.end
    };
    Some(Part { range: block.whole.clone(), marker: Some((hidden, id)) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use olivin_core::LinkKind;
    use tempfile::TempDir;

    fn path(name: &str) -> VaultPath {
        VaultPath::new(name).expect(name)
    }

    fn embed(target: &str, heading: Option<&str>) -> Link {
        Link {
            kind: LinkKind::Wiki,
            target: target.to_string(),
            heading: heading.map(str::to_string),
            alias: None,
            embed: true,
            range: 0..0,
        }
    }

    /// A vault in a temporary folder, and a folder of files it does not know.
    fn vault(files: &[(&str, &str)]) -> (TempDir, Session) {
        let dir = tempfile::tempdir().expect("a temporary folder");
        for (name, text) in files {
            let file = dir.path().join(name);
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent).expect("the file's folder");
            }
            fs::write(&file, text).expect("write a test file");
        }
        let (session, warnings) = Session::load(dir.path()).expect("a vault");
        assert!(warnings.is_empty(), "{warnings:?}");
        (dir, session)
    }

    /// What one embed of a note shows.
    fn show(session: &Session, from: &str, link: Link) -> Embed {
        let resolved = resolve(session, &path(from), vec![link], |path| session.read_note(path).ok());
        resolved.into_iter().next().map(|(_, embed)| embed).expect("one embed")
    }

    #[test]
    fn a_note_shows_all_its_text() {
        let (_dir, session) = vault(&[("Note.md", "one\ntwo")]);
        assert_eq!(
            show(&session, "a.md", embed("Note", None)),
            Embed::Note { name: "Note".to_string(), text: "one\ntwo".to_string() }
        );
    }

    #[test]
    fn a_picture_shows_its_file() {
        let (dir, session) = vault(&[("pics/p.png", "png")]);
        let root = dir.path().canonicalize().expect("a canonical path");
        let Embed::Image(file) = show(&session, "a.md", embed("pics/p.png", None)) else { panic!("an image") };
        assert_eq!(file, root.join("pics").join("p.png"));
        assert!(file.exists(), "{file:?}");
    }

    #[test]
    fn another_file_shows_its_name() {
        let (_dir, session) = vault(&[("doc.pdf", "pdf")]);
        assert_eq!(show(&session, "a.md", embed("doc.pdf", None)), Embed::File { name: "doc.pdf".to_string() });
    }

    #[test]
    fn a_heading_shows_its_section_only() {
        let text = "# One\n\na\n\n## Two\n\nb\n\n### Deep\n\nc\n\n## Three\n\nd";
        let (_dir, session) = vault(&[("s.md", text)]);
        assert_eq!(
            show(&session, "a.md", embed("s", Some("Two"))),
            Embed::Note { name: "s".to_string(), text: "## Two\n\nb\n\n### Deep\n\nc\n".to_string() }
        );
    }

    #[test]
    fn a_missing_heading_shows_the_whole_note() {
        let (_dir, session) = vault(&[("s.md", "# One\n\na")]);
        assert_eq!(
            show(&session, "a.md", embed("s", Some("Nowhere"))),
            Embed::Note { name: "s".to_string(), text: "# One\n\na".to_string() }
        );
    }

    #[test]
    fn deleting_an_embedded_block_removes_its_hidden_marker() {
        let text = "café ^b\r\n";
        let block = part(text, Some("^b")).unwrap();
        assert!(block.replace(text, "changed ^other").is_none());
        let (replacement, next) = block.replace(text, "").unwrap();
        assert!(replacement.is_empty());
        assert_eq!(next.shown("").as_deref(), Some(""));
    }

    #[test]
    fn a_block_id_shows_its_paragraph() {
        let text = "one\n\ntwo\nmore ^b\n\nthree";
        let (_dir, session) = vault(&[("b.md", text)]);
        assert_eq!(
            show(&session, "a.md", embed("b", Some("^b"))),
            Embed::Note { name: "b".to_string(), text: "two\nmore\n".to_string() }
        );
    }

    #[test]
    fn a_block_id_on_its_own_line_shows_the_paragraph_above_it() {
        let text = "one\n\n> quote\n\n^q\n";
        let (_dir, session) = vault(&[("q.md", text)]);
        assert_eq!(
            show(&session, "a.md", embed("q", Some("^q"))),
            Embed::Note { name: "q".to_string(), text: "> quote\n".to_string() }
        );
    }

    #[test]
    fn a_list_item_includes_nested_items_and_hides_only_its_own_id() {
        let text = "Intro\n\n- Item ^id\n  - First ^nested\n  - Second\n\nOutro";
        let start = text.find("- Item").unwrap();
        let end = text.find("\n\nOutro").unwrap() + 1;
        let part = part(text, Some("^id")).unwrap();
        assert_eq!(part.range, start..end);
        assert_eq!(part.shown(text).unwrap(), "- Item\n  - First ^nested\n  - Second\n");
    }

    #[test]
    fn an_id_on_its_own_line_is_included_in_the_range_below_a_table() {
        let table = "| a |\n| --- |\n| b |\n";
        let text = format!("Intro\n\n{table}\n^table\n\nOutro");
        let part = part(&text, Some("^table")).unwrap();
        assert_eq!(text.get(part.range.clone()).unwrap(), format!("{table}\n^table\n"));
        assert_eq!(part.shown(&text).unwrap(), table);
        let (replacement, _) = part.replace(&text, &table.replace("b", "c")).unwrap();
        assert_eq!(replacement, format!("{}\n^table\n", table.replace("b", "c")));
    }

    #[test]
    fn a_target_that_is_not_there_shows_its_name() {
        let (_dir, session) = vault(&[("a.md", "x")]);
        assert_eq!(show(&session, "a.md", embed("notes/Nowhere", None)), Embed::File { name: "Nowhere".to_string() });
    }

    #[test]
    fn every_link_keeps_its_place() {
        let (_dir, session) = vault(&[("s.md", "s"), ("p.png", "p")]);
        let links = vec![embed("s", None), embed("p.png", None), embed("gone.doc", None)];
        let resolved: Vec<Embed> = resolve(&session, &path("a.md"), links.clone(), |path| session.read_note(path).ok())
            .into_iter()
            .map(|(_, embed)| embed)
            .collect();
        assert_eq!(resolved.len(), 3);
        assert!(matches!(resolved.first(), Some(Embed::Note { .. })));
        assert!(matches!(resolved.get(1), Some(Embed::Image(_))));
        assert!(matches!(resolved.get(2), Some(Embed::File { .. })));
    }

    /// What opening one note of a large vault costs the editor: the links of a
    /// note that embeds nothing are resolved to nothing. Ignored, for it writes
    /// ten thousand notes first.
    #[test]
    #[ignore = "writes ten thousand notes before it measures"]
    fn resolving_the_embeds_of_a_note_in_a_big_vault_is_quick() {
        use std::time::Instant;

        let dir = tempfile::tempdir().expect("a temporary folder");
        let root = dir.path().join("vault");
        let summary = olivin_vault::generate_vault(&root, 10_000, 1).expect("a generated vault");
        assert_eq!(summary.notes, 10_000);
        let (session, _) = Session::load(&root).expect("a vault");

        let started = Instant::now();
        let read = |path: &VaultPath| session.read_note(path).ok();
        let none = resolve(&session, &path("note-0.md"), Vec::new(), read);
        println!("a note with no embed: {:?} for {} embeds", started.elapsed(), none.len());
        assert!(none.is_empty());

        let links = vec![embed("note-1", None), embed("note-2", None), embed("note-3", Some("#Body"))];
        let started = Instant::now();
        let shown = resolve(&session, &path("note-0.md"), links, read);
        println!("a note with three embeds: {:?} for {} embeds", started.elapsed(), shown.len());
        assert_eq!(shown.len(), 3);
    }

    #[test]
    fn a_target_that_names_no_file_keeps_its_text() {
        assert_eq!(file_name("folder/Name"), "Name".to_string());
        assert_eq!(file_name("folder/"), "folder/".to_string());
        assert_eq!(file_name(""), "".to_string());
    }
}
