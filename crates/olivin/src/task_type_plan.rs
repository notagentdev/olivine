//! Create the collection and its task type only after an explicit preview.
use olivin_core::VaultPath;
use olivin_tasks::mdbase;
use olivin_vault::Vault;

use super::{task_type_config, task_type_create, task_type_document, task_type_fields::Fields, task_type_path};

const MINIMAL: &str = "spec_version: \"0.3.0\"\n";

pub(super) struct Generation {
    config: Option<String>,
    path: VaultPath,
    document: String,
}

impl Generation {
    pub(super) fn prepare(vault: &Vault, fields: Fields) -> Result<(Vec<String>, Option<Self>), String> {
        let config = task_type_config::read(vault)?;
        let path = task_type_path::type_folder(config.as_deref())?.join("task.md").ok_or("Invalid task type path")?;
        let document = task_type_document::document(
            &fields.id,
            &fields.status_key,
            &fields.statuses,
            &fields.priority_key,
            &fields.priorities,
        )?;
        let missing = task_type_create::needed(vault, &path, &document)?;
        let mut lines = vec![
            if config.is_none() {
                "Create mdbase.yaml for mdbase 0.3.0.".to_owned()
            } else {
                "Keep the existing mdbase.yaml.".to_owned()
            },
            if missing { format!("Create {path}.") } else { format!("{path} already matches.") },
            "Existing notes and type files will stay unchanged.".to_owned(),
        ];
        lines.extend(document.lines().map(str::to_owned));
        let plan = (missing || config.is_none()).then_some(Self { config, path, document });
        Ok((lines, plan))
    }

    pub(super) fn apply(self, vault: &Vault) -> Result<(), String> {
        if self.config != task_type_config::read(vault)? {
            return Err("The collection settings changed. Open the preview again.".into());
        }
        // Keep a new collection inactive until its type exists. If creation stops
        // between the two files, an identical type can be reused on the next try.
        task_type_create::create(vault, &self.path, &self.document)?;
        if self.config.is_none() {
            let config = VaultPath::new(mdbase::CONFIG).ok_or("Invalid collection file name")?;
            vault
                .create_new(&config, MINIMAL)
                .map_err(|error| format!("{} is present. Could not create mdbase.yaml. {error}", self.path))?;
        }
        Ok(())
    }
}
