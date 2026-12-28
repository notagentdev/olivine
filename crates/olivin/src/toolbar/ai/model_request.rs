//! The list of models a service offers, asked for explicitly.
//!
//! This is the only request of the toolbar that runs before a model is chosen,
//! so it carries the settings of the endpoint and nothing else: no note, no
//! prompt, no file. The addresses and the reading of the replies belong to
//! [`super::model_list`]; this module adds the network itself: the stored key of
//! that endpoint, a client that follows no redirect, a short wait and a reply
//! that cannot grow without bound.

use std::time::Duration;

use serde_json::Value;

/// How long a discovery waits for a service that lists its models.
const WAIT: Duration = Duration::from_secs(20);
/// How much of an answer is read, in bytes. A list of model names is small;
/// a service that sends more is not answering this question.
const LIMIT: usize = 1024 * 1024;

/// The models `format` offers at `endpoint`, read from the endpoint's own key.
pub(crate) async fn discover(format: super::Format, endpoint: String) -> Result<Vec<String>, String> {
    // The address is checked before the credential store is opened: a typo must
    // not read as a missing key, and the key of one service never leaves for
    // another.
    let url = super::model_list::list_url(format, &endpoint)?;
    let key = if format == super::Format::Ollama { None } else { super::read_key(&endpoint) };
    let client = reqwest::Client::builder()
        // A redirect would carry the key to an address the user never named.
        .redirect_policy(reqwest::redirect::Policy::none())
        .timeout(WAIT)
        .build()
        .map_err(|error| format!("The service could not be prepared: {}", error.without_url()))?;
    let mut request = client.get(&url).header(reqwest::header::ACCEPT, "application/json");
    if let Some((name, value)) = credential(format, key.as_deref()) {
        request = request.header(name, value);
    }
    let mut response =
        request.send().await.map_err(|error| format!("The service could not be reached: {}", error.without_url()))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("The service answered {status}"));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) =
        response.chunk().await.map_err(|error| format!("The answer could not be read: {}", error.without_url()))?
    {
        room(bytes.len(), chunk.len())?;
        bytes.extend_from_slice(&chunk);
    }
    reply(format, &bytes)
}

/// The header and value that carry `key` to `format`, if it takes one.
///
/// OpenAI reads `Authorization: Bearer …`, Gemini its own header, and a local
/// Ollama server none: sending a key there would only leave it in a log.
fn credential(format: super::Format, key: Option<&str>) -> Option<(&'static str, String)> {
    let key = key?.trim();
    if key.is_empty() {
        return None;
    }
    Some(match format {
        super::Format::OpenAi => ("authorization", format!("Bearer {key}")),
        super::Format::Ollama => return None,
        super::Format::Gemini => (super::GEMINI_KEY, key.to_owned()),
    })
}

/// Nothing more is read once the answer has grown past [`LIMIT`].
fn room(read: usize, more: usize) -> Result<(), String> {
    if read.saturating_add(more) > LIMIT {
        Err("The answer of the service is too large to be a list of models".to_owned())
    } else {
        Ok(())
    }
}

/// The models named in the answer of `format`, or the reason it is not one.
///
/// The key of the service is not printed: an error message says what went
/// wrong, never what was sent.
fn reply(format: super::Format, body: &[u8]) -> Result<Vec<String>, String> {
    let body = std::str::from_utf8(body).map_err(|_| "The service answered with text that is not UTF-8".to_owned())?;
    let value: Value = serde_json::from_str(body).map_err(|_| "The service returned invalid JSON".to_owned())?;
    super::model_list::model_names(format, &value)
}

#[cfg(test)]
mod tests {
    use super::super::{Format, GEMINI_KEY};
    use super::*;

    #[test]
    fn a_key_goes_in_the_header_its_service_reads() {
        assert_eq!(
            credential(Format::OpenAi, Some("sk-fake-123")),
            Some(("authorization", "Bearer sk-fake-123".to_owned()))
        );
        assert_eq!(credential(Format::Gemini, Some("AIza-fake-456")), Some((GEMINI_KEY, "AIza-fake-456".to_owned())));
        // A local server is not asked for a key, and a key it never sees cannot leak.
        assert_eq!(credential(Format::Ollama, Some("sk-fake-123")), None);
        assert_eq!(credential(Format::OpenAi, Some("   ")), None);
        assert_eq!(credential(Format::Gemini, None), None);
        // The stored key may end in blanks the user never meant to type.
        assert_eq!(
            credential(Format::Gemini, Some(" AIza-fake-456\n")),
            Some((GEMINI_KEY, "AIza-fake-456".to_owned()))
        );
    }

    #[test]
    fn a_reply_that_is_not_json_is_refused() {
        let error = reply(Format::OpenAi, b"<html>Not found</html>").err().unwrap_or_default();
        assert_eq!(error, "The service returned invalid JSON");
        let error = reply(Format::Ollama, br#"{"models": [{"name":"#).err().unwrap_or_default();
        assert_eq!(error, "The service returned invalid JSON");
    }

    #[test]
    fn a_reply_that_is_not_text_is_refused() {
        let error = reply(Format::Gemini, &[0xff, 0xfe]).err().unwrap_or_default();
        assert_eq!(error, "The service answered with text that is not UTF-8");
    }

    #[test]
    fn the_models_of_a_reply_are_named() {
        let openai = br#"{"data": [{"id": "gpt-4o-mini"}, {"id": "gpt-4.1"}]}"#;
        let names = reply(Format::OpenAi, openai).unwrap_or_default();
        assert!(names.iter().any(|name| name == "gpt-4o-mini"), "{names:?}");
        let ollama = br#"{"models": [{"name": "llama3.1:latest"}]}"#;
        let names = reply(Format::Ollama, ollama).unwrap_or_default();
        assert!(names.iter().any(|name| name == "llama3.1:latest"), "{names:?}");
    }

    #[test]
    fn an_answer_above_the_limit_is_refused() {
        assert!(room(LIMIT - 1, 1).is_ok());
        assert!(room(0, LIMIT).is_ok());
        assert!(room(LIMIT, 1).is_err());
    }
}
