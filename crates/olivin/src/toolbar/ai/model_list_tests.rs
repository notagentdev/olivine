use super::*;
use serde_json::json;

#[test]
fn rejects_malformed_empty_and_traversing_model_names() {
    let reply = json!({
        "data": [
            {"id": ""},
            {"id": "   "},
            {"id": "model//variant"},
            {"id": "model/ /variant"},
            {"id": "model/"},
            {"id": "../escape"},
            {"id": "model/../escape"},
            {"id": "model/./variant"},
            {"id": "model name"},
            {"id": "good-model"}
        ]
    });

    assert_eq!(model_names(super::super::Format::OpenAi, &reply).unwrap(), ["good-model"]);
}

#[test]
fn keeps_slashes_in_openai_compatible_and_ollama_model_ids() {
    let openai = json!({"data": [{"id": "organization/model"}, {"id": "vendor/model:tag"}]});
    assert_eq!(model_names(super::super::Format::OpenAi, &openai).unwrap(), ["organization/model", "vendor/model:tag"]);

    let ollama = json!({"models": [{"name": "library/model"}, {"name": "library/model:latest"}]});
    assert_eq!(model_names(super::super::Format::Ollama, &ollama).unwrap(), ["library/model", "library/model:latest"]);
}

#[test]
fn keeps_only_gemini_models_with_the_generate_content_method() {
    let reply = json!({
        "models": [
            {
                "name": "models/generative-model",
                "supportedGenerationMethods": ["generateContent"]
            },
            {
                "name": "models/embedding-model",
                "supportedGenerationMethods": ["embedContent"]
            },
            {"name": "models/methodless-model"}
        ]
    });

    assert_eq!(model_names(super::super::Format::Gemini, &reply).unwrap(), ["generative-model"]);
}

#[test]
fn does_not_expose_the_server_error_message() {
    let reply = json!({
        "error": {
            "message": "credential secret must not reach the UI",
            "code": 401
        }
    });

    let error = model_names(super::super::Format::OpenAi, &reply).unwrap_err();
    assert_eq!(error, "The service rejected the model request");
    assert!(!error.contains("secret"));
}
