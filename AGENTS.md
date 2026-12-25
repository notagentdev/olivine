# Olivine

A local-first knowledge base like Obsidian: vaults of Markdown notes, a knowledge graph, whiteboards.
Rust 1.95.0 + gpui 0.2.2, one code base for macOS, Windows and Linux.

Project language is English: code, comments, commit messages, docs.

The name people read is **Olivine**, the English name of the mineral: window titles, menus, dialogs, docs, comments.
Identifiers keep `olivin`: crate and package names, the program file, folders, bundle and desktop ids, icon file
names, environment variables. Do not rename them.

## Hard rules

These are checked before anything is merged. Work that breaks one is rejected.

1. **Clippy is 0/0.** `cargo clippy --workspace --all-targets -- -D warnings` prints no warning and no error. Do not silence a lint with `#[allow]`; fix the code.
2. **No `unwrap()` and no `expect()` in production code.** Not one. Handle the error: `?`, `match`, `let … else`, `unwrap_or`, `unwrap_or_default`, `ok_or`. Tests (`#[cfg(test)]`, `tests/`) may use them. `panic!`, `todo!`, `unimplemented!`, `unreachable!` and indexing or slicing that can go out of bounds (`a[i]`, `&s[a..b]`) are the same thing in disguise: not in production code. Clippy denies `unwrap`, `expect`, indexing and string slicing; iterate, or use `get` and handle `None`.
3. **No `unsafe`.** It is forbidden workspace-wide.
4. **Do not touch the Rust toolchain.** Never run `rustup update`, `rustup default`, `rustup toolchain install` or `rustup component add`. The toolchain is pinned in `rust-toolchain.toml` and is already installed.
5. **Save disk space.** Never build with `--release`. Never change `[profile.*]` in the root `Cargo.toml` (no debug info, no incremental caches, on purpose). Do not set `CARGO_TARGET_DIR`. Do not create extra target directories.
6. **Cross-platform.** No code that only works on one OS. Paths go through `std::path` and `olivin_core::VaultPath`; never build paths with string concatenation or assume `/`. Key bindings use gpui's `secondary` modifier (Cmd on macOS, Ctrl elsewhere), never `cmd` or `ctrl` directly.
7. **Stay in your crate.** A task names the crate you own. Do not edit other crates, the root `Cargo.toml`, `AGENTS.md` or `docs/`. If a contract in another crate is wrong or missing something, do not work around it and do not change it: tell the orchestrator.
8. **Tests come with the code.** New logic has tests in the same crate. `cargo test -p <your crate>` passes. In a view, every interaction you add (a click, a key, a drag) gets a headless UI test with simulated input: `docs/gpui.md`, "Headless UI tests".

## Commands

Run from the repository root (your worktree root).

| What | Command |
|---|---|
| Build one crate | `cargo build -p <crate>` |
| Test one crate | `cargo test -p <crate>` |
| Lint everything | `cargo clippy --workspace --all-targets -- -D warnings` |
| Format | `cargo fmt --all` |
| Run the app | `cargo run -p olivin` |

Format before you commit. `rustfmt.toml` sets the line width.

## Layout

| Crate | What it is | gpui |
|---|---|---|
| `olivin-core` | Shared contracts: `VaultPath`, `ParsedNote`, `GraphData`, `Vec2`/`Rect`/`Camera`. Owned by the orchestrator. | no |
| `olivin-vault` | A vault on disk: scan, read, write, watch; list of known vaults. | no |
| `olivin-markdown` | Text of a note → `ParsedNote` (links, tags, headings, front matter) and `Syntax` (every line and inline element, for the editor). | no |
| `olivin-index` | `ParsedNote`s → link resolution, backlinks, `GraphData`; search terms. | no |
| `olivin-layout` | Force-directed layout: `Simulation`, background `LayoutHandle`. | no |
| `olivin-canvas` | Whiteboard document, JSON Canvas 1.0. | no |
| `olivin-ui` | The two themes, icons, shared sizes, gpui ↔ core conversions. Owned by the orchestrator. | yes |
| `olivin-graph-view` | The graph view. | yes |
| `olivin-whiteboard` | The whiteboard view. | yes |
| `olivin-editor` | The note editor. | yes |
| `olivin-agent-api` | The agent API without the app: wire, method list, access rules, profiles, server, client. | no |
| `olivin-cli` | The command line program of the agent API. | no |
| `olivin-terminal` | A shell in a pseudo-terminal (port of NotTerm's terminal core). | no |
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
| `olivin-agents` | The agent window without its look: Claude Code driven as a process, conversation, diff, history. | no |
| `olivin-agent-view` | The agent window: messages, approvals, input. | yes |
| `olivin` | The app: window, sidebar, tabs. Owned by the orchestrator. | yes |

`docs/contracts.md` has the public API each crate must provide. `docs/design.md` has the look of every view: sizes, colours by theme field, icons. `docs/gpui.md` has the gpui patterns that are verified to work here.

## Dependencies

Add a third-party crate only when it replaces real work, and add it to your own crate's `Cargo.toml` with a version (not to `[workspace.dependencies]`). Prefer crates already in `Cargo.lock`.

## gpui

gpui 0.2.2 from crates.io. Its API differs from other versions and from most examples on the web, so do not write gpui code from memory. Read `docs/gpui.md` first, then the real source and examples:

`~/.cargo/registry/src/index.crates.io-*/gpui-0.2.2/` (`src/`, `examples/`)

Colours come from `olivin_ui::theme(cx)`, read in every frame: there is a dark and a light theme, and the user can switch while the app runs. Icons come from `olivin_ui::icon` and `olivin_ui::icon_button`, sizes from the constants of `olivin-ui`. Pan/zoom math comes from `olivin_core::Camera`. Do not duplicate any of them.

## Git

Commit to the branch of your worktree. Small commits, imperative subject, no trailing period. Never push, merge, rebase or switch branches, and never create worktrees.
