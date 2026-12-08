# Olivin

A local-first knowledge base in the spirit of Obsidian: a folder of Markdown notes is a *vault*, the links
between the notes form a knowledge graph, and free-form canvases are *whiteboards* stored in the open
[JSON Canvas](https://jsoncanvas.org) format. Olivin is a desktop app written in Rust with
[gpui](https://crates.io/crates/gpui), one code base for macOS, Windows and Linux.

## What works today

A skeleton of the whole app:

- **Vaults.** Pick a folder as a vault, or one of the vaults opened before. The vault loads in the background;
  the file tree stays quick with 10,000 files. Changes made by other programs show up while the app is open.
- **Notes.** Each note opens in its own tab, in a plain-text editor with selection, undo and IME. Changes are
  saved one second after the last keystroke and before a tab or the vault closes. Links are coloured; a click
  with Cmd (macOS) or Ctrl held follows a link, and creates the note if it does not exist yet.
- **Knowledge graph.** Notes, unresolved links and tags as a force-directed graph: pan, zoom about the cursor,
  drag nodes, hover to see a node's neighbours, click a node to open the note. The layout runs on its own
  thread and the view only draws while something moves.
- **Whiteboards.** `.canvas` files in the open JSON Canvas format: cards, groups and edges; select, move, resize,
  connect, delete, undo; double-click to write on a card or to create one.

Not there yet: Markdown preview, search, a backlinks panel, renaming and deleting files from the app, settings,
sync, plugins.

Measured on an Apple M-series laptop with the development profile, on a generated vault of 10,000 notes and
44,000 links: the vault opens in 1.3 s, the graph (10,050 nodes, 44,202 edges, all on screen) is built in 59 ms
and drawn at about 100 frames per second while the layout moves. Make such a vault with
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
| `olivin-ui` | Theme, gpui ↔ core conversions. | yes |
| `olivin-graph-view` | The graph view. | yes |
| `olivin-whiteboard` | The whiteboard view. | yes |
| `olivin-editor` | The note editor. | yes |
| `olivin` | The app: window, sidebar, tabs. | yes |

`docs/contracts.md` has the public API of each crate; `AGENTS.md` has the conventions for working on the code.
