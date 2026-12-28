//! What the writing assistant sends, and what it refuses to send.
//!
//! Every request is built here, as plain data, so these tests never touch the
//! network and never need a service.

use super::*;

use crate::workspace::toolbar::ai::{self, Format, Snapshot};
use crate::workspace::toolbar::{Ai, Config, Template};

#[test]
fn a_service_must_be_https_or_one_on_this_computer() {
    for good in ["https://api.example.com/v1", "http://localhost:11434", "http://127.0.0.1:8080", "http://[::1]:1234"] {
        assert!(ai::endpoint_url(good).is_ok(), "{good}");
    }
    for bad in [
        "",
        "   ",
        "ftp://example.com",
        "http://example.com",
        "api.example.com",
        "https://",
        // Credentials never belong in an address, nor a query, nor a fragment.
        "https://user:secret@example.com/v1",
        "https://user@example.com/v1",
        "https://example.com/v1?key=secret",
        "https://example.com/v1#anchor",
    ] {
        assert!(ai::endpoint_url(bad).is_err(), "{bad:?}");
    }
    // A plain HTTP service somewhere else on the network is not this computer.
    assert!(ai::endpoint_url("http://192.168.0.20:11434").is_err());
    assert_eq!(ai::endpoint_url("").unwrap_err(), "Name the endpoint of the service first");
}

#[test]
fn every_format_asks_in_its_own_way_and_reads_its_own_answer() {
    let open_ai = ai::request(
        Format::OpenAi,
        "https://api.example.com/v1",
        "gpt-4o-mini",
        0.2,
        Some("sk-1"),
        "be brief",
        "hello",
    )
    .expect("a request");
    assert_eq!(open_ai.url, "https://api.example.com/v1/chat/completions");
    assert_eq!(open_ai.authorization.as_deref(), Some("Bearer sk-1"));
    assert_eq!(open_ai.key_header, None, "an OpenAI compatible service takes the key in its authorization");
    assert_eq!(open_ai.body["model"], "gpt-4o-mini");
    assert_eq!(open_ai.body["messages"][0]["role"], "system");
    assert_eq!(open_ai.body["messages"][0]["content"], "be brief");
    assert_eq!(open_ai.body["messages"][1]["content"], "hello");
    let temperature = open_ai.body["temperature"].as_f64().expect("a temperature");
    assert!((temperature - 0.2).abs() < 1e-6, "{temperature}");

    let ollama =
        ai::request(Format::Ollama, "http://localhost:11434/", "", 0.0, Some("never sent"), "be brief", "hello")
            .expect("a request");
    assert_eq!(ollama.url, "http://localhost:11434/api/chat");
    assert_eq!(ollama.authorization, None);
    assert_eq!(ollama.key_header, None, "a service on this computer is asked without a key");
    assert_eq!(ollama.body["model"], Format::Ollama.default_model());
    assert_eq!(ollama.body["stream"], false);
    assert_eq!(ollama.body["options"]["temperature"], 0.0);

    let gemini = ai::request(
        Format::Gemini,
        "https://generativelanguage.googleapis.com",
        "gemini-2.0-flash",
        1.0,
        Some("k"),
        "be brief",
        "hello",
    )
    .expect("a request");
    assert!(gemini.url.ends_with("/v1beta/models/gemini-2.0-flash:generateContent"), "{}", gemini.url);
    assert!(!gemini.url.contains("key"), "the key never travels in an address: {}", gemini.url);
    assert_eq!(gemini.authorization, None);
    assert_eq!(gemini.key_header, Some((ai::GEMINI_KEY, "k".to_owned())));
    assert_eq!(gemini.body["systemInstruction"]["parts"][0]["text"], "be brief");
    assert_eq!(gemini.body["contents"][0]["role"], "user");
    assert_eq!(gemini.body["contents"][0]["parts"][0]["text"], "hello");

    // A blank key is no key, and the default model fills the path on its own.
    let keyless =
        ai::request(Format::Gemini, "https://generativelanguage.googleapis.com", "", 1.0, Some("  "), "s", "u")
            .expect("a request");
    assert_eq!(keyless.key_header, None);
    assert_eq!(keyless.body["model"], Value::Null, "the Gemini model stands in the path, not in the body");
    assert!(keyless.url.ends_with(&format!("/v1beta/models/{}:generateContent", Format::Gemini.default_model())));

    assert_eq!(ai::parse(Format::OpenAi, &json!({"choices": [{"message": {"content": "one"}}]})).unwrap(), "one");
    assert_eq!(ai::parse(Format::Ollama, &json!({"message": {"content": "two"}})).unwrap(), "two");
    assert_eq!(
        ai::parse(Format::Gemini, &json!({"candidates": [{"content": {"parts": [{"text": "three"}]}}]})).unwrap(),
        "three"
    );
    assert!(ai::parse(Format::OpenAi, &json!({"choices": []})).is_err());
    assert!(ai::parse(Format::Ollama, &json!({"message": {"content": "  "}})).is_err());
}

