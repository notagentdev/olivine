use super::*;

#[gpui::test]
fn web_links_and_remote_picture_permissions_save_independently(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "files");
    for (key, pictures, links) in [
        ("web-pictures", true, false),
        ("web-viewer-links", true, true),
        ("web-pictures", false, true),
        ("web-viewer-links", false, false),
    ] {
        let id = format!("settings-{key}");
        reveal(cx, &id);
        click_on(cx, &id);
        let prefs = crate::settings::load_from(&setup.file);
        assert_eq!((prefs.load_web_pictures, prefs.web_viewer_links), (pictures, links));
    }
}

#[gpui::test]
fn pdf_palette_rejects_invalid_paste_and_resets_without_changing_highlights(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "files");
    for key in ["settings-pdf-highlight-all", "settings-pdf-colored-only", "settings-pdf-copy"] {
        reveal(cx, key);
        click_on(cx, key);
    }
    let defaults = cx.update(|_, app| app.read_from_clipboard().unwrap().text().unwrap());
    let palette = "Mint=#55FFAA, Red=#FF6060";
    for input in [palette, "bad=#GGGGGG"] {
        cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string(input.into())));
        click_on(cx, "settings-pdf-paste");
        assert_eq!(saved(&setup)["pdf"]["palette"], palette);
    }
    click_on(cx, "settings-pdf-reset");
    let pdf = &saved(&setup)["pdf"];
    assert_eq!(pdf["palette"], defaults);
    assert_eq!(pdf["highlight_all"], true);
    assert_eq!(pdf["colored_only"], true);
}

#[test]
fn the_allowed_picture_hosts_and_board_pages_survive_a_save_and_read_as_empty_when_wrong() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let file = dir.path().join("settings.json");
    let settings = crate::settings::Settings {
        web_picture_hosts: vec!["pictures.example.org".into()],
        board_pages: vec!["https://example.org/page".into()],
        ..crate::settings::Settings::default()
    };
    crate::settings::save_to(&file, &settings).expect("saved");
    let loaded = crate::settings::load_from(&file);
    assert_eq!(loaded.web_picture_hosts, settings.web_picture_hosts);
    assert_eq!(loaded.board_pages, settings.board_pages);
    for text in ["{}", r#"{"web_picture_hosts": "one", "board_pages": 3}"#] {
        fs::write(&file, text).expect("written");
        let loaded = crate::settings::load_from(&file);
        assert!(loaded.web_picture_hosts.is_empty() && loaded.board_pages.is_empty(), "{text}");
    }
}

#[gpui::test]
fn files_and_links_lists_the_cache_of_web_pictures_and_deletes_one_or_all(cx: &mut TestAppContext) {
    use crate::workspace::web_pictures::{Limits, Store};
    let (setup, cx) = setup(cx, &[], &[]);
    let cache = setup.fixture.dir.path().join("cache");
    fs::create_dir_all(&cache).expect("the cache folder");
    let names = ["a".repeat(64), "b".repeat(64), "c".repeat(64)];
    let mut index = String::new();
    for (at, name) in names.iter().enumerate() {
        fs::write(cache.join(name), vec![0u8; 1000 * (at + 1)]).expect("a picture");
        index.push_str(&format!("{name}\thttps://pictures.example.org/{at}.png\n"));
    }
    fs::write(cache.join("addresses.tsv"), index).expect("the index");
    cx.update(|_, app| app.set_global(Store::for_test(Limits::in_folder_for_test(cache.clone()))));
    open_settings(cx, &setup);
    section(cx, "files");
    reveal(cx, "settings-web-cache-size");
    let list = cx.update(|_, app| Store::cache_list(app));
    assert_eq!(list.len(), 3);
    assert_eq!(list.iter().map(|picture| picture.size).sum::<u64>(), 6000);
    let mut addresses: Vec<_> = list.iter().map(|picture| picture.address.clone()).collect();
    addresses.sort();
    assert_eq!(
        addresses,
        [
            "https://pictures.example.org/0.png",
            "https://pictures.example.org/1.png",
            "https://pictures.example.org/2.png"
        ]
    );
    for at in 0..3 {
        assert!(cx.debug_bounds(crate::ui_tests::selector(&format!("settings-web-cache-{at}"))).is_some(), "row {at}");
    }
    let first = list.first().map(|picture| picture.path.clone()).expect("a picture");
    reveal(cx, "settings-web-cache-delete-0");
    click_on(cx, "settings-web-cache-delete-0");
    assert!(!first.exists(), "the picture of the row is deleted");
    assert_eq!(cx.update(|_, app| Store::cache_list(app)).len(), 2);
    reveal(cx, "settings-web-cache-clear");
    click_on(cx, "settings-web-cache-clear");
    assert!(cx.update(|_, app| Store::cache_list(app)).is_empty());
    assert!(names.iter().all(|name| !cache.join(name).exists()), "all of them are deleted");
}

#[gpui::test]
fn changing_pdf_files_is_off_until_a_click_turns_it_on(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "files");
    // Any other switch of this section writes the file, so the default of this one can be read.
    reveal(cx, "settings-pdf-colored-only");
    click_on(cx, "settings-pdf-colored-only");
    assert!(saved(&setup)["pdf"]["change_files"].is_null(), "off by default");
    reveal(cx, "settings-pdf-change-files");
    click_on(cx, "settings-pdf-change-files");
    assert_eq!(saved(&setup)["pdf"]["change_files"], true);
}
