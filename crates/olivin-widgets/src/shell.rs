//! The page around a widget and the scripts that go into it.

use serde::Serialize;
use serde_json::Value;

use crate::Look;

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

/// The page every widget runs in; the same for all of them.
pub fn shell() -> &'static str {
    "<!doctype html>"
}

/// The script that hands `post` to the shell.
pub fn script(post: &Post) -> String {
    serde_json::to_string(post).unwrap_or_default()
}
