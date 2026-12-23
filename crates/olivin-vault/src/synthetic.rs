//! A synthetic vault: thousands of notes that look statistically like a real
//! vault, so the app can be tried on a big graph without touching real notes.
//!
//! The generator is deterministic: a note count and a seed always give the same
//! bytes on disk. It does not need the atomic writes of [`crate::Vault`]: nothing
//! else is looking at the files while they are produced.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use olivin_core::VaultPath;

use crate::error::VaultError;

#[cfg(test)]
mod tests;

/// What [`generate_vault`] wrote, for the summary the example prints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GenSummary {
    /// Markdown notes written.
    pub notes: usize,
    /// Folders created, nested ones included.
    pub folders: usize,
    /// `.canvas` files written.
    pub canvases: usize,
    /// Link occurrences in the notes, unresolved ones included.
    pub links: usize,
    /// Links written that point at a note that does not exist.
    pub unresolved: usize,
    /// The highest number of links on one note.
    pub max_links: usize,
}

impl fmt::Display for GenSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} notes in {} folders, {} links of which {} unresolved, at most {} links on one note, {} canvases",
            self.notes, self.folders, self.links, self.unresolved, self.max_links, self.canvases
        )
    }
}

/// Fills `target` with `note_count` synthetic notes and a handful of canvases,
/// all derived from `seed`.
///
/// `target` is created. A folder that exists and already holds something is
/// refused, so a real vault can never be overwritten.
pub fn generate_vault(target: &Path, note_count: usize, seed: u64) -> Result<GenSummary, VaultError> {
    prepare_target(target)?;

    let mut rng = Rng::new(seed);
    let mut used = HashSet::new();
    let folders = build_folders(&mut rng, &mut used);
    for folder in &folders {
        fs::create_dir_all(folder.to_fs(target))?;
    }

    let notes = build_notes(&mut rng, note_count, &folders, &mut used);
    let mut by_folder: Vec<Vec<usize>> = vec![Vec::new(); folders.len() + 1];
    for (index, note) in notes.iter().enumerate() {
        if let Some(slot) = by_folder.get_mut(note.folder.map_or(0, |folder| folder + 1)) {
            slot.push(index);
        }
    }

    let mut summary = GenSummary { notes: notes.len(), folders: folders.len(), ..GenSummary::default() };
    let planned = plan_links(&mut rng, &notes, &by_folder);
    for (note, links) in notes.iter().zip(planned) {
        let text = content(&mut rng, note, &links, &notes);
        summary.links += links.len();
        summary.unresolved += links.iter().filter(|link| link.target.is_none()).count();
        summary.max_links = summary.max_links.max(links.len());
        fs::write(note.path.to_fs(target), text)?;
    }

    let canvases = if notes.is_empty() { 0 } else { (notes.len() / 400).clamp(1, 8) };
    let mut canvas_names = HashSet::new();
    for _ in 0..canvases {
        let Some(json) = canvas_json(&mut rng, &notes) else { continue };
        let name = format!("{}.canvas", unique_name(&mut rng, &mut canvas_names));
        let Some(path) = canvas_path(&mut rng, &folders, &name) else { continue };
        fs::write(path.to_fs(target), json)?;
        summary.canvases += 1;
    }

    Ok(summary)
}

/// Creates `target`, refusing a folder that already holds files.
fn prepare_target(target: &Path) -> Result<(), VaultError> {
    let not_empty = fs::read_dir(target).is_ok_and(|mut entries| entries.next().is_some());
    if not_empty {
        let message = format!("refusing to write into a folder that is not empty: {}", target.display());
        return Err(VaultError::Io(io::Error::new(io::ErrorKind::AlreadyExists, message)));
    }
    Ok(fs::create_dir_all(target)?)
}

// ---------------------------------------------------------------- randomness