#[test]
fn a_credential_never_comes_back_in_an_address_or_in_a_message() {
    let request =
        ai::request(Format::Gemini, "https://example.com", "gemini-2.0-flash", 0.5, Some("sk-secret"), "s", "u")
            .expect("a request");
    assert_eq!(request.key_header, Some((ai::GEMINI_KEY, "sk-secret".to_owned())));
    assert!(!request.url.contains("sk-secret"), "the address would be logged: {}", request.url);
    assert_eq!(reqwest::Url::parse(&request.url).ok().and_then(|url| url.query().map(str::to_owned)), None);

    // Neither the settings nor an error message repeats what the user typed into them.
    for endpoint in [
        "https://user:secret@example.com/v1",
        "https://user@example.com/v1",
        "https://example.com/v1?key=secret",
        "https://example.com/v1#secret",
    ] {
        let error = ai::endpoint_url(endpoint).expect_err(endpoint);
        assert!(!error.contains("secret"), "{endpoint} repeats its credential: {error}");
    }
    assert!(ai::endpoint_url("https://user:secret@example.com/v1").unwrap_err().contains("user name"));
    assert!(ai::endpoint_url("https://example.com/v1?key=secret").unwrap_err().contains("query"));
}

#[test]
fn the_model_of_a_path_is_one_safe_name() {
    for bad in ["a/b", "../x", "..", ".", "gemini flash", "gemini?x=1", "gemini#f", "gemini\\x", "m\u{0}"] {
        assert!(
            ai::request(Format::Gemini, "https://example.com", bad, 0.5, None, "s", "u").is_err(),
            "{bad:?} must not reach the path"
        );
    }
    let request = ai::request(Format::Gemini, "https://example.com", " gemini-2.0-flash ", 0.5, None, "s", "u")
        .expect("a named model");
    assert!(request.url.ends_with("/v1beta/models/gemini-2.0-flash:generateContent"), "{}", request.url);
    // A tag after a colon is part of a model name, as in `llama3.1:8b`.
    assert_eq!(ai::model_segment("llama3.1:8b").ok(), Some("llama3.1:8b"));
    assert!(ai::model_segment(" ").is_err(), "a blank model is no path segment");
}

#[test]
fn a_credential_of_an_endpoint_keeps_the_case_of_its_path() {
    assert_eq!(ai::account("https://API.Example.com/Vault/"), "https://api.example.com/Vault");
    assert_eq!(ai::account("  https://api.example.com/v1  "), "https://api.example.com/v1");
    assert_eq!(ai::account("http://localhost:11434"), "http://localhost:11434");
    assert_eq!(
        ai::account("https://example.com:443/v1"),
        "https://example.com/v1",
        "the default port is no part of an account"
    );
    assert_ne!(
        ai::account("https://example.com/Notes"),
        ai::account("https://example.com/notes"),
        "a path is case sensitive, so two notes keep two credentials"
    );
    assert_eq!(ai::account("not a url/"), "not a url", "what cannot be parsed is kept as written");
}

