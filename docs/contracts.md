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

## olivin-index

```rust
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
- `SearchIndex::search`: the query is split at whitespace into terms; a part in double quotes is one term. Case is ignored. A note matches if every term occurs in its text or its path. `count` is the number of occurrences of the terms in the text; `name_match` says that every term occurs in the path. `lines` holds the first lines that contain a term, at most 5 per note: `line` counts from 0, `offset` is the byte offset of the line's start in the note, `text` is the line without its line break, cut to about 200 bytes around the first match on a character boundary, and `matches` are the term occurrences as byte ranges in `text`. Results: notes with `name_match` first, then by `count` descending, then by path; at most `limit` notes. An empty query (no terms) gives no results.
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
    pub fn set_doc(&mut self, doc: CanvasDoc, cx: &mut Context<Self>);
}
pub enum WhiteboardEvent { Changed, OpenFile(String) }

impl WhiteboardView {
    pub fn set_file_texts(&mut self, texts: HashMap<String, String>, cx: &mut Context<Self>);
    pub fn add_file_card(&mut self, file: String, cx: &mut Context<Self>);
}
```

- `set_file_texts`: what file cards show. The key is a card's `file` path as written in the document; the value is the text of that file. A file card with a text shows the file name as its title and the beginning of the text below it; without one it shows the name only. The app sets this after opening a board and whenever those files change. It emits nothing.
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
- `single_line`: an input field. One line, no wrapping, no styles; the text scrolls sideways to keep the caret in view; `placeholder` is shown muted while the text is empty. A line break cannot be typed, and pasted line breaks become spaces. Its key context is `Input`, not `Editor`, and `enter`, `escape`, `up`, `down` and `tab` are not bound in it: the view that hosts the field binds those itself. `Changed` is emitted as for any editor.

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
pub enum WorkspaceEvent { CloseVault }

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
- `Workspace::save_all` writes every unsaved tab now. `Root` calls it before the vault or the window closes.
- `Sidebar` owns which folders are expanded. `set_entries` keeps that state and the scroll position. `set_active` marks one row, expands its parent folders and scrolls it into view.
- Sidebar menu: a click with the right mouse button on a row opens a small menu at the pointer. On a file: Rename, Delete, and "Add to whiteboard" while `set_board_open(true)`. On a folder: New note here, New folder here, Rename, Delete. On the empty space below the rows: New note, New folder. A choice emits the event (`NewNoteIn(None)` / `NewFolderIn(None)` for the vault root) and closes the menu; so does a click elsewhere or `escape`, without an event.
- Sidebar rename: Rename, or `begin_rename`, turns the row into an input field holding the name without its extension, all of it selected. `enter` emits `Rename { from, name }` with the trimmed text, if it is not empty and not the old name; `escape` or a click elsewhere ends it without an event. The sidebar does not check the name and does not touch the vault: the workspace does, and reports a refusal in the status bar.
- `Switcher`: an input field and below it the matches it was last given, at most 50 rows: file name without `.md` with the matched characters marked, the folder muted. Every change of the field emits `Query(text)`, and so does the moment the switcher is shown; the workspace answers with `set_matches`. `down` / `up` move the marked row and wrap around; `enter` emits `Open` for the marked row, or `Create(text)` when there is no match and the text is not blank; `shift-enter` always emits `Create(text)` for a text that is not blank; a click on a row emits `Open`; `escape` emits `Dismiss`.
- `SearchPanel`: an input field, a line with the number of notes found, and the results as rows of one height: for each note a row with its name, folder and the count of matches, then one row for each of its line hits with the matches marked. Every change of the field emits `Query(text)`; the workspace answers with `set_results`. A click on a note row emits `Open { path, offset: 0 }` and folds or unfolds the line rows of that note (all are unfolded after a new query), on a line row `Open { path, offset: the line's offset }`. `down` / `up` move the marked row, `enter` opens it, `escape` emits `Dismiss`.
- `TabBar` events carry the index into the list last given to `set_tabs`. `NewNote` comes from the button after the last tab. `Move`: the user dragged the tab `from` to another place; `to` is the index it has afterwards.
- The look of every view is `docs/design.md`, "Window". The names tests click by (`debug_selector`) are part of the contract: `header-left`, `files-toggle`, `search-toggle`, `links-toggle`, `splitter-left`, `splitter-right`, `tab-N-label`, `tab-N-close`, `ribbon-switcher`, `ribbon-graph`, `ribbon-whiteboard`, `ribbon-theme`, `nav-back`, `nav-forward`, `breadcrumb`, `editor-mode`, `document`, `status`; in the sidebar `New note`, `New folder`, `New whiteboard`, `Graph`, `Collapse all`, `Close vault`, `row-N`; in the picker `app-icon`, `app-title`, `open folder`, `vault <path>`; in the links panel `backlinks-heading`, `links-heading`, `backlinks-count`, `links-count`, `no-note`; in the graph controls `graph-controls`, `graph-controls-close`, `graph-tags`, `graph-unresolved`, `graph-orphans`, `graph-attachments`, `graph-vault`, `graph-note`, `graph-depth-N`, `graph-centre`, `graph-controls-box` for the open box, and for the groups `graph-new-group`, `graph-group-N-color`, `graph-group-N-term`, `graph-group-N-remove`, `graph-group-N-hue-<name>` (N from 0, the names of `Hue::as_str`).
- Settings: `<config dir>/olivin/settings.json` holds `{"theme": "system" | "dark" | "light", "sidebar_width": 260, "links_width": 240, "editor_mode": "live" | "source"}`; a missing or broken file means `system` and the default widths, and a width outside 180 to 600 is clamped. The widths are written when a splitter is released or double-clicked.
- Theme mode: `Root::new` reads it and calls `olivin_ui::set_theme_mode`; `Root::with` neither reads nor writes it. The window passes a change of the system's appearance to `olivin_ui::system_appearance_changed`. The action `ToggleTheme` goes System → Dark → Light → System, applies the mode and saves it.
- The app icon: `crates/olivin/assets/app-icon-256.png` is built into the program and shown in the picker. The program file gets its icon on Windows from `build.rs` (resource 1, `assets/app-icon/olivin.ico`); macOS and Linux get theirs from `packaging/` (an app bundle, a desktop entry). The window's application id is `olivin`.
- Graph groups: a group is a search term (`olivin_index::Query`) and a `Hue`. The groups of a vault are in `<vault>/.olivin/graph.json` as `{"groups": [{"query": "path:Projects", "color": "blue"}]}`; a missing or broken file means no groups, an unknown colour name the first hue. `Session::matching(&Query)` gives the files that match: notes by name, path, text and tags, other files by their path. After every change of the groups, of the vault's files or of the theme, the workspace gives the graph view the node ids of each group with the colour `theme.hue(…)`; tag nodes and nodes of missing notes are in no group.
- History: every time another tab becomes active its target goes onto a history of at most 100 entries; going back and then opening something else drops the forward part. `GoBack` and `GoForward` activate the tab of the target, or open the file again if its tab was closed, and skip a target whose file is gone.
- Status box: for a note the number of backlinks, words (runs of non-whitespace) and characters; for a whiteboard its cards; for the graph its nodes and links. A message (a warning, a file moved to the trash) stands before them.
- Graph controls (`graph_bar.rs`): closed at first, one button; open, a box with a switch for tags, unresolved links, orphans and attachments, the choice between the whole vault and the open note, and the depth 1 to 3 for the note. The workspace draws them over the top right corner of the graph.
- `LinksPanel` shows two sections for `note`, "Linked mentions" (the notes that link to it) and "Outgoing links" (the files it links to), each with its count as a badge; a click on a row emits `Open`, a click on a heading folds or unfolds its rows. With no note it says so.
- Keys of the workspace, wherever the focus is inside it: `secondary-n` new note, `secondary-shift-n` new whiteboard, `secondary-w` close the active tab, `secondary-g` the graph, `secondary-1` … `secondary-8` the tab of that number and `secondary-9` the last one, `secondary-alt-right` / `secondary-alt-left` the next / previous tab (wrapping), `secondary-shift-l` show or hide the links panel, `secondary-shift-g` the whole vault or the open note's surroundings in the graph, `secondary-o` the quick switcher, `secondary-shift-f` the search, `secondary-shift-t` the theme mode, `secondary-e` Live Preview or Source mode for all notes (kept in the settings), `secondary-[` / `secondary-]` back / forward in the history, `f2` rename the open file. `secondary-q` quits the app after saving everything.
- `watch`: dropping the `LiveVault` stops watching. Events that arrive close together are delivered as one batch, already passed through `coalesce`.
- `coalesce`: for each path only its last event survives, in the order of those last events; a batch that contains `Rescan` becomes `[Rescan]`.
- `disk_change`: equal texts: `Ignore` (the app's own save came back). Different and not dirty: `Reload`. Different and dirty: `Conflict` (keep the user's text and tell them).
- Environment: `OLIVIN_QUIT_AFTER=<seconds>` makes the app quit by itself and not take focus (for scripted checks). `OLIVIN_PERF=1` prints timings to stderr.
