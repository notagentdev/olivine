# Crate contracts

The public API each crate provides. Other crates are built against exactly these names and signatures, in parallel, by people who cannot ask each other. Implement them as written. You may add public items; you may not rename, remove or change the ones listed. If one is wrong, tell the orchestrator.

Shared types (`VaultPath`, `ParsedNote`, `Link`, `GraphData`, `Vec2`, `Rect`, `Camera`, …) are in `olivin-core`; read `crates/olivin-core/src/`.

Every function returns errors as values. Nothing here may panic on any input.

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

## olivin-markdown

```rust
pub fn parse(text: &str) -> ParsedNote;
```

Field meanings are documented on `ParsedNote`, `Link` and `Heading` in `olivin-core`.

- Front matter: a block at the very start of the text between two `---` lines. Keys read: `title`; `aliases` or `alias`; `tags` or `tag`. Forms to support: `key: value`, `key: [a, b]`, and a block list (`key:` followed by `- a` lines). Values may be quoted with `"` or `'`. A tag value may start with `#`; a `tags` string may list several tags separated by commas or spaces. Anything else in the front matter is ignored. Nothing inside front matter is a link, tag or heading of the body.
- Wikilinks: `[[target]]`, `[[target|alias]]`, `[[target#heading]]`, `[[target#heading|alias]]`, `[[#heading]]`, and each with a leading `!` as an embed. Parts are trimmed. A link does not span lines. `[[]]` is not a link.
- Markdown links: `[text](dest)` and `![alt](dest)`. Recorded only if `dest` has no URL scheme (`https:`, `mailto:`, …). `dest` may be wrapped in `<…>`, may be followed by a `"title"`, and is percent-decoded (`%20`). `#heading` is split off into `heading`; a `dest` that is only `#heading` gives an empty `target`.
- Tags: `#` followed by letters, digits, `_`, `-` or `/`, at least one of which is not a digit, where the `#` is at the start of a line or after whitespace. `# Heading` is not a tag. Unicode letters count as letters.
- Headings: ATX only, `#` to `######` followed by a space. Closing `#`s are dropped.
- Code: nothing inside a fenced block (```` ``` ```` or `~~~`) or an inline code span is a link, tag or heading.
- `title`: front matter `title`, else the first level-1 heading.
- `Link::range` covers the whole link syntax including a leading `!`, in bytes of `text`.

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
}
pub enum GraphViewEvent { NodeActivated(String) }
```

- `set_graph`: nodes whose `id` was already shown keep their position, the camera stays. The first non-empty graph is fitted into view.
- `set_highlighted`: marks one node, e.g. the note open in the editor.
- `NodeActivated(id)` is emitted when the user clicks a node without dragging it.

## olivin-whiteboard

```rust
impl WhiteboardView {
    pub fn new(doc: CanvasDoc, cx: &mut Context<Self>) -> Self;
    pub fn doc(&self) -> &CanvasDoc;
}
pub enum WhiteboardEvent { Changed, OpenFile(String) }
```

- `Changed` is emitted after every edit of the document. `OpenFile(path)` when a file card is double-clicked.

## olivin-editor

```rust
impl Editor {
    pub fn new(text: String, cx: &mut Context<Self>) -> Self;
    pub fn text(&self) -> &str;
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>);
}
pub enum EditorEvent { Changed, SaveRequested }
```

- `Changed` after every edit by the user, not after `set_text`. `SaveRequested` on `secondary-s`.
