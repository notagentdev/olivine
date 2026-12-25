//! Widgets without a window: which files they are, their state, and the talk between a widget's page and the app.
//! Contract: `docs/contracts.md`, "Stage 22".

mod shell;

use olivin_core::VaultPath;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use shell::{Post, script, shell};

pub const EXTENSION: &str = "widget";
/// The folder a new widget goes into.
pub const FOLDER: &str = "Widgets";
/// The state of a widget that is not opened with a name.
pub const DEFAULT_STATE: &str = "default";
/// The largest file of a widget that is run, in bytes.
pub const HTML_MAX: usize = 2 * 1024 * 1024;
/// The largest state file, in bytes.
pub const STATE_MAX: usize = 1024 * 1024;
/// The largest value of `olivine.send`, in bytes of JSON.
pub const SEND_MAX: usize = 64 * 1024;
/// The largest body of an answer to `fetch`, in bytes.
pub const FETCH_MAX: usize = 10 * 1024 * 1024;
/// The longest line of an error, in characters.
pub const ERROR_MAX: usize = 2000;
/// The longest title of an alert, in characters.
pub const ALERT_TITLE_MAX: usize = 100;
/// The longest text of an alert, in characters.
pub const ALERT_TEXT_MAX: usize = 300;
/// The longest key of an alert, in characters.
pub const ALERT_KEY_MAX: usize = 100;
/// How to write a widget, for the agents.
pub const GUIDE: &str = include_str!("guide.md");

pub fn is_widget(path: &VaultPath) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
}

/// `Widgets/Trip.widget` → `Widgets/Trip.widget.json`; `None` for any other file.
pub fn state_path(widget: &VaultPath) -> Option<VaultPath> {
    if is_widget(widget) { VaultPath::new(&format!("{}.json", widget.as_str())) } else { None }
}

/// The widget a state file belongs to.
pub fn widget_of_state(path: &VaultPath) -> Option<VaultPath> {
    VaultPath::new(path.as_str().strip_suffix(".json")?).filter(is_widget)
}

/// One step of a change: `path` leads from the state's object to a member. JSON: `{"set": ["a", "b"], "to": 1}` or
/// `{"delete": ["a"]}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Op {
    Set { set: Vec<String>, to: Value },
    Delete { delete: Vec<String> },
}

/// All states of one widget, by name: the content of its state file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct States(Map<String, Value>);

impl States {
    /// An empty text is no state yet. `Err` with one sentence: no JSON object of objects.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.trim().is_empty() {
            return Ok(Self::default());
        }
        let map: Map<String, Value> =
            serde_json::from_str(text).map_err(|error| format!("The saved data is not a JSON object: {error}"))?;
        match map.iter().find(|(_, state)| !state.is_object()) {
            Some((name, _)) => Err(format!("The saved data {name:?} is not a JSON object")),
            None => Ok(Self(map)),
        }
    }

    pub fn to_text(&self) -> String {
        format!("{:#}\n", Value::Object(self.0.clone()))
    }

    /// The object `name`, `{}` when it was never changed.
    pub fn get(&self, name: &str) -> Value {
        self.0.get(name).cloned().unwrap_or_else(|| Value::Object(Map::new()))
    }

    /// Applies all of `ops` to the state `name`, or none. An object on the way that is missing is made.
    pub fn change(&mut self, name: &str, ops: &[Op]) -> Result<(), String> {
        let mut state = self.get(name);
        for op in ops {
            let done = match op {
                Op::Set { set, to } => apply(&mut state, set, Some(to)),
                Op::Delete { delete } => apply(&mut state, delete, None),
            };
            done.ok_or("The change does not fit the saved data")?;
        }
        let mut next = self.clone();
        next.0.insert(name.to_owned(), state);
        if next.to_text().len() > STATE_MAX {
            return Err("The saved data of the widget would be larger than 1 MB".to_owned());
        }
        *self = next;
        Ok(())
    }

    pub fn clear(&mut self, name: &str) {
        self.0.shift_remove(name);
    }
}

/// `None`: the path is empty or leads through something that is no object.
fn apply(state: &mut Value, path: &[String], to: Option<&Value>) -> Option<()> {
    let (last, way) = path.split_last()?;
    let mut at = state.as_object_mut()?;
    for key in way {
        if to.is_none() && !at.contains_key(key) {
            return Some(());
        }
        at = at.entry(key.clone()).or_insert_with(|| Value::Object(Map::new())).as_object_mut()?;
    }
    match to {
        Some(value) => {
            at.insert(last.clone(), value.clone());
        }
        None => {
            at.shift_remove(last);
        }
    }
    Some(())
}

