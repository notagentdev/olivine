//! The board as data. The codec reads it from a note and writes it back; operations change it.

/// How the board is shown: the value of `kanban-plugin` in the front matter (`basic` reads as `Board`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoardFormat {
    #[default]
    Board,
    List,
    Table,
}

/// One card: a list item of a lane, with everything nested in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    /// The Markdown of the card without the list marker, the box and the block id; continuation lines dedented,
    /// joined with `\n`.
    pub text: String,
    /// The character between the brackets: `' '` open, any other character checked (`'x'` for done).
    pub status: char,
    /// The block id at the end of the first line, without the `^`.
    pub block_id: Option<String>,
}

/// One lane: a heading and the first list below it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lane {
    /// The heading text without the WIP count, `<br>` read as `\n`.
    pub title: String,
    /// The number in parentheses at the end of the heading; `None` or 0 means no limit.
    pub wip_limit: Option<u32>,
    /// The lane is marked as the place of finished cards (the line `**Complete**`).
    pub complete: bool,
    pub cards: Vec<Card>,
    /// The block id at the end of the heading, without the `^`.
    pub block_id: Option<String>,
}

/// A board as one note: front matter, lanes, the archive and the settings block at the end.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    /// The front matter's text between the `---` lines, kept as it is except for the keys the codec moves.
    pub front_matter: String,
    pub format: BoardFormat,
    pub lanes: Vec<Lane>,
    /// The cards under `## Archive` after a `***` line, newest first.
    pub archive: Vec<Card>,
    /// The JSON object of the `%% kanban:settings` block: the board's own settings, unknown keys kept.
    pub settings: serde_json::Map<String, serde_json::Value>,
    /// Markdown the plugin would drop (text before the first heading, a second list under a heading), kept so a
    /// save loses nothing: each piece with the index of the lane it follows (`None`: before the first lane).
    pub kept: Vec<(Option<usize>, String)>,
}
