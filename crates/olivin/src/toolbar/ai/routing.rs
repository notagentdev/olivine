//! Optional routing between a fast model and a reasoning model.
//!
//! This module only decides which configured model name belongs to a task. It
//! does not change the service, endpoint, credentials, or request contents.

use serde::{Deserialize, Serialize};

/// The kind of work for which a model is chosen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Task {
    /// A completion or a direct rewrite of the user's text.
    Completion,
    /// A request that needs reasoning or a structured result.
    Reasoning,
}

/// The user's optional choice of models for the two kinds of work.
///
/// Both models are optional. An absent or blank choice keeps the configured
/// model for that kind of work, so adding this preference to old settings does
/// not change their behaviour.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preference {
    /// The model used for completion and rewrite tasks.
    pub fast_model: Option<String>,
    /// The model used for reasoning and structured tasks.
    pub reasoning_model: Option<String>,
}

impl Preference {
    /// The model for `task`, falling back to `configured_model` when the user
    /// did not choose one for that kind of work.
    pub fn model_for<'a>(&'a self, task: Task, configured_model: &'a str) -> &'a str {
        let chosen = match task {
            Task::Completion => self.fast_model.as_deref(),
            Task::Reasoning => self.reasoning_model.as_deref(),
        };
        chosen.map(str::trim).filter(|model| !model.is_empty()).unwrap_or(configured_model)
    }

    /// The kind of work performed by an actual AI command id.
    ///
    /// The ids are the ones shipped by `toolbar::ai`. Unknown ids are not
    /// guessed into a route; the caller can choose a task explicitly instead.
    pub fn task_for_command(command_id: &str) -> Option<Task> {
        match command_id.strip_prefix("ai:")? {
            "explain" | "summarise" | "to-list" | "to-table" => Some(Task::Reasoning),
            "improve" | "correct" | "shorten" | "expand" | "simplify" | "professional" | "casual" | "translate-en"
            | "translate-zh" | "translate-ja" | "translate-de" | "translate-fr" | "translate-es" | "continue" => {
                Some(Task::Completion)
            }
            _ => None,
        }
    }

    /// The model for an actual AI command id, falling back to the configured
    /// model when the command is not one of the shipped AI actions.
    pub fn model_for_command<'a>(&'a self, command_id: &str, configured_model: &'a str) -> &'a str {
        Self::task_for_command(command_id).map_or(configured_model, |task| self.model_for(task, configured_model))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_commands_use_the_matching_kind_of_model() {
        let preference = Preference {
            fast_model: Some("fast-model".to_owned()),
            reasoning_model: Some("reasoning-model".to_owned()),
        };

        assert_eq!(Preference::task_for_command("ai:improve"), Some(Task::Completion));
        assert_eq!(Preference::task_for_command("ai:translate-fr"), Some(Task::Completion));
        assert_eq!(Preference::task_for_command("ai:explain"), Some(Task::Reasoning));
        assert_eq!(Preference::task_for_command("ai:summarise"), Some(Task::Reasoning));
        assert_eq!(Preference::task_for_command("ai:to-list"), Some(Task::Reasoning));
        assert_eq!(Preference::task_for_command("ai:to-table"), Some(Task::Reasoning));
        assert_eq!(preference.model_for_command("ai:improve", "old-model"), "fast-model");
        assert_eq!(preference.model_for_command("ai:explain", "old-model"), "reasoning-model");
    }

    #[test]
    fn unknown_commands_keep_the_configured_model() {
        let preference = Preference {
            fast_model: Some("fast-model".to_owned()),
            reasoning_model: Some("reasoning-model".to_owned()),
        };

        assert_eq!(Preference::task_for_command("ai:not-a-command"), None);
        assert_eq!(Preference::task_for_command("ai:custom"), None);
        assert_eq!(Preference::task_for_command("editor:toggle-bold"), None);
        assert_eq!(preference.model_for_command("ai:not-a-command", "old-model"), "old-model");
        assert_eq!(preference.model_for_command("editor:toggle-bold", "old-model"), "old-model");
    }

    #[test]
    fn blank_choices_keep_the_configured_model() {
        let preference = Preference { fast_model: Some("  ".to_owned()), reasoning_model: Some(String::new()) };

        assert_eq!(preference.model_for(Task::Completion, "old-model"), "old-model");
        assert_eq!(preference.model_for(Task::Reasoning, "old-model"), "old-model");
    }

    #[test]
    fn absent_choices_keep_the_configured_model() {
        let preference = Preference::default();

        assert_eq!(preference.model_for(Task::Completion, "old-model"), "old-model");
        assert_eq!(preference.model_for(Task::Reasoning, "old-model"), "old-model");
    }

    #[test]
    fn old_settings_without_routing_still_deserialize() {
        let preference: Preference = serde_json::from_str("{}").unwrap();

        assert_eq!(preference, Preference::default());
        assert_eq!(preference.model_for(Task::Completion, "old-model"), "old-model");
        assert_eq!(preference.model_for(Task::Reasoning, "old-model"), "old-model");
    }

    #[test]
    fn routing_preferences_contain_only_model_names() {
        let preference = Preference {
            fast_model: Some("fast-model".to_owned()),
            reasoning_model: Some("reasoning-model".to_owned()),
        };
        let value = serde_json::to_value(preference).unwrap();
        let object = value.as_object().unwrap();

        assert_eq!(object.len(), 2);
        assert_eq!(object["fast_model"], "fast-model");
        assert_eq!(object["reasoning_model"], "reasoning-model");
        for forbidden in ["endpoint", "key", "api_key", "token", "secret", "credential"] {
            assert!(!object.contains_key(forbidden), "routing unexpectedly contains {forbidden}");
        }
    }

    #[test]
    fn routing_rejects_service_and_credential_fields() {
        for field in ["endpoint", "key", "api_key", "token", "secret", "credential"] {
            let value = serde_json::json!({ field: "value" });
            assert!(serde_json::from_value::<Preference>(value).is_err(), "{field}");
        }
    }

    #[test]
    fn a_manual_task_choice_uses_its_model() {
        let preference = Preference {
            fast_model: Some("fast-model".to_owned()),
            reasoning_model: Some("reasoning-model".to_owned()),
        };

        assert_eq!(preference.model_for(Task::Completion, "old-model"), "fast-model");
        assert_eq!(preference.model_for(Task::Reasoning, "old-model"), "reasoning-model");
    }
}