/// What a widget's page says to the app. All of it is untrusted.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Message {
    /// The shell listens.
    Ready,
    Change {
        id: u64,
        ops: Vec<Op>,
    },
    /// `olivine.send`: the value as JSON.
    Send {
        id: u64,
        value: Value,
    },
    /// A line of what went wrong.
    Error {
        text: String,
    },
    /// The height of the content.
    Height {
        height: f32,
    },
    /// The wheel over a page that cannot scroll that way itself.
    Wheel {
        dx: f32,
        dy: f32,
    },
    /// `fetch` of the page: the app does it, when the user allowed this widget the internet.
    Fetch {
        id: u64,
        request: Request,
    },
    /// `olivine.alert`: something the user wants to know now.
    Alert {
        id: u64,
        alert: Alert,
    },
    /// `olivine.background`: the widget wants to run on while no place shows it, or no longer.
    Background {
        id: u64,
        on: bool,
    },
    /// The answer to `Post::Run`.
    Answer {
        id: u64,
        value: Option<Value>,
        error: Option<String>,
    },
}

/// An alert of a widget. `message` cuts the texts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    #[serde(default)]
    pub title: Option<String>,
    pub text: String,
    /// A new alert with the key of an older one takes its place; without a key the text is the key.
    #[serde(default)]
    pub key: Option<String>,
}

/// A request of a widget. A body is base64.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Request {
    pub url: String,
    pub method: String,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub body: Option<String>,
}

/// The answer to a request, any status. The body is base64.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reply {
    /// The address after redirects.
    pub url: String,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// The message in `text`; `None` for anything else or anything too large.
pub fn message(text: &str) -> Option<Message> {
    if text.len() > STATE_MAX + SEND_MAX {
        return None;
    }
    match serde_json::from_str(text).ok()? {
        Message::Send { value, .. } if value.to_string().len() > SEND_MAX => None,
        Message::Wheel { dx, dy } if !dx.is_finite() || !dy.is_finite() => None,
        Message::Error { text } => Some(Message::Error { text: text.chars().take(ERROR_MAX).collect() }),
        Message::Alert { alert, .. } if alert.text.trim().is_empty() => None,
        Message::Alert { id, alert } => {
            let cut = |text: String, max: usize| text.chars().take(max).collect::<String>();
            let alert = Alert {
                title: alert.title.map(|title| cut(title, ALERT_TITLE_MAX)),
                text: cut(alert.text, ALERT_TEXT_MAX),
                key: alert.key.map(|key| cut(key, ALERT_KEY_MAX)),
            };
            Some(Message::Alert { id, alert })
        }
        message => Some(message),
    }
}