#[test]
fn the_names_of_the_formats_are_forgiving_about_case_and_blanks() {
    assert_eq!(Format::of("openai"), Some(Format::OpenAi));
    assert_eq!(Format::of(" Ollama "), Some(Format::Ollama));
    assert_eq!(Format::of("GEMINI"), Some(Format::Gemini));
    assert_eq!(Format::of("claude"), None);
    assert_eq!(Format::of(""), None);
    for name in ai::FORMATS {
        assert!(Format::of(name).is_some(), "{name}");
    }
}

#[test]
fn every_action_of_the_menu_has_its_own_id_and_its_own_instruction() {
    let mut ids = BTreeSet::new();
    for action in ai::ACTIONS.iter() {
        assert!(ids.insert(action.id()), "{} is asked twice", action.name);
        assert!(!action.title.trim().is_empty(), "{} has no title", action.name);
        assert!(!action.hint.trim().is_empty(), "{} has no instruction", action.name);
        assert_eq!(ai::instruction(action.name), action.hint);
        assert_eq!(ai::action(action.name).map(|found| found.name), Some(action.name));
        assert_eq!(ai::action_of_id(&action.id()).map(|found| found.name), Some(action.name));
    }
    assert_eq!(ids.len(), 19, "the menu of the editing toolbar doc asks for nineteen actions");
    assert_eq!(ai::instruction("not an action"), "Rewrite the selection.", "an unknown action keeps a usable default");
    assert!(ai::action_of_id("editor:toggle-bold").is_none());
    let menu = ai::menu();
    assert_eq!(menu.title(), "AI tools");
    let items = menu.menu.expect("the actions are the submenu");
    assert_eq!(items.len(), ai::ACTIONS.len());
    assert_eq!(items.first().map(|button| button.id.as_str()), Some("ai:improve"));
}

#[test]
fn the_menu_is_a_submenu_of_the_right_click_menu() {
    let menu = ai::menu();
    let items = menu.menu.expect("a submenu");
    let ids: Vec<&str> = items.iter().map(|button| button.id.as_str()).collect();
    for wanted in ["ai:improve", "ai:correct", "ai:translate-fr", "ai:to-table", "ai:custom"] {
        assert!(ids.contains(&wanted), "{wanted} is missing from {ids:?}");
    }
}

#[test]
fn the_selection_keeps_the_digest_of_the_note_it_came_from() {
    let note = "before\nSELECTED\nafter";
    let at = note.find("SELECTED").expect("the word");
    let snapshot = Snapshot::capture(&path("a.md"), note, at..at + "SELECTED".len()).expect("a selection");
    assert_eq!(snapshot.selected, "SELECTED");
    assert_eq!(snapshot.path.as_str(), "a.md");
    assert!(snapshot.context.contains("before"), "{}", snapshot.context);
    assert!(snapshot.context.contains("after"), "{}", snapshot.context);
    assert!(!snapshot.stale(note));

    // A change of the same length still counts as a change.
    assert!(snapshot.stale("before\nDIFFERENT\nafter"));
    assert!(snapshot.stale("before\nSELECTED\nafter\nmore"));
    assert!(snapshot.stale(""));

    assert!(Snapshot::capture(&path("a.md"), note, 0..0).is_none(), "nothing is selected");
    assert!(Snapshot::capture(&path("a.md"), "a  b", 1..3).is_none(), "blanks are no selection");
    assert!(Snapshot::capture(&path("a.md"), note, 7..999).is_none(), "the range is past the note");
}

#[test]
fn a_fenced_answer_loses_its_fence_and_its_blanks() {
    assert_eq!(ai::clean("  hello\n"), "hello");
    assert_eq!(ai::clean("```markdown\n# Title\n```"), "# Title");
    assert_eq!(ai::clean("```\nplain\n```\n"), "plain");
    assert_eq!(ai::clean("no fence at all"), "no fence at all");
}

