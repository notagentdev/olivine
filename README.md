<div align="center">

<img src="assets/app-icon/png/olivin-256.png" width="128" height="128" alt="The Olivine icon: a green olivine crystal">

# Olivine

**Local Markdown notes. Custom widgets built by your AI agent.**

Link ideas, sketch a whiteboard and track tasks in a folder you own.<br>
Describe a widget to your AI agent and use it right inside a note.

![Rust 1.95.0](https://img.shields.io/badge/Rust-1.95.0-a5c848?style=flat-square&logo=rust&logoColor=white&labelColor=1e1e1e)
![gpui 0.2.2](https://img.shields.io/badge/gpui-0.2.2-a5c848?style=flat-square&labelColor=1e1e1e)
![Notes are plain Markdown](https://img.shields.io/badge/notes-plain%20Markdown-a5c848?style=flat-square&labelColor=1e1e1e)
![Whiteboards are JSON Canvas 1.0](https://img.shields.io/badge/whiteboards-JSON%20Canvas%201.0-a5c848?style=flat-square&labelColor=1e1e1e)
![Local-first](https://img.shields.io/badge/local--first-no%20account-a5c848?style=flat-square&labelColor=1e1e1e)

[Install](#install) · [First note](#your-first-note) · [AI widgets](#build-a-widget-with-ai) · [Screenshots](#screenshots) · [Features](#what-works-today) · [Build](#build-and-run) · [Crates](#crates)

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/hero-dark.png">
  <img src="assets/screenshots/hero-light.png" width="920" alt="The Olivine window: the file tree, a note with an embedded map in Live Preview, the knowledge graph of the vault and the links of the note">
</picture>

</div>

<br>

Olivine is a local-first desktop knowledge base written in Rust with [GPUI](https://crates.io/crates/gpui).
Open a folder of Markdown files as a *vault*, including an existing Obsidian vault. Links between notes
form a knowledge graph. Whiteboards use the open [JSON Canvas](https://jsoncanvas.org) format.
You can write, search and organize your notes offline without an account or an AI agent.

**Platform support.** Olivine targets macOS, Windows and Linux. The embedded web viewer and widgets
currently run on macOS and Windows. There are no iOS or Android builds.

## Your first note

1. [Build and run Olivine](#build-and-run) and open an empty folder or an existing vault.
2. Press **Cmd+O** on macOS or **Ctrl+O** on Windows or Linux. Type `Field journal` and create the note.
3. Write `The green grains in the sand are [[Olivine]].` Hold **Cmd** or **Ctrl** and click **Olivine**
   to open the linked note or create it.
4. Press **Cmd+G** or **Ctrl+G** to see how the two notes connect. Open the command palette with
   **Cmd+P** or **Ctrl+P** to explore the other tools.

## Build a widget with AI

On macOS or Windows, install and configure Claude Code, Codex or notagent-lite. Enable it under
**Settings → Agents → Agent window**, then choose **Widgets: New widget** in the command palette.
Describe what you want in your own words.

> Make a weather widget for my field journal. Call it Weather. Let me pick a city, show the next
> 24 hours and remember the last forecast so I can read it offline.

Your agent writes `Widgets/Weather.widget` in the vault. Open it in a tab or put `![[Weather.widget]]`
on its own line in a note. Choose **Change** in the widget tab and ask for a refinement, such as
“Highlight the first two hours without rain.” The finished widget runs without the agent.

The same workflow can produce a focus timer, a crypto dashboard or a tool specific to your project.
Each widget is an HTML file with its own sandbox. Olivine asks before giving a widget internet access.
Use `![[Weather.widget#Trip]]` for a second city with separate saved settings.
The [widget guide](crates/olivin-widgets/src/guide.md) covers storage, requests and alerts.

## Screenshots

<table>
  <tr>
    <td colspan="2" valign="top">
      <a href="assets/screenshots/widget.png"><img src="assets/screenshots/widget.png" alt="A widget in a note, and the list of alerts"></a>
      <br><b>Widgets.</b> A tide gauge runs inside the note. The bell shows alerts from widgets running in the background.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="assets/screenshots/editor.png"><img src="assets/screenshots/editor.png" alt="A note in Live Preview"></a>
      <br><b>Live Preview.</b> A callout, a code block with colours, a typeset formula, a table and tasks in one
      note. The file is plain Markdown.
    </td>
    <td width="50%" valign="top">
      <a href="assets/screenshots/graph.png"><img src="assets/screenshots/graph.png" alt="The knowledge graph"></a>
      <br><b>Knowledge graph.</b> The notes of a vault and the links between them as a force-directed graph, here
      78 nodes and 212 links.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="assets/screenshots/whiteboard.png"><img src="assets/screenshots/whiteboard.png" alt="A whiteboard"></a>
      <br><b>Whiteboards.</b> Cards, groups, a picture and edges with labels, stored as JSON Canvas.
    </td>
    <td width="50%" valign="top">
      <a href="assets/screenshots/pdf.png"><img src="assets/screenshots/pdf.png" alt="A PDF beside a note"></a>
      <br><b>PDF reader.</b> A PDF with highlighted passages in a group beside a note.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="assets/screenshots/kanban.png"><img src="assets/screenshots/kanban.png" alt="A Kanban board"></a>
      <br><b>Kanban.</b> A board that is one Markdown note: lanes, cards, tags and dates.
    </td>
    <td width="50%" valign="top">
      <a href="assets/screenshots/tasks.png"><img src="assets/screenshots/tasks.png" alt="Tasks in a note"></a>
      <br><b>Tasks.</b> A query lists the tasks of the vault with their priority, dates and recurrence; below it
      a board with four quadrants.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="assets/screenshots/bases.png"><img src="assets/screenshots/bases.png" alt="A base as a table"></a>
      <br><b>Bases.</b> A table over notes and their properties.
    </td>
    <td width="50%" valign="top">
      <a href="assets/screenshots/terminal.png"><img src="assets/screenshots/terminal.png" alt="A terminal beside a note"></a>
      <br><b>Terminal.</b> A shell in a tab, here beside a note.
    </td>
  </tr>
</table>

<sub>Captured on macOS in the Soundings example vault. See the <a href="assets/screenshots/README.md">capture notes</a>.</sub>

## What works today

### Workspace and vaults

- **Appearance.** Follow the system theme or switch between light and dark with Cmd/Ctrl-Shift-T.
  Preview custom themes and apply CSS snippets to style notes.
- **Window layout.** Drag splitters to resize panels and double-click to reset them. Use **Split right** or
  **Split down** to edit the same note in two places with independent cursors and scroll positions.
  Move tabs or groups, stack tabs or move a tab to its own window. **Manage layouts** saves named layouts.
- **Restoring your workspace.** Each vault remembers its tabs, groups and panel sizes. Olivine keeps the
  size and position of the main and detached windows on the current computer.
- **Vaults.** Open several vaults in separate windows. Olivine watches for changes made by other programs
  and warns you before closing a window with unsaved edits. On macOS the Dock menu lists open windows
  and recently used vaults.
- **Import.** Choose **Import notes…** to preview Markdown, text and HTML files before adding them to a vault.

### Writing and editing

- **Notes.** Each note opens in its own tab, in a readable column, with selection, undo and IME. The line above
  a note shows its path and goes back and forward through the files visited; a box at the bottom right counts
  backlinks, words and characters, of the selection too. Changes are saved one second after the last keystroke and before a tab or the
  vault closes. A click on a link with Cmd (macOS) or Ctrl held follows it, creates the note if it does not exist
  yet, and opens a link to the web with the system.
- **Live Preview.** A note is edited as formatted text: the Markdown syntax is hidden and shows where the caret
  is. The file is always plain Markdown. Headings, strong text, emphasis, strikethrough, highlights, inline code,
  links shown by their text, tags, footnote references, escapes and entities; bullets in place of list markers,
  quotes with a bar, rules, code blocks, front matter and math blocks on a surface of their own. A code block
  whose fence names a language has colours for its keywords, strings, comments and names. A task is a
  box that a click ticks. A callout (`> [!tip] Title`) is a box in the colour of its type with an icon; with
  `-` or `+` after the type it folds from the arrow at the right of its title. A click with Cmd/Ctrl on a
  footnote reference goes to its definition. Enter starts the next item of a list, the next task or the next
  line of a quote, and ends a list on an empty item; Tab and Shift-Tab move items one level in and out. The button at
  the right of the path line steps through Live Preview, Source mode, which shows every character, and the
  reading view; Cmd/Ctrl-E switches between the first two. A numbered list that is in order stays in order when
  an item is added, removed or moved.
- **Math, diagrams and HTML.** A formula between `$$` lines is typeset in the middle of the column, a formula
  between two `$` in its line; with the caret in it, a formula is its source, and a block shows the typeset
  formula below the source. A code block with the language `mermaid` is drawn as its diagram, in the colours of
  the theme; with the caret in it, it is its code. A formula or a diagram that cannot be read stays source,
  with the message below it. Pairs of HTML tags give the text between them its face: `<b>`, `<strong>`, `<i>`,
  `<em>`, `<u>`, `<s>`, `<del>`, `<strike>`, `<mark>`, `<code>`, `<kbd>`, `<sub>`, `<sup>`, `<small>`, and a
  colour from `<span style="color: …">` or `<font color="…">`; the tags hide as the Markdown syntax does. An
  `<img>` of a file of the vault is drawn as an embedded picture, a comment `<!-- … -->` is hidden in the
  reading view. No other HTML is drawn, and no script in the text of a note is run. Pictures from the web are loaded
  only after a setting is switched on ("Load pictures from the web").
  What counts as Markdown is what Obsidian's help lists: CommonMark, the tables, task lists, strikethrough,
  footnotes and autolinks of GitHub Flavored Markdown, and wikilinks, embeds, tags, highlights, comments, block
  ids, callouts and math.
- **Tables.** A table is a grid that is edited in its cells. Tab and Shift-Tab go to the next and the previous
  cell, Enter to the cell below; both add a row at the end. A right click inserts and deletes rows and columns
  and aligns a column. The source of the table is written again with its columns padded.
- **Embeds.** Use `![[image.png|300]]` for a picture with a width of 300 pixels or `![[Note#Heading]]`
  for a section of another note. You can also embed a canvas, a base, a widget or supported media.
- **Vim and editing tools.** Enable **Vim key bindings** under **Settings → Editor** for motions, marks,
  registers and macros. Drag a block by its margin handle to move it with its children. The footnotes panel
  lets you edit references and definitions and spot missing ones.
- **Reading view and folding.** The reading view shows a note as formatted text that cannot be edited: a plain
  click follows a link, text can be selected and copied, a task box can still be ticked. A heading and a list
  item with items below it fold from an arrow before them; the folds of a note are kept in `.olivin/folds.json`.
- **Help while typing.** `[[` suggests notes, `[[Note#` its headings, `[[Note#^` its blocks, `#` tags, and `/` at
  the start of a line the commands. Cmd/Ctrl-F finds in the note, Cmd/Ctrl-H replaces. Commands format the
  selection (bold, italics, comment, link), tick a task, move a line up or down and delete a line.
- **Passages.** An embedded note or section is edited where it is shown; the change is written to its own note.
  The notes that link to a note are listed at its foot with the lines that mention it (a setting turns this off).
  A link to a block gives that block an id, and only then: nothing else writes into a note on its own.
- **Page preview.** In the reading view the pointer on a link shows the note it leads to in a small window; in
  Live Preview and Source mode with Cmd/Ctrl held.
- **Finding.** Cmd/Ctrl-O opens a note by typing part of its name, or creates it. Cmd/Ctrl-Shift-F searches the
  text of all notes and jumps to the line; a term can use `file:`, `path:`, `content:`, `tag:`, `line:`, `OR`
  and `-` as in Obsidian's search, and `[key]` or `[key:value]` for a property (a text in brackets is searched
  in quotes: `"[x]"`). The panel at the right has five tabs: the notes that link to the open note, the files
  it links to and the notes that name it without a link (one click makes the mention a link); the outline of
  its headings; the tags of the vault with their counts; the properties of the note as a form, or all
  properties of the vault with their kinds and counts; and the footnotes of the note, with the ones that have
  no definition or no reference. A right click on a property of the vault renames it in every note that has
  it: only the name in the front matter changes, a note that already has a property of the new name is left as
  it is, and with file recovery on, the text of each note is kept as a snapshot first.
- **Commands and settings.** Cmd/Ctrl-P opens the command palette with every command of the app and the editor.
  Cmd/Ctrl-, opens the settings: the default mode of the editor, where new notes and attachments go, the theme,
  daily notes, templates, unique notes, file recovery, and the key of every command, which can be changed there.
- **Daily notes and templates.** Commands open the daily note of today, of the day before and of the day after,
  made from a template; insert a template, the date or the time; make a note with a unique name from the time;
  open a random note. A picture pasted or dropped into a note is saved where the settings say and embedded.
- **Files.** A right click in the file tree renames, moves to the vault's `.trash` folder, and creates notes and
  folders inside a folder. A rename rewrites the links that point to the file, so none breaks. Files and folders
  are moved by drag and drop. The tree sorts by name or by the time a file was changed or made. Files, folders
  and searches can be bookmarked; the bookmarks have a panel of their own.
- **Note composer.** A note is merged into another one: its links are rewritten, its text and its properties are
  added, and it goes to the trash only after the other note is saved. The selection, or the section of a
  heading, is moved into another note or a new one, with a link left in its place.
- **Slides and export.** Separate slides with `---` on its own line and choose **Start presentation**.
  Pick a theme, use the arrow keys to advance and press Esc to finish. Export the deck to HTML without
  speaker notes, or choose **Export to PDF** to print a note to a PDF file.
- **File recovery.** Compare a note with earlier snapshots stored outside the vault. You can also recover
  a previous version of an edited PDF.

### Graph, boards and tasks

- **Knowledge graph.** Notes, unresolved links and tags as a force-directed graph: pan, zoom about the cursor,
  drag nodes, hover to see a node's neighbours, click a node to open the note. Switches for tags, unresolved
  links, orphans and attachments; the whole vault, or the surroundings of the open note up to three links away.
  Groups give nodes a colour: a group is a search term (`path:Projects`, `tag:#idea`) and one of eight colours,
  set in the controls of the graph and kept per vault in `.olivin/graph.json`; the first group that matches a
  note wins. The layout runs on its own thread. The view draws only while something moves, and while it moves it draws
  only the most connected edges: at most 20,000, fewer in a very large window. At rest it draws them all.
- **Whiteboards.** `.canvas` files in the open JSON Canvas format: cards, groups and edges; select, move, resize,
  connect, delete, undo; double-click to write on a card or to create one. A note can be put on a board as a
  card that shows its text. Cards are connected by a drag from the dots at their sides or with the Connect tool;
  a line is curved, straight or square, solid or dashed. Text cards have eight shapes for flow charts. Mind maps are
  written with Tab and Enter and keep themselves in order. A pen draws smooth ink, saved as SVG files.
- **Bases.** View notes and their properties as a table, cards, a list, a Kanban board or a map.
  Use filters and formulas, edit properties and undo changes. Embed a `.base` file in a note.
- **Kanban.** A board is one Markdown note: a lane is a heading and a card is a list item.
- **Tasks.** Task lines in the format of the Tasks plugin and task notes in the format of TaskNotes, with
  recurrence, queries, capture and time; the views are query results, task dialogs, a board of task notes
  and calendars. Task notes are kept in step with a CalDAV calendar in both directions; the password stays in the
  credential store of the system.
- **TaskNotes maintenance.** Preview metadata changes, back up affected files and review a backup
  before restoring it.

### Reading, recording and collecting sources

- **PDF.** Search, select text and follow an outline. Add annotations, edit links, move or rotate pages
  and extract pages to a new file. Olivine updates vault links when pages move.
- **EPUB and search.** Read chapters, navigate the table of contents and search a book. Vault search can
  also index text from PDF, Word and Excel files and recognize text in pictures with OCR models installed.
- **Audio and video.** Choose **Record audio into the note** to capture a voice memo. Stop to save a WAV
  attachment and insert a link at the cursor. Play local audio and Motion JPEG AVI files in tabs or notes.
  Local MP4 playback requires `ffmpeg` on your PATH.
- **Web viewer.** On macOS and Windows, open a page in a tab, switch to reader view or save a page
  or selection to the vault.

### Sync, Git and the terminal

- **Folder sync.** Keep the vault available offline on each computer. The [sync guide](docs/features/sync.md)
  covers iCloud Drive, Google Drive and conflicting edits. Olivine has no hosted sync service.
- **Git.** Clone a repository or initialize one in the vault. Inspect diffs, stage files, review file history
  and line authorship, work with branches and submodules, commit and sync.
- **Terminal.** Open a shell in a tab with Cmd/Ctrl-Shift-Backtick.

### AI and automation

- **Writing assistant.** Enable the assistant in the editing toolbar settings and configure a model.
  Review the selected text and context before sending a request. Preview suggested edits, note properties
  and whiteboard cards before applying them.
- **Agent window.** Run Claude Code, Codex or notagent-lite in a panel or tab. Each agent starts disabled.
  Enable installed agents under **Settings → Agents**. Choose **Ask first**, **Edit freely** or **Auto** to
  control approvals. Olivine remembers your agent, model and thinking level. Reopen a conversation from
  local history, review file changes and undo a turn.
- **Images.** Paste, drop or pick an image for a message. Click an image in a conversation to enlarge it.
- **Widgets and alerts.** [Ask an agent to build a widget](#build-a-widget-with-ai) and use it in a tab or
  inside a note. Olivine stores the widget's state in a JSON file beside it. A background widget can send
  alerts to the bell while its vault is open, even when its tab is closed.
- **Agent API.** The optional local API lets scripts and agents work with the running app. Use
  `olivin-cli` from a shell or run it as an MCP server. Enable access under **Settings → Agents** and
  choose which operations each profile may perform. The [agent guide](skills/olivine/SKILL.md) includes
  setup instructions and examples.

## Keyboard shortcuts

Use **Cmd** on macOS and **Ctrl** on Windows or Linux for the shortcuts below. Change bindings in Settings.

| Action | With Cmd or Ctrl |
|---|---|
| New note or whiteboard | N or Shift+N |
| Quick switcher or command palette | O or P |
| Search the vault | Shift+F |
| Find or replace in a note | F or H |
| Toggle Live Preview and Source mode | E |
| Open graph or toggle local graph | G or Shift+G |
| Toggle links panel | Shift+L |
| Insert a link or toggle a task | K or L |
| Open settings | Comma |

In a whiteboard, press **V** to select, **L** to connect, **S** for a shape, **M** for a mind map,
**P** for the pen, **H** for the highlighter or **E** for the eraser. **Shift+1** fits the board
and **Shift+2** fits the selection.

## Performance

Measured on an Apple M-series laptop (120 Hz display, window 1200 × 800) with the development profile, on a
generated vault of 10,000 notes and 44,000 links: the vault opens in 0.3 to 0.4 s once the files are in the
system's cache, the graph (10,050 nodes, 44,202 edges, all on screen) is built in 0.1 s and drawn at 114 to
120 frames per second while the layout moves, also in a window of 2624 × 1696; a full-text search takes 4 ms, finding a file by name 5 ms, and
renaming a note that 20 others link to 0.15 s. One character typed into a note of 300,000 bytes takes 1.0 ms; in one line of that size with 16,000 inline
elements, the worst case, it takes 13 ms. Make such a vault with
`cargo run -p olivin-vault --example gen_vault -- <new folder> 10000`.

## Install

Install the [prerequisites](#prerequisites) for your platform, then clone the repository.

```sh
git clone https://github.com/notagentdev/olivine.git
cd olivine
```

To try Olivine without installing it, [run it with Cargo](#build-and-run). For a desktop installation,
choose the instructions for your system.

- **macOS.** Run `packaging/macos/install.sh` to build and install `/Applications/Olivine.app` and link
  `olivin-cli` into `~/.local/bin`. The script replaces any existing bundle at that path. This development
  build is not notarized.
- **Linux.** Run `cargo build -p olivin -p olivin-cli`, copy both binaries from `target/debug/` to a directory
  on your PATH, then run `packaging/linux/install.sh` for the icons and desktop entry.
- **Windows.** Run `cargo build -p olivin -p olivin-cli` and start `target\debug\olivin.exe`. The CLI is
  `target\debug\olivin-cli.exe`.

The macOS and Linux scripts also install the Olivine skill in existing `~/.claude`, `~/.codex` and
`~/.agents` directories. See the [packaging guide](packaging/README.md) for details.

## Build and run

From the repository root, run `cargo run -p olivin` to open the vault picker. To open a vault directly,
replace the example path with your folder. The note path is relative to that folder.

```sh
cargo run -p olivin -- "/path/to/vault"
cargo run -p olivin -- "/path/to/vault" "Field journal.md" --graph
```

On macOS, `packaging/macos/bundle.sh` builds `target/debug/Olivine.app` with its Dock icon without installing it.
For scripted checks, `OLIVIN_PERF=1` prints timing information to stderr and `OLIVIN_QUIT_AFTER=<seconds>`
exits the app after the specified interval.

### Development checks

Run a focused test while working on a change, for example `cargo test -p olivin-markdown`.
The [CI workflow](.github/workflows/ci.yml) checks formatting, Clippy and tests on macOS, Windows and Linux.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Prerequisites

Install Rust through [rustup](https://rustup.rs). The repository pins Rust 1.95.0 in
[`rust-toolchain.toml`](rust-toolchain.toml).

| Platform | Additional requirements |
|---|---|
| macOS | Xcode command line tools (`xcode-select --install`) and the Metal shader compiler available through `xcrun`. |
| Linux (Debian or Ubuntu) | `pkg-config`, `libfreetype-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev` and `libasound2-dev`. A Vulkan driver such as `mesa-vulkan-drivers` is required at runtime. |
| Windows | Visual Studio C++ Build Tools with the Windows SDK, including the MSVC linker and `rc.exe`. |

## Crates

| Crate | What it is | gpui |
|---|---|---|
| `olivin-core` | Shared contracts: `VaultPath`, `ParsedNote`, `GraphData`, `Vec2`/`Rect`/`Camera`. | no |
| `olivin-vault` | A vault on disk: scan, read, write, watch; list of known vaults. | no |
| `olivin-markdown` | Text of a note → `ParsedNote` (links, tags, headings, front matter) and `Syntax` (every line and inline element, for the editor). | no |
| `olivin-index` | `ParsedNote`s → link resolution, backlinks, `GraphData`; search terms. | no |
| `olivin-layout` | Force-directed layout: `Simulation`, background `LayoutHandle`. | no |
| `olivin-canvas` | Whiteboard document, JSON Canvas 1.0. | no |
| `olivin-ui` | The two themes, icons, shared sizes, gpui ↔ core conversions. | yes |
| `olivin-graph-view` | The graph view. | yes |
| `olivin-whiteboard` | The whiteboard view. | yes |
| `olivin-editor` | The note editor. | yes |
| `olivin-agent-api` | The agent API without the app: wire, method list, access rules, profiles, server, client. | no |
| `olivin-cli` | The command line program of the agent API. | no |
| `olivin-terminal` | A shell in a pseudo-terminal. | no |
| `olivin-extract` | The text of PDF, Word, Excel files and pictures, for the search. | no |
| `olivin-widgets` | Widgets that agents write: files, saved state, the page around them, the guide for agents. | no |
| `olivin-kanban` | A Kanban board as one Markdown note: model, file format, operations. | no |
| `olivin-kanban-view` | The Kanban board view. | yes |
| `olivin-tasks` | Task lines (Tasks format) and task notes (TaskNotes format): model, codecs, recurrence, queries, capture, time. | no |
| `olivin-task-view` | The task views: query results, task dialogs, task note board, calendars. | yes |
| `olivin-pdf` | A PDF read for the viewer: pages, text, outline, links, fragments, selection, search, layout. | no |
| `olivin-pdf-edit` | PDF page operations, annotations, links and outline edits. | no |
| `olivin-pdf-view` | PDF reader and editing controls. | yes |
| `olivin-epub` | An EPUB book read for the reader: package, reading order, table of contents, chapters as Markdown, resources, find. | no |
| `olivin-epub-view` | The EPUB reader view. | yes |
| `olivin-terminal-view` | The terminal view: the grid, keys, mouse, selection. | yes |
| `olivin-agents` | The agent window without its look: Claude Code, Codex and notagent-lite driven as processes, conversation, diff, history. | no |
| `olivin-agent-view` | The agent window: messages, approvals, input. | yes |
| `olivin-bases` | A `.base` file: the expression language, the file as data, the rows of a view. | no |
| `olivin-base-view` | Table, card, list, Kanban and map views. | yes |
| `olivin-web-view` | Web viewer and sandboxed widget frames. | yes |
| `olivin` | The app: window, sidebar, tabs. | yes |

`docs/contracts.md` has the public API of each crate, `docs/design.md` the look of every view, and `AGENTS.md`
the conventions for working on the code.

## Credits

The icons inside the app are [Codicons](https://github.com/microsoft/vscode-codicons) by Microsoft and
contributors, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The files are unchanged;
the licence text and the source commit are in `crates/olivin-ui/assets/icons/`. Markdown is read with
[pulldown-cmark](https://crates.io/crates/pulldown-cmark) (MIT). Code blocks get their colours from
[syntect](https://crates.io/crates/syntect) (MIT) and the syntax definitions it ships. Formulas are typeset by
[latex-rust](https://crates.io/crates/latex-rust) (MIT OR Apache-2.0) with the font STIX Two Math (SIL Open Font
License 1.1). A bundled [MathJax renderer](crates/olivin-editor/src/math/mathjax/NOTICE) handles
additional TeX expressions offline. Diagrams are drawn by [mermaid-rs-renderer](https://crates.io/crates/mermaid-rs-renderer) (MIT).
The scripts that let an agent steer a web page come from NotMux (MIT), which ported them from
[agent-browser](https://github.com/vercel-labs/agent-browser) by Vercel Labs (Apache-2.0); they were changed here.
`packaging/THIRD-PARTY-NOTICES.md` has their notices. The app icon was painted for Olivine; its prompt and the
script that makes its sizes are in `assets/app-icon/`.
