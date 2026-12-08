# Olivin Skeleton: Vaults, Knowledge Graph, Whiteboard

## Objective

Olivin is a local-first knowledge base in the spirit of Obsidian: a folder of Markdown notes (a vault), a knowledge graph built from the links between notes, and a whiteboard for free-form canvases. This plan covers the skeleton only: a desktop app that opens a vault, lists and edits its notes, shows a fluid interactive graph of the vault, and opens and edits whiteboard files.

Stack: Rust 1.95.0 (the locally installed toolchain, pinned per project, never updated globally) and gpui 0.2.2 from crates.io. Targets: macOS, Windows and Linux from one code base.

The top quality goal is a fluid graph view: panning, zooming and dragging stay smooth at display refresh rate on a vault with several thousand notes.

Assumptions made where the request was open:

- Vaults are plain folders and stay compatible with Obsidian: Markdown notes with wikilinks, whiteboards stored in the open JSON Canvas format with the canvas file extension.
- The editor in the skeleton is a plain-text Markdown editor, not a rich live preview.
- No sync, plugins, search index or mobile targets in this phase.
- The repository is local for now; a remote is added when the user decides so. The cross-platform CI workflow is written now and starts working once a remote exists.

Execution model: one orchestrator (root) and up to eight notagent-lite workers on the deepseek-v4.1-flash-1017 model with high thinking, driven through notmux orchestration. Every worker follows the lazy-coder skill, works in its own git worktree under the worktrees folder inside the project, owns one crate, and never merges or pushes. The orchestrator defines the contracts first, verifies each result by building and testing it, and integrates the branches itself.

## Implementation Plan

- [x] 1. Create the git repository, the Cargo workspace pinned to Rust 1.95.0 and gpui 0.2.2, the worktrees folder, and the conventions file every worker reads, so parallel work starts from one agreed base.
- [x] 2. Write the shared core crate by hand: relative vault paths, the parsed-note and graph data types, and the two-dimensional camera math, because these are the contracts that let eight crates be built independently.
- [x] 3. Put a compiling app shell on main that opens a gpui window with a sidebar and a tab area with placeholder panes, proving the toolchain and giving workers verified gpui patterns to copy.
- [x] 4. Give the layout crate and the canvas crate their final public interfaces with naive but working internals, so the two view crates can build against them while the real engines are written.
- [x] 5. Build the workspace once and clone the build output into each worktree, so no worker spends its first twenty minutes compiling gpui from zero.
- [x] 6. Worker vault: opening a folder as a vault, scanning it, reading, writing, creating, renaming and deleting notes, a persisted list of known vaults, and file watching for external changes.
- [x] 7. Worker markdown: extract wikilinks, embeds, Markdown links, tags, headings and front matter from a note while ignoring code, as the single source of truth for what a note links to.
- [x] 8. Worker index: resolve link targets to notes with Obsidian-style rules, keep backlinks and unresolved targets, update incrementally, and produce the graph data the view shows.
- [x] 9. Worker layout engine: a force simulation with Barnes-Hut repulsion, link springs, cooling and pinned nodes, running on a background thread and publishing position snapshots, with a benchmark for large graphs.
- [x] 10. Worker graph view: a gpui view that draws the snapshot with batched edges, instanced node quads, culling and zoom-dependent labels, with smooth pan, zoom about the cursor, hover highlight and node dragging.
- [x] 11. Worker canvas model: the JSON Canvas document with loading and saving that preserves unknown fields, editing operations, hit testing and undo, tested against documents written by Obsidian.
- [x] 12. Worker whiteboard view: a gpui infinite canvas that draws cards, groups and connecting edges and supports selecting, moving, resizing, creating and deleting cards.
- [x] 13. Worker editor: a minimal multi-line plain-text editor view in gpui with cursor, selection, clipboard, input-method support and saving, since gpui ships only a single-line example.
- [x] 14. Verify every worker result by reading the diff and running its build and tests, then merge the branches into main one at a time, fixing interface drift at the seams.
- [x] 15. Wire the real crates into the app shell: vault picker and recent vaults, file tree, opening notes in the editor, the graph tab fed by the index, whiteboard tabs, and live refresh from the file watcher.
- [x] 16. Measure the graph view on a generated vault of several thousand notes and tune simulation and drawing until frame times stay within one display refresh during pan, zoom and drag.
- [ ] 17. (Workflow added in `.github/workflows/ci.yml`; it has not run, the repository has no remote yet, so platform differences are still unknown.) Add the continuous-integration workflow that builds and tests on macOS, Windows and Linux, and resolve platform differences it reveals in paths, key bindings and system libraries.

