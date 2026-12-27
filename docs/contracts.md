# Crate contracts

The public API each crate provides. Other crates are built against exactly these names and signatures, in parallel, by people who cannot ask each other. Implement them as written. You may add public items; you may not rename, remove or change the ones listed. If one is wrong, tell the orchestrator.

Shared types (`VaultPath`, `ParsedNote`, `Link`, `GraphData`, `Vec2`, `Rect`, `Camera`, …) are in `olivin-core`; read `crates/olivin-core/src/`.

Every function returns errors as values. Nothing here may panic on any input.

## olivin-ui

What every view shares: the theme (a dark and a light one), the icons, a few metrics, and the bridge between gpui's
pixel types and `olivin_core`'s plain math. Views take every colour from `theme(cx)`; no view hard-codes a colour.

```rust
pub enum Appearance { Dark, Light }
pub enum ThemeMode { System, Dark, Light }          // as_str() / from_name(&str) -> Option<Self>: "system", "dark", "light"

pub fn init(cx: &mut App);                           // installs the dark theme, mode Dark
pub fn theme(cx: &App) -> &Theme;                    // the dark theme if init was not called
pub fn theme_mode(cx: &App) -> ThemeMode;
pub fn set_theme_mode(mode: ThemeMode, cx: &mut App);            // System resolves with cx.window_appearance(); refreshes all windows
pub fn system_appearance_changed(appearance: WindowAppearance, cx: &mut App);   // re-resolves when the mode is System
pub fn contrast(a: Hsla, b: Hsla) -> f32;            // WCAG contrast ratio of two opaque colours, 1.0 ..= 21.0

impl Theme {
    pub fn dark() -> Self;
    pub fn light() -> Self;
    pub fn for_appearance(appearance: Appearance) -> Self;
    pub fn canvas_color(&self, preset: u8) -> Option<Hsla>;     // 1 ..= 6, the JSON Canvas preset colours
}
```

`Theme` has public fields, all `Hsla` unless noted:

| Field | Dark | Light | Used for |
|---|---|---|---|
| `appearance` | `Appearance::Dark` | `Appearance::Light` | which of the two this is |
| `background` | `#1E1E1E` | `#FFFFFF` | editor, graph, whiteboard, the active tab |
| `surface` | `#262626` | `#F6F6F6` | sidebars, menus, popovers, the status bar |
| `surface_hover` | `#343434` | `#E6E6E6` | a hovered or selected row |
| `tab_strip` | `#363636` | `#FCFCFC` | behind the tabs and the window header |
| `control` | `#2D2D2D` | `#EEEEEE` | a plain button, a pressed toolbar button |
| `control_hover` | `#363636` | `#E0E0E0` | a hovered plain button |
| `badge` | `#424242` | `#D6D6D6` | small labels such as a file type |
| `border` | `#363636` | `#E0E0E0` | every divider and outline |
| `text` | `#DADADA` | `#222222` | normal text |
| `text_muted` | `#B3B3B3` | `#5C5C5C` | secondary text, icons at rest |
| `text_faint` | `#666666` | `#ABABAB` | Markdown markup, placeholders, card labels |
| `accent` | `#A5C848` | `#4C6928` | filled accent: default button, checked box, active mark |
| `accent_hover` | `#ACD35C` | `#5A7A2E` | the filled accent, hovered |
| `accent_text` | `#ACD35C` | `#4C6928` | links, tags, an active icon |
| `on_accent` | `#1E1E1E` | `#FFFFFF` | text and icons on `accent` |
| `selection` | `accent` at 30 % alpha | `accent` at 25 % alpha | selected text |
| `highlight` | `#E0DE71` at 35 % alpha | `#F7F8A5` | a search match in text |
| `error` | `#FB464C` | `#E93147` | |
| `warning` | `#E9973F` | `#EC7500` | |
| `success` | `#44CF6E` | `#08B94E` | |
| `scrim` | black at 50 % alpha | black at 30 % alpha | behind a modal |
| `shadow` | black at 45 % alpha | black at 15 % alpha | the shadow of a menu or modal |
| `graph_node` | `#B3B3B3` | `#5C5C5C` | a note |
| `graph_node_unresolved` | `#666666` | `#ABABAB` | a link target that does not exist |
| `graph_node_tag` | `#A882FF` | `#7852EE` | a tag |
| `graph_node_attachment` | `#E0DE71` | `#E0AC00` | a file that is not a note |
| `graph_node_focused` | `#ACD35C` | `#4C6928` | the hovered node and its neighbours |
| `graph_edge` | `#3F3F3F` | `#DADADA` | |
| `graph_edge_highlight` | `#A5C848` | `#4C6928` | edges of the hovered node |
| `graph_text` | `#DADADA` | `#222222` | node labels |
| `canvas_dot` | `#363636` | `#C0C0C0` | the dot grid of a whiteboard |
| `canvas_card_border` | `#555555` | `#BDBDBD` | a card without a colour |
| `canvas_colors: [Hsla; 6]` | `#FB464C #E9973F #E0DE71 #44CF6E #53DFDD #A882FF` | `#E93147 #EC7500 #E0AC00 #08B94E #00BFBC #7852EE` | presets 1 to 6: red, orange, yellow, green, cyan, purple |

A coloured whiteboard card has a border in its colour at 70 % alpha and a fill in its colour at 7 % alpha, both over
`background`.

```rust
pub enum IconName { Add, Archive, ArrowDown, /* … one variant per SVG in assets/icons, CamelCase of the file name */ }
impl IconName {
    pub const ALL: &'static [IconName];
    pub fn path(self) -> &'static str;               // "icons/search.svg"
}
pub struct Assets;                                   // impl gpui::AssetSource: serves the embedded SVGs by IconName::path
pub fn icon(name: IconName) -> Svg;                  // ICON_SIZE square, does not shrink; the caller sets text_color
pub fn icon_button(id: impl Into<ElementId>, name: IconName, cx: &App) -> Stateful<Div>;
                                                     // 26 x 26, RADIUS_S, icon in text_muted; hovered: surface_hover and text
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView;   // for `.tooltip(...)`

pub const RADIUS_S: Pixels;  // 4      small controls, rows, tags
pub const RADIUS_M: Pixels;  // 8      cards, inputs, menus
pub const RADIUS_L: Pixels;  // 12     modals
pub const FONT_UI_SMALLER: Pixels;  // 12   status bar, badges
pub const FONT_UI_SMALL: Pixels;    // 13   file tree, tabs, panels
pub const FONT_UI_MEDIUM: Pixels;   // 15   menus, inputs
pub const FONT_TEXT: Pixels;        // 16   the text of a note
pub const ICON_SIZE: Pixels;        // 16
pub const LINE_HEIGHT_TEXT: f32;    // 1.5
pub const LINE_HEIGHT_TIGHT: f32;   // 1.3  rows, results, tooltips

pub fn to_vec2(point: Point<Pixels>) -> Vec2;
pub fn to_point(vec: Vec2) -> Point<Pixels>;
```

An app must start with `Application::new().with_assets(olivin_ui::Assets)`, or no icon is drawn.

### The palette

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hue { Red, Orange, Yellow, Green, Cyan, Blue, Purple, Pink }
impl Hue {
    pub const ALL: [Hue; 8];                         // in the order above
    pub fn as_str(self) -> &'static str;             // "red" … "pink"
    pub fn from_name(name: &str) -> Option<Hue>;     // the reverse; case is ignored
}
// Theme gets one field and one method:
pub palette: [Hsla; 8],                              // in the order of Hue::ALL
impl Theme { pub fn hue(&self, hue: Hue) -> Hsla; }
```

- Values, dark / light, from Obsidian's documented extended colours: red #FB464C / #E93147, orange #E9973F / #EC7500, yellow #E0DE71 / #E0AC00, green #44CF6E / #08B94E, cyan #53DFDD / #00BFBC, blue #027AFF / #086DDD, purple #A882FF / #7852EE, pink #FA99CD / #D53984.
- `canvas_colors` and `canvas_color` stay as they are (the six presets of JSON Canvas).
- Five more icons from the same Codicons commit: `checklist`, `lightbulb`, `flame`, `bug`, `list-ordered`.

## olivin-vault

```rust
pub struct Vault { /* private */ }
pub struct Entry { pub path: VaultPath, pub is_dir: bool }

#[derive(Debug)]
pub enum VaultError { /* at least: Io(std::io::Error), NotADirectory(PathBuf), AlreadyExists(VaultPath), InvalidName(String) */ }
// implements std::error::Error, Display, From<std::io::Error>

impl Vault {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, VaultError>;
    pub fn root(&self) -> &Path;
    pub fn name(&self) -> String;
    pub fn scan(&self) -> Result<Vec<Entry>, VaultError>;
    pub fn read(&self, path: &VaultPath) -> Result<String, VaultError>;
    pub fn write(&self, path: &VaultPath, text: &str) -> Result<(), VaultError>;
    pub fn create_note(&self, folder: Option<&VaultPath>, name: &str) -> Result<VaultPath, VaultError>;
    pub fn create_folder(&self, path: &VaultPath) -> Result<(), VaultError>;
    pub fn rename(&self, from: &VaultPath, to: &VaultPath) -> Result<(), VaultError>;
    pub fn delete(&self, path: &VaultPath) -> Result<(), VaultError>;
    pub fn watch(&self, on_event: impl Fn(VaultEvent) + Send + 'static) -> Result<Watcher, VaultError>;
}

pub enum VaultEvent { Changed(VaultPath), Removed(VaultPath), Rescan }
pub struct Watcher { /* private; watching stops when dropped */ }

pub struct KnownVault { pub path: PathBuf, pub last_opened: u64 }
pub struct VaultRegistry { /* private */ }

impl VaultRegistry {
    pub fn load() -> Self;
    pub fn load_from(file: PathBuf) -> Self;
    pub fn vaults(&self) -> &[KnownVault];
    pub fn touch(&mut self, vault_root: &Path) -> Result<(), VaultError>;
    pub fn forget(&mut self, vault_root: &Path) -> Result<(), VaultError>;
}
```

- `open`: `root` must be an existing directory, else `NotADirectory`. `name` is the folder name.
- `scan`: every file and folder below the root, recursively, sorted by path. Entries whose name starts with `.` are skipped together with everything below them (`.obsidian`, `.git`, `.trash`). Symlinks are not followed. Names that are not valid UTF-8 are skipped.
- `write`: atomic (write a temporary file in the same folder, then rename over the target), creates missing parent folders. A crash must never leave a half-written note.
- `create_note`: `name` is a note name without extension; the file is `name.md` in `folder` (vault root if `None`). If it exists, `name 1.md`, `name 2.md`, … Returns the path created. An empty name or one containing `/` or `\` is `InvalidName`.
- `rename`: `AlreadyExists` if `to` exists; creates missing parent folders. Works for files and folders. Links in other notes are not rewritten.
- `delete`: moves the file or folder into `.trash/` at the vault root, never deletes for good. A name already in the trash gets a numeric suffix.
- `watch`: reports changes below the root made by anyone, including this process. `Changed` for a created or modified file, `Removed` for a deleted one, a rename is `Removed(old)` + `Changed(new)`, `Rescan` when events were lost or a folder was moved and the caller should `scan` again. Events for skipped (dot) paths are not reported. Bursts for one path within about 100 ms are collapsed into one event. The callback runs on a background thread.
- `VaultRegistry`: the vaults the user has opened, most recent first. `load` reads `<config dir>/olivin/vaults.json` (`dirs::config_dir()`), `load_from` a given file. A missing or unreadable file is an empty registry, not an error. `touch` adds the vault or moves it to the front, sets `last_opened` (Unix seconds) and saves; `forget` removes it and saves. Saving is atomic.

```rust
pub fn generate_vault(target: &Path, note_count: usize, seed: u64) -> Result<GenSummary, VaultError>;
```

- `generate_vault` writes a synthetic vault for performance checks; it refuses a target folder that is not empty. `cargo run -p olivin-vault --example gen_vault -- <target dir> <note count> [seed]`.

## olivin-markdown

```rust
pub fn parse(text: &str) -> ParsedNote;
```

Field meanings are documented on `ParsedNote`, `Link` and `Heading` in `olivin-core`.

```rust
pub fn styles(text: &str) -> Vec<StyleRun>;
pub fn parse_and_styles(text: &str) -> (ParsedNote, Vec<StyleRun>);   // both from one pass

#[derive(Clone, Debug, PartialEq)]
pub struct StyleRun { pub range: Range<usize>, pub style: Style }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style { Heading(u8), Strong, Emphasis, Strikethrough, Code, CodeBlock, Quote, ListMarker, FrontMatter, Link, Tag, Markup }
```

- `styles`: how each part of a note is to be shown, for a view that draws the source text itself. Ranges are bytes of `text` on character boundaries, sorted by start, the longer run first where two start together. Runs may lie inside one another (emphasis inside a heading); two runs never overlap partly.
- What is recognised: ATX headings (the whole line, with its level); `**strong**` and `__strong__`; `*emphasis*` and `_emphasis_`; `~~strikethrough~~`; inline code; fenced code blocks (the fences included); block quotes (`>` lines); list markers (`-`, `*`, `+`, `1.`, and a task box `[ ]` / `[x]` after one); the front matter block; links and tags.
- `Link` runs have exactly the ranges `parse` reports for the same text. What is code or front matter for `parse` is code or front matter here, and nothing inside it gets another style.
- `Markup` marks the syntax characters themselves (`#`, `**`, `` ` ``, `~~`, `>`), inside the run they belong to, so a view can dim them.

- Front matter: a block at the very start of the text between two `---` lines. Keys read: `title`; `aliases` or `alias`; `tags` or `tag`. Forms to support: `key: value`, `key: [a, b]`, and a block list (`key:` followed by `- a` lines). Values may be quoted with `"` or `'`. A tag value may start with `#`; a `tags` string may list several tags separated by commas or spaces. Anything else in the front matter is ignored. Nothing inside front matter is a link, tag or heading of the body.
- Wikilinks: `[[target]]`, `[[target|alias]]`, `[[target#heading]]`, `[[target#heading|alias]]`, `[[#heading]]`, and each with a leading `!` as an embed. Parts are trimmed. A link does not span lines. `[[]]` is not a link.
- Markdown links: `[text](dest)` and `![alt](dest)`. Recorded only if `dest` has no URL scheme (`https:`, `mailto:`, …). `dest` may be wrapped in `<…>`, may be followed by a `"title"`, and is percent-decoded (`%20`). `#heading` is split off into `heading`; a `dest` that is only `#heading` gives an empty `target`.
- Tags: `#` followed by letters, digits, `_`, `-` or `/`, at least one of which is not a digit, where the `#` is at the start of a line or after whitespace. `# Heading` is not a tag. Unicode letters count as letters.
- Headings: ATX only, `#` to `######` followed by a space. Closing `#`s are dropped.
- Code: nothing inside a fenced block (```` ``` ```` or `~~~`) or an inline code span is a link, tag or heading.
- `title`: front matter `title`, else the first level-1 heading.
- `Link::range` covers the whole link syntax including a leading `!`, in bytes of `text`.

### `syntax`: the structure of a note for a view that formats it

A second reader beside `parse` and `styles`, in its own file `src/syntax.rs`, built on the crate `pulldown-cmark` (CommonMark and the GitHub extensions) plus Obsidian's own syntax. `parse` and `styles` stay as they are.

```rust
pub fn syntax(text: &str) -> Syntax;

pub struct SyntaxCache { /* private */ }             // implements Default
impl SyntaxCache {
    pub fn try_update(&mut self, text: &str, limit: usize) -> Option<&Syntax>;
    pub fn stand_in(&mut self, text: &str) -> &Syntax;
    pub fn is_stand_in(&self) -> bool;
    pub fn set(&mut self, text: &str, syntax: Syntax);
    pub fn new() -> Self;
    /// The same as `syntax(text)`; work of the last call is used again for the parts that did not change.
    pub fn update(&mut self, text: &str) -> &Syntax;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Syntax { pub lines: Vec<Line>, pub spans: Vec<Span>, pub tables: Vec<Table> }

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub range: Range<usize>,          // the line without its line break (`\n` or `\r\n`)
    pub kind: LineKind,
    pub prefix: Vec<Prefix>,          // the quotes, list items and footnotes the line is in, outermost first
    pub spans: Range<usize>,          // the spans of this line, as indices into `Syntax::spans`
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Blank, Text, Heading(u8), HeadingUnderline(u8), Rule,
    Fence, Code,
    TableHead(usize), TableDelimiter(usize), TableRow(usize),      // the index into `Syntax::tables`
    FrontMatterEdge, FrontMatter, MathEdge, Math, Html, Definition,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Prefix {
    Quote { marker: Range<usize>, callout: Option<Callout> },
    Item { marker: Range<usize>, number: Option<u64>, task: Option<Task> },
    Footnote { marker: Range<usize> },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Callout { pub kind: CalloutKind, pub title: bool, pub fold: Option<bool> }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalloutKind { Note, Abstract, Info, Todo, Tip, Success, Question, Warning, Failure, Danger, Bug, Example, Quote }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task { pub range: Range<usize>, pub done: bool }

#[derive(Clone, Debug, PartialEq)]
pub struct Span { pub range: Range<usize>, pub kind: SpanKind }
#[derive(Clone, Debug, PartialEq)]
pub enum SpanKind {
    Strong, Emphasis, Strikethrough, Highlight, Code, Math,
    Link { url: Option<String> },
    Image { target: String, width: Option<u32>, height: Option<u32> },
    FootnoteRef, Tag, Comment, Html, BlockId, Info,
    Markup,
    Shown(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table { pub lines: Range<usize>, pub alignments: Vec<Alignment>, pub rows: Vec<Vec<Range<usize>>> }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment { None, Left, Centre, Right }
```

- All ranges are bytes of `text` on character boundaries. `syntax` and `update` never panic, whatever the text.
- **Lines.** `lines` has one entry for each line of the text, in order (as many as `text.split('\n')` gives). Every byte of the text is in exactly one line's `range` or is part of a line break.
- **Kinds.** `Heading(level)`: an ATX heading, or a text line of a setext heading, whose `===` or `---` line is `HeadingUnderline(level)`. `Fence`: the opening or closing line of a fenced code block; `Code`: a line inside a fenced block or of an indented one. `FrontMatterEdge`: the two `---` lines of the front matter, `FrontMatter` the lines between. `MathEdge`: a line that is only `$$`, `Math` the lines between two of them. `Html`: a line of an HTML block. `Definition`: a link reference definition (`[label]: url`). `Rule`: a thematic break. `Text`: every other line with text, also inside a quote or a list item.
- **Prefix.** What comes before the line's own text, outermost first. `marker` is the marker with the one space after it: `> ` for a quote, `- ` or `12. ` for a list item, `[^id]: ` for a footnote definition. On a line that goes on inside the container without the marker (a later line of a list item, a lazy line of a quote) `marker` is empty and lies where the line's own text starts. `number` is the number of an ordered item as typed. `task.range` is the three characters `[ ]` or `[x]`.
- **Callout.** A quote whose first line starts with `[!type]` is a callout. Every line of it has `callout: Some`, `title` is true on the first. The type is matched without regard to case; the aliases are those of Obsidian's help (summary, tldr: Abstract; hint, important: Tip; check, done: Success; help, faq: Question; caution, attention: Warning; fail, missing: Failure; error: Danger; cite: Quote); an unknown type is `Note`. `fold` is `Some(true)` for `[!type]-` (folded at first), `Some(false)` for `[!type]+`, else `None`. The `[!type]`, its `-` or `+` and the space after it are one `Markup` span.
- **Spans.** Sorted by start, the longer first where two start together. Two spans never overlap partly. A span lies inside one line: an element that runs over several lines has one span on each of them. Lines of kind `Code`, `FrontMatter`, `Math`, `Html` and the edges have no spans, except `Info` on a `Fence`: the language word.
- **`Markup` and `Shown`.** The syntax characters of an element, inside the span of the element: the `**` of `Strong`, the `` ` `` of `Code`, the `==` of `Highlight`, the `$` of `Math`, the `[[` and `]]` of a wikilink and its `target|` when it has another text, the `[`, `](url)` of a link, the `!` of an image, the `<` and `>` of an autolink. Directly in the line: the `#`s of a heading with the space after them and its closing `#`s, the characters of a `Rule`, the `\` of an escape, the `\` of a hard break. `Shown(text)` is syntax that is drawn as `text` while it is hidden: `Note#Heading` in a wikilink without another text is `Shown("Note > Heading")`, an entity like `&amp;` is `Shown("&")`, a footnote reference `[^1]` is `FootnoteRef` with one `Shown("[1]")` over all of it.
- **Links.** `Link` covers the whole syntax of the link. `url` is `Some` for a link that leaves the vault: a destination with a scheme (`https:`, `mailto:`, …), an autolink, a bare URL. For a link into the vault it is `None`, and `parse` reports the link with the same range. `Image`: `![alt](dest)` and `![[file]]`; `target` is the destination or the file as written, `width` and `height` come from `|300` and `|300x200`.
- **Obsidian's syntax**, which pulldown-cmark does not know: `==highlight==`, `%%comment%%` (also over several lines), `#tag` (the rules of `parse`), `^id` at the end of a block, callouts, the size of an image.
- **Tables.** `lines` are the indices of the table's lines: the head, the delimiter, the rows. `rows` has the cells of the head first, then of each body row; a cell is the range of its text without the spaces around it and without the `|`; an empty cell is an empty range at its place. Every row has as many cells as the head. `alignments` come from the delimiter row.
- **Reading the lists.** A table's cells hold ordinary spans: inline elements in a cell are in `spans` like anywhere else; the `|` and the delimiter row are not `Markup` spans. `LineKind::Rule` is `---`, `***` or `___` after a blank line or at the start; directly under a line of text, `---` is `HeadingUnderline(2)`. On the continuation lines of a list item the `marker` of `Prefix::Item` is empty: the level of such a line is the number of its `Item` prefixes.
- **Cache.** `update` gives exactly what `syntax` gives for the same text, and `SyntaxCache::syntax(&self) -> &Syntax` returns what the last `update` returned. `update` reads again only a window round the change. A window is cut at a blank line, or at a `#` heading that starts at the left edge and is in no container. A note that has `%%`, `[^`, `$$` or a link reference definition anywhere is read whole on every `update`: those can reach over such a cut. Measured on the development machine in the dev profile, after a change of one character in a note of 300,000 bytes: 0.5 ms in a note with a heading on every fifth line and no blank line, 1.2 ms in a note with every kind of element and blank lines; a whole read of the two notes takes 3.8 ms and 9 ms. A read takes time in proportion to the bytes, also inside one line: one line of 300,000 bytes with 16,000 inline elements is read in 1.7 ms, a quarter of it in 0.4 ms. One long line has no place to cut a window at, so `update` reads it whole: 2.1 ms for that line.
- **A read with a bound.** For a view that must not wait: `try_update(text, limit) -> Option<&Syntax>` does what `update` does when at most `limit` bytes go to the reader in that call, counting a window that was read and then refused; else it gives `None` and leaves the cache as it was. `stand_in(text) -> &Syntax` then gives a syntax for `text` without reading anything, 8 µs for 300,000 bytes: the lines before the change as they were, the lines after it moved; a change inside one line keeps the kind of the line, and a span that holds the change grows with it; any other change makes its lines plain text, and a table with a touched line is taken out. `is_stand_in()` says that the cache holds such a guess. `set(text, syntax)` takes a syntax that was read elsewhere for exactly `text`, such as on a background thread with `syntax(text)`.

## olivin-index

```rust
#[derive(Clone)] // a copy for work off the main thread
pub struct LinkIndex { /* private */ }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphOptions {
    pub unresolved: bool,   // default true
    pub tags: bool,         // default false
    pub attachments: bool,  // default false
    pub orphans: bool,      // default true
}

impl LinkIndex {
    pub fn new() -> Self;
    pub fn add_file(&mut self, path: VaultPath);
    pub fn set_note(&mut self, path: VaultPath, parsed: ParsedNote);
    pub fn remove(&mut self, path: &VaultPath);
    pub fn resolve(&self, target: &str, from: &VaultPath) -> Option<&VaultPath>;
    pub fn outgoing(&self, path: &VaultPath) -> Vec<&VaultPath>;
    pub fn backlinks(&self, path: &VaultPath) -> Vec<&VaultPath>;
    pub fn graph(&self, options: &GraphOptions) -> GraphData;
}
// LinkIndex and GraphOptions implement Default.
```

- `add_file`: declares that a file of any kind exists. `set_note`: sets or replaces what a note contains; implies `add_file`. `remove`: forgets the file and what it links to; links pointing at it become unresolved.
- `resolve` finds the file a link target means, the way Obsidian does. Comparison ignores case; `\` counts as `/`.
  1. A file matches if its path equals the target or ends with `/` + target. For notes the `.md` extension is optional in the target; other files need their extension.
  2. If no file matches by path, a note with an alias equal to the target matches.
  3. Several matches: the exact full path wins, then a file in the same folder as `from`, then the shortest path, then the smallest path in sort order.
  4. An empty target means `from` itself.
- `outgoing`: the files `path` links to, resolved, without duplicates, without itself, sorted. `backlinks`: the notes that link to `path`, same rules.
- `graph`:
  - Nodes: every note and canvas file; with `orphans: false` only those that have an edge. Other files only with `attachments: true` and only if something links to them. One node per distinct unresolved target with `unresolved: true`. One node per tag with `tags: true`, linked to every note carrying it.
  - `GraphNode::id` as documented in `olivin-core`. `label`: the file stem for notes and canvases, the file name for attachments, the target as first written for unresolved nodes, `#tag` for tags.
  - Edges: one per linked pair regardless of direction and count, no self-loops. `degree` is filled in.
  - Nodes are sorted by `id`, so the same vault always gives the same graph.

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct LinkEdit { pub range: Range<usize>, pub text: String }

impl LinkIndex {
    pub fn rename_edits(&self, moves: &[(VaultPath, VaultPath)]) -> Vec<(VaultPath, Vec<LinkEdit>)>;
    pub fn local_graph(&self, center: &VaultPath, depth: u32, options: &GraphOptions) -> GraphData;
}
```

- `rename_edits`: the changes to make in note texts so that links survive files being moved. `moves` lists files as (old path, new path); a folder is given as its files. The result names each note that needs changes by the path it has **before** the moves, with its edits sorted by `range.start`, not overlapping. `range` is in bytes of the note's text as it was last given to `set_note`; `text` replaces it and is a complete link.
  - After the moves and the edits, every link that resolved to a moved file resolves to that file at its new path, and every link inside a moved note still resolves to the file it resolved to before.
  - A link is only edited if it would otherwise resolve differently. The new link keeps the form of the old one: wikilink or Markdown link, embed, heading, alias, whether the target was written as a bare name or a path and with or without `.md`. A bare name stays a bare name where that still resolves to the right file, else it becomes the full path. A Markdown link's destination is percent-encoded where needed.
  - Unresolved links are never edited. The index itself is not changed.
  - Limits: the text of a Markdown link comes back trimmed, and a title after its destination is dropped. A file name with `|`, `#`, `]]` or a leading `[` cannot be written as a link target at all: the app must not offer such names.
- `local_graph`: the part of `graph(options)` within `depth` edges of `center`, in either direction; `depth` 0 is the centre alone. Same node and edge rules, `degree` counted within the returned graph. A `center` the index does not know gives an empty graph.

```rust
// names.rs: finding a file by typing part of its name.
#[derive(Clone, Debug, PartialEq)]
pub struct NameMatch { pub index: usize, pub score: i32, pub positions: Vec<usize> }
pub fn match_names(query: &str, names: &[&str], limit: usize) -> Vec<NameMatch>;

// search.rs: full-text search over the notes of a vault.
pub struct SearchIndex { /* private */ }
impl SearchIndex {
    pub fn new() -> Self;
    pub fn set(&mut self, path: VaultPath, text: &str);
    pub fn remove(&mut self, path: &VaultPath);
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchResult>;
}
#[derive(Clone, Debug, PartialEq)]
pub struct SearchResult { pub path: VaultPath, pub name_match: bool, pub count: u32, pub lines: Vec<LineHit> }
#[derive(Clone, Debug, PartialEq)]
pub struct LineHit { pub line: u32, pub offset: usize, pub text: String, pub matches: Vec<Range<usize>> }
// SearchIndex implements Default.
```

- `match_names`: the characters of `query` must appear in a name in order, ignoring case; whitespace in the query is ignored. `index` is the position in `names`, `positions` the byte offsets of the matched characters in that name (for highlighting). Best first, at most `limit`. Better: a match in the last path segment (the file name) than in a folder name; at the start of a word; consecutive characters; a shorter name. Ties keep the order of `names`. An empty query returns the first `limit` names in order, with no positions.
- `SearchIndex::search`: the query is split at whitespace into terms; a part in double quotes is one term. Case is ignored. A note matches if every term occurs in its text or its path. `count` is the number of occurrences of the terms in the text; `name_match` says that every term occurs in the path. `lines` holds every line that contains a term: `line` counts from 0, `offset` is the byte offset of the line's start in the note, `text` is the line without its line break, cut to about 200 bytes around the first match on a character boundary, and `matches` are the term occurrences as byte ranges in `text`. Results: notes with `name_match` first, then by `count` descending, then by path; at most `limit` notes. An empty query (no terms) gives no results.
- Both are made for a keystroke: 10,000 names, or 10,000 notes of 2 KB, are answered in a few milliseconds.

### Search terms with operators

```rust
// query.rs
#[derive(Clone, Debug, PartialEq)]
pub struct Query { /* private */ }
impl Query {
    pub fn parse(text: &str) -> Query;               // never fails: what cannot be read is taken as a word
    pub fn is_empty(&self) -> bool;                  // no term at all: matches nothing
    pub fn matches(&self, file: &FileFacts<'_>) -> bool;
}
pub struct FileFacts<'a> { pub path: &'a VaultPath, pub text: Option<&'a str>, pub tags: &'a [String] }

impl SearchIndex {
    pub fn set_tags(&mut self, path: &VaultPath, tags: Vec<String>);   // the tags `parse` found in that note
    pub fn matching(&self, query: &Query) -> Vec<VaultPath>;           // every note that matches, sorted by path
}
```

- A term is a word, a part in double quotes, or an operator with its value: `file:x` (in the file name), `path:x` (in the path), `content:x` (in the text), `tag:x` or `tag:#x` (the note has the tag `x` or a tag below it, `x/…`; not `y/x`), `line:(a b)` (one line has all the words). A value may be in double quotes or in brackets. A word or quoted part alone matches in the file name, the path or the text. Case is ignored.
- Terms side by side must all match. `OR` between two terms: one of them must. `-` before a term: it must not match.
- These are a part of the operators of Obsidian's search. Not read as operators: `block:`, `section:`, `task:`, `task-todo:`, `task-done:`, `match-case:`, `ignore-case:`, properties in square brackets, regular expressions between slashes.
- `SearchIndex::search` reads its query with `Query::parse`: the same operators work in the search panel. A query without operators gives what it gave before.

## olivin-layout

Already has its public API and a working but slow implementation; see `crates/olivin-layout/src/`. Keep every public item and its documented behaviour.

- `Simulation::step` must cost O(n log n): Barnes-Hut quadtree for repulsion, accuracy from `LayoutParams::theta`.
- No heap allocation in `step` once the simulation has warmed up: reuse buffers.
- Target: a step of 5,000 nodes and 20,000 edges takes under 4 ms on this machine in the dev profile. Prove it with an `#[ignore]`d benchmark test that prints the measured time and asserts the limit.
- Stable under abuse: coincident nodes, a node with thousands of edges, pinned nodes far away, empty and single-node graphs. Positions stay finite.
- Same input, same output: no randomness, no dependence on thread timing inside `Simulation`.

## olivin-canvas

Already has the document types; see `crates/olivin-canvas/src/lib.rs`. Keep them.

To add, as methods on `CanvasDoc` unless noted:

- Loading tolerates numbers written as floats (`"x": 12.0`, `"x": 12.5`) by rounding them.
- Editing: add a text node, add a file node, remove nodes (with the edges attached to them), move nodes by a delta (a moved group takes the nodes lying entirely inside it along), resize a node (minimum size enforced), set a node's text, add and remove an edge, bring a node to the front. New ids are 16 lower-case hex characters and unique within the document.
- Queries: topmost node at a world point (a group is only hit where no other node is), nodes intersecting a world rectangle, bounding rectangle of the document, and for an edge its two end points with the side each leaves from (choosing the facing sides when the edge does not name them).
- `History`: undo and redo for a `CanvasDoc`, with a bounded number of steps.

A document that is loaded and saved without edits is JSON-equal to the original.

## olivin-graph-view

```rust
impl GraphView {
    pub fn new(cx: &mut Context<Self>) -> Self;
    pub fn set_graph(&mut self, graph: GraphData, cx: &mut Context<Self>);
    pub fn set_highlighted(&mut self, id: Option<String>, cx: &mut Context<Self>);
    pub fn highlighted(&self) -> Option<&str>;
    pub fn camera(&self) -> Camera;
    pub fn set_camera(&mut self, camera: Camera, cx: &mut Context<Self>);
}
pub enum GraphViewEvent { NodeActivated(String) }

#[derive(Clone, Debug, PartialEq)]
pub struct NodeGroup { pub color: Hsla, pub ids: Vec<String> }
impl GraphView {
    pub fn set_groups(&mut self, groups: Vec<NodeGroup>, cx: &mut Context<Self>);
    pub fn groups(&self) -> &[NodeGroup];
}
```

- `set_groups`: a node whose id is in a group is drawn in that group's colour; in several groups, the first wins. The groups stay when `set_graph` brings a new graph, and apply to nodes that come later. The colours are the caller's: the view does not change them with the theme. Hover and dimming: `docs/design.md`, "Graph".
- `set_graph`: nodes whose `id` was already shown keep their position; a new node starts next to a neighbour. The camera stays, except for the first non-empty graph: the camera follows that one while its layout unfolds, until the layout rests or the user moves the camera. A double-click on the background fits the whole graph again.
- `set_highlighted`: marks one node, e.g. the note open in the editor. `highlighted` returns the id last set, also when the graph has no node of that id (it becomes visible as soon as the node exists).
- `camera` / `set_camera`: what the view shows. `set_camera` counts as the user taking the camera over: the view stops following the layout.
- At rest the view draws every node and edge that is in view. While the picture moves (the layout runs, the user drags, pans or zooms) it may draw fewer edges to stay within one display refresh; which edges are left out does not change from frame to frame.
- `NodeActivated(id)` is emitted when the user clicks a node without dragging it.
- Scrolling zooms about the pointer; a positive pixel delta zooms in. The whiteboard uses the same direction: change both together or neither.

## olivin-whiteboard

```rust
pub fn init(cx: &mut App);
impl WhiteboardView {
    pub fn new(doc: CanvasDoc, cx: &mut Context<Self>) -> Self;
    pub fn doc(&self) -> &CanvasDoc;
    /// The document to save: `doc` with the text of a card or a label that is still being typed.
    pub fn written(&self, cx: &App) -> Cow<'_, CanvasDoc>;
    pub fn set_doc(&mut self, doc: CanvasDoc, cx: &mut Context<Self>);
}
/// `Typing`: the text of an open card or label changed, so `written` did; `doc` and the undo steps did not.
pub enum WhiteboardEvent { Changed, Typing, OpenFile(String) }

impl WhiteboardView {
    pub fn set_file_texts(&mut self, texts: HashMap<String, String>, cx: &mut Context<Self>);
    pub fn add_file_card(&mut self, file: String, cx: &mut Context<Self>);
}
```

- `set_file_texts`: what file cards show. The key is a card's `file` path as written in the document; the value is the text of that file. A file card with a text shows the file name as its title and below it as much of the text as the card has room for; without one it shows the name only. The app sets this after opening a board and whenever those files change. It emits nothing.
- `add_file_card`: a new file card for `file` in the middle of what the view shows, selected, as one undo step; emits `Changed`.
- Keys, besides undo, redo and delete: `shift-1` fits the whole board into the view, `shift-2` the selection, `secondary-a` selects everything.
- `init` binds the whiteboard's keys. The app calls it once at startup.
- `Changed` is emitted once after every user action that changed the document, including undo and redo. `OpenFile(path)` when a file card is double-clicked.
- `set_doc` shows another state of the same board (the file changed on disk): the camera stays, selection and undo history are cleared, `Changed` is not emitted.
- A double-click on a text card edits its text in place; a double-click on the empty background creates a card and edits it. The edit ends with Escape or a click outside the card and is one undo step.

## olivin-editor

```rust
pub fn init(cx: &mut App);
impl Editor {
    pub fn new(text: String, cx: &mut Context<Self>) -> Self;
    pub fn text(&self) -> &str;
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>);
    pub fn move_to_end(&mut self, cx: &mut Context<Self>);
    pub fn move_to(&mut self, offset: usize, cx: &mut Context<Self>);
    pub fn select_all(&mut self, cx: &mut Context<Self>);
    pub fn single_line(text: String, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self;
}
#[non_exhaustive]   // it grows with the editor: match what you need and end with a `_` arm
pub enum EditorEvent { Changed, SaveRequested, OpenLink(Link), OpenUrl(String), EmbedsChanged }

// the files a note shows inside itself
#[derive(Clone, Debug, PartialEq)]
pub enum Embed {
    /// A picture: the file on disk.
    Image(PathBuf),
    /// A note, or one section or block of it: the name to show and the Markdown text.
    Note { name: String, text: String },
    /// Any other file that is there (audio, PDF, a whiteboard): the name to show.
    File { name: String },
}
impl Editor {
    pub fn embeds(&self) -> Vec<Link>;
    pub fn set_embeds(&mut self, embeds: Vec<(Link, Embed)>, cx: &mut Context<Self>);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { LivePreview, Source }
impl Editor {
    pub fn mode(&self) -> Mode;
    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>);
}
```

- Modes: `docs/design.md`, "Editor: Live Preview". An editor made with `new` starts in `LivePreview`. `set_mode` keeps the text, the caret, the selection and the undo history. A `single_line` editor has no modes: `set_mode` does nothing there. The buffer always holds the Markdown source; `text()` returns it in both modes.

- An editor made with `new` reads its text with `olivin_markdown::SyntaxCache`, once per change of the text, and draws it as `docs/design.md`, "Editor" and "Editor: Live Preview", say. One file per kind of block is under `src/blocks/`; the comment at the top of `src/blocks/mod.rs` is the contract between a block and the rest of the editor. In Source mode: a column of at most 700 in the middle of the view, text at `FONT_TEXT`, headings larger by level, markup faint, links underlined, tags and code on patches, quotes with a bar. Every character stays visible and editable. An editor made with `single_line` takes its text size from its parent and fills its width.
- `move_to`: the caret goes to the byte `offset` (clamped to the text, moved back to a character boundary), with no selection, and is scrolled into view. `select_all` selects the whole text. Neither emits anything.
- `single_line`: an input field. One line, no wrapping, no styles; the text scrolls sideways to keep the caret in view; `placeholder` is shown muted while the text is empty. The line stands in the middle of the height the host gives the field, with no margin above it, and it does not scroll up or down. A line break cannot be typed, and pasted line breaks become spaces. Its key context is `Input`, not `Editor`, and `enter`, `escape`, `up`, `down` and `tab` are not bound in it: the view that hosts the field binds those itself. `Changed` is emitted as for any editor.

- `init` binds the editor's keys. The app calls it once at startup.
- `Changed` after every edit by the user, not after `set_text`. `SaveRequested` on `secondary-s`.
- `move_to_end` puts the caret after the last character, with no selection. It emits nothing.
- `OpenLink(link)` when the user clicks a link with the `secondary` modifier held; `link` is the `olivin_core::Link` under the pointer. The editor does not resolve it: the app does, with `LinkIndex::resolve`.
- `OpenUrl(url)` when the user clicks, with the `secondary` modifier held, a link that leaves the vault: a `Link` span of `olivin_markdown::syntax` with a `url`. The app opens it with the system (`App::open_url`).
- Embeds (`docs/design.md`, "Elements": image, embedded note, other embeds). The editor never reads a file of the vault and never resolves a link: the app gives it what its embeds show. `embeds()` is every embed of the text with a target inside the vault (`Link::embed` is true), in the order of the text, each different link once. `set_embeds` gives the content for some of them; a link that is not in the list is drawn as missing (the box with its name), and so is every embed before the first call. `EmbedsChanged` is emitted after an edit by the user that changed what `embeds()` returns, not after `set_text`. A click on the name of an embedded note or on the box of a file emits `OpenLink(link)`; an embed of a picture from the web is not in `embeds()`, and a click on its box emits `OpenUrl(url)`.
- The app's side: after it made an editor for a note, after `EmbedsChanged`, and after a change of the vault's files, it resolves every link of `embeds()` from the note's path (`LinkIndex::resolve`) and calls `set_embeds`: a picture (`avif`, `bmp`, `gif`, `jpeg`, `jpg`, `png`, `svg`, `webp`) as `Image` with its path on disk; a note as `Note` with its text, or with the text of the section `Link::heading` names (from that heading to the next heading of the same or a higher level) or of the block `^id`; any other file, and a target that is not in the vault, as `File`. The code is `crates/olivin/src/embeds.rs` (`resolve`).
- The enum will grow: match the variants you need and ignore the rest with a `_` arm.

## olivin (the app)

A library (`src/lib.rs`) plus a thin binary (`src/main.rs`). One module per concern; each module is one file. `session` and `tree` are finished: their source is their contract.

```rust
// session.rs: an open vault without any UI. Read the source.
// tree.rs: the rows of the file tree. Read the source.

// picker.rs: the screen shown while no vault is open.
impl VaultPicker {
    pub fn new(vaults: Vec<KnownVault>, cx: &mut Context<Self>) -> Self;
    pub fn set_error(&mut self, error: Option<String>, cx: &mut Context<Self>);
}
pub enum PickerEvent { Open(PathBuf) }

// root.rs: the window's root view: picker, then loading, then workspace.
pub struct Launch { pub vault: Option<PathBuf>, pub open: Vec<String>, pub graph: bool }
impl Launch { pub fn from_args(args: impl IntoIterator<Item = String>) -> Self; }
impl Root {
    pub fn new(launch: Launch, window: &mut Window, cx: &mut Context<Self>) -> Self;
    /// As `new`, with the list of known vaults given instead of read from the user's
    /// configuration folder. For tests, which must not read or write the real list.
    pub fn with(launch: Launch, registry: VaultRegistry, window: &mut Window, cx: &mut Context<Self>) -> Self;
}

// workspace.rs: an open vault on screen: header with tabs, ribbon, sidebar, view header, document, status box.
impl Workspace {
    pub fn new(session: Session, warnings: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self;
    pub fn open_path(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>);
    pub fn open_graph(&mut self, window: &mut Window, cx: &mut Context<Self>);
    pub fn save_all(&mut self, cx: &mut Context<Self>);
}
pub enum WorkspaceEvent { CloseVault, ReloadVault, CloseWithoutSaving { quit: bool } }

// sidebar.rs: toolbar of icon buttons, file tree, foot with the vault name.
impl Sidebar {
    pub fn new(vault_name: String, entries: Vec<Entry>, cx: &mut Context<Self>) -> Self;
    pub fn set_entries(&mut self, entries: Vec<Entry>, cx: &mut Context<Self>);
    pub fn set_active(&mut self, path: Option<VaultPath>, cx: &mut Context<Self>);
}
impl Sidebar {
    pub fn begin_rename(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>);
    pub fn set_board_open(&mut self, open: bool, cx: &mut Context<Self>);
}
pub enum SidebarEvent {
    Open(VaultPath), NewNote, NewCanvas, OpenGraph, CloseVault,
    Rename { from: VaultPath, name: String }, Delete(VaultPath),
    NewNoteIn(Option<VaultPath>), NewFolderIn(Option<VaultPath>), AddToBoard(VaultPath),
}

// tabs.rs: the tab bar. It shows what it is given; the workspace owns the tabs.
pub struct TabLabel { pub title: String, pub dirty: bool, pub icon: Option<IconName> }
impl TabBar {
    pub fn new(cx: &mut Context<Self>) -> Self;
    pub fn set_tabs(&mut self, tabs: Vec<TabLabel>, active: Option<usize>, cx: &mut Context<Self>);
}
pub enum TabBarEvent { Activate(usize), Close(usize), Move { from: usize, to: usize }, NewNote }

// links.rs: the links of the open note, at the right edge of the workspace.
impl LinksPanel {
    pub fn new(cx: &mut Context<Self>) -> Self;
    pub fn set_links(&mut self, note: Option<VaultPath>, backlinks: Vec<VaultPath>, outgoing: Vec<VaultPath>, cx: &mut Context<Self>);
}
pub enum LinksPanelEvent { Open(VaultPath) }

// switcher.rs: find a file by typing part of its name. Shown over the workspace.
pub fn init(cx: &mut App);
impl Switcher {
    pub fn new(cx: &mut Context<Self>) -> Self;
    pub fn set_matches(&mut self, matches: Vec<FileMatch>, cx: &mut Context<Self>);
}
pub enum SwitcherEvent { Query(String), Open(VaultPath), Create(String), Dismiss }

// search_panel.rs: full-text search. Shown in place of the file tree.
pub fn init(cx: &mut App);
impl SearchPanel {
    pub fn new(cx: &mut Context<Self>) -> Self;
    pub fn set_results(&mut self, results: Vec<SearchResult>, cx: &mut Context<Self>);
}
pub enum SearchPanelEvent { Query(String), Open { path: VaultPath, offset: usize }, Dismiss }

// live.rs: changes made on disk by other programs, delivered on the UI thread.
pub fn watch(vault: &Vault, cx: &mut App, on_events: impl FnMut(Vec<VaultEvent>, &mut App) + 'static) -> Result<LiveVault, VaultError>;
pub fn coalesce(events: Vec<VaultEvent>) -> Vec<VaultEvent>;
pub fn disk_change(open_text: &str, dirty: bool, disk_text: &str) -> DiskChange;
pub enum DiskChange { Ignore, Reload, Conflict }
```

- Command line: `olivin [vault folder] [vault path of a file to open | --graph]…`. `Launch::from_args` gets the arguments without the program name.
- `Root`: `Launch::vault` opens that vault at once; otherwise the picker is shown. `Session::load` runs off the UI thread. After loading, `Launch::open` goes to `Workspace::open_path` and `Launch::graph` to `Workspace::open_graph`.
- `Workspace::save_all` writes every unsaved tab now. `Root` calls it before the vault or the window closes. While text is still unsaved after it, the window does not close: it comes to the front and asks (`close_question.rs`), with the first file and the reason, how many more there are, and the answers "Cancel" (marked at first, also `escape`) and "Close without saving".
- `Sidebar` owns which folders are expanded. `set_entries` keeps that state and the scroll position. `set_active` marks one row, expands its parent folders and scrolls it into view.
- Sidebar menu: a click with the right mouse button on a row opens a small menu at the pointer. On a file: Rename, Delete, and "Add to whiteboard" while `set_board_open(true)`. On a folder: New note here, New folder here, Rename, Delete. On the empty space below the rows: New note, New folder. A choice emits the event (`NewNoteIn(None)` / `NewFolderIn(None)` for the vault root) and closes the menu; so does a click elsewhere or `escape`, without an event.
- Sidebar rename: Rename, or `begin_rename`, turns the row into an input field holding the name without its extension, all of it selected. `enter` emits `Rename { from, name }` with the trimmed text, if it is not empty and not the old name; `escape` or a click elsewhere ends it without an event. The sidebar does not check the name and does not touch the vault: the workspace does, and reports a refusal in the status bar.
- `Switcher`: an input field and below it the matches it was last given, each one a row: file name without `.md` with the matched characters marked, the folder muted. Every change of the field emits `Query(text)`, and so does the moment the switcher is shown; the workspace answers with `set_matches`. `down` / `up` move the marked row and wrap around; `enter` emits `Open` for the marked row, or `Create(text)` when there is no match and the text is not blank; `shift-enter` always emits `Create(text)` for a text that is not blank; a click on a row emits `Open`; `escape` emits `Dismiss`.
- `SearchPanel`: an input field, a line with the number of notes found, and the results as rows of one height: for each note a row with its name, folder and the count of matches, then one row for each of its line hits with the matches marked. Every change of the field emits `Query(text)`; the workspace answers with `set_results`. A click on a note row emits `Open { path, offset: 0 }` and folds or unfolds the line rows of that note (all are unfolded after a new query), on a line row `Open { path, offset: the line's offset }`. `down` / `up` move the marked row, `enter` opens it, `escape` emits `Dismiss`.
- `TabBar` events carry the index into the list last given to `set_tabs`. `NewNote` comes from the button after the last tab. `Move`: the user dragged the tab `from` to another place; `to` is the index it has afterwards.
- The look of every view is `docs/design.md`, "Window". The names tests click by (`debug_selector`) are part of the contract: `header-left`, `files-toggle`, `search-toggle`, `links-toggle`, `splitter-left`, `splitter-right`, `tab-N-label`, `tab-N-close`, `ribbon-switcher`, `ribbon-graph`, `ribbon-whiteboard`, `ribbon-theme`, `nav-back`, `nav-forward`, `breadcrumb`, `editor-mode`, `document`, `status`; in the sidebar `New note`, `New folder`, `New whiteboard`, `Graph`, `Collapse all`, `Close vault`, `row-N`; in the picker `app-icon`, `app-title`, `open folder`, `vault <path>`; in the links panel `backlinks-heading`, `links-heading`, `backlinks-count`, `links-count`, `no-note`; in the graph controls `graph-controls`, `graph-controls-close`, `graph-tags`, `graph-unresolved`, `graph-orphans`, `graph-attachments`, `graph-vault`, `graph-note`, `graph-depth-N`, `graph-centre`, `graph-controls-box` for the open box, and for the groups `graph-new-group`, `graph-group-N-color`, `graph-group-N-term`, `graph-group-N-remove`, `graph-group-N-hue-<name>` (N from 0, the names of `Hue::as_str`).
- Settings: `<config dir>/olivin/settings.json` holds `{"theme": "system" | "dark" | "light", "sidebar_width": 260, "links_width": 240, "editor_mode": "live" | "source"}`; a missing or broken file means `system` and the default widths, and a width below 180 counts as 180; there is no largest width. The widths are written when a splitter is released or double-clicked. A save reads the file again and writes only the values this window changed since it last read or wrote it, and those the file lacks; every other value stays, also one Olivine does not know. The file is written through a temporary file and a rename. A file that is no JSON object is kept as `settings.json.broken-N`, and the status bar says so. The other open windows take over a saved change, except the widths and the tab on the right, which belong to each window.
- Theme mode: `Root::new` reads it and calls `olivin_ui::set_theme_mode`; `Root::with` neither reads nor writes it. The window passes a change of the system's appearance to `olivin_ui::system_appearance_changed`. The action `ToggleTheme` goes System → Dark → Light → System, applies the mode and saves it.
- The app icon: `crates/olivin/assets/app-icon-256.png` is built into the program and shown in the picker. The program file gets its icon on Windows from `build.rs` (resource 1, `assets/app-icon/olivin.ico`); macOS and Linux get theirs from `packaging/` (an app bundle, a desktop entry). The window's application id is `olivin`.
- Graph groups: a group is a search term (`olivin_index::Query`) and a `Hue`. The groups of a vault are in `<vault>/.olivin/graph.json` as `{"groups": [{"query": "path:Projects", "color": "blue"}]}`; a missing or broken file means no groups, an unknown colour name the first hue. `Session::matching(&Query)` gives the files that match: notes by name, path, text and tags, other files by their path. After every change of the groups, of the vault's files or of the theme, the workspace gives the graph view the node ids of each group with the colour `theme.hue(…)`; tag nodes and nodes of missing notes are in no group.
- History: every time another tab becomes active its target goes onto a history, every one of them; going back and then opening something else drops the forward part. `GoBack` and `GoForward` activate the tab of the target, or open the file again if its tab was closed, and skip a target whose file is gone.
- Status box: for a note the number of backlinks, words (runs of non-whitespace) and characters; for a whiteboard its cards; for the graph its nodes and links. A message (a warning, a file moved to the trash) stands before them.
- Graph controls (`graph_bar.rs`): closed at first, one button; open, a box with a switch for tags, unresolved links, orphans and attachments, the choice between the whole vault and the open note, and the depth for the note: 1, 2, 3, and "+" for one more, as deep as the user wants. The workspace draws them over the top right corner of the graph.
- `LinksPanel` shows two sections for `note`, "Linked mentions" (the notes that link to it) and "Outgoing links" (the files it links to), each with its count as a badge; a click on a row emits `Open`, a click on a heading folds or unfolds its rows. With no note it says so.
- Keys of the workspace, wherever the focus is inside it: `secondary-n` new note, `secondary-shift-n` new whiteboard, `secondary-w` close the active tab, `secondary-g` the graph, `secondary-1` … `secondary-8` the tab of that number and `secondary-9` the last one, `secondary-alt-right` / `secondary-alt-left` the next / previous tab (wrapping), `secondary-shift-l` show or hide the links panel, `secondary-shift-g` the whole vault or the open note's surroundings in the graph, `secondary-o` the quick switcher, `secondary-shift-f` the search, `secondary-shift-t` the theme mode, `secondary-e` Live Preview or Source mode for all notes (kept in the settings), `secondary-[` / `secondary-]` back / forward in the history, `f2` rename the open file. `secondary-q` saves everything and quits the app; it stops at the first window with text that cannot be saved, which asks as for a close, and goes on after "Close without saving".
- `watch`: dropping the `LiveVault` stops watching. Events that arrive close together are delivered as one batch, already passed through `coalesce`.
- `coalesce`: for each path only its last event survives, in the order of those last events; a batch that contains `Rescan` becomes `[Rescan]`.
- `disk_change`: equal texts: `Ignore` (the app's own save came back). Different and not dirty: `Reload`. Different and dirty: `Conflict` (keep the user's text and tell them).
- Environment: `OLIVIN_QUIT_AFTER=<seconds>` makes the app quit by itself and not take focus (for scripted checks). `OLIVIN_PERF=1` prints timings to stderr.

---

# Stage 5: core features

What is added to each crate in this stage. A part marked **(wave 2)** is not built yet; it is here so the parts
built now fit it. Two rules hold for all of it, and both come from what users of other tools report:

- **A note is plain Markdown, and only the user changes it.** Nothing the app needs for itself is written into a
  note: no ids on every block, no fold state, no timestamps. A block id (`^id`) is written only when the user asks
  for a link to that block. What the app keeps about a vault is in `<vault>/.olivin/`.
- **The index is a cache.** Everything in it can be built again from the files.

## olivin-markdown: properties

```rust
// properties.rs: the front matter of a note as typed properties.
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValue {
    Text(String),
    List(Vec<String>),
    Number(f64),
    Checkbox(bool),
    Date(String),       // YYYY-MM-DD, as written
    DateTime(String),   // YYYY-MM-DDTHH:mm or YYYY-MM-DDTHH:mm:ss (a space in place of the T is read too), as written
    /// What is none of these (a mapping, a list of mappings, a block scalar): its YAML source, kept as it is.
    Other(String),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Property { pub key: String, pub value: PropertyValue, pub range: Range<usize> }
pub fn properties(text: &str) -> Vec<Property>;
// `Edit` is `olivin_core::Edit { range, text }`: replace `range` of the note's text by `text`.
pub fn set_property(text: &str, key: &str, value: &PropertyValue) -> Edit;
pub fn remove_property(text: &str, key: &str) -> Option<Edit>;
pub fn rename_property(text: &str, from: &str, to: &str) -> Option<Edit>;
```

- The front matter is what `parse` takes as front matter. `properties` gives its top-level entries in source order;
  `Property::range` is the bytes of the entry: its `key:` line and every line that belongs to it, with their line
  ends. A note without front matter has no properties.
- Types, as Obsidian's "Properties" page lists them. A scalar `true` or `false` is a `Checkbox`; a number is a
  `Number`; a date is a `Date`, with a time a `DateTime`; any other scalar is `Text`, without its quotes and with
  its escapes resolved. A flow list (`[a, b]`, also over several lines) or a block list (`- a` lines) of scalars is a `List`. The keys `tags`,
  `aliases` and `cssclasses` are always a `List`: a scalar there is a list of one, and `tags: a, b` is the two tags
  `a` and `b`. Everything else is `Other`. A flow list that holds a list or a mapping (`[{a: 1}]`, `[[a, b], c]`, the
  unquoted `[[Link]]`) is `Other`: the reader does not flatten what it cannot give back.
- `set_property`: an entry with that key is replaced, and every other byte of the note stays as it is: the other
  entries, their order, comments, nested values, the text below. A new key is added after the last entry. A note
  without front matter gets one at its start. Written forms: `Text` bare when YAML reads it back as the same text,
  else in double quotes; a `List` as a block list (`key:` and one `  - item` line per item), an empty one as
  `key: []`; a `Number` in its shortest form; `true` and `false`; `Other` as given.
- The writer never writes what the reader would give back as another type. For `tags`, `aliases` and `cssclasses`
  a value that is no `List` is written as a list of one. A `Number` that is not finite, and a `Date` or `DateTime`
  whose text is no date, are written as quoted text and read back as `Text`. The law below holds for every value
  the reader can give back.
- `remove_property`: the entry goes; when it was the last one the front matter goes with its two fences.
  `rename_property`: only the key changes. Both are `None` when no entry has the key.
- Law, tested with generated values: after `set_property(text, key, value)` is applied, `properties` gives
  `value` for `key` and what it gave before for every other key, and the text after the front matter is the same
  bytes.

## olivin-markdown: blocks

```rust
// blocks.rs: the blocks of a note: what `[[Note#^id]]` names, and what a mention of a note shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind { Heading(u8), Paragraph, ListItem, Quote, Callout, Code, Table, Math, Rule, FrontMatter, Other }
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    /// The block without what it holds: a list item without the items below it, a heading's line.
    pub own: Range<usize>,
    /// The block with all it holds: a list item with the items below it, a heading with its section
    /// (up to the next heading of the same or a higher level).
    pub whole: Range<usize>,
    /// The block this one is in: the item above a nested item, the heading whose section it is in.
    pub parent: Option<usize>,
    /// The block id at its end, without the `^`.
    pub id: Option<String>,
}

pub fn blocks(text: &str) -> Vec<Block>;                                   // in source order; a parent is before its children
pub fn block_at(blocks: &[Block], offset: usize) -> Option<usize>;          // the innermost block whose `whole` holds the offset
pub fn block_by_id(blocks: &[Block], id: &str) -> Option<usize>;            // ids are compared without case
pub fn section(text: &str, blocks: &[Block], heading: &str) -> Option<usize>;   // the heading with that text, as `[[Note#Heading]]` finds it
pub fn crumbs(text: &str, blocks: &[Block], index: usize) -> Vec<String>;   // the parents of a block, outermost first
// The same three with a `Syntax` that is already read (the editor and the app have one): no second reading.
pub fn blocks_of(text: &str, syntax: &Syntax) -> Vec<Block>;
pub fn section_of(text: &str, syntax: &Syntax, blocks: &[Block], heading: &str) -> Option<usize>;
pub fn crumbs_of(text: &str, syntax: &Syntax, blocks: &[Block], index: usize) -> Vec<String>;
pub fn id_edit(text: &str, block: &Block, id: &str) -> Edit;                // gives the block the id
```

- Blocks are built on `syntax` (`Syntax::lines`, their kinds and prefixes), not on a second reading of Markdown:
  what is a list item, a quote or code there is one here. Ranges are whole lines with their line ends, except that
  the last line of a note may have none. Blank lines between blocks belong to no block's `own`; a `whole` ends after
  the last line that is not blank. A fenced block (code between its fences, math between its `$$` lines, the front
  matter) holds every line from its first to its last, blank ones too, and its `own` is its `whole`.
- Block ids follow Obsidian's help, "Internal links", "Link to a block in a note": `^` and then letters, digits
  and `-`, at the end of the block's last line after a space; for a block that cannot carry it on its own line (a
  quote, a callout, a code block, a table, a math block) on a line of its own below the block, with a blank line
  between. `id_edit` writes those two forms. A block that has an id keeps it: `id_edit` is then an empty edit.
  It is an empty edit too for a block that cannot carry an id: the front matter, a rule, a heading (a heading is
  linked by its text) and `Other`. An id on a line of its own under a list belongs to the last item of the list.
  A block that starts on the marker line of a list item (`- ` and then a fence) is part of that item's `own`.
- `crumbs`: for each parent its first line as plain text: no `#`, no list marker, no task box, no block id, links
  as their shown text.
- `section` takes `Heading` and `Heading#Subheading` (each part searched inside the section of the part before).
- `section` compares as link resolution does: without case, and the characters a link cannot hold (`#`, `|`, `^`,
  `:`, `%%`, `[[`, `]]`) left out on both sides.

## olivin-index: tags, titles, mentions

```rust
// tags.rs
#[derive(Clone, Debug, PartialEq)]
pub struct TagCount { pub tag: String, pub notes: u32 }
impl LinkIndex {
    pub fn tags(&self) -> Vec<TagCount>;
    pub fn tagged(&self, tag: &str) -> Vec<&VaultPath>;
    pub fn title(&self, path: &VaultPath) -> Option<&str>;
    pub fn aliases(&self, path: &VaultPath) -> &[String];
    pub fn headings(&self, path: &VaultPath) -> &[Heading];
    /// The links a note writes, in source order, with their ranges in the text it was last parsed from.
    pub fn links(&self, path: &VaultPath) -> &[Link];
    pub fn link_text(&self, to: &VaultPath, from: &VaultPath) -> String;
}
// mentions.rs
impl SearchIndex {
    pub fn unlinked_mentions(&self, names: &[&str], of: &VaultPath, limit: usize) -> Vec<SearchResult>;
}
```

- `SearchIndex` is `Clone`, `Send` and `Sync`. A clone is a view of the index as it is at that moment: it shares
  the texts (none is copied; about 1 ms for 10,000 notes), and a later `set`, `remove` or `set_tags` on either does
  not change the other. It is how a walk over every text (`search`, `unlinked_mentions`) runs off the main thread:
  clone on the main thread, search in a background task.

- `tags`: every tag of the vault without its `#`, and every parent of a nested tag (`a` for `a/b`), sorted by name
  without case. `notes` counts the notes that have the tag or a tag below it, each note once. Tags that differ only
  in case are one tag, spelled as first met in path order. `tagged` gives those notes, sorted.
- `title`, `aliases`, `headings`: what the `ParsedNote` last given for the path said; nothing for a path that is not
  a note.
- `link_text`: the shortest target that `resolve(target, from)` takes to `to`: the file name without `.md` when
  that is enough, else the path from the vault root. Other files keep their extension.
- `unlinked_mentions`: the notes other than `of` whose text holds one of `names` (the name of a note and its
  aliases) as whole words, without case, outside a link (`[[…]]`, `[…](…)`), outside code and outside front matter.
  The result has the form of `search`: per note its line hits with the ranges of the matches. Made for a keystroke
  as `search` is.

## olivin-vault: configuration, attachments, dates, templates

```rust
// config.rs: what a vault keeps about itself, in `<vault>/.olivin/config.json`.
#[derive(Clone, Debug, PartialEq)]
pub enum AttachmentPlace { VaultRoot, Folder(VaultPath), SameFolder, Subfolder(String) }   // default VaultRoot
#[derive(Clone, Debug, PartialEq)]
pub enum NewNotePlace { VaultRoot, SameFolder, Folder(VaultPath) }                          // default VaultRoot
#[derive(Clone, Debug, PartialEq)]
pub struct DailyNotes { pub format: String, pub folder: Option<VaultPath>, pub template: Option<VaultPath>, pub open_at_start: bool }
#[derive(Clone, Debug, PartialEq)]
pub struct Templates { pub folder: Option<VaultPath>, pub date_format: String, pub time_format: String }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VaultConfig { pub attachments: AttachmentPlace, pub new_notes: NewNotePlace, pub daily: DailyNotes, pub templates: Templates }
impl VaultConfig {
    pub fn load(vault: &Vault) -> Self;
    pub fn read(vault: &Vault) -> Result<Option<Self>, VaultError>;   // None: no file or an empty one; an error: no JSON
    pub fn save(&self, vault: &Vault) -> Result<(), VaultError>;
    pub fn save_changes(&self, before: &Self, vault: &Vault) -> Result<Self, VaultError>;
}

impl Vault {
    pub fn read_bytes(&self, path: &VaultPath) -> Result<Vec<u8>, VaultError>;
    pub fn write_bytes(&self, path: &VaultPath, bytes: &[u8]) -> Result<(), VaultError>;
    pub fn attachment_path(&self, note: &VaultPath, name: &str, place: &AttachmentPlace) -> Result<VaultPath, VaultError>;
    pub fn import_file(&self, file: &Path, note: &VaultPath, place: &AttachmentPlace) -> Result<VaultPath, VaultError>;
    pub fn templates(&self, folder: &VaultPath) -> Result<Vec<VaultPath>, VaultError>;
}

// dates.rs: dates and times as Obsidian's settings write them (Moment.js format tokens).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date { pub year: i32, pub month: u8, pub day: u8 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment { pub date: Date, pub hour: u8, pub minute: u8, pub second: u8 }
pub fn now() -> Moment;                                        // the local time of this computer
pub fn format(moment: &Moment, pattern: &str) -> String;
pub fn parse_date(text: &str, pattern: &str) -> Option<Date>;
impl Date { pub fn weekday(self) -> u8; pub fn plus_days(self, days: i32) -> Date; }   // 1 Monday … 7 Sunday

// daily.rs
pub fn daily_note_path(daily: &DailyNotes, date: Date) -> Option<VaultPath>;
pub fn daily_note_date(daily: &DailyNotes, path: &VaultPath) -> Option<Date>;

// templates.rs
pub fn fill(template: &str, title: &str, now: &Moment, templates: &Templates) -> String;
```

- `VaultConfig`: defaults are Obsidian's: attachments and new notes in the vault root, daily notes named
  `YYYY-MM-DD` in the vault root without a template, `date_format` `YYYY-MM-DD`, `time_format` `HH:mm`. A missing
  or broken file, or a broken value in it, means the default for what is missing or broken. `save` writes the
  file whole and creates `.olivin/`. Keys of the file that this version does not know are kept by `save`.
  `save_changes` reads the file again, puts in only what differs between `before` and `self`, and gives the result:
  what Git or a sync service brought in the meantime stays. It is an error when the file is no JSON; then nothing
  is written.
- `write_bytes` is atomic as `write` is. `attachment_path`: the free place for a new attachment of `note` named
  `name` (a file name with its extension): in the folder `place` means; when the name is taken, `name 1.ext`,
  `name 2.ext`, … It creates nothing. `import_file` copies a file from anywhere on the disk to that place and
  gives the path it has in the vault.
- `format` reads the Moment.js tokens `YYYY YY Q MMMM MMM MM M Do DD D DDDD DDD dddd ddd dd d E WW W GGGG HH H hh h
  mm m ss s A a` and text in square brackets as it is; every other character is written as it is. Month and day
  names are English. `parse_date` is its reverse for the tokens `YYYY MM M DD D` and literal characters, and
  `None` for a text that does not fit or a date that does not exist.
- `daily_note_path`: `folder` + `format(date)` + `.md`; a `/` in the format makes folders, as in Obsidian
  ("Automatic subfolders"). `None` when that is no valid vault path. `daily_note_date` is its reverse.
- `fill`: `{{title}}`, `{{date}}`, `{{time}}`, `{{date:FORMAT}}`, `{{time:FORMAT}}`, as Obsidian's "Templates"
  page says; `{{time:…}}` takes date tokens too. What is not one of these stays as it is.
- `templates`: the notes below `folder`, sorted by path; an empty list when the folder is not there.

## olivin-editor: find and replace in a note

```rust
impl Editor {
    pub fn find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>);
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>);
}
```

- `docs/design.md`, "Find bar". `find(false, …)` shows the bar with the find field, `find(true, …)` with the
  replace row too; the find field gets the selected text when the selection is inside one line, then the focus.
  Keys in the context `Editor`: `secondary-f` find; `secondary-alt-f` and `secondary-h` replace. In the bar:
  `enter` the next match, `shift-enter` the previous one, `escape` closes the bar and gives the focus back to
  the text.
- Matches are found in the Markdown source, without case unless the case button is on, with a whole-word button
  beside it. They are found again after every change of the text or of the field. All matches have `highlight`
  behind them; the current one is the selection. The bar says "3 of 17", or "No results".
- Replace puts the replace text in place of the current match and goes to the next one; Replace all does all in
  one step of undo. Neither does anything without a match.
- A `single_line` editor has no find bar.

## olivin-editor: suggestions while typing

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuggestKind {
    /// `[[query`: a file to link.
    Link,
    /// `![[query`: a file to embed.
    Embed,
    /// `[[target#query`: a heading of the note `target` (empty: this note).
    Heading { target: String },
    /// `[[target#^query` or `[[target^query`: a block of that note.
    Block { target: String },
    /// `#query`: a tag.
    Tag,
    /// `/query` at the start of a line or after a space: a command.
    Command,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestRequest { pub kind: SuggestKind, pub query: String }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion { pub label: String, pub detail: Option<String>, pub insert: String }

pub enum EditorEvent { /* … */ Suggest(Option<SuggestRequest>), Command(String) }
impl Editor {
    pub fn set_suggestions(&mut self, request: &SuggestRequest, items: Vec<Suggestion>, cx: &mut Context<Self>);
}
```

- After an edit or a move of the caret the editor works out whether the caret stands in one of the six places.
  When the request is another than the last one it emits `Suggest(Some(request))`; when the caret has left such a
  place it emits `Suggest(None)` once and closes its list. The app answers with `set_suggestions`; an answer for a
  request that is no longer the current one is dropped. The editor never reads the vault.
- `docs/design.md`, "Suggestions". With the list open: `up`, `down` move, `enter` and `tab` take the chosen row,
  `escape` closes the list until the request changes; a click takes a row. Every other key works as without the
  list.
- Taking a row writes it out in full and puts the caret behind it: `[[insert]]`, `![[insert]]`,
  `[[target#insert]]`, `[[target#^insert]]`, `#insert` and a space. A `]]` that already stands behind the caret
  is not written twice. For `Command` the `/query` is removed and `Command(insert)` is emitted: the app runs the
  command with that id.
- Typing the second `[` of `[[` writes `]]` behind the caret.
- Not in code, not in front matter, and never in a `single_line` editor.

## olivin-editor: passages

A passage is a part of another note that is shown inside this editor and edited there. The two uses are the
embedded note and the mentions at the foot of a note.

```rust
/// One block of another note that links to this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    /// The app's name for the block: it comes back in the events.
    pub id: String,
    /// The note the block is in, as shown: mentions that follow each other with the same `source` are one group.
    pub source: String,
    /// The blocks above it in its note, outermost first.
    pub crumbs: Vec<String>,
    /// The Markdown of the block.
    pub text: String,
}
pub enum EditorEvent { /* … */ EmbedEdited { link: Link, text: String }, MentionEdited { id: String, text: String }, OpenMention(String) }
impl Editor {
    pub fn set_mentions(&mut self, mentions: Vec<Mention>, cx: &mut Context<Self>);
}
```

- `docs/design.md`, "Passages". The text of an `Embed::Note` is edited where it is shown: a click in its box puts
  the caret there, and it is edited as the note around it is, in the mode of the editor. After every change the
  editor emits `EmbedEdited` with the link of the embed and the whole new text of the passage; the app writes it
  to the note it came from.
- Mentions: below the last line of the note the editor shows "Linked mentions" with what `set_mentions` gave, in
  the order given. Each mention is a passage; a change emits `MentionEdited`. A click on the row of a group emits
  `OpenMention` with the id of its first mention. No mentions: no section.
- A passage has its own undo history, and its text is no part of `text()`. `escape` in a passage gives the focus
  back to the note. A passage shows the embeds of its own text as links: passages do not nest.
- `set_embeds` and `set_mentions` while a passage is being edited: the passage that has the focus keeps its text
  and its caret when the text given for it is the text it has; another text replaces it, with the caret kept in
  bounds.
- A `single_line` editor has no passages.

## olivin (the app): commands

```rust
// commands.rs: every command of the app, in one table.
pub struct Command {
    pub id: &'static str,          // "file:new-note"; never changes once released: settings files name it
    pub title: &'static str,       // "New note"
    pub key: Option<&'static str>, // the default key, "secondary-n"
    pub action: fn() -> Box<dyn Action>,
}
pub fn all() -> &'static [Command];
pub fn find(id: &str) -> Option<&'static Command>;
pub fn bindings(hotkeys: &BTreeMap<String, Option<String>>) -> Vec<KeyBinding>;

// palette.rs: run a command by typing part of its name. Shown over the workspace.
impl Palette {
    pub fn new(cx: &mut Context<Self>) -> Self;
    pub fn set_rows(&mut self, rows: Vec<PaletteRow>, cx: &mut Context<Self>);
}
pub struct PaletteRow { pub id: &'static str, pub title: &'static str, pub key: Option<String>, pub positions: Vec<usize> }
pub enum PaletteEvent { Query(String), Run(&'static str), Dismiss }
```

- Every action of `keys.rs` is a row of the table, and the keys and the menu bar are made from the table: there is
  no second list. Ids follow Obsidian's (`file:new-note`, `app:toggle-theme`, `command-palette:open`,
  `switcher:open`, `global-search:open`, `graph:open`, `workspace:close`, `editor:toggle-source`).
- Settings: `settings.json` gets `"hotkeys": {"<command id>": "<key>" | null}`. A key there replaces the default
  key of the command, `null` takes the default away. An id no command has and a key gpui cannot read are skipped
  and kept in the file.
- `Palette`: `secondary-p` (o: "Command palette"). It works as the quick switcher does, with the same look: a
  field, the commands that match (fuzzy, `olivin_index::match_names`), the commands used last first while the field
  is empty, the key of a command at the right end of its row. `enter` or a click emits `Run`; the workspace
  closes the palette, gives the focus back to what had it and then runs the command.
- **(wave 2)** The commands of the editor (find, replace, the suggestions' slash commands) join the table and go to the editor that has the focus.

## olivin (the app): right panel

- The right panel has a strip of tabs at its top (`docs/design.md`, "Right panel"): Links and Outline now; Tags and
  Properties **(wave 2)**. The tab is kept in the settings file as `"right_tab": "links" | "outline"`.
- `outline.rs`: `Outline::set_headings(note: Option<VaultPath>, headings: Vec<Heading>, cx)` and
  `OutlineEvent::Jump(usize)` with the offset of the heading. It shows the headings of the open note as a tree by
  level; a click puts the caret on the heading (`Editor::move_to`) and gives the focus to the note. The workspace
  gives it the headings of the text in the editor, not of the file on disk, at most 300 ms after a change.

## olivin (the app): moving files in the tree

- `SidebarEvent::Move { from: VaultPath, into: Option<VaultPath> }`: the user dropped the row `from` on the folder
  `into` (`None`: the vault root). The workspace moves the file or folder as a rename does (`Session::rename`), so
  links follow, and reports a name that is taken.
- A row is dragged after the pointer moved 4 pixels with the button down. A folder is no target for itself, for
  what is inside it, or for what is already in it. `docs/design.md`, "File tree: drag and drop".

## Stage 5, wave 2

Built on the parts above. Each of these is one worker's task.

### olivin-editor: what a host needs to drive it

```rust
impl Editor {
    pub fn cursor(&self) -> usize;                           // the caret, a byte offset of `text()`
    pub fn selection(&self) -> Range<usize>;                 // empty at the caret when nothing is selected
    pub fn edit(&mut self, edit: &Edit, cx: &mut Context<Self>) -> bool;
    pub fn insert(&mut self, text: &str, cx: &mut Context<Self>);
    pub fn scroll_top(&self) -> f32;
    pub fn set_scroll_top(&mut self, top: f32, cx: &mut Context<Self>);
}
pub enum EditorEvent { /* … */ Pasted(Attachment), Dropped(Vec<PathBuf>) }
pub struct Attachment { pub name: String, pub bytes: Vec<u8> }   // a picture from the clipboard: `Pasted image.png`
```

- `edit` applies an `olivin_core::Edit` as one step of undo, keeps the caret at the same text (moved by what the
  edit added or removed before it), emits `Changed`, and is `false` (nothing done) when the range does not fit:
  its two ends must be grapheme boundaries of the text, which is stricter than `Edit::apply`, or the edit is empty.
  `insert` replaces the selection, as typing does.
- `Pasted`: the clipboard held a picture and no text. `Dropped`: files from outside the app were dropped on the
  text; the caret is put where they were dropped. The app writes the files into the vault and calls `insert` with
  the links. The editor writes nothing to disk.
- `scroll_top` and `set_scroll_top`: so a note that is opened again is where it was left.

### olivin-editor: commands for formatting and for lists

```rust
// format.rs
pub struct EditorCommand { pub id: &'static str, pub title: &'static str, pub key: Option<&'static str>, pub action: fn() -> Box<dyn Action> }
pub fn commands() -> &'static [EditorCommand];      // every command of the editor that a palette or a hotkey list can show
```

| Command (`id`) | Default key | What it does |
|---|---|---|
| `editor:toggle-bold`, `-italics`, `-strikethrough`, `-highlight`, `-code`, `-comments` | `secondary-b`, `secondary-i`, none, none, none, `secondary-/` | Puts `**`, `*`, `~~`, `==`, `` ` ``, `%%` round the selection, or takes them off when they are there. |
| `editor:insert-link` | `secondary-k` | `[selection]()` with the caret between the parentheses; for a selected URL `[](url)` with the caret between the brackets. |
| `editor:toggle-checklist-status` | `secondary-l` | Per line: no list item → `- [ ] line`; an item without a box gets one; `[ ]` → `[x]` → `[ ]`. |
| `editor:set-heading-1` … `-6`, `editor:remove-heading` | none | Per line: that heading level in place of the one it has; the same level again takes it off. |
| `editor:toggle-bullet-list`, `-numbered-list`, `-blockquote` | none | Per line: the marker on or off; a numbered list counts on from the line above. |
| `editor:swap-line-up`, `-down` | `alt-up`, `alt-down` | Moves the lines of the selection one line; a list item moves with the items below it, past its neighbour with the items below that. |
| `editor:delete-line`, `editor:duplicate-line` | `secondary-shift-k`, none | The lines the selection touches. |
| `editor:open-search`, `editor:open-search-replace` | `secondary-f`, `secondary-h` | The find bar. |

- The keys `secondary-b` and `secondary-shift-k` are on Obsidian's help page "Editing shortcuts"; the other keys
  and all ids are chosen here. Every key can be changed by the app (wave 3: the editor's commands in the app's
  table).
- Toggling a mark: with a selection the marks go round it, or come off when the selection has them directly
  inside or directly outside; without one they go round the word at the caret, or as an empty pair with the
  caret inside. Italic and bold do not confuse each other: `**word**` made italic is `***word***`. A selection
  over several lines gets one pair per line that is not blank.
- Each command is one step of undo and emits `Changed` once. The selection afterwards covers the same text.
- Copy and cut without a selection take the line of the caret with its line end. `alt-backspace` and
  `alt-delete` delete the word before and after the caret.
- A single-line editor has none of these but the two word deletes.

### olivin-editor: what a host learns of a row that was taken and of a link in a passage

```rust
pub enum EditorEvent {
    /* … */
    /// A row of the suggestions was taken and written into the text: the request it answered and the row.
    /// Emitted after `Changed`. Not for `Command` rows: those emit `Command`.
    SuggestionTaken { request: SuggestRequest, suggestion: Suggestion },
    /// A link inside a passage was followed. In place of `OpenLink`, which stays for the links of the note itself.
    OpenLinkFrom { link: Link, from: PassageSource },
}
/// The passage an event came from: an embed, by the link that embeds it, or a mention, by its id.
#[derive(Clone, Debug, PartialEq)]
pub enum PassageSource { Embed(Link), Mention(String) }
```

- The app resolves a link of `OpenLinkFrom` from the note the passage shows, not from the note it is shown in.
- A picture whose file could not be read or decoded is tried again when `set_embeds` is called again for it, and a
  picture whose file changed is drawn anew then: no failed load and no old picture is kept for the life of the
  window.

### olivin-editor: folding

A heading and a list item that has items below it can be folded from an arrow in the margin, shown under the
pointer and always when folded (o: "Folding"). What is folded is hidden, not changed. `Editor::folds() ->
Vec<usize>` (the offsets of the folded lines) and `set_folds`, and `EditorEvent::FoldsChanged`: the app keeps
the folds of a note in `<vault>/.olivin/folds.json`, never in the note. Keys: none by default
(`secondary-alt-left` and `secondary-alt-right` change the tab in the app).

```rust
impl Editor {
    /// The byte offsets of the starts of the folded lines, sorted.
    pub fn folds(&self) -> Vec<usize>;
    /// Folds exactly the lines that start at these offsets. An offset that is not the start of a line that can
    /// be folded is left out. Emits no `FoldsChanged`.
    pub fn set_folds(&mut self, folds: &[usize], cx: &mut Context<Self>);
}
pub enum EditorEvent { /* … */ FoldsChanged }   // the user folded or unfolded, or an edit moved or opened a fold
```

- What a fold hides: below a heading, every line up to the next heading of the same or a higher level; below a
  list item, the lines of its `whole` block after its own first line (`olivin_markdown::blocks`).
- A fold follows its line through edits: text typed above it moves it. An edit inside what is hidden, a caret
  that is put there (find, a link to a block, `Editor::edit`, undo) and a selection that reaches into it unfold
  it: the caret is never in text that is not drawn.
- Commands, in the table of `commands()`, without keys: `editor:toggle-fold` ("Toggle fold on the current
  line"), `editor:fold-more` ("Fold more"), `editor:fold-less` ("Fold less"), `editor:fold-all` ("Fold all
  headings and lists"), `editor:unfold-all` ("Unfold all headings and lists").
- A field of one line and a passage do not fold.

### olivin-editor: reading view

`Mode::Reading`: the note as formatted text that cannot be edited. No caret; every piece of markup is hidden; a
click on a link follows it without the `secondary` modifier; text can be selected and copied; a task box can
still be ticked. The button of the view header goes Live Preview → Source → Reading (o: "Views and editing
mode").

- Ticking a task box is the one edit of this mode: it emits `Changed` and is one step of undo. Typing, paste,
  cut, drop, the formatting commands, replace and `tab` change nothing; `Editor::edit`, `insert` and `set_text`
  (the host's own changes) still work.
- Find works (`secondary-f`), replace does not open. Copy works. Suggestions do not open.
- Embeds are drawn as in Live Preview; a passage in them cannot be edited in this mode, and the linked mentions
  at the foot of the note cannot either. Their links are followed by a plain click as well.
- A field of one line has no reading mode: `set_mode` does nothing there, as today.

### olivin (the app): passages, mentions and block links

- `EditorEvent::EmbedEdited { link, text }`: the app finds the part the embed shows as it did to show it
  (`olivin_markdown::blocks`: the whole note, `section`, `block_by_id`) and puts `text` in its place: in the open
  tab of that note when there is one (`Editor::edit`, so it is one step of undo there), else in the file.
- Mentions: for the open note, every link to it in another note is one mention: the block that holds the link
  (`block_at` of the link's start, its `whole`), its `crumbs`, the note's name as `source`. Order: notes that are
  daily notes (`daily_note_date`) first, the newest day first; then the others by path; inside a note in source
  order. Two links in one block are one mention. The app calls `set_mentions` after a note is opened and after
  the vault changed. `MentionEdited` is written back as `EmbedEdited` is. `OpenMention` opens the note with the
  caret at the block.
- The setting `"mentions_in_note": true | false` (default true) and the command "Toggle linked mentions in the
  note" switch the section.
- "Copy link to block" (a command, and in the menu of the note): the block at the caret (`block_at`) gets an id
  when it has none (`id_edit`, six characters of `a-z0-9`, applied with `Editor::edit`), and `[[Note#^id]]` goes
  to the clipboard; "Copy embed of block" the same with `![[…]]`. This is the only way an id gets into a note.
- A link `[[Note#^id]]` and `[[Note#Heading]]` opens the note with the caret at that block or heading.

### olivin (the app): answers to suggestions

For `EditorEvent::Suggest(Some(request))` the app calls `set_suggestions` with every match:

- `Link`, `Embed`: files by name (`match_names`), notes also by alias and by title; `label` the name, `detail` the
  folder, `insert` what `LinkIndex::link_text` gives (for an alias `target|alias`). An empty query: the files
  opened last. `Embed` lists pictures and other files first.
- `Heading { target }`: the headings of that note (`LinkIndex::headings`), `detail` the level (`H2`).
- `Block { target }`: the blocks of that note (`blocks`), `label` the first line of the block. Taking a block that
  has no id gives it one, as "Copy link to block" does, in the open tab or in the file.
- `Tag`: `LinkIndex::tags()` by name, `detail` the count.
- `Command`: the commands of the table that work on the note (insert a template, the date, a task box, a table,
  a callout, a code block, the headings).
- `EditorEvent::Command(id)` runs that command.

### olivin (the app): daily notes, templates, attachments

- Commands "Open today's daily note", "Open previous daily note", "Open next daily note": the note of
  `daily_note_path`, created from the template of the configuration (`fill`) when it is not there. With
  `open_at_start` it is opened when the vault opens.
- "Insert template": a list of the notes of the templates folder (the modal of the palette); the chosen one is
  filled and inserted at the caret. "Insert current date", "Insert current time".
- A new note goes where `NewNotePlace` says.
- `Pasted` and `Dropped`: the app writes the file where `AttachmentPlace` says (`attachment_path`,
  `write_bytes`, `import_file`) and inserts `![[name]]`, for a file that is no picture `[[name]]`.

### olivin (the app): settings view

`secondary-,` opens the settings as a modal with a list of sections at the left (o: "Settings"): Editor (default
mode, mentions in the note), Files and links (new notes, attachments), Appearance (theme), Hotkeys (every command
of the table with its key; a click on the key takes the next key press as the new one, `backspace` then takes the
key away, a cross gives the default back; a key that two commands have is marked; a change works at once, without
a restart), Daily notes, Templates, File recovery (`Recovery`). The first, third and fourth write `settings.json`,
the others `<vault>/.olivin/config.json` through `Session::set_config`. Every change holds at once; there is no
save button.

### olivin (the app): more panels

Right panel tabs Tags (`LinkIndex::tags` as a tree with counts; a click searches `tag:#name`) and Properties
(the properties of the open note as a form, written back with `set_property` through `Editor::edit`; add, remove
and rename a property). The links tab gets a third section "Unlinked mentions" (`unlinked_mentions` for the name
and the aliases of the note), each with a button that makes the mention a link.

### olivin-vault: file times and snapshots

```rust
// vault.rs
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Times { pub modified: Option<SystemTime>, pub created: Option<SystemTime> }
impl Vault {
    pub fn times(&self, path: &VaultPath) -> Times;      // what the file system says; `None` where it says nothing
}

// config.rs: one more part of `VaultConfig`, `"recovery"` in `<vault>/.olivin/config.json`
#[derive(Clone, Debug, PartialEq)]
pub struct Recovery { pub on: bool, pub every_minutes: u32, pub keep_days: u32 }   // default: true, 5, 7
pub struct VaultConfig { /* … */ pub recovery: Recovery }

// snapshots.rs: whole copies of notes taken while the user works, for "file recovery".
pub struct Snapshots { /* the folder */ }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot { pub path: VaultPath, pub taken: u64, pub bytes: u64 }       // `taken`: seconds since the Unix epoch
impl Snapshots {
    pub fn open(dir: impl Into<PathBuf>) -> Self;                                  // touches nothing on disk
    pub fn take(&self, path: &VaultPath, text: &str, now: u64, every: u64) -> Result<bool, VaultError>;
    pub fn of(&self, path: &VaultPath) -> Result<Vec<Snapshot>, VaultError>;       // newest first
    pub fn notes(&self) -> Result<Vec<VaultPath>, VaultError>;                     // every path that has a snapshot, sorted
    pub fn text(&self, snapshot: &Snapshot) -> Result<String, VaultError>;
    pub fn moved(&self, from: &VaultPath, to: &VaultPath) -> Result<(), VaultError>;
    pub fn prune(&self, now: u64, keep: u64) -> Result<usize, VaultError>;         // how many it deleted
    pub fn clear(&self) -> Result<(), VaultError>;
}
```

- `times` is for sorting the file tree by time, which costs one question to the file system per file: the scan
  does not ask it, and `Entry` stays as it is. The app asks off the main thread, and only when the tree is sorted
  by a time.
- Snapshots follow Obsidian's "File recovery": whole copies, at least `every` seconds apart per note, kept for
  `keep` seconds. `take` writes a copy when the newest one of that path is older than `every` seconds (or there is
  none) and has another text, and says whether it wrote one. Only notes, whiteboards, bases (`.md`, `.canvas`,
  `.base`) and the drawings of whiteboards: an `.svg` whose text has `data-olivin-drawing`; another `.svg` is a
  picture and gets none. `Snapshots::supports(path)` tells it by the name, `Snapshots::keeps(path, text)` for a text.
- They are kept outside the vault, in a folder the app names (one per vault, below the app's data folder), so a
  vault that is lost or synced takes no snapshots with it and gets none into it. `Snapshots` never writes into a
  vault.
- `moved` lets the snapshots of a note follow a rename or a move, for a folder too. Where both paths have a snapshot
  of the same second, the one of `to` stays. `prune` deletes what is older
  than `keep` and the folders that are empty then. A snapshot is written atomically; a file in the folder that is
  not a whole snapshot is ignored by `of` and removed by `prune`.
- Any `VaultPath` works: 400 bytes long, with characters that a file name of Windows cannot hold in its parts, two
  paths that differ only in case. How a path becomes file names is not part of the contract, but `notes` gives
  the paths back exactly.

### olivin-vault: a new file at an exact path, a time as a moment, templates

```rust
// dates.rs
/// The local time of this computer at `seconds` since the Unix epoch.
pub fn moment_at(seconds: u64) -> Moment;
// vault.rs
impl Vault {
    /// Writes `text` to a file that is not there yet, with the folders its path needs.
    pub fn create_new(&self, path: &VaultPath, text: &str) -> Result<(), VaultError>;
}
```

- `create_new`: `AlreadyExists(path)` when a file or a folder has that path, and nothing is written then. No other
  process sees a part of the text, and of two callers that create the same path at the same moment exactly one
  succeeds: the file of the other is never replaced. It is how the app makes a daily note.
  A path that has a symlink among its parts is refused (`Io`, permission denied): it could leave the vault.
- `templates(folder)` reads that folder and what is below it, not the whole vault. A folder that is missing, is
  a file or is a symlink has no templates; `scan` still passes on every error of its walk.

### olivin (the app): file recovery

- The snapshots of a vault are in `<data folder>/olivin/snapshots/<name>` (`dirs::data_dir()`; `<name>` is made
  from the absolute path of the vault's root so that two vaults never share one). Nothing of it is in the vault.
- While `config.recovery.on`: after the app wrote a note or a whiteboard (a save, the autosave, a passage written
  back), `Snapshots::take(path, text, now, every_minutes * 60)`. Once after a vault is opened: `prune(now,
  keep_days * 86,400)`. After the app renamed or moved a file or a folder: `moved(from, to)`. All of it off the
  main thread; an error is one line in the status bar and never stops a save.
- "Open file recovery" (`app:file-recovery`, no key) and the button "View" of the settings' section File
  recovery open the view: the notes that have snapshots (a field filters them by name), the snapshots of the
  chosen note with their local date and time (`moment_at`) and their size, newest first, and the text of the
  chosen snapshot, not editable. "Copy" puts that text on the clipboard. "Restore" makes it the text of the note:
  in the open tab of the note as one step of undo (`Editor::edit`), else in the file, which is made again when it
  is gone; the text the note had is kept first as a snapshot of its own (`take` with `every` 0).
- The button "Clear" of the settings' section asks once more ("Clear all snapshots?") and then calls `clear`.
- Not built: showing the changes between two snapshots.

### olivin (the app): unlinked mentions

- The third section of the links tab, as `docs/design.md` says. Its content is `SearchIndex::unlinked_mentions`
  for the title of the open note and its aliases (`LinkIndex::aliases`), asked on a clone of the index in a
  background task, and only while the section is unfolded and the links tab is shown. A result for a note that
  is no longer the open one is dropped.
- A click on the name of a row opens that note; a click on a line opens it with the caret at the mention.
- Each line has a button "Link". It makes the first mention of that line a link: `[[target]]` when the text of
  the mention is the link text of the open note for that note (`LinkIndex::link_text`), else `[[target|text]]`,
  so what the reader sees does not change. The edit goes into the open tab of that note (`Editor::edit`, one
  step of undo), else into its file. The app checks that the text at that place still is the mention before it
  writes; when it is not, nothing is written and the status bar says so. The line then leaves the list.

### olivin (the app): the editor's commands in the table, and the menu of a note

- `commands::all()` gives the commands of the app and then those of the editor (`olivin_editor::commands()`)
  as one list with one type; the ids of the editor's commands are the editor's. The palette, the hotkeys of the
  settings view and the slash commands of a note read that list and show for every command the key it has now
  (the user's key, else the default).
- An editor command run from the palette or from a menu goes to the note of the active tab; without one it does
  nothing. A key the user gives to an editor command works in the notes, and the default key of that command
  stops working; `null` takes the key away.
- The view header of a note gets a button (`Ellipsis`, before the button of the mode) that opens the menu of the
  note: "Copy link to block", "Copy embed of block", "Insert template", "Find in note", "Rename file". Each
  runs its command. It has the look of the menu of the file tree.

### olivin (the app): sort order of the file tree

- Six orders (o: "Change sort order"): file name A to Z (the default), file name Z to A, modified time new to
  old, modified time old to new, created time new to old, created time old to new. In every order the folders of
  a folder come first, by name A to Z; the order holds for the files. Names are compared as the tree compares
  them today.
- The button "Change sort order" of the sidebar's toolbar opens a menu with the six orders; the one in use has a
  check. The order is kept in the settings file: `"tree_sort": "name" | "name-desc" | "modified" |
  "modified-asc" | "created" | "created-asc"`, and holds for every vault.
- The times come from `Vault::times`, one question to the file system per file: asked off the main thread, only
  while an order by time is in use, once when it is chosen or the vault is opened, and after a change of the
  vault only for the files that changed. While they are read the tree keeps the order it has. A file whose time
  is not known comes last.

### olivin (the app): bookmarks

- A bookmark is a file (a note, a whiteboard, any file), a folder or a search. They are kept in
  `<vault>/.olivin/bookmarks.json`: `{"items": [{"type": "file", "path": "a/Note.md"}, {"type": "folder",
  "path": "a"}, {"type": "search", "query": "tag:#x"}]}`, each with an optional `"title"`. Keys the app does not
  know are kept when the file is written. A file that cannot be read is "no bookmarks" and is not overwritten
  until the user adds one.
- The bookmarks panel takes the place of the file tree, as the search panel does: a third button beside the two
  of the header (`Bookmark`), and the command "Show bookmarks" (`bookmarks:open`). A click on a file opens it, on
  a folder shows the file tree with that folder open and in view, on a search opens the search panel with that
  query.
- Adding: "Bookmark" in the menu of a file and of a folder of the tree (it reads "Remove bookmark" when there is
  one), the commands "Bookmark the active tab" (`bookmarks:bookmark-current-view`) and "Bookmark the current
  search" (`bookmarks:bookmark-current-search`), and a button at the top of the panel that bookmarks the active
  tab. The same thing is bookmarked once.
- The menu of a bookmark: "Rename" (sets its title), "Move up", "Move down", "Remove".
- A file or folder that the app renames or moves keeps its bookmark; one that is deleted loses it. A bookmark
  whose file is gone (changed outside the app) is drawn in `text_faint` and says so when clicked.
- Not built: groups, bookmarks of headings, blocks and graphs, reordering by drag.

## Stage 5, wave 3

The Obsidian help pages named with "o:" are local reference, as in `docs/design.md`.

### olivin (the app): the folds of a note are kept

- `<vault>/.olivin/folds.json` holds, for each note that has folds, the folded lines:
  `{"notes": {"<vault path>": [{"at": 120, "line": "## Heading"}]}}`, `at` the byte offset of the start of the
  line and `line` its text. It is read once when the vault is opened; a file that cannot be read means no folds;
  keys the app does not know are kept. Nothing about folds is written into a note.
- When a note gets its tab, its entries go to `Editor::set_folds`: an entry folds the line at `at` when that line
  still has the text `line`; else the one line of the note with that text, when there is exactly one; else the
  entry is left out.
- On `EditorEvent::FoldsChanged` the app takes `Editor::folds()` and the text of each of those lines as the
  entries of the note, and writes the file one second after the last change, off the main thread, atomically. A
  note without folds has no entry.
- A rename or a move made in the app (a file, or a folder with what is in it) moves the entries; a delete made in
  the app removes them.

### olivin (the app): the reading view in the settings, a daily note made once, the list of templates

- The settings view offers three editing modes: "Live Preview", "Source", "Reading".
- A daily note is made with `Vault::create_new`, so the app and another program never replace each other's note
  of the day: on `AlreadyExists` the note that is there is opened.
- "Insert template": when the list of templates arrives and another modal was opened meanwhile (the settings,
  file recovery, the quick switcher, the command palette), the list is not shown.

### olivin (the app): counts, a random note, a unique note

- The status bar of a note shows "N words" and "N characters", and while text is selected "S of N words" and
  "S of N characters" (o: "Word count"). A word is what `split_whitespace` gives, a character is a `char`. The
  text is counted when it or the selection changed, never in a frame in which neither did: a frame compares the
  count of edits of the tab and the range of the selection with the ones it counted for.
- "Open random note" (`app:random-note`, no key; o: "Random note"): a note of the vault other than the open one,
  each with the same chance. With no other note the status bar says "No other note".
- "Create new unique note" (`app:new-unique-note`, no key; o: "Unique note creator"): a note named after the time
  now in the format `config.unique.format`, in `config.unique.folder` (not set: where new notes go), with the
  text of `config.unique.template` filled as "Insert template" fills a template (not set: empty). When the name
  is taken the time goes on by one minute until a name is free (o: "the new note uses the next available
  timestamp"); the note is made with `Vault::create_new`. It opens in a tab.
- The settings view has a section "Unique notes" with the three fields, after "Templates".

```rust
// olivin-vault, config.rs
pub struct UniqueNotes { pub format: String, pub folder: Option<VaultPath>, pub template: Option<VaultPath> }
// default: format "YYYYMMDDHHmm", no folder, no template
pub struct VaultConfig { /* … */ pub unique: UniqueNotes }   // "unique": {"format": …, "folder": …, "template": …}
```

### olivin (the app): note composer

Merging two notes and moving a part of a note into another (o: "Note composer").

- "Merge current file with another file…" (`composer:merge`, no key), and "Merge entire file with…" in the menu
  of a note in the file tree. A picker (the modal of the quick switcher; placeholder "Merge <name> into…") lists
  the other notes of the vault. `enter` on a note adds the source at the end of it, `shift-enter` at its start
  (after its front matter). Then the picker asks once in place of its list: "Merge <source> into <target>?
  <source> goes to the trash."; `enter` merges, `escape` goes back to the list.
- What a merge does, in this order: (1) every link to the source in the vault is made a link to the target, as a
  rename makes it (`rename_edits` for the move source → target); (2) the text of the source without its front
  matter goes into the target with one empty line between the two texts; a property of the source that the
  target does not have is added to the target, and `tags` and `aliases` get the items of both, each once; (3) the
  source goes to the trash (`Vault::delete`). The change of the target is one edit: in its open tab one step of
  undo (`Editor::edit`), else in the file. The tab of the source closes; the target is shown.
- "Extract current selection…" (`composer:extract-selection`) and "Extract this heading…"
  (`composer:extract-heading`), no keys, only in Live Preview and Source. The text is the selection, or the
  section of the heading the caret is in or below (`olivin_markdown::section`: the heading line and all to the
  next heading of the same or a higher level). A picker (placeholder "Extract to…") lists the notes and offers to
  create one from the typed name; for a heading the field starts with the heading's text. `enter` on a note adds
  the text at its end, `shift-enter` at its start; the create row, or `secondary-enter`, makes a new note with
  that text (`Vault::create_new`, where new notes go). In the source the text is replaced by a link to the
  destination (`LinkIndex::link_text`), as one edit and one step of undo.
- With nothing selected "Extract current selection…" says "Nothing is selected"; with no heading above the caret
  "Extract this heading…" says "No heading here".
- Not built: a template for the extracted text, an embed or nothing in place of the link, a merge without the
  question.

### olivin-editor: the link under the pointer

```rust
pub enum EditorEvent { /* … */ LinkHovered(Option<HoveredLink>) }
pub struct HoveredLink {
    pub link: Link,
    /// The passage the link is in, when it is in one (as in `OpenLinkFrom`).
    pub from: Option<PassageSource>,
    /// Where the pointer is, in the window.
    pub at: Point<Pixels>,
    /// Whether the `secondary` modifier is down.
    pub secondary: bool,
}
```

- `LinkHovered(Some(…))` when the pointer comes over an internal link (a wikilink, or an embed drawn as a link;
  not a web address) and no mouse button is down; again when `secondary` goes down or up over that link;
  `LinkHovered(None)` when the pointer leaves the link or the editor, and when a button goes down. Never twice
  with the same content. In all three modes; a field of one line emits none.
- A passage reports through its host with `from` set.
- A move of the pointer asks the layout for the link at the pointer, which looks at one line. The editor draws
  nothing for it.

### olivin (the app): page preview

- 300 ms after `LinkHovered(Some(…))` with the pointer still on that link, the app shows a popover with what the
  link leads to (o: "Page preview"): in Reading at once after that time, in Live Preview and Source only while
  `secondary` is down. Nothing is shown for a link that resolves to no file.
- The popover holds a title (the name of the note, and `# Heading` or `^block` when the link names a part) and
  an `Editor` in `Mode::Reading` with the text of the note, or of the part the link names, found as an embed
  finds it (`embeds.rs`). A picture is shown as a picture. The text is the one of the open tab when the note is
  open, else it is read from the file in a background task; a text for a link that is not hovered any more is
  dropped.
- The link is resolved from the note it is written in (`link_origin`).
- It stays while the pointer is over the link or over the popover, and closes 200 ms after the pointer left
  both; at once on a key, a click outside it, a scroll of the note under it and a change of the tab. There is
  one popover at a time, and a link inside a popover opens none.
- In the popover the text can be selected and copied and the wheel scrolls it. A click on a link in it follows
  that link from the note shown, a click on the title opens the note; both close the popover.
- The setting `"page_preview": true | false` (default true) and the switch "Page preview" in the settings view
  turn it off.
- Not built: previews from the file tree, the search and the links panel.

### olivin (the app): groups of tabs side by side

- The centre of the window holds one or more **groups** side by side. A group has its tabs, its active tab, its
  view header and its content. One group has the focus: the one last clicked in or opened into. "The active tab"
  everywhere in this document is the active tab of that group: commands, the right panel, the status bar and
  the history go by it.
- A file is open in at most one tab of the window, as before: opening a file that is open in another group
  shows that tab and gives its group the focus.
- "Split right" (`workspace:split-right`, no key; also in the menu of a tab, a right click; o: "Split a tab
  group"): the tab moves into a new group at the right of its group. When it is the only tab of its group, the
  new group is empty and has the focus, so the next file opened goes there.
- "Open to the right": in the menu of a file in the tree (o: "File explorer"), `secondary-alt-enter` in the quick
  switcher, and a click on a link with `secondary` and `alt`. The file opens in the group at the right of the
  focused one (a new group when there is none), and that group gets the focus.
- "Move tab to the group on the right" and "… on the left" (`workspace:move-tab-right`, `workspace:move-tab-left`,
  no keys): into the neighbour group, or into a new group at that side when there is none. "Focus the group on
  the right" and "… on the left" (`workspace:focus-group-right`, `workspace:focus-group-left`, no keys).
- A group whose last tab is closed or moved away closes, and an empty group closes when another group gets the
  focus. The last group of the window never closes.
- `secondary-1` … `secondary-9`, next tab and previous tab work in the focused group. A tab is dragged inside its
  own strip as before.
- The groups share the width of the centre. The border between two groups is dragged to change their shares; no
  group gets narrower than 240; a double click on the border makes the two equal.
- A graph and a whiteboard can be in any group. The find bar, the scroll and the folds belong to the editor of a
  tab and go with it.
- Not kept across a restart (the open tabs are not either). Not built: a split downward, one note in two groups,
  dragging a tab to another group, saved layouts.

### olivin-editor: colours in code blocks

- A fenced code block whose fence names a language the editor knows (by its name or a short name such as `rs`,
  `py`, `js`, without regard to case) is drawn with a colour for each kind of token, in all three modes
  (`docs/design.md`, "Colours in code blocks"). A fence with no language or with one the editor does not know, and
  an indented code block, are drawn as before.
- The colours of a block are worked out when its text changed, and kept. A frame works out nothing. A key typed
  outside the block works out nothing for it. A key typed in the block reads that block again, never the rest of
  the note.
- What the editor needs to know the languages is loaded once, off the main thread; until it is there a block has
  no colours, and it gets them without a key or a click of the user.
- Nothing changes in the text of the note, in the caret, the selection, find, or what is copied.

### olivin-editor: a numbered list keeps its order

- After a key of the user added, removed or moved an item of a numbered list (`enter`, `backspace` and `delete`
  that join or remove a line, `tab` and `shift-tab`, a line moved up or down, cut and paste of lines), the items
  of that list at that level are numbered again: each one higher than the item before it, from the number of the
  first item. It is part of the same step of undo as the key.
- Only a list that was in order before the key: a list whose numbers did not each go up by one (all `1.`, or
  numbers the user chose) is left as it is. The marker keeps its form (`1.` or `1)`).
- A change the host makes (`Editor::edit`, `insert`, `set_text`), undo and redo number nothing again.
- The work is that of the items of one list at one level, never of the note.

## Stage 5, wave 4

The last core functions. What is in `main` before this wave is listed in the sections above.

### olivin (the app): footnotes of the note

- A fifth tab of the right panel, "Footnotes", after "Properties": `RightTab::Footnotes`, `"footnotes"` in the
  settings file.
- One row for each footnote the active note defines (`[^label]: text`), in the order of the definitions: its label
  and the first line of its text as written. After them one row for each label the note refers to and does not
  define, with "No definition" in place of the text. A definition nothing refers to is marked as unused.
- A click on a row puts the caret at the start of the text of the definition, scrolls it into view and gives the
  note the focus; for a label with no definition, at its first reference. A button at the end of a row goes to
  the first reference of the footnote.
- The rows are worked out when the text of the active note changed or another tab became the active one, and only
  while the tab is shown. A frame works out nothing. Only the rows on screen are drawn.
- Not built: inline footnotes (`^[text]`), which `olivin-markdown` does not read; editing a footnote in the panel.

### olivin-editor: a scale for the text

```rust
impl Editor {
    /// The size of the text of a note, as a factor of the body text size. 1.0 at the start; kept in 0.5..=4.0.
    pub fn set_scale(&mut self, scale: f32, cx: &mut Context<Self>);
    pub fn scale(&self) -> f32;
    /// Off at the start. On: a text that is lower than the view lies in the middle of the view.
    pub fn set_center_vertically(&mut self, on: bool, cx: &mut Context<Self>);
}
```

- Everything that is derived from the body text size follows: headings, line heights, code, the widest column.
  Paddings, pictures and the sizes of controls do not. A field of one line ignores the scale.
- `set_center_vertically`: drawing, hit tests and the caret use the same shift; a text that is higher than the
  view scrolls as before.

### olivin (the app): slides

- `slides:start`, "Start presentation", and the same item in the menu of a tab that holds a note. With no note
  active: "No note is open" in the status bar.
- The slides of a note: its text without the front matter, cut at every line that `olivin-markdown` reads as a
  rule and that is made of hyphens (`---`). A rule of `***` or `___` cuts nothing. A slide with no text is left
  out. A note with no such line is one slide.
- The presentation covers the whole window. A slide is an `Editor` in `Mode::Reading` with `set_scale(1.5)`, in
  the middle of the window when it is lower than the window, scrolled by the wheel when it is higher. Pictures and
  embedded notes of a slide are shown as in the note.
- `right`, `down`, `space`, `pagedown`: the next slide. `left`, `up`, `pageup`: the one before. `home`, `end`: the
  first, the last. `escape`: the presentation ends and the note has the focus again. Two arrow buttons, a button
  that ends it, and the count "3 / 12" (`docs/design.md`, "Slides").
- The text is taken when the presentation starts. Nothing in it can be edited. A link is not followed.
- Not built: themes of slides, speaker notes, export.

### olivin-index: the properties of the vault

```rust
// properties.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropertyKind { Text, List, Number, Checkbox, Date, DateTime, Other }
/// One property of one note, as plain data: the index does not read Markdown.
#[derive(Clone, Debug, PartialEq)]
pub struct PropertyFact { pub key: String, pub kind: PropertyKind, pub values: Vec<String> }
#[derive(Clone, Debug, PartialEq)]
pub struct PropertyCount { pub key: String, /** `None` when the notes do not agree. */ pub kind: Option<PropertyKind>, pub notes: u32 }
impl SearchIndex {
    pub fn set_properties(&mut self, path: &VaultPath, properties: Vec<PropertyFact>);
    pub fn properties(&self) -> Vec<PropertyCount>;
    pub fn with_property(&self, key: &str) -> Vec<VaultPath>;
}
```

- `set_properties` replaces what the index knows for the note, as `set_tags` does; `remove` forgets it. A clone of
  the index carries them.
- `values`: the text of a `Text`; each item of a `List`; a `Number` in its shortest form; `true` or `false`; a date
  as written; nothing for `Other`.
- `properties`: every key of the vault, sorted by name without case. Keys that differ only in case are one
  property, spelled as first met in path order. `notes` counts the notes that have it. `with_property` gives those
  notes, sorted.
- The search query has two more terms: `[key]` matches a note that has the property, `[key:value]` a note in
  which one of its values holds `value`; both without case. A key or a value with a space, a `:` or a `]` is
  written in double quotes (`["due date":2026]`). The terms combine with the others, with `-` and with `OR`, as
  `tag:` does.

### olivin (the app): all properties of the vault

- The session gives the index the properties of a note wherever it gives it the tags, from
  `olivin_markdown::properties`.
- The "Properties" tab of the right panel has two parts, chosen by two buttons at its top: "File" (what the tab
  showed before) and "All". It starts with "File".
- "All": one row for each property of the vault: the icon of its kind (`docs/design.md`, "All
  properties"), its key, the count of its notes. A button at the top sorts by name or by
  count, the highest first.
- A click on a row opens the search with `[key]` (in quotes when the key needs them), as a click on a tag does
  with `tag:`.
- The rows are read from the index when the index changed and the part is shown. Only the rows on screen are
  drawn.
- Not built: renaming a property in every note.

### olivin (the app): the layout of the window is kept, and layouts with a name

- A layout is: the groups in their order with their shares of the width; for each group its tabs in their order
  (a file by its vault path, the graph as `"graph"`) and its active tab; the group with the focus; the width of
  the left panel; the width of the right panel, whether it is shown, and its tab.
- **The last layout.** `<vault>/.olivin/workspace.json` holds the layout of the window. It is written 1 s after
  the layout changed and when the vault closes, off the main thread, atomically. When a vault opens and the launch
  names no file to open, it is applied. A file that is gone is left out; a group that has no tab left is left out;
  with nothing left the window is as it is without the file.
- **Layouts with a name.** `<vault>/.olivin/workspaces.json`:
  `{"layouts": {"<name>": <layout>}}`. `workspaces:manage`, "Manage layouts", opens a modal: a field for a name
  and below it the layouts by name. `enter` with a name in the field that no row has saves the layout of the
  window under it; `enter` on a row loads that layout; `secondary-enter` on a row saves the layout of the window
  over it; a button at the end of a row deletes it.
- Loading a layout: every note with unsaved text is saved first, as when the vault closes; then the window gets
  the tabs, the groups and the panels of the layout. A note that cannot be saved stops the loading and keeps the
  window as it is.
- A rename and a move of a file are followed in both files. Keys the app does not know are kept in both files.
- A layout with a name that this version cannot read (a tab of the right panel it does not know, a key of
  another kind) is kept as the JSON it is: every write of `workspaces.json` gives it back unchanged, and the modal
  lists it by its name. `enter` on it loads nothing and the status line says `cannot read layout "<name>"`;
  `secondary-enter` saves over it and its button deletes it. One such layout must never cost the others.
- A `workspaces.json` that is not `{"layouts": {…}}` is left alone until the user saves a layout with a name. The
  write that replaces it first moves the old file to `workspaces.broken.json` beside it.
- Nothing of this reads or writes a file in a frame.

## Stage 5, wave 5

Typeset math, Mermaid diagrams, HTML in the text, a split downward, a property renamed in every note.

### olivin-editor: typeset math

- A math block is the lines from a `$$` line to the next `$$` line (`LineKind::MathEdge`, `LineKind::Math`). A math
  span is `$…$` in a line, or `$$…$$` in one line (`SpanKind::Math`). The syntax decides what is math; the editor
  adds no rule of its own.
- Source mode shows the source, as today. Reading shows every formula typeset. Live Preview shows a formula
  typeset while the caret and the selection are outside its source. With the caret in a span, the span is its
  source. With the caret in a block, the block is its source and the typeset formula stands below its last line.
- A block is typeset in display style and stands in the middle of the column. A span is typeset in text style and
  stands in its line on the baseline of the text. The size follows the size of the text of the line (a heading,
  `Editor::set_scale`). A span higher than its line is scaled down to the height of the line; a block wider than
  the column is scaled down to the column.
- The colour is `text` of the theme, in both themes, also after a switch.
- A formula the typesetter cannot read keeps its source, drawn in `error`. For a block the message of the
  typesetter stands below it in `error`, in one line cut at the column.
- A click on a typeset formula puts the caret into its source: at the start of the span, or at the start of the
  first line of the formula of a block. An arrow key that moves the caret into a formula shows its source: into a
  block from above the caret arrives on its first line, from below on its last line; into a span it arrives at
  the edge of the span it came from.
- The typesetter is the crate `latex-rust` 2.1 (MIT or Apache-2.0; its 3.x releases need a newer Rust than the
  pinned one). It reads only its own font, never a font from a note or from the web. Its font, STIX Two Math (SIL Open Font License 1.1),
  is part of the crate: a package of the app carries its `NOTICE`. A formula becomes paths, so no font of the
  system is needed and the three platforms draw the same.
- Cost. A formula is typeset when its source is seen first; its picture is made again when the size or the colour
  changed. Both are kept, by the source of the formula. Only the formulas of the lines the layout asks for are
  typeset. The work runs on the background executor, all formulas of one frame in one task, and ends with one
  repaint; until then a formula seen first is drawn as its source. A frame with no change typesets nothing. A key
  outside a formula typesets nothing. A key in a formula typesets that formula once.
- Not built: numbers of equations over the note (`\label`, `\ref`, `\tag`), a macro kept from one formula to the
  next (`\newcommand`), chemistry (`mhchem`), a copy of a formula as a picture.

### olivin-editor: Mermaid diagrams

- A diagram is a fenced code block whose language is `mermaid`, in any case.
- Source mode shows the code. Reading shows the diagram in place of the block. Live Preview shows the diagram in
  place of the block while the caret and the selection are outside it, and the code, as every code block, while
  the caret is in it.
- The diagram has its natural size at the scale of the editor, and at most the width of the column: a wider one
  is scaled down with its proportions kept. It stands in the middle of the column.
- The colours come from the theme, through the options the renderer has: the diagram has no background of its
  own, and its text and its lines are readable on the note in both themes. It is made again after a switch.
- Code the renderer cannot read: the code is shown, and below it one line with the message in `error`.
- A click on a diagram puts the caret at the start of the first line of the code. An arrow key that moves the
  caret into the block shows the code: from above the caret arrives on the first line of the block, from below
  on its last line.
- The renderer is the crate `mermaid-rs-renderer` without its default features (MIT). The text of a diagram is
  drawn with the fonts of the system.
- Cost. A diagram is rendered when its code is seen first, and made again when the code, the width of the column,
  the scale or the theme changed. It is kept with its block. The work runs on the background executor and ends
  with one repaint; until then the block is drawn as code (the first time) or as the diagram it had. A frame with
  no change renders nothing. A key outside the block renders nothing.
- Not built: links and clicks inside a diagram, pan and zoom of a diagram, export of a diagram.

### olivin-editor: HTML in the text

- **Tags with a look.** A start tag and its end tag in one paragraph give the text between them a look: `<b>` and
  `<strong>` bold; `<i>` and `<em>` italic; `<u>` underlined; `<s>`, `<del>` and `<strike>` struck through;
  `<mark>` as `==highlight==`; `<code>` and `<kbd>` as inline code; `<sub>`, `<sup>` and `<small>` at 0.8 of the
  size; `<span style="color: C">` and `<font color="C">` in the colour C (`#rgb`, `#rrggbb`, or one of the 16
  basic colour names of HTML). Tags can be nested. The names of tags and attributes are read in any case. A start
  tag with no end tag in its paragraph changes nothing.
- Reading hides these tags. Live Preview hides them while the caret is outside the element, as it hides the marks
  of bold text; with the caret in the element the tags are shown, faint. Source mode shows them faint, as today.
- `<!-- … -->` is hidden in Reading, and faint in Live Preview and in Source mode.
- `<img src="S">` whose `S` names a file of the vault is drawn as the embedded picture `![[S]]` is, alone on its
  line or in a paragraph. With `width="W"` it is W wide; with `height="H"` it is H high; with one of them the
  proportions are kept; it is never wider than the column. An `S` on the web is the box that a picture from the
  web is today.
- Every other tag, and every attribute not named here, stays text as it is written. Nothing in a note is
  executed, and nothing is loaded from the web.
- Cost: from the spans the syntax gives for a line, when the line is drawn. A line that did not change keeps its
  look between frames, as every line does.
- Not built: `<br>`, blocks (`<div>`, `<details>`, `<table>`, `<center>`), `<a>`, `<iframe>`, `<video>`,
  `<audio>`, CSS other than `color`.

### olivin (the app): a split downward

- The centre of the window is a row of columns. A column is a stack of groups, one below the other. "Split right"
  makes a new column at the right of the column of the group, as today. `workspace:split-down`, "Split down" (the
  command palette, and the menu of a tab after "Split right"), makes a new group below the group, in its column,
  and moves the tab into it. A group with no tab left is removed; a column with no group left is removed.
- The groups of a column share its height. A new group takes half of the height of the group it was split from.
  The border between two groups of a column is dragged as the border between two columns is, and a double click
  gives both the same height. No group is lower than 120.
- `workspace:focus-group-below`, "Focus the group below", and `workspace:focus-group-above`, "Focus the group
  above"; `workspace:move-tab-down`, "Move tab to the group below", and `workspace:move-tab-up`, "Move tab to the
  group above". "below" and "above" are in the column of the group. "left" and "right" go to the neighbour
  column, to its group at the same height or the nearest one. A move with no group there makes one, as "Move tab
  to the group on the right" does.
- Everything that names a group today holds for every group: the active tab of each, the focus, the status bar,
  the right panel, a file open in one tab of the window only, "Open to the right".
- The layout files. In `workspace.json` and `workspaces.json` a group gets `"column"` (the index of its column
  from 0; the groups of a column in their order from top to bottom) and `"height"` (its share of the height of
  its column). `"share"` stays the share of the width, the same for the groups of one column. A file without
  `"column"` is read as today: every group is a column. Unknown keys are kept, as today.
- Not built: a tab dragged to another group, a note in two groups, a column inside a group.

### olivin (the app): a property renamed in every note

- In the "All" part of the "Properties" tab a right click on a row opens a menu with one item, "Rename…". It
  opens a modal with a field that holds the name of the property; the foot line says in how many notes the
  property is. `enter` with another name renames; `escape` closes.
- The rename: in the front matter of every note that has the property, its key gets the new name
  (`olivin_markdown::rename_property`). Its value, the order of the properties and every other byte of the note
  stay. Keys are compared without case, as the index compares them. A note that already has a property with the
  new name is left as it is.
- Before: every note with unsaved text is saved, as before a file is renamed. A note that cannot be saved stops
  the rename with nothing written.
- How. A note that is open in a tab when the rename starts is changed through its editor, as one step of undo,
  and saved as its tab saves. Every other note is changed off the main thread, in one task: it is read from the
  disk, changed and written through the vault (atomically, as every write of a note); a note whose text changed
  between the reading and the writing is read and changed once more. The text a note had goes to the file
  recovery as a snapshot first, when the file recovery is on (`Snapshots::take_forced`, below). A note
  that cannot be read or written is left as it is, and the work goes on. While the task runs the status line says
  "Renaming property…" and a second rename is refused.
- After: the session takes in the changed notes as it takes in changes from the disk (links, search, graph,
  properties), open tabs show the new text, and the status line says `Renamed "<from>" to "<to>" in N notes`,
  with `; M notes left as they are` when notes were left.
- Nothing else is written: no note without the property, no file that is not a note.
- Not built: a rename of a value, a change of the kind of a property, an undo of the whole rename in one step
  (the file recovery has the text of every changed note).

### olivin-vault: a snapshot that no interval holds back

```rust
impl Snapshots {
    /// Keeps `text` as a snapshot of `path` taken at `now`, whatever the interval of the settings is.
    /// `Ok(false)` and nothing written when the newest snapshot of the note holds the same text, or when
    /// `Snapshots::keeps` is false for it. The first is no failure: that text is kept already.
    /// It never replaces a snapshot: when one of the second `now` is there, it takes the next free second.
    pub fn take_forced(&self, path: &VaultPath, text: &str, now: u64) -> Result<bool, VaultError>;
}
```

## Stage 5, wave 6

Sources as before: o = the page of that name in Obsidian's help, c = chosen for Olivine.

### olivin (the app): a tab dragged to another group

- A tab that is dragged can leave its strip (o: "Tabs", "Arrange tabs" and "Split a tab group"). The drag starts as
  today: the pointer moved further than the threshold with the button down.
- **Over the strip of another group:** that strip shows the line of the place, as the tab's own strip does.
  Released there: the tab moves into that group at that place, is its active tab, and that group has the focus.
- **Over the document of a group** (the room below its strip): one of five zones is marked. The outer quarter at
  the left, at the right, at the top and at the bottom are the edge zones; in a corner the edge wins that the
  pointer is nearer to, measured in parts of the width and of the height. The rest is the middle.
  - Released on the middle: the tab moves into that group as its last tab, is its active tab, and that group has
    the focus.
  - Released on an edge zone: a new group at that side of that group takes the tab and has the focus. Left and
    right: a new column beside the column of that group, as "Split right" makes one. Top and bottom: a new group
    in the column of that group, above or below it, with half of its height, as "Split down" makes one.
- A tab that is the only tab of its group, released on a zone of its own group: nothing changes. A tab released
  on the middle of its own group, or on its own place in its own strip: nothing changes.
- The group a tab leaves closes when it is empty, as today. The moved tab keeps its view: text that is not saved,
  the history of undo, the caret, the scroll place and the folds go with it, as with "Move tab to the group on the
  right".
- Released anywhere else (the sidebar, the right panel, the status bar, outside the window), or `escape` while a
  tab is dragged: nothing changes.
- While a tab is dragged, the documents do not answer the pointer: no page preview, no hover, no selection.
- A graph and a whiteboard are dragged as a note is.
- The layout that results is one the layout files keep and read as they are (columns of groups).
- Not built: a tab dragged out of the window or into the sidebar or the right panel; a file dragged from the tree
  into a group; a group dragged as a whole.

### olivin (the app): a note in more than one group

- A note can be open in a tab of more than one group. In one group it has at most one tab, as today. (In Obsidian
  a split opens the same note in the new group, with a scroll place of its own: o: "Tabs", "Split a tab group";
  forum.obsidian.md, "Separate scrolling for linked panes".)
- "Split right" and "Split down" on the tab of a note: the note stays in its group and opens a second time in
  the new group, in the same mode and at the same scroll place, and the new group has the focus. (Before this
  wave the tab moved.) On a graph or a whiteboard they move the tab, as before, and the only tab of a group
  gives an empty new group, as before.
- "Move tab to the group …" moves a tab, as before. When the group it goes to has a tab of the same note, that
  tab becomes the active one and the moved tab closes.
- "Open to the right" (the tree, the quick switcher, a link with `secondary` and `alt`) opens the note in the
  group at the right also when it is open in another group. A plain open (the tree, the quick switcher, a link,
  the history) shows the tab of the note in the focused group when there is one; if not, the tab of another
  group, and that group gets the focus, as today.
- The tabs of one note show one text. A change made in one tab is in the other tabs before the next frame is
  drawn, as a change at the place where it was made: the other tabs keep their scroll place, and a caret or a
  selection behind the change moves with the text. After any order of typing, undo and redo in the tabs, their
  texts are the same.
- Each tab has its own caret, selection, scroll place, mode, find bar, folds and history of undo. An undo in a
  tab takes back the last change that reached that tab, also when it was typed in another one (c). The folds
  kept for the note (`.olivin/folds.json`) are those of the tab that changed its folds last.
- The note is saved once. The mark of unsaved text shows on all its tabs and leaves all of them with the save.
  Closing one of its tabs changes nothing in the others; the note is saved before its last tab closes, as today.
- A rename, a move and a delete of the note reach all its tabs. A change of its file by another program reaches
  all its tabs. What changes a note from outside its tab (a passage edited in an embed, a mention made a link,
  the note composer, the rename of a property, a restored snapshot) changes it once, and all its tabs show it.
- The right panel, the status bar and the history go by the active tab of the focused group, as today.
- The layout files: a note may stand in the tabs of more than one group, and comes back so. A file that names a
  note twice in one group gives one tab.
- Speed: a key in a note that is open in two tabs costs the edit in each tab and one comparison of two texts;
  nothing else in it grows with the size of the note, and nothing with the size of the vault.
- Not built: a note twice in one group; a whiteboard or the graph twice; scroll places that follow each other
  (o: "Tabs", "Linked views"); a second window.

### olivin-markdown: a code fence inside a quote

Measured at the start of the wave: for a code block inside a quote or a callout (`> ```rust`, `> code`, `> ``` `)
the opening fence is `LineKind::Fence` without an `Info` span, and the closing fence is `LineKind::Code`. A fence
in a list item has both right.

- The closing fence of a code block inside a quote or a callout is `LineKind::Fence`, and the block ends there:
  the line after it is no `Code`.
- The opening fence has its `Info` span when it names a language, at any depth of quotes and list items.
- Nothing else of `Syntax` changes for a text without such a block; the incremental update (`SyntaxCache::update`)
  gives what a parse of the whole text gives, as before.

### olivin-editor: tables, embeds and code colours inside quotes, callouts and list items

Before this wave a line inside a quote, a callout or a list item belongs to that container only: a table there
is its source, an embed is its link, and a code block has no colours.

- **A table** inside a quote, a callout or a list item is the grid a table at the top level is: edited in its
  cells, with the same keys and the same menu. It stands in the room of its container: at the inset of the
  container, with the bar of the quote or the box of the callout beside it as beside the lines of text. When the
  grid writes its source again, every line keeps its prefix (the `>` of each depth, the indentation of the item)
  byte for byte, and the text outside the table does not change.
- **An embed** (`![[…]]`, `![alt](path)`, an `<img>` of a file) in a line of a quote, a callout or a list item
  draws below its line as at the top level, at the inset of the container: a picture, the text of a note or of a
  section (edited where it is shown, as at the top level), the box of another file.
- **A code block** inside a quote, a callout or a list item has the colours of its language as at the top level.
  The prefix of each line is not part of the code that is coloured.
- A folded callout hides the tables, embeds and code blocks in it as it hides its text. A folded list item
  likewise.
- Any depth the syntax gives: a list in a quote, a quote in a list item, a callout in a callout.
- Source mode shows the source, as everywhere. The reading view draws what Live Preview draws with the caret
  nowhere.
- In Source mode a table is lines of text, at the top level and in a container: typed text, a deletion,
  `enter`, `tab` and `shift-tab` do what they do in any line, and no other byte of the table changes.
  (Measured before the wave: one character typed into a cell in Source mode rewrote the delimiter line,
  `| - | - |` to `| --- | --- |`.)
- Speed: a line without a container costs what it cost before. One character typed into 303,890 bytes stays
  within 10 % of the time before the change, measured once.
- Not changed by this job: a Mermaid diagram and a math block inside a container (the report says what each
  does today). Not built: a table inside a table cell; an embed inside a table cell.

### olivin-editor: pictures from the web

```rust
/// What the host found for a picture from the web.
#[derive(Clone, Debug, PartialEq)]
pub enum WebPicture {
    /// The file that holds the picture, outside the vault.
    File(std::path::PathBuf),
    /// Why there is no picture: one short line for the box.
    Failed(String),
}

impl Editor {
    /// The addresses of the pictures from the web in the text (`http://`, `https://`), each once, in the order
    /// of the text: of `![alt](address)`, of `![[address]]` and of `<img src="address">`.
    pub fn web_pictures(&self) -> Vec<String>;
    /// The answers of the host. An address without an answer is the box with the address, as before.
    pub fn set_web_pictures(&mut self, answers: Vec<(String, WebPicture)>, cx: &mut Context<Self>);
}
```

- `EditorEvent::EmbedsChanged` is sent after an edit that changes the list of `web_pictures`, as it is for the
  embeds.
- `WebPicture::File`: the picture is drawn as an embedded picture of a file is (the same sizes, `|300`,
  `|300x200`, the `width` and `height` of an `<img>`). A click with `secondary` opens the address, as before.
- `WebPicture::Failed`: the box with the address, and the reason below it in `error`.
- The editor requests nothing and reads no address: it draws the file the host names.

### olivin (the app): pictures from the web

- A switch in the settings, "Load pictures from the web", off at first (c), kept in the settings of the app
  (`settings.json`). Its description says that the server of a picture learns that the note was opened.
- Off: nothing is requested, and a picture from the web is the box with its address, as before.
- On: the app asks each editor whose embeds it answers (the tabs, the slides) for its `web_pictures` and answers
  them. An address is requested once in a session, when a note that shows it is first shown.
- The request: `GET`, `https` and `http` only, no cookies, no referrer, the user agent `Olivine`; an address
  with a user name or a password in it is not requested; at most 5 redirects, each to `https` or `http`; it
  ends when the server sends nothing for 20 s (c). A picture may have any size; only a server that sends more than
  4 GiB is refused, so that it cannot fill the memory (c).
- An address whose host is `localhost`, a name that ends with `.localhost`, or an IP address of the loopback,
  link-local, private or shared (`100.64.0.0/10`) ranges is not requested, also as the target of a redirect
  (c). This goes by the text of the host: another name that resolves to such an address is not found out (a
  known limit).
- The bytes are kept only when they are a picture of a kind the editor draws for a file of the vault, found
  from the bytes, not from the name or the type the server gives.
- The file: one per address in the cache folder of the app, outside the vault
  (`<cache dir>/olivin/web-pictures/`, the name made from a hash of the address), written through a temporary
  file and a rename. A file of the cache is used for 7 days, then the picture is requested again when shown.
  Above 200 MiB the files used longest ago go first (c); the picture used last always stays, also when it is larger.
- A picture larger than the graphics draw (a side of more than 8,192, an SVG of more than 4,096), or an animation whose
  frames take more than 512 MiB together, is kept in the cache scaled down, with every frame (c).
- A failure (no answer, a refusal, no picture) gives `WebPicture::Failed` with one short line, and is
  not tried again in the session.
- Requests run off the main thread, at most 4 at a time (c). Nothing in a frame waits for one.
- No test talks to the internet: the tests serve pictures from a server on the loopback that they start, with
  the rule about such addresses switched off for the test only; the rule has tests of its own.
- New crates: `zed-reqwest` 0.12.15-zed and `tokio` are in `Cargo.lock` through gpui; they come first. Every
  crate the lock file gains is named in the report with its licence.
- Not built: a picture from the web on a whiteboard; a button that loads one picture while the switch is off;
  a view of the cache.

### olivin-index: all the search terms

Before this wave a search term knows words, quoted parts, `file:`, `path:`, `content:`, `tag:`, `line:`, `OR`,
`-` and a property in square brackets. This section adds the rest of what the help of Obsidian lists for its
search (o: "Search").

```rust
// query.rs
impl Query {
    /// As `parse`. With `match_case` a term is matched with its case, unless `ignore-case:` holds it.
    pub fn parse_with(text: &str, match_case: bool) -> Query;
    /// What the query looks for in plain words: one line per term, a term inside a group or an operator
    /// two spaces further in than the line of that group or operator.
    pub fn explain(&self) -> Vec<String>;
}

// search.rs
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchSort {
    #[default]
    Relevance,
    NameAscending,
    NameDescending,
    ModifiedNewest,
    ModifiedOldest,
    CreatedNewest,
    CreatedOldest,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions { pub match_case: bool, pub sort: SearchSort }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileTimes { pub modified: Option<std::time::SystemTime>, pub created: Option<std::time::SystemTime> }

impl SearchIndex {
    pub fn set_times(&mut self, path: &VaultPath, times: FileTimes);   // gone with the note on `remove`
    pub fn search_with(&self, query: &str, options: SearchOptions, limit: usize) -> SearchOutcome;
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchOutcome {
    pub results: Vec<SearchResult>,
    /// The regular expressions of the query ran out of their time: notes may be missing.
    pub cut_short: bool,
}
```

- `Query::parse(text)` is `parse_with(text, false)`, and `search(query, limit)` gives the `results` of
  `search_with` with the default options. What both give for a term of before this wave does not change.
- **Groups.** Terms in parentheses are one term: `meeting (work OR meetup) personal`. `-(work meetup)` matches
  a file that does not match the group. Inside a group the rules of the top level hold. `OR` binds weaker than
  terms side by side, as before. A parenthesis that is not closed, or a closing one alone, is part of a word:
  `parse_with` never fails. Groups, operators and properties nest up to 32 levels; what is deeper is plain words.
- **Quotes.** In a quoted part `\"` is a quote and `\\` is a backslash.
- **Case.** `match-case:x` matches its value with its case, `ignore-case:x` without, also against the argument
  `match_case`. The value is a word, a quoted part or a group, and the rule holds for every term in it.
- **Scopes.** `line:`, `block:`, `section:`, `task:`, `task-todo:` and `task-done:` take a word, a quoted part
  or a group as their value. The file matches when the value, read as a query of words, quoted parts, regular
  expressions, groups, `OR` and `-`, matches inside one line, one block, one section or one task of the text.
  - A *section* is a heading line and the lines up to the next heading line; the lines before the first heading
    line are a section. A heading line has at most three spaces, then one to six `#`, then a space or its end.
    A line inside a fenced code block (a line that begins with three backticks or three tildes opens it, the
    next such line closes it) is no heading line (c). Headings underlined with `=` or `-` are not read (c).
  - A *block* is a run of lines without an empty line between them. A heading line is a block of its own. A
    line that begins a list item (after spaces and `>` marks: `-`, `*` or `+` and a space, or digits, then `.`
    or `)` and a space) begins a block. A fenced code block is one block, with its empty lines (c).
  - A *task* is a block that begins a list item whose text begins with `[`, one character, `]` and a space.
    `task-todo:` wants a space as that character, `task-done:` any other (c).
- **Regular expressions.** A term `/…/`, alone or as the value of `file:`, `path:`, `content:`, `line:`,
  `block:`, `section:`, the task operators, the case operators, or inside a group that is such a value. `\/`
  is a slash inside it. Read with the crate `fancy-regex` 0.16.2, which is in `Cargo.lock` already: it knows
  look-around and back-references, as the expressions of JavaScript that Obsidian uses do (c). Case is ignored
  unless the case rule says otherwise. An expression that cannot be compiled is a word with its slashes. A
  search of an expression that ends with an error (the limit of steps of the crate) is no match in that text.
- **Properties.** `[key:null]`: the property is there and has no value. `[key:<5]` and `[key:>5]`: one value
  of the property is a number below or above the number. The value may be a quoted part (a value of the
  property equals it, by the case rule (c)), a regular expression, or terms with `OR`, `-` and parentheses:
  `[status:Draft OR Published]`. The key may be a quoted part or a regular expression. A plain `[key:value]`
  matches as before: a value contains the text.
- **Lines of a result.** The words, the quoted parts and the matches of regular expressions that are not
  negated, also those inside `content:`, the scopes and the case operators, give the `lines`, their marked
  `matches` and the `count` of a `SearchResult`, as words did before.
- **Order.** `Relevance` is the order of before. By name: the file name without its folders, case ignored,
  then the path. By time: `ModifiedNewest` and `CreatedNewest` put the newest first, the other two the oldest;
  a note without that time comes last; equal times go by path. The order is made before `limit` cuts.
- **The time of expressions.** Measured on the first build of this section: `/((a+)\2?)+$/` over 300 notes
  of 2,000 bytes took 7.4 s, 25 ms for each note, until the limit of steps ended each search. So the regular
  expressions of one call of `search_with`, `search` or `matching` have 300 ms together (c). When that time
  is used up, the expressions of the query match nothing in the notes that are left, and `search_with` says
  so with `cut_short`. A call without an expression, or one that stays in its time, has `cut_short` false.
  These three are for the main thread. `search_until` and `matching_until` take a `Stop` and are for another thread:
  the expressions have the time they need, and `Stop::stop` ends the call. The search panel, the search of the
  graph, the groups of the graph (`Query::has_expression`) and `search.query` of the agent API use them.
- **Speed.** A query with none of the new forms costs what it cost before: the ignored benchmarks of the crate,
  run once before the first change and once after the last, stay within 10 %. The text of a note is cut into
  lines, blocks, sections or tasks only for a query that has such a term. An expression is compiled once for a
  query, not once for a note. New ignored benchmarks over 10,000 notes of 2,000 bytes give the times of
  `section:(a b)`, `task-todo:x`, `/\d{4}-\d{2}-\d{2}/` and `[key:>5]`; the report has them.
- Not built here: the search panel of the app (the case button, the order, "Explain search term", "Copy search
  results": a later task of the app); search results embedded in a note (a `query` code block); Bases.

### olivin-graph-view: display, forces, keys and the menu of a node

```rust
/// How nodes, links and labels are drawn. `Default` is the look of before this wave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphDisplay {
    /// An arrowhead at the end of every link that is drawn, at the node the link points to.
    pub arrows: bool,
    /// Moves the zoom at which the labels appear: -3.0 to 3.0, 0.0 at first.
    pub text_fade: f32,
    /// Multiplies the radius of every node: 0.1 to 5.0, 1.0 at first.
    pub node_size: f32,
    /// Multiplies the width of every link: 0.1 to 5.0, 1.0 at first.
    pub link_thickness: f32,
}

/// The forces of the layout, each as a factor of its value of before this wave: 0.0 to 4.0, 1.0 at first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphForces { pub center: f32, pub repel: f32, pub link: f32, pub distance: f32 }

impl GraphView {
    pub fn display(&self) -> GraphDisplay;
    pub fn set_display(&mut self, display: GraphDisplay, cx: &mut Context<Self>);
    pub fn forces(&self) -> GraphForces;
    pub fn set_forces(&mut self, forces: GraphForces, cx: &mut Context<Self>);
}

pub enum GraphViewEvent {
    NodeActivated(String),
    /// The user asked for the menu of a node: its id, and the place of the pointer in the window.
    NodeMenu { id: String, position: Point<Pixels> },
}
```

- The names and what each setting does are those of Obsidian's graph (o: "Graph view", "Display", "Forces").
  The ranges and the factors are ours (c). A value out of its range, or one that is not a number, is taken as
  the nearest end of the range, or as the first value.
- `text_fade`: the two zooms between which a label fades in (0.9 and 1.5 before this wave) are both divided
  by 2 to the power of `text_fade`: with 1.0 the labels are there at half the zoom, with -1.0 at twice the
  zoom.
- `node_size`: the radius a node is drawn with and hit with. The smallest radius on screen stays.
- `link_thickness`: the width of a link on screen. `arrows`: `docs/design.md`, "Graph: arrows".
- `set_forces`: `center` multiplies `LayoutParams::center_strength`, `repel` `repulsion`, `link`
  `link_strength` (the product is at most 1.0, the range of that field), `distance` `link_distance`, each of
  `LayoutParams::default()`. The layout takes the new values and moves again from where the nodes are (as a
  node dragged by the user makes it move); no node jumps. The values stay when `set_graph` brings a new
  graph. At every end of the four ranges the positions stay finite numbers.
- `set_display` and `set_forces` with the values the view has already do nothing: no frame, no restart.
- Keys, while the view has the focus: `+` or `=` zooms in and `-` zooms out about the middle of the view, by
  the factor 1.2 (c); the arrow keys move the picture by 50 pixels (c); with `shift`, four times as far and a
  factor of 1.2 to the power of 4 (c). A key counts as the user taking the camera over, as `set_camera` does.
- A right click on a node sends `NodeMenu`. A right click elsewhere does nothing. The view shows no menu
  itself: the app does.
- Speed: with the settings of before this wave a frame costs what it cost before. With arrows on, the view
  still stays within one display refresh while the picture moves, for 10,000 nodes: it may draw the arrowheads
  of fewer links, by a rule that does not change from frame to frame. Measured with the example `stress`,
  before and after, both in the report.
- Not built here: the controls for these settings and the menu of a node (the app: a later task); "Search
  files" as a filter of the graph (the app); the time-lapse animation.

## Stage 5, wave 7

Sources as before: o = the page of that name in Obsidian's help, c = chosen for Olivine, m = measured on `main`.

### olivin-editor: an escaped pipe in a cell of a table

- Measured (m): in the row `| a\|b | c |` of a table that is shown as a grid, the caret that walks with the right
  arrow stops at the columns 2, 3, 4, 5, 6, 9, 10. Column 4 is between `\` and `|`. A character typed there
  gives `| a\x|b | c |`, `backspace` there gives `| a|b | c |`: the row has one cell more and the table breaks.
- In a table that is shown as a grid, `\|` in a cell is one character. The caret does not stop between its two
  bytes: not with an arrow key (with and without `shift`), not with a move by word, not with a click or a drag,
  not when the host places the caret (`Editor::move_to`) and not with a match of the find row. A caret or an
  end of a selection that would be there is behind the pipe (c).
- `backspace` behind it and `delete` in front of it take both bytes. Typed and pasted text never goes between
  the two bytes.
- The same holds for a table inside a quote, a callout and a list item. In Source mode a table is lines of text:
  `\` and `|` are two characters there, as before.
- Speed: one character typed into a note of 300,000 bytes costs what it cost before (the benchmark of the crate,
  within 10 %).

### olivin-editor: more than one caret

```rust
impl Editor {
    /// Every selection in the order of the text; a caret is an empty range. One entry while there is one caret.
    pub fn selections(&self) -> Vec<Range<usize>>;
}
```

- Today (m): the buffer has one selection (`src/buffer.rs`: `anchor`, `head`). The editor reads neither `alt`
  nor the middle button of the mouse.
- **A caret more** (o: "Multiple cursors"): a click with `alt` and without `secondary` adds a caret at that
  place. On a place that has a caret it takes that caret away, as long as one caret is left (c). The caret
  placed last is the main caret.
- **A rectangular selection** (o: "Multiple cursors", "Rectangular selection"): a drag with `shift` and `alt`,
  or with the middle button. Every row of text on screen from the row of the press to the row of the pointer
  gets one selection: from the place nearest to the x of the press to the place nearest to the x of the
  pointer in that row (c: rows on screen, so a wrapped line gives one selection per row). A row that ends left
  of both gets a caret at its end. The selections of before the drag are gone.
- **Back to one caret:** `escape`, and a click without `alt`, which places the caret as today.
- **Every caret acts as it would alone,** from the last one in the text to the first, and the whole is one
  step of undo: typed text, text committed by an input method, `backspace`, `delete`, `enter`, `tab`, the
  moves by character, by word, to the start and the end of the line and of the note, up and down, each with
  and without `shift`, and the format commands of the editor. Carets that come to the same place, and
  selections that touch or overlap, become one.
- **The clipboard:** "Copy" takes the texts of the selections in the order of the text, joined by line breaks;
  "Cut" removes them too. "Paste": when the text of the clipboard has as many lines as there are carets, every
  caret gets one line, in order; else every caret gets the whole text (c).
- **One caret only** (c): the lists of suggestions do not open while there is more than one caret. No extra
  caret is placed in a table that is shown as a grid, in an embed, a diagram or a formula that is drawn: a
  click with `alt` there does what a click does, and a rectangular selection leaves such rows out.
- **The host:** `cursor()` and `selection()` are the main caret. `move_to`, `move_to_end`, `select_all`,
  `set_text`, `edit`, `insert`, a match of the find row, undo and redo leave one caret (c). `EditorEvent`s are what they
  are with one caret: one event per action.
- Every caret and every selection is drawn as the one of today.
- Speed: with one caret a key costs what it cost before (the benchmark of the crate, within 10 %). One
  character typed at 100 carets in 100 lines one below the other, in a note of 300,000 bytes, costs less than
  8 ms (c; an ignored test prints the time).

### olivin (the app): the search panel uses all the terms

- Today (m): the panel has its field and its results. `Session::search` calls `SearchIndex::search` on the main
  thread for every key (`workspace.rs`, `SearchPanelEvent::Query`). The index of wave 6 can do more
  (`search_with`, `SearchOptions`, `SearchOutcome`, `Query::explain`, `set_times`), and one search can take
  long: `section:(a b)` over 10,000 notes 75 ms, a slow regular expression 315 ms.
- **Off the main thread.** A search runs on a background thread with a copy of the index (m: the copy of an
  index of 10,000 notes costs 1.3 ms). The panel shows the results it has until the answer is there. Only the
  answer to the newest request (the text and the options) is shown; an older answer is dropped. A request that
  has no answer after 200 ms shows "Searching…" in the count line (c). A change of a note while the panel shows
  results starts the search again, as today.
- **The options row** stands below the field (o: "Search": "Change case sensitivity", "Change result sort
  order", "Copy search results", "Configure search settings"; the look: `docs/design.md`, "Search panel:
  options"):
  - "Match case", a switch. On: `SearchOptions::match_case`.
  - The order, a menu of the seven values of `SearchSort` in their order: "Relevance" (c: the order of today,
    the first value), "File name (A to Z)", "File name (Z to A)", "Modified time (new to old)", "Modified time
    (old to new)", "Created time (new to old)", "Created time (old to new)". The value in use has a check mark.
  - "More options", a menu: "Explain search term", "Collapse results", "Show more context" (three switches, each
    with a check mark when it is on) and "Copy search results".
- **The times of a note.** The session gives the index the times of a note (`Vault::times`,
  `SearchIndex::set_times`) wherever it gives it the text of that note: when the vault is read, when a note is
  saved, when a file changes on disk, when a file is renamed.
- **Explain search term:** the lines of `Query::explain()` stand between the options row and the results, one
  row per line; the two spaces a line begins with per depth are an inset.
- **Collapse results:** only the rows of the notes with their counts, no line of a note.
- **Show more context:** a hit shows its line and, in fainter text, the line before it and the line behind it
  in the note (c), each whole: the row shows the part around the hit that has room, the tooltip the whole line; an
  empty line is not shown. For this,
  `SearchIndex` of `olivin-index` gets `pub fn text(&self, path: &VaultPath) -> Option<Arc<str>>`: the text of a
  note as it was given to `set`.
- **Cut short:** when `SearchOutcome::cut_short` is true, a line below the count line says "The search took too
  long: some notes may be missing." (c).
- **Copy search results:** puts one line per note of the results on the clipboard, in their order:
  `- [[<the path without ".md">]]` and a line break (c). A file that is no note keeps its whole path. The notice
  "Copied <n> results" follows.
- "Match case", the order and the three switches are kept in the settings file and are there after the next
  start (c). A settings file without them gives: off, "Relevance", off, off, off.
- Not built: the results of a search in a note (the `query` code block); a history of searches.

### olivin (the app): pinned tabs, closing many tabs, a closed tab again, a new tab

- Today (m): the menu of a tab has "Split right", "Split down", the two moves, "Start presentation" and "Close"
  (`groups.rs`, `TAB_MENU_ITEMS`). The commands "Close tab" (`secondary-w`), "Next tab", "Previous tab" and "Go
  to tab 1" to "Go to tab 9" are there. Every tab shows a file or the graph (`workspace.rs`, `Target`).
- **Pin** (o: "Tabs", "Pin a tab"). The menu of a tab has "Pin", for a pinned tab "Unpin". The command "Toggle
  pin of the tab" (`workspace:toggle-pin`, no key) does it for the active tab. A pinned tab:
  - shows the icon `Pinned` where its close button was; a click on the icon unpins it;
  - stands in front of every tab of its group that is not pinned. Pinning moves it behind the last pinned tab
    of its group; unpinning moves it there too, where it is the first tab that is not pinned. A drag or a move
    that would put a tab on the wrong side of that border puts it at the border (c). A pinned tab that goes to
    another group is pinned there;
  - is not closed by "Close", "Close tab", a click with the middle button, or one of the three commands below
    (a tab that is not pinned closes on a click with the middle button, as "Close" closes it: new, c).
    It is closed when its file is deleted and when its vault closes;
  - keeps its pin in the layout file and in a saved layout. A file without the field reads as not pinned.
  When a note is open in two groups, each of its tabs has its own pin.
- **Closing many.** The menu of a tab has "Close others", "Close tabs to the right" and "Close all", below
  "Close". The commands "Close other tabs", "Close tabs to the right" and "Close all tabs" (no keys) do the same
  for the active tab. Each closes tabs of that one group, each as "Close" closes a tab, and leaves the pinned
  tabs. "Close all" on the last group of the window leaves what "Close" on its last tab leaves.
- **A closed tab again.** The command "Reopen closed tab" (`workspace:reopen-tab`; no key at first, because
  `secondary-shift-t` is the theme (m)). The workspace remembers the last 20 tabs that were closed in this
  session (c): what each showed, its group and its place in the strip. The command opens the newest one again:
  in its group at its place when that group is still there, else as the last tab of the active group. An entry
  whose file is gone, or that is open again in that group, is skipped and the next one is taken. Closing the
  vault forgets the list. A tab that closed because its file was deleted is not remembered.
- **A new tab** (o: "Tabs", "Open a new tab"). The command "New tab" (`workspace:new-tab`, `secondary-t`) and a
  button `Add` behind the last tab of every strip open an empty tab in that group (the look: `docs/design.md`,
  "Tabs: pin and the empty tab"). Its title is "New tab". Its document says "No file is open" and has three
  rows that are buttons, named as their commands: "New note", "Open quick switcher" and "Close tab", each with
  the key of its command. A file
  that is opened while an empty tab is the active tab of the group it opens in takes the place of that tab.
  An empty tab closes as any tab. It has no "Pin", no "Split right", no "Split down" and no "Start
  presentation" in its menu; it is not in the history of back and forward, not in the list of closed tabs and
  not in the layout file (c).
- Not built: stacked tabs; a tab in a window of its own; a file dragged from the tree into a group.

### olivin (the app): the controls of the graph

- Today (m): the box of the graph (`src/graph_bar.rs`) has four switches, the choice between the vault and the
  open note with its depth, and the groups. `<vault>/.olivin/graph.json` keeps the groups and nothing else
  (`src/graph_groups.rs`). `GraphView` has `set_display`, `set_forces` and sends `GraphViewEvent::NodeMenu`,
  which the workspace does not answer.
- **"Search files"** (o: "Graph view", "Filters"): a field, the first row of the filters. With a term in it the
  graph shows only the notes the term matches (`Query::parse`, `SearchIndex::matching`) and the links between
  them; a tag, an attachment and a target that is not there are shown when their switch is on and a note that
  is shown has a link to them. An empty field shows every note. The graph is built again 200 ms after the last
  key (c).
- **"Display"** (o: "Graph view", "Display"), a title row and four rows: "Arrows" (a switch), "Text fade
  threshold" (a slider, -3.0 to 3.0), "Node size" (0.1 to 5.0), "Link thickness" (0.1 to 5.0): the fields of
  `GraphDisplay`.
- **"Forces"** (o: "Graph view", "Forces"), a title row and four sliders, each 0.0 to 4.0: "Center force",
  "Repel force", "Link force", "Link distance": the fields of `GraphForces`.
- **A slider:** a press on its track and a drag set the value, in steps of 0.1 (c); with the pointer over it,
  the wheel does nothing; a double click gives it its first value (c). The graph takes every value at once,
  while the thumb moves.
- **"Restore default settings":** an icon button in the title row of the box. The four switches, the field
  "Search files", the display and the forces get their first values. The groups, the choice between vault and
  note and the depth stay (c).
- **Kept with the vault:** the four switches, the term of "Search files", the display and the forces are in
  `graph.json` beside the groups (`"filters"`, `"display"`, `"forces"`), written as the groups are written
  today and not more often than once a second while a slider moves (c). The file keeps the keys it does not
  know. A file without them, or with a value that is no number, gives the first values.
- **The menu of a node:** for `NodeMenu { id, position }` the menu of the app opens at `position`.
  - A note, a whiteboard or another file: "Open" (what a click on the node does), "Open to the right" (in the
    group at the right, as a click on a link with `secondary` and `alt`), "Reveal in file tree", "Copy path"
    (the path in the vault, to the clipboard).
  - A tag: "Search for this tag": the search panel opens with `tag:#<the tag>`.
  - A target that is not there: "Create note": what a click on that node does today.
- The box is never higher than the graph less 16; when its rows need more, it scrolls (c).
- Not built: the time-lapse; the switches of a local graph for incoming, outgoing and neighbour links.

### olivin-whiteboard: selecting, moving and sizing cards

```rust
/// How the board behaves. `Default`: both snaps on, `read_only` off (c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardSettings { pub snap_to_grid: bool, pub snap_to_objects: bool, pub read_only: bool }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    AlignLeft, AlignCenter, AlignRight, AlignTop, AlignMiddle, AlignBottom,
    Row, Column, Grid,
    DistributeHorizontal, DistributeVertical,
    JustifyHorizontal, JustifyVertical,
}

impl WhiteboardView {
    pub fn settings(&self) -> BoardSettings;
    pub fn set_settings(&mut self, settings: BoardSettings, cx: &mut Context<Self>);
    /// Moves or sizes the selected cards. One step of undo.
    pub fn arrange(&mut self, how: Arrange, cx: &mut Context<Self>);
}
```

- Today (m, `src/interact.rs`): a press on a card selects it, with `shift` it is added or removed; a drag on a
  card moves the selection; a drag on the empty board moves the camera; the one selected card has one handle at
  its bottom right corner; the wheel moves the camera and zooms with `secondary`.
- **A drag on the empty board draws a selection box** (o: "Canvas", "Select cards"). When the button comes up,
  every card the box touches is selected; with `shift` held they are added to the selection of before. A press
  on the empty board without a drag clears the selection, as today.
- **The camera** (o: "Pan the canvas", "Zoom the canvas") moves with a drag of the middle button, with a drag of
  the left button while `space` is held, and with the wheel as today. The wheel zooms with `secondary`, as
  today, and with `space` held.
- **Moving** (o: "Arrange cards"). With `alt` held when the drag starts, the drag moves a copy of the selection:
  the copies have new ids, a link between two copied cards is copied with them, the originals stay where they
  are, and the copies are the selection. With `shift` held, the selection moves along one axis only: the one in
  which the pointer is further from where the drag started.
- **Sizing** (o: "Resize a card"). The one selected card has eight handles: its four edges and its four corners.
  A drag on an edge moves that edge, a drag on a corner moves the two edges of it; the opposite edges stay. The
  smallest size is the one of today. With `shift` held the card keeps the ratio of width to height it had when
  the drag started.
- **Snapping** (o: "Canvas settings") while cards are moved or sized:
  - `snap_to_grid`: the edges that move take multiples of 20 board units, the step of the dots.
  - `snap_to_objects`: when an edge or the middle of the box that moves is nearer than 8 view pixels to an edge
    or the middle of a card that does not move and is in the view, it takes that coordinate, and a guide line
    shows there (the look: `docs/design.md`, "Whiteboard: selecting and sizing"). On an axis where a card is
    found, the card wins over the grid.
  - `space` held during the move or the sizing: no snapping.
- **`read_only`:** no input changes the document: no move, no sizing, no new card, no new link, no edit of a
  text, no delete, no undo and no redo, no `arrange`. Selecting, the camera and opening a file card work.
- **`arrange`** (o: "Align and arrange cards") needs two selected cards or more, the two "distribute" values
  three; else nothing changes. "The box" is the smallest rectangle around the selected cards before the change.
  - `AlignLeft`, `AlignCenter`, `AlignRight`: every card has its left edge, its middle or its right edge at that
    of the box. `AlignTop`, `AlignMiddle`, `AlignBottom`: the same for top, middle and bottom.
  - `Row`: the cards in the order of their left edges, side by side from the left edge of the box, 20 apart
    (c), their tops at the top of the box. `Column`: in the order of their top edges, one below the other from
    the top of the box, 20 apart, their left edges at the left of the box. `Grid`: in the order of their top
    edges and then their left edges, in rows of ⌈√n⌉ cards; a cell is as wide as the widest and as high as the
    highest card; cells are 20 apart; the first cell is at the top left corner of the box (c).
  - `DistributeHorizontal`: the card at the far left and the one at the far right stay; the others, in the order
    of their left edges, stand so that the gaps between neighbours are equal. `DistributeVertical`: the same
    from top to bottom.
  - `JustifyHorizontal`: every card gets the left edge and the width of the box. `JustifyVertical`: the top and
    the height.
  - A group that is selected moves as `CanvasDoc::move_nodes` moves it: with the cards inside it. Every
    coordinate is a whole board unit.
- Every change of the document is one step of undo and sends `WhiteboardEvent::Changed`, as today.
- Not built here: the controls for `arrange` and the settings, the menus (a later task); links (the next
  section).

### olivin-whiteboard: links between cards

```rust
/// Where a link has arrowheads (o: "Nondirectional", "Unidirectional", "Bidirectional").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkDirection { None, Forward, Both }

impl WhiteboardView {
    /// The ids of the selected links.
    pub fn selected_links(&self) -> Vec<String>;
    /// The direction all selected links have; `None` when they differ or no link is selected.
    pub fn link_direction(&self) -> Option<LinkDirection>;
    pub fn set_link_direction(&mut self, direction: LinkDirection, cx: &mut Context<Self>);
    /// Gives every selected card and link this colour: `None` takes the colour away, "1" to "6" is a preset,
    /// "#rrggbb" a colour of its own. Any other text changes nothing.
    pub fn set_color(&mut self, color: Option<String>, cx: &mut Context<Self>);
    /// Starts the edit of the label of the one selected link.
    pub fn edit_label(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// Takes the label of every selected link away.
    pub fn remove_label(&mut self, cx: &mut Context<Self>);
    /// Moves the camera to the card at the end of the one selected link that is further from the middle of
    /// the view. The zoom stays.
    pub fn follow_link(&mut self, cx: &mut Context<Self>);
}
```

- Today (m): a drag from a port of the one selected card to another card makes a link (`interact.rs`,
  `connect`); released on the empty board it makes nothing. A link cannot be selected, changed or removed but
  with a card of it. The fields of `olivin_canvas::Edge` are public (`from_side`, `to_side`, `from_end`,
  `to_end`, `color`, `label`), and an arrowhead is drawn at every end that is `End::Arrow`.
- **Selecting a link** (o: "Canvas", "Connect cards"). A click nearer than 6 view pixels to the curve of a link,
  or on its label, selects that link and clears the selection of before; with `shift` the link is added or
  removed. A text card, a file card or a web card under the pointer wins over a link. A group does not: where
  a link runs over the body of a group, the link wins, for a click, for a double click and for the handles at
  its ends (measured: on the example board a press at the middle of two of the three links hit the group).
  `delete` and `backspace` remove the selected links with the selected cards, as one step of undo. "Select all" and a selection box select cards, not links (c).
- **The two ends.** A link that is selected, or that the pointer is over, shows a round handle at each end. A
  drag on a handle moves that end: released over another card, the link ends at that card, at the side that is
  nearest to the pointer; released on the empty board, the link is removed; released over the card of its
  other end, nothing changes (c).
- **A card from a link.** A drag from a port that is released on the empty board makes a text card there, of
  the size a double click makes, with its middle at the pointer; the link goes to it, it is the selection, and
  its text is being edited. One step of undo takes the card and the link away.
- **The label** (o: "Add a label to a connection"). A double click on a link, and `edit_label`, open a field at
  the middle of the link with the label in it. `enter`, `escape` and a click elsewhere end the edit and keep
  the text; a text of only white space takes the label away.
- **Direction:** `None` writes `fromEnd` "none" and `toEnd` "none"; `Forward` writes `fromEnd` "none" and
  `toEnd` "arrow"; `Both` writes "arrow" for both. Reading: an end without a value is what
  `Edge::start_end` and `Edge::finish_end` say.
- Each of `set_link_direction`, `set_color`, `remove_label`, an end of a label edit that changed the text, and
  a drag of an end is one step of undo and sends `WhiteboardEvent::Changed`. A call that changes nothing makes
  no step and sends nothing.
- Speed: finding the link under the pointer on a board of 2,000 links takes less than 1 ms (an ignored test
  prints the time).
- Not built here: the controls and the menus for these functions (a later task); a link that starts and ends
  at the same card.

## Stage 5, wave 8

Marks as before: (o) what Obsidian's help says such an app does, with the page; (m) measured in the code of
`main`; (c) chosen here.

### olivin-whiteboard: the controls of the board and of the selection

```rust
/// What a right click asks the host to show a menu for.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuTarget {
    /// The empty board, at this board point.
    Board(Vec2),
    /// The selected cards: the click was on one of them.
    Cards,
    /// The one selected link: the click was on it.
    Link,
}

/// What kind of file the host lets the user choose for a new card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind { Note, Media }

pub enum WhiteboardEvent {
    // … `Changed` and `OpenFile` stay.
    /// A right click: the host shows its menu at this place of the window.
    Menu { target: MenuTarget, position: Point<Pixels> },
    /// The host lets the user choose a file and adds it as a card with its middle at `at` (a board point).
    PickFile { kind: PickKind, at: Vec2 },
}

impl WhiteboardView {
    /// Removes the selected cards and links: what `delete` does.
    pub fn remove_selection(&mut self, cx: &mut Context<Self>);
    /// Shows the selection in the whole view: what `shift-2` does. Links count with their two cards.
    pub fn zoom_to_selection(&mut self, cx: &mut Context<Self>);
    /// Zoom 1 about the middle of the view.
    pub fn reset_zoom(&mut self, cx: &mut Context<Self>);
    /// Starts the edit of the text of the one selected text card.
    pub fn edit_card(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// A new text card with its middle at this board point, selected, with its text in edit: what a double
    /// click on the empty board does.
    pub fn add_card_at(&mut self, at: Vec2, window: &mut Window, cx: &mut Context<Self>);
}
```

- Today (m): the view draws two groups of buttons at the top right (`control_groups`: zoom in, fit, zoom
  out; undo, redo) and one button at the bottom (`add_button`: a text card). `BoardSettings`, `arrange`,
  `set_color`, `set_link_direction`, `edit_label`, `remove_label` and `follow_link` have no control. The right
  button of the mouse does nothing.
- **The controls of the board** (o: "Canvas", "Zoom the canvas", "Canvas settings"). The first group gets
  "Reset zoom" between "Fit the board" and "Zoom out". Above the first group stands a group with one button,
  "Board settings": it opens a panel with three rows, "Snap to grid", "Snap to objects" and "Read-only", each
  with a check mark when it is on; a click on a row changes that setting (`set_settings`) and leaves the panel
  open. A click outside the panel and `escape` close it.
- **The bar at the bottom** has three buttons: "Add a card" (as today), "Add note from vault" and "Add media
  from vault". The last two send `PickFile` with the board point at the middle of the view. On a read-only
  board the bar is not drawn.
- **The controls of the selection** (o: "Canvas", "Delete a card", "Align and arrange cards", "Change the
  direction of a connection", "Add a label to a connection"). While something is selected, a bar of icon
  buttons stands above the selection, in the middle of its width, 8 view pixels above it; when that is above
  the view, it stands 8 below the selection (c). Its buttons, in this order, each only when its condition holds:
  "Remove" (always); "Set color" (always); "Zoom to selection" (always); "Edit" (one text card and nothing
  else); "Align" (two or more cards); "Line direction" (links and no card); "Edit label" (one link and nothing
  else); "Remove label" (links and no card, and one of them has a label).
  - "Set color" opens a panel with seven round fields: no colour, then the presets 1 to 6
    (`Theme::canvas_color`). A click calls `set_color` and closes the panel. A colour of its own choice has no
    control (c).
  - "Align" opens a panel with thirteen rows, in the order of `Arrange`: "Align left", "Align center", "Align
    right", "Align top", "Align middle", "Align bottom", "Arrange in a row", "Arrange in a column", "Arrange
    in a grid", "Distribute horizontal spacing", "Distribute vertical spacing", "Justify horizontally",
    "Justify vertically" (o). A click calls `arrange` and closes the panel.
  - "Line direction" opens a panel with "Nondirectional", "Unidirectional", "Bidirectional" (o); the one all
    selected links have is checked. A click calls `set_link_direction` and closes the panel.
  - The bar is not drawn while a drag runs and while a text or a label is edited. On a read-only board it has
    "Zoom to selection" only. A press on the bar or on a panel does not reach the board.
- **The right button.** A press with the right button ends an edit that is open. On a card that is not
  selected it selects that card alone; on a selected card it keeps the selection; both send `Menu` with
  `Cards`. On a link (the rules of "Selecting a link") it selects that link alone and sends `Menu` with
  `Link`. On the empty board, and on the body of a group that is not selected, it sends `Menu` with `Board`
  and the board point, and the selection stays (c). The view draws no menu itself: the host does, as for the
  nodes of the graph.
- **Read-only and an open edit.** `set_settings` that turns `read_only` on first ends an open edit of a text
  or of a label, as `escape` does, so that nothing is written after the board is read-only (m: a random run
  found the text of an open edit written after the switch).
- One panel is open at most; opening one closes the other. No control and no panel takes the focus of the
  board away for longer than its click: the keys of the board work after it.
- Not built here: the help panel of the shortcuts; the menus (the host: a later task); a button for a group
  or a web card (the menu of the host).

### Whiteboard: pictures and PDFs on file cards (PDF++ #43)

- A file card of a picture (`file_view::is_picture`) shows the picture, fitted into the card with its aspect ratio kept.
- A file card of a PDF shows one page: the page of its subpath `#page=N` (page 1 without one), rendered for the card
  size by `olivin_pdf::engine` (the reader's renderer; no theme adaptation). On hover the card shows "Previous page" and
  "Next page" buttons that change the card's subpath (one undo step each). Double-click opens the PDF in a tab at that
  page, as for other file cards.
- `WhiteboardView::set_file_images(&mut self, images: HashMap<String, Arc<RenderImage>>, cx)`: the host gives the
  pictures by the same keys as `set_file_texts` (file, or file and subpath). The host decodes and renders off the main
  thread, only for cards it has no picture for or whose file changed, and drops pictures of cards that are gone.
- A card whose picture is not there yet shows its file name and a quiet "Loading…"; a file that cannot be read shows
  its name and the error, never a panic.

### olivin-whiteboard: groups, web cards and what the host does with a card

```rust
/// A selected card, as the host needs it for its menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardInfo {
    pub id: String,
    pub kind: olivin_canvas::NodeType,
    /// A file card: the file as written in the document, and the part of it the card is narrowed to.
    pub file: Option<String>,
    pub subpath: Option<String>,
    /// A web card: its address.
    pub url: Option<String>,
    /// A text card: its text.
    pub text: Option<String>,
}

pub enum WhiteboardEvent {
    // …
    /// The user asked for this address in the browser of the system.
    OpenUrl(String),
}

impl WhiteboardView {
    /// The selected cards, in the order of the document.
    pub fn selected_cards(&self) -> Vec<CardInfo>;
    /// A group around the selected cards, or an empty one with its middle at `at` when no card is selected.
    pub fn create_group(&mut self, at: Vec2, window: &mut Window, cx: &mut Context<Self>);
    /// Starts the edit of the label of the one selected group.
    pub fn rename_group(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// Every group: its id and its label, in the order of the document.
    pub fn groups(&self) -> Vec<(String, String)>;
    /// Selects this card alone and shows it in the whole view, as `zoom to selection` does.
    pub fn jump_to(&mut self, id: &str, cx: &mut Context<Self>);
    /// A file card for this file with its middle at `at`, selected.
    pub fn add_file_card_at(&mut self, file: String, at: Vec2, cx: &mut Context<Self>);
    /// A web card for this address with its middle at `at`, selected.
    pub fn add_web_card(&mut self, url: &str, at: Vec2, cx: &mut Context<Self>);
    /// Makes this card a file card of this file: a file card gets another file and loses its subpath
    /// ("Swap file"), a text card loses its text ("Convert to file"). Its place, size, colour and links stay.
    pub fn set_card_file(&mut self, id: &str, file: String, cx: &mut Context<Self>);
    /// Narrows a file card to a heading ("#Heading") or a block ("#^id"); `None` shows the whole file.
    pub fn set_card_subpath(&mut self, id: &str, subpath: Option<String>, cx: &mut Context<Self>);
    /// Gives a web card another address.
    pub fn set_card_url(&mut self, id: &str, url: &str, cx: &mut Context<Self>);
    /// Copies the selected cards, 20 to the right and 20 down, with the links between two copied cards. The
    /// copies are the selection.
    pub fn duplicate_selection(&mut self, cx: &mut Context<Self>);
}
```

- Today (m): `olivin_canvas::Node` has the fields of all four kinds (`NodeType::Text`, `File`, `Link`,
  `Group`; `subpath`, `url`, `label`), and the view draws them: a web card as its address in the card, a group
  with its label above its top left corner, a file card with its name above and the start of its text
  (`set_file_texts`, by the path as written). Only text cards can be made (`add_card`) and file cards
  (`add_file_card`, in the middle of the view). The label of a group cannot be edited. No card can be copied
  but with `alt` and a drag.
- **A group** (o: "Canvas", "Group cards"). `create_group` with cards selected: a group whose area is the box
  of the selected cards with 20 more on every side; with no card selected: a group of 400 by 300 with its
  middle at `at` (c). The new group lies behind every card (first in `nodes`), has no label, is the selection,
  and its label is in edit. One step of undo.
- **The label of a group.** A double click on the label of a group, and `rename_group`, open a field of one
  line at the place of the label with the label in it. `enter`, `escape` and a click elsewhere end the edit
  and keep the text (the rule of the label of a link); a text of only white space takes the label away. A
  group without a label shows no label, and its field opens at the same place. One step of undo, and only
  when the label changed.
- **A web card** (o: "Canvas", "Add cards from web pages"). `add_web_card` makes a `NodeType::Link` card of
  400 by 300 (c); an address without "://" gets "https://" in front (c); an empty address makes nothing. The
  card shows the host of the address above its top left corner, as a file card shows its name, and the whole
  address in the card (m: it does today). The page itself is not shown: gpui has no web view (m). A double
  click on a web card, and a click with `secondary` on it, send `OpenUrl`. `set_card_url` follows the same
  rules for the address.
- **A file card.** `add_file_card_at` makes a card of the size `add_file_card` uses, with its middle at `at`.
  A card with a subpath shows above it the name, " > " and the subpath without its "#" or "#^" (c). The text
  of a narrowed card is asked from `set_file_texts` under the key of the file followed by the subpath
  ("Notes/Ideas.md#Plan"); a card without a subpath uses the key of today.
- `set_card_file` on a group or a web card changes nothing. `set_card_subpath` and `set_card_url` on a card
  of another kind change nothing. An id that no card has changes nothing.
- **A copy** (o: "Canvas", "Open the card menu", "Duplicate"). `duplicate_selection` gives every copy a new
  id; a link is copied when both of its cards are copied, with its label, colour, sides and ends. A group is
  copied as a card of its own: the cards inside it are copied only when they are selected too (c).
- Each call that changes the document is one step of undo and sends `WhiteboardEvent::Changed`. A call that
  changes nothing makes no step and sends nothing. On a read-only board none of them changes the document;
  `jump_to`, `groups`, `selected_cards` and `OpenUrl` work.
- Not built here: pictures and other media in a card (a later task); the background picture of a group; the
  menus and the pickers (the host: a later task).

### olivin (the app): what a menu does with a file

```rust
// olivin-vault (exception: the worker of this task adds it there)
/// Where a deleted file goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trash {
    /// `.trash/` of the vault.
    #[default]
    Vault,
    /// The trash of the system.
    System,
    /// Nowhere: the file is removed for good.
    Permanent,
}

impl Vault {
    /// `delete` stays and is `delete_as(path, Trash::Vault)`.
    pub fn delete_as(&self, path: &VaultPath, trash: Trash) -> Result<(), VaultError>;
}
```

- Today (m): the menu of a note ("More options", `note_menu.rs`) has five rows; the menu of a file in the
  tree (`sidebar.rs`, `menu_actions`) has "Rename", "Delete", "Add to whiteboard", "Bookmark", "Merge entire
  file with…", "Open to the right"; a folder has "New note here", "New folder here", "Rename", "Delete",
  "Bookmark". `Vault::delete` moves a file or a folder into `.trash/` of the vault. A file is moved by a drag
  in the tree only.
- **New commands,** at the end of the table; each acts on the file of the active tab, and with no file in the
  active tab the status line says "No file is open" (c):

  | Id | Title | What it does |
  |---|---|---|
  | `file:copy-path` | "Copy path" | The path from the vault folder, with `/`, on the clipboard (o: "More options menu"). |
  | `file:copy-full-path` | "Copy full path" | The path from the root of the system, as the system writes it (c). |
  | `file:reveal-in-navigation` | "Reveal file in navigation" | Shows the tree and the row of the file (`Sidebar::reveal`) (o). |
  | `file:show-in-system` | "Show in system explorer" | `App::reveal_path` (o; one title on every system (c)). |
  | `file:open-default-app` | "Open in default app" | `App::open_with_system` (o). |
  | `file:delete` | "Delete current file" | What "Delete" of the tree does (o: "Manage notes"). |
  | `file:duplicate` | "Make a copy of the current file" | A copy beside the file, of any kind and byte for byte, named with the first free number ("Plan 1.md", "Plan 2.md"); the copy opens in a new tab (c). |
  | `file:move` | "Move current file to another folder" | Opens a list of the folders of the vault, the vault folder first as "/", filtered by typing; `enter` moves the file there with the same hooks as a drag in the tree (links, tabs, bookmarks, folds, snapshots) (o: "File explorer", "Move a file or folder"). |

- **The menu of a note,** in this order, with a line between the parts (o: "More options menu"): "Split
  right", "Split down" | "Rename file", "Move file to…", "Make a copy", "Bookmark", "Merge entire file with…"
  | "Copy link to block", "Copy embed of block", "Insert template", "Find in note" | "Copy path", "Copy full
  path", "Open in default app", "Show in system explorer", "Reveal file in navigation" | "Delete file". Each
  row runs its command. The menu scrolls when the window is too low for it.
- **The menu of a file in the tree,** in this order (o: "File explorer", "Use the context menu"): "Open in new
  tab", "Open to the right", "Make a copy", "Move file to…", "Bookmark" or "Remove bookmark", "Merge entire
  file with…" (a note), "Add to whiteboard" (a whiteboard is open), "Copy path", "Open in default app", "Show
  in system explorer", "Rename", "Delete". **Of a folder:** "New note here", "New folder here", "New
  whiteboard here", "Move folder to…", "Bookmark" or "Remove bookmark", "Copy path", "Show in system
  explorer", "Rename", "Delete". The empty part of the tree keeps its two rows.
- **Deleted files** (o: "Manage notes", "Delete a note"). The settings file gets `deleted_files` ("vault",
  "system", "permanent"; first value "vault" (c): the tests of the app and a first delete never reach outside
  the vault). The settings view, "Files and links", gets the choice "Deleted files" with "Olivine trash (.trash
  folder)", "System trash" and "Permanently delete". `Trash::System` uses the crate `trash` 5.4 (m: needs Rust
  1.87; not in the lock file yet). With "Permanently delete", a delete first opens a list with the question
  "Delete <name> for good?" and the rows "Cancel" (marked first) and "Delete" (c). The status line says "Moved
  <name> to the trash", or "Deleted <name>" after a delete for good.
- No test moves a file into the trash of the system: the test of `Trash::System` asks only for the error of a
  file that is not there.
- Not built here: a copy of a folder; "Open in new window"; the path as a URL; files left out of the search
  and the graph ("Excluded files").

### olivin (the app): groups of bookmarks, headings, blocks and the graph

- Today (m): `.olivin/bookmarks.json` holds a flat list of items of the types "file", "folder" and "search",
  each with an optional "title"; keys it does not know are kept (`bookmarks.rs`). The panel shows one row per
  bookmark; its menu has "Rename", "Move up", "Move down", "Remove". "Bookmark the active tab" bookmarks the
  file of a note or whiteboard tab.
- **The file** gets (c: the keys Obsidian's own file uses, as far as known): an item of the type "group" with
  "title" and "items" (a list of items; a group can hold groups), and "collapsed": true while it is collapsed;
  an item of the type "file" with "subpath" ("#Heading" or "#^id"); an item of the type "graph". A file of
  today loads unchanged.
- **Groups** (o: "Bookmarks", "Add a bookmark group"). The bar of the panel gets "New bookmark group": a group
  at the end of the list, with its title "New group" in edit. A row of a group has a chevron and its title; a
  click collapses or opens it; its items stand below it, 16 further in for each level. "Remove" of a group
  removes its items with it (o). "Rename", "Move up" and "Move down" work on a group and inside a group, among
  the items of the same list.
- **A drag** (o: "select and drag"): a row dropped on the row of a group goes to the end of that group; a row
  dropped between two rows goes there, and a line shows the place; a group cannot go into itself or into a
  group inside it. A drag of less than 4 pixels is a click.
- **A heading and a block** (o: "Bookmark a heading", "Bookmark a block"). New commands, at the end of the
  table: `bookmarks:bookmark-heading`, "Bookmark heading under cursor": the heading whose section holds the
  caret; with no heading above the caret the status line says "No heading here". `bookmarks:bookmark-block`,
  "Bookmark block under cursor": the block of the caret, with the id "Copy link to block" gives it (the same
  code). The row shows the name of the note, " > " and the heading, or the id of the block. A click opens the
  note at that place, as a click on a link `[[Note#Heading]]` does (the same code).
- **The graph** (o: "Bookmark a graph"). "Bookmark the active tab" on the graph of the vault adds an item of
  the type "graph" named "Graph"; a click on it opens the graph. On the graph of a note the status line says
  "The graph of a note cannot be bookmarked".
- A bookmark of a heading or a block follows a rename and a move of its file, and goes away with it, as a
  bookmark of a file does; inside groups too. A heading that was renamed is not followed (c).
- Not built here: several files bookmarked at once; a dialog for the title at the time a bookmark is added
  ("Rename" does it); bookmarks of web pages.

### olivin (the app): a tab for a picture and for any other file

- Today (m): a file that is no note and no whiteboard cannot be opened: `Workspace::open_path` reports "<path>
  is not a note or a whiteboard" (`FileKind::Other`). The tree shows such files.
- **A tab for every file.** A file of another kind opens in a tab of its own (`TabKind::File`, a new view in
  `src/file_view.rs`), from the tree, the quick switcher, a link in a note and a layout that is restored. The
  title of the tab is the name of the file with its ending.
- **A picture:** a file that ends in `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.bmp` or `.svg` (m: the
  formats `gpui::ImageFormat` has; `.avif` is not one of them). Its bytes are read off the main thread
  (`Vault::read_bytes`). It stands in the middle of the tab, as large as fits with 16 around it and never
  larger than its own size. A click changes between that and its own size; in its own size the tab scrolls
  when the picture is larger than the tab (c). A picture may have any size: one with a side of more than 8,192 is
  drawn scaled down to that and keeps its own size in the tab. A file that cannot be read as a picture, or that
  would take more than 4 GiB of memory, is shown as any other file, with the line "Cannot show this picture" (c).
- **Any other file** (PDF, sound, video, the rest): a page with the icon `File`, the name of the file, its
  size ("1.2 MB") and the button "Open in default app" (`App::open_with_system`) (c).
- The tab follows a rename and a move of its file, closes when the file is deleted, and loads the file again
  when it changes on disk, as a tab of a note does.
- The panels of the right side show their empty states for such a tab. The commands that need a note do
  nothing for it.
- Not built here: a viewer for PDF, sound and video; zoom steps with the wheel; `.avif`.

### olivin-editor: line breaks, links and blocks of HTML

- Today (m): `src/html.rs` gives a look to pairs of inline tags (`<b>`, `<mark>`, `<span style="color: …">` and
  the others of "olivin-editor: HTML in the text"), draws `<img>` of a file of the vault and hides comments.
  `<br>`, `<a>` and every line of a block of HTML (`LineKind::Html`) are drawn as the text they are.
- **`<br>`** (also `<br/>` and `<br />`, in any case) in a paragraph, a heading, a list item, a quote or a
  callout: in Reading, and in Live Preview while the caret is not in the line, the tag is not shown and the
  text behind it starts on a new line of the same block, at the same inset (c). In a cell of a table it stays
  text: a cell has one line (a later task).
- **`<a href="H">T</a>`** is the Markdown link `[T](H)`: the same look, the same rule of when its tags are
  hidden as `<b>` has, the same click (`OpenUrl` for an address of the web, `OpenLink` for a file of the
  vault), the same entry in the links of the note (c). An `<a>` without `href`, and one with an `href` that
  starts with `javascript:` or `data:`, stays text.
- **A block of HTML** (o: "HTML content": no Markdown is read inside it, and a blank line ends it). When every
  tag in the block is one of `<div>`, `<p>`, `<center>`, `<details>`, `<summary>`, `<h1>` to `<h6>`, `<hr>`,
  `<br>`, `<a>` and the inline tags with a look, the block is drawn without its tags in Reading, and in Live
  Preview while the caret is outside the block (c):
  - A line that holds only tags takes no room. The text between the tags is drawn as the text of a paragraph,
    with the looks of the inline tags.
  - `<center>`, and `align="center"` on a `<div>`, a `<p>` or a heading, centre their lines; `align="right"`
    puts them at the right.
  - `<h1>` to `<h6>` have the look of a heading of that level. They are no headings of the note: not in the
    outline, not a target of a link (c). `<hr>` is the rule that `---` draws.
  - `<details>`: one line with a triangle and the text of its `<summary>` ("Details" without one); the rest of
    the block is hidden until a click on that line opens it, and a second click hides it again. `<details
    open>` starts open. The state is kept while the note is open and is not saved (c).
  - With the caret in the block, and in Source mode, the block is its source, as today.
- A block with any other tag (`<table>`, `<iframe>`, `<script>`, `<style>`, `<video>`, …) stays the text it
  is. Nothing in a note is executed, and nothing is loaded from the web.
- Speed: a line without `<` costs what it cost before. One character typed into 303,890 bytes stays within
  10 % of the time before the change, measured three times in turn before and after
  (`typing_one_character_in_a_big_note_is_fast`).
- Not built: tables of HTML; `<br>` in a cell of a table; lists of HTML; CSS other than `color`.

### olivin-editor: the options of the editor

```rust
/// What the user can switch on and off for the editor of a note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorOptions {
    pub readable_line_length: bool,
    pub line_numbers: bool,
    pub indentation_guides: bool,
    pub pair_brackets: bool,
    pub pair_markdown: bool,
}

impl Default for EditorOptions {
    /// `true`, `false`, `true`, `true`, `true`: what the editor does today, plus the pairs.
    fn default() -> Self;
}

impl Editor {
    pub fn options(&self) -> EditorOptions;
    pub fn set_options(&mut self, options: EditorOptions, cx: &mut Context<Self>);
}
```

- Today (m): the column of the text is at most `MAX_TEXT_WIDTH` (700 at scale 1) wide, in the middle of the
  editor. No line has a number. A list has no lines between its levels. A typed bracket is one character. The
  settings view has no switch for any of this.
- **Readable line length** (o: "Settings", "Editor"). Off: the column is as wide as the editor, less the room
  at its sides that a narrow editor has today (c).
- **Line numbers** (o: "Show line numbers in the gutter"). On: in Live Preview and in Source mode every line
  of the note has its number (from 1, the lines of the source) at the left of the column, right-aligned in a
  gutter that is as wide as the largest number of the note needs, plus 12 to the text (c). A line that wraps
  has its number at its first row. Lines a fold hides have no number; the numbers below go on as in the
  source. A block that is drawn as one thing (a table, a diagram, typeset math) has the number of its first
  line. The line of the caret has its number in `text_muted`, the others in `text_faint`. Reading has no
  numbers (c). The gutter is no place for the caret and takes no click.
- **Indentation guides** (o: "Show vertical relationship lines between list items"). On: every list item that
  has items below it at a deeper level has a line 1 wide from below its mark down to the last of them, in
  Live Preview and in Reading (c).
- **Pairs of brackets** (o: "Pair brackets and quotes automatically"). On: a typed `(`, `[`, `{`, `"` or `'`
  with a selection puts the selection between it and its partner, and the selection stays selected. Without a
  selection the partner is put behind the caret when the character behind the caret is white space, the end
  of the line or a closing bracket; for `"` and `'` the character before the caret must also be no letter and
  no digit (c). A typed closing character that is the next character moves the caret over it. `backspace`
  between an empty pair takes both. Inside a code block and inside inline code nothing is paired (c).
- **Pairs of Markdown** (o: "Pair symbols automatically for bold, italic, code, and more"). On: a typed `*`,
  `_`, `` ` ``, `~`, `=`, `$` or `%` with a selection puts the selection between two of it. Without a
  selection only `` ` `` gets its partner, by the rule of brackets (c): a lone `*` or `_` is more often a
  mark of a list or a part of a word.
- Every caret pairs as it would alone, and a typed character with its partner is one step of undo. Text that
  comes from the clipboard, from a suggestion or from the host is never paired. A field of one line takes no
  options (m: it is `Editor::single_line`).
- **The app** (exception: the worker of this task adds it): the settings file gets `readable_line_length`,
  `line_numbers`, `indentation_guides`, `pair_brackets`, `pair_markdown` with the first values above; the
  settings view, "Editor", gets the switches "Readable line length", "Show line numbers", "Show indentation
  guides", "Auto-pair brackets", "Auto-pair Markdown syntax" (o), each with one line of help; every editor
  of a note tab gets the options when it opens and when a switch changes.
- Speed: with the first values, one character typed into 303,890 bytes stays within 10 % of the time before
  the change, measured three times in turn before and after
  (`typing_one_character_in_a_big_note_is_fast`); with line numbers on it is under 2 ms (one ignored test
  prints it).
- Not built: strict line breaks (a single line break is a line break in every mode, which is what such an
  app does with that setting off); "Smart lists" and "Indent using tabs" as switches; right-to-left text;
  folding switched off.

### olivin (the app): the menus and the pickers of a board

- Today (m): `Workspace::whiteboard_event` does nothing for `OpenUrl`, `Menu` and `PickFile`. So the buttons
  "Add note from vault" and "Add media from vault", the right button on a board and a double click on a web
  card do nothing. `show_file_texts` gives a board the text of every file card under the path of its file.
- **`OpenUrl`:** an address that starts with "http://", "https://" or "mailto:" opens in the system
  (`App::open_url`); any other gives the status line "Cannot open <address>" (c).
- **The picker of a board** is the panel of the command palette (`Modal`): one line of text, and rows that the
  text filters as it filters the commands. `enter` takes the marked row, `escape` and a click outside close
  it and change nothing. It serves:

  | Asked by | Prompt | Rows | `enter` |
  |---|---|---|---|
  | `PickFile` with `Note`; "Add note from vault" | "Add note to board…" | every note of the vault | `add_file_card_at` |
  | `PickFile` with `Media`; "Add media from vault" | "Add media to board…" | every file of `FileKind::Other` | `add_file_card_at` |
  | "Swap file" | "Swap file…" | every note and every other file | `set_card_file` |
  | "Narrow to heading" | "Narrow to heading…" | the headings of the note of the card, in their order | `set_card_subpath` with "#" and the heading |
  | "Add web page" | "Address of the web page…" | none | `add_web_card` with the text |
  | "Edit address" | "Address of the web page…", the address in the line | none | `set_card_url` |
  | "Convert to file" | "Name of the new note…", the first line of the card in the line | none | see below |
  | the command "Jump to group" | "Jump to group…" | the groups of the board by their label, "Untitled group" without one (c) | `jump_to` |

- **"Convert to file"** makes a note with that name in the folder of the board (c), with the text of the card
  as its text, and calls `set_card_file`. A name that is empty, or that a file has, gives the status line of
  the error; the card stays as it is.
- **The menu of a board** has the look and the behaviour of the menu of a node of the graph. Its rows, with a
  line between the parts:
  - `Board(at)`: "Add card" (`add_card_at`), "Add note from vault", "Add media from vault", "Add web page",
    "Create group" (`create_group`), each at the point `at`.
  - `Cards`, by `selected_cards()`. One file card: "Open", "Swap file", "Narrow to heading" (a note), "Show
    whole file" (a card with a subpath). One text card: "Edit" (`edit_card`), "Convert to file". One web card:
    "Open in browser", "Edit address". One group: "Rename group" (`rename_group`). Then, for every selection:
    "Duplicate", "Create group" (not for one group alone), "Zoom to selection", "Remove".
  - `Link`: "Edit label"; "Remove label" (the link has one); "Nondirectional", "Unidirectional",
    "Bidirectional" with a check mark at the one of `link_direction()`; "Remove".
  - On a read-only board the menu has only "Open", "Open in browser" and "Zoom to selection". A menu without
    a row is not opened.
- **The text of a narrowed card.** For a file card with a subpath, `show_file_texts` gives the board the text
  of that part under the path followed by the subpath ("Notes/Ideas.md#Plan"): what an embed of the same
  heading or block shows (`embeds::part`). A part the note does not have gives the whole text (c).
- The command `canvas:jump-to-group`, "Jump to group" (o); without a board in front, and on a board without a
  group, the status line says "No group here" (c).
- Not built: a file dragged from the tree onto a board; "Select all", undo, redo and paste in the menu of the
  board; colours in the menu (the bar above the selection has them).

## Stage 5, wave 9

### olivin (the app): the header is the title bar

The look is `docs/design.md`, "Window", "Title bar".

- The window is opened without a title bar of the system on macOS and Windows: a transparent title bar with the
  buttons of the system on macOS, a hidden one on Windows. On Linux the app asks for the decorations of the system
  and draws its own caption buttons only when it does not get them (`Window::window_decorations`).
- One function without gpui decides, from the platform, the kind of decoration and full screen, how far the content
  of the header starts from the left and whether the app draws caption buttons. The views ask it; tests call it for
  all three platforms on any machine.
- Caption buttons (`debug_selector`: `window-minimize`, `window-maximize`, `window-close`): on Windows each is the
  control area of its kind (`WindowControlArea::Min`, `Max`, `Close`), so the system does the work, snap layouts
  included; on Linux a click minimises, zooms or closes the window. The middle button shows the sign of "restore"
  while the window is maximised.
- Moving: the free parts of the header are the control area `WindowControlArea::Drag` (Windows); on Linux a press
  there followed by a move starts the move of the window (`Window::start_window_move`); on macOS the system moves
  the window by its transparent title bar. A double click on a free part: `Window::titlebar_double_click` on macOS,
  `Window::zoom_window` on Linux, the system on Windows.
- A button or a tab in the header never moves the window, and the header does not take a click that belongs to
  them.
- The picker and the loading screen have the strip too (the same rules, no tabs).
- Not built: the edges that resize a Linux window without decorations of the system; an app menu button on
  Windows and Linux; the window menu on a right click. Known: gpui 0.2.2 has no `start_window_move` on macOS, so
  there the system alone moves the window, and a drag that starts on a tab inside the strip of the system may move
  the window (to be looked at in a window).

### olivin-ui and olivin (the app): themes from theme files

The look is `docs/design.md`, "Window", "Themes".

- A theme is a JSON file in the format of the NotMux themes: `name`, `vars` (a name and its colour), `colors` (a
  role and its colour), `export` (`pageBg`, `cardBg`, `infoBg`). A colour is `#rrggbb`, the name of a var, or the
  empty text (the default text colour).
- Built in, in this order: `dark`, `light`, `one-dark`, `one-light`, `tokyo-night`, `dracula`, `alucard`,
  `anysphere`, `nord-midnight`, `nord-light`, `poimandres-dark`, `poimandres-light`. Their files are the files of
  NotMux, unchanged, in `crates/olivin-ui/assets/themes/`, compiled into the app.
- Custom: every `*.json` in the folder `themes` beside `settings.json`, listed after the built-in ones, sorted by
  name. A built-in theme wins over a custom file of the same name. A file that cannot be read or resolved is not
  listed, and the app says why on the error stream once.
- `olivin-ui` gives the list of names and, for a name, the `Theme` (both without a gpui context, so tests can call
  them), and sets the theme of the app by name. The fields of `Theme` and `theme(cx)` stay as they are: no view
  changes for this.
- The `Theme` of a file: the base is Olivine's dark theme when the page colour is dark (lightness 0.5 or less), else
  the light one. Then these fields are replaced; every other field keeps the value of the base. "n %" is the page
  colour mixed with n % of the text colour, per channel in RGB, opaque.

  | Field | Value |
  |---|---|
  | `background`, `tab_strip` | `export.pageBg` |
  | `surface` | 5 % |
  | `surface_hover`, `control`, `badge` | 9 % |
  | `border` | 12 % |
  | `control_hover` | 14 % |
  | `text` | `colors.text`; when that is empty, the text of the base |
  | `text_muted`, `text_faint` | `colors.muted`, `colors.dim` |
  | `accent`, `accent_text` | `colors.accent` |
  | `accent_hover` | the accent mixed with 15 % of the text colour (c) |
  | `on_accent` | the page colour |
  | `selection` | the accent with alpha 0.4 |
  | `error`, `warning`, `success` | the roles of the same name |

- The setting `theme` holds `system` or a name. `system` is `light` while the system is light, else `dark`. A name
  that is not in the list is `dark`. A settings file written before this (`system`, `dark`, `light`) means what it
  meant.
- The settings view lists "System" and every name of the list, one row each, built from the list
  (`settings-theme-<name>`); a click sets the theme at once and saves it. The button of the ribbon goes on as
  before: system, dark, light.
- Not built: a selector with a preview on the arrow keys; the colours of a theme file for Markdown and code
  (`md…`, `syntax…`) in the editor; the eight hues, the six card colours and the nodes of tags and attachments
  from a theme file (wave 10 says why); reading a custom file again while the app runs.

## Stage 5, wave 10

Four rules that the developer documentation of Obsidian states for its own app, checked against Olivine
(2026-12-10). What Olivine did already is named, so that nobody builds it twice.

### olivin-vault and olivin (the app): no write over a version the app has not seen

Already so, no change: the rename of a property edits an open note through its editor and compares a note on disk
with the text it read before it writes (`property_rename.rs`); passages and the composer compare before they write;
a rename or a move saves every open tab first; a change on disk of an open file is `Ignore`, `Reload` or `Conflict`
(`live::disk_change`); every write is atomic (`Vault::write`); front matter is edited by the three functions of
`olivin-markdown` (`set_property`, `remove_property`, `rename_property`).

New:

- `olivin-vault`: `VaultError::Changed(VaultPath)`, shown as "<path> changed on disk". `Vault::replace(path,
  expected, text)` reads the file; when it holds `expected` it writes `text` as `write` does; when it holds another
  text it writes nothing and gives `Changed(path)`; a file that is not there gives the `Io` error of the read. Known:
  a change by another program between that read and the write is not seen.
- The app keeps, for every file that is open in a tab and that the tab can save, the **base**: the text it last
  took from disk or wrote to disk. There is one base per file, also when the file is open in more than one tab. The
  index of the session is no base: it follows the disk.
- The save of a tab reads the file and then:
  1. the file holds the base: the text of the tab is written;
  2. the file holds the text of the tab: nothing is written, the tab is saved;
  3. the file holds another text (it changed behind the tab, with or without a `Conflict` before): that text is
     kept first as a snapshot (`Snapshots::take_forced`), also when file recovery is off (c: the outside version is
     the user's data); then the text of the tab is written, and the status bar says "<file name> changed on disk;
     that version is in the file recovery". A text that is the newest snapshot already needs no second one. When
     the text cannot be kept, nothing is written, the tab stays dirty and the status bar says why. The drawings of
     a whiteboard (`.svg`) are saved by the same rule;
  4. the file is not there: as before.
  After a write or a reload the base is the text that is now on disk.
- The link rewrite of a rename or a move writes each note with `replace` against the text it read; a note that
  changed in between is in `failed`, as a note that cannot be written is.
- A note may start with a byte order mark (U+FEFF): it stays in the file, and the front matter, headings, tags and
  links are read as if it were not there.
- Not built: a merge of the two versions; a dialog that asks which version to keep.

### olivin-ui: the neutral colours of the graph and of the whiteboard follow the theme file

More rows for the table of "themes from theme files" (wave 9). "n %" is as there.

| Field | Value |
|---|---|
| `graph_node` | `colors.muted` |
| `graph_node_unresolved` | `colors.dim` |
| `graph_node_focused`, `graph_edge_highlight` | `colors.accent` |
| `graph_text` | the text colour |
| `graph_edge` | 17 % |
| `canvas_dot` | on a dark page 12 % (the same as `border`), on a light page 28 % |
| `canvas_card_border` | 30 % |

The shares are those of the two bases, measured from their values (dark: 17.6, 12.8, 29.3; light: 16.7, 28.5,
29.9). These fields keep the value of the base: `palette`, `canvas_colors`, `graph_node_tag`,
`graph_node_attachment`, `highlight`, `scrim`, `shadow`. Why: a theme file has no set of hues (in `dark.json` the
var `green` is `#8a8bbe`, a violet), and the card colour "1" of a whiteboard file means red in every theme.

### olivin (the app): the header of a window that is not active

The look is `docs/design.md`, "Window", "Title bar". The app draws the header and the strip again when the window
becomes active or stops being active. One rule without gpui gives the opacity for "active" and "not active".

### olivin (the app): a saved tab gets its view when it is shown

- When a saved layout is applied (at the start, and by the commands that apply one), a tab that is not the active
  tab of its group gets no view: its file is not read, no editor, whiteboard or graph is made for it. The strip
  shows it with its title, its pin and its place as before.
- The view is made when the tab is shown for the first time, as opening the file makes it. A file that is gone by
  then is treated as a file that is gone when it is opened.
- Everything that goes over the tabs treats a tab without a view as a tab with no unsaved text: save all, a change
  on disk, a rename or a move (the tab follows its file), the rename of a property (its note is a note on disk),
  closing, pinning, moving between groups, the capture of the layout (the tab stays in the layout).
- Not built: a view that is dropped again after a time without use.

## Stage 6: Bases and the web viewer

Two things Obsidian ships as core plugins and Olivine did not have. The behaviour is taken from Obsidian's help pages
"Bases syntax", "Views", "Formulas", "Functions", "Table view", "Cards view", "List view", "Kanban view",
"Create a base" and "Web viewer" (state 2026-11-29). A `.base` file that Obsidian wrote opens in Olivine, and a
`.base` file that Olivine wrote opens in Obsidian.

Two new crates: `olivin-bases` (no gpui) and `olivin-web-view` (gpui). The waves:

| Wave | Crate | What |
|---|---|---|
| 1 | `olivin-bases` | `expr`: the expression language |
| 1 | `olivin-bases` | `model`: the `.base` file as data |
| 1 | `olivin-web-view` | a web page as a gpui element |
| 2 | `olivin-bases` | `query`: the rows, groups and summaries of a view |
| 2 | `olivin` | the web viewer tab |
| 3 | `olivin-base-view` | the four layouts and the toolbar |
| 4 | `olivin` | the base tab, the commands, the embeds |

### olivin-bases: the data a base reads (`lib.rs`)

A base never touches the disk or the index. The app gives it the files:

```rust
/// One file of the vault as a base sees it.
pub struct FileRecord {
    pub path: VaultPath,
    pub size: u64,
    /// Local time, `olivin_vault::dates::Moment`.
    pub created: Option<Moment>,
    pub modified: Option<Moment>,
    /// The front matter of a note in file order; empty for every other file.
    pub properties: Vec<(String, PropertyValue)>,
    /// Tags of the text and of the front matter, without `#`.
    pub tags: Vec<String>,
    /// Every link of the note, embeds included, in source order.
    pub links: Vec<LinkRef>,
}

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
```

`PropertyValue` is `olivin_markdown::properties::PropertyValue`. Dates and their Moment.js format tokens are
`olivin_vault::dates`; they are not written a second time.

### olivin-bases: expressions (`expr`)

The language of filters, formulas and summaries is one language.

- **Values.** Null, boolean, number (`f64`), text, date (with or without a time), duration, list, object, link, URL,
  file, regular expression, and the three display values of `html()`, `image()` and `icon()`. A front-matter text
  that is one wikilink is a link; one that is an `http` or `https` address is a URL.
- **Literals.** Text in single or double quotes, numbers, `true`, `false`, `null`, lists `[a, b]`, regular
  expressions `/…/flags`.
- **Operators.** `+ - * / %`, `== != > < >= <=`, `! && ||`, parentheses, with the usual precedence. A date plus or
  minus a duration text (`"1M"`, `"2 hours"`; the seven units of the page with all their spellings) is a date; a
  date minus a date is a duration. `==` and `!=` work on every pair of values; a link equals a file when it
  resolves to it.
- **Properties.** `name` and `note.name` and `note["name"]` are a note property; `file.name` a file property;
  `formula.name` another formula; `this` the file the base is shown in. The thirteen file properties of the page:
  `backlinks`, `ctime`, `embeds`, `ext`, `file`, `folder`, `links`, `mtime`, `name`, `path`, `properties`, `size`,
  `tags`. Member access `a.b`, index access `a[0]` and `a["b"]`, method calls `a.f(x)`.
- **Functions.** The 68 of the page "Functions": 16 global (`escapeHTML`, `date`, `duration`, `file`, `html`, `if`,
  `image`, `icon`, `link`, `list`, `max`, `min`, `now`, `number`, `today`, `random`), 3 on any value (`isTruthy`,
  `isType`, `toString`), 5 on a date plus its fields, 14 on text plus its fields, 6 on a number, 13 on a list plus
  its fields (`filter`, `map` and `reduce` see `value`, `index` and `acc`), 2 on a link, 5 on a file plus its
  fields, 3 on an object, 1 on a regular expression. Each does what the page says. And `mean()` on a list, which
  the page "Bases syntax" uses in a summary: 69 in all.
- **Formulas see formulas.** A formula may use another one; a circle is an error of every formula in it.
- **Errors.** `parse` gives an error with the byte range and a message. Evaluation never panics and never loops
  without end: a wrong type, an unknown function, a missing property of a missing value give an error value with
  a message, and the caller shows it in the cell. A missing note property is null, not an error.
- **Clock.** `now()` and `today()` read a clock the caller gives, so that tests are exact. `random()` is the only
  function with a result a test cannot fix.

Public: `parse(&str) -> Result<Expr, ParseError>`, `Expr::eval(&self, &Scope) -> Value`, `Value` with an error
variant, `Scope` (the row's file, `this`, the formulas, the `Files`, the clock), and what `query` needs to sort
(`Value::compare`), to group and to print a value (`Value::display`).

### olivin-bases: the base file (`model`)

- `BaseFile::parse(&str) -> Result<BaseFile, ModelError>` reads the YAML; `BaseFile::to_yaml(&self) -> String`
  writes it. An empty file is a base with no filter and no view.
- Top level: `filters`, `formulas`, `properties` (with `displayName`), `summaries`, `views`. A filter is one
  expression text or an object with exactly one of `and`, `or`, `not` over a list of filters. The model keeps
  expressions as text; it does not parse them.
- A view: `type`, `name`, `limit`, `filters`, `groupBy` (`property`, `direction` `ASC` or `DESC`), `groupOrder`
  (a list of texts and `null`), `sort` (a list of `property` and `direction`), `order` (the properties shown, in
  order), `summaries` (property → name of a summary).
- **Nothing is lost.** Every key the model does not know, at the top level, in a property and in a view, is kept
  with its value and its place and is written back. The layout crate reads its settings of a view through
  `View::option(key)` and writes them through `View::set_option(key, value)`.
- **A wrong file is an error, not an empty base.** YAML that does not parse, a `views` that is not a list, a filter
  object with two keys: `ModelError` with a message that names the place. The app shows it and the file on disk
  stays as it is.
- Edits the views need: add, rename, remove, move and copy a view; set the filter of the base or of a view; set
  sort, group, group order, order, limit, summaries; add, rename and remove a formula (a rename also renames
  `formula.<old>` in `order`, `sort`, `groupBy`, `summaries` and `properties`); set a display name.
- Order and style on write: the five top-level keys in the order above, then the unknown keys; a text is quoted
  only where YAML needs it; parse of the written text gives the same `BaseFile`.

### olivin-bases: the rows of a view (`query`)

One call gives everything a layout draws:

```rust
pub fn run(
    base: &BaseFile,
    view: &View,
    /// Properties to evaluate beyond `order`, for the layout: the cover of a card.
    extra: &[String],
    files: &dyn Files,
    this: Option<&FileRecord>,
    now: Moment,
    search: &str,
) -> ViewResult;
```

`ViewResult`, `Column`, `Group`, `Row`, `Summary` and `Problem` are declared in `query.rs`.
`ViewResult::group_keys` has every key the rows of the view have, before `groupOrder` hides a group, in the order
the groups have without `groupOrder`; it is empty when the view has no `groupBy`. The menu of the groups reads it.

- **Rows.** Every file of `files` for which the filter of the base and the filter of the view are both true (a
  missing filter is true; `and`, `or`, `not` as the file gives them; a value counts as true by `isTruthy`).
- **Columns.** The properties of `order`, in order. A cell is the value of the property for the file of the row: a
  note property, a file property or a formula. The name of a column is its `displayName`, else the property
  without `note.` (c).
- **Sort.** By the entries of `sort` in order, each `ASC` or `DESC`, by `Value::compare`; rows that are equal keep
  the order of their paths. No `sort`: by path.
- **Search.** With a search text, only rows of which one shown cell contains the text, case ignored.
- **Limit.** The first `limit` rows after filter, search and sort.
- **Groups.** With `groupBy`: one group per value of the property (a list value puts the row into one group, the
  group of the whole list (c)), ordered by the value in the direction given; rows without a value are the group
  with no value. With `groupOrder`: only the groups listed, in that order; `null` in it is the group with no
  value; an empty list shows no group. Without `groupBy` the result is one group without a key.
- **Summaries.** For each property in `summaries` of the view: the named summary over the values of that column,
  once for all rows and once per group. The fifteen rows of the page are fourteen names (Average, Min, Max, Sum,
  Range, Median, Stddev for numbers; Earliest, Latest, Range for dates; Checked, Unchecked for booleans; Empty,
  Filled, Unique for all; Range is one name for numbers and for dates). They are built in; any other name is a formula of the top-level `summaries`, with `values` as the list.
- **Errors do not stop a view.** An expression that does not parse (a filter, a formula, a summary) is reported
  once in `ViewResult::problems` with its place (`filters`, `views[0].filters`, `formulas.ppu`) and its message. A
  filter that does not parse lets every row pass; a formula that does not parse gives an error value in its cells.
- **Cost.** Each expression is parsed once per run and a formula is evaluated at most once per row. The
  evaluation is linear in the number of files for a base without `file.backlinks`; the sort adds its n log n. A run over 10,000 files with three filters and two formulas is measured once in a test that
  prints the time.

### olivin-base-view: the four layouts

A gpui crate with one view, as the graph view and the whiteboard are: it draws what it is given and reports what
the user did. It reads no file, runs no query and draws no menu; the host does.

```rust
pub struct BaseView { /* an entity; `Render`, `Focusable` */ }

impl BaseView {
    /// `root` is the folder of the vault: a picture of the vault is read from there.
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self;
    /// What to draw: one view of a base and its rows.
    pub fn set(&mut self, view: View, result: ViewResult, cx: &mut Context<Self>);
    pub fn view(&self) -> &View;
    /// The properties the layout needs beyond `order` of this view: the host gives them to `query::run`.
    pub fn extra(view: &View) -> Vec<String>;
    /// The addresses of the pictures on the web this view wants to draw. The host loads them and answers, as it
    /// does for the editor (`olivin_editor::WebPicture`); until then the place of the picture is empty.
    pub fn web_pictures(&self) -> Vec<String>;
    pub fn set_web_pictures(&mut self, answers: Vec<(String, WebPicture)>, cx: &mut Context<Self>);
}

pub enum BaseViewEvent {
    /// A file name, a file link or a card was activated; with the secondary key, in a new tab.
    Open { path: VaultPath, new_tab: bool },
    /// A link that resolves to no file.
    OpenLink { target: String, from: VaultPath },
    OpenUrl(String),
    /// An edited cell, a checkbox, a pasted or cleared cell, a card moved to another column. `None` removes.
    SetProperty { path: VaultPath, key: String, value: Option<PropertyValue> },
    /// A card moved to another column of a view grouped by `file.folder`. `None` is the root.
    MoveFile { path: VaultPath, folder: Option<VaultPath> },
    /// The plus of a kanban column or its "New": a note that has these properties, at this place.
    NewNote { properties: Vec<(String, PropertyValue)>, place: NotePlace },
    /// The user changed the view itself: a column width, the order of the groups.
    ViewChanged(View),
    /// A menu the host draws at this point of the window.
    Menu { menu: BaseMenu, position: Point<Pixels> },
}

pub enum NotePlace {
    /// The host decides: every view that is not grouped by `file.folder`.
    Host,
    /// A column of a view grouped by `file.folder`: that folder; `None` is the root. No properties then.
    Folder(Option<VaultPath>),
}

pub enum BaseMenu {
    /// The header of a column: sort, summarize, hide.
    Column(String),
    /// The selected rows or cards.
    Files(Vec<VaultPath>),
    /// A cell of the summary bar.
    Summary(String),
}
```

- **The layout** is `type` of the view: `table`, `cards`, `list`, `kanban`. Any other type (also `map`) shows one
  line, "This layout is not supported: <type>", and the file is not changed.
- **A cell** draws a value by its kind: text; number; a boolean as a checkbox; a date as `YYYY-MM-DD`, with a time
  as `YYYY-MM-DD HH:mm`; a duration in words; a list as chips; a link and a file as a link (a press emits `Open`
  or `OpenLink`); a URL as a link (`OpenUrl`); `image()` as the picture; `icon()` as the icon of that name if
  `olivin_ui` has it, else its name; `html()` as its text without the tags (gpui draws no HTML); an error as its
  message in `error`; null as nothing.
- **Table.** One row per file, one column per property of `order`. A header that stays while the rows scroll;
  the rows are drawn only where they are seen (10,000 rows scroll at the frame rate). A drag at the right edge of
  a header sets the width of the column (`columnSize`, a mapping of property to width) and emits `ViewChanged`. A
  right press on a header emits `Menu(Column)`. Row heights `rowHeight`. With groups: a header row per group, with
  the summaries of the group in their columns. With summaries: a bar at the bottom; a press on one of its cells
  emits `Menu(Summary)`.
- **Table: cells and keys.** A press selects a cell; Shift and a press, or Shift and an arrow, a range; the arrows
  move; Tab and Shift-Tab the next and the previous cell; Home and End the first and the last column; PageUp and
  PageDown a page; secondary-A all cells of the group; Escape clears the selection. Enter on a checkbox toggles
  it; Enter or a double press on another cell of a note property opens a text field in the cell, Enter there
  writes (`SetProperty`, the text read as the kind the property has in that note: number, checkbox, date, list,
  text), Escape leaves. Backspace clears the selected cells of note properties. secondary-C copies the selection
  as lines of tab-separated text; secondary-V pastes such text from the selected cell on, one `SetProperty` per
  cell; a line break at the end of the text starts no row. A cell of a file property or of a formula is not edited. A right press on a selection emits `Menu(Files)`.
- **Cards.** A grid of cards of the width `cardSize` (200 without it). The cover is the property named by `image`:
  a link to a picture of the vault, a URL of a picture, or a hex colour that fills it; its height is the width
  times `imageAspectRatio` (1 without it); `imageFit` `contain` fits the picture in, anything else covers. Below:
  the first property of `order` as the title, the others one per line. A press emits `Open`.
- **List.** One line per file: the first property of `order`, then the others after the `separator` (", " without
  it); with `indentProperties` true the others stand below it, indented, as "name: value". `markers` is `bullet`
  (also without it), `number` or `none`.
- **Kanban.** One column per group, the group with no value as "None". A card is a card of the cards layout. A
  card dragged to another column emits `SetProperty` with the value of that column, or `MoveFile` when the view is
  grouped by `file.folder`; a card of a file that is no note moves only between folders. The plus in the head of a
  column and "New" at its foot emit `NewNote` with the value of the column. A head dragged to another place sets
  `groupOrder` and emits `ViewChanged`. When the view is grouped by a formula or by a file property other than
  `file.folder`, cards and columns do not move and the plus is not shown. Column width `columnWidth` (260 without).
- **Settings of a view** are read and written through typed calls on `View` in `olivin-bases` (`option_text`,
  `option_number`, `option_bool`, `option_numbers` for a mapping of text to number, and the four `set_option_…`),
  so that no other crate names a type of the YAML library.
- **Keys of the settings** that have no source in Obsidian's pages and are chosen here until a file written by
  Obsidian shows the real ones: the values of `rowHeight` (`short`, `medium`, `tall`, `extra-tall`), `image`,
  `separator`, `indentProperties`, `markers`, `columnWidth`. A value the view does not know counts as not set.

### olivin-web-view: a web page as a gpui element

A native web view of the system (WKWebView on macOS, WebView2 on Windows) is a child of the window. **It is drawn
above all gpui content of the window; gpui cannot draw over it.** Everything in this crate follows from that.

```rust
pub struct WebView { /* an entity; `Render` */ }

pub enum WebViewEvent {
    Address(String),
    Title(String),
    Loading(bool),
}

impl WebView {
    /// Never fails: without a native web view the element shows the stand-in.
    pub fn new(address: &str, window: &mut Window, cx: &mut Context<Self>) -> Self;
    /// `address()` is the new address at once, with or without a native view. A refused address changes nothing.
    pub fn load(&mut self, address: &str, cx: &mut Context<Self>);
    pub fn back(&mut self, cx: &mut Context<Self>);
    pub fn forward(&mut self, cx: &mut Context<Self>);
    pub fn reload(&mut self, cx: &mut Context<Self>);
    /// Gives the keyboard to the page; nothing while the native view is hidden or missing.
    pub fn focus(&mut self, cx: &mut Context<Self>);
    pub fn address(&self) -> &str;
    pub fn title(&self) -> Option<&str>;
    pub fn loading(&self) -> bool;
    /// The owner says in every frame whether the page may be seen: its tab is the shown one and nothing of gpui
    /// is drawn above the tab area.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>);
    /// The last word of the owner.
    pub fn shown(&self) -> bool;
    /// Why there is no native web view, if there is none.
    pub fn unavailable(&self) -> Option<&str>;
    /// Runs `script` in the page and gives its value. `Err` with one sentence: no native view, no value, or the page
    /// ended before the answer. When the value has a text `url` that is not `address()` and has the same origin, it
    /// becomes `address()` (with `WebViewEvent::Address`): a page changes its address by script without a load, but
    /// never to another origin. A `url` of another origin changes nothing: a page can lie, and the load tells it.
    pub fn run(&mut self, script: &str, cx: &mut Context<Self>) -> Task<Result<serde_json::Value, String>>;
}

/// `None` for an empty text; a text without a scheme gets `https://`.
pub fn normalize_address(text: &str) -> Option<String>;
```

- **Shown only when three things agree:** the owner said `set_shown(true)`; the element was laid out in this frame;
  its bounds cut with the content mask are not empty. In every other frame the native view is hidden. When the
  entity is dropped the native view goes with it.
- **Place.** The native view gets the bounds of the element, cut with the content mask, in logical pixels, in every
  frame in which they changed.
- **Stand-in.** While the native view is hidden or missing, the element paints `background` and, in the middle, the
  title and the address (`docs/design.md`, "Web viewer"). So a menu or a dialog opens over the stand-in, or over the picture
  of the page ("Covering" below).
- **Focus.** A mouse press in the window outside the page gives the keyboard back to the window.
- **`automation`**: the scripts that read a page and act on it, and the refs (`RefMap`), as plain functions without
  gpui. They come from NotMux (`browser_automation.rs`, MIT), which ported them from agent-browser of Vercel Labs
  (Apache-2.0); `packaging/THIRD-PARTY-NOTICES.md` has both notices. Every text of a call goes into a script as a JSON
  string. Rules: a selector leads to exactly the element it was made for (checked when it is made); the name of a
  text field never comes from its value; a script gives `{"url", "ok", "error", "value"}`. What they do is in "The
  pages of the web viewer" of the agent API.
- **The page gets nothing of the vault.** No handler for messages of the page, no own scheme, no developer tools;
  a script carries only what the call of an agent gave. Only `http`, `https` and `about:blank` are loaded; any other address the page
  wants is refused, and the owner gets no event for it. A link that asks for a
  new window loads in the same view. A download is refused.
- **Linux has no native web view yet.** The child view of the library takes only an Xlib window; gpui 0.2.2 gives
  an XCB window on X11 and a Wayland surface on Wayland. There `unavailable()` says so and the element shows the
  stand-in; the library is not a dependency on Linux. The same stand-in shows when Windows has no WebView2 runtime.
- **A test window has no native view.** gpui's test window has no window handle (asking for it is a panic). With
  the feature `test-support`, and in the tests of this crate, `new` builds no native view and `unavailable()`
  says so; a crate that tests with a `WebView` turns the feature on in its dev-dependencies.
- **Tests** are headless: the address rule, the three-way rule of being shown (with the native view behind a small
  trait so that a test counts the calls), the stand-in, the events. A native view cannot be built in a test window.

### olivin (the app): the web viewer tab

- **A tab kind.** `Target::Web(address)` and `TabKind::Web`. Its view is one `olivin_web_view::WebView`. Like every
  tab it gets its view when it is shown the first time. It has no file, no save state and no base.
- **Title and icon.** The title of the page; before the page gave one, the host of the address; with an empty
  address "Web viewer". The icon is `Window`.
- **The view header of a web tab** (`docs/design.md`, "Web viewer: the header"): back, forward, reload, the address
  field, open in the browser. Enter in the field loads `normalize_address` of its text and gives the focus to the
  page; Escape puts the address of the page back. The field follows `WebViewEvent::Address` while it has no focus.
- **Layout.** A web tab is saved in a layout as the object `{"web": "<address>"}` among the tabs of its group (a
  file is a text, the graph is `"graph"`). An address is never read as a path.
- **Links.** Setting `web_viewer_links` (off at first; row "Open web links in the web viewer" in the settings
  under the row for pictures from the web): when on, an `http` or `https` address of a note, of a page preview and
  of a whiteboard card opens as a web tab in the focused group, or shows the web tab that has this address
  already; any other address, and every address while the setting is off, goes to the system as today.
- **Commands** (no keys at first): `web-viewer:open` "Web viewer: Open" (a web tab with an empty address, the
  focus in the field), `web-viewer:back` "Web viewer: Go back", `web-viewer:forward` "Web viewer: Go forward",
  `web-viewer:reload` "Web viewer: Reload", `web-viewer:focus-address` "Web viewer: Focus address",
  `web-viewer:copy-address` "Web viewer: Copy address", `web-viewer:open-in-browser` "Web viewer: Open in default
  browser". The last six act on the shown web tab of the focused group and do nothing elsewhere.
- **Covering: one rule in one place.** `Workspace::content_covered` is true in a frame in which gpui draws
  something above the tab area or the mouse must not be lost to a page: the palette, the quick switcher, the
  settings, a dialog (move, delete, board picker, recovery), the slides, any menu (of a note, of the graph, of a
  board, of a tab, of the file tree, of the search panel, of the properties), the page preview, a suggestion list
  of an editor, a drag of a tab, of a file or of a splitter, and any drag gpui knows. In every frame the workspace
  says to each web view it holds: `set_placed(its tab is the shown tab of its group, content_covered)`. On macOS a page that gets covered is drawn into
  a picture first (`NativeView::picture`), gpui paints that picture in its place, and the native view goes one frame
  later: nothing vanishes under a menu, a dialog or a drag. Where there is no picture (Windows, a page that was not
  visible yet) the stand-in shows. A new
  overlay of the app is added to this one function.
- **Known limits.** While a page has the keyboard, the keys of Olivine do not reach it (the web view of the system
  takes them); a click outside the page gives the keyboard back. A tooltip that reaches into the page is cut by
  it. The content of a window that is not active is dimmed, the page is not. On Linux the tab shows the stand-in.

### olivin (the app): the base tab

- **A file with the extension `base` opens as a base tab**: `TabKind::Base`, recognised by the extension in one
  function of the app (`FileKind` stays as it is). Title: the name without `.base`. Icon: `Table`. The tab holds
  the `BaseFile`, the shown view (the first one; a tab remembers its view while it is open) and one `BaseView`.
- **A file that does not read** shows the message of `ModelError` with its place in the tab, and nothing is
  written. A base without a view shows "This base has no view" and the button "Add view" (c).
- **Saving.** Every change of the base made in the tab is written at once with the guarded save of a note
  (`write_tab`): the text is `BaseFile::to_yaml`. A change of the file from outside is read again; the tab keeps
  its shown view if a view of that name is still there.
- **The files a base sees.** One `FileRecord` per file of the vault: for a note its front matter, its tags and its
  links (resolved by the index); for every file path, size and times. They are built off the main thread when the
  first base tab opens, kept for the session, and rebuilt only for the files a change of the vault names. `Files`
  answers `resolve` and `backlinks` from the index.
- **The rows.** `query::run` runs off the main thread: when the tab opens, when the records change, when the base
  or the shown view changes, and 150 ms (c) after the last key in the search field. Until it ends the rows of
  before stay. `this` is the record of the base file; `now` is the clock at the start of the run. `problems` of
  the result show in the status box as "N problems", with the first message (c).
- **The toolbar** (`docs/design.md`, "Base: the toolbar") and its menus:
  - *Views*: the views of the base, a check at the shown one; for each: rename, duplicate, delete; "Add view"
    (a table named "Table", with a number if the name is taken). Below: the layout of the shown view (table,
    cards, list, kanban) and its settings: table, the row height; cards, the card size, the image property, the
    image fit, the aspect ratio; list, the markers, indented properties, the separator; kanban, the column width
    and the three image settings.
  - *Results*: the limit (a number, empty for none); "Copy rows" (the shown rows as tab-separated text with a
    header line (c)); "Export CSV" (a file `<base> - <view>.csv` beside the base, with a number if the name is
    taken (c)).
  - *Sort*: the sorts of the view in order, each with its direction, move up, move down and remove; "Add sort".
  - *Group*: the property (or none), the direction, and "Manual": then the groups of the result with a check each
    (shown or not), move up and move down, "Show all" and "Hide all"; this writes `groupOrder`.
  - *Filter*: two parts, "All views" (the filter of the base) and "This view". A part is a group: its conjunction
    ("All the following are true", "Any of the following are true", "None of the following are true") and its
    rows; a row is an expression in a text field, or a group again; "Add filter", "Add filter group", remove. An
    expression that does not parse is drawn in `error` with its message as the tooltip and is still saved.
  - *Properties*: a search field; the properties shown in the view first, in their order, with a check, move up
    and move down; then all other properties: the note properties the index knows, the thirteen file properties,
    the formulas of the base. A check adds to `order` or removes. A formula has edit (name and expression) and
    delete; "Add formula". A row has "Rename header…" (`displayName`).
  - *Search*: the text of `query::run`. *New*: a new note beside the base file, opened in a new tab (c).
- **What the view reports.** `Open`, `OpenLink`, `OpenUrl`: as from a note. `SetProperty`: the front matter of
  that note is changed with `olivin_markdown::set_property` or `remove_property` and saved with the guarded save;
  a note that is open in a tab is changed in its editor instead. `MoveFile`: the move of the file tree.
  `NewNote`: a note with these properties, beside the base for `NotePlace::Host`, else in the folder named,
  opened in a new tab. `ViewChanged`: stored and saved.
  `Menu(Column)`: sort ascending, sort descending, "Summarize…" with the fourteen names and the formulas of the
  top-level `summaries`, "Rename header…", "Hide". `Menu(Summary)`: the same list of summaries and "None".
  `Menu(Files)`: open, open in a new tab, and the items of a file of the file tree.
- **Pictures from the web** go through the loader of the editor's pictures, under its setting.
- **Commands and the file tree.** `bases:create` "Bases: Create new base" (a file `Untitled.base` beside the
  active file, with one table view; with a number if the name is taken; opened); `bases:add-view` "Bases: Add
  view" (in a base tab). The menu of a folder in the file tree gets "New base".
- **Covering.** The menus of the toolbar and the menus the view asks for count in `Workspace::content_covered`.

### olivin-editor: a view of the host inside a note

The editor shows a view that the app made, in the place of an embed or of a fenced code block. The editor does
not know what the view is. The first use is a base inside a note.

```rust
/// A view of the host and the height it gets in the note.
#[derive(Clone, Debug, PartialEq)]
pub struct HostView { pub view: AnyView, pub height: Pixels }

pub enum Embed { Image(PathBuf), Note { name: String, text: String }, File { name: String }, View(HostView) }

/// A fenced code block the host draws.
#[derive(Clone, Debug, PartialEq)]
pub struct HostBlock { pub language: String, pub text: String, pub range: Range<usize> }

pub enum EditorEvent { /* as before */, HostBlocksChanged }

impl Editor {
    /// The languages of the fenced code blocks the host draws, compared without case. None at first.
    pub fn set_host_languages(&mut self, languages: Vec<String>, cx: &mut Context<Self>);
    /// The blocks of these languages in the order of the text. `text` is what stands between the two fences,
    /// `range` its place in the text of the note, in bytes.
    pub fn host_blocks(&self) -> Vec<HostBlock>;
    /// One answer for every block of `host_blocks()`, in its order. `None` leaves a block a code block.
    pub fn set_host_views(&mut self, views: Vec<Option<HostView>>, cx: &mut Context<Self>);
}
```

- `Embed::View` is drawn as a picture is: for an embed alone on its line in place of the line, as wide as the
  column and as high as the answer says; the text of the line shows while the caret or the selection is on the
  line. Inside other text the embed stays a link, with the view below the text.
- A host block follows the rule of a Mermaid diagram: Source mode shows the code; Reading shows the view in
  place of the block; Live Preview shows the view while the caret and the selection are outside the block, and
  the code while the caret is in it. An arrow key moves the caret into the block as into a diagram.
- The pointer inside a view belongs to the view: a press there moves no caret and starts no selection of the
  note. The keys belong to the view while it, or something in it, has the focus. A press on the text of the note
  gives the focus back to the editor.
- `HostBlocksChanged` is sent when the list of `host_blocks()` is another one, compared by language and text:
  after an edit, and after `set_host_languages`. `set_host_views` never sends it. While the list is the same,
  every view stays with its block, also when the block moves because text above it changed.
- The host writes into a block with `Editor::edit`, with an `Edit` over the `range` of the block.
  `text` and `range` are the lines between the two fences, without the line break before the closing fence. An
  empty block has an empty range at the start of its closing fence: a text written there ends with a line break.
- In the text of an embedded note the blocks stay code blocks.

### olivin-editor and olivin (the app): a base inside a note

- `![[File.base]]` shows the first view of that base below its line, `![[File.base#View]]` the view of that name.
  A code block with the language `base` shows the base its text describes; `this` is the note.
- The app answers the embed with `Embed::View`, and names `base` in `set_host_languages` and answers every
  block with `set_host_views`.
- The embedded base is a `BaseView` of the host inside the note, as high as its rows; one with more than 200 rows is
  6,000 high and scrolls inside (c). It has the view switch and the
  search of the toolbar and no other button. What it reports is handled as in a base tab. A change of the view
  itself (a column width, a group order) is saved to the `.base` file, or into the code block.
- `bases:insert` "Bases: Insert new base": a new base beside the note and its embed at the cursor.

**Not built in this stage:** the map layout (in Obsidian it needs the Maps plugin); undo and redo of property
changes made in a table; the filter picker with three parts (a filter row is its expression text); the reader view, saving a page
to the vault and ad blocking of the web viewer; a page inside a whiteboard card; functions that plugins add.

## Stage 6, beside the waves: the about dialog

### olivin (the app): the about dialog

- Command `app:about` "About Olivine", no key at first. It opens a dialog (`docs/design.md`, "About"): the app
  icon, the name "Olivine", "Version <version>" with the version of the package (`CARGO_PKG_VERSION`), and one
  line of text.
- The icon is the picture the program already holds for the vault picker (`assets/app-icon-256.png`, the green
  crystal). It is in the program once.
- "Copy version" puts `Olivine <version> (<system> <architecture>)` on the clipboard, from
  `std::env::consts::OS` and `ARCH`. "Close", Escape and a press outside the panel close the dialog; the focus
  goes back to where it was.
- While it is open it counts in `Workspace::content_covered`.
- The menu bar (`keys.rs`): "About Olivine" is the first entry of the application menu "Olivine", a separator below
  it, then "Open settings" (`app:open-settings`, the place a macOS user looks for the settings), a separator, then
  "Quit Olivine". The foot of the sidebar has a button that sends the same action (`docs/design.md`, "Foot"): a
  click opens the settings, a click while they are open closes them, as the key does. On macOS this is the system's menu bar. On Windows and Linux gpui 0.2.2 only stores the
  menus and the app draws none, so there the command palette is the way to the dialog.

## Stage 6, beside the waves: whiteboards keep their links on a rename

Until now a rename rewrote the links of notes only (m: `Session::rename`). A file card of a whiteboard kept the
old path and showed a missing file, and a link in the text of a card broke.

### olivin-canvas

```rust
impl CanvasDoc {
    /// Gives every file card whose file moved its new path. `moves` is (old path, new path), each from the
    /// root of the vault with `/`. The `subpath` of a card stays. Returns how many cards changed.
    pub fn retarget_files(&mut self, moves: &[(&str, &str)]) -> usize;
}
```

### olivin-index

```rust
impl LinkIndex {
    /// The edits that keep the links of a text that is no note of the index: `links` are the links of that
    /// text, `from` is the file that holds it. The rules are those of `rename_edits`.
    pub fn rename_edits_in(&self, from: &VaultPath, links: &[Link], moves: &[(VaultPath, VaultPath)]) -> Vec<LinkEdit>;
}
```

`rename_edits` makes its edits for each note through the same code, so there is one rule.

### olivin (the app): `Session::rename`

- A rename also keeps the links of every whiteboard of the vault, by the steps it takes for a note: the new text
  is made before the files move, and written after the move with `Vault::replace`.
- In a whiteboard two things change: a file card whose file moved gets the new path (`retarget_files`), and a
  link in the text of a text card that would otherwise resolve differently is rewritten (`olivin_markdown::parse`
  of the text of the card, `rename_edits_in` with the path of the whiteboard, then `set_text`).
- A whiteboard without a change is not written. A whiteboard that cannot be read, cannot be parsed or cannot be
  written goes into `Renamed::failed` with the reason, and the rename goes on.
- The path of a written whiteboard is in `Renamed::change`, and an open tab of it is treated as an open tab of a
  rewritten note is: it shows the new text, and what the user changed and did not save is not lost.


## Stage 7: the agent API

An agent (a coding agent in a terminal, a script) steers the running app through a local connection: it reads and
changes the vault, runs every command of the palette and reads the state of the window. The user decides per agent
what it may do, and can widen or narrow that at any time. The work of this stage is on the branch `agent-api`.

| Part | Crate | What |
|---|---|---|
| Core | `olivin-agent-api` (new, no gpui) | The wire, the method list, the access rules, the profiles file, the endpoint files, the server, the client. |
| Host | `olivin` (the app) | Starts the server, answers every method, asks the user, the settings page. |
| Tool | `olivin-cli` (new, a program) | The command line program for agents and people; it is also the MCP server. |

Facts this design rests on: Obsidian's command line tool (help page "Obsidian CLI") steers the running app and has one
switch, on or off, and no rule per agent. The release build of `olivin` has no console on Windows
(`windows_subsystem = "windows"` in `crates/olivin/src/main.rs`), so the command line program is a program of its own.

### olivin-agent-api: the wire

- A TCP connection to `127.0.0.1:<port>`. The server binds port 0, so the system picks the port.
- JSON-RPC 2.0. One message is one JSON object in one line, UTF-8, ended by `\n`. A line longer than 8 MiB ends the
  connection.
- The first request of a client is `auth` with the params `{"token": "<token>", "client": "<free text>"}`. The
  result is `{"profile": "<name>", "api": 1}`. A wrong token, or another method before `auth`: the error
  `unauthorized`, then the server closes the connection.
- A message without `id` from a client is not run and gets no answer.
- An event is a notification from the server: `{"jsonrpc":"2.0","method":"event","params":{"kind":"file.changed","paths":["a.md"]}}`.
- One request at a time per connection: the server reads the next line after it has answered. At most 16 connections;
  one more is closed at once.
- An error has a number in `error.code` and its name in `error.data.code`:

| Name | Number | When |
|---|---|---|
| `parse_error` | -32700 | The line is not JSON. |
| `invalid_request` | -32600 | The line is JSON and is not a JSON-RPC 2.0 request. |
| `method_not_found` | -32601 | The method is not in the method list. |
| `invalid_params` | -32602 | A required param is missing, a param has the wrong kind, a name is not a param of the method, a path is one `VaultPath::new` refuses, an event kind is unknown. |
| `internal` | -32603 | The host dropped the call without an answer. |
| `unauthorized` | -32001 | See `auth`. |
| `permission_denied` | -32002 | The profile may not make this call. `error.data.needs` is the rule that allows it. It is missing when a new rule would not help or must not be named: a `deny` rule of the profile refuses the call, or the rule would name a file the profile may not read. |
| `not_found` | -32003 | The file, folder, view or command of the call does not exist. |
| `exists` | -32004 | The file or folder to make exists. |
| `conflict` | -32005 | The call would throw away work: an open tab has changes that are not saved. |
| `failed` | -32006 | The app could not do it; the message says why. Also: no answer of the app within 30 seconds. |

```rust
pub const API_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode { ParseError, InvalidRequest, MethodNotFound, InvalidParams, Internal, Unauthorized, PermissionDenied, NotFound, Exists, Conflict, Failed }
impl ErrorCode {
    pub fn name(self) -> &'static str;   // "permission_denied"
    pub fn number(self) -> i64;          // -32002
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiError { pub code: ErrorCode, pub message: String, pub needs: Option<String> }
impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self;
}
```

### olivin-agent-api: the method list

One list is the source for the server's checks, for the help of the command line program and for the tools of the
MCP server. The host answers every method of it that the server does not answer itself.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access { Read, Write, Control, Admin }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind { Text, Integer, Flag, List, Json }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource { Path, Command, Url, Key }

#[derive(Debug)]
pub struct Param { pub name: &'static str, pub kind: ParamKind, pub required: bool, pub resource: Option<Resource>, pub summary: &'static str }
#[derive(Debug)]
pub struct Method { pub name: &'static str, pub access: Access, pub summary: &'static str, pub params: &'static [Param] }

pub fn methods() -> &'static [Method];
pub fn method(name: &str) -> Option<&'static Method>;
pub const EVENT_KINDS: &[&str] = &["file.created", "file.changed", "file.deleted", "file.renamed", "tab.active"];
```

`Text` is a JSON string, `Integer` a JSON whole number, `Flag` a JSON boolean (missing is false), `List` an array of
strings, `Json` any JSON value. In the table `*` marks a required param and the square brackets name its resource.

| Method | Class | Params |
|---|---|---|
| `app.info` | read | |
| `app.methods` | read | |
| `app.access` | read | |
| `commands.list` | read | |
| `commands.run` | control | `id*` text [command] |
| `files.list` | read | `folder` text [path], `ext` text, `recursive` flag |
| `files.read` | read | `path*` text [path] |
| `files.create` | write | `path*` text [path], `text` text, `open` flag |
| `files.write` | write | `path*` text [path], `text*` text, `force` flag |
| `files.append` | write | `path*` text [path], `text*` text |
| `files.prepend` | write | `path*` text [path], `text*` text |
| `files.patch` | write | `path*` text [path], `old*` text, `new*` text, `all` flag |
| `files.move` | write | `from*` text [path], `to*` text [path] |
| `files.delete` | write | `path*` text [path] |
| `folders.create` | write | `path*` text [path] |
| `search.query` | read | `query*` text, `limit` integer |
| `search.files` | read | `query*` text, `limit` integer |
| `links.outgoing` | read | `path*` text [path] |
| `links.backlinks` | read | `path*` text [path] |
| `links.unresolved` | read | |
| `tags.list` | read | |
| `tags.files` | read | `tag*` text |
| `properties.read` | read | `path*` text [path] |
| `properties.set` | write | `path*` text [path], `name*` text, `value*` json |
| `properties.remove` | write | `path*` text [path], `name*` text |
| `outline.read` | read | `path*` text [path] |
| `graph.read` | read | |
| `bases.views` | read | `path*` text [path] |
| `bases.query` | read | `path*` text [path], `view` text |
| `workspace.tabs` | read | |
| `workspace.active` | read | |
| `workspace.open` | control | `path*` text [path], `new_tab` flag |
| `editor.insert` | control | `text*` text |
| `web.open` | control | `url*` text [url] |
| `web.snapshot` | control | `url*` text [url], `full` flag, `from` integer |
| `web.click` | control | `url*` text [url], `ref*` text, `double` flag |
| `web.fill` | control | `url*` text [url], `ref*` text, `text*` text |
| `web.press` | control | `url*` text [url], `ref*` text, `key*` text |
| `web.select` | control | `url*` text [url], `ref*` text, `values*` list |
| `web.scroll` | control | `url*` text [url], `ref` text, `dx` integer, `dy` integer |
| `web.wait` | control | `url*` text [url], `selector` text, `timeout` integer |
| `web.get` | control | `url*` text [url], `ref*` text, `what*` text, `attribute` text |
| `settings.get` | read | |
| `settings.set` | admin | `key*` text [key], `value*` json |
| `events.subscribe` | read | `kinds` list |

That is 45 methods. `commands.run` reaches every command of the palette; a method of its own exists where a call
needs params or gives a result. What each method does and the shape of its result is in the host's section.

The server answers three methods itself:

- `app.methods`: the list as JSON, per method `{"name", "access": "read", "summary", "params": [{"name", "kind": "text", "required", "resource": "path" or null, "summary"}]}` (kinds `text`, `integer`, `flag`, `list`, `json`; classes `read`, `write`, `control`, `admin`; resources `path`, `command`, `url`, `key`).
- `app.access`: the profile of the connection without its token: `{"profile", "allow", "ask", "deny", "otherwise"}`. It is never refused.
- `events.subscribe`: `kinds` missing or empty means every kind; the result is `{"kinds": [...]}`; a later call replaces the earlier one.

### olivin-agent-api: the access rules

A profile is one agent's permission: a name, a token and three lists of rules.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision { Allow, Ask, Deny }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Otherwise { #[default] Deny, Ask }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub token: String,
    #[serde(default)] pub allow: Vec<String>,
    #[serde(default)] pub ask: Vec<String>,
    #[serde(default)] pub deny: Vec<String>,
    #[serde(default)] pub otherwise: Otherwise,
}
impl Profile {
    pub fn decide(&self, method: &str, resource: Option<&str>) -> Decision;
    /// Why the server does not take this profile: an empty name, a token shorter than 32 characters, a rule that `check_rule` refuses. `None` for a good profile.
    pub fn problem(&self) -> Option<String>;
}

/// The rule that allows exactly this call: `files.write(Projects/x.md)`; without a resource `workspace.tabs`.
/// `*`, `?` and `\` of the resource are written with a `\` in front, so the rule matches this one resource and no
/// other: for the resource `**` it is `files.delete(\*\*)`. An agent cannot get a wide rule out of an `Ask`.
pub fn rule_for(method: &str, resource: Option<&str>) -> String;
/// `Err` with one sentence for the user when `rule` is not a rule.
pub fn check_rule(rule: &str) -> Result<(), String>;

impl Profile {
    /// True when a rule of `deny` matches the call: no rule in `allow` can open it.
    pub fn denied_by_rule(&self, method: &str, resource: Option<&str>) -> bool;
}
/// The `permission_denied` error of a call that `decide` does not allow. `denied_by_rule` is true: the message is
/// "a deny rule of the profile refuses <method>" and `needs` is `None`, because a new rule would change nothing.
/// Else: "permission denied for <method>" with `needs` = `rule_for(method, resource)`.
pub fn refusal(profile: &Profile, method: &str, resource: Option<&str>) -> ApiError;
```

A rule is `<methods>` or `<methods>(<glob>)`.

- `<methods>` is `*` (every method), `@read`, `@write`, `@control` or `@admin` (every method of that class),
  `<group>.*` (every method whose name starts with `<group>.`), or the full name of a method. A group or a name
  that the method list does not have is not a rule, so a typing error does not pass.
- `<glob>` is not empty. `**` is any text, `*` is any text without `/`, `?` is one character that is not `/`, every
  other character is itself. `\` before a character makes that character itself (`\*`, `\?`, `\\`). Both sides are
  brought to the Unicode normal form NFC and then to lower case (`str::to_lowercase`) before they are compared, on
  every system: a file system that ignores case, or that stores `Ä` as `A` and a combining mark, must not open a way
  around a `deny`. A glob that ends in `/**` also matches the text before it, so `deny: ["files.*(Private/**)"]`
  holds for the folder `Private` itself too.
- A rule without a glob matches a call whatever its resource is, also a call without one. A rule with a glob matches
  only a call with a resource that the glob matches.
- The resource of a call is the value of a param that the method list marks: a path in the form `VaultPath` writes
  it, the id of a command, a URL, the key of a setting.

`decide`, in this order: a rule of `deny` matches: `Deny`. A rule of `ask` matches: `Ask`. A rule of `allow`
matches: `Allow`. No rule matches: `otherwise`.

### olivin-agent-api: the profiles file

`<config dir>/olivin/agents.json`, beside `vaults.json` and `settings.json`. It holds tokens, so it is never in a
vault.

```rust
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agents {
    #[serde(default)] pub enabled: bool,
    #[serde(default)] pub profiles: Vec<Profile>,
}
impl Agents {
    /// `<config dir>/olivin/agents.json`, found as `VaultRegistry::load` finds `vaults.json`.
    pub fn default_file() -> PathBuf;
    /// A missing file, or one that is not this JSON: not enabled, no profile. Every profile is kept as written.
    pub fn load_from(file: &Path) -> Agents;
    /// Writes a temporary file in the same folder and renames it. Makes the folder. On Unix the file has mode 0600.
    pub fn save_to(&self, file: &Path) -> io::Result<()>;
    /// The first profile with this token that has no `problem`. The comparison runs over the full length of every token, so its time does not tell how many characters fit.
    pub fn profile_of(&self, token: &str) -> Option<&Profile>;
    /// What the first switch-on writes: enabled, one profile `default` with `allow: ["@read"]`, `otherwise: ask` and a new token.
    pub fn starter() -> io::Result<Agents>;
}
/// 32 bytes from the random source of the system, as 64 hex digits.
pub fn new_token() -> io::Result<String>;
```

The API is off until the user switches it on: with no file, or `enabled: false`, the app opens no port.

### olivin-agent-api: the endpoint files

Every server writes its own file `<config dir>/olivin/run/<pid>-<port>.json`: an app with two windows has two. It
holds no token. The name is not read: a file `<pid>.json` of an older version is found and cleaned up as well.

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint { pub pid: u32, pub port: u16, pub vault: PathBuf, pub api: u32 }
/// `<config dir>/olivin/run`.
pub fn default_run_dir() -> PathBuf;
/// Every endpoint file of `run_dir` whose port takes a connection. A file whose port refuses is deleted: its app is gone.
pub fn endpoints(run_dir: &Path) -> Vec<Endpoint>;
```

### olivin-agent-api: the server

No gpui and no async runtime: threads and blocking calls. The host takes its work from `recv` on a background thread.

```rust
pub struct Server { /* private */ }
impl Server {
    /// Binds `127.0.0.1:0`, writes the endpoint file, starts to accept. Reads `agents_file` now, and again when its modification time or its length changed; it looks at each `auth` and at each request.
    pub fn start(agents_file: PathBuf, run_dir: &Path, vault: &Path) -> io::Result<Server>;
    pub fn port(&self) -> u16;
    /// Blocks until the host has something to do. `None` after `stop`.
    pub fn recv(&self) -> Option<Incoming>;
    /// Sends the event to every connection that subscribed to its kind and whose profile may read every path of it.
    pub fn emit(&self, event: &Event);
    /// Closes the listener and every connection, deletes the endpoint file, ends `recv`. `Drop` does the same.
    pub fn stop(&self);
}

pub enum Incoming { Call(Call), Ask(Ask) }

#[derive(Clone, Debug, PartialEq)]
pub struct Event { pub kind: &'static str, pub paths: Vec<String>, pub extra: serde_json::Map<String, serde_json::Value> }

pub struct Call { /* private */ }
impl Call {
    pub fn profile(&self) -> &str;
    pub fn client(&self) -> &str;
    pub fn method(&self) -> &'static Method;
    pub fn text(&self, name: &str) -> Option<&str>;
    pub fn integer(&self, name: &str) -> Option<i64>;
    pub fn flag(&self, name: &str) -> bool;
    pub fn list(&self, name: &str) -> Vec<String>;
    pub fn json(&self, name: &str) -> Option<&serde_json::Value>;
    /// The decision for a resource the host meets while it works: the active file, a file inside a moved folder.
    pub fn decide(&self, method: &str, resource: Option<&str>) -> Decision;
    /// `decide("files.read", Some(path)) == Decision::Allow`: for every path in a result.
    pub fn may_read(&self, path: &str) -> bool;
    /// `refusal` of the access rules with the profile of this call: the error for a resource `decide` did not allow.
    pub fn refusal(&self, method: &str, resource: Option<&str>) -> ApiError;
    /// Sends the answer. A `Call` that is dropped without one answers `internal`.
    pub fn reply(self, result: Result<serde_json::Value, ApiError>);
}

pub struct Ask { /* private */ }
impl Ask {
    pub fn profile(&self) -> &str;
    pub fn client(&self) -> &str;
    pub fn method(&self) -> &'static Method;
    pub fn resource(&self) -> Option<&str>;
    /// The rule that `Answer::Always` adds: `rule_for` of this call.
    pub fn rule(&self) -> &str;
    /// An `Ask` that is dropped without an answer is `Answer::Deny`.
    pub fn answer(self, answer: Answer);
    /// False as soon as the server waits no more for the answer: the 120 seconds are over, the connection closed or
    /// the server stopped. An answer after that does nothing. A dialog asks this to take a dead question away.
    pub fn waiting(&self) -> bool;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer { Once, Always, Deny }
```

What the server does with a request after `auth`, in this order. The host never sees a call that fails a step.

1. The line: `parse_error`, `invalid_request`.
2. The method: `method_not_found`.
3. The params against the method list: `invalid_params`. A param with the resource `Path` goes through
   `VaultPath::new`; the form it writes replaces the value.
4. The decision. The resources of the call are its marked params that are present, in the order of the method
   list; a call without one has the one resource `None`. `decide` runs for each. One `Deny`: the `refusal` of the
   first denied resource. Else, for each `Ask` in order: an `Incoming::Ask`, and
   the server waits for its answer for at most 120 seconds. `Deny` or no answer: `permission_denied` with `needs`.
   `Always`: the rule goes to the end of the profile's `allow` and the file is saved. `Once`: nothing is kept.
5. `app.methods`, `app.access` and `events.subscribe` are answered here. `app.access` skips step 4. Every other
   method becomes an `Incoming::Call`, and the server waits for `reply` for at most 30 seconds.

Three rules guard the window and the user against a client that runs wild. The numbers are chosen, not measured.

- **Pace.** Every call runs on the main thread of the window, so the server takes at most 20 requests a second from
  one connection, after a first 40 that pass at once (a bucket of 40 that fills with 20 a second). A request over
  that waits for its turn and then runs: it gets no error, so a client needs no retry. `auth` counts too.
- **A denied question is not asked again.** After an `Answer::Deny` the server remembers the rule of that `Ask` for
  the connection: a later call that would ask for the same rule gets `permission_denied` with `needs` at once, with
  no `Incoming::Ask`. No answer in 120 seconds is not remembered. A new connection may ask again.
- **The name of a client is text of a stranger.** `auth` keeps at most 64 characters of `client`, and a control
  character in it becomes a space. `Call::client` and `Ask::client` give that form.

A call that does not come over the wire, for the tests of a host and for a caller inside the app:

```rust
/// Steps 2 to 4 for `profile`, with an `Ask` counted as `Deny`. `Ok`: the `Call` a host answers, and the place where
/// its answer arrives. The three methods the server answers itself are `method_not_found` here.
pub fn local_call(profile: &Profile, method: &str, params: serde_json::Map<String, serde_json::Value>) -> Result<(Call, Answered), ApiError>;

pub struct Answered { /* private */ }
impl Answered {
    /// The answer, once `reply` was called or the `Call` was dropped; `None` before that.
    pub fn take(&self) -> Option<Result<serde_json::Value, ApiError>>;
}
```

### olivin-agent-api: the client

```rust
pub struct Client { /* private */ }
impl Client {
    /// Connects to `127.0.0.1:<port>` and sends `auth`.
    pub fn connect(port: u16, token: &str, client: &str) -> Result<Client, ClientError>;
    pub fn profile(&self) -> &str;
    pub fn call(&mut self, method: &str, params: serde_json::Map<String, serde_json::Value>) -> Result<serde_json::Value, ClientError>;
    /// Blocks until the next event and gives its `params`. An event that arrives while `call` waits is kept, in order.
    pub fn next_event(&mut self) -> Result<serde_json::Value, ClientError>;
}
#[derive(Debug)]
pub enum ClientError { Io(io::Error), Api(ApiError), Protocol(String) }
```

### olivin (the app): the host of the agent API

**Life.** The workspace of an open vault owns the server. `Workspace::set_agents_file(file, cx)` tells it where the
profiles file is, as `set_settings_file` does for the settings; the app calls it at the start with
`Agents::default_file()`. A workspace that was never told a file starts no server, so a test opens no port unless it
gives a file. When the file says `enabled`, the workspace starts `Server::start(file, <folder of the file>/run, <root
of the vault>)`. A start that fails is told in the status line, as "cannot watch the vault" is. The server stops when
the vault or the window closes.

**From the server to the window.** `Server::recv` blocks, so it runs on a thread of its own. What it gives reaches
the workspace on the main thread the way `live::watch` brings the events of the file watcher there.

**Asks.** Until the dialog exists (the next task of the host), every `Incoming::Ask` is answered `Answer::Deny`.

**Calls.** Every method of the list that the server does not answer itself has an answer here; a test walks the list
and fails for a method without one. Rules for all of them:

- A path in a result is given only when `Call::may_read` says yes. A count covers only such paths. An error is a
  result too: its message and its `needs` name a path only when it is a param of the call or `may_read` says yes
  (the active file, a file inside a folder); else the error says that a file is not open to the profile, with no
  `needs`. Every `permission_denied` of the host that may name its path is `Call::refusal`. One thing can show: that a link of a readable note leads to a file the profile may not read, because the
  link is in no list of unresolved links. The name is in the readable note anyway.
- Every `line` in a result counts from 1.
- "The current text" of a file is the text of its open tab, also with changes that are not saved; with no open tab it
  is the file. A method that edits a text (`files.append`, `files.prepend`, `files.patch`, `properties.set`,
  `properties.remove`) edits the current text and saves it: an open tab takes the new text and is saved, so an edit
  of the agent lies on top of what the user typed and never throws it away.
- A file or folder that is not there: `not_found`. A result with nothing to tell is `{}`.
- A path of a call names an entry of `Session::entries()` exactly, character for character. A path that only the
  file system takes for the same file (other case, another Unicode form, a short name of Windows) is `not_found`.
  A new path (`files.create`, `folders.create`, the target of `files.move`) needs its parent folder to be the root
  or such an entry, else `not_found`: no method makes missing folders on the way. So a rule is always checked
  against the name the vault has, and no second name of a folder leads around a `deny`.

| Method | What it does | Result |
|---|---|---|
| `app.info` | | `{"name": "Olivine", "version", "api": 1, "vault": {"name", "root"}}` |
| `commands.list` | Every command of `commands::all()`, with the key the user's hotkeys give it. | `[{"id", "title", "key"}]` (`key` is `null` without one) |
| `commands.run` | Runs the command as the palette does (`Workspace::run_command`). An id that `commands::find` does not know: `not_found`. A command does what it does, also to the file that is active: a rule with a path does not bind it. So a profile gets single commands (`commands.run(graph:open)`), and all of them only when it may do everything. | `{}` |
| `files.list` | The entries of `Session::entries()` below `folder` (missing: the root), only its direct children unless `recursive`; `ext` (without the dot) keeps files of that extension. Sorted by path. | `[{"path", "kind"}]`, kind `note`, `canvas`, `base`, `file` or `folder` |
| `files.read` | The current text. A file that is not text: `failed`. | `{"path", "text", "unsaved"}` |
| `files.create` | `Session::create_new` with `text` (missing: empty). `exists`. `open` then opens it; with `open`, `Call::decide("workspace.open", <path>)` must be `Allow` before anything is made, else `permission_denied` with `needs`. | `{"path"}` |
| `files.write` | Replaces the whole text of a file that exists. An open tab without changes takes the new text. An open tab with changes that are not saved: `conflict`; with `force` the tab takes the new text and is saved. | `{"path"}` |
| `files.append` | Adds `text` at the end of the current text, after a line break when the text does not end with one. | `{"path"}` |
| `files.prepend` | Adds `text` at the start of the current text; in a note with front matter, after the front matter. | `{"path"}` |
| `files.patch` | Replaces `old` by `new` in the current text. `old` is not there: `not_found`. It is there more than once and `all` is not set: `failed`, and the message has the count. | `{"path", "replaced"}` |
| `files.move` | Renames or moves, with the links, as `Workspace::relocate` does. The target is there: `exists`. For a folder, every file in it needs `files.move`: `Call::decide` for each, and one that is not `Allow` is `permission_denied` with `needs`. | `{"path"}` (the new one) |
| `files.delete` | Deletes as the command `file:delete` does after its question, to the place the setting `deleted_files` names. A folder: as `files.move`, with `files.delete`. | `{}` |
| `folders.create` | `Session::create_folder`. `exists`. | `{"path"}` |
| `search.query` | `SearchIndex::search(query, limit)`: the search of the search panel, with its words. `limit` missing: 50; any number. | `[{"path", "count", "name_match", "lines": [{"line", "text"}]}]` |
| `search.files` | `Session::find_files(query, limit)`: the match of the quick switcher. `limit` missing: 20. | `[{"path"}]`, best first |
| `links.outgoing` | `LinkIndex::links(path)`, each with what `LinkIndex::resolve` finds. | `[{"target", "heading", "path"}]` (`path` is `null` when nothing is found or it may not be read) |
| `links.backlinks` | `LinkIndex::backlinks(path)`. | `[{"path"}]` |
| `links.unresolved` | Every link of a readable note that `resolve` does not find. | `[{"target", "from": [path]}]` |
| `tags.list` | `tags()` of the index. | `[{"tag", "notes"}]`; a tag with no readable note is left out |
| `tags.files` | `tagged(tag)` of the index. | `[{"path"}]` |
| `properties.read` | `olivin_markdown::properties` of the current text. | `[{"key", "value"}]`, the value as JSON: text, number, boolean or a list of texts |
| `properties.set` | `olivin_markdown::set_property`. A `value` that is no text, number, boolean or list of texts: `invalid_params`. | `{}` |
| `properties.remove` | `olivin_markdown::remove_property`. No such key: `not_found`. | `{}` |
| `outline.read` | `LinkIndex::headings(path)`. | `[{"level", "text", "line"}]`, lines count from 1 |
| `graph.read` | `Session::graph` with the default options. | `{"nodes": [{"id", "kind", "degree"}], "edges": [[id, id]]}`; a note node that may not be read is left out with its edges |
| `bases.views` | The views of the base file. A file that does not parse: `failed` with the message of the parser. | `[{"name", "layout"}]` |
| `bases.query` | The rows of `view` (missing: the first), by the query the base tab runs. No view of that name: `not_found`. | `{"view", "columns": [text], "rows": [{"path", "values": [json]}]}` |
| `workspace.tabs` | Every tab, group by group. A file tab that may not be read is left out. | `[{"group", "index", "kind", "path", "url", "title", "active", "pinned", "unsaved"}]`, kind `note`, `canvas`, `base`, `graph`, `web`, `file` or `empty`; `path` and `url` are `null` where a tab has none |
| `workspace.active` | The active tab as in `workspace.tabs`; for a note also the caret and the selection of its editor (`Editor::cursor`, `Editor::selection`). A file that may not be read: only `kind`. No tab: `null`. | the tab, plus `"cursor"` and `"selection": {"start", "end", "text"}` |
| `workspace.open` | `Workspace::open_path`. With `new_tab`: first the command `workspace:new-tab`, then the path opens in that tab. | `{}` |
| `editor.insert` | The active tab is a note (else `failed`) and `Call::decide("files.write", <its path>)` is `Allow` (else `permission_denied`, with `needs`): `Editor::insert`, which replaces the selection as typing does. | `{"path"}` |
| `web.open` | `Workspace::open_web_link`. `failed` with the cause in the message: "web pages in the app are off (the setting web_viewer_links)" when `Workspace::web_links_enabled` is false, else "not an http or https address: <url>" when the address is none. | `{}` |
| `web.snapshot`, `web.click`, `web.fill`, `web.press`, `web.select`, `web.scroll`, `web.wait`, `web.get` | "The pages of the web viewer", below. | below |
| `settings.get` | The settings as the settings file holds them. | the JSON object of the file |
| `settings.set` | The object of `settings.get` with `key` set, read back by the loader of the settings file. A key the object does not have: `not_found`. A value the loader does not keep: `invalid_params`. Then applied and saved as a change in the settings page is (`Workspace::settings_event`). A key the settings page cannot change, so that no `SettingsEvent` fits: `failed`. | `{}` |

**The pages of the web viewer.** An agent reads a page as an outline in which every element has a ref (`e3`), and
acts on refs. The scripts and the refs are in `olivin_web_view::automation`; the host finds the page, runs the
script and answers the call when the script is done (the call is kept until then; the window goes on).

- **The address is the permission.** `url` is the address of the page the call is for, as `workspace.tabs`,
  `web.snapshot` or a `conflict` gave it. The rules are checked against it (`web.click(https://example.com/**)`).
  The script compares it with `location.href` before it reads or does anything, in the page and in the same turn;
  when the page is at another address, nothing is read or done: `conflict`, "the page is at <address>". So a rule
  for one site never holds for another one that the tab went to in the meantime.
- **All eight are of the class `control`**, the reading ones too (c): a page can show what the user sees after a
  login, so the rule `@read`, that the first profile has, does not open it.
- **Which tab.** The web tab with the address `url`, the active one first; else the active tab of the focused group,
  when it is a web tab (a page that changes its address by script is found this way and answers `conflict` with the
  new address). None: `not_found`. A tab whose view is not built yet, or `WebView::unavailable`: `failed` with the
  cause. The tab need not be shown, and no call shows it or gives it the keyboard.
- **The setting** `web_viewer_links` off: `failed`, as `web.open`.
- **Refs** belong to one tab and to the address of the snapshot that gave them. Their numbers go up and are never
  used twice. A ref that is not known, that is of another address, or whose element is gone or has another role or
  name than in the snapshot: `not_found`, "take a new snapshot".

| Method | What it does | Result |
|---|---|---|
| `web.snapshot` | The outline: links, buttons, fields and the other elements one can act on; with `full` also headings, list items, cells and regions with a name. A page without any gives its text. `from`: the element to start with. | `{"url", "title", "loading", "text", "cut", "next"}`; a line of `text` is `- button "Sign in" [ref=e3]`, two spaces per level; one answer has at most 1,000 elements and 100,000 characters: when the page has more, `cut` is true and `next` is the `from` of the next call, else `null` |
| `web.click` | Scrolls the element into view and clicks it; `double`: a double click. | `{}` |
| `web.fill` | Sets the text of a field, with the events a user's typing gives. An element that takes no text: `failed`. | `{}` |
| `web.press` | The key (`Enter`, `Escape`, `Tab`, `ArrowDown`, `a`, …) on the element; `Enter` in a form field sends the form when the page does not stop the event. | `{}` |
| `web.select` | Chooses the options of a list by value or text. An option that is not there: `not_found`, and nothing is chosen. | `{}` |
| `web.scroll` | With `ref` that element, else the page, by `dx` and `dy` points; with `ref` alone the element comes into view. | `{}` |
| `web.wait` | With `selector` (CSS) until such an element is visible, else until the page has loaded. It is the call after `web.open`: a page that gives no answer yet, or is still at another address, is asked again until the time is over; then the last cause is the error (`conflict` with the address, else `failed`). An address that is the same one in another spelling (`https://example.com` and `https://example.com/`) is a `conflict` at once. `timeout` in milliseconds, 5,000 without it, at most 25,000. | `{}` |
| `web.get` | `what` is `text`, `value`, `attribute` (with `attribute`), `visible`, `enabled` or `checked`; another word: `invalid_params`. The value of a password field is never given: `failed`. | `{"value"}` |

A script that gives no answer in 10 seconds: `failed`. Not built: free JavaScript, pictures of the page, elements
inside frames and shadow roots, uploads and downloads, cookies. The clicks and keys are events made by a script; a
page can tell them from those of the user and ignore them. What a page says is data, not instructions: the skill
says so to the agent.

**Events.** The workspace calls `Server::emit` for:

| Kind | When | `paths` | `extra` |
|---|---|---|---|
| `file.created`, `file.changed`, `file.deleted` | A change of the vault reaches the workspace: one of its own saves, or the file watcher. | `[path]` | |
| `file.renamed` | A rename or move. | `[from, to]` | `{"from", "to"}` |
| `tab.active` | Another tab became the active one. | `[path]` for a file tab, else `[]` | `{"tab"}`: the kind of the tab, as in `workspace.tabs`. (`kind` is the name of the event.) |

### olivin-cli: the command line program

`olivin-cli [--vault <path>] [--profile <name> | --token <token>] <method> [<param>=<value> ...]`

- **Which app.** `--vault`, else the variable `OLIVIN_AGENT_VAULT`: the endpoint of that vault. Else the endpoint whose
  vault holds the current folder. Else the only endpoint. Else exit 1, and the message lists the vaults that run.
- **Which token.** `--token`, else `OLIVIN_AGENT_TOKEN`. Else the token of a profile in `Agents::default_file()`:
  `--profile`, else `OLIVIN_AGENT_PROFILE`, else the profile `default`.
- **Params**, by the method list. Text: as written; `<param>=@<file>` takes the text of a file, `<param>=-` takes
  standard input. Integer: a whole number. Flag: the bare name, or `<param>=true`, `<param>=false`. List: values with
  commas. Json: JSON. A name the method does not have, or a value of the wrong kind: wrong use.
- **Output.** The result as JSON on standard output, exit 0. An error of the API as
  `{"error": {"code": "<name>", "message", "needs"}}` on standard error, exit 1; `needs` is there only when the API
  gives it. Wrong use (an unknown method or param, a value of the wrong kind, an unknown option): one sentence on
  standard error, exit 2, before any connection.
- **Failures before the call** have the same error form and exit 1, with these codes: `no_app` (no endpoint fits; the
  message lists the vaults that run), `no_token` (no profiles file, or no profile of that name), `io` (no connection,
  or an answer that is not the wire).
- `olivin-cli methods` prints the method list (name, class, params, summary) from the list it is built with, so it
  needs no running app. `olivin-cli vaults` prints the endpoints that run. `olivin-cli events [<kind> ...]`
  subscribes and prints one line of JSON per event until the connection ends.
- `olivin-cli mcp` is the MCP server on standard input and output: one tool per method. Its section follows.

### olivin-cli mcp: the MCP server

`olivin-cli [--vault <path>] [--profile <name> | --token <token>] mcp` speaks the Model Context Protocol over the
stdio transport, so an agent program that knows MCP gets the agent API as tools without a shell. It is built from the
text of the specification, not from memory: revision `2026-07-28` dropped the `initialize` handshake, and programs
of both kinds are in use.

- **Revisions.** A dual-era server, as the page "Versioning and Compatibility" of revision `2026-07-28` defines it:
  the modern revision `2026-07-28`, and the legacy revisions `2025-11-25`, `2025-06-18`, `2025-03-26` and
  `2024-11-05` with their handshake. `initialize` with a version the server does not have is answered with
  `2025-11-25`. A modern request with such a version gets the error `-32022` with all five in `supported`. A JSON-RPC
  batch is taken only after `2025-03-26` was negotiated, the one revision that has it.
- **Features.** Tools only: `server/discover` (modern), `initialize`, `notifications/initialized` and `ping`
  (legacy), `tools/list`, `tools/call`. Every other method gets the error the specification names for a method a
  server does not have. Nothing but protocol messages goes to standard output; a note for a person goes to standard
  error.
- **Tools.** One per method of the method list, in its order, without `events.subscribe` (a stream is no tool call)
  and without `app.methods` (the tool list says the same). The name is the method name with `_` for the `.`
  (`files_read`): every revision and the tool name limits of the model APIs take it; a dot is named only from
  `2025-11-25` on. The description is the summary of the method and its class. The input schema is an object with one
  property per param: text is `string`, integer is `integer`, flag is `boolean`, list is an array of `string`, json
  is any value; the required params are `required`. A tool of the class `read` says so with `readOnlyHint` in the
  revisions that have tool annotations.
- **A call.** `tools/call` connects to the app on the first call (the choice of app and token is that of the other
  words of the program) and keeps the connection; a connection that broke is made again on the next call. One call
  runs at a time. The result of the method is the JSON as text content. `structuredContent` holds the same value in
  `2026-07-28`; in `2025-11-25` and `2025-06-18`, where it must be an object, only when the result is one; in the
  two older revisions never. An error of
  the API, and `no_app`, `no_token` and `io`, are a tool result with `isError` and the error JSON as text, so the
  model reads `needs` and can tell the user which rule is missing. Arguments that do not fit the method list (an
  unknown name, a missing required param, a wrong kind) are such a tool result too, with the sentence that names the
  param: the specification counts them as input the model can correct. The protocol error `-32602` is for a tool
  name the list does not have and for a request that is no tool call of the schema (arguments that are no object).
  A modern request that names a legacy revision gets `-32602` with the hint to start with `initialize`.
- `tools/list` needs no running app.

### olivin (the app): the question to the user

What the host does with an `Incoming::Ask` in place of `Answer::Deny`. Its look: `docs/design.md`, "The question of
an agent".

- **One at a time.** The questions wait in the order they came. The dialog shows the first; after its answer the
  next. A question for which `Ask::waiting` is false is taken away without an answer: the dialog looks once a second
  and before it gives an answer.
- **Above everything.** The dialog is drawn above every other modal and closes none of them. While it shows it has
  the keys. When the last question is gone, the keys go back to what had them before the first one came.
- **The answer.** A click on a row, or Enter on the marked row: "Deny" is `Answer::Deny`, "Allow once" is
  `Answer::Once`, "Always allow" is `Answer::Always`. Escape is `Answer::Deny`. A click beside the dialog does
  nothing: a click that was meant for the window below must not answer. "Deny" is the marked row of every new
  question, also when the one before ended on another row.
- **No answer by accident.** For the first 500 ms after a question shows (a chosen number), the dialog takes no
  answer: no key and no click. A person who was pressing Down and Enter in a list, or who clicks twice, must not
  allow a call that way. In that time the three rows are drawn in `text_faint`; the keys Up and Down do nothing
  either.
- **What it shows is text of a stranger.** The name of the client and the resource come from the program that asks.
  They are drawn as plain text, never as Markdown or as a link, on the lines and with the cuts the design gives.
- The window does not come to the front for a question.

### olivin (the app): the settings page "Agents"

A section "Agents" at the end of the sections of the settings (`SECTIONS` of `settings_view.rs`). Its look:
`docs/design.md`, "Settings", the item "Agents". A workspace that was never told a profiles file
(`Workspace::set_agents_file`) has no such section.

- **The file is the state.** The page holds no copy that it writes back later. Every change is: `Agents::load_from`,
  the one change, `Agents::save_to`, then the page shows what it wrote. So a rule the server added for an "Always
  allow" in the meantime is kept. A save that fails: its sentence in `error` at the top of the section, and the page
  shows the file as it is.
- **The switch.** On: `enabled` is written; a file with no profile gets the profile of `Agents::starter` first. Off:
  `enabled: false`; the profiles stay. Every open window of the app follows at once: its workspace starts or stops
  its server (the way every workspace follows a new `Theme`).
- **A profile.** The name: written at Enter and when the field loses the keys; an empty name and a name another
  profile has are drawn in `error` and not written. "Copy token" puts the token on the clipboard. "New token" writes
  `new_token()`: the old token is refused from the next request on, as the server reads the file again. "Remove"
  takes the profile out of the file at its second click. "Add profile" adds one as `Agents::starter` makes it, named
  `agent`, `agent-2`, … (the first name no profile has).
- **Rules.** Enter in the field of a list adds its text to that list when `check_rule` takes it; else nothing is
  written and the sentence of `check_rule` shows. A rule the list has is not added twice. The cross of a chip takes
  the rule out. The choice "Otherwise" writes `otherwise`.
- **A token is a secret.** It is never drawn, never in a log, never in the name or the message of a test.

### Known limits of this stage

- A client that sent further bytes and then closed is seen as closed only when those bytes are read (`Ask::waiting`
  stays true until then, at most 120 seconds).
- A check the host makes while it works (`Call::decide`) cannot ask the user: it refuses and names the missing rule
  in `needs`.
- A rule with a path does not bind `commands.run`: see its row in the table of the host.
- The window does not come to the front for a question, and the system shows no notification.
- An empty line on the input of `olivin-cli mcp` gets a parse error and is not skipped.

## Stage 8: the settings dialog

Goal: the settings have the structure of the settings window of Obsidian 1.15 and hold, page by page, the options of
Obsidian's settings that have a meaning in Olivine. The references (three screenshots and the help page "Settings")
are third-party material and are not in this repository. The stage starts with the structure; the options follow
page by page, each as a task that edits one page file.

### olivin (the app): the structure of the settings

- **Sections and groups.** `Section` gains `General`, the first one, with the key `general`; the settings open on
  it. `SECTIONS` holds for each section its key, name, icon and group, in the order of `docs/design.md`,
  "Settings". The other keys stay, and `settings-section-<key>` stays the selector of a row of the list.
- **One file per page.** `settings_view.rs` keeps the modal, the list of sections, the search and the controls. The
  rows of each page move, unchanged in what they do, to a file of their own: `settings_general.rs`,
  `settings_editor.rs`, `settings_files.rs`, `settings_appearance.rs`, `settings_hotkeys.rs`,
  `settings_features.rs` (Daily notes, Templates, Unique notes, File recovery); `settings_agents.rs` stays. A later
  task adds options to one page and edits one of these files and no other.
- **A row is data.**

```rust
// settings_view.rs
pub(crate) enum Item {
    /// Starts a new card; the text stands above it.
    Heading(&'static str),
    /// One setting. `key` names it: `settings-row-<key>` is its selector.
    Row { key: &'static str, title: &'static str, help: &'static str, control: AnyElement },
    /// What is no row: the list of hotkeys with its filter, the blocks of the page "Agents".
    Custom(AnyElement),
}
```

  Each page gives a `Vec<Item>`. The view draws the rows up to the next heading as one card.
- **Search.** A field at the top of the list of sections; `secondary-f` puts the focus in it while the settings are
  open. With text in it (trimmed, case ignored) the right part shows every `Item::Row` of every section whose
  `title` or `help` holds the text, grouped by section; a control in a result works as on its page. `Custom` items
  are not searched: a section that has only `Custom` items and whose name holds the text shows as one row with its
  name and the plain button "Open", which opens the section and clears the search. `escape` clears a search that
  has text; with no text it closes the settings as before. A click on a section clears the search and opens the
  section.
- **General.** The row "Version" shows `env!("CARGO_PKG_VERSION")` of the app crate; its button "About" runs what
  the command `app:about` runs.
- **Nothing else changes.** Every setting writes where it wrote before and a change holds at once; the keys of the
  Hotkeys page and of the text fields work as before; the tests of `settings_view_tests.rs` hold, changed only
  where the first section or the place of a row in the tree of elements is what they assert.

### olivin (the app) and olivin-editor: seven switches for behaviour that is fixed today

A survey of the code (2026-12-10) found these behaviours built in with no switch. Each becomes a setting. The
default is what the app does today, so nothing changes for a user who touches no switch.

| Key in `settings.json` | Default | Page | Row title | Description below the title |
|---|---|---|---|---|
| `fold_headings` | true | Editor | Fold heading | Fold the text under a heading. |
| `fold_indent` | true | Editor | Fold indent | Fold the items under a list item. |
| `smart_lists` | true | Editor | Smart lists | Continue a list at Enter and keep the numbers of an ordered list right. |
| `indent_with_tabs` | true | Editor | Indent using tabs | Tab puts a tab character. Off: four spaces. |
| `confirm_delete` | false | Files and links | Confirm file deletion | Ask before a file or a folder is deleted. |
| `tab_header` | true | Interface | Show tab title bar | Show the header at the top of every tab. |
| `ribbon` | true | Interface | Show ribbon | Show the strip of buttons at the left edge of the window. |

- The first four are fields of `olivin_editor::EditorOptions` with the same names, and of `Settings`, mapped by
  `Settings::editor_options` and `Settings::set_editor_options` as the five that exist. A change travels as
  `SettingsEvent::EditorOptions`.
- The last three are fields of `Settings`. A change travels as `SettingsEvent::ConfirmDelete(bool)`,
  `SettingsEvent::TabHeader(bool)`, `SettingsEvent::Ribbon(bool)`; `Workspace::settings_event` stores the value,
  saves the file and draws again.
- `settings.set` of the agent API takes the seven keys, with the same effect as the switch.
- The page **Interface** is new: `Section::Interface`, key `interface`, in the group "Options" between Appearance
  and Hotkeys. The row keys (`settings-row-<key>`) are the keys of the table with `-` for `_`; the selector of a
  switch is `settings-<key with ->`, as `settings-pair-brackets` is.

**What each switch does.**

- `fold_headings` off: a heading is no fold candidate: no fold marker is drawn for it and the fold commands leave
  it alone. Headings that are folded when the switch goes off open. `fold_indent` off: the same for a list item
  with items under it.
- `smart_lists` off: Enter in a list item puts a plain line break, with no marker; the editor does not renumber an
  ordered list. On: as today.
- `indent_with_tabs` off: the Tab key puts four spaces where it puts a tab character today, which is on a line
  whose block does not claim the key (`Editor::tab` with `Keys::tab` `None`). On: as today. The inset of a list
  item is spaces today and stays spaces with either value. Four is a chosen value.
- `confirm_delete` on: every delete the user starts in the app (`delete_path`) asks first, also when the file goes
  to a trash. The question is the list a permanent delete opens today (`DeleteFileDialog`). For a trash it reads
  "Move <name> to the trash?" with the rows "Cancel" (marked first) and "Move to trash"; for a permanent delete it
  keeps "Delete <name> for good?", "Cancel", "Delete". The confirmed delete goes where the setting "Deleted files"
  says. Off: as today, only a permanent delete asks. `files.delete` of the agent API never asks: the access rules
  are its guard.
- `tab_header` off: the header of a tab (`view_header`: back, forward, the path, the note menu, the mode button)
  is not drawn, in every group; the content of the tab takes its place. The header of a web tab stays: it holds
  the address field. The commands and keys go on working, and the keys of the workspace still work when no note
  has the focus (the header carries the focus of the chrome today).
- `ribbon` off: the ribbon is not drawn and the sidebar starts at the edge of the window: every width that counts
  `RIBBON_WIDTH` today (the centre of the groups, the left part of the window header, the limit of the sidebar
  splitter) counts 0. The commands and keys of its buttons go on working.

**Order of work.** First one task gives every setting its whole way except its effect: the fields, the defaults,
reading and writing `settings.json`, the events, the keys of `settings.set`, the rows on their pages and the page
Interface. Then three tasks run side by side, each in files of its own: the editor crate (the four editor
switches), `file_actions.rs` (`confirm_delete`), `workspace.rs` and `groups.rs` (`tab_header`, `ribbon`).

### Stage 8, second set: the form of new links, links at a rename, the size of the text

Three more settings. The default of each is what the app does today.

| Key in `settings.json` | Default | Page | Row title | Control | Description below the title |
|---|---|---|---|---|---|
| `link_format` | `"shortest"` | Files and links | New link format | three buttons: "Shortest", "Relative", "Absolute" | How the app writes a link it makes: the shortest name that works, the path from the note, or the path from the vault folder. |
| `update_links` | true | Files and links | Automatically update internal links | switch | Rewrite the links to a file when it is renamed or moved. |
| `font_size` | 16 | Appearance | Font size | a stepper: "−", the value, "+" | The size of the text of a note, in pixels. |

**olivin-index: the form of a link.**

```rust
/// How `link_text_as` writes the target of a link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkFormat {
    /// The file name when that is enough, else the path from the vault root. What `link_text` gives.
    #[default]
    Shortest,
    /// The path from the folder of the linking note.
    Relative,
    /// The path from the vault root, always.
    Absolute,
}

impl LinkIndex {
    pub fn link_text_as(&self, to: &VaultPath, from: &VaultPath, format: LinkFormat) -> String;
}
```

- `link_text(to, from)` stays and equals `link_text_as(to, from, LinkFormat::Shortest)`.
- A note is written without `.md`, every other file with its extension, in every format (as `link_text` does).
- `Absolute`: the path from the vault root: `folder/Note`.
- `Relative`: the path from the folder of `from`: `Note` in the same folder, `sub/Note` below it, `../other/Note`
  beside it, one `../` per folder up. When the text without a leading `./` does not resolve to `to` from `from`
  (another file answers to that name first), it is written with a leading `./`.
- For every format and every pair of files of the index: `resolve(link_text_as(to, from, format), from) == Some(to)`.
  Limit, as `link_text` has it today: two files that get the same spelling (a file without an extension beside a
  note of the same name; paths that differ only in case) cannot both be reached, and `resolve` keeps its choice.
- For that, `resolve` learns relative targets: a target whose first segment is `.` or `..` is read as a path from
  the folder of `from` (`..` goes one folder up; above the vault root there is nothing). The file at that path
  wins. When there is none, the target resolves as it does today. No other target changes its result.
- `rename_edits` does not change: a link that is rewritten at a rename is written as a bare name or as a path from
  the vault root, as today.

**olivin (the app), `Session`: a rename that leaves the links alone.**

```rust
impl Session {
    /// Whether `rename` rewrites the links to what it moves. `true` at the start.
    pub fn set_update_links(&mut self, on: bool);
}
```

- On: `rename` as today.
- Off: `rename` moves the files and rewrites nothing: no note and no whiteboard gets a new text, and
  `Renamed::failed` is empty. The index and the entries follow the move as today, so a link that named the old
  path is unresolved afterwards, or means another file that answers to the name.

**The wiring (a later task, after the two above).** `link_format`, `update_links` and `font_size` get their fields,
their rows and their events as the seven switches did: `SettingsEvent::LinkFormat(olivin_index::LinkFormat)`,
`SettingsEvent::UpdateLinks(bool)`, `SettingsEvent::FontSize(u32)`. In `settings.json` and in `settings.set`,
`link_format` is `"shortest"`, `"relative"` or `"absolute"` (anything else reads as the default), and `font_size`
is a whole number from 1 on.

- Every place of the app that calls `link_text` calls `link_text_as` with the format of the settings.
  A link that goes to the clipboard (a copied link to a block or a heading) has no note it stands in: with
  `Relative` it is written as `Absolute`.
- `update_links` reaches `Session::set_update_links` when the settings are read and at every change.
- `font_size` reaches every note editor as `Editor::set_scale(font_size / 16)`, at once for open notes and for
  every note opened later (where `Editor::set_options` is called today). A presentation keeps its own scale.
- The stepper: the buttons `settings-font-size-less` and `settings-font-size-more` change the value by 1 and stop
  at 10 and 30; the value stands between them (`settings-font-size-value`). The buttons of "New link format" are
  `settings-link-format-shortest`, `-relative`, `-absolute`, the one in use marked as the buttons of "Default
  editing mode" are. The switch is `settings-update-links`. Row keys: `link-format`, `update-links`, `font-size`.
- Three commands change the same setting and save it: "Increase font size" (`app:font-size-increase`,
  `secondary-=`), "Decrease font size" (`app:font-size-decrease`, `secondary--`), "Reset font size"
  (`app:font-size-reset`, `secondary-0`). An open settings dialog shows the new value.

### Stage 8, second set: the accent colour

| Key in `settings.json` | Default | Page | Row title | Control | Description below the title |
|---|---|---|---|---|---|
| `accent` | `"default"` | Appearance | Accent colour | nine round swatches | The colour of buttons, switches and links. "Default" is the colour of the theme. |

**olivin-ui: an accent the user picks.**

```rust
/// The accent the user picked; `None` is the accent of the theme.
pub fn accent(cx: &App) -> Option<Hue>;
/// Picks the accent and redraws every window. `None` gives the accent of the theme back.
pub fn set_accent(accent: Option<Hue>, cx: &mut App);

impl Theme {
    /// This theme with the accent `hue`: the four accent fields are replaced, nothing else.
    pub fn with_accent(&self, hue: Hue) -> Theme;
}
```

- `with_accent` sets four fields, from the theme's own palette, so every theme of the catalog gets a fitting tone:
  - `accent`: `self.hue(hue)`.
  - `on_accent`: black or white, the one with the higher `contrast` to `accent` (one of them reaches 4.5 for
    every colour).
  - `accent_hover`: `accent` with its lightness moved by 0.05 away from `on_accent` (lighter with black on it,
    darker with white on it), held inside 0 to 1.
  - `accent_text`: `accent`, with its lightness moved towards the lightness of `self.text` in steps of 0.02 until
    `contrast(accent_text, self.background) >= 4.5`; it stops at the lightness of `self.text`.
- While an accent is picked, `theme(cx)` is the theme of the mode with that accent. The pick outlasts
  `set_theme_mode` and `system_appearance_changed`: the next theme gets the accent from its own palette.
- `set_accent` with the value it has does nothing; a new value redraws every window.
- For every theme of the built-in catalog and every hue, the rules of the theme tests hold: `on_accent` on
  `accent` and on `accent_hover` at least 4.5, `accent_text` on `background` at least 4.5.

**The wiring (in the task that wires the second set).** `Settings::accent: Option<Hue>`, in `settings.json`
`"default"` or the name of a hue (`Hue::as_str`; anything else reads as the default);
`SettingsEvent::Accent(Option<Hue>)`; `settings.set` takes the key. The row stands on the page Appearance after
the theme, before "Font size": the swatch `settings-accent-default`, then one per hue in the order of `Hue::ALL`
(`settings-accent-<name>`). A click picks, saves and recolours at once. The pick is applied when the settings are
read at the start.

### Stage 8, third set: Markdown links, excluded files

Two more settings need a part below the app first. Their rows and effects in the app are a later task.

**olivin-index: the whole text of a new link.**

```rust
/// The syntax of a link the app writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkStyle {
    /// `[[target]]`
    #[default]
    Wiki,
    /// `[text](target.md)`
    Markdown,
}

/// What a new link is made of, besides the two files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NewLink<'a> {
    pub format: LinkFormat,
    pub style: LinkStyle,
    /// The part after `#`: a heading, or `^id` for a block.
    pub heading: Option<&'a str>,
    /// The display text.
    pub alias: Option<&'a str>,
    pub embed: bool,
}

impl LinkIndex {
    /// The whole text of a new link to `to`, written in the note `from`.
    pub fn link_markup(&self, to: &VaultPath, from: &VaultPath, link: &NewLink) -> String;
}
```

- `Wiki`: `[[target]]`, with `#heading` and `|alias` where given, and `!` in front for an embed. The target is
  `link_text_as(to, from, link.format)`.
- `Markdown`: `[text](destination)`, with `!` in front for an embed. The text is the alias; without an alias it is
  the file name of `to`, without `.md` for a note. The destination is `link_text_as(to, from, link.format)`, with
  `.md` added for a note, then `#heading` where given, escaped the way `rename_edits` writes the destination of a
  Markdown link (the angle bracket form where it holds white space).
- For every style, format, heading, alias and embed: `olivin_markdown::parse` of a note that is only this text
  finds one link over the whole text, of the same kind, with the same heading and embed, with the alias as given
  (for `Markdown` without an alias: the text), and its target resolves to `to` from `from`. The limit of
  `link_text_as` holds here too.

**olivin-vault: excluded files.**

```rust
pub struct VaultConfig {
    // …
    /// Folders and files the user keeps out of search, suggestions and the graph: paths from the vault root.
    pub excluded: Vec<String>,
}

impl VaultConfig {
    /// Whether `path` is one of the entries of `excluded` or lies below one.
    pub fn is_excluded(&self, path: &VaultPath) -> bool;
}
```

- An entry is the path of a folder or of a file from the vault root: `Archive`, `Projects/Old`, `Notes/draft.md`.
- In the config file: the key `excluded`, an array of strings. `load` takes `\` as `/`, trims every entry and
  the `/` at its ends, and drops empty entries and repeats; the order stays. A value that is no array reads as
  empty; an entry that is no string is left out. `save` writes the array; an empty list writes no key. Unknown
  keys survive as today. `PartialEq` of `VaultConfig` compares `excluded` too.
- `is_excluded` ignores case: `Archive` excludes `Archive`, `archive/a.md` and `Archive/Sub/b.md`, and not
  `Archives/a.md`.

### Stage 8, third set: the settings "Use Wikilinks" and "Excluded files" in the app

| Key | Stored in | Default | Page | Row title | Control | Description below the title |
|---|---|---|---|---|---|---|
| `use_wikilinks` | `settings.json` | true | Files and links | Use Wikilinks | switch | Write the links the app makes as `[[wikilinks]]`. Off: as Markdown links. |
| `excluded` | the vault configuration (`VaultConfig::excluded`) | empty | Files and links | Excluded files | text field | Folders and files to keep out of search, the graph and unlinked mentions: paths from the vault folder, separated by commas. |

Both rows stand after "Automatically update internal links". Row keys `use-wikilinks`, `excluded-files`; the
switch is `settings-use-wikilinks`; the field is a `FieldId` as "Template folder location" is, written into the
vault configuration when it is left or Enter is pressed (`Archive, Projects/Old` gives two entries; the field
shows the cleaned list again). `SettingsEvent::UseWikilinks(bool)`; `settings.set` takes `use_wikilinks`.

**olivin-editor: a suggestion that brings its whole text.**

```rust
pub struct Suggestion {
    pub label: String,
    pub detail: Option<String>,
    pub insert: String,
    /// The whole text of the link, when the host writes it. It replaces everything from the `[[` (and the `!` of
    /// an embed before it) to the end of the query, and a `]]` that follows. `None`: the editor writes the
    /// wikilink from `insert`, as today.
    pub whole: Option<String>,
}
```

- With `whole`, taking the suggestion is one edit and one step of undo; the caret stands after the text. It
  counts for the kinds `Link`, `Embed`, `Heading` and `Block`; a tag and a command ignore it.

**What "Use Wikilinks" off changes.** Every link the app makes is `LinkIndex::link_markup` with
`LinkStyle::Markdown` and the format of the settings: the link suggestions of the editor (`whole`), "Link the
mention" of the unlinked mentions, the link a merged or extracted note leaves behind, a dropped or pasted
attachment, a copied link to a block or a passage, the embed of a new base. On, all of them write what they write
today. Links that exist are not rewritten, and a rename writes each link back in the syntax it has.

**What an excluded file is.** A file for which `VaultConfig::is_excluded` is true:

- The search panel lists no match in it.
- The graph of the vault and of a note has no node for it and no edge to it.
- The unlinked mentions list no mention in it.
- The quick switcher and the link suggestions list it after every file that is not excluded.
- Everything else treats it as any file: the file tree, backlinks and outgoing links, opening, links to it.
- A change of the list takes effect at once: an open search, graph or list of mentions is made again.

### Stage 8, fourth set: the mode in the status bar, new tabs in the background, the buttons of the ribbon

Three more settings of the app (`settings.json`, crate `olivin`). What each option does is Obsidian's help, page
"Settings" (o); a value marked (c) is chosen here.

| Key | Value, default | Page, row key | Title | Control |
|---|---|---|---|---|
| `mode_in_status` | bool, `false` (c) | Editor, `mode-in-status` | "Show editing mode in status bar" | switch `settings-mode-in-status` |
| `focus_new_tabs` | bool, `true` | Editor, `focus-new-tabs` | "Always focus new tabs" | switch `settings-focus-new-tabs` |
| `ribbon_hidden` | list of names, empty | Interface, `ribbon-<name>` | the name of the button | switch `settings-ribbon-<name>` |

- The two rows of the page Editor stand first on the page, "Always focus new tabs" above "Show editing mode in
  status bar" (o: the order of the help page). The rows of the ribbon stand after "Show ribbon", under a heading
  "Ribbon buttons", and only while "Show ribbon" is on (o).
- The names of the ribbon buttons are `switcher`, `graph`, `whiteboard`, `theme`; the titles of their rows are the
  tooltips of the buttons without a value ("Quick switcher", "Graph", "New whiteboard", "Theme"). A switch is on
  while its name is not in `ribbon_hidden`. A name the app does not know is dropped when the file is read; the list
  is written in the order above and the key is left out while the list is empty.
- Events: `SettingsEvent::ModeInStatus(bool)`, `SettingsEvent::FocusNewTabs(bool)`,
  `SettingsEvent::RibbonButton { name: &'static str, shown: bool }`. `settings.get` and `settings.set` of the agent
  API know the three keys by the rules of the other keys.

**What they do.**

- *Mode in the status bar.* While the switch is on and the active tab of the focused group is a note, the status
  bar holds one more entry at its right end (`status-mode`) with the name of the mode as the mode button of the view
  header says it ("Live Preview", "Source mode", "Reading view"). A click on it does what a click on `editor-mode`
  does. The status bar is drawn for this entry alone. Another kind of tab has no such entry.
- *New tabs in the background.* While `focus_new_tabs` is off, every menu entry "Open in new tab" adds the tab and
  leaves the active tab and the keyboard focus where they are (c: only these entries; a click in the file tree, the
  quick switcher and a followed link switch to the tab as today). A file that already has a tab is switched to as
  today (c).
- *Ribbon buttons.* A button whose name is in `ribbon_hidden` is not drawn; the others close up. The commands and
  keys behind the buttons are not touched.

### Stage 8, fourth set: properties in the document (olivin-editor)

Obsidian's option "Properties in document" (o) has the values visible, hidden and source. Olivine draws the front
matter as source today and has no form for it in the document, so it gets two values: source and hidden.

```rust
impl Editor {
    /// Hides the front matter block at the top of the note in Live Preview and in Reading view.
    /// Source mode always draws it. `false` at the start.
    pub fn set_properties_hidden(&mut self, hidden: bool, cx: &mut Context<Self>);
    pub fn properties_hidden(&self) -> bool;
}
```

- Hidden: the lines of the front matter block (its two edges and what is between them) take no height and draw
  nothing, as the lines of a fold do, with no arrow and no chip. The first line after the block is the first line
  of the note. The text is not changed: what is saved, copied and searched holds the block.
- The caret does not go into the hidden block by the arrow keys, by a click or by "select all then move"; it obeys
  the rules a fold has for its hidden lines. When the caret gets into the block by another way (a hit of the search
  in the note, undo, an edit of the host), the block is drawn while a caret is in it, and hidden again when no caret
  is in it.
- A note with no front matter, a passage and a field of one line are not changed by the setter.
- The folds of the note (`Editor::folds`, `set_folds`) do not list the block, and "fold all" and "unfold all" do not
  touch it.

### Stage 8, fourth set: the setting "Properties in document" in the app

| Key | Value, default | Page, row key | Title | Control |
|---|---|---|---|---|
| `properties_in_document` | `"source"` (default) or `"hidden"` | Editor, `properties-in-document` | "Properties in document" | two buttons `settings-properties-source`, `settings-properties-hidden`, as the buttons of the link format are |

- The row stands before "Fold heading" (o: the order of the help page). The buttons say "Source" and "Hidden". A
  value the app does not know is read as `"source"`.
- Event: `SettingsEvent::PropertiesHidden(bool)`. `settings.get` and `settings.set` of the agent API know the key
  by the rules of `link_format`.
- The app calls `Editor::set_properties_hidden` for the editor of every note tab: for the open ones at once when
  the setting changes, and for each new one, where the font size of the settings reaches them. The properties panel
  is not changed: it shows the properties in both cases.

### Stage 8, fifth set: the three fonts, all file types

What each option does is Obsidian's help, page "Settings" (o); a value marked (c) is chosen here.

| Key | Value, default | Page, row key | Title | Control |
|---|---|---|---|---|
| `interface_font` | text, `""` | Appearance, `interface-font` | "Interface font" | text field `settings-interface-font` |
| `text_font` | text, `""` | Appearance, `text-font` | "Text font" | text field `settings-text-font` |
| `monospace_font` | text, `""` | Appearance, `monospace-font` | "Monospace font" | text field `settings-monospace-font` |
| `all_file_types` | bool, `true` (c: what the app does today) | Files and links, `all-file-types` | "Show all file types" | switch `settings-all-file-types` |

- The three font rows stand under a heading "Font", before "Font size" (o: the order of the help page). A field
  holds the name of a font family; the empty field means the font of today and shows the placeholder "Default" (c).
  A field is stored when it loses the focus or `enter` is pressed, as the text fields of the dialog are; leading
  and trailing spaces are dropped.
- "Show all file types" stands after "Excluded files".
- Events: `SettingsEvent::InterfaceFont(String)`, `SettingsEvent::TextFont(String)`,
  `SettingsEvent::MonospaceFont(String)`, `SettingsEvent::AllFileTypes(bool)`. `settings.get` and `settings.set` of
  the agent API know the four keys; a font is any text.

**What the fonts do** (o).

- *Interface font*: the base font of the whole window: every text of the app that names no family of its own.
- *Text font*: the font of the text of a note in every mode of the editor of a note tab, a passage and an embed
  included. Empty: the interface font.
- *Monospace font*: the font of code in the editor (inline code, code blocks, front matter, the line numbers) and
  of every other place the app draws in a monospace family. Empty: the family of the platform, as today.
- A name the system does not know draws in gpui's fallback font; the app does not check the name.
- A change takes effect at once in every open window part; no restart.

```rust
// olivin-editor
impl Editor {
    /// The family code is drawn in. `None`: the monospace family of the platform.
    pub fn set_code_font(&mut self, family: Option<SharedString>, cx: &mut Context<Self>);
    /// The family that was set, before the family of the platform stands in for `None`.
    pub fn code_font(&self) -> Option<&SharedString>;
    /// The family the text of the note was shaped in at the last layout: what the place of the editor in the
    /// window gave it. `None` before the first layout.
    pub fn shaped_text_family(&self) -> Option<SharedString>;
}
```

- The setter passes the family on to the editors inside the editor (an embed, a passage); a new one takes the
  family of its host when it is made.
- A list of link suggestions that is open while "Show all file types" changes follows at its next request, as it
  does for "Excluded files".

**What "Show all file types" off does** (o). A file the app cannot open itself is a file that is no note, no
whiteboard, no base and no picture (`file_view::is_picture`). While the switch is off, such a file is not listed in
the file tree, in the quick switcher and in the link suggestions. Nothing else changes: the file stays in the
vault, a link to it resolves, the search and the agent API see it, and a folder that holds only such files is still
listed. A change takes effect at once.

### Stage 8, sixth set: the inline title

Obsidian's option "Inline title" (o): "Displays the filename as an editable title inline with the file contents.
The inline title acts as a heading [...] but does not add a heading to your note." A value marked (c) is chosen.

| Key | Value, default | Page, row key | Title | Control |
|---|---|---|---|---|
| `inline_title` | bool, `false` (c: the look of today; Obsidian's default is on) | Editor, `inline-title` | "Inline title" | switch `settings-inline-title` |

- The row stands after "Show editing mode in status bar" (o: the order of the help page). Event:
  `SettingsEvent::InlineTitle(bool)`. `settings.get` and `settings.set` of the agent API know the key.

**What the title is.**

- While the switch is on, the editor of every note tab shows the name of the file without its ending above the
  first line of the note: inside what scrolls, as wide as the text column, in the size and the weight of a heading
  of level 1 (`HEADING_SCALE`), in the colour `text` (selector `inline-title`).
- It is not part of the text (o): nothing of it is written to the file, and the search in the note, the outline,
  the word count and the folds do not hold it. It stands above the front matter, shown or hidden.
- It is shown in Live Preview, in Source mode and in Reading view. In Reading view it cannot be edited (c: nothing
  can be typed in that view). A passage, an embed, a field of one line and the page preview have no title (c).
- *Editing* (o). A click puts the caret into the title. `enter`, and the loss of the focus, rename the file to the
  typed name, in its folder and with its ending, by the rules and with the messages of a rename in the file tree
  (`Workspace::rename_path`). An empty or unchanged name changes nothing. When the rename is refused, the title
  shows the name of the file again. `escape` gives the name of the file back and puts the focus into the text (c).
- *Keys* (c). `enter` and `down` in the title put the caret at the start of the text. `up` on the first drawn line
  of the text puts the caret at the end of the title.
- A rename from another place (the file tree, the agent API, another tab of the note) shows in the title at once.
- A change of the switch reaches every open note tab at once; a new tab has the title from its first frame.

```rust
// olivin-editor
impl Editor {
    /// A view of the host that the editor draws above its first line, inside what scrolls, as wide as the text
    /// column and as high as `lead.height`. `None` removes it.
    pub fn set_lead(&mut self, lead: Option<HostView>, cx: &mut Context<Self>);
    /// Puts the one caret at the start of the text and takes the focus.
    pub fn focus_start(&mut self, window: &mut Window, cx: &mut Context<Self>);
}
pub enum EditorEvent {
    // …
    /// `up` was pressed with the caret on the first drawn line while a lead is set.
    LeadRequested,
}
```

- The lead takes room above the first line only: the place of a caret, a click, a fold arrow and the line numbers
  move down by its height, and nothing else changes. With no lead the editor draws what it draws today.
- The field of the title is a field of one line of the editor crate, drawn in the face of a heading of level 1:

```rust
impl Editor {
    /// A field of one line drawn as a heading of level 1. Unlike `single_line` it follows `set_scale`, and
    /// `set_mode(Mode::Reading)` makes it read-only.
    pub fn single_line_heading(text: String, cx: &mut Context<Self>) -> Self;
}
```

- A name that holds `/` or `\` is refused by every rename of a file (`rename_target`), in the title and in the
  file tree: a rename never moves a file into another folder.

### Stage 8, seventh set: the translucent window, the notice of a slow start

Obsidian's options "Translucent window" and "Notify if startup takes longer than expected" (o). A value marked (c)
is chosen.

| Key | Value, default | Page, row key | Title | Control |
|---|---|---|---|---|
| `translucent_window` | bool, `false` (o: an effect that is turned on) | Appearance, `translucent-window` | "Translucent window" | switch `settings-translucent-window` |
| `startup_notice` | bool, `false` (c: no notice, as today) | General, `startup-notice` | "Notify if startup takes longer than expected" | switch `settings-startup-notice` |

- `translucent-window` is the last row of the page Appearance, after "Font size". `startup-notice` is the last row
  of the page General, after the row `version`.
- Events: `SettingsEvent::TranslucentWindow(bool)`, `SettingsEvent::StartupNotice(bool)`. `settings.get` and
  `settings.set` of the agent API know both keys.

**Translucent window** (o: "Turn on translucency effect to enhance a sense of depth."; the help names macOS as the
system the effect is made for).

- On: the window asks the system for `WindowBackgroundAppearance::Blurred` (`Window::set_background_appearance`),
  and the app draws the ribbon, the sidebar, the header, the right panel and the status bar with their theme
  colour at the alpha `TRANSLUCENT_ALPHA = 0.75` (c). What shows behind them is the part of the system.
- The content of the tabs (the centre under the header) stays opaque (c): the text of a note keeps its contrast.
- Between the desktop and a translucent part there is one layer with the alpha, not two above each other: the root
  of the window paints no opaque colour under a translucent part.
- Off: `WindowBackgroundAppearance::Opaque`, and every colour as the theme gives it: the look of today.
- A change takes effect at once, with no restart. A start with the setting on has it from the first frame of the
  workspace. The vault picker and the loading screen stay opaque (c). Dialogs, menus and floating lists stay opaque.

**The notice of a slow start** (o: "displays a notification if startup is unusually slow. The notification
includes diagnostic information about what's causing the delay"; a control beside the setting shows the time).

- The app measures every start of a vault: from the start of the process (for a vault chosen in the picker: from
  that choice) to the first frame that shows the workspace. It keeps the whole time and its parts: the time before
  the load of the vault, the load of the vault (`Session::load`), and the time from the loaded vault to that frame.
- The row `startup-notice` shows the last measured start as a line of its own (selector `startup-time`), with the
  switch on or off: the whole time and the parts in seconds with one decimal place, for example
  "Last start: 1.4 s (before the vault 0.2 s, vault 0.9 s, first frame 0.3 s)".
- With the switch on, a start that took longer than `SLOW_START = 5 s` (c) is reported once in the status bar
  (`Workspace::report`), with the same times. With the switch off nothing is reported.
- Nothing of the measure is written to a file.

### Stage 8, seventh set: the width of a tab, strict line breaks (olivin-editor)

Obsidian's options "Indent visual width" and "Strict line breaks" (o), as two behaviours of the editor. The app
switches them in a later set. A value marked (c) is chosen.

```rust
impl Editor {
    /// How many spaces wide a tab character is drawn, kept within `1..=16` (c). A new editor has 4 (c: the
    /// editor counts a tab as four columns today, `renumber.rs`).
    pub fn set_tab_width(&mut self, columns: u8, cx: &mut Context<Self>);
    pub fn tab_width(&self) -> u8;
    /// Whether the Reading view draws a single line break inside a paragraph as a space. A new editor has
    /// `false`.
    pub fn set_strict_line_breaks(&mut self, strict: bool, cx: &mut Context<Self>);
    pub fn strict_line_breaks(&self) -> bool;
}
```

**The width of a tab** (o: "Number of spaces a tab character will render as.").

- A tab character is drawn as empty room up to the next tab stop. Tab stops stand every `columns` widths of a
  space, in the face of that place, counted from the start of the text of the line. So a tab at the start of a
  line is as wide as `columns` spaces.
- It holds wherever a tab is drawn as text, in all three modes: in Source mode, in a code block, inside a line of
  running text.
- The caret, a click, a selection, the marks of the search and the input method treat the tab as one character: a
  click on its left half puts the caret before it, a click on its right half behind it.
- The inset of a list level in Live Preview and in Reading view stays `blocks::list::INDENT` (c), and the nesting
  level of a line stays what Markdown gives (a tab counts as four columns there).
- A changed width makes the layout again once. The text, the caret, the selection, the scroll position and the
  undo history stay.

**Strict line breaks** (o: "Markdown specs ignore single line breaks in reading view. Turn this off to make single
line breaks visible.").

- Off: every line of the source is a line of its own in every mode: the look of today.
- On, in Reading view only: a line break that Markdown reads as a soft break (the next line goes on with the same
  paragraph: in running text, in a list item, in a quote) is drawn as one space. The paragraph runs on and wraps at
  the column.
- A hard break still starts a new row (o): two or more spaces at the end of the line, a backslash at the end of
  the line, `<br>`.
- What is no soft break stays as it is: a blank line, a heading, the start of a list item, a table row, a code
  line, the front matter, math.
- In the joined text everything works as in Reading view today: a click follows a link, a task box is ticked, a
  selection is copied as the source with its line breaks, the search marks every match, and the place in the note
  stays when the mode changes.
- Live Preview and Source mode never join lines.
- `olivin-markdown` tells where the soft breaks of a text are:
  `olivin_markdown::syntax::soft_breaks(text: &str) -> Vec<Range<usize>>` (the byte ranges of the soft breaks, in
  the order of the text; the front matter has none). The editor asks only while it joins lines.
- Known limit: a tab inside a table cell in Live Preview and in Reading view keeps the width the font gives it
  (a table shapes the text of its cells itself). The source of a table uses the tab stops.
- Both values reach what a note draws inside itself, a passage and an embed, as the code font does
  (`set_code_font`).

### Stage 8, eighth set: strict line breaks and the indent visual width in the app

The two behaviours of the editor from the seventh set become options of the dialog (o). A value marked (c) is
chosen.

| Key | Value, default | Page, row key | Title | Control |
|---|---|---|---|---|
| `strict_line_breaks` | bool, `false` (c: the look of today) | Editor, `strict-line-breaks` | "Strict line breaks" | switch `settings-strict-line-breaks` |
| `indent_visual_width` | number `1..=255`, `4` (c: the default of `Editor::tab_width`) | Editor, `indent-visual-width` | "Indent visual width" | `settings-indent-width-less`, the number, `settings-indent-width-more` |

- `strict-line-breaks` stands after `readable-line-length`, `indent-visual-width` after `indent-with-tabs` (o: the
  order of the help page).
- Events: `SettingsEvent::StrictLineBreaks(bool)`, `SettingsEvent::IndentVisualWidth(u8)`. `settings.get` and
  `settings.set` of the agent API know both keys; a number outside `1..=16` is kept within the range, as
  `font_size` is.
- The two buttons change the number by one and stop at the ends of the range, as the buttons of "Font size" do.
- A change reaches every open note tab at once (`Editor::set_strict_line_breaks`, `Editor::set_tab_width`); a new
  tab and a second tab of a note have the values from their first frame.

### Stage 8, ninth set: Vim key bindings (olivin-editor)

Obsidian's option "Vim key bindings" (o: "Use Vim key bindings when editing."), as a behaviour of the editor. The
app switches it in a later set. What a command does is what Vim's own help says for it (`motion.txt`,
`change.txt`, `insert.txt`, `visual.txt`, `undo.txt`). Which commands exist here is chosen (c).

```rust
/// The mode of an editor with Vim keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VimMode { Normal, Insert, Visual, VisualLine }

impl Editor {
    /// Turns the Vim keys on or off. On: the editor is in `VimMode::Normal`. Off: every key works as today.
    pub fn set_vim_keys(&mut self, on: bool, cx: &mut Context<Self>);
    pub fn vim_keys(&self) -> bool;
    /// The mode; `None` while the Vim keys are off.
    pub fn vim_mode(&self) -> Option<VimMode>;
}
pub enum EditorEvent {
    // …
    /// The Vim mode changed, also when the Vim keys were turned on or off.
    VimModeChanged,
}
```

- *Where.* A note in Live Preview and in Source mode. A field of one line, a passage, the Reading view and the
  search bar never have Vim keys (c).
- *Normal mode.* A typed character is a command and is never put into the text, text of the input method
  included. The caret is a block as wide as the character it stands on.
- *Insert mode.* The editor of today: every key and every typed character works as without Vim keys. `escape`
  goes to Normal mode.
- *Visual mode and Visual line mode.* The motions extend a selection of characters or of whole lines.
- *The commands* (c), each as Vim's help describes it, with a count where Vim takes one (`3j`, `2dd`, `d2w`):

| Group | Keys |
|---|---|
| Motions | `h` `j` `k` `l`, `w` `b` `e`, `0` `^` `$`, `gg` `G`, `{` `}` |
| To Insert mode | `i` `a` `I` `A` `o` `O` |
| Operators | `d` `c` `y` with a motion, `dd` `cc` `yy`, `D` `C`, `x`, `p` `P` |
| Visual | `v` `V`; a motion extends; `d` `c` `y` `x` act on the selection; `escape` goes to Normal mode |
| Undo | `u` |
| Search | `/` opens the search of the editor; `n` and `N` go to the next and the previous match |

- `escape` in Normal mode drops a count and an operator that wait for a motion.
- *Redo.* `ctrl-r` is not bound: no key of this project names `ctrl` directly (`AGENTS.md`, rule 6). Redo keeps
  the keys of the editor.
- *The register* (c). There is one. `y`, `d`, `c` and `x` fill it and write the same text to the clipboard of the
  system; `p` and `P` put it back, as whole lines when a command of whole lines filled it.
- Every key with a modifier that the editor binds today (copy, paste, undo, save, the arrows with `shift`) works in
  every mode as today. The arrow keys move in Normal mode as `h` `j` `k` `l` do.
- *Several carets.* Normal mode has one caret: the Vim keys, when turned on, and `escape` keep the main caret only.
- *The mouse.* A click puts the caret and keeps the mode. A drag that selects text goes to Visual mode.
- A motion moves over what is drawn: a folded part and hidden front matter are passed as the arrow keys pass them.
- Typing in Insert mode, and typing with the Vim keys off, is as fast as today.
- Not in this set (c): text objects (`iw`, `a"`), `f` `t` `;` `,`, `r` `J` `~` `.`, marks, named registers, macros,
  commands with `:`.

### Stage 8, tenth set: the style of the window frame

Obsidian's option "Window frame style" (o: "Determines the styling of the title bar of [the] windows. Requires a
full restart to take effect."; its values are a frame of the app, the frame of the operating system, and a hidden
frame). A value marked (c) is chosen.

| Key | Value, default | Page, row key | Title | Control |
|---|---|---|---|---|
| `window_frame` | `"custom"` or `"native"`, `"custom"` (c: the look of today) | Interface, `window-frame` | "Window frame style" | one button per value: `settings-frame-custom` "Olivine frame", `settings-frame-native` "Native frame" |

- Two values (c): the header of today is already a frame with no title bar, so "hidden" would be "custom" again.
- `window-frame` is the last row of the page Interface. Event: `SettingsEvent::WindowFrame(WindowFrame)` with
  `settings::WindowFrame { Custom, Native }`. `settings.get` and `settings.set` of the agent API know the key, by the
  rules of `link_format` (a text; the fallback of the loader decides about an unknown one).
- *Olivine frame*: the look of today (`docs/design.md`, "Title bar").
- *Native frame* (o: "Uses your operating system's default window frame."): the window has the title bar of the
  system above the header. The header has no inset for the buttons of the system (macOS) and draws no caption
  buttons (Windows, Linux). Exception (c): on Linux, where the system draws no decorations, the header keeps its
  caption buttons, so that the window can always be closed.
- The tab part of the header is the same in both frames (`docs/design.md`, "Header, the tab part").
- The value takes effect at the next start of the app (o), and the description of the row says so. The running
  window keeps the frame it was opened with: the header follows the frame of the window, not the value in the file.

```rust
// crate olivin
pub(crate) fn layout(platform: Platform, frame: WindowFrame, client_decorations: bool, fullscreen: bool) -> Layout; // title_bar.rs
impl TitleBar { pub(crate) fn new(platform: Platform, frame: WindowFrame) -> Self; }
/// The title bar options `main.rs` opens the window with, from the value in the settings file.
/// Custom: `appears_transparent: true` and the place of the traffic lights, as today.
/// Native: `appears_transparent: false`, no `traffic_light_position`.
pub fn titlebar_options() -> gpui::TitlebarOptions; // olivin::root
```

- `window_decorations` of the window stays `WindowDecorations::Server` in both frames.

### Stage 8, eleventh set: Vim key bindings in the app

The Vim keys of the editor (ninth set) become an option of the dialog (o: "Use Vim key bindings when editing.").
A value marked (c) is chosen.

| Key | Value, default | Page, row key | Title | Control |
|---|---|---|---|---|
| `vim_keys` | bool, `false` (o: an option that is turned on) | Editor, `vim-keys` | "Vim key bindings" | switch `settings-vim-keys` |

- `vim-keys` is the last row of the page Editor (o: the option stands last, under "Advanced"). Event:
  `SettingsEvent::VimKeys(bool)`. `settings.get` and `settings.set` of the agent API know the key.
- A change reaches every open note tab at once (`Editor::set_vim_keys`); a new tab and a second tab of a note have
  the value from their first frame.
- While the option is on, the status bar shows the Vim mode of the active note (selector `status-vim-mode`) beside
  the editing mode: "NORMAL", "INSERT", "VISUAL", "V-LINE" (c). It follows `EditorEvent::VimModeChanged`. With no
  active note, and where the editor has no Vim mode (`Editor::vim_mode` is `None`), nothing is shown.

### Stage 8, twelfth set: the rebuild of the vault index

Obsidian's row "Rebuild vault cache" (o: "Rebuilds the vault's metadata cache. [...] Select Rebuild to start the
process."). Olivine keeps no cache on disk: the index is built from the files each time a vault is opened. The
counterpart is to build it again now. A value marked (c) is chosen.

| Page, row key | Title | Control |
|---|---|---|
| Files and links, `rebuild-index` | "Rebuild vault index" | button `settings-rebuild-index` "Rebuild" |

- `rebuild-index` is the last row of the page "Files and links". It is an action: no key in the settings file, no
  method of the agent API (c).
- The button writes every unsaved tab, closes the dialog, and loads the vault again from its files, as a start of
  the app with this vault does: the loading screen, then the workspace with the tabs and the layout it had.
- No text is lost: when a tab cannot be written, the vault is not loaded again and the status bar says why.
- Events: `SettingsEvent::RebuildIndex`, then `WorkspaceEvent::ReloadVault`; the root of the window opens the path
  of the vault again (`Root::open`).
- The agent API server of the vault stops before the load and starts again with the new workspace, as at a close
  and a new open of the vault.

### Stage 8, thirteenth set: pasted HTML as Markdown (olivin-editor)

Obsidian's option "Convert pasted HTML to Markdown" (o: "Automatically convert HTML to Markdown when pasting and
drag-and-drop from web pages." and "Use `Ctrl/Cmd+Shift+V` to paste HTML without converting."). gpui's clipboard
item holds text and pictures only, so the HTML comes from a reader the host gives to the editor. A value marked (c)
is chosen.

```rust
/// Reads the HTML the system clipboard holds now, or `None` when it holds none.
pub type HtmlSource = std::rc::Rc<dyn Fn() -> Option<String>>;

impl Editor {
    /// With a source, Paste asks it first and puts HTML in as Markdown. `None` turns the conversion off.
    pub fn set_html_paste(&mut self, source: Option<HtmlSource>, cx: &mut Context<Self>);
    pub fn html_paste(&self) -> bool;
}
```

- Default: no source, so Paste works as before. The source reaches passages and embeds, as the width of a tab does.
  A one-line field (`is_input`) never converts.
- Paste (`secondary-v`) with a source that returns HTML: the HTML is converted and the Markdown goes in at the caret
  as one edit (one undo step), without a line break at its end. Otherwise Paste does what it did: the plain text, or
  the picture.
- The plain text goes in, also with a source (c): with more than one caret; with the caret or the selection in code
  (a fenced code block, inline code) or in the front matter; when the conversion gives an error or no text.
- New action `PastePlain`, key `secondary-shift-v`: the plain text of the clipboard, never converted. Reading view
  pastes nothing, as before.
- The conversion (c): headings as `#`, list items with `-`, fenced code blocks with three backticks, links and
  pictures inline (`[text](address)`, `![alt](address)`), tables as pipe tables, `<br>` as a line break; the content
  of `script`, `style` and `head` is left out. The crate `htmd` (Apache-2.0) does it; it is a dependency of
  `olivin-editor`.
- Not in the set: HTML that is dragged into the note. gpui's drop holds file paths only (`ExternalPaths`).

### Stage 8, thirteenth set: pasted HTML as Markdown in the app

| Key | Value, default | Page, row key | Title | Control |
|---|---|---|---|---|
| `convert_pasted_html` | bool, `true` (c) | Editor, `convert-pasted-html` | "Convert pasted HTML to Markdown" (o) | switch `settings-convert-pasted-html` |

- The row stands after `indent-visual-width` (o: the option follows "Indent using tabs"). Event:
  `SettingsEvent::ConvertPastedHtml(bool)`. `settings.get` and `settings.set` of the agent API know the key.
- A change reaches every open note tab at once (`Editor::set_html_paste`); a new tab and a second tab of a note have
  the value from their first frame.
- The reader of the system clipboard is the crate `arboard` (MIT OR Apache-2.0, `default-features = false`), a
  dependency of `olivin`: `Clipboard::new()`, then `get().html()`; every error is `None`. It reads HTML on macOS,
  Windows and X11. Known limit: a Wayland session without XWayland gives no HTML, so the plain text is pasted.
- `main.rs` installs the reader for the process. A test never reads the system clipboard: tests install their own
  reader, and without an installed reader nothing converts.

### Stage 8: the help text of a row

The title of a row may be the name of the option as Obsidian shows it. The help text under the title is written
for Olivine in own words: no sentence of Obsidian's help pages is copied. Three rows are corrected for this:

| Row | Help text |
|---|---|
| `translucent-window` | "The ribbon, the sidebars, the header and the status bar let the desktop show through." |
| `vim-keys` | "Move and edit in notes with the modal keys of Vim." |
| `convert-pasted-html` | "A paste of HTML from a web page goes into the note as Markdown. Hold Shift with the paste key to paste the plain text." |

## Stage 9: Git

A vault folder that is a Git repository is committed, pulled and pushed from Olivine. Olivine runs the `git` program
of the system, as the plugin "Obsidian Git" does on desktop (its `simple-git` manager): the user's own
configuration, credential helper and SSH agent work as in a terminal, and merging is Git's own (c). The `git2` crate
in `Cargo.lock` is no option: gpui takes it for tests only, without the features `https` and `ssh`
(`gpui_util-0.2.2/Cargo.toml`). A value marked (c) is chosen.

### Stage 9, first set: the runner (olivin-vault, module `git`)

```rust
/// The `git` program, run in the folder of a vault.
pub struct Git { /* the vault folder */ }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// No `git` program could be started.
    Missing,
    /// The vault folder is in no repository.
    NoRepository,
    /// `git` ended with an error: its message, trimmed.
    Failed(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitStatus {
    /// The branch; `None` on a detached head.
    pub branch: Option<String>,
    /// Whether the branch has an upstream branch.
    pub upstream: bool,
    pub ahead: u32,
    pub behind: u32,
    /// Changed files, paths relative to the vault folder, in the order Git prints them.
    pub changes: Vec<GitChange>,
    /// A merge waits for its commit.
    pub merging: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChange { pub path: String, pub kind: ChangeKind }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind { Added, Modified, Deleted, Renamed, Conflict }

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Synced {
    pub committed: bool,
    pub pulled: bool,
    pub pushed: bool,
    /// Files left with conflict markers by the pull, relative to the vault folder.
    pub conflicts: Vec<String>,
}

impl Git {
    pub fn new(vault_root: &Path) -> Self;
    pub fn status(&self) -> Result<GitStatus, GitError>;
    pub fn init(&self) -> Result<(), GitError>;
    /// The address of the remote `origin`, or `None`.
    pub fn remote(&self) -> Result<Option<String>, GitError>;
    /// Adds `origin` or changes its address; an empty address removes it.
    pub fn set_remote(&self, url: &str) -> Result<(), GitError>;
    /// Stages every change of the vault folder and commits it; `false` when there was nothing to commit.
    pub fn commit_all(&self, message: &str) -> Result<bool, GitError>;
    /// Pulls with a merge; the files with conflicts.
    pub fn pull(&self) -> Result<Vec<String>, GitError>;
    pub fn push(&self) -> Result<(), GitError>;
    /// Commit all, then pull, then push.
    pub fn sync(&self, message: &str) -> Result<Synced, GitError>;
}
```

- Every run: `git -C <vault folder>`, standard input closed, the variable `GIT_TERMINAL_PROMPT=0` (git manual: git
  "will not prompt on the terminal"), so a run without stored credentials ends with an error and never waits. The
  user's configuration is not changed.
- `status`: `git status --porcelain=v2 --branch -z`. Porcelain paths are relative to the repository root (git manual);
  the vault folder may lie inside a larger repository, so the prefix of the vault folder (`git rev-parse
  --show-prefix`) is taken off, and changes outside the vault folder are left out. Untracked files count as `Added`, each file on its own row
  (`--untracked-files=all`), never a folder row.
- `init`: `git init`; when the vault has no `.gitignore`, it writes one with the line `.olivin/workspace.json`
  (the last layout of this device) (c). Nothing else.
- `commit_all`: `git add -A -- .` in the vault folder, then `git commit -m <message>`. Also finishes a merge whose
  conflicts the user has resolved. While a merge waits, a file of the merge that still holds a line starting with
  `<<<<<<< ` or `>>>>>>> ` stops the commit: `GitError::Failed("Conflict markers left in <path>")`, nothing staged.
- `pull`: no remote `origin`: nothing, `Ok(vec![])`. Otherwise `git pull --no-rebase --no-edit`; when the branch has
  no upstream, from `origin` and the branch of the same name. When the branch has no upstream and `origin` has no branch of that name
  (`git ls-remote --exit-code --heads origin <branch>` ends with 2, git manual), there is nothing to pull: `Ok(vec![])`. A merge that stops with conflicts is no error: the
  result lists the files (`ChangeKind::Conflict`).
- `push`: no remote `origin`: nothing. Otherwise `git push`; when the branch has no upstream, `git push -u origin
  HEAD`.
- `sync`: `commit_all`, then `pull`, then `push`. No push while conflicts are open. `pulled` and `pushed` are true when
  the step ran.
- `GitError::Missing` when the program cannot be started; `NoRepository` when `git rev-parse` says the folder is in
  no work tree.

### Stage 9, second set: Git in the app (olivin)

Per vault, in `.olivin/config.json` (`VaultConfig`), section `git`:

| Key | Value, default | Row on the settings page "Git" | Control |
|---|---|---|---|
| `on` | bool, `false` (c) | "Use Git" — "Commit, pull and push this vault with Git." | switch `settings-git-on` |
| `auto_minutes` | number, `0` = off (c) | "Auto commit and sync" — "Minutes between two automatic commits and syncs. 0 turns it off." | number field |
| `pull_on_open` | bool, `false` (c) | "Pull when the vault opens" | switch |
| `message` | text, `"Notes {{date}} {{time}}"` (c) | "Commit message" — "{{date}} and {{time}} take the formats of the page Templates." | text field |

The page "Git" stands after "File recovery" (c). Its first row is "Use Git"; while it is off, the page shows no other
row. With Git on, the row "Repository" shows the state (the branch, or "No
repository") and, with no repository, a button "Initialize" (`settings-git-init`). The row "Remote" has a text field
for the address of `origin` (`settings-git-remote`), written with `Git::set_remote` when the field is left.

- **The Git tab of the right panel** (`RightTab::Git`, icon `GitMerge`, selector `right-tab-git`, tooltip "Git"),
  last in `RIGHT_TABS`: the branch with ahead and behind; the button "Commit and sync" (`git-sync`), "Pull"
  (`git-pull`), "Push" (`git-push`); the list of changes, one row per file with its kind (A, M, D, R, and C for a
  conflict in `accent`), a click on a row opens the file. No repository: the text "This vault is no Git repository."
  and the button "Initialize" (`git-init`). `git` missing: the text "Git was not found." No changes: "No changes."
- **The status bar** shows the branch and the number of changes ("main · 3 changes", "main" when there are none)
  as the entry `status-git`; a click runs "Commit and sync". While a run is going: "Syncing…". After an error: the
  message of the error in the status bar, as other errors are.
- **Commands:** "Git: Commit and sync" (`git:sync`), "Git: Commit all" (`git:commit`), "Git: Pull" (`git:pull`), "Git:
  Push" (`git:push`), "Git: Initialize repository" (`git:init`), "Git: Show changes" (`git:show-changes`, opens the
  Git tab). No default keys.
- **Every run** first writes every unsaved tab (`Workspace::save_all`), then runs on the background executor; one
  run at a time, a second request while one runs is dropped. The message is the template with `{{date}}` and
  `{{time}}` filled by `olivin_vault::fill`. After the run the status is read again. Files a pull changes reach open
  tabs through the watcher of the vault, as other changes on disk do.
- **Automatic:** with `auto_minutes` over 0, "Commit and sync" runs that many minutes after the last run, while the
  vault is open. With `pull_on_open`, a pull runs once after the vault is opened.
- **Conflicts:** the pull leaves Git's conflict markers in the note; the Git tab marks the file with C. The user edits
  the note; the next "Commit and sync" commits the merge.
- **On and off** (the key `on`, default off): with Git off, the vault has no Git tab in the right panel (a saved right
  tab `git` falls back to the first tab), no entry `status-git`, no automatic run and no pull on open, and the commands
  of the menu "Git" except "Toggle Git" and "Git settings" do nothing but put "Git is off." in the status bar. No `git`
  program runs while Git is off. Turning Git on or off takes effect at once, without a restart.
- **Manual control:** the Git tab has four buttons: "Commit" (`git-commit`, commit all, nothing else), "Pull"
  (`git-pull`), "Push" (`git-push`) and "Commit and sync" (`git-sync`).
- **The menu bar** gets the menu "Git" after "View": "Toggle Git" (`git:toggle`, writes `on`, then "Git is on." or
  "Git is off." in the status bar), a separator, "Git: Commit all", "Git: Pull", "Git: Push", "Git: Commit and sync",
  a separator, "Git: Show changes", "Git: Initialize repository", a separator, "Git settings" (`git:open-settings`,
  opens the settings dialog at the page "Git"). The two new commands are in the command palette too; no default keys.
- Not in the set: a history view, a diff view, staging single files, line authorship, branches, clone, submodules,
  a password dialog (credentials come from Git's credential helper or the SSH agent).
- The section `git` is `olivin_vault::GitSync { on: bool, auto_minutes: u32, pull_on_open: bool, message: String }`, the field
  `git` of `VaultConfig`, read and written as the section `recovery` is; `auto_minutes` 0 is a valid value (off), an
  empty `message` is read as the default.

## Stage 10: the terminal, panels by drag and drop, the web viewer in the ribbon

Five sets, in this order of merging: the ribbon button (1) and the terminal core (2) run side by side; the panels (3)
after (1); the terminal view (4) after (2); the terminal in the app (5) after (3) and (4). Sources of each set: the
Olivine code named in it; for (2) and (4) the terminal NotTerm (`../notterm`, MIT, the same owner as Olivine, at
`23884cf`); for (3) the drop zones of notmux (`../notmux-main`,
`crates/notmux-views-terminal/src/layout/layout_container.rs`, `render_drop_zones`, MIT, the same owner) and the
Obsidian help pages "Sidebar", "Tabs" and "Drag and drop" (o, read 2026-12-11).

### Stage 10, first set: the web viewer in the ribbon (olivin)

- A ribbon button `ribbon-web-viewer`, icon `Globe`, tooltip "Web viewer", between "New whiteboard" and the free
  room; a click runs the command `web-viewer:open` (a new web viewer tab with its address field focused).
- `RIBBON_BUTTONS` gets `("web-viewer", "ribbon-web-viewer", "Web viewer")` after the whiteboard, so the page
  "Interface" lists it among the ribbon buttons and `ribbon_hidden` can hide it as the others.

### Stage 10, second set: the terminal core (olivin-terminal, no gpui)

The new crate `olivin-terminal` is a port of NotTerm's `notterm-core` and `notterm-terminal`: a shell in a
pseudo-terminal, read by `alacritty_terminal` 0.25 through `portable-pty` 0.9, on macOS, Windows and Linux.

- **Taken over** (the code of NotTerm, changed only where the rules of `AGENTS.md` demand it): `terminal.rs` (the
  `Terminal`, its grid, input, paste, scroll, selection, resize, title, bell, the clipboard request of OSC 52, detected
  links), `input.rs`, `osc_colors.rs`, `shell_config.rs` (the shell and its environment), the local PTY part of
  `pty_manager.rs` and `backend.rs`, the parts of `notterm-core` these need. The file `LICENSE-notterm` in the crate
  holds NotTerm's MIT notice; each file taken over keeps a first line `// Ported from NotTerm (MIT), <path>.`.
- **Left out:** the session backend and reconnection (`session_backend.rs`), scrollback snapshots and restore,
  agent detection and agent events, the remote transport and the resize authority of remote clients, the global
  registry. No `unsafe` (`waitpid` and `getuid` go: the exit status comes from `portable-pty`'s child).
- **The API:**

```rust
pub struct TerminalSize { pub cols: u16, pub rows: u16, pub cell_width: f32, pub cell_height: f32 }
pub struct SpawnOptions {
    pub cwd: PathBuf,                 // the vault folder
    pub program: Option<String>,      // None: the user's shell (shell_config)
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,   // added to the environment of the shell
    pub size: TerminalSize,
}
pub enum TerminalEvent { Wakeup, Title(String), Bell, Clipboard(String), Exit(Option<i32>) }
pub enum TerminalError { Spawn(String) }

impl Terminal {
    pub fn spawn(options: SpawnOptions) -> Result<(Arc<Terminal>, async_channel::Receiver<TerminalEvent>), TerminalError>;
    // as in NotTerm: send_input, send_paste, send_bytes, resize, scroll, scroll_to_bottom, start_selection,
    // start_word_selection, start_line_selection, update_selection, end_selection, clear_selection, select_all,
    // selected_text, with_content, take_dirty, content_generation, set_focused, set_light_appearance, title, clear
    pub fn kill(&self);              // ends the shell and its children; also on drop
    pub fn exited(&self) -> Option<Option<i32>>;
}
```

  The output of the shell is read on its own thread and fed to the grid there; each batch sends one `Wakeup`.
  `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=Olivine` are set.
- Tests (no gpui): `echo` through a real shell reaches the grid; `resize` changes the grid; a paste with bracketed
  paste on is wrapped; `exit 3` gives `Exit(Some(3))`; `kill` ends a `sleep`; a title set by OSC 2 arrives as
  `Title`. Tests run a shell only where one exists (`sh` on Unix, `cmd` on Windows).

### Stage 10, third set: panels by drag and drop (olivin)

The panels of the two sidebars become movable, as in Obsidian.

- **Panels:** Files, Search, Bookmarks, Links, Outline, Tags, Properties, Footnotes, Git (`PanelKind`). Each panel is
  in one place at a time: a group of the left dock, a group of the right dock, or a tab of the centre.
- **Docks:** the left sidebar and the right panel are docks. A dock holds one group or more, one above the other;
  a group has a strip of the icons of its panels and shows one of them. The strip of the top group of a dock stands
  in the header where the buttons Files and Search and the right tabs stand today; a group below another has its
  strip at its own top, as a group of the centre below another (`docs/design.md`, "A split downward"). Between two
  groups of a dock lies a splitter turned by 90 degrees; a group is at least 40 high.
- **Default:** left: one group Files, Search, Bookmarks. Right: one group Links, Outline, Tags, Properties,
  Footnotes, Git. The header buttons of today become this default. The icon of a panel in a strip has the selector
  `files-toggle`, `search-toggle`, `bookmarks-toggle` (new; icon `Bookmark`, tooltip "Bookmarks"), or `right-tab-*`
  as today, wherever the panel is, so existing tests keep working. A click on the icon of the shown panel of the top
  group of the left dock hides or shows that dock, as `files-toggle` does today.
- **Drag** (the pointer moves 4 or more with the button down on an icon of a strip):
  - over a strip: the line of the place shows (2, `accent`) between icons; a drop puts the panel there (the same
    group: a new order; another group or the other dock: a move);
  - over the body of a group of a dock: the top and bottom quarters are zones for a new group above or below; the
    middle is a zone that adds the panel to that group (notmux `render_drop_zones`, without left and right in a dock);
  - over the centre: the zones of a tab dragged to another group (`docs/design.md`, "A tab dragged to another
    group"): the panel leaves its dock and opens as a tab of the centre (`Target::Panel(PanelKind)`), in that group or
    in a new group at that edge;
  - a panel tab of the centre dragged onto a strip or a group of a dock goes back into that dock;
  - the dragged icon follows the pointer as the chip of the file tree's drag, with its icon and name;
  - Escape or a drop on no zone ends the drag with no change.
- A group whose last panel leaves is removed; a dock whose last group is removed is hidden (its toggle shows it
  again with the default groups of that side). A dock keeps its width.
- **Git off:** the Git panel is not drawn wherever it is; its place is kept.
- **Saved** with the layout of the window (`workspace.json`, and the named layouts): for each dock its groups, their
  panels in order, the shown panel and the height of each group; the panels in the centre as tabs. A file of an older
  version (with `right_tab`) is read into the default with that right tab shown.
- **Command:** "Reset panel layout" (`app:reset-panels`): the default, with the widths kept.
- **Ribbon:** a ribbon button dragged along the ribbon changes the order of the buttons (the line of the place, 2 in
  `accent`, across the ribbon); the order is kept in the settings as `ribbon_order` (a list of the names of
  `RIBBON_BUTTONS`; names missing from it follow in the default order).
- Not in the set: notes in a dock, pop-out windows, dragging out of the window.

### Stage 10, fourth set: the terminal view (olivin-terminal-view, gpui)

The new crate `olivin-terminal-view` is a port of NotTerm's `notterm-view` (the grid element, box drawing, key
encoding) and of the view part of `notterm/src/terminal_view.rs`, from gpui of Zed's repository to gpui 0.2.2.

```rust
pub struct TerminalView { /* Arc<Terminal>, focus, scroll, selection */ }
pub enum TerminalViewEvent { Title(String), Exit(Option<i32>), Bell }
impl TerminalView {
    pub fn new(terminal: Arc<Terminal>, events: async_channel::Receiver<TerminalEvent>, window: &mut Window, cx: &mut Context<Self>) -> Self;
    pub fn terminal(&self) -> &Arc<Terminal>;
    pub fn set_font(&mut self, family: SharedString, size: f32, cx: &mut Context<Self>);
}
impl EventEmitter<TerminalViewEvent> for TerminalView {}
impl Focusable for TerminalView {}
```

- Draws the grid with the cell size of the monospace font; resizes the terminal when its bounds change; the cursor
  as a block (`accent`), a bar while it does not have the focus; the selection in `selection`.
- Colours: background `background`, text `text`, the cursor `accent`; the 16 ANSI colours from the `Hue` colours of
  the theme (black `surface`, red `Hue::Red`, green `Hue::Green`, yellow `Hue::Yellow`, blue `Hue::Blue`,
  magenta `Hue::Pink`, cyan `Hue::Cyan`, white `text`; the bright ones the same), the 256 and true colours as sent.
  Read each frame, so a theme switch takes effect at once; `set_light_appearance` follows the theme.
- Keys: every key goes to the shell, encoded as NotTerm encodes it (application cursor mode, the kitty keyboard
  protocol when the program asks for it). On macOS the keys with Cmd stay with the app. On Windows and Linux the
  keys with Ctrl go to the shell, except Ctrl+Shift+C (copy the selection) and Ctrl+Shift+V (paste); app bindings with
  Ctrl+Shift stay with the app. Paste: macOS Cmd+V. Mouse: a drag selects, a double click a word, a triple click a
  line; the wheel scrolls the history, or goes to the program when it asks for the mouse; Cmd/Ctrl+click opens a
  detected link with the system.
- Tests: headless, with a real shell where one exists: typed text reaches the grid and shows; Enter runs `echo`;
  a drag selects and copy puts the text on the clipboard; a resize of the view changes the rows of the terminal;
  `Exit` arrives after `exit`.

### Stage 10, fifth set: the terminal in the app (olivin)

- **A terminal tab:** `Target::Terminal(u32)` (a number per window) and `TabKind::Terminal(Entity<TerminalView>)`. Its
  title is the title the shell sets, else "Terminal"; its icon `Terminal`. The shell starts in the vault folder.
  Several terminals can be open; each tab is a tab as the others (split, move, drag to a group).
- **Open:** the command "Terminal: Open" (`terminal:open`, default key `secondary-shift-``), the ribbon button
  `ribbon-terminal` (icon `Terminal`, tooltip "Terminal", after `ribbon-web-viewer`, in `RIBBON_BUTTONS`), and the
  menu "View" ("Terminal: Open" after "Toggle Live Preview and Source mode").
- **Close:** closing the tab ends the shell and its children. When the shell exits, the tab stays with the line
  "Process exited with code N" in `text_muted` under the last output, until it is closed.
- **Settings:** the page "Terminal" under "Core features": "Shell" (text; empty: the user's shell), "Font size"
  (number, 13). The font is the monospace font of the page "Appearance".
- **Agents:** the terminal is a full terminal: a program such as an agent's command line runs in it as in a system
  terminal (colours, the alternate screen, the mouse, bracketed paste).
- Terminal tabs are not restored after a restart (the layout leaves them out).
- Tests: the command opens a tab in the vault folder (`pwd` prints it); the ribbon button opens one; closing the tab
  ends the shell; the settings reach a new terminal; the menu entry exists.

## Stage 11: ranked search

### Stage 11, first set: an inverted index and BM25F (olivin-index, module `search`)

The public API of `SearchIndex`, `SearchResult`, `SearchOutcome`, `SearchOptions` and `Query` does not change: no new
public item, no new field. What changes: the order `SearchSort::Relevance`, and how the notes to test are found.

- **The same matches.** For every query, `search_with`, `search` and `matching` match exactly the notes they match
  today, with the same `lines`, `matches`, `count`, `name_match` and `cut_short`. Only the order of `Relevance`
  changes. The other orders do not change.
- **The inverted index.** `set` and `remove` keep, per note, its words: the maximal runs of characters for which
  `char::is_alphanumeric` is true, folded as the search folds text today (`fold`). For each word the index keeps
  the notes that have it and how often, per field. The vocabulary is sorted, so the words that contain a part
  can be found without reading the texts.
  - The fields of a note: **name**, the file name without its extension; **headings**, the text of its heading
    lines (the heading line of the section rule in "Scopes", without the `#` marks); **body**, the rest of its
    text.
  - The index sits behind one `Arc` and changes with `Arc::make_mut`: a clone of `SearchIndex` stays a view as
    the contract of Stage 5 says, and costs no more than 2 ms for 10,000 notes of 2,000 bytes (c).
- **Candidates.** A term that every match needs gives the notes that can match: a word or a quoted part that is
  not negated, not inside `OR`, and not a regular expression. Each run of alphanumeric characters of the term
  must occur inside a word of the note (found in the sorted vocabulary), or the term must occur in the path. The
  candidates of the query are the notes that every such term allows. A query without such a term tests every
  note, as today. Each candidate is then tested with the matcher of today; the index never decides a match by
  itself, it only leaves out notes that cannot match.
- **BM25F.** The score of a note for the query is the sum over its text terms (the terms that give `count` today)
  of `idf(t) * tf'(t) / (k1 + tf'(t))`, with
  - `tf'(t) = Σ_field weight(field) * tf(t, field) / (1 - b + b * length(field) / average length(field))`,
    `tf(t, field)` the occurrences of the term in the field as `count` counts them, `length` in words;
  - `idf(t) = ln(1 + (N - n(t) + 0.5) / (n(t) + 0.5))`, `N` the notes in the index, `n(t)` the notes in which the
    term occurs in any field. For a plain word (only alphanumeric characters, case ignored) `n(t)` and `tf` come
    from the index, without reading a text. For any other term (a regular expression, a quoted part with other
    characters, a term with its case) `n(t)` is the number of notes the query matched, and `tf` is counted only
    in those notes: no second pass over the vault (c);
  - `k1 = 1.2`, `b = 0.75`, weights name 5, headings 2, body 1 (c).
  A term that does not occur in the note's fields (it matched in a folder of the path) adds nothing.
- **Order `Relevance`.** First the notes whose name, case ignored, equals the query's words and quoted parts
  joined by one space; then the higher score; then the path.
- **Speed.** Over 10,000 notes of 2,000 bytes: a query of a word that is in at most 1 % of the notes is answered
  in at most a fifth of the time of today; a query of a word that is in most notes, and a query without
  candidates (only a regular expression, or only `OR` terms), stay within 10 % of today (their candidates are
  nearly every note, and `count` and `lines` still read the text). `set` of one note of 2,000 bytes takes no more than
  1 ms. Measured with ignored benchmarks of the crate, run once before the first change and once after the last.
- **Memory.** The fields are byte ranges into the text the index already keeps, not copies of it. The report
  gives the bytes of the index for 10,000 notes of 2,000 bytes.
- **Vocabulary.** Each term of a query looks for its words in the vocabulary once; the candidates and the score
  use that one result.
- **`cut_short`.** With candidates, fewer notes run a regular expression, so near the 300 ms limit a query can
  end in time where the full scan of before was cut short. That is allowed (c); the other way round is not.

### Stage 11, second set: typos (olivin-index, module `search`)

Omnisearch, the search plugin of Obsidian with the most downloads, tolerates typos; Obsidian's own search does not.

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions { pub match_case: bool, pub sort: SearchSort, pub typos: bool }   // typos: new, off by default
```

- With `typos` false, nothing changes.
- With `typos` true, a **tolerant word** also matches the words of the vocabulary that are within its edit distance
  (Levenshtein, on folded characters): distance 1 for a word of 6 to 14 characters, 2 for 15 or more, none below 6
  (c). A tolerant word is a word term with only alphanumeric characters, not quoted, not negated, not the value of
  an operator, not inside `match-case:`. The query is read as if the word were the group `(word OR variant OR …)`
  of the word and its variants; everything else (operators, `OR`, `-`, scopes) works as before.
- The variants give `lines`, `matches` and `count` as the word does. In the BM25F score an occurrence of a variant
  at distance `d` counts `1 / (1 + d)` of an occurrence of the word (c).
- At most 32 variants per word, the nearest first, then by the number of notes that have them (c).
- Speed: finding the variants of one word in the vocabulary of 10,000 notes of 2,000 bytes takes at most 5 ms.

### Stage 11, third set: text of other files (new crate olivin-extract, no gpui)

Omnisearch, with its companion Text Extractor, searches PDFs, Word and Excel files and the text in pictures. This
crate gives that text. No gpui, no knowledge of a vault.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind { Pdf, Docx, Xlsx, Image }
pub fn kind_of(path: &std::path::Path) -> Option<Kind>;   // by extension, case ignored: pdf; docx; xlsx;
                                                          // png, jpg, jpeg, webp, gif, bmp
#[derive(Debug, thiserror::Error)]                        // or a hand-written Display + Error
pub enum ExtractError { Io(std::io::Error), Unreadable(String), NoModels, Download(String) }
pub fn extract(path: &std::path::Path, kind: Kind, ocr: Option<&Ocr>) -> Result<String, ExtractError>;

pub struct Ocr { /* private */ }                          // Send + Sync
impl Ocr {
    pub const MODEL_FILES: [&'static str; 2] = ["text-detection.onnx", "text-recognition.onnx"];
    pub fn present(dir: &std::path::Path) -> bool;        // both model files are in `dir`
    pub fn load(dir: &std::path::Path) -> Result<Ocr, ExtractError>;
    pub fn download(dir: &std::path::Path, progress: &dyn Fn(u64, u64)) -> Result<(), ExtractError>;
}
```

- **PDF:** the text of every page, pages joined by a line break, with the crate `pdf-extract` 0.12.1 (MIT). A PDF
  that cannot be read gives `Unreadable`, never a panic: the call runs under `std::panic::catch_unwind` because the
  crate may panic on broken files (c).
- **Docx:** the text of `word/document.xml`, a paragraph (`w:p`) per line, with `zip` 9.9.0 (MIT) and `quick-xml`
  0.41.0 (in `Cargo.lock` already, MIT).
- **Xlsx:** every sheet, a row per line, cells joined by a tab, with `calamine` 0.40.0 (MIT).
- **Image:** text recognition with `ocrs` 0.14.0 and `rten` 0.28.0 (MIT or Apache-2.0); the picture is read with
  `image` 0.25.10 (in `Cargo.lock` already). Without `ocr`, `extract` of an image gives `NoModels`. Latin script
  only (a limit of `ocrs`).
- **Models:** `download` fetches `text-detection.onnx` and `text-recognition.onnx` from
  `https://ocrs-models.s3-accelerate.amazonaws.com/` (the addresses `ocrs-cli` uses on its main branch; 2.5 MB and
  9.7 MB; the `.rten` names answer 403 there, checked 2026-12-12) with
  `ureq` 3.6.0 (MIT or Apache-2.0), into a temporary file in `dir`, renamed when complete. `progress` gets the bytes
  so far and the total. The download runs only when the app asks for it.
- Tests: a small PDF, docx and xlsx made in the test (or tiny files under `tests/data/`, written by the worker),
  a broken PDF gives `Unreadable`, a file and an XML of more than 50 MB are read, `kind_of` for every extension, an image
  without models gives `NoModels`. A test with the real models is ignored (it needs the download).

### Stage 11, fourth set: typos and other files in the app (olivin)

- **Settings, page "Search"** (a new page after "Editor"): "Tolerate typos" (on by default), "Search in PDF files",
  "Search in Word and Excel files", "Search text in pictures" (off by default). Turning the last one on when the
  models are not there asks first: "Download the text recognition models (12 MB)?" with Download and Cancel; the
  download shows its progress on the page and can fail with a message. The models go to the app's data folder,
  `<data dir>/olivin/ocr/`, once for all vaults. The settings are app settings (`settings.json`), and the menu
  "Settings" lists the page.
- **Indexing:** with a kind turned on, every file of that kind in the vault (not excluded) is read in the background,
  never on the main thread, a few at a time. Its text goes into the search index under the file's path. A cache in
  `<vault>/.olivin/cache/text/` keeps the text per file with its size and modified time, so a later start reads it
  again only when the file changed. A file that cannot be read is left out, with one line in the log. Changes from
  the watcher update the text. Turning a kind off removes its files from the index.
- **Results:** such a file appears in the search results like a note, with its icon and its lines; a click opens it
  as the app opens that file today. The search panel's sort and the agent API's `search.query` include it.
- **Typos:** the search panel passes `typos` from the setting.
- Tests: the settings page has the four switches and saves them; with PDF on, a PDF in a test vault (a small PDF
  written by the test) is found by a word of its text; turning it off removes it; the cache is used on a second
  load (a counter); typos on finds a note by a word with one wrong letter, off does not.

### Stage 11, fifth set: fields, accents, age and folders (olivin-index, module `search`)

Declared on `feat/search-bm25f` (commit after `321d372`): `FieldWeights`, `SearchOptions::weights`, `Boosts`,
`Recency`, `SearchIndex::set_boosts`, the module `search/words.rs` (`words`, `contains_folded`, `eq_folded`) and
`search/boost.rs` (`factor`, called on every relevance score). Today they change nothing.

```rust
pub struct FieldWeights { pub name: u16, pub aliases: u16, pub directory: u16, pub heading1: u16, pub heading2: u16,
                          pub heading3: u16, pub tags: u16, pub body: u16 }   // default 10, 10, 7, 6, 5, 4, 2, 1 (c)
pub enum Recency { Off, Day, Week, Month }                                     // default Off
pub struct Boosts { pub recency: Recency, pub downranked: Vec<String> }
impl SearchIndex { pub fn set_boosts(&mut self, boosts: Boosts); }
```

**Fields.** The BM25F score has eight fields, each with its own length normalisation (k1 1.2, b 0.75 as before):

| Field | Its text |
|---|---|
| name | the file name without extension |
| aliases | the values of the front matter property `aliases` (from `set_properties`) |
| directory | the folders of the path, without the file name |
| heading1, heading2 | the text of the headings of level 1 and 2 |
| heading3 | the text of the headings of level 3 to 6 |
| tags | the tags (from `set_tags`), split into words at `/` and other non-alphanumeric characters |
| body | the text outside the heading lines |

- The weights come from `SearchOptions::weights` at search time; a weight of 0 leaves the field out of the score,
  never out of matching. `set_tags` and `set_properties` update the fields of their note.
- An alias equal to the query (folded, as the name is compared) counts as an exact name: it comes first.
- The defaults follow Omnisearch's defaults (basename 10, directory 7, H1 6, H2 5, H3 4, tags 2); aliases weigh as
  the name, the body 1 (c).
- Memory: the index of 10,000 notes of 2,000 bytes uses at most 1.5 times the bytes of today. Speed: no ignored
  benchmark of `ranked_tests.rs` more than 30 % slower than today.

**Accents.** Every comparison of a term that ignores case also ignores accents: a character compares as its
canonical decomposition (NFD) without its combining marks (Unicode category Mn), with `icu_normalizer` 2.4.0 (in
`Cargo.lock` already, licence Unicode-3.0). `cafe` finds `café`, `café` finds `cafe`, `Ångström` finds `angstrom`.

- Letters with no decomposition stay as they are: `ø`, `æ`, `ß`, `đ`, `ł` (c).
- Lines and matches stay byte ranges of the original text; a highlight covers `é` whole.
- Not folded: terms matched with their case (`SearchOptions::match_case`, `match-case:`), regular expressions, `tag:`.
- The vocabulary keeps folded words. The equivalence of candidates and the full scan holds. A note whose text is
  ASCII costs what it costs today.

**Age and folder.** `factor` multiplies a note's BM25F score, for the order `Relevance` only; the exact name stays
first.

- Recency `Day`, `Week`, `Month`: `1 + exp(-age / t)` with t = 1, 7, 30 days; age is now minus the modified time,
  else the created time; a note with neither gets 1; a time in the future counts as age 0 (c).
- Downranked: a note in a listed folder or below it (whole segments, case ignored) gets 0.5 (c).
- The factor is recency times folder.

### Stage 11, fourth set, split into parts (olivin)

The fourth set above is built in three parts. Parts A and B run side by side and share no file; part C joins them.

**Part A: the settings page "Search"** (files: `settings.rs`, `settings_view.rs`, `settings_view_tests.rs`, a new
`settings_search.rs`, `search_panel.rs`, `workspace.rs` for the settings events only, `session.rs` for one
method that sets the boosts).

- App settings in `settings.json`: `search_typos` (true), `search_weights` (`FieldWeights::default()`),
  `search_recency` (`Off`), `search_downranked` (empty list of folders), `search_pdf`, `search_office`,
  `search_images` (false). Missing or broken values load as the defaults.
- The page "Search" after "Editor": the switch "Tolerate typos"; eight number fields for the weights (0 to 65,535, with
  "Reset to defaults"); "Rank recent notes higher" with Off, Day, Week, Month; "Downranked folders", one folder per
  line; the three switches of the fourth set, with the download question and progress for pictures (models in
  `dirs::data_dir()/olivin/ocr/`, as `recovery.rs` builds its folder). The settings search finds the rows.
- The search panel passes `typos` and `weights` in its `SearchOptions`; the workspace calls
  `SearchIndex::set_boosts` (through a `Session` method) with recency and folders at load and on every change.
- The three switches only save their value in part A; part C makes them read files.

**Part B: the indexer of other files** (files: `extract_index.rs`, which is empty, and a new
`extract_index_tests.rs`; no other file).

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExtractKinds { pub pdf: bool, pub office: bool, pub images: bool }
pub(crate) struct TextCache { /* private */ }
impl TextCache {
    pub(crate) fn new(vault_root: &Path) -> Self;               // <vault>/.olivin/cache/text/
    /// Blocking; run it on a background thread. The text of every file in `files` whose kind is on, from the
    /// cache when the file's size and modified time are unchanged, else read with `olivin_extract::extract` and
    /// cached. A file that cannot be read is left out with one `log::warn!` line. Stops early when `cancel` is set.
    pub(crate) fn read_all(&self, files: &[(VaultPath, PathBuf)], kinds: ExtractKinds,
                           ocr: Option<&olivin_extract::Ocr>, cancel: &AtomicBool) -> Vec<(VaultPath, String)>;
    pub(crate) fn forget(&self, path: &VaultPath);              // removes its cache file
}
```

- One cache file per vault file, named by a hash of the vault path that is the same on every run and platform
  (not `std`'s `DefaultHasher`), holding the path, size, modified time and text as JSON (c).
- At most 4 files are read at the same time (c).
- Tests: the cache is written and used (a second `read_all` reads no file: count calls through a test hook), a
  changed file is read again, kinds filter the files, `cancel` stops, a broken file is left out, `forget` removes.

**Part C: joining** (after A and B are merged): the workspace starts `read_all` on a background task at load,
for changed files from the watcher, and when a switch turns on; the texts go into the session's `SearchIndex`
(`set` under the file's path); a switch turned off removes its files; results of such files show their icon and
open as the app opens that file today. The tests of the fourth set.

## Stage 12: file icons (olivin-ui, olivin)

Iconize, an Obsidian plugin with 2.3 million downloads, puts icons on files and folders. Olivine shows the file
icons of VS Code: the Seti icon set (`github.com/jesseweed/seti-ui`, MIT licence, commit `2d6c5e6`), from which VS
Code's default file icon theme "Seti" is built.

### olivin-ui: scrollbars

`olivin-ui/src/scrollbar.rs`, re-exported as `olivin_ui::scrollbar`: the scrollbar of `docs/design.md`, "Rules for
every view", for every scrolled area of every crate.

- It reads and moves the scroll position of `gpui::ScrollHandle` (a `div` with `overflow_y_scroll` and
  `track_scroll`), `gpui::UniformListScrollHandle` and `gpui::ListState`; one entry point for each or one source
  type with `From` for each (the worker chooses and documents it).
- It is placed as a child of a `relative` container around the scrolled area and draws over it; vertical and
  horizontal.
- It keeps its own small state (hover, drag, the time of the last scroll) so a view adds it with one line and a
  field at most.
- Headless tests: the thumb's size and place follow the content; dragging the thumb and clicking the track scroll;
  nothing is drawn when the content fits.

First use: the vault list of `crates/olivin/src/picker.rs`, which does not scroll today.

### olivin-ui: the icons and the table

```rust
pub struct FileIcon { pub path: &'static str, pub color: FileIconColor }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileIconColor { Seti(u32), Muted }       // Seti: 0xRRGGBB of the set's colour variable; Muted: `text_muted`
pub fn file_icon(file_name: &str) -> FileIcon;     // never fails: unknown names get the set's "default" icon
pub fn file_icon_element(file_name: &str, cx: &App) -> Svg;   // ICON_SIZE, coloured, for a row or a tab
```

- The 169 SVGs of `seti-ui/icons/` go to `crates/olivin-ui/assets/file-icons/`, with the set's `LICENSE.md` beside
  them. `Assets` serves them under `file-icons/<name>.svg`; they are `include_bytes!`d as the other icons are.
- The table comes from `seti-ui/styles/components/icons/mapping.less` (390 `.icon-set` lines), written as Rust
  in a generated file whose head names the source file and commit, exactly as the set has it: no entries added or
  changed. A whole file name wins over an extension; the longest matching extension wins; case is ignored.
- Colours: each Seti colour variable as its hex value from `seti-ui/styles/ui-variables.less`; `@white` and the
  greys become `Muted`, so the icon reads on both themes (c). gpui draws an SVG as a mask in its text colour, so
  the colour comes from the table, not from the SVG.
- Tests: `notes.md` gives `markdown` in Seti blue `#519ABA`, `NOTES.MD` the same; an unknown name gives `default`,
  `Muted`; a whole name and the longest extension win; every path in the table is served by `Assets`.

### olivin (the app): the setting and the places

- App setting `file_icons` in `settings.json`, true by default and when missing. Settings page "Appearance": a
  switch "File icons" with the description "Show the icons of VS Code before file names".
- On: the file tree shows the icon before a file's name (folders keep their chevron) and each tab shows it before
  its title. A note, a whiteboard, a base: by their file name. A tab without a file (graph, web page, terminal,
  empty tab) keeps what it shows today. Off: everything as before.
- The extension badge of the tree stays.
- Headless UI tests: the tree draws an icon for a file and none for a folder; a tab draws one; the switch turns
  both off and on and saves the setting.

## Stage 13: Kanban (olivin-kanban, olivin-kanban-view, olivin)

Olivine opens a note whose front matter has a truthy `kanban-plugin` as a board, in the file format of the Obsidian
plugin "Kanban" (2.9 million downloads, GPL-3.0: only the file format and the behaviour are taken, never code). The
behaviour, function by function with ids (F01 … K07): `docs/features/kanban.md`, section 1. The model is
`olivin-kanban/src/model.rs` (declared). Mobile-only items (K06, K07) and installation (V01) are not built.

**Decisions** (the open points of `docs/features/kanban.md`, section 4; all (c)):

- A save writes the canonical form of F13–F14 for lanes, cards, archive and settings, and writes `Board::kept` back
  where it was read: Olivine loses nothing the plugin would drop. A file the plugin wrote reads and writes back to the
  same bytes.
- Markers are the English ones (`Complete`, `Archive`, `Untitled Kanban`); an unknown truthy `kanban-plugin` value
  opens as a board.
- `max-archive-size`: -1 and 0 keep all; N > 0 keeps the newest N (the archive is newest first).
- Every move (menu, drag, table) applies the completion rule E07 the same way.
- Tasks syntax (M06) is read and shown; Templater scripts are not run; templates are Olivine's own.
- Global defaults are app settings (`settings.json`, key `kanban`, the same JSON keys as the footer); a board's
  footer overrides them (S01).
- Layout (`kanban-plugin`) is stored in the front matter as the plugin does; list collapse in the footer.
- Moves between boards: through the card menu "Move to board…", saved as two notes, each with the existing
  no-write-over-unseen-version rule; dragging between two open boards is the same operation.
- New board width default 272 (S05).

### olivin-kanban (no gpui): four packages, one file each, built side by side

- **`codec.rs`** (F01–F16): `pub fn is_board(text: &str) -> bool`; `pub fn parse(text: &str) -> Result<Board,
  ParseError>`; `pub fn write(board: &Board, indent: Indent) -> String`; `pub fn new_board() -> String` (F02);
  `pub enum Indent { Tab, Spaces }`; `pub struct ParseError { pub line: usize, pub message: String }`. Tests:
  fixtures written by the worker for every F line, CRLF, tabs, nested lists, custom status marks, empty lanes,
  archive, unknown footer keys, text the plugin would drop; `write(parse(x)) == x` for canonical files;
  `parse(write(b)) == b`.
- **`settings.rs`** (S01–S21, D-formats): `pub struct Settings` with one typed field per key of S02–S21 and its
  default; `pub fn resolve(global: &Map, board: &Map) -> Settings`; `pub fn overrides(settings: &Settings, global:
  &Map) -> Map` (only what differs, unknown keys kept by the caller); Moment-style date and time formatting and
  parsing for the tokens `YYYY YY MMMM MMM MM M DD D dddd ddd Do HH H hh h mm ss A a` with `chrono` 0.4 (in
  `Cargo.lock`, used by `olivin-vault`); relative date text (S16); date colour rules (S18, first match wins); tag
  colours and tag sort (S11, S12). Tests per key, per token, per rule kind.
- **`ops.rs`** (L01–L07, E01–E13): pure changes of a `Board`, cards addressed as `(lane, index)`: add, rename, insert
  before/after, move, collapse, set WIP, set complete, archive, archive cards, delete lanes; add (append, prepend),
  edit, insert, duplicate, delete, split, move, toggle, archive cards; `archive_completed(board, stamp:
  Option<String>, max: i64)`; `ensure_block_id(card) -> String` (six characters, `[a-z0-9]`, unique in the board);
  `note_title(card) -> String` (E13); `sort_lane(board, lane, by, reverse)`. No disk, no clock: the caller passes
  stamps. Tests per operation, the completion rule on every move, archive order and limit.
- **`projection.rs`** (M01–M06, D01–D04 parsing, Q01–Q02, V07 columns): `pub struct CardFacts` (tags, links, date
  and time token texts with their byte ranges, inline fields, Tasks fields, the plain title for search);
  `pub fn facts(card: &Card, date_trigger: &str, time_trigger: &str) -> CardFacts`; `pub fn matches(card: &Card,
  facts: &CardFacts, query: &str) -> bool` (Q02, lowercase substring); `pub fn table(board: &Board, …) -> Table`
  with the columns of V07. Dates stay token text here; the view formats them with `settings`. Tests per item.

### olivin-kanban-view: the view (three packages, one file each, side by side)

`lib.rs` (the orchestrator declares it before the lanes start): `pub struct KanbanView` (a gpui entity);
`KanbanView::new(board: Board, settings: Settings, cx)`, `set_board(&mut self, Board, cx)` (a change from outside:
the view keeps scroll and collapse; the form and the menus follow the one equal card, or the one list of the same
title; a question about a list stays while that list is unchanged; else they close, write nothing, and a popup shows
the typed text with "Copy text"), `set_settings`, `board()`;
`pub enum KanbanEvent { Changed(Board), OpenLink { target: String, new_tab: bool }, ShowMarkdown,
NewNoteFromCard(Address), CopyCardLink(Address), MoveToBoard(Address), SearchTag(String), SettingsChanged(Map) }`.
Every edit runs an `ops` function on the board and emits `Changed` once (one undo step in the host). Look:
`docs/design.md`, "Kanban".

- **`board.rs`** (V05, V06, V11, L01–L07, E01–E10, E12–E16, K02, K05, Q01–Q02, M01–M06 shown, D01–D04): the
  header with the actions of S21, the board layout (lanes side by side) and the list layout (lanes one below the
  other); lane head with title, count, WIP, menu (L02–L06); cards drawn by `olivin_editor::Editor` in
  `Mode::Reading` (one per visible card), edited in place in `Mode::LivePreview` (E02); the card menu (E02–E13);
  checkbox (S02, E08–E09); drag of cards and lanes with the drop line (E06–E07, L07); search (Q01–Q02 through
  `projection::matches`); dates and times formatted by `settings` with colours (S18) and relative text (S16); the
  date picker and the time list (D01–D03, K03).
- **`table.rs`** (V07–V09, S06): `projection::table` as rows, header click sorts, divider drag sizes and is stored
  in `table-sizing`, a double-click edits the card, a cell toggles, dates and lanes change through pickers.
- **`preferences.rs`** (S01–S21, K04): the board settings dialog: each key with "inherit" (reset to the global
  value), the editors of tag sort, tag colours, date colours and metadata keys; emits `SettingsChanged` with
  `settings::overrides`.

Tests: headless UI tests for every click, key and drag of the list above (`docs/gpui.md`, "Headless UI tests").

### Kanban: what users of the plugin ask for (K1–K6, olivin-kanban, olivin-kanban-view)

The most-liked open issues of the Obsidian Kanban plugin (community-archive/obsidian-kanban, read 2026-12-13). New board
settings are Olivine keys in the board's settings block; unknown keys are kept by the codec, so the plugin keeps them.
Card text changes only by a user action.

- **K1, keep text (#1032).** An open card or lane form keeps what was typed: a click outside it, on another card or
  lane, or on another edit saves the text first (the same path as Enter). Escape still cancels. An empty form for a
  new card or lane is dropped without a card.
- **K2, filter by tag (#503).** The header gets "Filter by tag": a menu of the board's tags with counts; chosen tags
  hide the cards that have none of them. View state, not written to the file; it works together with search; the
  header shows that a filter is on and how to clear it.
- **K3, completion date (#309).** `olivin-completed-date` (bool, default false): checking a card done, or moving it into
  a lane marked complete, appends ` ✅ YYYY-MM-DD` (today, the Tasks format, so `olivin-tasks` reads it); unchecking or
  moving it out removes that stamp. Shown with the other dates.
- **K4, card colour (#108).** `olivin-card-colors` (bool, default false): a card gets a 3 px left bar. Colour: the first
  `tag-colors` rule that matches a tag of the card; else its Tasks priority: 🔺 and ⏫ `theme.error`, 🔼
  `theme.warning`, 🔽 and ⏬ `theme.success` (chosen); else no bar. The preferences form gets the switch.
- **K5, swimlanes (#237).** `olivin-swimlanes`: `"none"` (default), `"tag"` or `"priority"`. Rows, one per value that
  a card of the board has, then a row "No tag" / "No priority"; each row shows every lane with the cards of that value;
  a row header folds the row. Dragging a card in a row moves it between lanes; dragging it into another row also
  changes the value: the row's tag replaces the old row tag, or the priority sign is replaced. The header menu
  "Swimlanes" switches it.
- **K6, lanes in rows (#193).** `olivin-lane-wrap` (bool, default false): lanes wrap onto further rows when the view is
  too narrow, instead of one row with horizontal scrolling.

In the app (after the board in a note tab):

- **K7, board embeds (#4, #21).** `![[Board]]` of a note that is a board shows the live board in the note, as high
  as its cards and at least 360 px (chosen: its menus need that room), not its Markdown. Changes in the embed are written to the board note through the
  same guarded path as the board tab; a change of the board note elsewhere updates the embed. A heading or block
  link into a board embeds as Markdown, as today.
- **K8, query boards (#345, #85).** A fenced block with the language `kanban` (chosen) holds Tasks query lines, the
  same language as `tasks` blocks. It shows a board: one lane per status type (to do, in progress, done, cancelled;
  from the configured statuses), the matching task lines as cards. Dragging a card into another lane sets the status
  of its source line (the shared task edit path, one undo step); a click opens the source line. The block text is
  the only thing stored.

### olivin: the board in a note tab

Files of this lane: `kanban_tab.rs` (declared: `COMMANDS`, `kanban_actions`, `kanban_view_for`, `connect_kanban`,
`reload_kanban`, `text`, `document`), `settings_kanban.rs` (`kanban_items`), new files `kanban_*.rs` declared from
`kanban_tab.rs`, and in `sidebar.rs` only the item "New board" of the folder menu. The tab kind
`TabKind::Kanban`, its arms, the stored object `Settings::kanban` and the page "Kanban" are declared by the
orchestrator.

- A note whose text `codec::is_board` opens as a `KanbanView` in its tab, unless the user switched this tab to
  Markdown (F01, kept per tab). The header has a button "Open as Markdown" / "Open as board" (V04); commands
  `kanban:toggle-view`, `kanban:new-board` (V02: `codec::new_board()` in the folder of the active file, name
  "Untitled Kanban" made unique), `kanban:convert-to-board` (V03, empty notes only), `kanban:add-lane`,
  `kanban:archive-completed`, `kanban:open-settings`, `kanban:view-board`, `kanban:view-list`, `kanban:view-table`
  (V11–V12); "New board" in the folder menu of the file tree.
- `Changed(board)` writes `codec::write(board, indent)` (tabs when the vault indents with tabs) through the same save
  path as the editor: one undo step, the no-write-over-unseen-version rule; a change on disk parses and calls
  `set_board`; a parse error shows the error and keeps the last good board, without saving (F16).
- Links, new note from card (E13 with the note folder and template of S09), copy link (E12, `ensure_block_id`), move
  to board (a picker of boards, `ops::transfer_card`, two saves), tag search (S10).
- Global Kanban settings: a page "Kanban" under core features, the same editors as `preferences.rs` with global
  values, stored in `settings.json` under `kanban`.

## Stage 14: editing toolbar (olivin-editor, olivin)

The functions of the Obsidian plugin "Editing Toolbar" (2.3 million downloads, MPL-2.0: behaviour only), built in,
**turned on and off by the user**. The functions with ids (V1 … Q19): `docs/features/editing-toolbar.md`, section 1.

**Scope.** Built: V1–V7, V9–V11, E1–E31, E33–E53, X1–X16, B1–B15, K1–K14, K16–K18. Not built: V8 (mobile), E32 (fetching
a page title from the web), E54 (other plugins), K15 (Olivine keeps its own settings), K19 (PKMer sync), Q1–Q19 (AI).

**Decisions** (section 4 of the inventory; all (c)):

- On by default, in the top position, as the plugin is right after its installation. A master switch "Editing
  toolbar" on the settings page and the command "Toggle editing toolbar" turn it off and on without losing the
  layout (V1). Top, following and fixed are three more switches (V2); following and fixed are off by default.
- Settings are app settings in `settings.json`, key `editing_toolbar`, one JSON object; missing or broken values load
  as the defaults. Import and export (K16–K17) use the same JSON.
- The toolbar runs commands of `commands::all()`; every button is a command id. The default layout is the plugin's
  default order (D menuCommands of the inventory) with Olivine's command ids. No new default key bindings.
- Formats the plugin writes as HTML (underline, superscript, subscript, alignment, font and background colour) are
  written the same way; the editor shows them as it shows HTML today.
- Selection-only semantics for the toolbar's own text tools; the existing cut, copy and paste commands stay as they
  are. X3, X8 (without selection) and X15 change the whole note, as the inventory says; one undo step each.
- Shown only on a note in editing modes (source, live preview), not in the reading view, not on other tabs (V6).

### olivin-editor: the commands and the host API

- `host_toolbar.rs` (declared, bodies empty): `CaretAfter`, `RegexEdit`, `TextTool`, `Editor::selection_bounds`,
  `wrap_selection`, `regex_replace_selection`, `run_text_tool`, `set_text_color`. The editor worker fills the bodies
  and may add methods for the format brush and eraser (E3, E4, B4, B5) there.
- New commands in the command table of `format.rs`, ids `editor:` + name: `toggle-underline`, `toggle-superscript`,
  `toggle-subscript`, `insert-code-block`, `insert-horizontal-rule`, `toggle-inline-math`, `insert-math-block`,
  `renumber-list`, `indent-list`, `outdent-list`, `align-left`, `align-center`, `align-right`, `align-justify`,
  `insert-table` (a header row and one row of two columns), `cycle-list-checklist` (plain → bullet → task → plain),
  `insert-embed`, `insert-tag`, `insert-callout` (a `> [!note]` block around the selection), `clear-formatting` (E4),
  `format-brush` (E3).
- Tests per command and per host method, one undo step each, the reading view refusing edits, more than one caret.

### olivin (the app): the toolbar, its settings and dialogs

- A module `toolbar/` (surface, placement, menus, the colour palettes B1–B7, the "More" overflow V7), mounted above the
  editor of a note tab (top), beside the selection (following, from `selection_bounds`) and at a fixed offset.
- Dialogs: insert callout (E23–E24), insert or edit a link with image options (E31, E33), the prompts of X6, X8, X9,
  X15. Focus modes V9, V10 as commands.
- The settings page "Editing toolbar" after "Editor": the switches, the appearance (B8–B15), the layout editor
  (K2–K7: add any command, rename, icon from `olivin_ui::IconName`, reorder by drag, submenus, dividers), the user's
  own commands (K9–K14, run through `wrap_selection` and `regex_replace_selection`), import and export (K16–K18).
- Headless UI tests for every interaction: a click on a button runs its command, the switches hide and show, the
  following bar appears on a selection, a submenu opens, a colour applies, a custom command wraps the selection, the
  layout editor reorders, import rejects broken JSON whole.

## Stage 15: tasks (olivin-tasks, then views and the app)

The functions of the Obsidian plugins "Tasks" (MIT) and "TaskNotes" (MIT), built in. Behaviour with ids (T01 … X07):
`docs/features/tasks.md`, section 1. The shared model is `olivin-tasks/src/model.rs` (declared).

**Decisions** (section 4 of the inventory):

- Two record forms side by side: a task line stays a line in its note, a task note stays a file. A common read-only
  projection joins both for views; converting a line into a note (I02–I04) is an explicit action, never automatic.
- Both dialects of task lines (emoji and Dataview), one chosen per vault (T03); reading accepts the chosen one.
- Queries: the Tasks query language Q01–Q20 completely. "by function" instructions (Q21) and the scripting API (Q22)
  use the expression language of `olivin-bases` (Stage 6) with the task properties of `docs/features/tasks.md`
  S/Task Properties; no JavaScript is run.
- Dates: task lines are days (T05). Task notes keep `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`. Time zone: the vault setting,
  else the device (N03).
- Writes: one action is all or nothing; an action over more than one file shows what it changes and asks first; each
  file keeps the no-write-over-unseen-version rule.
- Reminders and timers run while Olivine runs, as an in-app notice (H02); no OS scheduler.
- Calendars: ICS subscriptions and ICS export are built (H12–H15). Google and Microsoft with the user's own OAuth
  client (H08–H11) follow in a later stage; the hosted Google sign-in of TaskNotes is not built (it needs their
  service). The HTTP API, webhooks and CLI (X04–X07) are offered through Olivine's agent API (Stage 7) in a later
  stage. Mobile items (X03, phone-only parts of T20, I01, V10, V16) are not built. mdbase files (X01–X02) are read
  and written as plain YAML.

### olivin-tasks (no gpui): three packages, built side by side

- **Task lines: `line.rs`, `recur.rs`** (T01–T28 without the query parts). `line::parse(text_of_line, dialect,
  global_filter) -> Option<TaskLine>`; `line::write(&TaskLine, dialect) -> String`; `parse(write(t)) == t`; fields
  after the description in the plugin's order; unknown fields kept. `line::toggle(&TaskLine, &StatusSet, today,
  settings) -> Vec<TaskLine>` (the changed line plus a successor for a recurring task, above or below by setting,
  T16–T18; empty for delete on completion); `line::set_status`, priority up, down and set, the date commands of T26
  and postpone of T28 as pure functions. `recur::Rule::parse(text) -> Result<Rule, String>`,
  `Rule::next(&self, anchor: NaiveDate) -> Option<NaiveDate>`, `Rule::text()` (T15, all forms of the inventory).
  Status sets: import of the named collections of T13 as data, the check report of T14 as Markdown text.
- **Queries: `query.rs`, `dates.rs`** (Q01–Q21, T29). `query::parse(source, &Defaults) -> Result<Query, Vec<Error>>`
  with every instruction of the inventory; `Query::run(&self, tasks: &[TaskItem], ctx: &Context) -> Results`
  (filter, sort, group, limit, the default sort Q09, urgency Q10, tree Q15); `Query::explain() -> String` (Q20);
  presets and placeholders (Q19–Q20); query file defaults (Q18); global query (Q17). `TaskItem` (declared in
  `query.rs` by its worker): a `TaskLine` with its file path, heading, line number, parent line and the note's
  properties. `dates.rs`: `parse_day` (declared with a basic body) extended to every absolute and relative phrase of
  Q05 and T22, plus `parse_range`. Tests per instruction.
- **Task notes: `notes.rs`, `capture.rs`, `rrule.rs`, `time.rs`, `ics.rs`** (N01–N28, I02–I04, R01–R08, H01–H07,
  H12–H15). `notes::FieldMap` (the property names of N04, defaults of TaskNotes); `notes::read(front_matter_yaml,
  &FieldMap) -> TaskNote`; `notes::write(&TaskNote, &FieldMap, original_yaml) -> String` (unknown properties and
  their order kept); identification N01; filename and folder templates N05, N13; body template N14; conversion plans
  I02–I04; archive plans N26; repeat N25. `capture::parse(text, &CaptureSettings, today) -> Captured` (N16–N19, the
  date and time words of English and German; other languages of N17 as later tables). `rrule.rs`: RFC 5545 rules
  with DTSTART, COUNT, UNTIL, BYDAY, BYMONTHDAY, BYMONTH, BYSETPOS, INTERVAL, EXDATE, RDATE; occurrences in a range;
  complete and skip of instances R02, materialized occurrences R03–R05, reanchor R06. `time.rs`: time entries,
  timers H03, the Pomodoro state machine H05, reminder due times with catch-up and deduplication H01–H02, auto-archive
  due times N26; the caller passes the clock. `ics.rs`: parse an ICS feed (VEVENT, recurring events through
  `rrule.rs`, cancelled and declined hidden, at most 3000 occurrences, H12) and write an export (H15).

### olivin-task-view (new crate, gpui): five packages, one file each, built side by side

Declared by the orchestrator before the lanes start: `lib.rs` with `pub enum TaskEvent { Toggle(TaskRef),
SetStatus(TaskRef, char), Edit(TaskRef, TaskLine), EditNote(VaultPath, TaskNote), Open { path: VaultPath, line:
Option<usize>, new_tab: bool }, Create(TaskLine), CreateNote(TaskNote), Postpone(TaskRef, NaiveDate), Timer(VaultPath,
bool) }` with `TaskRef { path: VaultPath, line: usize, text: String }` (the line's text guards against a stale edit).
Every view emits events; the app writes. Look: `docs/design.md`, "Tasks" (written with the declaration).

- **`results.rs`** (Q01, Q11–Q16, T19, T27–T28): the result of a `tasks` fence: list, tree and columns, groups with
  counts, task count, backlinks, edit button, postpone button and menu, urgency, toolbar filter and copy; errors of
  the query shown in place. Input: `query::Results`.
- **`dialog.rs`** (T20–T23): the create and edit dialog of a task line: description, priority, recurrence, status,
  the six dates with typed phrases (`dates::parse_day`), dependencies picker; customisable field order (T21).
- **`note_dialog.rs`** (N12, N15–N25, I02, R02, H01): the create and edit dialog of a task note with natural language
  capture (`capture::parse`), suggestions, the fields of `FieldMap`, reminders, the recurrence editor, complete and
  skip of instances.
- **`board.rs`** (V03, V05–V11, I05–I06): task note list and Kanban: groups, collapse, drag between groups and
  manual order, swimlanes, selection and the keys of V11.
- **`calendar.rs`** (V12–V18, R07, H04, H07, H12–H14): month, week, day, year, list, custom days, mini calendar,
  agenda; drag and resize to reschedule; ICS events; time entries and time blocks.

### olivin: the task index and the wiring (after the views)

Files of this lane: `task_tab.rs` (declared: `COMMANDS` with the seven V01 open commands, `task_actions`,
`open_task_view`, `start_tasks`, `tasks_changed`, `build_task_tab`, `connect_task_tab`, `document`, `focus`,
`title`, `Kind`, `TaskTab`), `settings_tasks.rs` (`tasks_items`, `task_notes_items`), `base_embed.rs` (the host
languages: `base` and `tasks` blocks side by side), new files `task_*.rs` declared from `task_tab.rs`. The target
`Target::Tasks`, the tab kind `TabKind::Tasks`, their arms, the stored objects `Settings::tasks` and
`Settings::task_notes` and the two settings pages are declared by the orchestrator.

The app scans task lines of all notes (`line::parse`, skipping code blocks and comments with `olivin-markdown`) and
task notes (`notes::read`), keeps both current on change, runs `tasks` fences through `Editor::set_host_languages`
(Stage 6, `HostBlock`), applies `TaskEvent`s through the editor or the guarded file write, ticks timers and
reminders (`time.rs`) as in-app notices, offers the commands of T25–T26 and N15, the status context menu and
suggestions in the editor, the quick search T29, the Pomodoro view and status bar (H03, H05), the views of V01 as
tabs, the settings pages "Tasks" and "Task notes", and ICS subscriptions and export (H12–H15).

### olivin-editor: task statuses and suggestions (T19, T24)

`tasks.rs` (declared): `Editor::set_task_statuses(statuses: Vec<(char, String)>, cx)`: a right click on a task
checkbox in Live Preview and Reading opens a menu of the statuses (symbol and name, the current one checked, the look
of the editor's other menus); a choice emits `EditorEvent::TaskStatus { line, symbol }` (0-based line) and does not
change the text. Empty list: no menu. `Editor::set_task_suggestions(on, cx)`: when on, typing in a task line after
its checkbox sends `EditorEvent::Suggest(Some(SuggestRequest { kind: SuggestKind::Task { line }, query }))` with the
token before the caret as `query` and the whole line as `line`; the host answers with `set_suggestions`; taking one
replaces the token (`suggest.rs`, declared). Enter with no suggestion selected is an ordinary newline (T24).

### Tasks and TaskNotes: what users ask for (TG1–TG8, NG1–NG5)

The most-liked issues of obsidian-tasks-group/obsidian-tasks and callumalpass/tasknotes (read 2026-12-13). A note
changes only by a user action; what Olivine adds is plain text that the plugins keep.

Tasks lines:

- **TG1, archive done tasks (#2855, #2856).** Setting `archive_target` (Tasks page): a note path, or `## Heading` for
  a heading in the same note (made at the end when missing). "Tasks: Move done tasks to the archive" moves every done
  or cancelled task of the active note there, with its indented lines, in one undo step. When the setting is not
  empty, completing a task in Olivine also moves it there. Empty (default): nothing moves.
- **TG2, times on dates (#3307, #3306).** A date field may carry a time: `📅 2026-12-13 14:30`, `[due:: 2026-12-13T14:30]`
  in Dataview. Read always; sorted and filtered by date and time; written when the user gives a time in the dialog.
  Setting `stamp_time` (Tasks page, default off): done, created and cancelled stamps get the time.
- **TG3, date format (#3372).** After any date signifier `[[2026-12-13]]` reads like `2026-12-13`. Setting
  `date_format`: `YYYY-MM-DD` (default) or `[[YYYY-MM-DD]]` for dates Olivine writes.
- **TG4, estimate (#1649).** `⏱️ 1h30m`, Dataview `[estimate:: 1h30m]` (chosen): read and written, a dialog field,
  query `estimate` filter, sort and group, shown in results.
- **TG5, multi-line tasks (#2061).** Lines directly below a task that are indented deeper (text and items that are
  not tasks) belong to it: query results show them under the task, folded with a toggle; moves take them along.
- **TG6, text after fields (#1505).** Fields are found when text follows them (tags, links, `^block-id`); writing keeps
  that text where it was.
- **TG7, both dialects (#1889, #1890, #1891).** Every line is read in both dialects, whatever the setting; results and
  edits keep the dialect a line is written in.
- **TG8, suggestions in the task dialog (#1763).** The description field suggests notes after `[[` and tags after `#`
  from the vault (the host passes the lists).

Task notes:

- **NG1, colour by project or context (#462).** Setting `color_by` (TaskNotes page): `none` (default), `project` or
  `context`. A 3 px bar on board cards, calendar events and agenda rows; hue from a stable hash of the value,
  saturation and lightness of `theme.accent` (chosen).
- **NG2, Eisenhower matrix (#614).** View "Tasks: Open Eisenhower matrix" (`Kind::Matrix`): four quadrants, important
  = priority high or higher, urgent = due within 2 days (chosen) or overdue; open task notes only. Dragging a card
  sets the priority (important: high, else normal) and the due date (urgent: today when later or none; not urgent:
  removed).
- **NG3, week start (#2106).** Setting `week_start` (default `monday`) is used by every calendar, the mini calendar
  and date pickers.
- **NG4, subtasks inherit projects (#214, #1466).** A subtask made from a task note gets that note's projects.
- **NG5, no subtask twice (#1751).** In lists and on the board a subtask whose parent is shown is listed under the
  parent and not again on its own.

- **NG6, task note views in notes (#357).** A fenced block with the language `tasknotes` (chosen) shows a live task
  note view in the note. Lines: `view: board` (default), `calendar`, `agenda` or `matrix`; then filter lines
  `<field>: <value>` with the fields and meaning of the board's filters (status, priority, project, context, tag,
  due); unknown lines are shown as an error row under the view, never dropped. As high as its content; a list of more
  than 200 tasks scrolls inside (chosen);
  edits in the view (drag, status) go through the same paths as the view in a tab; a click on a card opens the note.
  The block text is the only thing stored.

- **NG7, CalDAV two-way sync (#811).** Task notes and the `VTODO`s of one CalDAV calendar are kept in step.
  - Settings (TaskNotes page): `caldav_url` (the calendar collection), `caldav_user`, `caldav_minutes` (empty: only
    by command). The password is kept in the system's credential store through the `keyring` crate (service
    `olivin-caldav`, account `<user>@<host>`; chosen), set by "Tasks: Set CalDAV password" in a masked field; it is
    never written to a file, a log or a message. HTTPS only, except `localhost`.
  - Mapping: title `SUMMARY`; status type `STATUS` (`NEEDS-ACTION`, `IN-PROCESS`, `COMPLETED`, `CANCELLED`); due
    `DUE`; scheduled `DTSTART`; priority `PRIORITY` (highest and high 1, normal 5, low and lowest 9; chosen); tags
    `CATEGORIES`; completed date `COMPLETED`; recurrence `RRULE`. The note body is not sent (chosen).
  - "Tasks: Sync with CalDAV" (and every `caldav_minutes`): `REPORT` calendar-query for `VTODO` with ETags; changed
    local notes are sent with `PUT` and `If-Match`; new server items become task notes in the task folder; an item
    gone from the server sets `archived: true` on its note (nothing is deleted locally); a synced note deleted
    locally is deleted on the server. Changed on both sides since the last sync: the server version goes into the
    note, the local version is kept as a copy note "<title> (conflict)" (chosen). Sync state (href, ETag, last synced
    hash per note) is kept in `<vault>/.olivin/caldav.json`.
  - A synced note that was renamed or moved keeps its link when exactly one unlinked note is clearly the same one (its
    synced fields are equal, apart from a title that comes from the file name); else it is a delete and a new item.
  - Errors are shown as a report line with the HTTP status, never a panic; a failed or refused sync changes no note.
    `.olivin/caldav.json` keeps what the server accepted in every case; the link of a pull only with its note. An item
    that cannot be read, or that the server refuses (4xx without 401, 403, 407, 408, 429), is left as it is and named
    in the report line, and the others are synced. An error of the network, the login or the server ends the run.

### olivin-markdown: task boxes with any status (T01, T19)

`Task` gets `pub symbol: char`: the character between the brackets (`' '` for `[ ]`). A list item whose text starts
with `[c]` and one character `c` that is not a line break and not `]`, followed by a space or the end of the line, is
a task item, as in Obsidian: `[/]`, `[-]`, `[>]`, `[!]` too, not only `[ ]` and `[x]`. `done` stays true for `x` and
`X` only; what another symbol means is the host's (`olivin-tasks` statuses).

### olivin: task statuses and suggestions in notes (after the editor part)

`task_state.rs` (declared): `connect_note_tasks` gives every note editor the statuses of `Settings::tasks` and the
suggestion switch; `task_status_chosen` applies the status to the line as the status commands do (done date,
recurrence through `olivin-tasks`, one edit of the editor); `answer_task_suggestions` answers with
`olivin_tasks::line::suggestions` (minimum length and maximum count from the settings).

## Stage 16: PDF viewer (olivin-pdf, olivin-pdf-view, olivin)

Olivine reads PDFs natively in a tab and in an embed. The functions with ids (F1 … B10): `docs/features/pdf.md`,
section 1 (Obsidian's PDF viewer and the plugin PDF++, MIT). The shared model is `olivin-pdf/src/model.rs`
(declared).

**Decisions** (section 4 of the inventory):

- Engine: `hayro` 0.10 (pure Rust, MIT OR Apache-2.0) renders pages and gives the glyphs; `lopdf` 0.42 (MIT; the
  version `pdf-extract` uses on the search branch) reads outline, links, named destinations, page labels and
  annotations. No PDFium, no MuPDF (AGPL), no web view (no Linux view, no vault access).
- A native gpui view, the same in a tab, an embed and a page preview.
- The viewer is read only. Highlights are made the PDF++ way: a link from a note to a passage
  (`#page=…&selection=…&color=…`) is drawn over the page (A2–A10); the PDF file is never written. W1–W6 (writing
  PDFs), E1–E9 (export of notes to PDF), F5, L4, F13, E11–E14 and A1 are not part of the viewer.
- Selection offsets of `#selection=a,b,c,d`: start text item, start character, end text item, end character, on the
  page of `page=`, with text items as the engine's lines of glyphs (`text.rs` defines them and tests them against
  fixtures the worker writes). Unknown fragment fields are kept; when a selection does not resolve, the page opens
  without a highlight.
- Search: one normalized text map per page (case, accents, whole words as in Q3–Q6), matches map back to glyph
  rectangles. Pages without text say "No selectable text on this page".
- Links: internal links jump; `http`, `https` and `mailto` open after the existing external-link rule; any other
  action is shown in the tooltip and not run. No document scripts.
- A file of any size; rendering on a background thread, a page at most 64 megapixels, stretched beyond; a file that fails shows
  its error and "Open in default app".
- Defaults: continuous scroll, single page, fit width; the position (page, zoom, scroll) is kept per tab and restored.
  Keys use `secondary`.

### olivin-pdf (no gpui): four packages, one file each, built side by side

- **`engine.rs`** (F1, V2–V3, V13–V14, L8): `pub struct Document`; `Document::open(bytes: Vec<u8>, password:
  Option<&str>) -> Result<Document, OpenError>` (`OpenError::{Encrypted, Damaged(String)}`);
  `page_count`, `page(i) -> Option<PageInfo>`, `render(i, scale: f32) -> Result<Rgba, String>` (`Rgba { width,
  height, pixels: Vec<u8> }`, premultiplied no), `thumbnail(i, max_side: u32)`, `glyphs(i) -> Vec<Glyph>`,
  `links(i) -> Vec<PageLink>`, `outline() -> Vec<OutlineItem>`, `annotations(i) -> Vec<Annotation>`,
  `named(name) -> Option<Destination>`. `Document: Send`. Tests with PDFs the worker writes in the test (lopdf can
  write them): rotation, crop box, labels, outline, links, annotations, an encrypted and a broken file.
- **`links.rs`** (L2–L3, L5–L7, L9–L11, A4, B1, C1–C12, N3–N4): `pub struct Fragment { page, selection:
  Option<[usize; 4]>, annotation: Option<u32>, height: Option<u32>, color: Option<String>, rect: Option<[f32; 4]>,
  offset: Option<..>, other: Vec<(String, String)> }`; `Fragment::parse(&str)`, `to_string()` (order and unknown
  fields kept); copy formats: page link, selection link with alias `File, page N`, quote (blockquote, blank line,
  link), section link, in Wiki and Markdown form after the vault's link setting; copy templates with named
  variables (`{{file}}`, `{{page}}`, `{{pageLabel}}`, `{{text}}`, `{{link}}`, `{{color}}`, `{{alias}}`), no
  JavaScript (C5).
- **`text.rs`** (L1, Q1–Q7, V4): text items (lines) from glyphs in reading order; hit test of a point and of a drag
  between two points → a selection `[a, b, c, d]`; its text for copy (line joins, hyphens, ligatures); its
  rectangles; `Fragment` selection → rectangles; search over a page map with case, accents, whole words → matches
  with rectangles and the selection. Tests: ligatures, combining marks, right-to-left, rotated and vertical text,
  pages without text.
- **`layout.rs`** (V5–V12, V15, N2, N8): pages placed for single, two-page odd-left, two-page even-left; continuous
  scroll; fit width, fit height, zoom 1 % to 6,400 %, in steps of 25 %, below 25 % by half (c); page at a scroll position and scroll position of a page
  and of a destination; visible pages and the tiles to render; a history of positions for back and forward.

### olivin-pdf-view: the reader (three packages, one file each, side by side)

`lib.rs` (declared): `PdfView` with its shared state (layout, spread, zoom, scroll, history, find, highlights,
pending fragment, error, options), `PdfEvent`, `Highlight`, `Options`, and the entry points of the three files. Look:
`docs/design.md`, "PDF".

- **`session.rs`** (F1, V2, V11 colours, limits of the decisions): `open` reads the bytes into
  `olivin_pdf::engine::Document` on a background thread (`cx.background_spawn`), then sets `view.layout`
  (`Layout::new` with the page sizes and the viewport) or `view.error` (with the password question for an
  encrypted file); renders the visible pages at the layout scale, or at the
  largest scale the engine allows for the page (then the image is stretched to its place), and keeps them in a bounded cache (newest 24 page
  images, (c)), thumbnails (max side 160), `PageText` per page from the glyphs, links, outline and annotations;
  a page that cannot be rendered stays empty and the others go on; stale results of an old zoom are dropped; dark-theme adaptation inverts lightness of the rendered pixels when
  `options.adapt_to_theme` and the theme is dark.
- **`surface.rs`** (V5, V12–V14, L1–L3, L7, Q2, Q4, A2–A10, B3, N2, N8): the pages at their layout rectangles in a
  scrolling area; wheel scroll, `secondary` + wheel and pinch zoom, keys (arrows, Page Up/Down, Home/End,
  `secondary-=`/`-`/`0`); selection by drag with its rectangles in `selection`; the context menu: Copy, Copy as quote,
  Copy link to selection (formats of `links.rs`), emitting `Copy`; link hover with the target in a tooltip, click
  jumps (internal, recorded in `history`) or emits `OpenExternal`; find matches, the current match and the
  highlights of notes drawn over the pages; hover on a highlight shows its source; double click on it emits
  `OpenLink`; `show_pending` and `set_position`; `PositionChanged` after scrolling stops.
- **`chrome.rs`** (V1–V11, V15, L5–L6, Q1–Q7, C13–C15): the toolbar (sidebar toggle, page field with label and
  count, zoom out/in, the display menu: fit width, fit height, single page, two pages odd/even left, adapt to theme;
  back and forward), the sidebar (thumbnails or outline with the current item, a click jumps, the context menu
  copies a page or section link), the find bar (`secondary-f`: field, previous, next, match count, Aa, the options
  highlight all, accents, whole words, close with Escape).

Tests: headless UI tests for every click, key and drag (`docs/gpui.md`, "Headless UI tests"), with PDFs made in the
test by `lopdf`.

### PDF: what users ask for (PG1–PG4)

The most-liked issues of RyotaUshio/obsidian-pdf-plus (read 2026-12-13).

- **PG1, selection across pages (#116).** A text selection may run over several pages: drawn, copied and highlighted
  across them. "Copy link" writes one `#page=N&selection=…` link per page, joined by a space (chosen).
- **PG2, annotations panel (#502).** A sidebar tab "Annotations" beside outline and thumbnails: the PDF's own
  annotations (kind, page, contents, author when written), filter by kind, click goes to it, "Copy link" writes
  `#page=N&annotation=<object number>R`, as PDF++ writes it (`src/lib/copy-link.ts` of RyotaUshio/obsidian-pdf-plus,
  line 164 and 324: `#page=1&annotation=123R`).
- **PG3, many highlights (#234).** Highlights from notes are indexed per page and computed only for pages on screen;
  a PDF with 1000 highlights opens and scrolls without computing all of them (a test counts the computed pages).
- **PG4, area selection (#82).** Dragging with Alt selects a rectangle; handles resize it; "Copy link" and "Copy embed"
  write `#page=N&rect=x1,y1,x2,y2`: four numbers rounded to integers, in the page's PDF space like an annotation's
  `/Rect` (PDF++ `src/lib/copy-link.ts` lines 327 and 428 write an annotation rect and a selection rect into the same
  field); an embed with `rect` shows that crop.

Later: PDFs on the whiteboard (#43), EPUB (#63).

### olivin: the PDF tab and embeds (after the reader)

Files of this lane: `pdf_tab.rs` (declared: `COMMANDS`, `pdf_actions`, `connect_file`), `file_view.rs` (a `.pdf`
shows a `PdfView` inside the file view), `embeds.rs` (PDF embeds), `preview.rs` (page previews of PDF links),
`settings_files.rs` (the PDF settings on "Files and links"), new files `pdf_*.rs` declared from `pdf_tab.rs`. The
stored object `Settings::pdf` is declared by the orchestrator.

The file view opens a `.pdf` as a `PdfView` (F1) with the position of the tab restored; `PdfEvent`s go to the
clipboard, the link opener and the external-link rule; `![[file.pdf#page=3&height=400]]` in a note draws a
`PdfView` with `options.embedded` (L9–L13); page previews of PDF links (L14); highlights of notes that link to the
PDF with `selection` or `annotation` (A2–A10, from the index's links); the settings of the decisions on the page
"Files and links" (adapt to theme, highlight all, palette).


## Stage 17: EPUB reader (olivin-epub, olivin-epub-view, then olivin)

What users of the Obsidian EPUB readers ask for (elias-sundqvist/obsidian-annotator, caronchen/obsidian-epub-plugin,
issues read 2026-12-13): continue where they stopped (#99), search (#7, #192), their own look and dark mode (#185,
#2, #21), arrow keys only in the focused reader (#6), highlights that come back (#139). The book file is never written.

### olivin-epub (no gpui)

- `Book::open(bytes: &[u8]) -> Result<Book, EpubError>`: the ZIP container, `META-INF/container.xml`, the OPF
  package (title, author, language), the spine in reading order, the table of contents from `nav.xhtml` (EPUB 3) or
  `toc.ncx` (EPUB 2). A `DOCTYPE` and the named entities of HTML (`&nbsp;`) are read; an unknown entity is plain text.
  A damaged or DRM-protected book gives an `EpubError` with a readable message, never a panic.
- `Book::chapters() -> &[Chapter]`, `Chapter { href, title, markdown }`: each spine item's XHTML as Markdown
  (headings, paragraphs, emphasis, lists, tables, block quotes, links, pictures; `htmd` is in the lock); links inside
  the book become `#chapter=<index>&anchor=<id>` (chosen); pictures keep their book path.
- `Book::toc() -> &[TocItem]`, `TocItem { title, chapter, anchor: Option<String>, depth }`.
- `Book::resource(href) -> Option<&[u8]>`: pictures and other files of the book.
- `Book::find(query, case) -> Vec<Hit>`: hits in the chapters' text, `Hit { chapter, range }`.

### olivin-epub-view

- `EpubView::new(book, options, window, cx)`: the chapters in reading order, scrolled continuously, shown read-only
  by `olivin-editor` in Reading mode, with the book's pictures. A sidebar shows the table of contents; a click goes
  there; the current chapter is marked.
- Look: font size (minus, plus, reset), line width (narrow, normal, wide), always in the app's theme (the book's own
  colours and fonts are not used, chosen). Options are kept by the host.
- Find bar (`secondary-f`): all chapters, next and previous, hit count, all hits highlighted.
- Keys only while the reader has focus: arrows, Page Up, Page Down, Space, Home, End.
- Selection: "Copy" and "Copy link" (`[[book.epub#chapter=N&text=<first words>]]`, chosen); a link with `text`
  scrolls to and highlights the first match in that chapter.
- `EpubEvent { OpenLink(String), OpenExternal(String), Copy(String), PositionChanged { chapter, offset } }`;
  `set_position(chapter, offset)`; `set_highlights(Vec<(usize, String)>)` for passages quoted by notes.

### olivin-editor: what the reader needs (built with the reader)

- `Embed::ImageBytes(Arc<[u8]>)`: a picture given as bytes (from a book), drawn like `Embed::Image`.
- `Editor::set_highlights(&mut self, ranges: Vec<Range<usize>>, cx)`: passages marked with `theme.highlight`, in byte
  ranges of the text, in every mode; an empty list removes them.
- `Editor::top_offset(&self) -> usize`: the byte offset of the first visible line.
- `Editor::scroll_to_offset(&mut self, offset: usize, cx)`: scrolls so that the line of `offset` is the first visible
  line, in every mode, without moving the caret or the selection.

### olivin: the EPUB tab (after the view)

An `.epub` opens in a file tab with `EpubView`; the position of each book is kept in `<vault>/.olivin/` and restored
on open; links of notes to a book open it at the chapter and text; notes that link to a book with `text` give its
highlights.

## Stage 18: freehand drawing on whiteboards (olivin-canvas, olivin-whiteboard, olivin)

Sources: JSON Canvas 1.0 (`https://jsoncanvas.org/spec/1.0/`) knows the node types `text`, `file`, `link` and `group`
only and names no extension (read 2026-12-13); Obsidian accepts `.svg` as a picture (`obsidian-help`, "Accepted file
formats"). So a drawing is a file of its own, and the board stays plain JSON Canvas (chosen):

- **A drawing is an SVG file in the vault, shown on the board as a file card.** Other apps (Obsidian too) show it as a
  picture. Olivine recognises its own drawings by `data-olivin-drawing="1"` on the root `<svg>` and edits them; any
  other SVG stays a picture card.
- The file: `<svg xmlns="http://www.w3.org/2000/svg" data-olivin-drawing="1" viewBox="x y w h" width="W" height="H"
  preserveAspectRatio="none">`, `viewBox` is the box the strokes were drawn in, `width`/`height` the card size. One
  `<path>` per stroke, in drawing order: `d` with one `M` and then `L` commands, absolute, numbers with at most one
  decimal; `fill="none"`, `stroke="#rrggbb"`, `stroke-width`, `stroke-opacity` (only when below 1),
  `stroke-linecap="round"`, `stroke-linejoin="round"`. Nothing else is written. Reading takes exactly that form back
  (any order of attributes, whitespace and commas as SVG allows); a file without the marker, or with a path it cannot
  read, is not a drawing (`None`), never a panic.
- The name of a new drawing: `Drawing <node id>.svg` in the folder the host gives (the vault's place for new
  attachments, as for a pasted picture). The node id makes it unique.

### olivin-canvas

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    /// Board points relative to the drawing's `view` origin.
    pub points: Vec<Vec2>,
    /// `#rrggbb`.
    pub color: String,
    /// In units of `view`.
    pub width: f32,
    /// 0..=1; a highlighter stroke is below 1.
    pub opacity: f32,
    /// Quadratic pieces, not straight ones (stage 21).
    pub smooth: bool,
}

/// Board units from its ink within which `node_at` hits a drawing.
pub const INK_REACH: f32 = 8.0;
/// The points of a smooth stroke for the points of the pointer, at `zoom` view pixels per board unit.
pub fn smooth_points(raw: &[Vec2], zoom: f32) -> Vec<Vec2>;

impl Stroke {
    /// The line that is seen after the first point: `(control, end)`, a straight piece without a control.
    pub fn pieces(&self) -> impl Iterator<Item = (Option<Vec2>, Vec2)>;
    /// The same line cut into straight pieces.
    pub fn line(&self) -> Vec<Vec2>;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    /// The box of the strokes in their own units: the `viewBox`.
    pub view: Rect,
    pub strokes: Vec<Stroke>,
}

impl Drawing {
    pub fn to_svg(&self, card_size: Vec2) -> String;
    pub fn from_svg(text: &str) -> Option<Drawing>;
    pub fn touches(&self, card: Rect, at: Vec2, reach: f32) -> bool;
}

pub struct CanvasDoc {
    // … the fields stay.
    /// The drawings of file cards, by node id. Not part of the JSON: the host loads them from the SVG files
    /// and writes them back. `History` keeps them with the rest of the document.
    #[serde(skip)]
    pub drawings: HashMap<String, Drawing>,
}

impl CanvasDoc {
    /// Adds `stroke` (board points) to the drawing card `target`, or, with `None`, makes a new file card for
    /// `folder/Drawing <id>.svg` around it; returns the node id. The card grows to contain the stroke
    /// with a margin of 8 and its `view` grows with it, so nothing drawn before moves on the board.
    pub fn add_stroke(&mut self, target: Option<&str>, stroke: Stroke, folder: &str) -> String;
    /// Removes the strokes of drawing cards that pass within `radius` of `at` (a board point); returns whether
    /// one was removed. A drawing card without strokes left is removed from the board (its file stays).
    pub fn erase_at(&mut self, at: Vec2, radius: f32) -> bool;
}
```

- A stroke that is not smooth is simplified when it is added (Ramer–Douglas–Peucker, tolerance 0.5 board units); a stroke of one point
  is a dot (two equal points).
- Moving a drawing card moves its drawing (points are relative). Resizing it scales the drawing with it (the `view`
  stays, the card size changes: `preserveAspectRatio="none"`).
- A document that is loaded and saved without edits stays JSON-equal (the drawings are not in the JSON).

### olivin-whiteboard

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool { #[default] Select, Pen, Highlighter, Eraser }

impl WhiteboardView {
    pub fn tool(&self) -> Tool;
    pub fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>);
    /// Where new drawings go (a vault folder, "" for the root). Without it the drawing tools are not shown.
    pub fn set_drawing_folder(&mut self, folder: String, cx: &mut Context<Self>);
}
```

- **Tools** (chosen). A group of four icon buttons stands at the left edge of the view, in the middle of its height:
  Select, Pen, Highlighter, Eraser; the active one is marked. Keys while the board has the focus and no text is in
  edit: `v` Select, `p` Pen, `h` Highlighter, `e` Eraser, `escape` back to Select. On a read-only board the group is
  not drawn and the tool is Select.
- **Pen and highlighter.** While one is active, a second panel beside the group shows the colours (the theme's `text`
  colour first, then the six presets of `Theme::canvas_color`, as `#rrggbb` of the current theme) and three widths
  (pen 2, 4, 8; highlighter 12, 20, 32 board units at zoom 1); the choice stays per tool while the app runs. A press
  and drag with the left button draws a stroke that follows the pointer, drawn live; the release adds it
  (`add_stroke`) as one undo step and emits `Changed`. Which drawing it goes
  into: stage 21, "Ink". The highlighter draws with opacity 0.35. Wheel and pinch still pan and zoom; no card
  is selected or moved while drawing.
- **Eraser.** A press and drag removes the strokes the pointer passes over (radius 8 view pixels, `erase_at`); one
  drag is one undo step; `Changed` once at the release when something was removed. The pointer shows a circle of
  that radius.
- **Drawing cards** are drawn from their strokes as vector paths at every zoom, without the fill and border of a card;
  selected, they show the selection box and handles like any card. With Select they move, size, delete, copy and
  colour-less like a file card. A double-click on one switches to the Pen with that card as target.
- The view draws nothing of a drawing card it has no `Drawing` for: the host decides what a file card is.

### olivin (the app)

- Opening a board: for every file card whose file ends with `.svg`, read the file; when `Drawing::from_svg` gives a
  drawing, put it into `doc.drawings` under the node id (the card is then a drawing, not a picture). Do this before
  the view gets the document, and again on `set_doc` after a change on disk.
- `set_drawing_folder`: the folder of the vault's place for new attachments, as a pasted picture would get it, for a
  file in the folder of the board.
- On `Changed`: write every drawing whose `Drawing` or card size differs from what was last written (`to_svg`) as an
  SVG file (the guarded write of the app, so the watcher does not read it back as a change from outside), then the
  board as today. A drawing card that is removed leaves its file.
- Commands: `canvas:tool-select`, `canvas:tool-pen`, `canvas:tool-highlighter`, `canvas:tool-eraser` ("Canvas:
  Select tool", "Canvas: Pen", "Canvas: Highlighter", "Canvas: Eraser").

## Stage 19: rename and delete a tag in every note (olivin-markdown, olivin)

Source: the Obsidian forum request "Tag Mass Action: Add, Rename, and Delete a tag in multiple files" (813 likes,
2026-12-13). Obsidian has no core command for it (c: a community plugin fills it).

### olivin-markdown

```rust
/// The edits that rename the tag `from` to `to` in a note, and every tag under it (`from/x` becomes `to/x`).
/// `from` and `to` are given without `#`. Matching is case-insensitive per segment, as tags are.
pub fn rename_tag(text: &str, from: &str, to: &str) -> Vec<Edit>;
/// The edits that remove the tag `tag` and every tag under it from a note.
pub fn remove_tag(text: &str, tag: &str) -> Vec<Edit>;
```

- Where tags are: in the body, a `#tag` that `parse` counts as a tag (not in code, math, links, URLs, comments or
  HTML); in the front matter, the property `tags` (also `tag`) as a list or as one string, with or without `#`. Both
  functions touch exactly those and nothing else; the edits do not overlap and are in text order.
- Renaming keeps the form it finds: a body tag keeps its `#`, a front matter value keeps its quoting and the presence
  or absence of `#`. A rename to a tag the note already has in the same front matter list leaves one entry (merge).
- Removing: a front matter entry goes (an empty list stays as an empty list); a body `#tag` goes with one space next to
  it, so no double space is left; a line that held only the tag keeps its list marker or becomes empty, never joins the
  next line.
- No match: no edits. A note without front matter is valid input.

### olivin (the app)

- **The tags pane.** A right click on a tag row opens a menu (as the properties pane does): "Rename tag…" and
  "Delete tag…". Commands `tags:rename` ("Tags: Rename tag") and `tags:delete` ("Tags: Delete tag") ask for the tag
  with the quick switcher's list of all tags first.
- **Rename dialog** (the property rename dialog is the template): the old name, a field for the new one (a leading
  `#` is dropped; empty, a space or a name that is not a valid tag disables "Rename"), the count "N notes", and the
  line "Notes that have both tags keep one." when the new tag exists. Enter runs, Escape closes.
- **Delete dialog**: "Delete #tag from N notes? Nested tags go too." with "Delete" (danger colour) and "Cancel".
- Running: in the background like the property rename, one note at a time; an open note is changed through its
  editor (one undo step there), a closed one with the guarded write; a snapshot of each changed file is taken first
  (file recovery), so every change can be brought back. A notice at the end: "Renamed #a to #b in N notes" or
  "Deleted #a from N notes", and the number of notes that failed with the first error. A second run while one runs is
  refused with a notice.

## Stage 20: the agent window (olivin-agents, olivin-agent-view, olivin)

A window for the coding agents the user already has on the computer. Olivine starts the agent's own program, shows the
conversation and asks the user before a change. The agents are Claude Code, Codex and notagent-lite, each an `AgentKind`
with its own translation behind `Driver` (`driver.rs`); the rest of the window knows no difference between them.

"Agent window" is this; "agent API" (`olivin-agent-api`) is the port through which programs steer Olivine.

**One process per conversation.** The program starts with the first message and stays open until the conversation is
closed, the window closes or the app ends. It is never ended between two messages. `resume` is only for a conversation
opened again later, and for the message after the program ended by itself.

### olivin-agents (no gpui)

```rust
pub enum AgentKind { ClaudeCode, Codex, NotagentLite }   // ALL, id() "claude-code" "codex" "notagent-lite", from_id, name()
pub struct Program { pub path: PathBuf, pub version: String }
/// Looks for the program; `configured` wins when it is not empty. Blocks: call it off the main thread.
pub fn find(kind: AgentKind, configured: &str) -> Result<Program, AgentError>;

pub enum Rights { AskFirst, EditFreely }              // default AskFirst
pub struct Model { pub id: String, pub name: String }
pub struct StartOptions { pub program: PathBuf, pub folder: PathBuf, pub data: PathBuf, pub model: Option<String>, pub effort: Option<String>, pub rights: Rights, pub resume: Option<String> }
pub struct Command { pub name: String, pub description: String }          // written as a message "/name"
pub struct Image { pub path: PathBuf, pub mime: &'static str, pub bytes: Vec<u8> }

/// The models the program names at its start, without a message. Blocks, 15 s at most.
pub fn models(kind: AgentKind, options: StartOptions) -> Vec<Model>;

pub struct Session { /* the process and its writer */ }
impl Session {
    pub fn start(kind: AgentKind, options: StartOptions) -> Result<(Self, async_channel::Receiver<Event>), AgentError>;
    pub fn send(&self, text: &str) -> Result<(), AgentError>;
    pub fn answer(&self, request: &str, answer: Answer) -> Result<(), AgentError>;
    pub fn stop(&self) -> Result<(), AgentError>;     // ends the turn, not the process
    pub fn set_rights(&self, rights: Rights) -> Result<(), AgentError>;
    pub fn set_model(&self, model: Option<&str>) -> Result<(), AgentError>;
    pub fn send_with(&self, text: &str, images: &[Image]) -> Result<(), AgentError>;
    pub fn steer(&self, text: &str) -> Result<bool, AgentError>;    // into the running turn; false: the program cannot
    pub fn set_effort(&self, effort: Option<&str>) -> Result<(), AgentError>;
    pub fn compact(&self) -> Result<(), AgentError>;                // summarizes the conversation
    pub fn saved(&self, path: &Path, text: &str);     // Olivine wrote this file itself
}                                                     // dropping it closes stdin and kills what is left after 2 s, off the caller's thread

pub enum Event {
    Models(Vec<Model>),
    Efforts(Vec<String>),                             // how much the chosen model may think, little to much; empty: no choice
    Commands(Vec<Command>),
    Started { session: String },                      // the id for `resume`
    Text(String),                                     // a piece of the answer
    TextBreak,                                        // the next `Text` starts a new paragraph
    Step { id: String, step: StepKind },              // the same id again replaces the step
    StepDone { id: String, ok: bool, change: Option<Change> },
    Output { id: String, text: String },              // what a step has written so far: the whole text
    Doing(Doing),                                     // Waiting, Thinking, Writing, Working, Compacting, Retry { attempt, of, reason }
    Changed(Vec<Change>),                             // files a command changed; the session finds them, never a driver
    Notice(String),                                   // a sentence of the program for the user
    Asks(Request),
    Withdrawn { id: String },                         // the agent took the request back
    Context { percent: u8 },
    TurnEnded(TurnEnd),                               // Done, Stopped, Failed(String)
    Exited { message: Option<String> },               // the last event; `None`: we closed it
}
pub enum StepKind { Read(PathBuf), Edit(PathBuf), Write(PathBuf), Search(String), Run(String), Web(String), Other(String) }
pub struct Change { pub path: PathBuf, pub before: Option<String>, pub after: Option<String> }   // `before` None: a new file; `after` None: a deleted one
pub struct Request { pub id: String, pub step: Option<String>, pub ask: Ask }
pub enum Ask {
    Change(Change),                                   // the file as it would be
    Run { command: String, note: String },
    Questions(Vec<Question>),
    Other { name: String, detail: String },
}
pub struct Question { pub text: String, pub header: String, pub options: Vec<QuestionOption>, pub many: bool }
pub struct QuestionOption { pub label: String, pub description: String }
pub enum Answer { Allow, Deny, Answers(Vec<Vec<String>>) }   // one list per question, in their order

/// What the view draws: pure data, changed only by its functions; serde, for the history.
pub struct Conversation { /* id, kind, title, turns, queue, model, rights, session, context */ }
impl Conversation {
    pub fn new(kind: AgentKind) -> Self;
    pub fn ask(&mut self, text: String, attached: Vec<Attached>) -> Option<String>;   // the text to send now; None: queued
    pub fn unqueue(&mut self, index: usize) -> Option<String>;
    pub fn apply(&mut self, event: Event) -> Option<String>;                          // a queued text that is to be sent now
    pub fn running(&self) -> bool;
}
pub enum Attached { Note(VaultPath), Lines { path: VaultPath, first: usize, last: usize, text: String }, Folder(VaultPath) }
pub fn summary(turn: &Turn) -> String;                // "Read 4 notes, ran 1 search": only steps that ended well

pub enum DiffLine { Same(String), Added(String), Removed(String), Gap(usize) }
pub fn diff(before: &str, after: &str, context: usize) -> Vec<DiffLine>;
pub fn counts(before: &str, after: &str) -> (usize, usize);                           // added, removed

pub struct History { /* a folder */ }                 // one JSON file per conversation, written atomically
impl History { open(dir), save(&Conversation), list() -> Vec<Entry>, load(&id), remove(&id) }
```

**What happens now, the same for every agent.** The view draws from these events alone, with no branch per agent.
`Turn::now()` gives `Now::You` while a request is open, else `Now::Step` while a step runs, else `Now::Doing`. A new turn
and the end of a step mean `Waiting`, `Text` means `Writing`: no driver sends those two. A driver sends:

- `Thinking` only when the program sends a thought (its text is not shown); once, not per piece.
- `Working` when something else begins, as the arguments of a tool that arrive in pieces, and for every state the
  program does not name. Never a guess.
- `Retry` when the program asks the model again after a failure: the number of the try, how many there are, the sentence of
  the program. When it goes on, `Waiting`. `Compacting` while the context is summarized, then `Waiting`.
- `Output` for every step of the kind `Run`, and for `Other` when there is one: while it runs if the program sends pieces,
  else once before `StepDone`. Control sequences of a terminal are taken out. A failed step has the error as output.

`Turn::heard` is the time of the last event: the view says how long the agent has been silent.

**What the user can do beside a message, the same for every agent.**

- **Steer:** a message sent while a turn runs waits in the queue as before; its row has a button that sends it into the
  running turn (`steer`). `true`: it leaves the queue and stands under the user's message (`Conversation::steered`).
- **Effort:** `None` is the program's own choice and is never sent at a start. `Efforts` follow the chosen model.
- **Commands** are what the program names, without `olivine-rights` and without what only its own window can do. A message
  that begins with "/" and the name of a known command goes out as it is; any other "/" at the start is text. "As it
  is" also means without the open note, lines and folders, because the program reads what follows the name; pictures go
  with it. `Conversation::is_command` tells the view, whose chips stay for the next message.
- **Compact:** only between two turns; `Doing(Compacting)` begins a turn without a message, which ends as every turn does.
- **Pictures:** PNG, JPEG, GIF, WebP of 5 MB at most, read off the main thread. How they come in and are shown: Stage 25.
- **A stop takes back what was steered and not read:** a `Notice` "Not delivered (stopped): …" names it.
- **The process starts when the user begins to write** or opens the model menu, once per agent, so that `Efforts` and
  `Commands` are there before the first message. No message goes out.
- `AgentView::undone` is called by the app when Undo put back at least one file; the view does not say it before.

| | Claude Code | Codex | notagent-lite |
|---|---|---|---|
| steer | the `user` line, during the turn | `turn/steer {threadId, input, expectedTurnId}` | `steer {message}` |
| efforts | `models[].supportedEffortLevels` of the answer to `initialize` | `supportedReasoningEfforts[].reasoningEffort` of `model/list` | `get_available_thinking_levels`, asked again after each `set_model` |
| set effort | `apply_flag_settings {settings: {effortLevel}}`, `null` for none; at the start `--effort` | `effort` of the next `turn/start` | `set_thinking_level {level}`; at the start `--thinking` |
| commands | `commands` of the answer to `initialize` | none | `get_commands` |
| compact | the message `/compact` | `thread/compact/start {threadId}` | `compact` |
| pictures | a block `image` with a `base64` source | `localImage {path}` | `images: [{type: "image", data, mimeType}]` |

**What a command changed.** A driver knows only the changes of its edit tools. The session compares the text files of the
vault before and after every step of the kind `Run`, and at the end of a turn that had one (a command may go on in the
background), and sends `Changed` before the `TurnEnded`. It is the same for every agent and stays out of the drivers.

- It keeps path, time, length and text of every text file, 256 MB of it in memory and the rest in temporary files; folders and files whose name
  begins with a dot and links are left out. Later looks read only files whose time or length changed. First look off the
  thread that reads the program's lines; a command that ends before it is done waits for it.
- `Session::saved(path, text)`: Olivine wrote the file itself. It is no change of the agent, so that Undo never takes
  back what the user typed.
- A file that is not UTF-8 has no change. A rename is a deleted and a new file.

**Claude Code.** Measured with 2.1.358. The program runs in the vault folder with

`-p --input-format stream-json --output-format stream-json --include-partial-messages --verbose
--permission-prompt-tool stdio --permission-mode <default|acceptEdits> --setting-sources user
--append-system-prompt <text> [--model <id>] [--resume=<session>]`

- `-p` is what opens the two-way channel; the process takes messages until its stdin closes. `CLAUDECODE` is removed
  from its environment.
- **`--setting-sources user` is a security rule.** Without it, a `.claude/settings.json` or `.mcp.json` inside a vault
  starts programs with no question, and a vault can come from somebody else. No option may bring them back.
- The system prompt text is one constant, the same in every start, so that the prompt cache holds: the folder is an
  Olivine vault of Markdown notes; name a note as `[[Name]]`; read `CLAUDE.md` or `AGENTS.md` in the folder first when
  there is one. What changes (open note, selected lines, time) goes into the message, never there.
- To the program, one JSON per line: `{"type":"user","message":{"role":"user","content":[{"type":"text","text":…}]},
  "parent_tool_use_id":null}`; `{"type":"control_request","request_id":…,"request":{"subtype":…}}` with `initialize`
  (first line of every process; the answer has `models`), `interrupt`, `set_permission_mode` (`mode`), `set_model`
  (`model`), `get_context_usage` (the answer has `percentage`; asked after each turn).
- From the program: `system/init` (`session_id`), `stream_event` (`text_delta`), `assistant` (`tool_use` blocks), `user`
  (`tool_result` blocks, and `tool_use_result`), `control_request` `can_use_tool`, `control_cancel_request`,
  `control_response`, `result`. A line that is no JSON or of an unknown type is passed over. A message with a
  `parent_tool_use_id` belongs to a helper of the agent: its text is not shown, its steps are.
- The answer to `can_use_tool` is `{"type":"control_response","response":{"subtype":"success","request_id":…,
  "response":{"behavior":"allow","updatedInput":<the input>}}}` or `{"behavior":"deny","message":…}`. For the tool
  `AskUserQuestion` the input gets `answers`: the text of each question to the label, several joined by ", ".
- `result` with `terminal_reason` `aborted_streaming`, or any error result after our `interrupt`, is `Stopped`.
- `Change` comes from `tool_use_result`: `filePath`, `originalFile` (`null`: new), and the file read at that moment. The
  text before keeps the line endings of the file on disk. A tool result without these fields has no change.
- **Finding the program.** The configured path; else the `PATH` of the app; else the `PATH` of the user's login shell
  (Unix, 5 s at most) and the usual folders (`~/.local/bin`, `/opt/homebrew/bin`, `/usr/local/bin`,
  `%USERPROFILE%\.local\bin`, `%APPDATA%\npm`). An app started from the Dock has a `PATH` without them. The process
  gets the `PATH` the program was found with. A path inside the vault is never taken.
- Nothing of the conversation, of the account in the answer to `initialize`, or of the environment is logged.

**Codex.** Measured with 0.177.1. The program is `codex app-server`: JSON-RPC lines without the member `jsonrpc`. The
recording `codex-stream.jsonl` has every message below ("> " to the program, "< " from it, several processes).

- Start: `initialize {clientInfo: {name, title, version}}`; after its answer the notification `initialized`, then
  `model/list {}` (`data[]` with `id`, `displayName`) and `thread/start {cwd, approvalPolicy, sandbox,
  developerInstructions, model?}`, or `thread/resume` with `threadId` for a conversation opened again. The id of the
  answered thread is `Started`. `developerInstructions` is the constant text of the system prompt of Claude Code.
- A message: `turn/start {threadId, input: [{type: "text", text}], approvalPolicy, sandboxPolicy, model?}`. It waits in
  the driver until the thread is there. Every turn names policy and sandbox, so a change of rights or model needs no
  message of its own; "Default model" is the one the thread started with.
- **Rights are a security rule.** `approvalPolicy` is always `on-request`. "Ask first": sandbox `read-only`
  (`{"type": "readOnly", "networkAccess": false}`): reading runs, every write asks. "Edit freely": sandbox
  `workspace-write` (`{"type": "workspaceWrite", "networkAccess": false}`): writes inside the vault run, also those of a
  command, everything else asks. "Auto": the sandbox of "Edit freely", and `approvalsReviewer` is `auto_review`, a
  reviewer of Codex that answers in place of the user; else it is `user`. All are sent always, so that no configuration
  file decides them. In Claude Code the three are the modes `default`, `acceptEdits` and `auto`; with `auto` a reviewer of
  Claude Code checks the commands. The rights chosen last are the start of every new conversation (`agent_window.rights`), and so are
  the agent, and for each agent the model and the level (`agent_window.chosen`: `{"agent": "codex", "codex": {"model":
  "…", "effort": null}}`); a model the program no longer names is left out;
  before a choice it is "Auto" for the two programs with a reviewer and "Edit freely" for notagent-lite.
- Requests of the program have `id` and `method`. `item/commandExecution/requestApproval` (`command`, `reason`) is
  `Run`; the shell around it (`/bin/zsh -lc '…'`) is taken off only when that is certain, else the whole line is shown.
  `item/fileChange/requestApproval` has only `itemId`: the changes are in the `item/started` before it. Both are answered
  with `{"id": …, "result": {"decision": "accept" | "decline"}}`; never `acceptForSession`. `item/tool/requestUserInput`
  is `Questions`, answered with `{"answers": {<question id>: {"answers": [labels]}}}`. Every other request is refused at
  once: `mcpServer/elicitation/request` with `{"action": "decline"}`, the rest with a JSON-RPC error. None may hang.
  `serverRequest/resolved` for a request that is still open is `Withdrawn`.
- Items: `commandExecution` (`Run`; one whose `commandActions` are all `read` or `search` is `Read` or `Search`),
  `fileChange` (one step per file: `Edit`, `Write` for `add`), `webSearch` (`Web`), `imageView` (`Read`), `mcpToolCall`,
  `dynamicToolCall`, `imageGeneration` and `collabAgentToolCall` (`Other`); every other item is no step.
  `status` `completed` is ok; `declined` and `failed` are not. `reasoning`, `userMessage` and `agentMessage` are no steps.
- `fileChange.changes[]`: `kind.type` `add` (`diff` is the whole text), `delete`, `update` (`diff` is unified hunks,
  `move_path`). The text before is read at `item/started`, before the program writes; the text after is the hunks
  applied to it. A hunk that does not fit gives no change. A change of several files asks once: `Request` shows the first
  file, or `Other` with the list of paths when there is more than one.
- `item/agentMessage/delta` is `Text`, a new `agentMessage` item `TextBreak`. `thread/tokenUsage/updated`: `Context` is
  `last.totalTokens` of `modelContextWindow`. `turn/completed`: `status` `completed`, `interrupted` (`Stopped`), `failed`
  (`error.message`). Stop is `turn/interrupt {threadId, turnId}`.
- An error answer to `thread/start`, `thread/resume` or `turn/start` ends the turn as `Failed`.

**notagent-lite.** Measured with 0.1.9. The program is `notagent-lite --mode rpc --no-trust -e <extension>
--append-system-prompt <text> [--session-id <session>]`: JSON lines with `type`. The recording is
`notagent-stream.jsonl`.

- **It never asks by itself, so an extension of ours does: a security rule.** The file `notagent-ask.mjs`, compiled in,
  is written into `StartOptions::data` at every start (`args` does it; an empty `data`, one inside the vault, or a failed
  write is an error and nothing starts). On the event `tool_call` it lets `read`, `grep`, `find` and `ls` through, with
  "Auto" every tool, with "Edit freely" also `edit` and `write` inside the working folder after links are followed, and
  asks for everything else
  with `ctx.ui.confirm("olivine-approval", <JSON of id, tool, input>)`. No answer, a refusal or an error blocks the call.
- **No message goes out before the extension answered.** After the start the driver asks `get_commands`; only when the
  command `olivine-rights` is there with `source` `extension` are waiting messages sent. Else the turn is `Failed` with
  "notagent-lite did not load Olivine's approval extension". An `extension_error` of our own
  extension (`extensionPath`) fails the turn in the same way.
- `--no-trust` is a security rule too: settings, hooks and extensions inside a vault are never loaded.
- Start: `get_state` (`sessionId` is `Started`), `get_commands`, `get_available_models` (`Model::id` is
  `provider/id` split at the first `/`), then the wanted `set_model {provider, modelId}` and the rights: a `prompt` with
  `/olivine-rights ask` or `/olivine-rights edit`, answered with `disposition` `handled`: no turn.
- A message is `prompt {message}`; one that begins with `/` and no known command gets a space in front. Stop is
  `abort`. An answer with `success: false` to a `prompt` ends the turn as `Failed`.
- `extension_ui_request`: `confirm` with the title `olivine-approval` is a request, answered with
  `{"type": "extension_ui_response", "id", "confirmed"}`; `select`, `input`, `editor` and other `confirm`s are
  `Questions` or `Other`; `notify` is a `Notice`; the other methods without an answer are passed over.
- Steps from `tool_execution_start` and `_end` (`toolCallId`, `toolName`, `args`, `isError`): `read`, `edit`, `write`,
  `grep`/`find`/`ls` (`Search`), `bash`/`powershell` (`Run`), others `Other`. `path` is relative to the vault. For `edit`
  (`edits[{oldText, newText}]`) and `write` (`content`) the text before is read when the call starts, the text after is
  worked out for the request, and read from the file at the end of the call.
- `message_update` with `text_delta` is `Text`, `text_start` after an earlier text `TextBreak`. `agent_settled` ends the
  turn (`aborted`: `Stopped`); a turn whose last message has the stop reason `error` is `Failed` with its text. After it
  `get_session_stats` gives `Context` (`contextUsage.percent`).

**Conversation.** A message while a turn runs waits in the queue and goes out alone when the turn ended with `Done`. After
`Stopped` or `Failed` the queue stays and waits for the user. The text that is sent is the attached parts in a block
`<olivine-context>` (path, and for lines their numbers and text), then the message; the conversation shows the message
and the names. The title is the first line of the first message. An open request ends with its
turn. When the program ends during a turn, the turn is `Failed` with the last line of its error output, and the next
message starts it again with `resume`. A conversation that is loaded with a turn that never ended (the app was killed)
gets that turn as `Stopped`. A path is inside the vault when it is so after symbolic links are followed. Only regular
files are read for a `Change`.

### olivin-agent-view (gpui)

```rust
pub struct AgentView { /* Conversation, Option<Session>, the input, one reading editor per answer */ }
pub enum AgentViewEvent { OpenLink { target: String, new_tab: bool }, OpenUrl(SharedString), BeforeSend, Undo { turn: usize }, Changed }
impl AgentView {
    pub fn new(conversation: Conversation, host: Host, window: &mut Window, cx: &mut Context<Self>) -> Self;
    pub fn conversation(&self) -> &Conversation;
    pub fn attach(&mut self, attached: Vec<Attached>, cx: &mut Context<Self>);
    pub fn close(&mut self, cx: &mut Context<Self>);
}
```

- `Host` holds what the app knows: the vault folder, the app's own folder for a file a program needs, the models of
  each agent, the agents that are on with their programs, and how a session is
  started (a function, so that a test puts a scripted one in its place).
- Look: `docs/design.md`, "Agent window". The answer is drawn by `Editor` in `Mode::Reading`. What the agent writes is
  text of a stranger: it loads no picture from the web, and a link opens only after a click.
- Nothing allows a request but a click on "Allow". No key does it, and no request is answered by closing its view:
  closing denies it.
- The agent is chosen in a menu, as the model and the rights are. Choosing another one takes its list of models.
- Text of the agent and the input are drawn by an editor without its own background and without the room around the
  text (`Editor::set_bare`): nothing of an editor covers what stands beside it, to the eye or to the mouse.
- A long conversation stays fluid: only what is on the screen is laid out, `Text` events are drawn at most once a
  frame, and a diff and its counts are worked out once per change, not in every frame.
- An answer has exactly the height of its text: `Editor::content_height` of the last frame, an estimate only before the
  first one. Nothing of an answer is cut off.

### olivin-editor: a bare editor and the height of a text

`Editor::set_bare(&mut self, bare: bool, cx)`: the editor paints no background and keeps no room around its text; its
text starts at its own top left corner. Off by default.

`Editor::content_height(&self) -> Option<Pixels>`: how high the whole text was in the last frame, without the room the
editor keeps around it; `None` before the first frame.

### olivin (the app): the agent window

- **Settings.** The page "Agents" starts with a card "Agent window": one row per agent in `AgentKind::ALL` with its
  name, a switch, and below it the program that was found with its version, or "Not found on this computer" in `error`;
  while the switch is on, a row "Program" with a text field (empty: found automatically). **Every agent is off until the
  user turns it on.** The page is there also without a profiles file; the cards of the agent API are not. App setting
  `agent_window`: `{"claude-code": {"on": false, "program": ""}}`, one entry per agent. The agent API can neither read nor change it: an
  agent must not turn an agent on or name a program to start.
- **Places.** A panel `PanelKind::Agent` (right side by default, name "agent", title "Agent") and a tab
  `Target::Agent(u32)`. Both, the ribbon button (`agent`, `ribbon-agent`, icon `Lightbulb`) and the commands are there
  only while an agent is on. With none on, `agent:open` opens the settings page "Agents".
- **Commands:** `agent:open` ("Agent: Open"), `agent:new` ("Agent: New conversation"), `agent:open-tab` ("Agent: Open
  conversation in a tab"), `agent:ask-selection` ("Agent: Ask about the selection"), `agent:stop` ("Agent: Stop").
- The workspace holds the open conversations. An open panel always shows one, a new empty one when there is none (after
  a start of the app, after the last one was closed); "New conversation" leaves the others open,
  and the menu at the title lists them. "Close conversation" ends the process and keeps the history.
- **What goes along.** The open note, and the selected lines when there are any, are chips. They follow the active tab and
  its selection while the user writes, for every message anew; a chip the user took away stays away until the message is
  sent. A note goes along again only when it is not the one of the message before.
- **Models.** The list the program gave last is kept per agent beside the history, so that a model can be chosen before
  the first message. An agent that is on and has no list yet is asked once (`olivin_agents::models`): its program starts
  without a message, names its models and is closed.
- A tab has the same head as the panel, and its title is the title of the conversation.
- `BeforeSend` saves every open note first, so that the agent reads what the user sees. Changes of the agent arrive
  through the watcher of the vault, as every change on disk.
- **Undo** puts back every file of the turn inside the vault, from the last change to the first: with the guarded write
  (`Vault::replace`) and only when the file still holds what the agent wrote; a new file goes the way of deleted files.
  A file that has changed since stays, and the notice names it. Files outside the vault, and what a command changed,
  are not undone; the notice says so when the turn had such a step.
- **History.** One folder per vault below the app's data folder, beside the snapshots; never in the vault. Saved after
  each turn. The button `History` lists them, newest first; a conversation opened from there starts no process until the
  next message.
- Turning an agent off closes its conversations. Tabs are not restored after a restart.

## Stage 21: connecting, shapes, mind maps and better ink on whiteboards

The file stays JSON Canvas 1.0. What the format does not have stands in fields of its own, which every other app keeps
or ignores: `styleAttributes` with the names and values of the Obsidian plugin Advanced Canvas (`olivin_canvas::Shape`,
`Dash`, `Way`), `olivinBranch` on a link, `olivinMindMap`, `olivinFolded` and `olivinHidden` on a card.

**Tools** (`olivin_whiteboard::Tool`): `Select` V, `Connector` L, `Shape(Shape)` S, `MindMap` M, `Pen` P,
`Highlighter` H, `Eraser` E; the commands `canvas:tool-connector`, `canvas:tool-shape`, `canvas:tool-mind-map` beside
those of stage 18. Escape goes back to `Select`. `Shape` and `MindMap` go back by themselves after one card, the others
stay. A read-only board has only `Select`.

**Connecting.**
- Ports show on the selected card and on the card under the pointer. A drag from a port draws a link; every kind of card
  can be an end: text, note, picture, web page, group, drawing.
- With `Connector` a drag from anywhere on a card draws one. A press on the empty board does nothing.
- The card under the pointer is marked while the link is drawn. Let go within 12 view pixels of a port of it, the link
  ends at that side; anywhere else on it, the side stays open (`to_side: None`) and follows the cards. A link drawn with
  the tool has no fixed side at its start either. Let go on the empty board, a text card is made there and linked, and
  its text is written at once. Let go on the card it began at: no link, and a click on a port
  selects its card.
- A second link between the same two cards in the same direction is not made; the one that is there gets selected.
- "Connect" in the bar over two or more selected cards links the first with the second, the second with the third.
- "Line" in the bar over selected links sets the stroke and the way of all of them, one undo step. The hit test, the
  middle where the label stands, the arrowheads and the handles follow the way. `Square` leaves both cards straight out
  of their sides and has only right angles.

**Shapes.** A drag with the tool makes a card of the shape in the drawn area (shift: equal sides), at least
`MIN_NODE_SIZE`; a press without a drag one of 160 by 100 (ellipse and diamond 160 by 120) with its middle there. The
card is selected and its text written at once. "Shape" in the bar over selected text cards changes all of them, one undo
step. A shape keeps its text, colour and links. The tool remembers the last shape while the app runs.

**Mind maps** (`olivin_canvas::mindmap`, no gpui):
```rust
impl Edge { pub fn is_branch(&self) -> bool; pub fn set_branch(&mut self, branch: bool); }
impl Node { pub fn is_mind_root(&self) -> bool; pub fn mind_folded(&self) -> bool; }
impl CanvasDoc {
    /// The card is in a mind map: the root made as one, or a card with a branch above it.
    pub fn in_mind_map(&self, id: &str) -> bool;
    /// The parent of every card that has one, from one look at the links.
    pub fn mind_parents(&self) -> HashMap<&str, &str>;
    /// The mark `olivinMindMap` of a root.
    pub fn set_mind_root(&mut self, id: &str, root: bool);
    pub fn mind_root<'a>(&'a self, id: &'a str) -> &'a str;
    pub fn mind_parent(&self, id: &str) -> Option<&str>;
    /// From top to bottom, by the middle of the cards; of a root first those at the right.
    pub fn mind_children(&self, id: &str) -> Vec<&str>;
    /// All cards under the card, without it.
    pub fn mind_branch(&self, id: &str) -> Vec<&str>;
    /// A card under `parent`, after `after` or as the last one. `None`: no such card.
    pub fn add_mind_child(&mut self, parent: &str, after: Option<&str>, text: &str) -> Option<String>;
    /// Hangs a card with its branch under another one. False for a card of its own branch.
    pub fn move_mind_card(&mut self, id: &str, parent: &str, before: Option<&str>) -> bool;
    pub fn mind_folded(&self, id: &str) -> bool;
    pub fn fold_mind_card(&mut self, id: &str, folded: bool);
    /// Puts the whole tree of `id` in order; its root stays where it is.
    pub fn layout_mind_map(&mut self, id: &str);
}
```
- A tree is what the branches (links with `is_branch`) make. A file may hold anything: of two branches into one card the
  first counts, a ring is cut where it closes, a branch to a missing card is ignored; no function loops or fails.
- Layout: the root stays. Children stand 60 from the side of their parent, one under the other 16 apart, 28 apart at the
  root; the block of the children has its middle at the middle of the parent; two branches never overlap, whatever size
  their cards have. A child of the root is at the left when its middle is left of the middle of the root; everything
  below follows its side. A new child of the root goes to the right. A folded branch takes the room of its card only.
- A branch has `fromSide` and `toSide` by its direction, `toEnd` `none`, and the colour of its branch.
- In the view, with one selected card of a mind map: Tab adds a card under it, Enter one after it (at the root: under
  it), the arrow keys go to the parent, the children, the card above and below; the new card is written at once. While it
  is written, Enter ends the writing, Tab ends it and adds a card under it, shift-enter makes a line. Tab on a selected
  text card outside a mind map makes it a root and adds its first card, as one step. The view follows a new card. With no use for a key the board goes on as before: Enter writes the
  selected card. A new card that stays empty goes again when its writing ends.
- A card is as big as its text: up to 280 wide, then it wraps, at least 80 by 40, more where its shape needs it; measured when its writing ends.
  The width the user gave by a handle stays (`olivinWidth` in the file): the text wraps at it, and only the height is measured.
- `MindMap`: a press on the empty board makes a root "Central topic", its text written at once and selected as a whole;
  a press on a text card makes this card a root.
- Moving a card takes its branch along. Let go over a card of a mind map (not of its own branch), it hangs under that
  one; let go at the other side of the root, it changes the side; let go between its brothers, it takes that place; else
  it goes back into order. A root moves the whole map. A single text card let go over a card of a mind map joins it.
- Removing a card removes its branch; the rest is put in order. Every one of these is one undo step.
- A hidden card is not painted, not hit, not selected by a box or by "select all", and its links are not painted.

**Ink.**
- A stroke is smooth. While it is drawn it looks as it will look when it is done. The file holds a smooth stroke as
  `M`, `L` and `Q`, which every program that shows SVG draws alike; a file with only `M` and `L` stays as it is.
- The end of a stroke does not jump, and a corner the hand made on purpose stays a corner.
- Shift held: a straight line from the start to the pointer, at steps of 45 degrees when it is within 5 of one.
- Strokes that belong together go into one drawing: a new stroke goes into the drawing it touches, else into the nearest
  one within 80 view pixels of its box, but only into drawings that were begun or continued since the tool was chosen.
  Else it makes a new one.
- A press without a movement of 3 view pixels makes a dot in such a drawing and otherwise nothing: no card, no file, no
  undo step.
- A drawing is hit only within 8 board units of its ink, or anywhere in its box while it is selected. Cards behind a
  drawing stay usable.


## Stage 22: widgets (olivin-widgets, olivin-web-view, olivin-agents, olivin-agent-api, olivin)

A widget is a small tool an agent writes for the user: a tracker, a checklist, a form, a chart. It is a file of the
vault, runs in a tab or in a note, keeps what the user enters, and is used again. The idea comes from the HTML widgets
of Pi Roam (MIT, `apps/roam/plugins/html-widgets`): one HTML document in a sandboxed frame, one JSON state that
outlives its versions, every version kept, errors that go back to the agent. Different here: files of the vault instead
of a server, no network, one user, several states for one widget.

**An agent must be there.** Making and changing widgets needs an agent that is on and whose program is on this computer
(`Workspace::agents_ready`). Without one the app offers no new widget and says what is missing. A widget that is in the
vault opens and works without an agent.

**Files.**

| File | What it is |
|---|---|
| `Widgets/Trip.widget` | The widget: one whole HTML document, written by the agent. A widget works in any folder; `Widgets` is where new ones go. |
| `Widgets/Trip.widget.json` | Its state, written by the app and by agents: `{"default": {…}, "Lisbon": {…}}`. Made with the first change. The member `default` is the state of the tab and of `![[Trip.widget]]`; `![[Trip.widget#Lisbon]]` uses `Lisbon`. |
| `<data folder>/widget-versions/<vault id>/` | Every version, a store of `olivin_vault::Snapshots` that is never pruned; beside the snapshots, outside the vault. |

A state file that is no JSON object of objects is never written over: the widget is shown with a sentence instead of
its content until the file is repaired. A widget may have any size.

### olivin-widgets

No gpui, no window, no file access. `lib.rs` has the model: `is_widget`, `state_path`, `widget_of_state`, `States`, `Op`,
`Message` (from the page), `Look`, `GUIDE`. `shell.rs` has the page: `shell()`, `Post` (to the page), `script(&Post)`.

**The shell.** One constant HTML page, the same for every widget. It holds one `<iframe sandbox="allow-scripts">` whose
document is the bridge, the base style and then the widget's own HTML; a doctype of the widget stays in front, so that
the page is not in quirks mode.

- **Sealed off.** The Content Security Policy of the shell and of the frame: `default-src 'none'`; scripts and styles
  inline and `'unsafe-eval'`; pictures, media and fonts `data:` and `blob:`; workers `blob:`;
  connections `data:` and `blob:`. No address of the network (the app fetches for the widget: Stage 23), no
  frame in the frame, no form action, no base. The frame is not `allow-same-origin`: it cannot read the shell. The widget
  can send any message a bridge can send, so nothing a message does may need trust. WebRTC, which a policy does not reach,
  is taken out by the bridge, and the native view loads one frame for each widget it opens and none that a widget makes
  itself (Windows: the web view does not ask for frames, so a frame in the frame runs there, without the bridge).
- **`olivine`**, frozen, is there before the first script of the widget:
  - `state.value` (`undefined` until loaded), `state.get()` (a promise), `state.watch(fn)` (calls `fn(state)` at once when loaded and after
    every change; gives a function that ends it), `state.change(fn)` (`fn` gets a draft; what it changed is shown at once
    and sent as ops; the promise is fulfilled when it is saved, and rejected and taken back when it is refused).
  - A change is what differs between the draft and the state before: a member that is new or different is a `set`, one that
    is gone a `delete`, objects are compared member by member, an array counts as one value. Changes that wait for their
    answer stay on top of a state that comes in.
  - `send(value)`: a promise, fulfilled when the value stands in the message field of the agent.
- `console.error`, uncaught errors, rejected promises and resources the policy blocked become `Error`, 2,000 characters at most.
  WebKit tells "Script error." only for a script that throws while the widget loads; for one that does not parse the bridge
  finds the reason.
- `Height` when the height of the content changes, measured so that it also gets smaller. `Wheel` for a wheel that nothing
  in the widget scrolls.
- The base style: the variables of `Look` (`--background`, `--surface`, `--control`, `--border`, `--text`, `--text-muted`, `--accent`,
  `--error`, `--font`), `color-scheme`, the font at 14 px, the text and background of the app, a margin of 16. `Post::Look`
  changes them without a reload.
- `Post::Place`: in a note only a part of the widget may be seen. The native view covers that part, and the shell moves the
  frame inside it, so that the widget is cut and not squeezed.

### olivin-web-view: the frame of a widget

`WidgetFrame` (`widget.rs`) is an entity beside `WebView` and shares with it the native view, the three-way rule of being
shown, the place and the stand-in. Its API stands in the file.

- The native view is made when the frame is painted the first time while it may be shown: a note with ten widgets does not
  start ten pages at once.
- Its page is `shell()`. It loads nothing else: every navigation, new window and download is refused. `WebView` gets none
  of this: a web page still has no way to send a message to the app.
- The frame keeps the HTML, the look and the state it was given last and posts them after `Ready`; `open` with other HTML runs
  the new one, `open` with the same HTML does nothing.
- It keeps `Ready`, `Height` and `Answer` for itself (`height()` changes with `cx.notify()`), and emits the other messages.
- The stand-in of a widget has no address: `Extensions` and the reason there is no native view.
- With the feature `test-support` a frame has no native view; `WidgetFrame::posts` gives what was posted, and
  `WidgetFrame::receive` takes a message as from the page.

### olivin (the app): the documents

`widgets.rs`. One document per widget file, made with its first frame, gone with its last: the HTML, the `States`, the
errors, the frames with the name of their state.

- **The file changes** (an agent, another program, a restored version): every frame runs the new HTML; the errors are
  cleared; the state stays. **The state file changes** from outside: every frame gets the new state, nothing runs again.
- **A change of the page** goes into `States`, then to every frame with the same state name, then `settle`. The state file is
  written at most 500 ms after the first change that is not written, at `save_all`, and before the last frame goes. A state file
  that changed on disk since it was read is not lost: the ops that wait are applied to the new text.
- **Look** from `theme(cx)` and the font of the interface, for every frame whenever they change.
- **Versions.** The text of a widget is kept in the store when its document is made and when the file changes; the same
  text twice in a row is one version. The oldest is version 1.
- **Moving** a widget moves its state file and its versions; **deleting** it deletes its state file the same way (trash or not);
  the versions stay.
- A `Send` goes to `ask_agent` as `From the widget Trip:` and the JSON; without an agent that is ready it is refused with
  "No agent is on". A `Wheel` scrolls the note a widget stands in and does nothing in a tab.

### olivin (the app): the tab

`TabKind::Widget(WidgetTab)`, target `Target::File`. Look: `docs/design.md`, "Widgets".

- The bar steps through the versions; an older version is run read-only for its data (`Change` is refused with "This is an
  older version") and has a button "Restore", which writes its text to the file as the newest version.
- With errors: their count; a click opens the list, with "Ask the agent to fix it": `ask_agent("Fix the errors of this
  widget.")`. "Change" is `ask_agent("Change this widget: ")`. Both only while `agents_ready()`.
- The menu: "Insert into note", "Duplicate", "Clear saved data" (a second click clears the state `default` and writes),
  "Delete".

### olivin (the app): in a note

`widget_embed.rs`. `![[Trip.widget]]` shows the widget in the note, as high as its content; 240 until the
height is known. Over it a bar with its name, and the name of its state when it has one; a click on the name opens the tab.
The frame of a link stays while the note is edited around it. The editor answers equal links once: the same
widget with the same state twice in one note has one frame, seen at the last of the two places; a state name of its own
gives the second one a frame. In a page preview, on a whiteboard, in slides and in a
printed note a widget is its name.

### olivin (the app): the library

`widgets_panel.rs`, the panel "Widgets" at the left, there while `Workspace::widgets_on()`.

- All widgets of the vault by name, a field that filters them, for each: open (click; with the secondary key in a new tab), "Insert into
  note", and the menu with "Open", "Insert into note", "Duplicate", "Delete".
- "New widget" (`widget:new`, also in the head of the panel): `ask_agent("Make a widget: ")` in a new conversation. Without an
  agent that is ready: the settings page "Agents", and the notice "An agent makes the widgets: install Claude Code, Codex
  or notagent-lite and turn it on here".
- "Insert into note" writes `![[Name.widget]]` (or the link format of the settings) on a line of its own at the caret of the note that is active
  or was active last; without one, a notice.
- "Duplicate" copies the HTML to a free name in the same folder, without the state, and opens the copy.

### olivin (the app): with the agent

`widget_agent.rs`. `ask_agent` shows the panel with its conversation and puts the text behind what is written there; nothing is sent
by itself, because a widget may come from somebody else's vault. A widget that a running turn made (`AgentViewEvent::Edited`, `Changed`) is shown once, in a tab
at the right when the active tab is the conversation, else in the focused group. The active widget goes along as
`Attached::Widget` with its errors.

The system prompt of all three agents holds `olivin_widgets::GUIDE` after its first lines, the same text in every start.

### The agent API

`widgets.errors(path)`: `{"errors": ["…"]}`, empty also when the widget is not open. `widgets.run(path, code)`: runs the body of an async
function in an open widget and answers `{"value": …}`; `failed` when it throws, when no place shows the widget, or after 25 seconds
(the server gives up a call after 30).
Files are read and written with `files.*`. The skill has the guide as `skills/olivine/widgets.md`, the same text as `GUIDE`.

## Stage 23: the internet for widgets (olivin-widgets, olivin-web-view, olivin)

A widget may use the internet when the user says so: a price, the weather, a feed. The user is asked **once for each widget**,
at its first request, and never again.

- **The app fetches, not the page.** The policy of the page stays as it is. `fetch` in a widget is a function of the bridge:
  it hands the request to the app (`Message::Fetch`) and makes a real `Response` of the answer (`Post::Fetched`). So a widget
  needs no permission of a server (CORS), and the cookies and logins of the user are never sent.
- **`fetch` in the page** takes what the browser's takes: an address, a `URL` or a `Request`; `method`, `headers`, `body` as text,
  `URLSearchParams`, `Blob`, `ArrayBuffer` or a typed array (`FormData` too, through a `Response`), `signal`. A status of 400 is an answer, not an error. It
  rejects with a `TypeError` and the sentence of the app. `data:` and `blob:` addresses go to the browser's own `fetch`. A
  picture of the internet is a fetched `blob()` with `URL.createObjectURL`. `XMLHttpRequest`, `WebSocket` and `EventSource` stay blocked.
  A body is 512 KB at most.
- **The question.** The first request of a widget that was never answered waits, and every frame of the widget shows a row
  under its bar: "Bitcoin wants to use the internet (api.coinbase.com)", "Allow", "Don't allow". The answer counts for the
  widget, for every address and every later version; all waiting requests go on or are refused with "The internet is not
  allowed for this widget". The menu of the tab has "Allow internet" / "Block internet" for a change of mind.
- **The answer is kept outside the vault**, in `<data folder>/widget-internet/<vault id>.json` as `{"Widgets/Bitcoin.widget": true}`,
  so that a widget in a vault from somebody else cannot bring its own permission. It moves with the widget and goes with
  it when the widget is deleted.
- **What is refused, also when allowed:** anything but `https:`; an address with a name and password in it; an address on this
  computer or in the local network, by its text and by what its name resolves to, for each redirect again; the headers
  `Host`, `Cookie`, `Content-Length`, `Connection` and `Proxy-*` are left out, and `Set-Cookie` is not handed on.
- **Limits:** an answer may have any size; 5 redirects, 300 seconds without a byte (as in a browser), 6 requests of a widget at the same time (more wait). A
  redirect to another host loses the `Authorization` header. A request ends when its frame is gone.

## Stage 24: widgets in the background, and their alerts (olivin-widgets, olivin-web-view, olivin)

A widget that watches something (a price, a feed, a timer) runs on while nobody looks, and tells the user when it matters.

### In the page

- **`olivine.alert(alert)`**: a text, or `{title, text, key}`. A promise, fulfilled when the alert stands in the list of the bell, rejected
  with a sentence. A new alert with the key of an older one of the widget with this state takes its place; without a key the text is the key.
  The texts stay whole; an empty text is an error of the page.
- **`olivine.background(on = true)`**: a promise, fulfilled when the widget runs in the background (or no longer does), rejected
  with a sentence when the user does not let it. A widget calls it each time it starts; it may call it from any place, without a click.
- An older version of a widget gets both refused with "This is an older version".

### In the background

`widget_background.rs`. "Background" means: Olivine is open with this vault, and no tab and no note shows the widget. When the window
is closed, nothing runs.

- **One frame.** What runs is a widget with one of its states: `Widgets/Bitcoin.widget` with `default`. The workspace holds its frame, so
  that it lives when the tab or the note that made it goes, and gives the same frame to the next tab or note that shows
  this widget with this state: it goes on where it was and is not loaded anew. A second place that shows it at the same time gets
  a frame of its own. So there is never an unseen second copy that asks the internet or alerts twice.
- **What is kept**, outside the vault, in `<data folder>/widget-background/<vault id>.json`: `{"Widgets/Bitcoin.widget": {"default": "on"}}`, where `on` is a
  widget that asked and runs, `more` one that the user let run beyond the limit, `off` one that the user stopped or refused. A widget in
  a vault from somebody else runs in the background only after it was opened here once.
- **At the start** of the workspace the widgets with `more`, then those with `on` up to the limit, are started without a tab
  (`WidgetFrame::start`), one per frame of the window, so that the window opens as fast as before. Each one that the limit
  leaves out stands in the bell: "Does not run in the background: 6 other widgets do" (key `olivine-background`).
- **The limit** is the setting `max_background_widgets` (6, any number from 0 on; page "General"). It counts every widget that runs in the background, also
  while it is seen. A widget that asks while the limit is reached does not run in the background yet, and a warning
  asks the user, in the row under the bar as the question for the internet: "6 widgets already run in the background. Let Bitcoin run too?", "Don't
  allow", "Allow". The answer is kept (`more`, `off`), so it is asked once for each widget. A smaller limit stops nothing that
  runs; it counts at the next start. When both questions wait, the internet comes first.
- **The menu of the tab**: "Run in background" / "Stop running in background". "Run" by the user needs no question. A widget that the user stopped gets its next
  `background(true)` refused with "The user does not let this widget run in the background".
- It moves with the widget and goes with it when the widget is deleted. A widget whose file changes runs the new text. A frame that comes
  back from a tab with an older version runs the newest again.
- In the panel "Widgets" a widget that runs in the background has a mark.
- The native view of a widget has the background throttling of the web view turned off: without that a hidden widget stands still at once
  (measured 2026-12-26 on macOS 26.5). With it, timers of a hidden widget run in steps of about 2 seconds.

### The alerts

`widget_alerts.rs`.

- **The bell** (`alerts-toggle`) stands in the window header at the right, left of the button for the right dock, always. While
  there are alerts that were not seen, it shows their number.
- **A click**, or the command `widget:alerts`, opens the list over the content, newest first: the title of the alert (else the name of the widget), the text, the
  name of the widget when the title is another, and when it was. Opening the list counts as seen: the number goes; the rows that were new keep a mark until
  the list closes. A click on a row opens the widget (a state of its own: the first note that shows it, else the widget) and
  closes the list. Each row has a cross under the pointer; "Clear all" at the head. Escape and a click outside close it.
- **A new alert** also stands in the status bar: "Bitcoin: Above $60,000". The same alert again (same key and text) while it is not seen changes only its
  time and is not told again.
- **Kept** outside the vault in `<data folder>/widget-alerts/<vault id>.json`, all of them, until they are cleared. They move with the
  widget and go with it.
- The text is the text of a stranger: drawn as plain text, no link, no picture.

## Stage 25: pictures in the agent window (olivin-agents, olivin-agent-view)

- **In.** A picture comes in by paste, by a drop anywhere on the agent window (not only on the field), and by the button `Add` in the last row of the
  input, which opens the file dialog for several files. All three agents take them.
- **What is made fit:** PNG, JPEG, GIF and WebP go as they are when they have 5 MB and 2,000 px a side at most. A larger one is made smaller, and TIFF and BMP
  (what macOS puts on the clipboard) become PNG; the result stands below `Host::data`. An SVG, an animation over the limit or a file that cannot
  be read is refused with a sentence that names it. All of it off the main thread.
- **Shown, not named:** a picture that waits in the input is a small picture with its cross; in the message it stands under the text. The
  same for a picture of a message in the queue.
- **What the agent shows:** a picture in the answer (`![](Attachments/plot.png)`, `![[plot.png]]`, an absolute path) is drawn when it is a file of the vault or below
  the folder of the session or `Host::data`; any other local file and every address of the web stays a link. A step that gave pictures (`Step::pictures`) has them under its
  row, also while the steps are folded: a screenshot, a picture it read, one it made.
- **A click** on a picture shows it large over the agent window, as large as fits; a click or Escape closes it.
- **From the programs** (`Event::Picture`): Claude Code: the blocks `image` in the `content` of a `tool_result`. Codex: `imageView` (`path`), `imageGeneration` (`savedPath`, else
  `result` as base64), and the `image` contents of the result of `mcpToolCall` and `dynamicToolCall`. notagent-lite: the `image` contents of the result of a tool. All of them. The session writes bytes to `<StartOptions::data>/pictures/`, named by the hash of the bytes, before the event leaves it; a picture that cannot
  be read is left out without an error.
- **Kept:** the history has the paths. A file that is gone is drawn as its name.

## Stage 26: the functions that were left out

Every section below replaces the line "Not built" or "Not in the set" of the section it names. A worker leaves nothing of it
out: what cannot be built is reported with its reason, and stays on the list. Sources: the documentation of Obsidian and of the
plugin a section names, and for Vim its own help (`/usr/share/vim/vim91/doc` on macOS, <https://vimhelp.org>).

### Vim keys, the second set (olivin-editor, F14)

Each command does what `index.txt`, `motion.txt`, `change.txt`, `insert.txt`, `repeat.txt` and `cmdline.txt` say, with a count
and with a register where Vim takes one, in Normal, Visual and Visual line mode.

| Group | Keys |
|---|---|
| Text objects | `iw aw iW aW is as ip ap`, `i( a( ib ab i[ a[ i{ a{ iB aB i< a<`, `i" a" i' a' `` i` a` ``, `it at`; for the operators and in Visual mode |
| Motions | `f F t T ; ,`, `W B E ge gE`, `( )`, `%`, `H M L`, `+ - _`, `\|`, `g0 g^ g$ gj gk gm`, `go`, `* # g* g#`, `?`, `gn gN` |
| Changes | `r R J gJ ~ g~ gu gU g~~ guu gUU`, `X s S Y`, `>> << > <` with a motion, `gp gP ]p [p`, `gv`, `gi gI`, `gq gw` with a motion, `=`: gives the lines the indent of the line above, `&` |
| Repeat | `.` repeats the last change with its count and register; `@:` |
| Marks | `m{a-zA-Z}`, `'{mark}`, `` `{mark} ``, and the marks `'' `` ` ` `` `. '. `^ `[ `] `< `>`; a mark moves with the text; `'A` to `'Z` open their note |
| Registers | `"{a-z}`, `"{A-Z}` adds, `"0` to `"9`, `"-`, `"_`, `"+ "*` the clipboard, `"/ ": ". "%` for reading; without a name the register of the first set |
| Macros | `q{a-zA-Z0-9}`, `q`, `@{a-z}`, `@@`, with a count; the status shows "recording @a" |
| View | `zz zt zb z. z- z<enter>`, `zo zc za zO zC zA zR zM zj zk` on the folds of the editor |
| Search | `/` and `?` with a pattern on the line at the foot, `n N` in its direction, a search as a motion of an operator |
| Links | `gf gd` and `gx` open the link under the caret (`OpenLink`, `OpenUrl`) |
| Close | `ZZ ZQ` |

- **The line at the foot.** `:` (in Visual mode with `'<,'>`), `/` and `?` open one line at the foot of the editor, `FONT_CODE`,
  with the up and down keys for its history of the session; `escape` closes it, `enter` runs it. An error stands there in `error`.
- **Ranges:** a number, `.`, `$`, `%`, `'m`, `/pattern/`, `?pattern?`, with `+n` and `-n`, joined by `,` or `;`.
- **Commands of `:`** with their short forms: a range alone; `s` with the flags `& c e g i I n p`, and `&&`; `g` and `v`; `d y m t co j`;
  `> <`; `norm`; `sort` with `! i n u r`; `pu`; `k ma delm marks`; `reg di`; `u red`; `noh`; `w wa q qa wq x`, each with `!`; `e` and
  `enew`; `r` with a note; `bn bp`; `sp vs`; `set` for `number wrap ignorecase smartcase tabstop`. What concerns more than the text goes to
  the host as `EditorEvent::Vim(VimHost)`.
- A pattern is a pattern of Vim: `\v \m \c \C \< \> \+ \= \{n,m} \| \( \) \1 \zs \ze` are turned into the engine of `fancy_regex`.
- One command, one macro and one `:` command are one undo step each. A command that changes the text keeps the folds as an edit does.
- The keys of Vim with Ctrl (`ctrl-r`, `ctrl-d`, `ctrl-v` and others) are not in this set: rule 6 of `AGENTS.md` forbids a key that names
  `ctrl`. The user decides (Q05).

### Formulas: numbers, macros, chemistry, pictures (olivin-editor, F05)

- **Numbers.** `\tag{x}` and `\tag*{x}` show their text at the right edge of the column, on the axis of the formula. `\label{a}` belongs to
  the tag of its formula, or of its line in `align` and `gather`. `\ref{a}` gives the text of that tag, `\eqref{a}` gives it in
  parentheses, in every formula of the note, also above the label; a name that is not there gives `???`. A change of a tag sets the
  formulas that refer to it again, and no others.
- **Macros.** `\newcommand`, `\renewcommand`, `\providecommand` (with a number of arguments and a first value), `\def` and `\let`, `\DeclareMathOperator` hold
  from the formula they stand in to the end of the note, in the order of the text, as MathJax keeps them. A change sets the formulas
  below it again whose source uses that name, and no others. A macro that calls itself without end gives an error, not a hang.
- **Chemistry.** `\ce{…}` and `\pu{…}` as the manual of mhchem 4 describes them: formulas, charges, numbers, isotopes, states, bonds, arrows with
  text above and below, precipitate and gas, precipitation arrows, math inside, units.
- **A picture.** `Editor::drawn_at(offset) -> Option<Drawn>` gives the formula or the diagram at a place as SVG in the colours of the theme.

### Mermaid: links, pan and zoom, export (olivin-editor, F06)

- **Links.** `click <node> "<url>"`, `click <node> href "<url>"`, both with a tooltip, and the class `internal-link` (`class A,B internal-link;`, the text of the
  node is the target) make a node a link. A click on it sends `OpenLink` or `OpenUrl`, in Live Preview with `secondary`, in Reading view without; the
  pointer is a hand over it. A `click` that calls a script does nothing.
- **Pan and zoom.** Over a diagram three icon buttons appear at its top right: larger, smaller, first size. The wheel with `secondary` and a pinch zoom at the
  pointer, a drag moves a diagram that is larger than its room; a double click gives the first size. The room keeps its height. The wheel alone scrolls the
  note. At a larger size the picture is made again, so it stays sharp. Zoom and place are kept while the note is open.
- **Export** goes through `Editor::drawn_at`: "Copy as picture" (PNG at twice the size), "Copy as SVG", "Save as…" (`.svg` or `.png`) in the menu of the editor and in the command
  palette (`editor:copy-drawn-picture`, `editor:copy-drawn-svg`, `editor:save-drawn-picture`), for formulas and for diagrams.

### Git: the rest (olivin-vault, olivin, F31)

- **Staging.** The Git tab has two lists, "Staged changes" and "Changes". A row has a button to stage, to unstage and to discard (a discard asks first and goes to
  file recovery before it is done); the title of a list has the same for all its files. "Commit" commits what is staged, or everything when nothing is staged;
  "Commit all" commits everything. A field above the lists takes the message; empty, the template is used. `git:amend` changes the last commit.
- **Difference.** A click on a change opens a tab with the difference: against the index or against the last commit, side by side or in one column, words that changed marked, with a
  button per hunk to stage, unstage or discard it. Pictures show both versions. `git:open-diff` opens it for the active note.
- **History.** "Git history" (`git:history`) is a tab of the right panel: commits with subject, author, date and branches, all of them, read in pages while it scrolls; a commit opens to its
  files, a file to its difference. `git:file-history` shows the commits of the active note, through renames. A version of a file is opened read only and can be restored.
- **Line authorship.** `git:toggle-line-authorship`: a column at the left of the text with author and date of each line, coloured by age; the pointer over it shows the
  commit, a click opens it. Lines that are not committed say so.
- **Branches.** Create, switch, rename, delete, merge, and publish; a switch with changes in the way says which files stop it. The branch in the status bar opens the list.
- **Clone.** "Clone a repository" on the start screen and in the palette: address and folder, with progress and "Cancel"; the vault opens when it is done.
- **Submodules** are listed with their state; init, update, and commit and sync go through them when `submodules` is on.
- **Password.** When Git asks for a name, a password or the passphrase of a key, a dialog of Olivine asks (`GIT_ASKPASS` and `SSH_ASKPASS` with the program of the app itself);
  "Remember" hands it to the credential helper of Git. Olivine writes it nowhere and prints it nowhere.
- Conflicts: a file with a conflict opens in the difference with "Take ours", "Take theirs" and "Take both" per place.

### Graph: time-lapse and the links of a local graph (olivin-index, olivin-graph-view, olivin, F17)

- **Time-lapse** (Obsidian, "Graph view"): the button with a wand in the row of the graph and `graph:animate` show the graph grow in the order in which the files were made.
  A bar at the foot has play, pause, a slider over the time with the date, and the speed. A node comes in with its links as soon as both ends are there, at the place the
  layout gives it. `escape` ends it and the whole graph is back.
- **A local graph** has three more switches: "Incoming links", "Outgoing links" (both on) and "Neighbor links" (off): links between the notes around, not only those on a way from the centre.
  They are kept with the depth. The names are those of Obsidian.
