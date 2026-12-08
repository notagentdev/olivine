# Olivin

A local-first knowledge base in the spirit of Obsidian: a folder of Markdown notes is a *vault*, the links
between the notes form a knowledge graph, and free-form canvases are *whiteboards* stored in the open
[JSON Canvas](https://jsoncanvas.org) format. Olivin is a desktop app written in Rust with
[gpui](https://crates.io/crates/gpui), one code base for macOS, Windows and Linux.

## What works today

- **Look.** A dark and a light theme after the default look of Obsidian, with the green of olivine as the
  accent. The app follows the appearance of the system; the button at the foot of the ribbon, or
  Cmd/Ctrl-Shift-T, steps through system, dark and light, and the choice is kept in
  `<config dir>/olivin/settings.json`. `docs/design.md` has every size and colour with its source.
- **Vaults.** Pick a folder as a vault, or one of the vaults opened before. The vault loads in the background;
  the file tree stays quick with 10,000 files. Changes made by other programs show up while the app is open.
- **Notes.** Each note opens in its own tab. The editor shows the Markdown source in a readable column with its
  styles (headings larger and bold, strong text bold, emphasis italic, markup faint, links underlined, tags and
  code on a patch, quotes with a bar) and has selection, undo and IME. The line above a note shows its path and
  goes back and forward through the files visited; a box at the bottom right counts backlinks, words and
  characters. Changes are saved one second after the last keystroke and before a tab or the vault closes. A click
  on a link with Cmd (macOS) or Ctrl held follows it, and creates the note if it does not exist yet.
- **Finding.** Cmd/Ctrl-O opens a note by typing part of its name, or creates it. Cmd/Ctrl-Shift-F searches the
  text of all notes and jumps to the line. A panel at the right lists the notes that link to the open note and
  the files it links to.
- **Files.** A right click in the file tree renames, moves to the vault's `.trash` folder, and creates notes and
  folders inside a folder. A rename rewrites the links that point to the file, so none breaks.
- **Knowledge graph.** Notes, unresolved links and tags as a force-directed graph: pan, zoom about the cursor,
  drag nodes, hover to see a node's neighbours, click a node to open the note. Switches for tags, unresolved
  links, orphans and attachments; the whole vault, or the surroundings of the open note up to three links away.
  The layout runs on its own thread. The view draws only while something moves, and while it moves it draws
  only the most connected edges: at most 20,000, fewer in a very large window. At rest it draws them all.
- **Whiteboards.** `.canvas` files in the open JSON Canvas format: cards, groups and edges; select, move, resize,
  connect, delete, undo; double-click to write on a card or to create one. A note can be put on a board as a
  card that shows its text. Buttons on the board zoom, fit, undo, redo and add a card.

Keys (Cmd on macOS, Ctrl elsewhere): N new note, Shift-N new whiteboard, W close tab, 1 to 9 and Alt-Left /
Alt-Right switch tabs, G graph, Shift-G whole vault or open note in the graph, O quick switcher, Shift-F
search, Shift-L links panel, Shift-T theme, [ and ] back and forward, Q quit; F2 renames the open file. On a whiteboard, Shift-1 fits the board and
Shift-2 the selection.

Not there yet: a rendered preview that hides the Markdown markup, find and replace inside a note, drag and drop
in the file tree, a settings view, an app icon, sync, plugins. Links inside `.canvas` files are not rewritten on a
rename.

Measured on an Apple M-series laptop (120 Hz display, window 1200 × 800) with the development profile, on a
generated vault of 10,000 notes and 44,000 links: the vault opens in 0.3 to 0.4 s once the files are in the
system's cache, the graph (10,050 nodes, 44,202 edges, all on screen) is built in 0.1 s and drawn at 114 to
120 frames per second while the layout moves, also in a window of 2624 × 1696; a full-text search takes 4 ms, finding a file by name 5 ms, and
renaming a note that 20 others link to 0.15 s. Make such a vault with
`cargo run -p olivin-vault --example gen_vault -- <new folder> 10000`.

## Build and run

```sh
cargo run -p olivin                                  # the vault picker
cargo run -p olivin -- <vault folder>                # open a vault
cargo run -p olivin -- <vault folder> <note> --graph # … with a note and the graph open
```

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
It has not run yet: so far the code has been built and run on macOS only.

## Crates

| Crate | What it is | gpui |
|---|---|---|
| `olivin-core` | Shared contracts: `VaultPath`, `ParsedNote`, `GraphData`, `Vec2`/`Rect`/`Camera`. | no |
| `olivin-vault` | A vault on disk: scan, read, write, watch; list of known vaults. | no |
| `olivin-markdown` | Text of a note → `ParsedNote` (links, tags, headings, front matter). | no |
| `olivin-index` | `ParsedNote`s → link resolution, backlinks, `GraphData`. | no |
| `olivin-layout` | Force-directed layout: `Simulation`, background `LayoutHandle`. | no |
| `olivin-canvas` | Whiteboard document, JSON Canvas 1.0. | no |
| `olivin-ui` | The two themes, icons, shared sizes, gpui ↔ core conversions. | yes |
| `olivin-graph-view` | The graph view. | yes |
| `olivin-whiteboard` | The whiteboard view. | yes |
| `olivin-editor` | The note editor. | yes |
| `olivin` | The app: window, sidebar, tabs. | yes |

`docs/contracts.md` has the public API of each crate, `docs/design.md` the look of every view, and `AGENTS.md`
the conventions for working on the code.

## Credits

The icons inside the app are [Codicons](https://github.com/microsoft/vscode-codicons) by Microsoft and
contributors, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The files are unchanged;
the licence text and the source commit are in `crates/olivin-ui/assets/icons/`.
