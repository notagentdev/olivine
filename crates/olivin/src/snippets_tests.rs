//! The tests of the CSS snippets: which files are read, what they say, which
//! switches are kept, and what a note is drawn under.

use std::path::{Path, PathBuf};

use olivin_ui::css::Node;
use olivin_ui::{Theme, ThemeMode};

use super::*;

/// A folder of its own for one test, removed when the test ends.
fn temporary_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("olivin-snippets-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("failed to make a temporary folder");
    folder
}

/// Writes `text` as `file` in `folder`, making its folders.
fn write(folder: &Path, file: &str, text: &str) {
    let path = folder.join(file);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&path, text).expect("failed to write a snippet");
}

/// The body of a note, the element every rule of these snippets hangs from.
fn body() -> Node {
    Node::new("body")
}

#[gpui::test]
fn a_snippet_is_read_with_the_rules_that_apply_and_the_lines_that_do_not() {
    let folder = temporary_folder("read");
    write(
        &folder,
        "a.css",
        "h2 { color: #ff0000; }\n.callout { background: #00ff00; }\nh1:hover { color: #0000ff; }\n",
    );
    let snippets = Snippets::load(&folder, None);
    let snippet = snippets.list().first().expect("the snippet was not read");
    assert_eq!(snippet.file, "a.css");
    // A new snippet starts off, as in Obsidian.
    assert!(!snippet.on);
    let said = snippet.said(&Theme::dark());
    assert!(said.starts_with("2 rules apply"), "{said}");
    assert!(said.contains("1 not read"), "{said}");
    assert!(said.contains("line 3: h1:hover"), "{said}");
}

#[gpui::test]
fn a_snippet_of_the_vault_is_read_after_the_ones_beside_the_settings() {
    let folder = temporary_folder("vault-settings");
    let vault = temporary_folder("vault");
    write(&folder, "one.css", "h1 { color: #ff0000; }\n");
    write(&vault, ".obsidian/snippets/two.css", "h2 { color: #00ff00; }\n");
    let snippets = Snippets::load(&folder, Some(&vault));
    let names: Vec<&str> = snippets.list().iter().map(|snippet| snippet.file.as_str()).collect();
    assert_eq!(names, ["one.css", "two.css"]);
}

#[gpui::test]
fn the_switch_of_a_snippet_is_kept(cx: &mut gpui::TestAppContext) {
    let folder = temporary_folder("switch");
    write(&folder, "a.css", "h2 { color: #ff0000; }\n");
    cx.update(|cx| cx.set_global(Snippets::load(&folder, None)));
    cx.update(|cx| set_on(cx, "a.css", true));
    let kept = std::fs::read_to_string(switches_file(&folder)).expect("the switches were not kept");
    let kept: BTreeMap<String, bool> = serde_json::from_str(&kept).expect("the switches are not JSON");
    assert_eq!(kept.get("a.css"), Some(&true));
    cx.update(|cx| {
        let snippets = cx.global::<Snippets>();
        assert!(snippets.list().first().is_some_and(|snippet| snippet.on));
    });
    // Read again, the switch is still on.
    cx.update(|cx| cx.set_global(Snippets::load(&folder, None)));
    cx.update(|cx| {
        assert!(cx.global::<Snippets>().list().first().is_some_and(|snippet| snippet.on));
    });
}

#[gpui::test]
fn a_note_is_drawn_under_the_snippets_that_are_on() {
    let folder = temporary_folder("draw");
    write(&folder, "a.css", "h2 { color: #ff0000; }\n");
    write(&folder, "b.css", "h2 { color: #00ff00; }\n");
    let theme = Theme::dark();
    let mut snippets = Snippets::load(&folder, None);
    // Both on: the later file has the last word, as Obsidian's snippets do.
    for snippet in snippets.list.iter_mut() {
        snippet.on = true;
    }
    let note = snippets.note(&theme).expect("no note was drawn");
    let style = note.style(&[body(), Node::new("h2")]);
    assert_eq!(style.colour, olivin_ui::css::colour::colour("#00ff00"));
    // Only the first on: its colour, and nothing of the other.
    for snippet in snippets.list.iter_mut() {
        snippet.on = snippet.file == "a.css";
    }
    let note = snippets.note(&theme).expect("no note was drawn");
    let style = note.style(&[body(), Node::new("h2")]);
    assert_eq!(style.colour, olivin_ui::css::colour::colour("#ff0000"));
    // None on: no note at all, so the note keeps the colours of the theme.
    for snippet in snippets.list.iter_mut() {
        snippet.on = false;
    }
    assert!(snippets.note(&theme).is_none());
}

