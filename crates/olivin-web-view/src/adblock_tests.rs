use super::*;

const PAGE: &str = "https://news.test/article";

fn blocker(rules: &[&str]) -> Blocker {
    let blocker = Blocker::default();
    let own: Vec<String> = rules.iter().map(|rule| (*rule).to_owned()).collect();
    blocker.set_rules(Vec::new(), &own);
    blocker.set_enabled(true);
    blocker
}

#[test]
fn a_rule_blocks_and_an_exception_lets_through() {
    let blocker = blocker(&["/banner/*/img^", "@@||news.test/banner/own/"]);
    assert!(blocker.blocks("https://ads.test/banner/x/img?1", PAGE, "image"));
    assert!(!blocker.blocks("https://news.test/banner/own/img", PAGE, "image"));
    assert!(!blocker.blocks("https://ads.test/photo.png", PAGE, "image"));
}

#[test]
fn third_party_domain_and_type_rules_hold() {
    let blocker = blocker(&["||track.test^$third-party", "||media.test^$domain=news.test", "||cdn.test^$script"]);
    assert!(blocker.blocks("https://track.test/p", PAGE, "image"));
    assert!(!blocker.blocks("https://track.test/p", "https://track.test/", "image"));
    assert!(blocker.blocks("https://media.test/v", PAGE, "media"));
    assert!(!blocker.blocks("https://media.test/v", "https://other.test/", "media"));
    assert!(blocker.blocks("https://cdn.test/a.js", PAGE, "script"));
    assert!(!blocker.blocks("https://cdn.test/a.png", PAGE, "image"));
}

#[test]
fn important_and_badfilter_and_regular_expressions_hold() {
    let blocker = blocker(&[
        "||loud.test^$important",
        "@@||loud.test^",
        "||gone.test^",
        "||gone.test^$badfilter",
        "/ads[0-9]+\\.js/",
    ]);
    assert!(blocker.blocks("https://loud.test/", PAGE, "other"));
    assert!(!blocker.blocks("https://gone.test/", PAGE, "other"));
    assert!(blocker.blocks("https://x.test/ads42.js", PAGE, "script"));
}

#[test]
fn an_allowed_host_keeps_its_ads_and_the_switch_stops_everything() {
    let blocker = blocker(&["||ads.test^", "##.ad"]);
    blocker.set_allowed(&["news.test".to_owned()]);
    assert!(!blocker.blocks("https://ads.test/", "https://www.news.test/", "image"));
    assert!(blocker.blocks("https://ads.test/", "https://othernews.test/", "image"));
    assert!(blocker.hidden_by_names(PAGE, &["ad".to_owned()], &[]).is_empty());
    blocker.set_allowed(&[]);
    blocker.set_enabled(false);
    assert!(!blocker.blocks("https://ads.test/", PAGE, "image"));
}

#[test]
fn hiding_rules_hold_by_domain_with_their_exceptions() {
    let blocker = blocker(&["##.ad-box", "news.test##.sponsor", "news.test#@#.ad-box", "other.test##.never"]);
    assert_eq!(blocker.hidden(PAGE), [".sponsor"]);
    let names = ["ad-box".to_owned()];
    assert!(blocker.hidden_by_names(PAGE, &names, &[]).is_empty());
    assert_eq!(blocker.hidden_by_names("https://blog.test/", &names, &[]), [".ad-box"]);
}

#[test]
fn the_host_of_a_connection_is_refused_only_when_every_open_page_is_refused_it() {
    let blocker = blocker(&["||ads.test^", "||half.test^$domain=news.test"]);
    assert!(!blocker.blocks_host("ads.test"), "no page is open");
    blocker.show_page(1, PAGE);
    assert!(blocker.blocks_host("ads.test"));
    assert!(blocker.blocks_host("half.test"));
    blocker.show_page(2, "https://other.test/");
    assert!(!blocker.blocks_host("half.test"));
    blocker.show_page(3, "https://ads.test/");
    assert!(!blocker.blocks_host("ads.test"), "the user went there");
    blocker.close_page(3);
    assert!(blocker.blocks_host("ads.test"));
}

#[test]
fn the_questions_of_a_page_are_answered() {
    let blocker = blocker(&["||ads.test^", "news.test##.sponsor"]);
    let (script, stopped) = answer(&blocker, PAGE, r#"{"k":"ask","id":7,"url":"https://ads.test/x","type":"script"}"#);
    assert_eq!(script.as_deref(), Some("window.__olivineBlock?.answer(7,true)"));
    assert_eq!(stopped.as_deref(), Some("https://ads.test/x"));
    let (script, stopped) = answer(&blocker, PAGE, r#"{"k":"ask","id":8,"url":"https://news.test/a.js"}"#);
    assert_eq!(script.as_deref(), Some("window.__olivineBlock?.answer(8,false)"));
    assert!(stopped.is_none());
    let (script, _) = answer(&blocker, PAGE, r#"{"k":"start"}"#);
    assert_eq!(script.as_deref(), Some(r#"window.__olivineBlock?.hide([".sponsor"])"#));
    assert_eq!(answer(&blocker, PAGE, "not json"), (None, None));
}

#[test]
fn a_list_says_how_long_it_stays_good() {
    let day = 24 * 60 * 60;
    assert_eq!(expires("[Adblock]\n! Expires: 4 days (update frequency)\n||a^"), Some(Duration::from_secs(4 * day)));
    assert_eq!(expires("! Expires: 12 hours"), Some(Duration::from_secs(day / 2)));
    assert_eq!(expires("||a^"), None);
}
