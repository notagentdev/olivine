use crate::{Decision, ErrorCode, Otherwise, Profile, check_rule, refusal, rule_for};

fn profile(allow: &[&str], ask: &[&str], deny: &[&str], otherwise: Otherwise) -> Profile {
    Profile {
        name: "agent".to_string(),
        token: "a".repeat(64),
        allow: allow.iter().map(|s| (*s).to_string()).collect(),
        ask: ask.iter().map(|s| (*s).to_string()).collect(),
        deny: deny.iter().map(|s| (*s).to_string()).collect(),
        otherwise,
    }
}

#[test]
fn malformed_allow_rules_never_grant_access() {
    let profile = profile(&["files.read(**"], &[], &[], Otherwise::Deny);
    assert_eq!(profile.decide("files.read", Some("a.md")), Decision::Deny);
}

#[test]
fn every_method_matcher_form_works() {
    let p_all = profile(&["*"], &[], &[], Otherwise::Deny);
    assert_eq!(p_all.decide("files.read", Some("a.md")), Decision::Allow);
    assert_eq!(p_all.decide("settings.set", Some("theme")), Decision::Allow);

    let p_classes = profile(&["@read", "@control"], &["@write"], &["@admin"], Otherwise::Deny);
    assert_eq!(p_classes.decide("files.read", Some("a.md")), Decision::Allow);
    assert_eq!(p_classes.decide("workspace.tabs", None), Decision::Allow);
    assert_eq!(p_classes.decide("commands.run", Some("save")), Decision::Allow);
    assert_eq!(p_classes.decide("files.write", Some("a.md")), Decision::Ask);
    assert_eq!(p_classes.decide("settings.set", Some("theme")), Decision::Deny);

    let p_group = profile(&["files.*"], &[], &[], Otherwise::Deny);
    assert_eq!(p_group.decide("files.read", Some("a.md")), Decision::Allow);
    assert_eq!(p_group.decide("files.delete", Some("a.md")), Decision::Allow);
    assert_eq!(p_group.decide("folders.create", Some("Inbox")), Decision::Deny);

    let p_exact = profile(&["files.read"], &[], &[], Otherwise::Deny);
    assert_eq!(p_exact.decide("files.read", Some("a.md")), Decision::Allow);
    assert_eq!(p_exact.decide("files.list", None), Decision::Deny);
}

#[test]
fn glob_rules_cover_wildcards_case_and_folder_suffix() {
    let p = profile(
        &[
            "files.read(Notes/*)",
            "files.write(Projects/**)",
            "files.delete(Logs/202?-??.md)",
            "files.create(Private/**)",
        ],
        &[],
        &["files.*(Private/**)"],
        Otherwise::Deny,
    );

    // `*` stops at `/`.
    assert_eq!(p.decide("files.read", Some("Notes/a.md")), Decision::Allow);
    assert_eq!(p.decide("files.read", Some("Notes/sub/a.md")), Decision::Deny);

    // `**` crosses `/` and `/**` matches the folder itself.
    assert_eq!(p.decide("files.write", Some("Projects")), Decision::Allow);
    assert_eq!(p.decide("files.write", Some("Projects/a/b/c.md")), Decision::Allow);
    assert_eq!(p.decide("files.write", Some("Projects2/a.md")), Decision::Deny);

    // `?` matches one non-`/` character.
    assert_eq!(p.decide("files.delete", Some("Logs/2026-04.md")), Decision::Allow);
    assert_eq!(p.decide("files.delete", Some("Logs/202/-04.md")), Decision::Deny);
    assert_eq!(p.decide("files.delete", Some("Logs/2026-4.md")), Decision::Deny);

    // Case-insensitive on both sides, and `/**` denies the folder itself too.
    assert_eq!(p.decide("files.create", Some("private")), Decision::Deny);
    assert_eq!(p.decide("files.create", Some("PRIVATE/Secret.MD")), Decision::Deny);
    assert_eq!(p.decide("files.read", Some("NOTES/README.MD")), Decision::Allow);
}

#[test]
fn glob_rule_never_matches_call_without_resource() {
    let p = profile(&["files.list(**)"], &[], &[], Otherwise::Deny);
    assert_eq!(p.decide("files.list", None), Decision::Deny);
    assert_eq!(p.decide("files.list", Some("Notes")), Decision::Allow);

    let p_no_glob = profile(&["files.list"], &[], &[], Otherwise::Deny);
    assert_eq!(p_no_glob.decide("files.list", None), Decision::Allow);
    assert_eq!(p_no_glob.decide("files.list", Some("Notes")), Decision::Allow);
}

