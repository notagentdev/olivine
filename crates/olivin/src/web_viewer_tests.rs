//! Privacy boundaries of page download status.

use gpui::{AppContext, TestAppContext};

use super::{Download, Extras, State, cancel_download_entry, page_download_rows, save_picture};

#[gpui::test]
fn reused_native_address_never_finishes_a_different_transfer(cx: &mut TestAppContext) {
    let (page, other) = cx.update(|cx| (cx.new(|_| ()).entity_id(), cx.new(|_| ()).entity_id()));
    let folder = tempfile::tempdir().unwrap();
    let first = folder.path().join("first.txt");
    let second = folder.path().join("second.txt");
    std::fs::write(&first, b"first").unwrap();
    std::fs::write(&second, b"second").unwrap();
    let address = "blob:duplicate";
    let make = |id, path: &std::path::Path| {
        let mut download = Download::watched(address.into(), path.to_owned());
        download.origin = Some((id, "https://example.test/".into()));
        download
    };
    let mut extras = Extras::default();
    extras.downloads.extend([make(page, &first), make(page, &second), make(other, &first)]);
    extras.finish_native(page, address, None, false);
    assert!(extras.downloads.iter().all(Download::running));
    extras.finish_native(page, address, Some(&second), true);
    assert!(matches!(extras.downloads[0].state(), State::Failed(_)));
    assert_eq!(extras.downloads[1].state(), State::Done);
    assert!(extras.downloads[2].running());
    extras.downloads.push(make(page, &second));
    extras.finish_native(page, address, Some(&first), false);
    assert!(extras.downloads[3].running());
    extras.finish_native(page, address, None, true);
    assert_eq!(extras.downloads[3].state(), State::Done);
    assert!(extras.unassigned.is_empty());
    assert_eq!(std::fs::read(first).unwrap(), b"first");
    assert_eq!(std::fs::read(second).unwrap(), b"second");
}

#[test]
fn saved_pictures_preserve_existing_files_and_retry_races() {
    use olivin_core::VaultPath;
    use olivin_vault::{AttachmentPlace, Vault};

    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    let note = VaultPath::new("note.md").unwrap();
    let place = AttachmentPlace::VaultRoot;
    std::fs::write(dir.path().join("photo.png"), b"original").unwrap();
    let mut raced = false;
    let first = save_picture(&vault, &note, "photo.png", &place, |path| {
        if !raced {
            raced = true;
            vault.create_new_bytes(path, b"other writer").unwrap();
        }
        vault.create_new_bytes(path, b"first URL")
    })
    .unwrap();
    let second =
        save_picture(&vault, &note, "photo.png", &place, |path| vault.create_new_bytes(path, b"second URL")).unwrap();
    assert_eq!(first.as_str(), "photo 2.png");
    assert_eq!(second.as_str(), "photo 3.png");
    assert_eq!(std::fs::read(dir.path().join("photo.png")).unwrap(), b"original");
    assert_eq!(std::fs::read(dir.path().join("photo 1.png")).unwrap(), b"other writer");
    assert_eq!(std::fs::read(first.to_fs(dir.path())).unwrap(), b"first URL");
    assert_eq!(std::fs::read(second.to_fs(dir.path())).unwrap(), b"second URL");
}

#[test]
fn saved_pictures_stop_after_repeated_collisions() {
    use olivin_core::VaultPath;
    use olivin_vault::{AttachmentPlace, Vault, VaultError};

    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    let note = VaultPath::new("note.md").unwrap();
    let mut attempts = 0;
    let result = save_picture(&vault, &note, "photo.png", &AttachmentPlace::VaultRoot, |path| {
        attempts += 1;
        Err(VaultError::AlreadyExists(path.clone()))
    });
    assert!(result.is_err());
    assert_eq!(attempts, 100);
}

