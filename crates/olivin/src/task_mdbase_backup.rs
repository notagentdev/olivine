//! The copies a metadata upgrade keeps before it rewrites anything (X02): the plan the model crate made, checked
//! against the files the user chose and the paths the upgrade declares. Behaviour: `docs/features/tasks.md`, X02.
//!
//! No disk, no clock, no vault: the caller hands in the plan together with what it found at every path the plan
//! names, and gets the same steps back in the order they may be performed, or the reason they may not be. Nothing
//! here reads or writes a file, and nothing here builds text for a copy: a copy is a byte copy of a file, so a
//! custom Base or any other file a newer TaskNotes wrote keeps every byte it had.
//!
//! The host performs the set with three calls of [`olivin_vault::Vault`], which provide everything this module
//! requires, so no step waits on a guarantee the project does not have:
//!
//! - [`olivin_vault::Vault::read_bytes`] reads the exact bytes of a [`Task::Copy`] source;
//! - [`olivin_vault::Vault::create_new_bytes`] writes a copy into a file that is not there yet, creates the
//!   folders the path needs, refuses a path that already exists and refuses a path that leaves the vault through
//!   a symlink, so a kept copy is never overwritten;
//! - [`olivin_vault::Vault::replace`] rewrites a [`Task::Rewrite`] only while the file still holds the text the
//!   plan was made from, so a note the user edited between the preview and the upgrade is not overwritten and
//!   [`olivin_vault::VaultError::Changed`] says which one.
//!
//! The rules this module enforces are the rules of an upgrade: every copy comes before every rewrite, every
//! source is a file the user chose (a custom Base, a note, a template or a setting) or a metadata document the
//! plan rewrites, every destination is the copy of its own source under the upgrade's own stamp or a document the
//! plan was made from, no path is a symlink or lies under one, no copy lands on a file that is already there, and
//! no two steps name the same file, not even in another letter case, since a vault may live on a file system that
//! ignores case.

use olivin_core::VaultPath;
use olivin_tasks::mdbase;

/// Everything the caller knows about one planned upgrade, all borrowed.
pub(crate) struct Request<'a> {
    /// The plan the model crate made from the user's choices; the host performs it as it is.
    pub(crate) plan: &'a mdbase::Plan,
    /// The generated metadata the plan was made from, with the text each rewrite is checked against.
    pub(crate) documents: &'a [mdbase::Document],
    /// The custom Bases the user chose to keep (X02); they are only ever copied.
    pub(crate) bases: &'a [VaultPath],
    /// The notes, templates and settings the user chose to keep (X02); they are only ever copied.
    pub(crate) backups: &'a [VaultPath],
    /// The folder of this upgrade inside the copies folder, from the caller's clock.
    pub(crate) stamp: &'a str,
    /// What the caller found at every path the plan names, and at nothing else.
    pub(crate) seen: &'a [Seen],
    /// Every file and folder the caller found to be a symlink.
    pub(crate) links: &'a [VaultPath],
}

/// What the caller found at one path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seen {
    pub(crate) path: VaultPath,
    pub(crate) kind: Kind,
}

/// The kinds of path an upgrade cares about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Nothing is there, so a copy may be written.
    Missing,
    /// A plain file, so it may be read or rewritten.
    File,
    /// A folder, which is neither read as one file nor rewritten.
    Folder,
}

/// Why the set may not be performed. The host shows this and writes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    /// The plan has no step: every document already carries the current version.
    NothingToDo,
    /// The stamp cannot name a folder of the copies.
    InvalidStamp(String),
    /// The caller looked at nothing at a path the plan names.
    Unseen(VaultPath),
    /// A path is a symlink or lies inside one, so it may leave the vault.
    Symlink(VaultPath),
    /// A file to copy or to rewrite is not a plain file.
    NotAFile(VaultPath),
    /// A copy would land on a file that is already there.
    Overwrite(VaultPath),
    /// A step names a file the user did not choose and the plan does not rewrite.
    Undeclared(VaultPath),
    /// A copy does not go to the copy of its source under this upgrade's stamp.
    WrongDestination(VaultPath),
    /// A copy comes after a rewrite, so a file would change before its copy is kept.
    CopyAfterRewrite(VaultPath),
    /// A file would be rewritten although no copy of it is kept.
    NotCopied(VaultPath),
    /// A custom Base would be rewritten: a Base is only ever copied.
    RewriteOfBase(VaultPath),
    /// Two steps name one and the same file, ignoring differences in case or Unicode normalization.
    Alias(VaultPath),
}