### Second stage: the first features on the skeleton

- [x] 18. Show notes as styled Markdown source in the editor, and give the editor a single-line input mode for search fields.
- [x] 19. Add name matching, full-text search, link rewriting for renames and the local graph to the index.
- [x] 20. Keep the graph view within one display refresh at 10,000 nodes by lowering detail while the picture moves, with the full picture at rest.
- [x] 21. Let whiteboard file cards show their note, add fit-to-view keys and a way to add a note as a card.
- [x] 22. Add the links panel, the workspace keys and quitting with a save to the app.
- [x] 23. Build the quick switcher, the search panel, renaming and deleting from the sidebar, graph filters and the local graph into the app on top of steps 18 to 22.

### Third stage: the look

- [x] 24. Collect 20 reference screenshots of Obsidian, measure its colours and sizes, and write the design reference `docs/design.md` with the source of every value. Rationale: the look is built from facts, and six workers need one reference.
- [x] 25. Add the Codicons subset (CC BY 4.0) with its licence note to `crates/olivin-ui/assets/icons/`. Rationale: the icons inside the app.
- [x] 26. Have five app icon variants painted, each an olivine crystal, and build an icon set from each (`assets/app-icon-candidates/`, not under version control until one is chosen).
- [x] 27. Give `olivin-ui` a dark and a light theme with the olivine accent, switching at run time, the icons as elements and the shared metrics (`docs/contracts.md`, "olivin-ui").
- [x] 28. Restyle the window frame in the app: header with tabs, ribbon, view header with history, status box, theme switch with a settings file.
- [x] 29. Restyle the sidebar, the file tree, the menu and the vault picker.
- [x] 30. Restyle the quick switcher, the search panel, the links panel and the graph controls.
- [x] 31. Restyle the editor: readable column, heading sizes, faint markup, links, tags, code, quotes.
- [x] 32. Restyle the graph view with the new colours, dimming on hover and a live theme change, at the same frame rate.
- [x] 33. Restyle the whiteboard: dot grid, cards and groups by colour, floating controls.
- [x] 34. Put the chosen app icon into the app and the bundles, and bring `README.md` in step with the look.

### Fourth stage: Live Preview, graph groups, splitters

- [x] 35. Write the look and the behaviour of Live Preview, tables, graph groups, splitters and movable tabs into `docs/design.md`, and the new APIs into `docs/contracts.md`. Rationale: every worker of this stage builds against the same reference.
- [x] 36. Add the eight-colour palette and five more icons to `olivin-ui`. Rationale: graph groups and callouts need colours the theme does not have yet (blue, pink).
- [x] 37. Add `syntax` and `SyntaxCache` to `olivin-markdown`, on `pulldown-cmark` plus Obsidian's own syntax. Rationale: Live Preview needs the full structure of a note with the place of every syntax character; a tested CommonMark parser is safer than growing the hand-written one.
- [x] 38. Add search terms with operators (`path:`, `file:`, `tag:`, `content:`, `line:`, `OR`, `-`) to `olivin-index`. Rationale: a graph group is defined by a search term, as in Obsidian.
- [x] 39. Let the graph view draw groups of nodes in given colours. Rationale: the drawing half of graph groups.
- [x] 40. Give the editor its two modes and the mapping between source and what is drawn, hiding the markup that the existing styles already mark. Rationale: the offset mapping is the risky core of Live Preview and can be built and tested before the new syntax exists.
- [x] 41. Add splitters for the sidebar and the links panel and moving of tabs by dragging to the app.
- [x] 42. Add the groups to the graph controls of the app: terms, colours, saving per vault, and the search index fed with tags.
- [x] 43. Move the editor onto `syntax`: every inline element, list markers, quotes, rules, code blocks and front matter drawn as designed, with one file per kind of block.
- [ ] 44. Build tables in the editor: the grid, editing in cells, keys and the menu.
- [ ] 45. Build task boxes, callouts, footnotes and the list keys (continue a list on enter, indent with tab) in the editor.
- [ ] 46. Build images and embedded notes in the editor, with the app giving it the files of the vault; add the switch between the two modes and opening of external links to the app.
- [ ] 47. Bring `README.md` and the contracts in step, run the full gates and the app on the 10,000-note vault.

