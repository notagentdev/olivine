//! The groups of the graph: a search term and a colour, kept with the vault.
//!
//! A missing or broken file means no groups, and a colour name no version of the
//! app knows means the first hue. Contract: `docs/contracts.md`.

use std::io;
use std::path::{Path, PathBuf};

use olivin_ui::Hue;

/// A group of graph nodes, picked by a search term and drawn in a colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphGroup {
    pub query: String,
    pub hue: Hue,
}

/// Where a vault keeps its graph groups.
pub(crate) fn path(root: &Path) -> PathBuf {
    root.join(".olivin").join("graph.json")
}

/// The groups in `file`; a missing or broken file has none.
pub(crate) fn load_from(file: &Path) -> Vec<GraphGroup> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    let Some(groups) = json.get("groups").and_then(serde_json::Value::as_array) else { return Vec::new() };
    groups.iter().filter_map(read_group).collect()
}

/// One group of the file; a row without a term is skipped.
fn read_group(json: &serde_json::Value) -> Option<GraphGroup> {
    let query = json.get("query").and_then(serde_json::Value::as_str)?.to_owned();
    let hue = json.get("color").and_then(serde_json::Value::as_str).and_then(Hue::from_name);
    Some(GraphGroup { query, hue: hue.unwrap_or_else(first_hue) })
}

/// The colour of a group whose colour the file does not name.
pub(crate) fn first_hue() -> Hue {
    Hue::ALL.first().copied().unwrap_or(Hue::Red)
}

/// Writes the groups to `file`, creating the folder around it when it is not there.
pub(crate) fn save_to(file: &Path, groups: &[GraphGroup]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let groups: Vec<serde_json::Value> =
        groups.iter().map(|group| serde_json::json!({ "query": group.query, "color": group.hue.as_str() })).collect();
    let json = serde_json::json!({ "groups": groups });
    let text =
        serde_json::to_string_pretty(&json).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    std::fs::write(file, format!("{text}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let file = path(dir.path());
        (dir, file)
    }

    /// A groups file the test writes itself, folder and all.
    fn written(file: &Path, text: &str) {
        std::fs::create_dir_all(file.parent().expect("the file's folder")).expect("the groups folder");
        std::fs::write(file, text).expect("the file is written");
    }

    #[test]
    fn the_groups_round_trip() {
        let (_dir, file) = temporary();
        let groups = [
            GraphGroup { query: "path:Projects".to_owned(), hue: Hue::Blue },
            GraphGroup { query: "tag:idea".to_owned(), hue: Hue::Pink },
        ];
        save_to(&file, &groups).expect("the groups are written");
        assert_eq!(load_from(&file), groups);
    }

    #[test]
    fn a_missing_folder_is_created_on_save() {
        let (dir, file) = temporary();
        assert!(!dir.path().join(".olivin").exists());
        save_to(&file, &[GraphGroup { query: "a".to_owned(), hue: Hue::Green }]).expect("the groups are written");
        assert_eq!(load_from(&file), [GraphGroup { query: "a".to_owned(), hue: Hue::Green }]);
    }

    #[test]
    fn a_broken_or_missing_file_has_no_groups() {
        let (_dir, file) = temporary();
        assert!(load_from(&file).is_empty(), "missing");
        written(&file, "{ not json");
        assert!(load_from(&file).is_empty(), "broken");
        written(&file, "{\"groups\": 3}");
        assert!(load_from(&file).is_empty(), "not a list");
    }

    #[test]
    fn an_unknown_colour_is_the_first_hue() {
        let (_dir, file) = temporary();
        written(&file, "{\"groups\": [{\"query\": \"a\", \"color\": \"sepia\"}, {\"query\": \"b\"}]}");
        assert_eq!(
            load_from(&file),
            [
                GraphGroup { query: "a".to_owned(), hue: Hue::ALL[0] },
                GraphGroup { query: "b".to_owned(), hue: Hue::ALL[0] }
            ]
        );
    }

    #[test]
    fn a_file_with_an_empty_list_has_no_groups() {
        let (_dir, file) = temporary();
        written(&file, "{\"groups\": []}");
        assert!(load_from(&file).is_empty());
    }
}
