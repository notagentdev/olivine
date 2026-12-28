//! The canvas an answer becomes: one card per idea, laid out in a grid.
//!
//! The file is only written when the user confirms the preview, and it is only
//! embedded into the note when the text it came from is still the text that was
//! asked about.
use olivin_canvas::CanvasDoc;
use olivin_core::{Rect, VaultPath, Vec2};
use olivin_vault::{Vault, VaultError};

/// The most cards one answer may become.
const MAX_CARDS: usize = 60;
/// The most characters one card may hold.
const MAX_TEXT: usize = 400;
const CARD_WIDTH: f32 = 280.;
const CARD_HEIGHT: f32 = 160.;
const GAP: f32 = 40.;
/// How many cards one row of the grid holds.
const COLUMNS: usize = 3;
/// How many names are tried before a canvas is given up.
const MAX_SUFFIX: u32 = 10_000;

/// The cards an answer becomes, in the order of its lines.
pub(crate) fn cards(answer: &str) -> Vec<String> {
    let mut cards: Vec<String> = Vec::new();
    for line in answer.lines() {
        let text = plain(line);
        if text.is_empty() || text.starts_with("```") || rule(text) {
            continue;
        }
        for piece in chunked(text) {
            if cards.len() == MAX_CARDS {
                return cards;
            }
            cards.push(piece.to_owned());
        }
    }
    cards
}

/// The text of one line without the Markdown markers that only mark its place.
fn plain(line: &str) -> &str {
    let mut text = line.trim();
    loop {
        if text.starts_with('#') || text.starts_with('>') {
            text = text.trim_start_matches(['#', '>']).trim_start();
            continue;
        }
        let bullet = text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")).or_else(|| text.strip_prefix("+ "));
        if let Some(rest) = bullet {
            text = rest.trim_start();
            continue;
        }
        match number(text) {
            Some(rest) => text = rest,
            None => return text,
        }
    }
}

/// The rest of `text` after a list number such as `1.` or `2)`.
fn number(text: &str) -> Option<&str> {
    let end = text.char_indices().find(|(_, character)| !character.is_ascii_digit()).map(|(index, _)| index)?;
    if end == 0 {
        return None;
    }
    let rest = text.get(end..)?.strip_prefix(['.', ')'])?;
    if !rest.starts_with(' ') {
        return None;
    }
    Some(rest.trim_start())
}

/// True for a line that is only a horizontal rule.
fn rule(text: &str) -> bool {
    text.chars().all(|character| matches!(character, '-' | '*' | '_'))
}

/// One line, split on words so that no card is longer than `MAX_TEXT`.
fn chunked(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some((cut, _)) = rest.char_indices().nth(MAX_TEXT) {
        if pieces.len() >= MAX_CARDS {
            return pieces;
        }
        let head = rest.get(..cut).unwrap_or(rest);
        let at = head.rfind(' ').map_or(cut, |index| index + 1);
        let piece = rest.get(..at).unwrap_or(head);
        pieces.push(piece.trim());
        rest = rest.get(at..).unwrap_or("").trim_start();
    }
    pieces.push(rest.trim());
    pieces.retain(|piece| !piece.is_empty());
    pieces
}

/// Where the card with this index sits in the grid.
fn rect(index: usize) -> Rect {
    let column = index % COLUMNS;
    let row = index / COLUMNS;
    let origin = Vec2::new(column as f32 * (CARD_WIDTH + GAP), row as f32 * (CARD_HEIGHT + GAP));
    Rect::from_origin_size(origin, Vec2::new(CARD_WIDTH, CARD_HEIGHT))
}

/// The document of a preview, checked by reading it back.
fn document(cards: &[String]) -> Result<String, String> {
    let mut doc = CanvasDoc::default();
    for (index, text) in cards.iter().enumerate() {
        doc.add_text_node(rect(index), text);
    }
    let refused = || "The answer could not be written as a canvas. Ask again".to_owned();
    let json = doc.to_json().map_err(|_| refused())?;
    let read = CanvasDoc::from_json(&json).map_err(|_| refused())?;
    if read.nodes.len() != cards.len() {
        return Err(refused());
    }
    Ok(json)
}