impl Problem {
    /// One line for the status bar.
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::NothingToDo => "TaskNotes: the generated metadata is already current".into(),
            Self::InvalidStamp(stamp) => format!("TaskNotes: {stamp} cannot name a folder of the copies"),
            Self::Unseen(path) => format!("TaskNotes: {path} was not looked at"),
            Self::Symlink(path) => format!("TaskNotes: {path} is a symlink"),
            Self::NotAFile(path) => format!("TaskNotes: {path} is not a file"),
            Self::Overwrite(path) => format!("TaskNotes: the copy of {path} is already there"),
            Self::Undeclared(path) => format!("TaskNotes: {path} is not one of the chosen files"),
            Self::WrongDestination(path) => format!("TaskNotes: {path} is not where this upgrade keeps its copies"),
            Self::CopyAfterRewrite(path) => format!("TaskNotes: {path} would be copied after a file was rewritten"),
            Self::NotCopied(path) => format!("TaskNotes: {path} would be rewritten without a copy kept first"),
            Self::RewriteOfBase(path) => format!("TaskNotes: {path} is a custom Base, it is only copied"),
            Self::Alias(path) => format!("TaskNotes: {path} is named twice"),
        }
    }
}

/// One step of the validated set, in the order the host performs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Task {
    /// Copy the bytes of `from` into `to`: `Vault::read_bytes` then `Vault::create_new_bytes`. No text is made,
    /// the bytes of the source are the bytes of the copy.
    Copy { from: VaultPath, to: VaultPath },
    /// Rewrite `to` with `text` only while it still holds `expected`: `Vault::replace(&to, &expected, &text)`.
    Rewrite { to: VaultPath, expected: String, text: String },
}

/// The validated steps of one upgrade, every copy before every rewrite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Prepared {
    stamp: String,
    tasks: Vec<Task>,
}

impl Prepared {
    /// The folder of this upgrade inside the copies folder.
    pub(crate) fn stamp(&self) -> &str {
        &self.stamp
    }

    /// Every step, in the order the host performs it.
    pub(crate) fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    /// Where the copies go, `.tasknotes/migrations/<stamp>`.
    pub(crate) fn folder(&self) -> String {
        format!("{}/{}", mdbase::BACKUPS, self.stamp)
    }

    /// One line for the status bar: how much is kept and how much is rewritten.
    pub(crate) fn summary(&self) -> String {
        let copies = self.tasks.iter().filter(|task| matches!(task, Task::Copy { .. })).count();
        let rewrites = self.tasks.len() - copies;
        format!(
            "TaskNotes: copy {} into {}, then rewrite {}",
            count(copies, "file"),
            self.folder(),
            count(rewrites, "metadata file"),
        )
    }
}

/// `1 file` and `2 files`, `1 metadata file` and `2 metadata files`.
fn count(number: usize, what: &str) -> String {
    match number {
        1 => format!("1 {what}"),
        other => format!("{other} {what}s"),
    }
}

