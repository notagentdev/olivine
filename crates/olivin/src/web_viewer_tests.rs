//! Privacy boundaries of page download status.

use gpui::{AppContext, TestAppContext};

use super::{Download, page_download_rows};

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
    assert_eq!(rows[0], serde_json::json!({"name": "104.txt", "state": "running", "bytes": 0}));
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