#[test]
fn decision_precedence_is_deny_ask_allow_otherwise() {
    let p = profile(&["*"], &["files.*"], &["files.delete"], Otherwise::Ask);
    assert_eq!(p.decide("files.delete", Some("a.md")), Decision::Deny);
    assert_eq!(p.decide("files.read", Some("a.md")), Decision::Ask);
    assert_eq!(p.decide("workspace.tabs", None), Decision::Allow);

    let p_otherwise_ask = profile(&[], &[], &[], Otherwise::Ask);
    assert_eq!(p_otherwise_ask.decide("workspace.tabs", None), Decision::Ask);

    let p_otherwise_deny = profile(&[], &[], &[], Otherwise::Deny);
    assert_eq!(p_otherwise_deny.decide("workspace.tabs", None), Decision::Deny);
}

#[test]
fn check_rule_accepts_valid_and_refuses_invalid_rules() {
    for good in [
        "*",
        "@read",
        "@write",
        "@control",
        "@admin",
        "files.*",
        "files.read",
        "files.write(Projects/**)",
        "commands.run(editor:*)",
        "files.read(Notes (2026)/a.md)",
    ] {
        assert!(check_rule(good).is_ok(), "expected valid rule: {good}");
    }

    for bad in [
        "",
        "unknown.method",
        "bogus.*",
        "@superuser",
        "@READ",
        "files.read()",
        "files.read(a.md)extra",
        "files.read(a.md",
        "files.read)extra",
        ".*",
    ] {
        assert!(check_rule(bad).is_err(), "expected invalid rule: {bad}");
    }
}

#[test]
fn rule_for_and_profile_problem() {
    assert_eq!(rule_for("files.write", Some("Projects/x.md")), "files.write(Projects/x.md)");
    assert_eq!(rule_for("workspace.tabs", None), "workspace.tabs");

    let mut p = profile(&["@read"], &[], &[], Otherwise::Deny);
    assert!(p.problem().is_none());

    p.name = "  ".to_string();
    assert!(p.problem().is_some());
    p.name = "ok".to_string();

    p.token = "short".to_string();
    assert!(p.problem().is_some());
    p.token = "x".repeat(32);
    assert!(p.problem().is_none());

    p.deny.push("bogus.method".to_string());
    assert!(p.problem().is_some());
}