#[test]
fn the_placeholders_of_a_template_are_filled_from_the_selection() {
    assert_eq!(ai::fill("{{selection}} in {{note}}", "a line", "a.md"), "a line in a.md");
    assert_eq!(ai::fill("no placeholders", "a line", "a.md"), "no placeholders");
    assert_eq!(ai::fill("{{selection}} twice {{selection}}", "s", "a.md"), "s twice s");
}

#[test]
fn a_template_names_the_file_of_the_note() {
    assert_eq!(
        ai::fill_on("{{title}} of {{note}} on {{date}}", "a line", "folder/a note.md", "2026-01-30"),
        "a note of folder/a note.md on 2026-01-30"
    );
    // The title is the last folder of the path, without a Markdown extension.
    assert_eq!(ai::fill_on("{{title}}", "s", "b.markdown", "d"), "b");
    assert_eq!(ai::fill_on("{{title}}", "s", "b.MD", "d"), "b");
    assert_eq!(ai::fill_on("{{title}}", "s", "plain", "d"), "plain");
    assert_eq!(ai::fill_on("{{title}}", "s", "", "d"), "");
    // Blanks inside the braces are not part of the name.
    assert_eq!(ai::fill_on("{{ selection }}/{{ date }}", "s", "a.md", "2026-01-30"), "s/2026-01-30");
}

#[test]
fn the_date_is_the_local_iso_day_and_a_test_names_its_own() {
    let today = ai::today();
    assert_eq!(ai::fill("on {{date}}", "s", "a.md"), format!("on {today}"));
    let parts: Vec<&str> = today.split('-').collect();
    assert_eq!(parts.iter().map(|part| part.len()).collect::<Vec<_>>(), [4usize, 2, 2], "{today} is not YYYY-MM-DD");
    assert!(parts.iter().all(|part| part.chars().all(|c| c.is_ascii_digit())), "{today}");
    // fill_on is the injection point: the answer does not depend on the day it runs.
    assert_eq!(ai::fill_on("on {{date}}", "s", "a.md", "2026-01-30"), "on 2026-01-30");
}

#[test]
fn a_placeholder_the_selection_brings_is_not_filled_again() {
    // One pass: the values go in as text, whatever placeholders they carry.
    let selection = "{{date}} and {{title}} and {{note}}";
    assert_eq!(ai::fill_on("<{{selection}}>", selection, "a.md", "2026-01-30"), format!("<{selection}>"));
    assert_eq!(ai::fill_on("{{selection}}{{selection}}", "{{note}}", "a.md", "d"), "{{note}}{{note}}");
    assert_eq!(ai::fill_on("{{note}}", "s", "a {{selection}}.md", "d"), "a {{selection}}.md");
}

#[test]
fn a_placeholder_of_another_tool_keeps_its_text() {
    for template in ["{{broken}}", "{{date:YYYY}}", "{{date:YYYY-MM-DD}}", "{{title:upper}}", "{{note", "{{}}"] {
        assert_eq!(ai::fill_on(template, "s", "a.md", "2026-01-30"), template);
    }
    assert_eq!(ai::fill_on("a {{broken}} {{selection}} b", "s", "a.md", "d"), "a {{broken}} s b");
    assert_eq!(ai::fill_on("x }} y { z", "s", "a.md", "d"), "x }} y { z");
}

#[test]
fn the_kept_prompts_come_back_newest_first_without_repeats() {
    let mut list = Vec::new();
    ai::remember(&mut list, "  first  ");
    ai::remember(&mut list, "second");
    assert_eq!(list, ["second", "first"]);
    ai::remember(&mut list, "first");
    assert_eq!(list, ["first", "second"], "a prompt that comes back is not kept twice");
    ai::remember(&mut list, "   ");
    assert_eq!(list.len(), 2, "a blank prompt is not kept");
    for index in 0..20 {
        ai::remember(&mut list, &format!("prompt {index}"));
    }
    assert_eq!(list.len(), crate::workspace::toolbar::RECENT);
    assert_eq!(list.first().map(String::as_str), Some("prompt 19"));
}