#[gpui::test]
fn a_saved_snippet_is_read_again_and_the_vaults_folder_is_added(cx: &mut gpui::TestAppContext) {
    let folder = temporary_folder("reload");
    let vault = temporary_folder("reload-vault");
    write(&folder, "a.css", "h1 { color: #ff0000; }\n");
    cx.update(|cx| cx.set_global(Snippets::load(&folder, None)));
    write(&folder, "b.css", "h2 { color: #00ff00; }\n");
    cx.update(reload);
    cx.update(|cx| {
        let names: Vec<String> = cx.global::<Snippets>().list().iter().map(|snippet| snippet.file.clone()).collect();
        assert_eq!(names, ["a.css", "b.css"]);
    });
    // The vault's snippets are read from the moment the vault is known.
    write(&vault, ".obsidian/snippets/c.css", "h3 { color: #0000ff; }\n");
    cx.update(|cx| remember_vault(cx, vault.clone()));
    cx.update(|cx| {
        let names: Vec<String> = cx.global::<Snippets>().list().iter().map(|snippet| snippet.file.clone()).collect();
        assert_eq!(names, ["a.css", "b.css", "c.css"]);
    });
}

#[gpui::test]
fn reload_removes_renamed_snippets_and_keeps_switches_by_name(cx: &mut gpui::TestAppContext) {
    let folder = temporary_folder("rename");
    write(&folder, "old.css", "h2 { color: #ff0000; }\n");
    cx.update(|cx| cx.set_global(Snippets::load(&folder, None)));
    cx.update(|cx| set_on(cx, "old.css", true));
    std::fs::rename(folder.join("old.css"), folder.join("new.css")).expect("rename snippet");
    cx.update(reload);
    cx.update(|cx| {
        let snippets = cx.global::<Snippets>();
        assert_eq!(snippets.list().len(), 1);
        assert_eq!(snippets.list()[0].file, "new.css");
        assert!(!snippets.list()[0].on);
    });
    std::fs::remove_file(folder.join("new.css")).expect("remove snippet");
    cx.update(reload);
    cx.update(|cx| assert!(cx.global::<Snippets>().list().is_empty()));
}

#[gpui::test]
fn changing_vault_drops_old_folder_watches(cx: &mut gpui::TestAppContext) {
    let folder = temporary_folder("watch-settings");
    let first = temporary_folder("watch-first");
    let second = temporary_folder("watch-second");
    cx.update(|cx| cx.set_global(Snippets::load(&folder, None)));
    cx.update(|cx| remember_vault(cx, first.clone()));
    cx.update(|cx| remember_vault(cx, second.clone()));
    cx.update(|cx| {
        let snippets = cx.global::<Snippets>();
        assert!(!snippets.watched.contains(&first.join(".obsidian").join("snippets")));
        assert_eq!(snippets.watched.len(), snippets._watches.len());
    });
}

#[gpui::test]
fn the_row_of_a_snippet_says_how_many_rules_apply(cx: &mut gpui::TestAppContext) {
    let folder = temporary_folder("said");
    write(&folder, "a.css", "h1 { color: #ff0000; }\nh2 { font-size: 20px; }\n");
    cx.update(|cx| {
        cx.set_global(Snippets::load(&folder, None));
        olivin_ui::set_theme_mode(ThemeMode::Dark, cx);
        let snippets = cx.global::<Snippets>();
        let snippet = snippets.list().first().expect("the snippet is gone");
        let said = snippet.said(olivin_ui::theme(cx));
        assert_eq!(said, "2 rules apply");
    });
}