#[test]
fn rule_for_escapes_wildcards_and_glob_backslash_matches_literally() {
    assert_eq!(rule_for("files.delete", Some("**")), r"files.delete(\*\*)");
    assert_eq!(rule_for("commands.run", Some("*")), r"commands.run(\*)");
    assert_eq!(rule_for("commands.run", Some(r"a?b\c*d")), r"commands.run(a\?b\\c\*d)");

    let p = profile(
        &[
            r"files.read(star\*name.md)",
            r"files.write(q\?mark.md)",
            r"commands.run(back\\slash)",
            r"commands.run(trail\)",
            r"files.delete(Private/\*\*)",
        ],
        &[],
        &[],
        Otherwise::Deny,
    );

    assert_eq!(p.decide("files.read", Some("star*name.md")), Decision::Allow);
    assert_eq!(p.decide("files.read", Some("starXname.md")), Decision::Deny);
    assert_eq!(p.decide("files.read", Some("starname.md")), Decision::Deny);

    assert_eq!(p.decide("files.write", Some("q?mark.md")), Decision::Allow);
    assert_eq!(p.decide("files.write", Some("qamark.md")), Decision::Deny);

    assert_eq!(p.decide("commands.run", Some(r"back\slash")), Decision::Allow);
    assert_eq!(p.decide("commands.run", Some(r"back\\slash")), Decision::Deny);

    assert_eq!(p.decide("commands.run", Some(r"trail\")), Decision::Allow);
    assert_eq!(p.decide("commands.run", Some("trail")), Decision::Deny);

    assert_eq!(p.decide("files.delete", Some("Private/**")), Decision::Allow);
    assert_eq!(p.decide("files.delete", Some("Private")), Decision::Deny);
    assert_eq!(p.decide("files.delete", Some("Private/a.md")), Decision::Deny);
}

#[test]
fn glob_normalizes_nfc_and_nfd_on_both_sides() {
    let nfc_deny = profile(&["*"], &[], &["files.*(\u{00c4}rzte/**)"], Otherwise::Deny);
    assert_eq!(nfc_deny.decide("files.read", Some("A\u{0308}rzte/note.md")), Decision::Deny);
    assert_eq!(nfc_deny.decide("files.read", Some("a\u{0308}rzte")), Decision::Deny);

    let nfd_deny = profile(&["*"], &[], &["files.*(A\u{0308}rzte/**)"], Otherwise::Deny);
    assert_eq!(nfd_deny.decide("files.read", Some("\u{00c4}rzte/note.md")), Decision::Deny);
    assert_eq!(nfd_deny.decide("files.read", Some("\u{00e4}rzte")), Decision::Deny);
}

#[test]
fn a_deny_rule_is_what_refuses_the_call() {
    let p = profile(&["*"], &[], &["files.read(Private/**)"], Otherwise::Ask);

    assert!(p.denied_by_rule("files.read", Some("Private/x.md")));
    assert!(!p.denied_by_rule("files.read", Some("Public/x.md")));
    assert!(!p.denied_by_rule("files.write", Some("Private/x.md")));

    let error = refusal(&p, "files.read", Some("Private/x.md"));
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    assert_eq!(error.message, "a deny rule of the profile refuses files.read");
    assert_eq!(error.needs, None);
}

#[test]
fn without_a_deny_rule_the_refusal_names_the_rule_that_would_open_it() {
    let p = profile(&["files.read(Public/**)"], &[], &[], Otherwise::Deny);

    assert!(!p.denied_by_rule("files.read", Some("Private/x.md")));
    let error = refusal(&p, "files.read", Some("Private/x.md"));
    assert_eq!(error.message, "permission denied for files.read");
    assert_eq!(error.needs, Some(rule_for("files.read", Some("Private/x.md"))));
}

#[test]
fn downloads_require_an_explicit_matching_page_rule() {
    let page = Some("https://example.com/a");
    assert!(check_rule("web.downloads(https://example.com/**)").is_ok());
    assert!(check_rule("web.downloads()").is_err());
    for broad in ["*", "web.*", "@control", "@read", "web.downloads"] {
        let p = profile(&[broad], &[], &[], Otherwise::Ask);
        assert_eq!(p.decide("web.downloads", page), Decision::Deny, "{broad}");
    }
    let p = profile(&["web.downloads(https://example.com/**)"], &[], &[], Otherwise::Ask);
    assert_eq!(p.decide("web.downloads", page), Decision::Allow);
    assert_eq!(p.decide("web.downloads", Some("https://other.example/a")), Decision::Deny);
    assert_eq!(p.decide("web.downloads", None), Decision::Deny);
    let p = profile(
        &["web.downloads(https://example.com/**)"],
        &[],
        &["web.*(https://example.com/private/**)"],
        Otherwise::Deny,
    );
    assert_eq!(p.decide("web.downloads", Some("https://example.com/private/a")), Decision::Deny);
    let p = profile(&[], &["web.downloads(https://example.com/**)"], &[], Otherwise::Deny);
    assert_eq!(p.decide("web.downloads", page), Decision::Ask);
}

#[test]
fn cancel_download_requires_its_own_explicit_scoped_rule() {
    let page = Some("https://example.com/a");
    for broad in ["*", "web.*", "@control", "web.cancelDownload", "web.downloads(https://example.com/**)"] {
        assert_eq!(
            profile(&[broad], &[], &[], Otherwise::Ask).decide("web.cancelDownload", page),
            Decision::Deny,
            "{broad}"
        );
    }
    let rule = "web.cancelDownload(https://example.com/**)";
    assert!(check_rule(rule).is_ok());
    let p = profile(&[rule], &[], &[], Otherwise::Deny);
    assert_eq!(p.decide("web.cancelDownload", page), Decision::Allow);
    assert_eq!(p.decide("web.cancelDownload", Some("https://other.example/a")), Decision::Deny);
    assert_eq!(p.decide("web.downloads", page), Decision::Deny);
    assert_eq!(profile(&[], &[rule], &[], Otherwise::Deny).decide("web.cancelDownload", page), Decision::Ask);
    assert_eq!(profile(&[rule], &[], &["web.*"], Otherwise::Deny).decide("web.cancelDownload", page), Decision::Deny);
}

#[test]
fn an_allow_rule_does_not_open_what_a_deny_rule_closes() {
    let p = profile(&["files.*"], &[], &["files.read(Private/**)"], Otherwise::Ask);

    assert_eq!(p.decide("files.read", Some("Private/x.md")), Decision::Deny);
    let error = refusal(&p, "files.read", Some("Private/x.md"));
    assert_eq!(error.message, "a deny rule of the profile refuses files.read");
    assert_eq!(error.needs, None);
}