/// The copies this upgrade keeps, or why they may not be kept.
pub(crate) fn prepare(request: &Request<'_>) -> Result<Prepared, Problem> {
    if request.stamp.is_empty() || request.stamp.starts_with('.') || request.stamp.contains(['/', '\\']) {
        return Err(Problem::InvalidStamp(request.stamp.to_owned()));
    }
    let mut copies: Vec<(VaultPath, VaultPath)> = Vec::new();
    let mut rewrites: Vec<(VaultPath, String)> = Vec::new();
    let mut rewriting = false;
    for step in &request.plan.steps {
        match step {
            mdbase::Step::Copy { from, to } => {
                if rewriting {
                    return Err(Problem::CopyAfterRewrite(from.clone()));
                }
                copies.push((from.clone(), to.clone()));
            }
            mdbase::Step::Write { to, text } => {
                rewriting = true;
                rewrites.push((to.clone(), text.clone()));
            }
        }
    }
    if copies.is_empty() && rewrites.is_empty() {
        return Err(Problem::NothingToDo);
    }
    for (from, to) in &copies {
        look(request, from)?;
        look(request, to)?;
    }
    for (to, _) in &rewrites {
        look(request, to)?;
    }
    for path in copies.iter().flat_map(|(from, to)| [from, to]).chain(rewrites.iter().map(|(to, _)| to)) {
        if let Some(link) = request.links.iter().find(|link| under(path, link)) {
            return Err(Problem::Symlink(link.clone()));
        }
    }
    let mut destinations = std::collections::BTreeSet::new();
    for (from, to) in &copies {
        if kind(request, from)? != Kind::File {
            return Err(Problem::NotAFile(from.clone()));
        }
        let chosen = request.bases.contains(from)
            || request.backups.contains(from)
            || rewrites.iter().any(|(path, _)| path == from);
        if !chosen {
            return Err(Problem::Undeclared(from.clone()));
        }
        if mdbase::backup_path(from, request.stamp).as_ref() != Some(to) {
            return Err(Problem::WrongDestination(to.clone()));
        }
        if kind(request, to)? != Kind::Missing {
            return Err(Problem::Overwrite(to.clone()));
        }
        if !destinations.insert(name_key(to.as_str())) {
            return Err(Problem::Alias(to.clone()));
        }
    }
    for path in request.bases.iter().chain(request.backups.iter()) {
        if !copies.iter().any(|(from, _)| from == path) {
            return Err(Problem::NotCopied(path.clone()));
        }
    }
    let mut tasks: Vec<Task> = copies.into_iter().map(|(from, to)| Task::Copy { from, to }).collect();
    for (to, text) in rewrites {
        let document = request
            .documents
            .iter()
            .find(|document| document.path == to)
            .ok_or_else(|| Problem::Undeclared(to.clone()))?;
        if kind(request, &to)? != Kind::File {
            return Err(Problem::NotAFile(to.clone()));
        }
        if !tasks.iter().any(|task| matches!(task, Task::Copy { from, .. } if *from == to)) {
            return Err(Problem::NotCopied(to.clone()));
        }
        if request.bases.contains(&to) {
            return Err(Problem::RewriteOfBase(to.clone()));
        }
        if !destinations.insert(name_key(to.as_str())) {
            return Err(Problem::Alias(to.clone()));
        }
        tasks.push(Task::Rewrite { to, expected: document.text.clone(), text });
    }
    Ok(Prepared { stamp: request.stamp.to_owned(), tasks })
}

/// The kind of `path` as the caller found it, or [`Problem::Unseen`] when the caller did not look.
fn kind(request: &Request<'_>, path: &VaultPath) -> Result<Kind, Problem> {
    request
        .seen
        .iter()
        .find(|seen| seen.path == *path)
        .map(|seen| seen.kind)
        .ok_or_else(|| Problem::Unseen(path.clone()))
}

/// [`kind`], as a check that only asks whether the caller looked at all.
fn look(request: &Request<'_>, path: &VaultPath) -> Result<(), Problem> {
    kind(request, path).map(|_| ())
}

/// `path` is `folder` or lies inside it.
fn under(path: &VaultPath, folder: &VaultPath) -> bool {
    path.as_str() == folder.as_str()
        || path.as_str().strip_prefix(folder.as_str()).is_some_and(|rest| rest.starts_with('/'))
}