## Verification Criteria

- The workspace builds without warnings and all tests pass on the pinned toolchain with one build command and one test command from the repository root.
- Starting the app, choosing a folder with Markdown notes, and reopening the app shows that vault again in the list of recent vaults.
- Editing and saving a note changes the file on disk; a change made to a file outside the app appears in the app without restarting.
- A note that links to another note produces an edge in the graph; a link to a missing note produces a distinct unresolved node; removing the link removes the edge.
- The layout benchmark advances a graph of 5,000 nodes and 20,000 edges in under 4 milliseconds per simulation step on the development machine.
- With that graph on screen, pan, zoom and node drag hold at least 60 frames per second, and the view stops redrawing once the simulation has settled and the pointer is idle.
- A canvas file written by Obsidian loads, displays its cards and edges, and after a save differs from the original only where the user changed it.
- Clicking a node in the graph opens the note in the editor.
- The continuous-integration workflow passes on macOS, Windows and Linux once a remote repository exists.

## Potential Risks and Mitigations

1. **Workers write gpui code against an API they remember wrongly, and it does not compile.**
   Mitigation: the orchestrator lands a compiling shell first, documents the verified patterns, points workers at the gpui source and examples in the local cargo registry, and requires a successful build before a worker may report success.

2. **Eight independently written crates do not fit together.**
   Mitigation: shared types live in one core crate written before any worker starts; crates that others depend on get their public interface fixed up front; workers may not change the core crate and must message the orchestrator instead.

3. **The graph view stutters on large vaults.**
   Mitigation: simulation runs off the UI thread; drawing uses a small number of batched paths and instanced quads rather than one draw per edge; labels are shaped once and shown only when zoomed in; the benchmark and the measured frame time are acceptance criteria rather than afterthoughts.

4. **Eight parallel builds exhaust the machine or the disk.**
   Mitigation: each worktree starts from a copy-on-write clone of an already built output folder; workers on crates without gpui build only their own crate.

5. **Code that works on macOS fails on Windows or Linux, which cannot be built locally.**
   Mitigation: platform-neutral path handling and gpui's portable key modifier from the start; no platform-specific code outside gpui; the three-platform workflow is part of the skeleton, and its first run is treated as an expected round of fixes.

6. **The plain-text editor grows into a large project of its own.**
   Mitigation: its scope is fixed to what the skeleton needs; wrapping, syntax colouring and live preview are named as out of scope.

7. **A worker reports success for work that is incomplete.**
   Mitigation: a report is treated as a claim; the orchestrator builds, tests and reads every branch before merging and sends work back with concrete findings.

## Alternative Approaches

1. gpui from the Zed git repository instead of crates.io: newer features, but an unpinned moving target with a very large checkout; rejected for the skeleton, reconsidered if 0.2.2 blocks something.
2. A ready-made component library for gpui: would give an editor, tabs and trees quickly, but the published versions build on a fork of gpui rather than gpui 0.2.2; rejected to keep one UI foundation.
3. A custom GPU renderer for the graph outside gpui's drawing layer: the highest ceiling for very large graphs, at the cost of platform-specific surface handling; kept as the upgrade path if batched gpui drawing cannot hold the frame rate.
4. One shared worktree with strict file ownership instead of one worktree per worker: less disk and no merging, but parallel builds would block each other and one broken crate would stop everyone; rejected.
5. A layout computed once and then frozen instead of a live simulation: trivially smooth, but dragging and incremental growth of the graph would feel dead; rejected because fluidity includes interaction.