/// xorshift64: small, fast and deterministic, which is all a fake vault needs.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9e37_79b9_7f4a_7c15 } else { seed })
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// A number in `0..limit`; `0` for an empty range.
    fn below(&mut self, limit: usize) -> usize {
        if limit == 0 {
            return 0;
        }
        (self.next() % limit as u64) as usize
    }

    /// A number in `low..=high`.
    fn between(&mut self, low: usize, high: usize) -> usize {
        low + self.below(high.saturating_sub(low) + 1)
    }

    fn chance(&mut self, probability: f64) -> bool {
        (self.next() >> 11) as f64 / ((1u64 << 53) as f64) < probability
    }

    fn pick(&mut self, items: &[&'static str]) -> &'static str {
        items.get(self.below(items.len())).copied().unwrap_or_default()
    }
}

// --------------------------------------------------------------------- names

const ADJECTIVES: &[&str] = &[
    "Quiet",
    "Hidden",
    "Golden",
    "Broken",
    "Slow",
    "Bright",
    "Forgotten",
    "Narrow",
    "Distant",
    "Common",
    "Gentle",
    "Rough",
    "Patient",
    "Restless",
    "Hollow",
    "Warm",
    "Cold",
    "Loose",
    "Strict",
    "Clever",
    "Modest",
    "Vivid",
    "Ancient",
    "Modest Little",
];

const NOUNS: &[&str] = &[
    "Harbor",
    "Meridian",
    "Lighthouse",
    "Orchard",
    "Furnace",
    "Compass",
    "Lantern",
    "Terrace",
    "Wanderer",
    "Bastion",
    "Current",
    "Anchor",
    "Marble",
    "Verdict",
    "Pilot",
    "Archive",
    "Threshold",
    "Chorus",
    "Meadow",
    "Anvil",
    "Sparrow",
    "Quarry",
    "Fathom",
    "Prologue",
    "Signal",
    "Tessera",
    "Vellum",
    "Citadel",
];

const KINDS: &[&str] = &["Notes", "Draft", "Index", "Plan", "Log", "Review", "Sketch", "Summary", "Outline"];

/// Real vaults are full of names that are not ASCII, and so is this one.
const PLACES: &[&str] = &[
    "Über den Wolken",
    "Café Kränzchen",
    "České Budějovice",
    "Naïve Bayes",
    "東京の夜",
    "Привет из Москвы",
    "Ελληνικά",
    "Señor y Señora",
    "Ærøskøbing",
    "Münchner Freiheit",
    "Bächle und Brunnen",
    "Kraków Główny",
];

const FILLER: &[&str] = &[
    "the",
    "a",
    "this",
    "that",
    "note",
    "idea",
    "thread",
    "sketch",
    "draft",
    "problem",
    "answer",
    "question",
    "later",
    "earlier",
    "still",
    "again",
    "mostly",
    "maybe",
    "because",
    "although",
    "and",
    "but",
    "so",
    "with",
    "without",
    "from",
    "into",
    "over",
    "under",
    "between",
    "around",
    "carefully",
    "quickly",
    "slowly",
    "quietly",
    "some",
    "every",
    "few",
    "many",
    "other",
    "same",
    "next",
    "old",
    "new",
    "small",
    "long",
    "short",
    "clear",
];

const TAGS: &[&str] = &[
    "research", "todo", "garden", "idea", "meeting", "reading", "project", "inbox", "draft", "archive", "zettel",
    "review",
];

const HEADINGS: &[&str] = &["Background", "Details", "Open questions", "Notes", "Sources", "Next steps", "Context"];

/// A readable, unique name: mostly word pairs, sometimes a place with umlauts or
/// a non-Latin script.
fn word_name(rng: &mut Rng) -> String {
    match rng.below(10) {
        0..=2 => format!("{} {}", rng.pick(ADJECTIVES), rng.pick(NOUNS)),
        3..=5 => rng.pick(NOUNS).to_string(),
        6..=7 => format!("{} {}", rng.pick(NOUNS), rng.pick(KINDS)),
        8 => rng.pick(PLACES).to_string(),
        _ => format!("{} {}", rng.pick(PLACES), rng.pick(KINDS)),
    }
}

/// A name no caller has seen before. Word lists repeat, so a second word or a
/// number is added when one does; the number is the last resort.
fn unique_name(rng: &mut Rng, used: &mut HashSet<String>) -> String {
    let base = word_name(rng);
    if used.insert(base.clone()) {
        return base;
    }
    for _ in 0..16 {
        let candidate = format!("{base} {} {}", rng.pick(ADJECTIVES), rng.pick(NOUNS));
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    let mut suffix = 2;
    let mut candidate = format!("{base} {suffix}");
    while used.contains(&candidate) {
        suffix += 1;
        candidate = format!("{base} {suffix}");
    }
    used.insert(candidate.clone());
    candidate
}

// ----------------------------------------------------------------- structure

/// A few top-level folders with nested subfolders, like a vault someone kept up
/// with for years.
fn build_folders(rng: &mut Rng, used: &mut HashSet<String>) -> Vec<VaultPath> {
    let mut folders = Vec::new();
    for _ in 0..rng.between(3, 6) {
        let Some(top) = VaultPath::new(&unique_name(rng, used)) else { continue };
        folders.push(top.clone());
        for _ in 0..rng.between(1, 3) {
            let Some(sub) = top.join(&unique_name(rng, used)) else { continue };
            folders.push(sub.clone());
            if rng.chance(0.4)
                && let Some(deep) = sub.join(&unique_name(rng, used))
            {
                folders.push(deep);
            }
        }
    }
    folders
}

fn canvas_path(rng: &mut Rng, folders: &[VaultPath], name: &str) -> Option<VaultPath> {
    if rng.chance(0.3) {
        return VaultPath::new(name);
    }
    folders.get(rng.below(folders.len())).and_then(|folder| folder.join(name))
}

struct Note {
    /// The note in the vault, e.g. `Research/Deep/Harbor.md`.
    path: VaultPath,
    /// Which of the generated folders holds it, `None` for the vault root.
    folder: Option<usize>,
    stem: String,
    aliases: Vec<String>,
    tags: Vec<String>,
}

fn build_notes(rng: &mut Rng, count: usize, folders: &[VaultPath], used: &mut HashSet<String>) -> Vec<Note> {
    let mut notes = Vec::with_capacity(count);
    while notes.len() < count {
        let stem = unique_name(rng, used);
        let folder = if rng.chance(0.08) { None } else { Some(rng.below(folders.len())) };
        let file = format!("{stem}.md");
        let Some(path) = folder.and_then(|folder| folders.get(folder)).and_then(|folder| folder.join(&file)) else {
            continue;
        };

        let mut tags = Vec::new();
        if rng.chance(0.5) {
            for _ in 0..rng.between(1, 2) {
                tags.push(rng.pick(TAGS).to_string());
            }
            tags.sort_unstable();
            tags.dedup();
        }
        let mut aliases = Vec::new();
        if rng.chance(0.15) {
            aliases.push(word_name(rng));
        }

        notes.push(Note { path, folder, stem, aliases, tags });
    }
    notes
}

// --------------------------------------------------------------------- links

#[derive(Clone, Copy, Debug)]
enum Form {
    Plain,
    Alias,
    Heading,
    Path,
    Markdown,
}

/// A link as planned: what it points at, and how it will be written.
#[derive(Clone, Debug)]
struct Planned {
    /// Index into the notes, `None` for a link that points nowhere.
    target: Option<usize>,
    /// The target as first written.
    name: String,
    form: Form,
}

/// Links per note: most notes have a few, some none, a few dozens.
fn link_count(rng: &mut Rng) -> usize {
    match rng.below(100) {
        0..=9 => 0,
        10..=79 => rng.between(1, 5),
        80..=95 => rng.between(4, 12),
        _ => rng.between(12, 40),
    }
}

fn choose_form(rng: &mut Rng) -> Form {
    match rng.below(100) {
        0..=59 => Form::Plain,
        60..=71 => Form::Alias,
        72..=81 => Form::Heading,
        82..=91 => Form::Path,
        _ => Form::Markdown,
    }
}

fn plan_links(rng: &mut Rng, notes: &[Note], by_folder: &[Vec<usize>]) -> Vec<Vec<Planned>> {
    let mut planned = vec![Vec::new(); notes.len()];
    if notes.len() < 2 {
        return planned;
    }
    // Every note starts with one ticket and earns another for each link it
    // receives, so hubs keep attracting links: preferential attachment.
    let mut tickets: Vec<usize> = (0..notes.len()).collect();
    for (index, (slot, note)) in planned.iter_mut().zip(notes).enumerate() {
        for _ in 0..link_count(rng) {
            if rng.chance(0.03) {
                // A link into a note that was never written.
                slot.push(Planned { target: None, name: word_name(rng), form: choose_form(rng) });
            } else {
                let target = pick_target(rng, index, note.folder, by_folder, &tickets);
                tickets.push(target);
                let name = notes.get(target).map_or_else(String::new, |note| note.stem.clone());
                slot.push(Planned { target: Some(target), name, form: choose_form(rng) });
            }
        }
    }
    planned
}

/// Prefers a note of the same folder, so the graph keeps clusters, and otherwise
/// a note that is already popular, so it grows hubs.
fn pick_target(
    rng: &mut Rng,
    from: usize,
    folder: Option<usize>,
    by_folder: &[Vec<usize>],
    tickets: &[usize],
) -> usize {
    let cluster = by_folder.get(folder.map_or(0, |folder| folder + 1)).map_or(&[][..], Vec::as_slice);
    for _ in 0..8 {
        let pool = if rng.chance(0.55) && cluster.len() > 1 { cluster } else { tickets };
        if let Some(&candidate) = pool.get(rng.below(pool.len()))
            && candidate != from
        {
            return candidate;
        }
    }
    // `tickets` holds every note, `by_folder` has one entry per folder.
    tickets.iter().copied().find(|&candidate| candidate != from).unwrap_or(from)
}

// ------------------------------------------------------------------- content

fn content(rng: &mut Rng, note: &Note, links: &[Planned], notes: &[Note]) -> String {
    let mut out = String::new();
    if rng.chance(0.45) && (!note.tags.is_empty() || !note.aliases.is_empty()) {
        out.push_str("---\n");
        if !note.tags.is_empty() {
            out.push_str(&format!("tags: [{}]\n", note.tags.join(", ")));
        }
        if let Some(alias) = note.aliases.first() {
            out.push_str(&format!("aliases: [{alias}]\n"));
        }
        out.push_str("---\n\n");
    }
    out.push_str(&format!("# {}\n\n", note.stem));

    let mut items: Vec<String> = links.iter().map(|link| render(rng, link, notes)).collect();
    items.extend(note.tags.iter().map(|tag| format!("#{tag}")));

    let paragraphs = rng.between(2, 4);
    let chunk = items.len().div_ceil(paragraphs).max(1);
    let mut rest = items.as_slice();
    for _ in 0..paragraphs {
        let (mine, tail) = rest.split_at(rest.len().min(chunk));
        rest = tail;
        out.push_str(&paragraph(rng, mine));
        out.push('\n');
    }

    if rng.chance(0.12) {
        out.push_str(&format!("\n```markdown\n[[{}]]\n```\n", word_name(rng)));
    }
    out
}

/// A few sentences of filler with the links spread through them.
fn paragraph(rng: &mut Rng, items: &[String]) -> String {
    let sentences = rng.between(2, 4);
    let quota = spread(items.len(), sentences);
    let mut out = String::new();
    let mut next = 0;
    for count in quota {
        let words = rng.between(5, 11).max(count + 2);
        let mut parts: Vec<String> = (0..words)
            .map(|word| if word == 0 { capitalize(rng.pick(FILLER)) } else { rng.pick(FILLER).to_string() })
            .collect();
        for offset in 0..count {
            let position = (offset + 1) * parts.len() / (count + 1);
            if let Some(item) = items.get(next + offset) {
                parts.insert(position, item.clone());
            }
        }
        next += count;
        out.push_str(&parts.join(" "));
        out.push_str(".\n");
    }
    out
}

/// How to hand `total` items to `parts` buckets as evenly as possible.
fn spread(total: usize, parts: usize) -> Vec<usize> {
    let mut out = vec![0; parts.max(1)];
    for index in 0..total {
        let bucket = index % out.len();
        if let Some(slot) = out.get_mut(bucket) {
            *slot += 1;
        }
    }
    out
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn render(rng: &mut Rng, link: &Planned, notes: &[Note]) -> String {
    // The target path without `.md`, the way `[[folder/Name]]` writes it.
    let path = link.target.and_then(|index| notes.get(index)).map_or_else(
        || link.name.clone(),
        |note| match note.path.as_str().strip_suffix(".md") {
            Some(path) => path.to_string(),
            None => link.name.clone(),
        },
    );
    match link.form {
        Form::Plain => format!("[[{}]]", link.name),
        Form::Alias => format!("[[{}|{}]]", link.name, alias_phrase(rng)),
        Form::Heading => format!("[[{}#{}]]", link.name, rng.pick(HEADINGS)),
        Form::Path => format!("[[{path}]]"),
        Form::Markdown => format!("[{}](<{path}.md>)", link.name),
    }
}

fn alias_phrase(rng: &mut Rng) -> String {
    format!("{} {}", rng.pick(ADJECTIVES), rng.pick(NOUNS))
}

// ------------------------------------------------------------------ canvases

fn canvas_json(rng: &mut Rng, notes: &[Note]) -> Option<String> {
    let first = notes.get(rng.below(notes.len()))?;
    let second = notes.get(rng.below(notes.len()))?;
    let ids: [String; 5] = std::array::from_fn(|_| format!("{:016x}", rng.next()));
    let doc = serde_json::json!({
        "nodes": [
            {
                "id": ids[0], "type": "text", "x": 0, "y": 0, "width": 320, "height": 140, "color": "4",
                "text": format!("# Ideas\n\nA board around [[{}]]", first.stem),
            },
            {
                "id": ids[1], "type": "file", "x": 380, "y": 0, "width": 400, "height": 300,
                "file": first.path.as_str(),
            },
            {
                "id": ids[2], "type": "file", "x": 380, "y": 340, "width": 400, "height": 300,
                "file": second.path.as_str(),
            },
            {
                "id": ids[3], "type": "text", "x": 0, "y": 180, "width": 320, "height": 140,
                "text": "- [ ] read\n- [ ] write\n- [ ] link",
            },
        ],
        "edges": [
            { "id": ids[4], "fromNode": ids[0], "toNode": ids[1] },
        ],
    });
    serde_json::to_string_pretty(&doc).ok()
}
