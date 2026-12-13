# PDF viewer research — Olivine

## 1. Inventory

Sources: H = English help under `/private/tmp/claude-501/s/644716530777/scratchpad/plugins/obsidian-help/en/`; P = H `Linking notes and files/PDFs.md`; + = [PDF++ README](https://github.com/RyotaUshio/obsidian-pdf-plus/blob/master/README.md), fetched from GitHub, not plugin source. Headings below refer to those files; “intro” means before the first subsection. G = assignment Goal, not a claim that help specifies the behavior. Ctrl/Cmd means Ctrl on Windows/Linux, Command on macOS (P Search a PDF). Items from other help pages are included where they affect PDFs; generic note-editing features are not PDF controls.

### File format and file actions

- F1 Open a vault `.pdf` in a built-in tab by selecting it in the explorer. — H Files and folders/Accepted file formats.md, intro; P Open a PDF.
- F2 Drop or paste an attachment in a note to copy it into the vault and embed it; alternatively download directly into the vault. — H Editing and formatting/Attachments.md, Add an attachment.
- F3 Choose the vault root (default), specified folder, note folder or a subfolder under it for imported attachments; create missing destination as needed. — H Editing and formatting/Attachments.md, Change default attachment location.
- F4 Drag an existing file into a note to link it; drag it onto a folder to move it. — H Plugins/File explorer.md, intro.
- F5 Mobile only: use the attachment control to insert or link a file instead of desktop drag/drop. — H Files and folders/Accepted file formats.md, Embed files.
- F6 Use the PDF tab’s More options to rename or move; fewer actions than on notes, exact subset not found. — P Open a PDF; H User interface/More options menu.md, Open the menu.
- F7 In explorer select multiple items with Alt/Option-click or a range with Shift, then drag or use the move picker. — H Plugins/File explorer.md, Move a file or folder.
- F8 Rename with Enter or menu; delete via menu with confirmation. — H Plugins/File explorer.md, Rename a file or folder; Delete a file or folder.
- F9 Desktop explorer menu: open in new tab, split right or new window. — H Plugins/File explorer.md, Use the context menu, Desktop.
- F10 Duplicate a file or bookmark it with Bookmarks enabled. — H Plugins/File explorer.md, Use the context menu, Desktop.
- F11 Copy vault-relative path, absolute path or Obsidian URL. — H Plugins/File explorer.md, Use the context menu, Desktop.
- F12 Reveal in the system file browser or launch the default app. — H Plugins/File explorer.md, Use the context menu, Desktop.
- F13 With Sync, inspect file history. — H Plugins/File explorer.md, Use the context menu, Desktop.
- F14 Core cannot write highlights or annotations; edit elsewhere and open the changed vault copy. — P Open a PDF.

### Views, navigation, layout and keys

- V1 Show or hide the sidebar from the toolbar (same toolbar on mobile). — P Open a PDF.
- V2 Choose a sidebar of miniature page previews. — P Navigate a PDF.
- V3 Switch to the document outline if supplied. — P Navigate a PDF.
- V4 Reveal the current page by highlighting its outline entry. — P Navigate a PDF.
- V5 Read the current page in the page field or type a number to jump; Enter confirms. — P Open a PDF; + Keyboard shortcut commands.
- V6 Zoom in and out from the toolbar; steps, limits and wheel modifiers not found. — P Open a PDF.
- V7 Fit to width or height via display options. — P Change how a PDF looks.
- V8 Show a single page at a time. — P Change how a PDF looks.
- V9 Pair pages with odd pages left (1–2, then 3–4). — P Change how a PDF looks.
- V10 Pair pages with even pages left (1 alone, then 2–3). — P Change how a PDF looks.
- V11 Enable theme adaptation to darken PDF colors in dark mode. — P Change how a PDF looks.
- V12 Scroll through pages. Continuous versus paginated behavior and defaults not found. — G; + PDF internal links enhancement mentions scroll position.
- V13 Follow an internal PDF link to its destination. Exact destination types not found. — G; + PDF internal links enhancement.
- V14 Follow an external link inside a PDF. Schemes, prompts and target window not found. — G; not specified in P. Distinct from sending the PDF itself to an external app.
- V15 Navigate via thumbnail or outline entry. Exact activation gestures beyond contextual copying not found. — G; P Navigate a PDF identifies the controls.

### In-document query (desktop only, P Search a PDF for every row)

- Q1 Ctrl/Cmd+F opens search; type a query to find text. — P Search a PDF.
- Q2 Use up/down controls to step backward/forward through results. Wrapping and count display not found. — P Search a PDF.
- Q3 Toggle exact case with Aa. — P Search a PDF.
- Q4 Toggle highlighting all matches in search settings. — P Search a PDF.
- Q5 Toggle sensitivity to accents in search settings. — P Search a PDF.
- Q6 Restrict to whole words in search settings. — P Search a PDF.
- Q7 Close search with its close button; other dismissal keys not found. — P Search a PDF.

### Selection, links and embeds

- L1 On desktop select text and right-click to copy plain text. — P Copy text from a PDF.
- L2 Copy as quote gives a Markdown blockquote, blank line and linked passage. — P Copy text from a PDF.
- L3 Copy just the selection link, e.g. `[[Paper.pdf#page=1&selection=32,0,32,14|Paper, page 1]]`; the four integers’ semantics and multi-page encoding are not found. — P Copy text from a PDF.
- L4 Mobile only: selection opens the system text menu; no linked quote or copy-selection-link. — P Copy text from a PDF.
- L5 Right-click a thumbnail to copy a numbered page link into a note. — P Navigate a PDF.
- L6 Right-click a named outline item to copy its section link; mobile only: long-press it. Exact fragment format not found. — P Navigate a PDF.
- L7 Open a note link at its page or passage; selection/annotation links highlight the target. — P intro, Copy text from a PDF; + CSS customization / Text highlights.
- L8 Copy an existing annotation link with a title/page alias from the native context menu; exact syntax not found. — + Right-click menu options (indirect evidence, not in P).
- L9 Prefix an internal link with `!` to embed the live PDF, e.g. `![[Paper.pdf]]`. — H Linking notes and files/Embed files.md, intro and Embed a PDF in a note.
- L10 Start the embed on a page using `#page=3`. — H Linking notes and files/Embed files.md, Embed a PDF in a note.
- L11 Constrain height in pixels with `#height=400`, or combine as `#page=3&height=400`. — H Linking notes and files/Embed files.md, Embed a PDF in a note.
- L12 Operate the same toolbar inside an embed. — P Embed a PDF.
- L13 Choose Edit this block to change the embed source. — P Embed a PDF.
- L14 Preview PDF links in popovers; embed height also affects previews. — + Opening links to PDF files / Other options (describes core).

### Note export and adjacent features (not reading controls)

- E1 Run Export to PDF from the note’s More options or command palette, also on mobile since v1.15; settings can differ, exact mobile subset not found. — P Export a note to PDF; H User interface/More options menu.md, Manage the note.
- E2 Open the palette with Ctrl/Cmd+P, fuzzy filter, choose with arrows and Enter; pin frequently used commands. — H Plugins/Command palette.md, intro and Pinned commands.
- E3 Include the file name as title. — P Export a note to PDF.
- E4 Choose A3, A4, A5, Legal, Letter or Tabloid. — P Export a note to PDF.
- E5 Switch to landscape. — P Export a note to PDF.
- E6 Choose Default, Minimal or None for margins. — P Export a note to PDF.
- E7 Reduce content scale from full size (100 percent) to fit more. — P Export a note to PDF.
- E8 Confirm export, then choose a save path. — P Export a note to PDF.
- E9 Export uses light styles even in dark mode; load, refresh and enable a print CSS snippet under Appearance to override. — P Export a note to PDF; H Extending Obsidian/CSS snippets.md, Adding a snippet; [forum examples](https://forum.obsidian.md/t/75849), [print reset](https://forum.obsidian.md/t/31761).
- E10 Drag local or external PDFs onto Canvas as file cards. — H Plugins/Canvas.md, Add cards.
- E11 Include/exclude PDFs in selective Sync or specify `pdf` among headless sync file types. — H Obsidian Sync/Sync settings and selective syncing.md, Selective syncing; Headless Sync.md, ob sync-config.
- E12 Publish embedded PDFs; on small/mobile screens they may fail or show only page one, so offer a download and compress large media. — H Obsidian Publish/Publish limitations.md, PDFs; Media files.md, PDFs.
- E13 Import Apple Notes PDF attachments and scans (edits on iOS 17 can become PDFs). — H Import notes/Import from Apple Notes.md, Supported content and Scans.
- E14 Do not assume Samsung annotated PDFs or Logseq PDF annotations migrate. — H Import notes/Import from Samsung Notes.md and Import from Logseq.md, Limitations.

### PDF++ only: settings, annotations and backlinks

- A1 Install community release or BRAT beta; switch features independently, including disabling annotation functionality. — + Installation; Features intro.
- A2 Link a passage from Markdown anywhere in the vault to highlight it without modifying the PDF. — + intro; Backlink highlighting.
- A3 Show highlights for all backlinks by default, or only explicitly colored links. — + Backlink highlighting.
- A4 Register case-insensitive color names and use `&color=red` on a link, or apply one default color without extra syntax. — + Backlink highlighting.
- A5 Ctrl/Cmd-hover by default to open or preview the referring note, configurable. — + Backlink highlighting.
- A6 Double-click a highlight to open its backlink. — + Backlink highlighting.
- A7 Create callouts matching the highlight color without custom CSS. — + PDF++ callouts.
- A8 Filter the backlink pane to the viewer’s current page. — + Backlink pane improvements.
- A9 Hover a highlight or annotation to emphasize its backlink in the pane. — + Backlink pane improvements.
- A10 Hover a pane item to emphasize the corresponding PDF passage or annotation. — + Backlink pane improvements.
- A11 Work with Hover Editor on small screens or Better Search Views plus callouts as an annotation list. — + Getting started / Seamless integration with other community plugins.
- A12 Style native target, backlink and hover highlights independently. — + CSS customization / Text highlights.
- A13 Use named/default RGB variables for callouts; choose colors via metadata within one type or via distinct types. — + CSS customization / Callout colors.
- A14 Style internal-link popovers by named destination, e.g. citation prefix. — + CSS customization / Popover preview of PDF internal links.
- A15 Render Markdown inside sticky notes. — + Misc.

### PDF++ only: writing PDFs (not required by core)

- W1 Explicitly enable experimental editing; add, change or remove highlights visible outside Obsidian; backup advised, document reloads after highlighting. — + Editing PDF files directly; Note on saving annotations directly in PDF.
- W2 Add, edit or remove embedded links; with editing and custom menu enabled paste a copied destination onto selected PDF text. — + Editing PDF files directly; PDF internal links enhancement.
- W3 Run page composer commands to append, insert, remove or extract pages and update related links throughout the vault. — + PDF page composer.
- W4 Right-click outline to add, rename, move or remove entries after authorizing writes; Add to outline command also adds entries. — + Add, rename, move and delete PDF outline items.
- W5 Drag an outline entry under another to reparent it. — + Add, rename, move and delete PDF outline items.
- W6 Edit page labels; exact controls not found. — + Edit page labels.

### PDF++ only: navigation and opening settings

- N1 Ctrl/Cmd-hover internal links for previews. — + PDF internal links enhancement.
- N2 Record internal jumps so Back returns to the previous location. — + PDF internal links enhancement.
- N3 From the custom context menu convert a PDF link to a note link with the same destination. — + PDF internal links enhancement.
- N4 Copy a link restoring current scroll and zoom; exact serialization not found. — + PDF internal links enhancement.
- N5 Reuse an existing PDF tab on unmodified clicks; optionally visually flag it. — + Open PDF links cleverly.
- N6 Open another PDF beside an existing PDF tab to keep a dedicated reading split. — + Open PDF links cleverly.
- N7 Keep keyboard focus outside the viewer after following a link. — + Open PDF links cleverly.
- N8 Always record same-document opens for Back/Forward, rather than only changes of file. — + Opening links to PDF files / Other options.
- N9 Ctrl/Cmd-hover a note link to navigate instead of previewing when the PDF is already open. — + Opening links to PDF files / Other options.
- N10 Clear target highlights after a configurable interval; default not found. — + Opening links to PDF files / Other options.
- N11 Ignore embed height in previews. — + Opening links to PDF files / Other options.
- N12 Desktop only: open links in the OS default PDF app, optionally also internally. — + Integration with external apps.
- N13 Desktop only: focus the same file externally when it gains focus internally. — + Integration with external apps.

### PDF++ only: copy actions, templates and keys

- C1 Click a toolbar palette color with text selected to copy a colored passage link. — + Copy links with ease.
- C2 Bind copy selection/annotation to a hotkey using the toolbar’s chosen action; Ctrl/Cmd+Shift+C is suggested, not a documented default. — + Copy links with ease.
- C3 Bind copy and auto-paste to append to the last note used for pasting links; neither this nor C2 runs from the command palette. — + Copy links with ease.
- C4 Toggle ribbon auto-copy to run the copy action on every selection. — + Copy links with ease.
- C5 Customize output and display text with templates evaluating JavaScript expressions; variable list not found. — + Link copy templates.
- C6 Configure actions per palette item. — + Link copy templates.
- C7 Use a different no-selection template, e.g. current page. — + Link copy templates.
- C8 Suppress or customize the default PDF title/page alias in the context menu. — + Right-click menu options.
- C9 Replace outline context menu to copy formatted section links. — + Copy link to section from PDF outline.
- C10 Drag an outline entry into Markdown to insert a section link. — + Copy link to section from PDF outline.
- C11 Replace thumbnail context menu to copy formatted page links. — + Copy link to page from PDF thumbnail.
- C12 Drag a thumbnail into Markdown to insert a page link instead of image data. — + Copy link to page from PDF thumbnail.
- C13 Bind commands to show outline, show thumbnails or close the sidebar. — + Keyboard shortcut commands.
- C14 Bind zoom in/out and fit width/height. — + Keyboard shortcut commands.
- C15 Bind focus page field, type page, then Enter. — + Keyboard shortcut commands.
- C16 Bind copy-format and display-text-format menus and select by arrow keys. — + Keyboard shortcut commands.
- C17 Bind enable/disable PDF editing. — + Keyboard shortcut commands.
- C18 Use Vim-like bindings including link mode; exact keys not found. — + Credits.

### PDF++ only: embed options

- B1 Embed a rectangular selection using optional `&rect=`; coordinate convention not found. — + intro; Getting started / Rectangular selection embeds.
- B2 Click a PDF embed to open its file. — + Embedding PDF files.
- B3 Crop a selection embed to the passage plus adjustable margin. — + Embedding PDF files.
- B4 Hide the toolbar on page-specific embeds with Style Settings enabled. — + Embedding PDF files.
- B5 Always hide embed sidebar. — + Embedding PDF files.
- B6 Force single-page embeds and previews independent of viewer layout, with local two-page override if toolbar visible. — + Embedding PDF files.
- B7 Suppress selection or annotation highlights in embeds. — + Embedding PDF files.
- B8 Keep embed highlights from expiring. — + Embedding PDF files.
- B9 Disable embed scrolling. — + Embedding PDF files.
- B10 Zoom inside embeds (experimental). — + Embedding PDF files.

## 2. Already in Olivine

Inspected `settings` at `32d0a67`. Numbers below are file lines, not version claims. Contracts describe intended interfaces; they are not proof a feature shipped.

- **F1, F14, N5–N7, N12**: `docs/contracts.md:2660–2679`, “a tab for a picture and for any other file”, and `crates/olivin/src/file_view.rs` provide a file tab opened through explorer, switcher, links or restore, tracking moves/rename/deletion/reload. PDF currently gets icon, name, size and default-app action, not page content. `file_view.rs:36`, `sidebar.rs:490`, `session.rs:282` exclude PDF from in-app types when all-file visibility is off. Existing image load jobs guard against stale results and cap file/decoded sizes (50 MiB/128 MiB, file_view.rs); these are not PDF viewer limits. PDF-specific reuse, focus and auto-external policies not found.
- **F2–F4, L9**: `docs/contracts.md:790,1022,1164–1173` covers placement/import and dragging files. Non-image drop gives a link, not an inline PDF; clipboard path described for pictures, PDF paste not found.
- **F6–F12**: `docs/contracts.md:2604–2626`, “what a menu does with a file”, covers tree file operations including open, split, move, duplicate, rename, delete, copy paths, reveal and external open. Do not equate this with a PDF tab menu. Exact multi-select parity, PDF-specific bookmark/history, new-window and Obsidian-URL parity not established there. **N2, N8**: generic navigation and tab groups (`docs/contracts.md:635,1457`) lack PDF viewport history.
- **L2–L11, L14, A2–A10, B1, C1–C12, N3–N4**: `crates/olivin-core/src/note.rs:30–45` already carries link target, heading/fragment, alias, embed flag, range and Wiki/Markdown form. `docs/contracts.md:327–346,4145,4334,4366` covers attachment resolution, graph and link format options. Preserve the file identity for indexing and rename while interpreting PDF fragments separately. No PDF selection offsets, destinations, highlight geometry, PDF copy formats or page-filtered backlinks found.
- **L9–L14, B2–B10**: `docs/contracts.md:480–510`, `crates/olivin/src/embeds.rs:47–58,217`, `docs/design.md:261` give non-image files including PDF a named clickable box in Live Preview. No live interactive reader, sizing, crop or PDF preview found. **V14**: host URL event already exists (`docs/contracts.md:524`), not PDF action extraction or policy.
- **V1–V11, Q1–Q7, E2, C13–C17**: common themes and toolbar patterns (`docs/design.md:85,715`), palette (`crates/olivin/src/commands.rs:82`, secondary-p), hotkeys (`docs/contracts.md:1178`) can host controls, not PDF-specific state or commands. Pinning parity not found.
- **Q1–Q7, L1–L3**: `docs/contracts.md:5235–5295` Stage 11 describes optional vault-wide PDF text indexing, not selection or Find in this PDF. Contrary to the assignment premise, this checkout has neither `crates/olivin-extract` nor the two PDF dependencies in `Cargo.lock`. At `007efd4` (search work), `Cargo.lock` contains pdf-extract 0.12.1 and lopdf 0.42.0; `crates/olivin-extract/src/lib.rs:46–93` bounds input at 50 MiB, catches panics, loads in memory, attempts empty-password decryption, extracts each page via PlainTextOutput, trims trailing CR/LF and joins with newlines. No retained glyphs, hits or page rasters. Verify integration branch before counting these as shared dependencies.
- **E10**: `AGENTS.md` Layout separates canvas document and whiteboard view; PDF card rendering not established. **F5, L4, mobile L6/E1**: `AGENTS.md` targets macOS, Windows, Linux only. For the other inventory rows, including PDF writing and note export, a matching PDF implementation was not found in inspected contracts/source.

## 3. Proposed build

Proposed ownership, not existing filenames unless cited above. Directory prefixes below are under `crates/`. Each worker owns tests within its named files or its own new crate. Root alone edits shared manifests, module registration, contracts, theme/icon definitions and lockfile, before or after a wave, never concurrently with owners. Use `AGENTS.md` hard rules and `docs/gpui.md` Headless UI tests for every click, drag and key. Keep mobile and Obsidian-specific services outside desktop viewer scope.

|Order / package|Crate and exclusive files|Deliverable and dependencies|
|---|---|---|
|0. Interfaces (root)|root Cargo.toml, Cargo.lock, docs/contracts.md, docs/design.md; olivin-core/src/{lib,pdf}.rs; olivin-ui/src/lib.rs; existing crate manifests/module roots|Choose backend and package boundaries. Define immutable page-space geometry, page ID versus label, destinations, link fragments, render requests, text spans, host events, error/limit policy, UI tokens. Register modules. No engine handles in shared contracts.|
|1a. Engine|new olivin-pdf-engine, entire crate|After 0: open bytes, password/error states, page count/boxes/rotation, pixels, positioned text, outline, internal and URI actions, existing annotations. Own native asset validation and backend conformance fixtures if needed.|
|1b. Targets|new olivin-pdf-links, entire crate|After 0: parse/serialize page, height, selection, annotation and alias; retain unknown fields; generate page/section/quote output respecting Markdown/Wiki options. Validate against real reference fragments before claiming compatibility.|
|1c. Text|new olivin-pdf-text, entire crate|After 0: page-space selection hit testing, reading order, Unicode offset mapping, line joins, copy text and Q1–Q7 matching with reverse mapping to original quads. Test combining marks, ligatures, RTL, rotated text and image-only pages.|
|1d. Layout|new olivin-pdf-layout, entire crate|After 0: V5–V12 geometry, spread parity, mixed sizes, inverse transforms, fit resize, scroll anchoring, visible page/tile ranges and history snapshots.|
|1e. Attachment routing|olivin/src/{file_view,sidebar,session}.rs|After 0: F1, F14 visibility, generation changes, file identity, restore, default-app fallback. Prepare host route only, no UI construction until integration.|
|2a. Session|new olivin-pdf-session, entire crate|After 1a,1c,1d: background engine ownership, bounded raster/thumbnail/text caches, priority/cancellation, progressive find, invalidation by document revision and shared immutable resources for multiple views.|
|2b. Controls|new olivin-pdf-view/src/{toolbar,sidebar,find}.rs|After 0,1d: V1–V11,V15,Q1–Q7, thumbnail and outline menus emitting typed events; independent mock data.|
|2c. Page surface|olivin-pdf-view/src/{surface,selection,overlays}.rs|After 1b–1d: paint only visible pages, theme adaptation, selection, copy/menu, match/target overlays, link hover and hit tests, V12–V14,L1–L8. Mock raster input until session ready.|
|2d. Import|olivin/src/attachments.rs (new dedicated module if needed)|After 1b: handle PDF drop/paste placement and link/embed policy F2–F4; emit editor changes via host.|
|3. Reader assembly|olivin-pdf-view/Cargo.toml, src/{lib,reader}.rs and tests/|After 2a–2c: bind session to controls/surface, independent state per tab/embed, open at fragment, sidebar reveal, error/fallback UI, full simulated interactions.|
|4a. App integration (root)|olivin/src/{lib,main,commands,file_view,session,sidebar,pdf}.rs and host tab/navigation modules|After 1e,2d,3: wire routes, F6–F12, V13–V14 policy, secondary-f and scoped command/hotkey routing, history, file watcher and restore. Root tracks actual shell module names.|
|4b. Embed rendering|olivin-editor/src/{lib,pdf_embed}.rs and editor embed rendering modules|After 3: typed host-supplied live child surface; L9–L13, edit-source affordance, scroll/focus containment. Do not make the editor own vault access.|
|5. Embed integration (root)|olivin/src/{embeds,pdf}.rs, app integration tests|After 4a–4b: resolve live embeds and popovers L9–L14, same toolbar, height and page handling, rename/reload, clipboard-to-note round trips. Cross-platform smoke tests and packaging.|

**Separate follow-ons if approved**, after 5, initially parallel with each other, then one serial root integration pass for host wiring/settings:

- olivin-pdf-view/src/{backlinks,callouts}.rs: A2–A15 with host-provided backlink/hover events; style using theme fields, not external plugin internals.
- olivin-pdf-links/src/{templates,palette}.rs: C1–C12 and custom copy actions; depends on 1b, needs host clipboard and last-note consent.
- olivin/src/pdf_preferences.rs: N1–N13, C13–C18, B1–B10 settings/actions using reader and links; consumes template/backlink events at integration.
- New olivin-pdf-edit crate: W1–W6 only after explicit write-policy decision; produce validated replacement and vault-link rewrite plan, test failures and rollback before wiring commands.
- New olivin-pdf-export crate: E1,E3–E9 with separate pagination, styling and save dialog integration; needs note layout data, not a PDF reader backend alone.
- olivin-whiteboard/src/pdf_card.rs: E10 file cards using session previews. F13,E11–E14 and A1 are service/import/plugin ecosystem concerns, not part of a viewer; no matching Olivine service contract found. Do not add services solely for parity.

## 4. Decisions for the orchestrator

### Engine facts

Versions, SPDX and Rust minima below are from `cargo info` for the specified release; matching release docs and README links follow. “Not found” is not a claim of impossibility. No builds, timings or platform runs were performed. Olivine pins Rust 1.95.0 and gpui 0.2.2, forbids unsafe code in the workspace and requires cross-platform behavior (`AGENTS.md`, intro and Hard rules). A safe binding does not make its native dependency pure Rust.

|Engine|License / rust-version / distribution|Capabilities and gaps|
|---|---|---|
|[hayro 0.10.0](https://docs.rs/crate/hayro/0.10.0), [hayro-interpret](https://docs.rs/crate/hayro-interpret/0.10.0) and [hayro-syntax](https://docs.rs/crate/hayro-syntax/0.10.0) 0.10.0|MIT OR Apache-2.0; 1.92. Pure Rust CPU rendering, no GPU or separate PDF binary required; defaults include embedded fonts/CMaps. Explicit desktop OS test matrix and C toolchain requirement not found.|[render/render_into and RenderCache](https://docs.rs/hayro/0.10.0/hayro/all.html) give page images. [Device](https://docs.rs/hayro-interpret/0.10.0/hayro_interpret/trait.Device.html) receives glyph runs; [font types](https://docs.rs/hayro-interpret/0.10.0/hayro_interpret/all.html) include writing mode, positioned glyph transforms and optional Unicode. Convert borrowed/non-thread-transferable data into owned spans; reading order, usable boxes, search and selection are application work. [Page](https://docs.rs/hayro-syntax/0.10.0/hayro_syntax/page/struct.Page.html) exposes page geometry and low-level objects. Syntax README Limitations: read-only, annotations not exposed as high-level API. Ready-made outline/link access not found. [Upstream README](https://github.com/LaurenzV/hayro) Development state / Demo flags evolving APIs, performance, exotic graphics and untrusted-file resource risks; demo is not a complete viewer.|
|[pdfium-render 0.9.7](https://docs.rs/crate/pdfium-render/0.9.7)|MIT OR Apache-2.0 wrapper; 1.70. Native PDFium C++ library **not bundled**. [README](https://github.com/ajrcarey/pdfium-render), Dynamic linking, Static linking, Multi-threading, Crate features: dynamic load a matching library or link a static build with platform C++/framework requirements; prebuilt dynamic library avoids compiling PDFium. Default `pdfium_latest` maps to `pdfium_8179` in this release; default thread_safe serializes calls via mutex. [Binary release](https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium%2F8179) lists non-V8 Linux (including musl variants), macOS and Windows x64/arm64 assets. [PDFium license](https://github.com/chromium/pdfium/blob/main/LICENSE) separate from wrapper: preserve BSD-style notices/disclaimer and no-endorsement conditions; review Apache text and shipped third-party notices for actual build.|[API index](https://docs.rs/pdfium-render/0.9.7/pdfium_render/all.html), types `Pdfium`, `PdfPage`, `PdfRenderConfig`, `PdfPageTextChar`, `PdfSearchOptions`, `PdfLink`, `PdfAction`, `PdfBookmarks`, `PdfPageAnnotations`: safe explicit library binding, byte-vector load, raster and partial rendering, per-character Unicode, bounds, transforms, generated/hyphen flags, search case/whole-word, links with rectangles/actions/destinations including URI/local, bookmarks and annotation access including highlights/links. Diacritics option not found; implement consistent normalized search if needed. Do not use raw pointer entry points.|
|[pdf-extract 0.12.1](https://docs.rs/crate/pdf-extract/0.12.1)|MIT; rust-version not found. Rust text extractor built on lopdf; dedicated native PDF binary, C compiler requirement and OS matrix not found.|[OutputDev](https://docs.rs/pdf-extract/0.12.1/pdf_extract/trait.OutputDev.html) supplies character transform, width, spacing, size and string plus word/line/page events. [API index](https://docs.rs/pdf-extract/0.12.1/pdf_extract/all.html) includes PlainTextOutput and SVGOutput. Neither plain text nor an SVG output hook is a complete page rasterizer. Ready selection, link actions, outline and annotations not found. Custom geometry collection possible, alignment with a different renderer must be tested.|
|[lopdf 0.42.0](https://docs.rs/crate/lopdf/0.42.0) (search branch pin)|MIT (README notes font exception for Montserrat); 1.85. Rust PDF object library, no separate native PDF binary indicated; OS test matrix and C requirement not found. `cargo info lopdf` also returned 0.48.0 / 1.88; do not silently substitute APIs.|[Document](https://docs.rs/lopdf/0.42.0/lopdf/struct.Document.html): text chunks, page annotations, outlines, TOC, named destinations, low-level dictionaries, edit/remove and save. Decode link actions and coordinate transforms; no page pictures or selection-ready text boxes found. Companion to a renderer, not its replacement.|
|[mupdf 0.8.0](https://docs.rs/crate/mupdf/0.8.0)|AGPL-3.0; rust-version not found. [README](https://github.com/messense/mupdf-rs) native mupdf-sys, C/C++ toolchain, libclang/bindgen; Linux Fontconfig development files for default system fonts, JavaScript enabled by default. [CI](https://github.com/messense/mupdf-rs/blob/main/.github/workflows/CI.yml) covers Ubuntu, macOS and Windows, not proof of our packaging.|[API index](https://docs.rs/mupdf/0.8.0/mupdf/all.html): Page pixmaps, text pages, search, links, character quads, Document outlines and link resolution, PDF annotation types. Requires licensing review and native build pipeline; exact minimum compiler versions not found.|

### Choices and acceptance gates

- **Fewest missing reader primitives vs simplest distribution.** PDFium exposes the most of the required geometry/navigation in one permissively licensed binding, but needs per-target artifacts, fixed ABI, checksum/provenance checks, notices, signing, loader paths and updates. Choose it if those are supported. Hayro plus lopdf avoids a separate engine binary but requires explicit glyph and action extraction and tests for parser/renderer disagreement. MuPDF offers integrated primitives only if native build and AGPL obligations are acceptable. pdf-extract plus lopdf alone lacks page pixels (table). Verify on mixed rotations/crop boxes, non-Latin text, missing fonts, scans, malformed/encrypted documents, large files and all supported OS targets before committing.
- **Native gpui vs PDF.js.** H Obsidian/Credits.md and + Credits identify PDF.js. It may aid reference compatibility, but `docs/contracts.md:3230–3284` describes olivin-web-view as WKWebView/WebView2 above gpui, HTTP(S)/about:blank only, no vault bridge, Linux stand-in under XCB/Wayland. Existing web view is not a portable drop-in. A bundled web solution requires a Linux host, isolated byte transport, event bridge and overlay/input integration. A gpui surface can reuse the same view in tabs and notes.
- **Interoperability.** P Copy text from a PDF proves a page plus four-integer selection, not the indexing algorithm. Do not assume Unicode scalars, PDFium character indices or UTF-8 bytes equal PDF.js offsets. Obtain user-owned cross-app fixtures with whitespace, ligatures, combining characters, emoji, multiple lines and pages; validate both directions. If unresolved, preserve unknown fields, open the correct page and report unavailable precision rather than highlighting the wrong text. Decide whether to support PDF++ `color`, `rect`, section, view and annotation extensions; README lacks full wire definitions.
- **Search.** Native PDFium case/whole-word flags versus a shared normalized text map: P requires independent accents and highlight-all too. A mapped index lets matches and copy share geometry without changing copied text. Existing vault extraction has no positions. OCR for scanned pages not found in core help; decide whether to expose “no selectable text” or add a separate OCR feature.
- **Safety and resilience.** In-process background queue is simpler, but thread cancellation cannot guarantee termination of a stuck decoder; Hayro’s Development state warns about resource use and PDFium’s thread-safe calls serialize. Consider a separate bounded worker for untrusted PDFs. Decide byte/pixel/cache limits, password support, crash recovery and cancellation independently of existing image limits. Use explicit packaged library paths, no automatic document scripts, launch actions or arbitrary local file opens; choose allowed URL schemes and confirmation behavior. Core help does not specify these policies.
- **Scope and defaults.** Ship P reading and G requirements independently from + opt-ins, E export and services. Decide scroll mode, persistent per-file location vs per-tab state, zoom steps, search wrapping, external-click behavior and focus/shortcut precedence; defaults not found in P. Use `secondary` rather than OS-specific bindings (`AGENTS.md`, Hard rules). For templates, literal named substitutions avoid executing arbitrary JavaScript but are not full + compatibility. For writes, core is read-only and + explicitly warns of corruption; keep Markdown overlays separate from PDF mutation and require backups, validation and recoverable link rewrites if editing is approved.