/// The colours a widget gets, each as CSS, and the family name of the font of the interface, empty for the system's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Look {
    pub dark: bool,
    pub background: String,
    pub surface: String,
    pub control: String,
    pub border: String,
    pub text: String,
    pub text_muted: String,
    pub accent: String,
    pub error: String,
    pub font: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn path(text: &str) -> VaultPath {
        VaultPath::new(text).unwrap()
    }

    #[test]
    fn a_widget_and_its_state_file_know_each_other() {
        let widget = path("Widgets/Trip.widget");
        let state = state_path(&widget).unwrap();
        assert_eq!(state, path("Widgets/Trip.widget.json"));
        assert_eq!(widget_of_state(&state), Some(widget));
        assert_eq!(state_path(&path("a.md")), None);
        assert_eq!(widget_of_state(&path("a.json")), None);
    }

    #[test]
    fn a_change_is_applied_whole_or_not_at_all() {
        let mut states = States::parse("").unwrap();
        let ops: Vec<Op> =
            serde_json::from_value(json!([{"set": ["done", "a"], "to": true}, {"set": ["n"], "to": 1}])).unwrap();
        states.change("default", &ops).unwrap();
        assert_eq!(states.get("default"), json!({"done": {"a": true}, "n": 1}));
        assert_eq!(states.get("Trip"), json!({}));
        let bad: Vec<Op> =
            serde_json::from_value(json!([{"delete": ["done", "a"]}, {"set": ["n", "x"], "to": 1}])).unwrap();
        assert!(states.change("default", &bad).is_err());
        assert_eq!(states.get("default"), json!({"done": {"a": true}, "n": 1}));
        states.change("default", &[Op::Delete { delete: vec!["gone".into(), "x".into()] }]).unwrap();
        assert_eq!(States::parse(&states.to_text()).unwrap(), states);
        states.clear("default");
        assert_eq!(states.get("default"), json!({}));
    }

    #[test]
    fn a_state_file_that_is_no_object_of_objects_is_refused() {
        assert!(States::parse("[1]").is_err());
        assert!(States::parse(r#"{"default": 1}"#).is_err());
    }

    #[test]
    fn a_state_past_the_limit_is_refused_and_changes_nothing() {
        let mut states = States::default();
        let op = Op::Set { set: vec!["a".into()], to: Value::String("x".repeat(STATE_MAX)) };
        assert!(states.change("default", &[op]).is_err());
        assert_eq!(states, States::default());
    }

    #[test]
    fn a_fetch_is_read_with_or_without_a_body_and_dropped_when_a_member_is_missing() {
        let with = r#"{"kind":"fetch","id":1,"request":{"url":"https://a.b/","method":"POST","headers":[["a","b"]],"body":"AQI="}}"#;
        let request = Request {
            url: "https://a.b/".into(),
            method: "POST".into(),
            headers: vec![("a".into(), "b".into())],
            body: Some("AQI=".into()),
        };
        assert_eq!(message(with), Some(Message::Fetch { id: 1, request }));
        let without = r#"{"kind":"fetch","id":2,"request":{"url":"https://a.b/","method":"GET"}}"#;
        let request = Request { url: "https://a.b/".into(), method: "GET".into(), headers: vec![], body: None };
        assert_eq!(message(without), Some(Message::Fetch { id: 2, request: request.clone() }));
        let null =
            r#"{"kind":"fetch","id":3,"request":{"url":"https://a.b/","method":"GET","headers":[],"body":null}}"#;
        assert_eq!(message(null), Some(Message::Fetch { id: 3, request }));
        for text in [
            r#"{"kind":"fetch","id":4,"request":{"method":"GET"}}"#,
            r#"{"kind":"fetch","id":5,"request":{"url":"https://a.b/"}}"#,
            r#"{"kind":"fetch","request":{"url":"https://a.b/","method":"GET"}}"#,
            r#"{"kind":"fetch","id":6}"#,
        ] {
            assert_eq!(message(text), None, "{text}");
        }
    }

    #[test]
    fn an_alert_and_a_background_request_are_read_and_the_texts_cut() {
        let alert = r#"{"kind":"alert","id":1,"alert":{"title":"T","text":"Above","key":"k"}}"#;
        let expected = Alert { title: Some("T".into()), text: "Above".into(), key: Some("k".into()) };
        assert_eq!(message(alert), Some(Message::Alert { id: 1, alert: expected }));
        let bare = r#"{"kind":"alert","id":2,"alert":{"text":"Above"}}"#;
        let expected = Alert { title: None, text: "Above".into(), key: None };
        assert_eq!(message(bare), Some(Message::Alert { id: 2, alert: expected }));
        let long = format!(
            r#"{{"kind":"alert","id":3,"alert":{{"title":"{}","text":"{}","key":"{}"}}}}"#,
            "é".repeat(500),
            "é".repeat(500),
            "é".repeat(500)
        );
        let expected = Alert {
            title: Some("é".repeat(ALERT_TITLE_MAX)),
            text: "é".repeat(ALERT_TEXT_MAX),
            key: Some("é".repeat(ALERT_KEY_MAX)),
        };
        assert_eq!(message(&long), Some(Message::Alert { id: 3, alert: expected }));
        for text in [
            r#"{"kind":"alert","id":4,"alert":{"text":""}}"#,
            r#"{"kind":"alert","id":5,"alert":{"text":"  "}}"#,
            r#"{"kind":"alert","id":6,"alert":{"title":"T"}}"#,
            r#"{"kind":"alert","id":7}"#,
        ] {
            assert_eq!(message(text), None, "{text}");
        }
        assert_eq!(message(r#"{"kind":"background","id":8,"on":true}"#), Some(Message::Background { id: 8, on: true }));
        assert_eq!(
            message(r#"{"kind":"background","id":9,"on":false}"#),
            Some(Message::Background { id: 9, on: false })
        );
        assert_eq!(message(r#"{"kind":"background","id":10}"#), None);
    }

    #[test]
    fn messages_are_read_and_anything_else_is_dropped() {
        assert_eq!(message(r#"{"kind":"ready"}"#), Some(Message::Ready));
        assert!(matches!(
            message(r#"{"kind":"change","id":1,"ops":[{"delete":["a"]}]}"#),
            Some(Message::Change { id: 1, .. })
        ));
        assert_eq!(message(r#"{"kind":"other"}"#), None);
        assert_eq!(message("x"), None);
        assert_eq!(message(r#"{"kind":"wheel","dx":0,"dy":1e300}"#), None);
        let long = format!(r#"{{"kind":"error","text":"{}"}}"#, "x".repeat(5000));
        assert_eq!(message(&long), Some(Message::Error { text: "x".repeat(ERROR_MAX) }));
    }
}
