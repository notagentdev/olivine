//! Privacy boundaries of page download status.

use gpui::{AppContext, TestAppContext};

use super::{Download, State, cancel_download_entry, page_download_rows};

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
