//! Bases: the `.base` file, its expression language and the evaluation of a view.
//! No gpui. Contract: `docs/contracts.md`, "Stage 6: Bases and the web viewer".

pub mod expr;
pub mod filter;
pub mod map;
pub mod model;
pub mod query;

use olivin_core::VaultPath;
use olivin_markdown::PropertyValue;
use olivin_vault::Moment;

/// One file of the vault as a base sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct FileRecord {
    pub path: VaultPath,
    pub size: u64,
    /// Local time.
    pub created: Option<Moment>,
    pub modified: Option<Moment>,
    /// The front matter of a note in file order; empty for every other file.
    pub properties: Vec<(String, PropertyValue)>,
    /// Tags of the text and of the front matter, without `#`.
    pub tags: Vec<String>,
    /// Every link of the note, embeds included, in source order.
    pub links: Vec<LinkRef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkRef {
    /// The target as written, without heading and alias.
    pub target: String,
    pub display: Option<String>,
    /// The file the link resolves to, if there is one.
    pub path: Option<VaultPath>,
    pub embed: bool,
}

/// What the vault answers while an expression runs.
pub trait Files {
    fn all(&self) -> &[FileRecord];
    fn get(&self, path: &VaultPath) -> Option<&FileRecord>;
    /// A link target as written, seen from `from`.
    fn resolve(&self, target: &str, from: &VaultPath) -> Option<VaultPath>;
    fn backlinks(&self, path: &VaultPath) -> Vec<VaultPath>;
}
