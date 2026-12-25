//! The page around a widget and the scripts that go into it.

use serde::Serialize;
use serde_json::Value;

use crate::{Look, Reply};

/// What the app says to the shell of a widget.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Post {
    /// Runs this document from the start.
    Open {
        html: String,
    },
    Look {
        look: Look,
    },
    State {
        value: Value,
    },
    /// The change or the send `id` is done, or refused with a sentence.
    Settled {
        id: u64,
        error: Option<String>,
    },
    /// The answer to `Message::Fetch`, or a sentence why there is none.
    Fetched {
        id: u64,
        reply: Option<Reply>,
        error: Option<String>,
    },
    /// Runs the body of an async function in the widget; `Message::Answer` answers.
    Run {
        id: u64,
        code: String,
    },
    /// Where the whole widget lies in relation to the part of it that is seen.
    Place {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
}

/// The page every widget runs in; the same for all of them. It loads nothing: the bridge and the shell's own script are
/// in it.
pub fn shell() -> &'static str {
    concat!(
        include_str!("shell.html"),
        include_str!("bridge.js"),
        "</script>\n<script>\n",
        include_str!("shell.js"),
        "</script>\n</body>\n</html>\n"
    )
}

/// The script that hands `post` to the shell. No text in it can end a script or a line.
pub fn script(post: &Post) -> String {
    let mut json = String::new();
    for c in serde_json::to_string(post).unwrap_or_default().chars() {
        match c {
            '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => json.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => json.push(c),
        }
    }
    format!("window.olivineShell({json});")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn look() -> Look {
        Look { dark: true, text_muted: "#999".into(), font: "Inter".into(), ..Look::default() }
    }

    #[test]
    fn hostile_text_stays_inside_the_script() {
        let html = "<!doctype html></script><script>alert(1)</script>\u{2028}\u{2029}&";
        for post in [Post::Open { html: html.into() }, Post::State { value: json!({"a": html}) }] {
            let script = script(&post);
            assert!(!script.contains('<') && !script.contains('>') && !script.contains('&'), "{script}");
            assert!(!script.contains('\u{2028}') && !script.contains('\u{2029}'));
            let json = script.strip_prefix("window.olivineShell(").and_then(|rest| rest.strip_suffix(");")).unwrap();
            assert_eq!(serde_json::from_str::<Value>(json).unwrap(), serde_json::to_value(&post).unwrap());
        }
    }

    #[test]
    fn every_post_in_json() {
        let cases = [
            (Post::Open { html: "x".into() }, json!({"kind": "open", "html": "x"})),
            (
                Post::Look { look: look() },
                json!({"kind": "look", "look": {"dark": true, "background": "", "surface": "", "control": "",
                    "border": "", "text": "", "text_muted": "#999", "accent": "", "error": "", "font": "Inter"}}),
            ),
            (Post::State { value: json!({"n": 1}) }, json!({"kind": "state", "value": {"n": 1}})),
            (Post::Settled { id: 3, error: None }, json!({"kind": "settled", "id": 3, "error": null})),
            (Post::Settled { id: 4, error: Some("No".into()) }, json!({"kind": "settled", "id": 4, "error": "No"})),
            (
                Post::Fetched {
                    id: 6,
                    reply: Some(Reply {
                        url: "https://a.b/".into(),
                        status: 200,
                        headers: vec![("x".into(), "y".into())],
                        body: "AQI=".into(),
                    }),
                    error: None,
                },
                json!({"kind": "fetched", "id": 6, "error": null,
                    "reply": {"url": "https://a.b/", "status": 200, "headers": [["x", "y"]], "body": "AQI="}}),
            ),
            (
                Post::Fetched { id: 7, reply: None, error: Some("No".into()) },
                json!({"kind": "fetched", "id": 7, "reply": null, "error": "No"}),
            ),
            (Post::Run { id: 5, code: "return 1".into() }, json!({"kind": "run", "id": 5, "code": "return 1"})),
            (
                Post::Place { x: 0.0, y: -20.0, width: 150.0, height: 70.0 },
                json!({"kind": "place", "x": 0.0, "y": -20.0, "width": 150.0, "height": 70.0}),
            ),
        ];
        for (post, expected) in cases {
            assert_eq!(serde_json::to_value(&post).unwrap(), expected);
        }
    }

    #[test]
    fn the_shell_holds_the_bridge_and_loads_nothing() {
        let shell = shell();
        assert!(shell.starts_with("<!doctype html>"));
        assert!(shell.contains("default-src 'none'") && shell.contains("sandbox"));
        assert!(shell.contains("olivineShell") && shell.contains("Object.defineProperty(window, \"olivine\""));
        assert_eq!(shell.matches("</script>").count(), 2, "the bridge and the shell's script end once each");
        assert!(!shell.contains("://"), "no address of the network");
    }
}
