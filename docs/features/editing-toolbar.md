# Editing Toolbar → Olivine

Static audit of `obsidian-editing-toolbar` at `ef64e09` (latest entry inspected: `CHANGELOG-en.md` 4.1.16) and `settings` at `32d0a67`. No app run. Source keys below refer to headings/symbols in the clone's `src/` unless otherwise indicated. A delegated command is not evidence that the toolbar itself implements the host's UI. “Not found” means not established in the inspected sources.

## 1. Inventory

**Source key** (applies to each cited line): D = `settings/settingsData.ts` DEFAULT_SETTINGS, especially menuCommands for membership and order; C = `commands/commands.ts` CommandsManager, registrations 552–1299 and host command list 234–310; M = `plugin/main.ts`; G, A, L = `settings/settingsTab.ts` createDeclarativeGeneralPageDefinitions, createDeclarativeAppearancePageDefinitions, createDeclarativeCommandPageDefinitions / renderDeclarativeCommand respectively; S = `components/StatusBar.ts` showMenu and its submenus; P = `modals/editingToolbarModal.ts` editingToolbarPopover; U = `util/util.ts`; T = `util/textEnhancement.ts` TextEnhancement; R = root `README.md` Key Features; Δ = root `CHANGELOG-en.md`, entry indicated. AI defaults I = `ai/types.ts` DEFAULT_AI_SETTINGS; AI settings J = `settings/settingsTab.ts` displayAISettings. IDs at left are report cross-references, not wire IDs.

### Views, visibility, commands and keys

- V1 — Show/hide all bars without deleting their layouts, via command or status menu. Visibility starts true; stored position top; the three individual enable flags start false but migration/fallback selects top for a fresh install. Do not equate all-false with master off. [D; M loadSettings, getEnabledToolbarStyles, lines 934–958; C hide-show-menu; S Hide & Show]
- V2 — Toggle top, fixed and selection-following independently; more than one can be active. Each has a command, general setting and checked status-menu item. [C toggle-…-toolbar; G; S Toolbar Position]
- V3 — Top sits in the editor flow; keeps space on blur, closes dropdowns, works across tabs/windows including pop-outs. [R; Δ 4.1.15; M 906–994]
- V4 — Select text in a focused editable Markdown view for a nearby bar; deselect to hide; quick middle click under 300 ms can summon it. Prefer above the cell/selection, flip below and constrain to the pane/window. [M 906–994 and mouse handlers; Δ 4.1.16]
- V5 — Fixed stays at a chosen offset; open position controls from settings or the status menu when stored position is fixed. [S addToolbarControls; A; `modals/suggesterModals.ts` openSlider]
- V6 — Hide in Markdown reading mode; top/fixed use a view allowlist, following requires source editing. Defaults: Markdown, Canvas, Thino and Meld encrypted; override current view or manage known types from status menu. [M 906–994; `util/viewUtils.ts` isAllowedViewType; S isViewTypeAllowed / Current View]
- V7 — Narrow layouts shrink icons and measure overflow, exposing extra commands via More / second row rather than cropping. [R; Δ 4.1.13]
- V8 — **Mobile only:** opt in (off); mobile appearance and separate button list under multiple configurations, touch selection handling. Setting describes widths below 768 px; runtime also uses Platform.isMobileApp, not simply a narrow desktop. [D isLoadOnMobile, mobileCommands; G; M mobile handlers and style selection]
- V9 — Focus the note full-screen; repeat or Escape exits. README lists Ctrl+Shift+F11. [R; C fullscreen-focus; `util/fullscreen.ts`]
- V10 — Workspace focus hides side panels/ribbon rather than isolating one note; toggle back. README lists Ctrl+F11. [R; C workplace-fullscreen-focus; `util/fullscreen.ts`]
- V11 — Toolbar commands can be invoked independently through host commands, including removal of heading level; README claims Ctrl+1 through Ctrl+6 for levels. Default bindings for those and V9–10 **not found** in C's current registrations; do not infer bindings for other buttons. [R; C header loop, fullscreen registrations]

### Default bar, in visual order; edits and stored Markdown

All rows in this group use D menuCommands for order, C for execution unless otherwise noted. Groups below are expanded in place, not additional permanent buttons.

