# Olivin

A local-first knowledge base in the spirit of Obsidian: a folder of Markdown notes is a *vault*, the links
between the notes form a knowledge graph, and free-form canvases are *whiteboards* stored in the open
[JSON Canvas](https://jsoncanvas.org) format. Olivin is a desktop app written in Rust with
[gpui](https://crates.io/crates/gpui), one code base for macOS, Windows and Linux.

## What works today

The building blocks are implemented and tested:

- A vault on disk: scanning a folder, reading, writing and deleting notes, a persisted list of known vaults,
  and a file watcher for changes made outside the app.
- Note parsing: wikilinks, embeds, Markdown links, tags, headings and front matter, with byte ranges that point
  back into the source text, ignoring code blocks and inline code.
- A link index: Obsidian-style resolution of link targets, backlinks, unresolved targets, and the graph data
  the view draws.
- A force-directed layout running on a background thread, publishing position snapshots.
- JSON Canvas documents: load, save (preserving unknown fields), edit and undo.
- The views: an interactive graph, an infinite whiteboard, and a plain-text Markdown editor.

The app itself is still a shell: `cargo run -p olivin` opens a window with Note, Graph and Whiteboard tabs that
show built-in demo content. Opening a real vault from the app is not wired up yet, and there is no search, sync,
plugin system or Markdown preview.

## Build and run

```sh
cargo run -p olivin
```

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
