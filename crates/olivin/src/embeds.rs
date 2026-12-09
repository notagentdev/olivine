//! What the embeds of a note show: the picture on disk, the text of another
//! note (or one of its sections) or the name of any other file.
//!
//! Nothing here touches a window, so a whole vault's embeds can be resolved and
//! tested on their own. The editor draws what it is given; this decides it.

use std::path::Path;

use olivin_core::{FileKind, Link, VaultPath};
use olivin_editor::Embed;
use olivin_markdown::parse;

use crate::Session;

/// The extensions the editor draws as a picture.
const PICTURES: [&str; 8] = ["avif", "bmp", "gif", "jpeg", "jpg", "png", "svg", "webp"];

/// What every one of `links`, written in `from`, shows in the editor.
pub(crate) fn resolve(session: &Session, from: &VaultPath, links: Vec<Link>) -> Vec<(Link, Embed)> {
    let root = session.vault().root();
    links
        .into_iter()
        .map(|link| {
            let embed = embed_of(session, root, from, &link);
            (link, embed)
        })
        .collect()
}

/// What one link shows.
fn embed_of(session: &Session, root: &Path, from: &VaultPath, link: &Link) -> Embed {
    let target = link.target.trim();
    // A link to a note that is not there shows its name, like any other file.
    let Some(path) = session.index().resolve(target, from) else {
        return Embed::File { name: file_name(target) };
    };
    match path.kind() {
        FileKind::Note => match session.read_note(path) {
            Ok(text) => Embed::Note { name: path.stem().to_string(), text: section(&text, link.heading.as_deref()) },
            Err(_) => Embed::File { name: path.file_name().to_string() },
        },
        _ if picture(path) => Embed::Image(path.to_fs(root)),
        _ => Embed::File { name: path.file_name().to_string() },
    }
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

/// The part of `text` a link's `#` asks for: a heading's section, from the
/// heading to the next one of the same or a higher level, or the paragraph a
/// block id marks. The whole text when it asks for nothing or for what is not
/// there.
fn section(text: &str, heading: Option<&str>) -> String {
    let Some(heading) = heading.map(str::trim).filter(|heading| !heading.is_empty()) else {
        return text.to_string();
    };
    match heading.strip_prefix('^') {
        Some(id) => block(text, id).unwrap_or_else(|| text.to_string()),
        None => heading_section(text, heading).unwrap_or_else(|| text.to_string()),
    }
}

/// `text` from the heading called `heading` to the next one that ends it.
fn heading_section(text: &str, heading: &str) -> Option<String> {
    let headings = parse(text).headings;
    let start = headings.iter().find(|candidate| candidate.text.eq_ignore_ascii_case(heading))?;
    let end = headings
        .iter()
        .find(|candidate| candidate.offset > start.offset && candidate.level <= start.level)
        .map_or(text.len(), |next| next.offset);
    text.get(start.offset..end).map(|section| section.trim_end().to_string())
}

/// The paragraph that carries the block id `id`, without the id itself. An id
/// alone on its line names the paragraph above it.
fn block(text: &str, id: &str) -> Option<String> {
    let marker = format!("^{id}");
    let lines: Vec<&str> = text.split('\n').collect();
    let marked = lines.iter().position(|line| line.split_whitespace().last() == Some(marker.as_str()))?;
    let anchor = if lines.get(marked).is_some_and(|line| line.trim() == marker) {
        let mut blank = marked;
        while blank > 0 && lines.get(blank - 1).is_some_and(|line| line.trim().is_empty()) {
            blank -= 1;
        }
        blank.checked_sub(1)?
    } else {
        marked
    };
    let mut start = anchor;
    while start > 0 && !lines.get(start - 1).is_some_and(|line| line.trim().is_empty()) {
        start -= 1;
    }
    let found: Vec<&str> = lines
        .iter()
        .enumerate()
        .take(anchor + 1)
        .skip(start)
        .map(|(index, line)| if index == marked { strip(line, marker.as_str()) } else { line.trim_end() })
        .filter(|line| !line.is_empty())
        .collect();
    Some(found.join("\n"))
}

/// `line` without a trailing `marker`.
fn strip<'a>(line: &'a str, marker: &str) -> &'a str {
    line.trim_end().strip_suffix(marker).map_or(line.trim_end(), |rest| rest.trim_end())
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
        let resolved = resolve(session, &path(from), vec![link]);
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
            Embed::Note { name: "s".to_string(), text: "## Two\n\nb\n\n### Deep\n\nc".to_string() }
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
    fn a_block_id_shows_its_paragraph() {
        let text = "one\n\ntwo\nmore ^b\n\nthree";
        let (_dir, session) = vault(&[("b.md", text)]);
        assert_eq!(
            show(&session, "a.md", embed("b", Some("^b"))),
            Embed::Note { name: "b".to_string(), text: "two\nmore".to_string() }
        );
    }

    #[test]
    fn a_block_id_on_its_own_line_shows_the_paragraph_above_it() {
        let text = "one\n\n> quote\n\n^q\n";
        let (_dir, session) = vault(&[("q.md", text)]);
        assert_eq!(
            show(&session, "a.md", embed("q", Some("^q"))),
            Embed::Note { name: "q".to_string(), text: "> quote".to_string() }
        );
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
        let resolved: Vec<Embed> =
            resolve(&session, &path("a.md"), links.clone()).into_iter().map(|(_, embed)| embed).collect();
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
        let none = resolve(&session, &path("note-0.md"), Vec::new());
        println!("a note with no embed: {:?} for {} embeds", started.elapsed(), none.len());
        assert!(none.is_empty());

        let links = vec![embed("note-1", None), embed("note-2", None), embed("note-3", Some("#Body"))];
        let started = Instant::now();
        let shown = resolve(&session, &path("note-0.md"), links);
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