- E1 — Undo the previous editor change. [C editor-undo]
- E2 — Redo an undone change. [C editor-redo]
- E3 — General format brush samples selected formatting (emphasis, code, colours, alignment, heading, callout) or last-used format, including custom commands; shows active state and reapplies on subsequent selections. Toggle/right click to stop; middle cancellation also advertised. [M toggleFormatBrush, handleSelectedText, resetFormatBrushIfActive; R]
- E4 — Eraser removes formatting, HTML and colour emoji, retaining link labels; removes a callout layer while keeping title. [P setFormateraser; Δ 4.1.11]
- E5 — Set heading level 2 directly. [D; U setHeader]
- E6 — Set heading level 3 directly. [D; U setHeader]
- E7 — Heading submenu offers 1, 4, 5, 6; remove-heading is a separate command, not in this submenu. [D; C header loop; U setHeader]
- E8 — Toggle bold with paired double asterisks. [C toggle-bold]
- E9 — Toggle italic with paired asterisks. [C toggle-italics]
- E10 — Toggle strikethrough with doubled tildes. [C toggle-strikethrough]
- E11 — Toggle HTML underline (`u`). [C _commandsMap]
- E12 — Toggle Markdown highlight with doubled equals signs; distinct from painted background. [C toggle-highlight]
- E13 — Open Text tools dropdown, with plain copy and symbol conversion then dividers for line operations, text processing and advanced conversions, in X order below. [D SubmenuCommands-text-tools]
- E14 — Edit submenu: cut selection to clipboard and remove it. [C editor-cut]
- E15 — Copy selection, without changing it. [C editor-copy]
- E16 — Paste clipboard text, not a rich-format editor paste. [C editor-paste]
- E17 — Swap selected line(s) down. [C host editor:swap-line-down]
- E18 — Swap selected line(s) up. [C host editor:swap-line-up]
- E19 — Attach a file via host; exact picker, destination and collision policy not found. [C host editor:attach-file]
- E20 — Insert table via host; default dimensions not found. [C host editor:insert-table]
- E21 — Cycle list/checklist via host; exact cycle order not found. [C editor:cycle-list-checklist]
- E22 — Quote submenu: toggle blockquote. [C host editor:toggle-blockquote]
- E23 — Insert callout via dialog with selected content, optional title/body, type preview with colour/icon, ordinary or collapsible initially open/closed state; confirm with Ctrl/Cmd+Enter or cancel. [`modals/insertCalloutModal.ts` insert callout dialog; C insert-callout]
- E24 — Choose note (default), abstract (summary/tldr), info, todo, important, tip (hint), success (check/done), question (help/faq), warning (caution/attention), failure (fail/missing), danger (error), bug, example or quote (cite); can include Admonition plugin types. [`modals/insertCalloutModal.ts` callout definitions]
- E25 — Markup submenu: toggle superscript (`sup`). [C _commandsMap]
- E26 — Toggle subscript (`sub`). [C _commandsMap]
- E27 — Toggle inline code via host. [C host editor:toggle-code]
- E28 — Surround as fenced code with triple backticks. [C _commandsMap codeblock]
- E29 — Insert internal wikilink via host. [C editor:insert-wikilink]
- E30 — Insert embed via host. [C editor:insert-embed]
- E31 — Insert or edit a Markdown link using selection, link at cursor/context menu or HTML/Markdown/plain clipboard data; edit label, URL, optional title, validate, preview, confirm Ctrl/Cmd+Enter or cancel. [M editor menu near 715; `modals/insertLinkModal.ts` link dialog]
- E32 — Fetch title from target URL with fallback; this can contact the destination even without AI. [`modals/insertLinkModal.ts` title fetching]
- E33 — Switch link to image/embed, set width/height or fit width, choose newline handling and inspect preview. [`modals/insertLinkModal.ts` image controls]
- E34 — Insert horizontal rule using three hyphens. [C _commandsMap hrline; R]
- E35 — Toggle dollar-delimited inline math. [C toggle-inline-math]
- E36 — Insert math block via host. [C editor:insert-mathblock]
- E37 — List submenu: toggle checklist state via host. [C editor:toggle-checklist-status]
- E38 — Renumber ordered list in selection. [C renumber-ordered-list; U renumberSelection]
- E39 — Toggle ordered list. [C toggle-numbered-list]
- E40 — Toggle unordered list. [C toggle-bullet-list]
- E41 — Outdent list. [C undent-list]
- E42 — Indent list. [C indent-list]
- E43 — Alignment submenu: justify with HTML paragraph alignment. [R; C _commandsMap justify]
- E44 — Left-align via HTML paragraph. [R; C _commandsMap left]
- E45 — Centre via HTML center element. [R; C _commandsMap center]
- E46 — Right-align via HTML paragraph. [R; C _commandsMap right]
- E47 — Apply last font colour (initial #2DC26B), replacing/toggling HTML font colour around nonblank lines. [D cMenuFontColor; U setFontcolor; P]
- E48 — Apply last background (initial #d3f8b6), replacing/toggling styled HTML mark around nonblank lines. [D cMenuBackgroundColor; U setBackgroundcolor; P]
- E49 — End of bar: note focus then workspace focus, V9–10. [D last two entries]
- E50 — Add host tag insertion outside default layout. [C editor:insert-tag]
- E51 — Add host comment toggle outside default layout. [C editor:toggle-comments]
- E52 — Add plain host link or callout insertion instead of corresponding modal. [C editor:insert-link, editor:insert-callout]
- E53 — Add host clear-formatting separately from plugin eraser; host stripping rules not found. [C editor:clear-formatting]
- E54 — Optional external commands include emoji insertion and table generator/enhancer; these require their own plugins. [root README.md Work with other plugins]

### Text tools, prompts and context

- X1 — Copy cleaned plain text from selection, stripping link syntax, formatting and colour emoji and cleaning whitespace. [C get-plain-text; T getPlainText; Δ 4.1.11]
- X2 — Convert full-/half-width punctuation intelligently, protecting special patterns; above 10% Chinese use full-width and adjust Latin spacing, otherwise half-width. [T smartTypography; C smart-symbols]
- X3 — Insert blank lines between adjacent nonblank lines across the document, not selection-only. [T insertBlankLines]
- X4 — Remove blank lines from selected text and trim residual edges. [C remove-blank-lines; T processWhitespace]
- X5 — Split selected text at detected numbering/arrows or separators such as 、，,;；|· with quoted portions protected. [T splitLines; C split-lines]
- X6 — Merge selected lines with a prompted separator (empty initially), trim lines and use smart spacing/paragraph handling. [C merge-lines; T mergeLines]
- X7 — Deduplicate selected lines, report count. [C dedupe-lines; T dedupeLines]
- X8 — Prompt for prefix/suffix on lines of selection or whole note when unselected. [C add-wrap; T addWrap]
- X9 — Number selected nonblank lines, stripping old numbering; prompt for start 1, increment 1, separator period-space. [C number-lines; T numberList]
- X10 — Trim both ends of each selected line. [C remove-whitespace-trim; T processWhitespace]
- X11 — Compress excess spaces in selection. [C remove-whitespace-compress; T processWhitespace]
- X12 — Remove whitespace in selection. [C remove-whitespace-all; T processWhitespace]
- X13 — Convert selected hierarchical list to Markdown table, mapping indentation to columns, escaping pipes and suppressing repeated ancestors. [T convertListToTableMultiDim]
- X14 — Convert selected or surrounding table to list, ignoring separator row. [T convertTableToList]
- X15 — Extract text between literal delimiters (defaults opening and closing square brackets); matches replace **whole document**, one per line. [C extract-between; T extractBetween]
- X16 — Editor context menu varies by selection: selection tools, unselected wrap/insert blanks/extract and applicable table conversion or renumber actions. [M buildTextContextActions]

### Colour and appearance controls

- B1 — Hover colour control for swatches, click main button for current colour; palette turns inward at edges, with hover indication and 300 ms grace moving into it. [P; Δ 4.1.16]
- B2 — Font palette offers six rows of ten theme colours/tints, ten standard and five user colours. [U colorpicker]
- B3 — Background offers ten translucent, ten opaque and five user colours. [U backcolorpicker]
- B4 — Activate persistent font-colour brush for subsequent selections. [P; R brush]
- B5 — Activate persistent background brush; cancel brushes as E3. [P; R brush]
- B6 — Jump to and highlight custom picker settings; edit/reset font slots, initially #D83931, #DE7802, #245BDB, #6425D0, #646A73. [P; G; D custom_fc; Δ 4.1.11]
- B7 — Edit/reset background slots, initially #FFB78B8C, #CDF4698C, #A0CCF68C, #F0A7D88C, #ADEFEF8C. [G; D custom_bg; Δ 4.1.11]
- B8 — Switch preview/edit target among top, following, fixed and mobile; appearances independent of sharing button lists. [A Toolbar Settings, Toolbar Preview; D style settings]
- B9 — Choose default (initial), tiny, glass or custom style; status menu also offers style switching. [D AESTHETIC_STYLES; S addAestheticStyleToggle; A]
- B10 — Top auto-hide on pointer departure and reveal on hover (off initially). [A Auto-hide; D autohide]
- B11 — Centre top bar instead of filling width (off initially). [A Centred Display; D Iscentered]
- B12 — Other layouts: choose columns per row 1–32 by 1, default 12. [A Columns; D cMenuNumRows]
- B13 — Fixed offsets: vertical from negative body height to floor(height/3) by 5; horizontal ±floor(width/2) by 10; reset to 0, 0 and 12 columns. [`modals/suggesterModals.ts` openSlider; D horizontalPosition, verticalPosition]
- B14 — Customise toolbar background (theme secondary at 0.7 opacity), icon colour (normal text), icon size (18 px; 12–32 by 1) with preview/reset. [D; A; `settings/settingsTab.ts` Toolbar Background Color through Toolbar Icon Size]
- B15 — Apply colour/size preset (background, icon, px): light #F5F8FA/#4A5568/18; dark #2D3033/#E2E8F0/18; vibrant #7E57C2/#FFFFFF/20; minimal #F8F9FA/#6B7280/16; elegant #1A2F28/#D4AF37/19. [`settings/settingsTab.ts` preset definitions 144–148 and Toolbar Theme]

### Configuration, file format and user-defined commands

- K1 — General, Appearance, Custom Commands, Toolbar Commands, AI and Import/Export pages; change where bar attaches when rebuilt: workspace (default) or document body. [`settings/settingsTab.ts` page list 50–76; G Append Method; D]
- K2 — Use one shared command list initially, or enable multiple configurations for independent top/following/fixed/mobile lists, initially empty and seeded from main when needed. [D; G Multiple Configurations; M onPositionStyleChange]
- K3 — Select layout to edit, copy main or another layout with replacement confirmation, or confirm clearing it. [L configuration controls]
- K4 — Fuzzy-find any host command from settings/status menu, warn on duplicates. [L; S addToolbarControls; `modals/suggesterModals.ts` CommandPicker]
- K5 — Rename button without changing action; choose replacement icon from searchable list or supply SVG. [L; `modals/suggesterModals.ts` ChooseFromIconList, CustomIcon]
- K6 — Delete an item or drag to reorder within or across main list and submenu; prevent nested submenu drops. [L canDropCommand; Δ 4.1.10]
- K7 — Insert a submenu displayed as button or dropdown, or vertical divider; edit submenu contents. [L submenu and Vertical Split controls]
- K8 — Refresh after sorting per settings help; recent changelog describes live changes, save/cancel and outside-click handling. Exact refresh requirement across versions not found. [L help 2130; Δ 4.1.10]
- K9 — Create, edit, remove custom commands and deploy to chosen toolbar(s); initial list empty. [`settings/settingsTab.ts` displayCustomCommandSettings; `modals/DeployCommand.ts` deployment dialog; D customCommands]
- K10 — Define unique space-free ID, name, icon, prefix/suffix, newline/tab helpers and preview; save or cancel. [`modals/CustomCommandModal.ts` command editor]
- K11 — Set character/line caret offset, retain selection at zero or place at start of next line. [`modals/CustomCommandModal.ts` cursor controls; C custom execution]
- K12 — Define regex pattern, capture replacement ($1 etc.), global (initially on), optional case-insensitive/multiline and condition; preview before save. [`modals/RegexCommandModal.ts` regex settings]
- K13 — Start from regex examples for URLs, dates, bold keywords, phones, spaces, HTML bold, quotes, aliases, empty lines, bullets or conditional highlight. [`modals/RegexCommandModal.ts` examples]
- K14 — Run custom transform on selection; without selection, configurable clipboard source (HTML converted to Markdown, Markdown or plain text) or current line with clipboard switch off. [C 415–476]
- K15 — Persist settings, button/icon definitions and commands per vault in `.obsidian/plugins/editing-toolbar/data.json`; this is separate from document markup. [root README.md Privacy & Network Access]
- K16 — Export to copyable JSON: all settings, layouts, custom commands or a particular layout under multiple configurations. [`modals/ImportExportModal.ts` Export Type]
- K17 — Paste JSON, validate, merge/update or overwrite (warning) and report result. [`modals/ImportExportModal.ts` Import Mode]
- K18 — Read usage help and community links. [`settings/settingsTab.ts` displayImportExportSettings]
- K19 — Optional cross-device settings sync with OAuth token and settings JSON to api.pkmer.cn advertised; active sync controls not found. [root README.md Privacy & Network Access; `settings/settingsTab.ts` displayImportExportSettings]

### Optional AI, queries and mobile differences

- Q1 — Enable AI with consent/onboarding (both enabled and consent initially false); controls can appear in toolbar and selection/context menus; right-click AI Tools defaults on and returns on re-enable. [I; J; M syncAIToolbarCommandVisibility, buildAIContextActions]
- Q2 — Log in/out of PKMer; desktop loopback callback, **mobile only** deep-link callback. Tokens and custom key have separate secret IDs. [C ai-login-pkmer, ai-logout-pkmer; `ai/types.ts` PKMER_SECRET_KEYS and OAuth constants]
- Q3 — PKMer-first default, https://newapi.pkmer.cn; select smart or separate completion/rewrite (04-fast) and reasoning/structured (03-agent) routes. [I; `ai/types.ts` DEFAULT_PKMER_MODEL_ROUTING; J]
- Q4 — Use custom-only provider: OpenAI-compatible (initial format), native Gemini or Ollama; set/validate endpoint, API key, detect or type model, test connection, adjust temperature (initial 0.2); custom model initially disabled. [I; J Custom API Format through Temperature]
- Q5 — Inline completion enabled inside AI; trigger manually (settings say Ctrl+J, remappable) or after typing pause (initial 500 ms). Accept ghost text with Tab, dismiss Escape; **mobile only** tap acceptance. [I; J Completion Mode; `ai/extensions/completion.ts` completion handling]
- Q6 — Rewrite enabled inside AI, automatic selection bar off, minimum one character; Ctrl+Shift+Space improves selection. **Mobile only:** implicit block context where supported. [I; M buildAIContextActions; `ai/extensions/rewrite.ts` keymap]
- Q7 — Rewrite selected text: improve, correct spelling/grammar, shorten, expand, simplify. [`ai/types.ts` DEFAULT_REWRITE_ACTIONS Edit; C registerRewriteCommand]
- Q8 — Set professional or casual tone. [`ai/types.ts` DEFAULT_REWRITE_ACTIONS Tone]
- Q9 — Translate to English, Chinese, Japanese, German, French or Spanish. [`ai/types.ts` DEFAULT_REWRITE_ACTIONS Translate]
- Q10 — Explain, summarize, continue writing or submit custom rewrite instruction. [`ai/types.ts` DEFAULT_REWRITE_ACTIONS Generate; C ai-rewrite-custom]
- Q11 — Convert to list or table. [`ai/toolboxActions.ts` AI_TOOLBOX_ACTIONS]
- Q12 — Generate frontmatter using sibling-note conventions or custom properties with per-line instructions, language (auto available) and note/properties/language prompt placeholders. [J Frontmatter Mode; `ai/toolboxActions.ts` AI_TOOLBOX_ACTIONS]
- Q13 — Convert text to Canvas; preview and create file alone or create and embed. Base appears in types but listed toolbox action not found. [`ai/toolboxActions.ts` AI_TOOLBOX_ACTIONS; `ai/AIEditorManager.ts` artifact handling near 1679; `ai/extensions/rewrite.ts` result buttons]
- Q14 — Canvas context: expand current node or run a global prompt. [C ai-canvas-expand, ai-canvas-global-prompt; M buildCanvasNodeAIContextActions]
- Q15 — Drag custom prompt panel, inspect/remove context with previews/counts, mention context using arrows, Tab/Enter and Escape, revisit last ten prompts. [`ai/AIEditorManager.ts` custom prompt UI 1742 onward]
- Q16 — Desktop Enter sends, Shift+Enter newline, Ctrl/Cmd+Enter submits; **mobile only** Enter newline and tap Send. [`ai/AIEditorManager.ts` prompt key handling]
- Q17 — Manage prompt templates; examples for key points, tasks, Dataview, Templater, Mermaid, YAML, callouts with selection/file/date substitutions. [J Template Name / Prompt Content; `ai/types.ts` English templates 260–297]
- Q18 — Result actions close, replace, insert below, copy with feedback, retry: Ctrl on Mac or Alt elsewhere plus D/R/I/C/T respectively; alternatives Escape, Mod+Enter, Mod+Shift+Enter, Mod+Shift+C, Mod+Shift+R. [`ai/extensions/rewrite.ts` REWRITE_PANEL_SHORTCUTS, keymap 651–741]
- Q19 — AI requests may include selected text, prompts, note context and properties. No separate local database query engine found; Dataview above is a prompt example. [root README.md Privacy & Network Access; J Frontmatter Mode; `ai/types.ts` template examples]

## 2. Already in Olivine

References here use `docs/contracts.md` headings and starting lines unless another file is named. Distinguish an existing command, a bound editor action, a renderer, and a new dialog. No Editing Toolbar surface found in the app table or settings pages. Thus even exact command matches still need placement/dispatch, not duplicated text transforms.

| Inventory | Evidence and reusable behaviour | Missing or different |
|---|---|---|
| V1–8, B8–15 | `docs/design.md` Window, Editor and Editor: Live Preview; contracts olivin-editor 516, reading view 1116, app selectors 626; `crates/olivin/src/commands.rs` workspace groups and editor modes. Existing themed shell, tabs, document/status areas, source/live/reading; editor text column at most 700, design gutters 32, text 16 and line height 1.5. | No placements, visibility flags, hover/overflow/style controls or per-view overrides found. Reading mode rejects ordinary edits but host editing methods must be gated too. Mobile platform not in `AGENTS.md` desktop targets. |
| V9–11, E49 | `crates/olivin/src/commands.rs` ToggleLinksPanel, ResetPanels, workspace group focus; contracts app commands 955 and editor's commands in the table 1290. | No exact reversible note/workspace focus actions or claimed plugin F11 defaults found. |
| E1–2, E14–16 | `crates/olivin-editor/src/lib.rs` undo, redo, copy, cut, paste, paste_plain 871–945; contracts pasted HTML as Markdown 4811/4844. | Existing GPUI actions, not the formatting table. Copy/cut can act on whole current line when empty, unlike plugin selection-only. Plain paste closer than normal rich paste. |
| E3–4, E53, B4–5 | Contracts what a host needs to drive it 1011, more than one caret 2110, Markdown Syntax 229–290; selection, edits with undo and parsed spans. | Format sampling, persistent application, cancel and stripping not found; must respect multiple carets, graphemes and one undo unit. |
| E5–7, V11 | Commands for formatting and for lists 1035, `crates/olivin-editor/src/format.rs` command rows: `editor:set-heading-1` through `-6`, `editor:remove-heading`; same level toggles off. | Ready, no default keys. |
| E8–10, E12, E27, E51 | Same table 1045: `editor:toggle-bold`, `editor:toggle-italics`, `editor:toggle-strikethrough`, `editor:toggle-highlight`, `editor:toggle-code`, `editor:toggle-comments`; default secondary-b, secondary-i and secondary-/ for bold, italics and comments, others unbound. | Ready. |
| E11, E25–26, E47–48, B1–7 | HTML in the text 1689; line breaks, links and blocks of HTML 2681. Underline, smaller sup/sub (0.8 scale, not true shifted baselines), font colour (short/full RGB hex or 16 names) and generic mark rendering. | No toolbar commands/pickers; arbitrary styled mark backgrounds/alpha not established. Storing HTML does not ensure matching preview. |
| E17–18 | Formatting table 1050 `editor:swap-line-down`, `editor:swap-line-up` (alt-down/up), moves nested list subtrees too. | Ready. |
| E19, E30, E33 | Vault configuration, attachments, dates, templates 790, attachment_path 839; host editor 1011, image paste event `crates/olivin-editor/src/lib.rs` 224, pictures from the web 1876, Markdown 286. | Destination, paste/drop and image sizing syntax exist; attach picker, dedicated insert-embed and sizing form not found in command table. CopyBlockEmbed in `crates/olivin/src/commands.rs` copies, not inserts. |
| E20, X13–14 | Markdown tables 287, tables inside quotes/callouts/lists 1847, escaped pipe 2094. | Table syntax/rendering, not a registered table insertion or list conversion action. |
| E21–22, E37–42 | Formatting table 1047–50: `editor:toggle-checklist-status` secondary-l (plain→unchecked, list gains box, checkbox flips), `editor:toggle-blockquote`, `editor:toggle-numbered-list`, `editor:toggle-bullet-list` unbound; a numbered list keeps its order 1499; `crates/olivin-editor/src/lib.rs` Tab handling near 831. | E22/37/39/40 ready. Automatic numbering and indentation are not explicit selection renumber, list-cycle or paired list indentation commands. |
| E23–24, E52 | Markdown Callout 282: aliases, fold signs, unknown fallback Note; important aliases Tip. | No picker or host insert-callout command found; no third-party type registry found. |
| E28, E34–36 | Markdown Syntax 229–290, colours in code blocks 1485, typeset math 1636. | Rendering, not insertion commands. Rule must be separated: three hyphens under prose can mean a setext heading (288). |
| E29–33, E50, E52 | Suggestions while typing 874, link under pointer 1414, Use Wikilinks 4334; formatting table 1046 `editor:insert-link` secondary-k wraps selected label or recognises selected URL and positions caret. | Reuse for simple link; not edit-at-caret dialog, title retrieval, clipboard parsing form, tag/wikilink/embed command set. |
| E43–46 | Line breaks, links and blocks of HTML 2695–2700 adds centre and right alignment beyond initial inline HTML contract. | No alignment insertion commands found; left is ordinary layout, justified rendering not found. |
| E13, X1–16, K10–14 | Host editor 1011, find and replace 853, pasted HTML as Markdown 4811, selection/multicaret 2110. | Text and clipboard primitives only; none of these named transforms, custom regex recipes, prompted batch edits or contextual groups found in commands table. |
| E54, K4–7, K9 | App commands 955, editor's commands in the table 1290: `commands::all()` unifies app and editor, active-tab routing, palette/slash, remappable keys (null disables), note ellipsis. `crates/olivin/src/commands.rs` 42–140 also exposes navigation, templates, dates, slides, theme, panels, copy block link/embed and more. Formatting table 1051–52 and folding 1111 add delete/duplicate line, find/replace and fold commands. | Reuse actual catalog, not Obsidian IDs. No arbitrary plugin execution, editable button tree, custom icon import or dynamic recipe registry found. |
| K1–3, K8, K15–19 | Settings view 1175, Stage 8 settings dialog 4045; `crates/olivin/src/settings.rs` 151, `settings_view.rs` 191, `settings_features.rs`, `settings_hotkeys.rs` 15. Existing settings persistence, pages, switches, hotkey editor. | No toolbar schema, layout editor, import/export, help or PKMer sync found. |
| Q1–19 | Settings page Agents 4012 concerns the agent API, not an inline writing assistant. Canvas operations 415 and vault/host edits 790/1011 are possible outputs. | No equivalent provider, account, completion, rewriting, query templates, preview/result or AI Canvas actions found. |

## 3. Proposed build

Proposed paths are relative to the named crate's `src/` unless marked otherwise. These are ownership boundaries, not claims that new files exist. All workers include tests in their owned files; simulated interaction tests per `docs/gpui.md` Headless UI tests, no new OS-specific key handling per `AGENTS.md`.

**First, serial seams.**

- Foundation — orchestrator, `olivin` (`commands.rs`, `settings.rs`, `settings_view.rs`, app module root and document host), `olivin-editor` (`lib.rs`, `format.rs`), `olivin-ui` (`lib.rs` if shared glyphs needed), `docs/contracts.md`, `docs/design.md`. Agree on typed command IDs, optional toolbar settings with explicit master flag and defaults, selection/anchor and focus/reading guards, command availability, undo policy, theme and module declarations. Reserve integration files for this owner only. Depends on decisions below.

**Then parallel after foundation; siblings consume the agreed contracts, not each other's files.**

- Shell — `olivin`, `toolbar/surface.rs`, `toolbar/placement.rs`, `toolbar/status.rs`. V1–8, E13/E49, B1/B8–15: top/overlay positioning, focus retention, More, menus, tooltips, status controls, view restrictions and touch affordances where supported. Needs foundation anchor/command contracts.
- Layout settings — `olivin`, `toolbar/preferences.rs`, `toolbar/layout.rs`, `toolbar/exchange.rs`. K1–8, K15–18 and B6–15: edit layouts, preview, reorder, command/icon search, colour slots, validation and import/export. Needs foundation schema and command catalog.
- Formatting — `olivin-editor`, `toolbar_format.rs`, `toolbar_lists.rs`. Missing E11/E21/E25–30/E34–36/E38/E41–48/E50/E52 insertion and line operations, reuse existing format commands. Needs foundation editor transaction API.
- Format transfer — `olivin-editor`, `format_transfer.rs`, `format_clear.rs`. E3–4/E53, B4–5: sample, strip and reapply typed formatting, persistent state and cancel. Needs foundation selection events and format descriptors; wire to formatting package after both finish.
- HTML preview — `olivin-editor`, `toolbar_html.rs` plus existing HTML drawing modules reserved to this owner; `olivin-markdown` separate parser owner only if syntax changes required, `toolbar_html.rs` and HTML parsing modules there. E25–26/E43–48 colour/alpha, alignment and baseline fidelity. Parser first if necessary; no `lib.rs` edits by either, module hooks via foundation.
- Text operations — `olivin-editor`, `text_tools.rs`, `text_tables.rs`. X1–15 pure selected/document transforms with lossless boundaries and tests. Needs foundation range and replacement types.
- Dialogs — `olivin`, `toolbar/insert.rs`, `toolbar/text_prompts.rs`, `toolbar/paint.rs`. E19–20/E23–24/E31–33/E47–48, B1–7, X prompts/context. Use host vault and clipboard interfaces; render against foundation actions, connect text/formatting outputs later. URL fetch only after network decision.
- Recipes — `olivin`, `toolbar/recipes.rs`, `toolbar/recipe_editor.rs`. K9–14: safe declarative wrappers/regex, preview, clipboard choice, deployment and dynamic IDs. Needs foundation catalog extension and schema. Any dependency declaration reserved for orchestrator.
- Focus — `olivin`, `toolbar/focus.rs`. V9–10: capture/restore panels and note focus per window, Escape ownership. Needs foundation workspace hooks.
- Optional network — new `olivin-writing-assistant` crate (`src/` and its own manifest), `olivin` separate UI owner `toolbar/assistant.rs` after service contract. Q1–19: provider/consent/secrets, prompt templates and cancellable streaming first; then completions, rewrite preview, Canvas outputs. K19 separate `olivin` `toolbar/sync.rs` only if a protocol is supplied. Needs explicit approval, endpoint/credential design and orchestrator workspace registration; not required for local editing.

**Finally serial integration.** Foundation owner alone revisits reserved files to register all commands, bind status/settings/editor events and tab routing, handle missing imported IDs and ensure no toolbar takes focus from the destination selection. Add end-to-end headless tests in `olivin/src/toolbar/integration_tests.rs` covering split panes, read-only modes, disabled state, constrained windows, undo, persistence, keyboard access and both themes. Run repository gates from `AGENTS.md`. No overlapping file ownership within a parallel wave.

## 4. Decisions for the orchestrator

- **On or off initially?** On/top mirrors effective plugin install (V1–3), makes commands visible without learning shortcuts, but consumes editor height even when blurred. Off preserves today's uncluttered document and keys (design Editor; contracts 1035/1290) but needs a discoverable settings switch and palette command. Installing a plugin already expresses intent; existing Olivine users did not make that choice. Explicit master flag avoids all-false migration ambiguity.
- **Which placement and views?** Single top is in-flow and predictable; concurrent follower/fixed achieve V2–5 but need pane-local geometry, keyboard focus and collision policy. Markdown-only avoids unrelated surfaces; Canvas parity needs an active editable target, not a whiteboard-wide text action. No Thino/Meld equivalent found. Decide whether mobile means compact desktop layout or actual mobile target: AGENTS lists macOS, Windows, Linux only.
- **Full default layout or compact subset?** D provides exact order, groups and dividers; many actions already exist, others depend on new dialogs. Compact avoids exposing dead controls; full parity requires E1–49 plus X and overflow. Resolve unknown host cycle order/table dimensions before locking tests. Decide hide vs disable unavailable commands.
- **Native semantics or plugin semantics?** Existing empty-selection cut/copy can affect a whole line, paste may convert HTML and checklist toggle is not list cycling. Keep familiar app actions or introduce explicit selection-only/plain variants. Confirm whole-note changes or preview them: X3, X8, X15 have wider scope than a typical selection action. Define multiple-caret and brush cancellation rules; middle-click also invokes following.
- **Markdown portability or exact HTML appearance?** Existing syntax covers many toggles, not all styled backgrounds/justification/baselines. Preserve plugin markup with partial preview, extend safe rendering, or restrict palette/alignment to supported forms. Keep theme-derived chrome separate from colours written into notes; contrast/alpha can differ between themes.
- **Shortcut policy?** README claims focus/heading shortcuts but registrations not found; current headings unbound, several formatting keys already assigned. Leave additions remappable and unbound or check conflicts before adopting secondary-based equivalents (`AGENTS.md` cross-platform rule). Decide Escape precedence among menu, brush, AI and focus.
- **Persistence and portability?** Per-vault matches K15; application-wide fits shared preferences. Native versioned JSON is simpler than importing plugin names, SVGs, regex dialects and absent external commands. Choose whether to translate aliases, preserve unknowns inertly, restrict SVG and reject invalid imports atomically. Clipboard reads and destructive overwrite need explicit affordances.
- **Network scope?** Local editing requires none. Title lookup contacts a target; AI can send note context; sync sends configuration/token. Treat each separately, off unless approved; app Agents is not equivalent. Sync control/protocol and native Obsidian plugin compatibility not found. Desktop OAuth and mobile callback are not interchangeable. Decide if Q features and third-party integrations are separate projects, not implied by switching the bar on.