#[gpui::test]
fn page_download_status_filters_origin_and_limits_results(cx: &mut TestAppContext) {
    let (first, second) = cx.update(|cx| {
        let first = cx.new(|_| ());
        let second = cx.new(|_| ());
        (first.entity_id(), second.entity_id())
    });
    let mut downloads = Vec::new();
    let mut unrelated = Download::watched("secret-url".into(), "private/other.txt".into());
    unrelated.origin = Some((second, "https://example.test/".into()));
    downloads.push(unrelated);
    downloads.push(Download::watched("secret-url".into(), "private/no-origin.txt".into()));
    let mut navigated = Download::watched("secret-url".into(), "private/old.txt".into());
    navigated.origin = Some((first, "https://example.test/old".into()));
    downloads.push(navigated);
    for number in 0..105 {
        let mut download = Download::watched("secret-url".into(), format!("private/{number}.txt").into());
        download.origin = Some((first, "https://example.test/".into()));
        downloads.push(download);
    }
    let value = page_download_rows(&downloads, first, "https://example.test/");
    let rows = value["downloads"].as_array().expect("rows");
    assert_eq!(rows.len(), 100);
    assert_eq!(rows[0]["name"], "104.txt");
    assert_eq!(rows[0]["state"], "running");
    assert_eq!(rows[0]["bytes"], 0);
    assert_eq!(rows[0]["cancellable"], false);
    assert_eq!(rows[0]["id"], downloads.last().unwrap().id);
    assert_eq!(rows[99]["name"], "5.txt");
    let text = value.to_string();
    assert!(!text.contains("secret"));
    assert!(!text.contains("private"));
    assert!(!text.contains("https"));
    assert_eq!(page_download_rows(&downloads, first, "https://example.test/new")["downloads"], serde_json::json!([]));
    assert_eq!(
        page_download_rows(&downloads, second, "https://example.test/")["downloads"].as_array().expect("rows").len(),
        1
    );
}

#[gpui::test]
fn cancellation_is_scoped_to_disclosed_origin_and_stable_ids(cx: &mut TestAppContext) {
    let (page, other) = cx.update(|cx| (cx.new(|_| ()).entity_id(), cx.new(|_| ()).entity_id()));
    let address = "https://example.test/";
    let mut active = Download::synthetic(State::Running);
    active.origin = Some((page, address.into()));
    let id = active.id.clone();
    let mut native = Download::watched("blob:secret".into(), "native.txt".into());
    native.origin = Some((page, address.into()));
    let mut finished = Download::synthetic(State::Done);
    finished.origin = Some((page, address.into()));
    let mut stopped = Download::synthetic(State::Stopped);
    stopped.origin = Some((page, address.into()));
    let downloads = vec![active, native, finished, stopped];
    let rows = page_download_rows(&downloads, page, address);
    assert_eq!(rows["downloads"][3]["id"], id);
    assert_eq!(rows["downloads"][3]["cancellable"], true);
    for wrong in [(other, address), (page, "https://example.test/new")] {
        assert_eq!(
            cancel_download_entry(&downloads, wrong.0, wrong.1, &id).unwrap_err().code,
            olivin_agent_api::ErrorCode::NotFound
        );
    }
    assert_eq!(
        cancel_download_entry(&downloads, page, address, "unknown").unwrap_err().code,
        olivin_agent_api::ErrorCode::NotFound
    );
    for download in &downloads[1..] {
        assert!(!cancel_download_entry(&downloads, page, address, &download.id).unwrap());
    }
    assert!(cancel_download_entry(&downloads, page, address, &id).unwrap());
    assert!(!cancel_download_entry(&downloads, page, address, &id).unwrap());
    assert_eq!(page_download_rows(&downloads, page, address)["downloads"][3]["cancellable"], false);
    let reordered = vec![downloads[2].clone(), downloads[0].clone()];
    assert_eq!(page_download_rows(&reordered, page, address)["downloads"][0]["id"], id);
    let mut hidden = vec![downloads[0].clone()];
    hidden.extend((0..100).map(|_| {
        let mut row = Download::synthetic(State::Done);
        row.origin = Some((page, address.into()));
        row
    }));
    assert_eq!(
        cancel_download_entry(&hidden, page, address, &id).unwrap_err().code,
        olivin_agent_api::ErrorCode::NotFound
    );
}