#[test]
fn the_request_carries_the_instruction_the_note_and_its_properties() {
    let note = "---\nstatus: draft\n---\nHello world";
    let at = note.find("world").expect("the word");
    let snapshot = Snapshot::capture(&path("a.md"), note, at..at + "world".len()).expect("a selection");
    let properties = ai::properties(note);
    assert!(properties.iter().any(|(key, value)| key == "status" && value == "draft"), "{properties:?}");
    let ask = ai::Ask { instruction: " Shorten ".to_owned(), note: "a.md".to_owned(), properties, snapshot };
    let user = ask.user();
    assert!(user.starts_with("Instruction: Shorten"), "{user}");
    assert!(user.contains("The note is a.md"), "{user}");
    assert!(user.contains("status: draft"), "{user}");
    assert!(user.contains("The note around the selection:"), "{user}");
    assert!(user.contains("The selection:\nworld"), "{user}");
}

#[test]
fn the_assistant_starts_off_and_the_default_configuration_is_valid() {
    let assistant = Ai::default();
    assert!(!assistant.enabled, "the assistant is opt in");
    assert!(!assistant.consent, "nothing is sent before the user agrees");
    assert!(!assistant.on());
    assert!(assistant.selection_menu, "the AI tools of the right click menu start on");
    assert!((assistant.temperature - 0.2).abs() < f32::EPSILON);
    assert!(!assistant.templates.is_empty(), "a new assistant has prompts to start from");

    let config = Config::default();
    assert!(config.valid(), "the default configuration of the toolbar must be usable");
    assert_eq!(Config::parse(json!(config)), Some(config.clone()), "the settings keep the assistant whole");

    let saved = serde_json::to_value(&config).expect("the settings of the toolbar");
    let written = saved["ai"].as_object().expect("the assistant is an object");
    let mut keys: Vec<&str> = written.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "consent",
            "enabled",
            "endpoint",
            "format",
            "inline_after_pause",
            "model",
            "recent",
            "selection_menu",
            "temperature",
            "templates"
        ],
        "no field of the settings may hold the key of the service"
    );
}

#[test]
fn an_unusable_setting_of_the_assistant_is_refused() {
    let broken: [fn(&mut Ai); 8] = [
        |ai| ai.format = "Claude".to_owned(),
        |ai| ai.format = String::new(),
        |ai| ai.temperature = 3.0,
        |ai| ai.temperature = -1.0,
        |ai| ai.endpoint = "ftp://example.com".to_owned(),
        |ai| ai.endpoint = "https://user:secret@example.com/v1".to_owned(),
        |ai| ai.endpoint = "https://example.com/?key=secret".to_owned(),
        |ai| ai.templates.push(Template::new("", "anything")),
    ];
    for (index, break_it) in broken.into_iter().enumerate() {
        let mut config = Config::default();
        break_it(&mut config.ai);
        assert!(!config.valid(), "setting {index} must be refused");
        assert!(Config::parse(json!(config)).is_none(), "setting {index} must not be loaded from the file");
    }
}

#[test]
fn an_old_settings_file_without_the_assistant_still_loads() {
    // The field is `#[serde(default)]`, so the file of an older Olivine has no `ai` member.
    let mut saved = serde_json::to_value(Config::default()).expect("the settings of the toolbar");
    if let Some(object) = saved.as_object_mut() {
        object.remove("ai");
    }
    let loaded = Config::parse(saved).expect("an old file still loads");
    assert!(!loaded.ai.enabled);
    assert!(loaded.valid());
}

#[test]
fn the_surrounding_text_does_not_repeat_excluded_properties() {
    let source = "\u{feff}---\r\nprivate: hidden\r\n---\r\nbefore chosen after";
    let at = source.find("chosen").unwrap();
    let snapshot = Snapshot::capture(&olivin_core::VaultPath::new("note.md").unwrap(), source, at..at + 6).unwrap();
    assert_eq!(snapshot.context, "before chosen after");
}