/// The name of the canvas that belongs to `note`, without its extension.
pub(crate) fn name(note: &VaultPath) -> String {
    let stem = note.stem().trim();
    if stem.is_empty() { "Canvas".to_owned() } else { format!("{stem} canvas") }
}

/// Write the canvas next to the note, with a free name.
pub(crate) fn create(
    vault: &Vault,
    folder: Option<&VaultPath>,
    name: &str,
    document: &str,
) -> Result<VaultPath, String> {
    let name = if name.trim().is_empty() { "Canvas" } else { name.trim() };
    for suffix in 0..MAX_SUFFIX {
        let file = if suffix == 0 { format!("{name}.canvas") } else { format!("{name} {suffix}.canvas") };
        let path = match folder {
            Some(folder) => folder.join(&file),
            None => VaultPath::new(&file),
        };
        let Some(path) = path else { continue };
        match vault.create_new(&path, document) {
            Ok(()) => return Ok(path),
            Err(VaultError::AlreadyExists(_)) => continue,
            Err(error) => return Err(format!("The canvas could not be created: {error}")),
        }
    }
    Err("The canvas could not be created: too many canvases of that name".to_owned())
}

/// The canvas an answer becomes, shown before it is a file.
pub(crate) struct Preview {
    pub cards: Vec<String>,
    pub document: String,
    pub name: String,
    pub folder: Option<VaultPath>,
}

impl Preview {
    /// The canvas of `answer`, named after `note`.
    pub(crate) fn of(answer: &str, note: &VaultPath) -> Result<Self, String> {
        let cards = cards(answer);
        if cards.is_empty() {
            return Err("The answer has no text a canvas could show. Ask again".to_owned());
        }
        let document = document(&cards)?;
        Ok(Self { cards, document, name: name(note), folder: note.parent() })
    }

    /// The path the canvas is written to, as the dialog shows it.
    pub(crate) fn path(&self) -> String {
        self.folder
            .as_ref()
            .and_then(|folder| folder.join(&format!("{}.canvas", self.name)))
            .map_or_else(|| format!("{}.canvas", self.name), |path| path.as_str().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_drop_the_markers_that_only_order_the_text() {
        let answer = "# Plan\n\n- first idea\n1. second idea\n> a note\n---\n```\ncode\n```";
        assert_eq!(cards(answer), ["Plan", "first idea", "second idea", "a note", "code"]);
    }

    #[test]
    fn a_long_line_becomes_several_cards_split_on_words() {
        let answer = "word ".repeat(200);
        let split = cards(&answer);
        assert!(split.len() > 1);
        assert!(split.iter().all(|card| card.chars().count() <= MAX_TEXT));
        assert!(split.iter().all(|card| !card.starts_with(' ') && card.starts_with("word")));
    }

    #[test]
    fn a_card_is_a_text_node_of_the_document() {
        let split = cards("one\ntwo\nthree");
        let json = document(&split).expect("the answer is a canvas");
        let read = CanvasDoc::from_json(&json).expect("the canvas reads back");
        assert_eq!(read.nodes.len(), 3);
        assert_eq!(read.nodes.first().and_then(|node| node.text.as_deref()), Some("one"));
        assert_eq!(rect(4).min, Vec2::new(CARD_WIDTH + GAP, CARD_HEIGHT + GAP));
    }

    #[test]
    fn the_canvas_of_a_note_sits_beside_it_with_a_name_of_its_own() {
        let note = VaultPath::new("folder/Plan.md").expect("a vault path");
        let preview = Preview::of("an idea", &note).expect("the answer is a canvas");
        assert_eq!(preview.name, "Plan canvas");
        assert_eq!(preview.path(), "folder/Plan canvas.canvas");
        assert!(Preview::of("#\n>\n---", &note).is_err());
    }
}
