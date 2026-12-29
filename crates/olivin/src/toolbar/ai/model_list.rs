//! Pure helpers for discovering the models offered by an AI service.

use serde_json::Value;

/// The largest number of model names returned to the settings UI.
const MAX_MODELS: usize = 100;

/// The URL that lists the models of a service.
pub(crate) fn list_url(format: super::Format, endpoint: &str) -> Result<String, String> {
    let base = super::endpoint_url(endpoint)?.as_str().trim_end_matches('/').to_owned();
    let path = match format {
        super::Format::OpenAi => "/models",
        super::Format::Ollama => "/api/tags",
        super::Format::Gemini => "/v1beta/models",
    };
    Ok(format!("{base}{path}"))
}

/// The model names in a discovery reply, without duplicates.
pub(crate) fn model_names(format: super::Format, reply: &Value) -> Result<Vec<String>, String> {
    if reply.get("error").is_some_and(|error| !error.is_null()) {
        return Err("The service rejected the model request".to_owned());
    }

    let records = match format {
        super::Format::OpenAi => reply.get("data"),
        super::Format::Ollama | super::Format::Gemini => reply.get("models"),
    }
    .and_then(Value::as_array)
    .ok_or_else(|| "The service returned an invalid model list".to_owned())?;

    let mut names = Vec::new();
    for record in records {
        let field = if format == super::Format::OpenAi { "id" } else { "name" };
        let Some(name) = record.get(field).and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        let name = match format {
            super::Format::Gemini => name.strip_prefix("models/").unwrap_or(name),
            _ => name,
        };
        if name != name.trim() || !super::valid_model_name(format, name) {
            continue;
        }
        if format == super::Format::Gemini
            && !record
                .get("supportedGenerationMethods")
                .and_then(Value::as_array)
                .is_some_and(|methods| methods.iter().any(|method| method.as_str() == Some("generateContent")))
        {
            continue;
        }
        if !names.iter().any(|existing| existing == name) {
            names.push(name.to_owned());
            if names.len() == MAX_MODELS {
                break;
            }
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lists_models_at_the_route_of_each_service() {
        assert_eq!(
            list_url(super::super::Format::OpenAi, "https://example.com/v1/").unwrap(),
            "https://example.com/v1/models"
        );
        assert_eq!(
            list_url(super::super::Format::Ollama, "http://localhost:11434").unwrap(),
            "http://localhost:11434/api/tags"
        );
        assert_eq!(
            list_url(super::super::Format::Gemini, "https://generativelanguage.googleapis.com").unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/models"
        );
    }

    #[test]
    fn refuses_an_invalid_endpoint() {
        assert!(list_url(super::super::Format::OpenAi, "not a URL").is_err());
        assert!(list_url(super::super::Format::OpenAi, "http://192.168.0.20:11434").is_err());
    }

    #[test]
    fn reads_openai_and_ollama_model_names() {
        let openai =
            json!({"data": [{"id": "gpt-4o"}, {"id": "gpt-4o"}, {"id": "gpt-4o-mini"}, {"id": "org/local-model"}]});
        assert_eq!(
            model_names(super::super::Format::OpenAi, &openai).unwrap(),
            ["gpt-4o", "gpt-4o-mini", "org/local-model"]
        );

        let ollama = json!({"models": [{"name": "llama3.1"}, {"name": "llama3.1:latest"}]});
        assert_eq!(model_names(super::super::Format::Ollama, &ollama).unwrap(), ["llama3.1", "llama3.1:latest"]);
    }

    #[test]
    fn discovered_names_are_normalized_and_accepted_by_the_provider() {
        use super::super::{Format, request};

        let cases = [
            (
                Format::OpenAi,
                json!({"data": [{"id": " org/model "}, {"id": "org/model"}, {"id": "org/ model"}]}),
                "org/model",
            ),
            (
                Format::Ollama,
                json!({"models": [{"name": " local:latest "}, {"name": "local:latest"}, {"name": "org/ model"}]}),
                "local:latest",
            ),
            (
                Format::Gemini,
                json!({"models": [
                    {"name": " models/gemini-1 ", "supportedGenerationMethods": ["generateContent"]},
                    {"name": "gemini-1", "supportedGenerationMethods": ["generateContent"]},
                    {"name": "models/ gemini-2", "supportedGenerationMethods": ["generateContent"]},
                    {"name": "models/embeddings", "supportedGenerationMethods": ["embedContent"]}
                ]}),
                "gemini-1",
            ),
        ];
        for (format, reply, expected) in cases {
            let names = model_names(format, &reply).unwrap();
            assert_eq!(names, [expected]);
            let request =
                request(format, "https://example.com", &names[0], 0.5, Some("fake-key"), "system", "user").unwrap();
            if format == Format::Gemini {
                assert!(request.url.ends_with("/v1beta/models/gemini-1:generateContent"));
                assert_eq!(request.key_header.as_ref().map(|(_, key)| key.as_str()), Some("fake-key"));
                assert!(!request.url.contains("fake-key"));
            } else {
                assert_eq!(request.body["model"], expected);
            }
        }
    }

    #[test]
    fn reads_only_gemini_models_that_generate_content() {
        let reply = json!({
            "models": [
                {"name": "models/gemini-2.0-flash", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-embedding-001", "supportedGenerationMethods": ["embedContent"]},
                {"name": "models/gemini-1.5-pro", "supportedGenerationMethods": ["generateContent"]}
            ]
        });
        assert_eq!(model_names(super::super::Format::Gemini, &reply).unwrap(), ["gemini-2.0-flash", "gemini-1.5-pro"]);
    }

    #[test]
    fn accepts_provider_specific_model_characters() {
        let openai = json!({"data": [{"id": "org/model+variant"}]});
        let ollama = json!({"models": [{"name": "namespace/model@variant"}]});
        assert_eq!(model_names(super::super::Format::OpenAi, &openai).unwrap(), ["org/model+variant"]);
        assert_eq!(model_names(super::super::Format::Ollama, &ollama).unwrap(), ["namespace/model@variant"]);
    }

    #[test]
    fn ignores_malformed_and_empty_records() {
        let reply = json!({
            "data": [
                {"id": ""},
                {"id": "../name"},
                {"id": 42},
                {},
                {"id": "good-model"}
            ]
        });
        assert_eq!(model_names(super::super::Format::OpenAi, &reply).unwrap(), ["good-model"]);
    }

    #[test]
    fn rejects_an_invalid_or_failed_reply() {
        assert!(model_names(super::super::Format::OpenAi, &json!({})).is_err());
        assert!(model_names(super::super::Format::Ollama, &json!({"models": {}})).is_err());
        assert_eq!(
            model_names(super::super::Format::Gemini, &json!({"error": {"message": "Denied"}})).unwrap_err(),
            "The service rejected the model request"
        );
    }

    #[test]
    fn bounds_the_number_of_models() {
        let records: Vec<_> = (0..150).map(|index| json!({"id": format!("model-{index}")})).collect();
        let reply = json!({"data": records});
        let names = model_names(super::super::Format::OpenAi, &reply).unwrap();
        assert_eq!(names.len(), MAX_MODELS);
        assert_eq!(names.first().map(String::as_str), Some("model-0"));
    }
}

#[cfg(test)]
#[path = "model_list_tests.rs"]
mod model_list_tests;
