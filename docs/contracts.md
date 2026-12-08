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

```rust
pub fn generate_vault(target: &Path, note_count: usize, seed: u64) -> Result<GenSummary, VaultError>;
```

- `generate_vault` writes a synthetic vault for performance checks; it refuses a target folder that is not empty. `cargo run -p olivin-vault --example gen_vault -- <target dir> <note count> [seed]`.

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
    pub fn highlighted(&self) -> Option<&str>;
}
pub enum GraphViewEvent { NodeActivated(String) }
```

- `set_graph`: nodes whose `id` was already shown keep their position; a new node starts next to a neighbour. The camera stays, except for the first non-empty graph: the camera follows that one while its layout unfolds, until the layout rests or the user moves the camera. A double-click on the background fits the whole graph again.
- `set_highlighted`: marks one node, e.g. the note open in the editor. `highlighted` returns the id last set, also when the graph has no node of that id (it becomes visible as soon as the node exists).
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
```

- `init` binds the whiteboard's keys (undo, redo, delete). The app calls it once at startup.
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
}
pub enum EditorEvent { Changed, SaveRequested, OpenLink(Link) }
```

- `init` binds the editor's keys. The app calls it once at startup.
- `Changed` after every edit by the user, not after `set_text`. `SaveRequested` on `secondary-s`.
- `move_to_end` puts the caret after the last character, with no selection. It emits nothing.
- `OpenLink(link)` when the user clicks a link with the `secondary` modifier held; `link` is the `olivin_core::Link` under the pointer. The editor does not resolve it: the app does, with `LinkIndex::resolve`.
- The enum will grow: match the variants you need and ignore the rest.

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

// workspace.rs: an open vault on screen: sidebar, tabs, status bar.
impl Workspace {
    pub fn new(session: Session, warnings: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self;
    pub fn open_path(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>);
    pub fn open_graph(&mut self, window: &mut Window, cx: &mut Context<Self>);
    pub fn save_all(&mut self, cx: &mut Context<Self>);
}
pub enum WorkspaceEvent { CloseVault }

// sidebar.rs: vault name, buttons, file tree.
impl Sidebar {
    pub fn new(vault_name: String, entries: Vec<Entry>, cx: &mut Context<Self>) -> Self;
    pub fn set_entries(&mut self, entries: Vec<Entry>, cx: &mut Context<Self>);
    pub fn set_active(&mut self, path: Option<VaultPath>, cx: &mut Context<Self>);
}
pub enum SidebarEvent { Open(VaultPath), NewNote, NewCanvas, OpenGraph, CloseVault }

// tabs.rs: the tab bar. It shows what it is given; the workspace owns the tabs.
pub struct TabLabel { pub title: String, pub dirty: bool }
impl TabBar {
    pub fn new(cx: &mut Context<Self>) -> Self;
    pub fn set_tabs(&mut self, tabs: Vec<TabLabel>, active: Option<usize>, cx: &mut Context<Self>);
}
pub enum TabBarEvent { Activate(usize), Close(usize) }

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
- `TabBar` events carry the index into the list last given to `set_tabs`.
- `watch`: dropping the `LiveVault` stops watching. Events that arrive close together are delivered as one batch, already passed through `coalesce`.
- `coalesce`: for each path only its last event survives, in the order of those last events; a batch that contains `Rescan` becomes `[Rescan]`.
- `disk_change`: equal texts: `Ignore` (the app's own save came back). Different and not dirty: `Reload`. Different and dirty: `Conflict` (keep the user's text and tell them).
- Environment: `OLIVIN_QUIT_AFTER=<seconds>` makes the app quit by itself and not take focus (for scripted checks). `OLIVIN_PERF=1` prints timings to stderr.