/// Compare names conservatively across vaults that sync between file systems.
/// Only the lookup key changes. Reads and copies keep the original spelling.
pub(super) fn name_key(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    name.nfc().flat_map(char::to_lowercase).nfc().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAMP: &str = "2026-12-13T101500";

    fn path(text: &str) -> VaultPath {
        VaultPath::new(text).unwrap()
    }

    fn kept(relative: &str) -> VaultPath {
        path(&format!("{}/{STAMP}/{relative}", mdbase::BACKUPS))
    }

    fn documents() -> Vec<mdbase::Document> {
        vec![mdbase::Document { path: path("mdbase.yaml"), text: "version: 0.2\nname: vault\n".into() }]
    }

    fn plan(bases: &[&str], backups: &[&str]) -> mdbase::Plan {
        let upgrade = mdbase::Upgrade {
            documents: documents(),
            bases: bases.iter().copied().map(path).collect(),
            backups: backups.iter().copied().map(path).collect(),
            stamp: STAMP.into(),
            changes: Vec::new(),
        };
        mdbase::upgrade(&upgrade, &mdbase::Keys::default()).unwrap()
    }

    fn seen(entries: &[(VaultPath, Kind)]) -> Vec<Seen> {
        entries.iter().map(|(path, kind)| Seen { path: path.clone(), kind: *kind }).collect()
    }

    fn written(plan: &mdbase::Plan) -> String {
        plan.steps
            .iter()
            .find_map(|step| match step {
                mdbase::Step::Write { text, .. } => Some(text.clone()),
                mdbase::Step::Copy { .. } => None,
            })
            .unwrap()
    }

    /// One upgrade of the usual shape: a custom Base, a note the user keeps and the settings of the collection.
    struct Case {
        plan: mdbase::Plan,
        documents: Vec<mdbase::Document>,
        bases: Vec<VaultPath>,
        backups: Vec<VaultPath>,
        stamp: &'static str,
        seen: Vec<Seen>,
        links: Vec<VaultPath>,
    }

    impl Case {
        fn new() -> Self {
            Self {
                plan: plan(&["Bases/Custom.base"], &["Notes/Note.md"]),
                documents: documents(),
                bases: vec![path("Bases/Custom.base")],
                backups: vec![path("Notes/Note.md")],
                stamp: STAMP,
                seen: seen(&[
                    (path("Bases/Custom.base"), Kind::File),
                    (path("Notes/Note.md"), Kind::File),
                    (path("mdbase.yaml"), Kind::File),
                    (kept("Bases/Custom.base"), Kind::Missing),
                    (kept("Notes/Note.md"), Kind::Missing),
                    (kept("mdbase.yaml"), Kind::Missing),
                ]),
                links: Vec::new(),
            }
        }

        fn prepare(&self) -> Result<Prepared, Problem> {
            prepare(&Request {
                plan: &self.plan,
                documents: &self.documents,
                bases: &self.bases,
                backups: &self.backups,
                stamp: self.stamp,
                seen: &self.seen,
                links: &self.links,
            })
        }

        fn found(&mut self, text: &str, kind: Kind) {
            let target = path(text);
            if let Some(entry) = self.seen.iter_mut().find(|entry| entry.path == target) {
                entry.kind = kind;
            }
        }

        fn forget(&mut self, text: &str) {
            let target = path(text);
            self.seen.retain(|entry| entry.path != target);
        }

        fn also_found(&mut self, text: &str, kind: Kind) {
            self.seen.push(Seen { path: path(text), kind });
        }
    }

    #[test]
    fn a_plan_of_one_upgrade_becomes_copies_then_rewrites() {
        let case = Case::new();
        let prepared = case.prepare().unwrap();
        assert_eq!(prepared.stamp(), STAMP);
        assert_eq!(
            prepared.tasks().to_vec(),
            vec![
                Task::Copy { from: path("Bases/Custom.base"), to: kept("Bases/Custom.base") },
                Task::Copy { from: path("Notes/Note.md"), to: kept("Notes/Note.md") },
                Task::Copy { from: path("mdbase.yaml"), to: kept("mdbase.yaml") },
                Task::Rewrite {
                    to: path("mdbase.yaml"),
                    expected: "version: 0.2\nname: vault\n".into(),
                    text: written(&case.plan),
                },
            ]
        );
        assert_eq!(
            prepared.summary(),
            "TaskNotes: copy 3 files into .tasknotes/migrations/2026-12-13T101500, then rewrite 1 metadata file"
        );
    }

    #[test]
    fn a_rewrite_expects_the_document_and_writes_the_plan() {
        let case = Case::new();
        let prepared = case.prepare().unwrap();
        let rewritten = prepared.tasks().iter().find_map(|task| match task {
            Task::Rewrite { to, expected, text } if *to == path("mdbase.yaml") => Some((expected, text)),
            _ => None,
        });
        let Some((expected, text)) = rewritten else { panic!("the plan rewrites the settings") };
        assert_eq!(expected.as_str(), "version: 0.2\nname: vault\n");
        assert_ne!(text, expected);
        assert_eq!(mdbase::version(text, &mdbase::Keys::default()).as_deref(), Some(mdbase::CURRENT));
    }

    #[test]
    fn a_copy_that_goes_elsewhere_is_refused() {
        let mut case = Case::new();
        let elsewhere = path(".tasknotes/migrations/other/Bases/Custom.base");
        if let Some(mdbase::Step::Copy { to, .. }) = case.plan.steps.first_mut() {
            *to = elsewhere.clone();
        }
        case.also_found(elsewhere.as_str(), Kind::Missing);
        assert_eq!(case.prepare().err(), Some(Problem::WrongDestination(elsewhere)));
    }

    #[test]
    fn a_copy_after_a_rewrite_is_refused() {
        let mut case = Case::new();
        case.plan.steps.swap(0, 3);
        assert_eq!(case.prepare().err(), Some(Problem::CopyAfterRewrite(path("Notes/Note.md"))));
    }

    #[test]
    fn a_rewrite_without_a_copy_is_refused() {
        let mut case = Case::new();
        case.plan
            .steps
            .retain(|step| !matches!(step, mdbase::Step::Copy { from, .. } if from.as_str() == "mdbase.yaml"));
        assert_eq!(case.prepare().err(), Some(Problem::NotCopied(path("mdbase.yaml"))));
    }

    #[test]
    fn a_copy_that_is_already_there_is_never_overwritten() {
        let mut case = Case::new();
        case.found(kept("Notes/Note.md").as_str(), Kind::File);
        assert_eq!(case.prepare().err(), Some(Problem::Overwrite(kept("Notes/Note.md"))));
    }

    #[test]
    fn a_source_that_is_not_a_file_is_refused() {
        let mut case = Case::new();
        case.found("Bases/Custom.base", Kind::Folder);
        assert_eq!(case.prepare().err(), Some(Problem::NotAFile(path("Bases/Custom.base"))));
        case.found("Bases/Custom.base", Kind::Missing);
        assert_eq!(case.prepare().err(), Some(Problem::NotAFile(path("Bases/Custom.base"))));
    }

    #[test]
    fn a_path_the_caller_did_not_look_at_is_refused() {
        let mut case = Case::new();
        case.forget("Notes/Note.md");
        assert_eq!(case.prepare().err(), Some(Problem::Unseen(path("Notes/Note.md"))));
    }

    #[test]
    fn a_path_under_a_symlink_is_refused() {
        let mut case = Case::new();
        case.links = vec![path("Bases")];
        assert_eq!(case.prepare().err(), Some(Problem::Symlink(path("Bases"))));
    }

    #[test]
    fn two_files_that_differ_only_in_case_are_an_alias() {
        let mut case = Case::new();
        case.bases.push(path("Bases/custom.base"));
        case.plan = plan(&["Bases/Custom.base", "Bases/custom.base"], &["Notes/Note.md"]);
        case.also_found("Bases/custom.base", Kind::File);
        case.also_found(kept("Bases/custom.base").as_str(), Kind::Missing);
        assert_eq!(case.prepare().err(), Some(Problem::Alias(kept("Bases/custom.base"))));
    }

    #[test]
    fn equivalent_unicode_base_names_stop_the_plan_before_copying() {
        let mut case = Case::new();
        let bases = ["Bases/Custom.base", "Bases/Café.base", "Bases/Cafe\u{301}.base"];
        for base in bases.iter().skip(1) {
            case.bases.push(path(base));
            case.also_found(base, Kind::File);
            case.also_found(kept(base).as_str(), Kind::Missing);
        }
        case.plan = plan(&bases, &["Notes/Note.md"]);
        assert_eq!(case.prepare().err(), Some(Problem::Alias(kept("Bases/Cafe\u{301}.base"))));
    }

    #[test]
    fn a_chosen_base_is_only_copied() {
        let mut case = Case::new();
        case.documents = vec![mdbase::Document { path: path("Bases/Custom.base"), text: "version: 0.2\n".into() }];
        case.plan.steps = vec![
            mdbase::Step::Copy { from: path("Bases/Custom.base"), to: kept("Bases/Custom.base") },
            mdbase::Step::Write { to: path("Bases/Custom.base"), text: "version: \"0.3\"\n".into() },
        ];
        case.seen = seen(&[(path("Bases/Custom.base"), Kind::File), (kept("Bases/Custom.base"), Kind::Missing)]);
        assert_eq!(case.prepare().err(), Some(Problem::RewriteOfBase(path("Bases/Custom.base"))));
    }

    #[test]
    fn a_rewrite_of_a_file_that_is_not_metadata_is_refused() {
        let mut case = Case::new();
        case.documents = Vec::new();
        assert_eq!(case.prepare().err(), Some(Problem::Undeclared(path("mdbase.yaml"))));
    }

    #[test]
    fn a_copy_of_a_file_nobody_chose_is_refused() {
        let mut case = Case::new();
        case.plan.steps.insert(0, mdbase::Step::Copy { from: path("Other/x.md"), to: kept("Other/x.md") });
        case.also_found("Other/x.md", Kind::File);
        case.also_found(kept("Other/x.md").as_str(), Kind::Missing);
        assert_eq!(case.prepare().err(), Some(Problem::Undeclared(path("Other/x.md"))));
    }

    #[test]
    fn a_file_the_user_chose_to_keep_is_never_forgotten() {
        let mut case = Case::new();
        case.backups.push(path("Templates/Daily.md"));
        assert_eq!(case.prepare().err(), Some(Problem::NotCopied(path("Templates/Daily.md"))));
    }

    #[test]
    fn a_stamp_that_cannot_name_a_folder_is_refused() {
        let mut case = Case::new();
        case.stamp = "../now";
        assert_eq!(case.prepare().err(), Some(Problem::InvalidStamp("../now".into())));
    }

    #[test]
    fn nothing_to_do_when_the_metadata_is_current() {
        let mut case = Case::new();
        case.plan = mdbase::Plan::default();
        assert_eq!(case.prepare().err(), Some(Problem::NothingToDo));
    }

    #[test]
    fn every_problem_says_what_it_is() {
        assert_eq!(Problem::NothingToDo.reason(), "TaskNotes: the generated metadata is already current");
        assert_eq!(Problem::Alias(path("a.md")).reason(), "TaskNotes: a.md is named twice");
        assert_eq!(Problem::Symlink(path("Bases")).reason(), "TaskNotes: Bases is a symlink");
        assert_eq!(
            Problem::WrongDestination(kept("a.md")).reason(),
            format!("TaskNotes: {}/{STAMP}/a.md is not where this upgrade keeps its copies", mdbase::BACKUPS)
        );
    }
}
