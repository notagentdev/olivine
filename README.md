<div align="center">

<img src="assets/app-icon/png/olivin-256.png" width="128" height="128" alt="The Olivine icon: a green olivine crystal">

# Olivine

**A local-first knowledge base. Your notes stay plain Markdown.**

Notes, a knowledge graph, whiteboards, tasks, AI agents and widgets in one desktop app,<br>
written in Rust with [gpui](https://crates.io/crates/gpui): one code base for macOS, Windows and Linux.

![Rust 1.95.0](https://img.shields.io/badge/Rust-1.95.0-a5c848?style=flat-square&logo=rust&logoColor=white&labelColor=1e1e1e)
![gpui 0.2.2](https://img.shields.io/badge/gpui-0.2.2-a5c848?style=flat-square&labelColor=1e1e1e)
![Notes are plain Markdown](https://img.shields.io/badge/notes-plain%20Markdown-a5c848?style=flat-square&labelColor=1e1e1e)
![Whiteboards are JSON Canvas 1.0](https://img.shields.io/badge/whiteboards-JSON%20Canvas%201.0-a5c848?style=flat-square&labelColor=1e1e1e)
![Local-first](https://img.shields.io/badge/local--first-no%20account-a5c848?style=flat-square&labelColor=1e1e1e)

[Screenshots](#screenshots) · [What works today](#what-works-today) · [Install](#install) · [Build and run](#build-and-run) · [Crates](#crates)

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/hero-dark.png">
  <img src="assets/screenshots/hero-light.png" width="920" alt="The Olivine window: the file tree, a note with an embedded map in Live Preview, the knowledge graph of the vault and the links of the note">
</picture>

</div>

<br>

Olivine is a knowledge base in the spirit of Obsidian: a folder of Markdown notes is a *vault*, the links
between the notes form a knowledge graph, and free-form canvases are *whiteboards* stored in the open
[JSON Canvas](https://jsoncanvas.org) format. Everything is a file in a folder of yours.

## Screenshots

<table>
  <tr>
    <td colspan="2" valign="top">
      <a href="assets/screenshots/widget.png"><img src="assets/screenshots/widget.png" alt="A widget in a note, and the list of alerts"></a>
      <br><b>Widgets.</b> A small tool in a note, here a tide gauge. It runs on in the background, and the bell at the
      top right lists what it tells.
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

<sub>Window captures on macOS of the example vault "Soundings"; `assets/screenshots/README.md` says how they were made.</sub>

## What works today

- **Look.** A dark and a light theme after the default look of Obsidian, with the green of olivine as the
  accent. The app follows the appearance of the system; the button at the foot of the ribbon, or
  Cmd/Ctrl-Shift-T, steps through system, dark and light, and the choice is kept in
  `<config dir>/olivin/settings.json`. `docs/design.md` has every size and colour with its source.
- **Window.** The sidebar and the links panel have a splitter: drag it to make the panel as wide as you like, 180 at
  least, double-click it for the default width; the widths are kept, and the panels give way in a window that is too
  narrow for them. Tabs are moved by drag and drop. "Split right"
  (the menu of a tab, the command palette) opens the note a second time in a group at its right: the groups stand
  side by side, each with its own tabs, and the border between them is dragged. "Split down" does the same in a group
  below its group, in the same column, with half of its height; that border is dragged too, and no group gets
  lower than 120. Commands move the focus and a tab to the group at the right, at the left, below and above. A
  file can be open in more than one group; its tabs show one text, each with its own caret and scroll place. "Open to the right" is in the menu of a file in the tree, on
  Cmd/Ctrl-Alt-Enter in the quick switcher and on a link clicked with Cmd/Ctrl and Alt. The layout of the window
  (columns, groups, tabs, panels) comes back when the vault opens again. "Manage layouts" saves a layout under a
  name, loads it and deletes it.
- **Several windows.** "New window" opens another vault beside the first one; on macOS the menu of the icon in the
  Dock lists the open windows and the ten vaults used last. A setting changed in one window holds in the others. A
  window with text that cannot be saved, because the disk is full or gone, does not close: it names the file and
  the reason and asks first.
- **Vaults.** Pick a folder as a vault, or one of the vaults opened before. The vault loads in the background;
  the file tree stays quick with 10,000 files. Changes made by other programs show up while the app is open.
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
- **Embeds.** `![[image.png]]` and `![alt](path)` show the picture below their line, with `|300` or `|300x200`
  for a size; `![[Note]]` and `![[Note#Heading]]` show the text of the note or of that section in a box; any
  other file is a box with its name.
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
- **Slides.** "Start presentation" shows a note as slides over the whole window: the text is cut at every
  line of hyphens (`---`), the arrow keys step through the slides and Esc ends the presentation.
- **File recovery.** The app keeps snapshots of the notes it writes, outside the vault; a view lists them by
  note and time and restores one as a step of undo.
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
- **Bases.** A `.base` file is a view over the notes of the vault and their properties, with filters and
  formulas: a table, cards, a list or a Kanban board. A base can be put into a note. The file format is
  that of Obsidian's Bases.
- **Kanban.** A board is one Markdown note: a lane is a heading and a card is a list item.
- **Tasks.** Task lines in the format of the Tasks plugin and task notes in the format of TaskNotes, with
  recurrence, queries, capture and time; the views are query results, task dialogs, a board of task notes
  and calendars. Task notes are kept in step with a CalDAV calendar in both directions; the password stays in the
  credential store of the system.
- **PDF and EPUB.** A PDF opens in a reader with its pages, outline, links, selection and search; an EPUB book
  with its table of contents and a search. The search of the vault also reads the text of PDF, Word and Excel
  files and of pictures.
- **Editing toolbar.** A toolbar for formatting at the top of a note, one that follows the selection and one
  that stays fixed; each can be switched on and off.
- **Web viewer.** A web page opens in a tab, with back, forward, reload and the address. Web pages and widgets run on
  macOS and Windows; on Linux Olivine has no web view yet and shows a stand-in.
- **Terminal.** A shell in a tab (Cmd/Ctrl-Shift-`).
- **Sync.** A vault is a folder: put it into iCloud Drive or Google Drive and open it there on each computer.
  `docs/features/sync.md` says how.
- **Git.** Commands initialize a repository, commit, pull, push and sync; a panel shows the changes.
- **Agent window.** Claude Code, Codex and notagent-lite in a panel or a tab, with the same look: an agent reads and
  edits the notes of the vault, shows the diff and takes the changes of a turn back on request. Changes made by a shell
  command count too, with their diff and the output of the command. Three rights say what it may do: "Ask first" asks
  before every change, "Edit freely" before commands, "Auto" never (Claude Code and Codex then check their commands themselves). The agent, its model and its thinking level
  are chosen at the message, and the last choice is remembered for each agent. Slash commands, a message into the
  running turn and a summary of the conversation work from the same input. Olivine uses the programs that are installed
  on the computer. Settings that a vault brings along start nothing. Each agent is off until it is switched on in
  Settings → Agents.
- **Pictures for and from an agent.** A picture is pasted, dropped or picked into a message. Pictures that an agent
  reads, makes or puts into its answer are drawn in the conversation; a click shows them large.
- **Widgets.** Ask an agent for a small tool, such as a price watcher, a checklist or a form, and it writes one: a
  `.widget` file in the vault, one HTML document that runs sealed off in a tab or in a note (`![[Trip.widget]]`). What
  you enter is kept in a file beside it, and every version is kept too. Making a widget needs an agent; using one does
  not. A widget reaches the internet only after you allow it, once for each widget, and Olivine fetches for it: without
  your cookies and never from the local network.
- **Widgets in the background, and alerts.** A widget can go on while no tab shows it, as long as the vault is open, and
  tell you when something happens, for example a price that is reached. The bell at the top right counts the new alerts
  and lists them. Six widgets run in the background; Olivine asks before it lets more run, and the number is a setting.
- **Agents.** An agent or a script steers the running app through a local connection with `olivin-cli`, which
  is also an MCP server. The user decides for each agent what it may do. The connection is off until it is
  switched on in Settings → Agents. An agent can also read a page of the web viewer and act on it: click, fill
  in, choose, scroll. Each rule for that can name the site it holds for. The skill in `skills/olivine/` teaches
  an agent how to use it.

Keys (Cmd on macOS, Ctrl elsewhere): N new note, Shift-N new whiteboard, W close tab, 1 to 9 and Alt-Left /
Alt-Right switch tabs, G graph, Shift-G whole vault or open note in the graph, O quick switcher, P command
palette, comma settings, Shift-F search, F find in the note, H replace in the note, Shift-L links panel, Shift-T
theme, E Live Preview or Source mode, B bold, I italics, K link, L tick a task, / comment, Shift-K delete line,
[ and ] back and forward, Q quit; Alt-Up and Alt-Down move a line; F2 renames the open file. Every key can be
changed in the settings. On a whiteboard, Shift-1 fits the board and
Shift-2 the selection; V select, L connect, S shape, M mind map, P pen, H highlighter, E eraser.

Not there yet: a sync service of its own, publishing notes as a website, recording audio, and plugins.

Measured on an Apple M-series laptop (120 Hz display, window 1200 × 800) with the development profile, on a
generated vault of 10,000 notes and 44,000 links: the vault opens in 0.3 to 0.4 s once the files are in the
system's cache, the graph (10,050 nodes, 44,202 edges, all on screen) is built in 0.1 s and drawn at 114 to
120 frames per second while the layout moves, also in a window of 2624 × 1696; a full-text search takes 4 ms, finding a file by name 5 ms, and
renaming a note that 20 others link to 0.15 s. One character typed into a note of 300,000 bytes takes 1.0 ms; in one line of that size with 16,000 inline
elements, the worst case, it takes 13 ms. Make such a vault with
`cargo run -p olivin-vault --example gen_vault -- <new folder> 10000`.

## Install

There is no download yet: Olivine is built from source. The [prerequisites](#prerequisites) are few, and the first
build takes a while.

```sh
git clone https://github.com/notagentdev/olivine.git
cd olivine
packaging/macos/install.sh    # macOS
```

On macOS the script builds `Olivine.app`, puts it into `/Applications`, links `olivin-cli` into `~/.local/bin` and
copies the skill for agents into `~/.claude`, `~/.codex` and `~/.agents`, where these folders exist. The app is a
development build and is not notarized. On Linux, build with `cargo build -p olivin -p olivin-cli`, copy the two
programs from `target/debug/` into a folder of the PATH and run `packaging/linux/install.sh` for the icons, the
desktop entry and the skill. On Windows, `cargo build -p olivin` makes `target\debug\olivin.exe`.
`packaging/README.md` has the details.

## Build and run

```sh
cargo run -p olivin                                  # the vault picker
cargo run -p olivin -- <vault folder>                # open a vault
cargo run -p olivin -- <vault folder> <note> --graph # … with a note and the graph open
```

The app icon is in `assets/app-icon/`. A program started with `cargo run` has no icon of its own on macOS and
Linux: `packaging/macos/bundle.sh` makes `target/debug/Olivine.app`, and `packaging/linux/install.sh` installs a
desktop entry; on Windows the build puts the icon into the program file.

`OLIVIN_PERF=1` prints load, graph and frame timings to stderr. `OLIVIN_QUIT_AFTER=<seconds>` makes the app
quit by itself, for scripted checks.

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Those three commands are the gates; none of them may report a warning.

## Prerequisites

Rust is needed through [rustup](https://rustup.rs): `rust-toolchain.toml` pins the version, and rustup installs
it on the first `cargo` command in this directory.

| Platform | What else |
|---|---|
| macOS | Xcode command line tools (`xcode-select --install`); gpui compiles its Metal shaders with `xcrun`. |
| Linux | `pkg-config`, `libfreetype-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev` (gpui's wayland and x11 features link `libxkbcommon` and `libxkbcommon-x11`, and probe `freetype2`). To run the app, a Vulkan driver such as `mesa-vulkan-drivers` or the vendor driver. |
| Windows | Visual Studio C++ Build Tools with the Windows SDK; the MSVC linker and `rc.exe` are used. |

`.github/workflows/ci.yml` builds and tests all three platforms on every push to `main` and every pull request.
Its first run, on 2026-12-23, failed on all three: on Linux the code did not compile, on macOS and Windows some tests
failed. So far Olivine is used and tested on macOS only.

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
| `olivin-pdf-view` | The PDF reader view. | yes |
| `olivin-epub` | An EPUB book read for the reader: package, reading order, table of contents, chapters as Markdown, resources, find. | no |
| `olivin-epub-view` | The EPUB reader view. | yes |
| `olivin-terminal-view` | The terminal view: the grid, keys, mouse, selection. | yes |
| `olivin-agents` | The agent window without its look: Claude Code, Codex and notagent-lite driven as processes, conversation, diff, history. | no |
| `olivin-agent-view` | The agent window: messages, approvals, input. | yes |
| `olivin-bases` | A `.base` file: the expression language, the file as data, the rows of a view. | no |
| `olivin-base-view` | The base view: table, cards, list and Kanban. | yes |
| `olivin-web-view` | A web page as a gpui element. | yes |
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
License 1.1). Diagrams are drawn by [mermaid-rs-renderer](https://crates.io/crates/mermaid-rs-renderer) (MIT).
The scripts that let an agent steer a web page come from NotMux (MIT), which ported them from
[agent-browser](https://github.com/vercel-labs/agent-browser) by Vercel Labs (Apache-2.0); they were changed here.
`packaging/THIRD-PARTY-NOTICES.md` has their notices. The app icon was painted for Olivine; its prompt and the
script that makes its sizes are in `assets/app-icon/`.
