# The look of Olivine

How every part of the app looks: sizes, colours by their theme field, icons. Views are built against this file the
same way they are built against `docs/contracts.md`.

The look follows the default look of Obsidian. The values come from three sources, marked on each line:

- **(m)** measured in a screenshot of Obsidian (20 screenshots from obsidian.md and its public help and developer
  documentation; they are third-party material and are not in this repository);
- **(d)** a default from Obsidian's developer documentation, "CSS variables";
- **(c)** chosen for Olivine;
- **(o)** a statement of Obsidian's public help (obsidian.md/help, pages named where used).

The accent is not Obsidian's purple: it is the green of olivine, measured in photos of the mineral.

## Rules for every view

- Every colour is a field of `olivin_ui::theme(cx)`. Both themes must work: never assume dark.
- Every icon is `olivin_ui::icon(IconName::…)`; a clickable icon is `olivin_ui::icon_button`. No text glyphs such as
  `×`, `▸` or `+` as icons.
- Sizes of text, radii and icons are the constants of `olivin-ui`. Interface text is `FONT_UI_SMALL` (13) unless a
  line below says otherwise (d).
- A divider or outline is 1 px in `border`.
- A row or button under the pointer has `surface_hover` as background. A selected row has `surface_hover` and its
  text in `text` (m).
- An icon at rest is `text_muted`; under the pointer it is `text`; when it stands for something that is on, it is
  `accent_text` (m).
- A floating thing (menu, modal, floating controls) has `surface` as background, a 1 px `border`, `RADIUS_M`
  corners and a shadow in `shadow` (m). A modal has `RADIUS_L` and `background` (d).
- Every area that scrolls shows a scrollbar while its content is larger than the area (chosen, 2026-12-13): a
  vertical bar at the right edge, and a horizontal bar at the bottom for areas that scroll sideways. It lies over
  the content and takes no width. Hit area 10 px; thumb 4 px thick, 6 px under the pointer or while dragged,
  `RADIUS_S` corners, `text_faint`, under the pointer or while dragged `text_muted`; no track colour. The thumb's
  length is the visible share, at least 24 px. Shown while the pointer is over the area and for 1 s after a scroll.
  Dragging the thumb scrolls; a click on the track scrolls one page toward it. Always `olivin_ui::scrollbar`.
  A single-line text field has no scrollbar: it follows the caret, as on every system (chosen).

## Window

```
+--------------------------------------------------------------------------------------------+
| header, 40 high, tab_strip                                                                 |
| [files][search]            | tab | tab | tab | [+]                          [links toggle] |
+----+-----------------------+-----------------------------------------------+---------------+
| r  | sidebar, surface      | view header: [<][>]      folder / Note                        |
| i  |  toolbar of icons     |                                               | links panel,  |
| b  |  file tree            |  document: note, whiteboard or graph          | surface       |
| b  |                       |                                               |               |
| o  |                       |                                               |               |
| n  |  vault name  [close]  |                              [ status box ]   |               |
+----+-----------------------+-----------------------------------------------+---------------+
```

**Header.** 40 high (m), `tab_strip`. Its left part is as wide as ribbon and sidebar together and holds two icon
buttons: Files (`Files`) and Search (`Search`); the one whose panel is shown is `accent_text`. At the right end: the
toggle of the links panel (`LayoutSidebarRight`), `accent_text` while the panel is shown.

**Header, the tab part.** The tabs stand above the centre and nowhere else. The tab part of the header starts where
the centre starts (after the ribbon, the sidebar and the left splitter) and ends where the centre ends (before the
right splitter and the links panel), with one group as with more.

- The left part of the header is as wide as the ribbon, the sidebar and the left splitter together. On macOS the
  three buttons of the system and the icon buttons share that width; the room of 80 for the buttons of the system is
  inside the left part, not added to it. The smallest left part (no ribbon, the sidebar at its smallest width) still
  holds all of them.
- While the links panel is shown, the right part of the header is as wide as the right splitter and the links panel
  together. It is free room that moves the window; the toggle of the links panel (and the caption buttons where the
  app draws them) is at its right end.
- While the links panel is hidden, the centre goes to the right edge of the window and the tab part ends at the
  toggle of the links panel.

**Title bar.** The window has no title bar of the system above the header: the header is the title bar (c). This is
the frame "Olivine frame" of the setting "Window frame style". With "Native frame" the window has the title bar of the
system above the header; the header then has no inset on macOS and no caption buttons, except on Linux where the
system draws no decorations (`docs/contracts.md`, "Stage 8, tenth set").

- macOS: the three buttons of the system float over the left end of the header, in the middle of its height. The
  content of the header starts 80 from the left edge of the window. In full screen the system hides its buttons and
  the content starts at its usual place.
- Windows, and Linux when the system draws no decorations: three caption buttons at the right end of the header, in
  the order minimise, maximise (restore while the window is maximised), close. Each is 46 wide and as high as the
  header; its sign is 10 wide in `text_muted`; under the pointer the button is `control_hover` and the sign `text`,
  the close button `error`. Between the toggle of the links panel and the buttons: 12.
- Linux when the system draws the decorations: the header is as it was, below the title bar of the system.
- Every part of the header that is no button and no tab moves the window. A double click there does what a double
  click on a title bar does on that system.
- While the window is not the active window, everything in the header and in the strip (tabs, icons, caption
  buttons) is drawn at an opacity of 0.5 (c). The colour of the header does not change.
- The picker and the loading screen have the same strip at their top, 40 high, with nothing in it but the caption
  buttons where the app draws them: the window can be moved, minimised and closed on every screen.

**Themes.** The colours come from a theme file (the format and the twelve built-in themes of NotMux; the rule is
in `docs/contracts.md`, "Stage 5, wave 9"). The page, the header and the title bar have one colour: the page colour
of the theme. Panels, hovered rows, buttons and lines are that colour mixed with a share of the text colour, so
every theme gives the same steps. The neutral colours of the graph and of the whiteboard (nodes, lines, text, dots, card
borders) follow the same way; the hues (card colours, groups, tags) stay those of the base. Where this file names a hex value of the dark or the light theme, it is the value
of the base that a theme file does not replace.

**Tabs.** In the header, after its left part. A tab is 32 high and sits on the bottom edge of the header (m), as
wide as its title (d), at least 80 (c), text `FONT_UI_SMALL`, 12 padding left, 8 right.
- Too little room: when the tabs of a strip do not fit at their own widths, the widest get narrower first, none under the
  least width. The title gives way and is cut with an ellipsis ("…" at its end, drawn; never a title cut off
  mid-letter by the edge of the tab); the icon, the dot and the close button keep their
  size. No tab is cut at the edge of the strip while the tabs fit at the least width. When they do not fit at the
  least width, the strip scrolls and shows the active tab (c).
- The active tab: a card, background `surface` with a line of 1 in `border` at its top and its sides, text `text`,
  the two top corners `RADIUS_M` (c: the strip has the colour of the page, so the tab cannot be the page). The header has no bottom
  border, so the active tab runs into the document below it (m).
- Other tabs: no background, text `text_muted` (m); under the pointer `surface_hover` with `RADIUS_S` (c). Between two
  tabs that are both not active: a divider 1 wide, 16 high (m).
- A tab of a whiteboard or the graph has its icon (`Layout`, `RepoForked`) before the title; a note has none (m).
- Unsaved changes: a dot of 6 in `accent` after the title (c).
- The close icon (`Close`, 14) is shown on the active tab and on the tab under the pointer (m).
- After the last tab: an icon button `Add` that makes a new note (m).

- Tabs can be moved: a tab that is dragged along the header shows a line of 2 in `accent` at the place it would
  go to, and is put there when it is dropped (c). A press that does not move 4 pixels is a click, as before.

**Ribbon.** 44 wide (m), `surface`, a border on its right. Icon buttons, 8 apart, a group at the top and a group at
the bottom (m). Top: quick switcher (`GoToFile`), graph (`RepoForked`), new whiteboard (`Layout`). Bottom: theme
(`ColorMode`), which goes System → Dark → Light → System and says the mode in its tooltip (c).

**View header.** Above the document, 36 high (m), `background`. Left: back (`ArrowLeft`) and forward (`ArrowRight`);
one that cannot go is `text_faint` (m). Centre: the path of the open file as "folder / folder / Name": folders
`text_muted`, the slashes `text_faint`, the name `text`, without the `.md` (m). The graph shows "Graph". At the right
end, while a note is shown: an icon button for the editing mode, `Book` in Live Preview and `Code` in Source mode;
a click switches to the other mode, and the tooltip names the mode in use (c; Obsidian has this switch in its status
bar). The mode holds for all notes and is kept in the settings file.

**Status box.** In the bottom right corner of the document, over it: `surface`, a border at its top and left, the
top left corner `RADIUS_M`, text `FONT_UI_SMALLER` in `text_muted`, padding 4 and 10, entries 12 apart (m). A note:
"N backlinks", "N words", "N characters" (m). A whiteboard: "N cards". The graph: "N nodes", "N links". A message
(a warning, "Moved … to the trash") stands before the entries, in `text`.

**Sidebar.** `surface`, a border on its right.
- Toolbar: 40 high, icon buttons in the centre, 4 apart (m): New note (`Edit`), New folder (`NewFolder`), New
  whiteboard (`Layout`), Graph (`RepoForked`), Change sort order (`SortPrecedence`), Collapse all (`CollapseAll`).
  The sort button opens a menu below it with the six orders ("File name (A to Z)", "File name (Z to A)",
  "Modified time (new to old)", "Modified time (old to new)", "Created time (new to old)", "Created time (old to
  new)"); the one in use has a `Check` of 14 in `accent_text` at its right end (o: "Change sort order").
- File tree: a row is 26 high (d), text `text_muted`, 8 away from both edges of the sidebar, `RADIUS_S` (m). The row
  of the open file: `surface_hover` and `text` (m). A level is 16 further in (c), with a guide line of 1 in `border`
  down each open folder (m). A folder has `ChevronRight` or `ChevronDown` (14, `text_faint`) before its name; a file
  has its file icon before its name when the setting "File icons" is on (the default), else no icon (see "File icons" in
  `docs/contracts.md`). A file that is not Markdown has its extension as a badge at the right end of the row: capitals,
  10, semibold, `badge` behind, `text_muted`, `RADIUS_S`, padding 1 and 4 (m).
- Foot: 40 high, a border on top; the vault name in `text`, semibold; at the right two icon buttons with a gap of
  4: the settings (`Gear`, tooltip "Settings"), then the one to close the vault (`ArrowSwap`) (m). The gear is the
  way into the settings that a person sees: on Windows and Linux the app draws no menu bar.

**Splitters.** The sidebar (or the search panel in its place) and the links panel can be made wider and narrower.
On the border between such a panel and the document lies a splitter: the 1 px border line, with 4 on each side of
it that also take the pointer (c). Under the pointer and while it is dragged the line is 3 wide and `accent`, and
the pointer is the column-resize cursor (o: "Divider border color (hover)", "Divider border width (hover)"; the
values are chosen). A drag changes the width of the panel: at least 40, with no
largest width, and the document keeps at least 40 (c): what can still be grabbed. In a window too narrow for the widths of the user the docks are
drawn narrower, the right one first; in a wider window they have their widths again. A double click sets the width back to its default (260 for the sidebar, 240 for the links panel).
The left part of the header stays as wide as ribbon and sidebar together. The two widths are kept in the settings
file.

**Menu** (right click). Item 28 high, `RADIUS_S`, padding 6 around the items, text `FONT_UI_SMALL`; a destructive
item ("Delete") in `error` (m).

**Quick switcher.** A modal 640 wide (d), 96 below the top of the window, over a layer of `scrim`. The field: 44 high,
text `FONT_UI_MEDIUM`, a border below it. A result: 32 high, `RADIUS_S`, 8 away from the edges; the letters that
match in `text` and semibold, the rest `text_muted`; the folder of the file behind the name in `text_faint`; the
chosen row `surface_hover` (m). A foot line in `FONT_UI_SMALLER`, `text_faint`: "↑↓ to move", "↵ to open", "esc to
close" (m).

**Search panel.** In place of the file tree. The field: 30 high, `background`, `RADIUS_S`, a border in `border`, in
`accent` while it has the focus (m). Per file a row like a folder row, with a chevron, the name in `text` and the
number of matches as a badge at the right; below it the matching lines in `text_muted`, 16 further in, the match
itself with `highlight` behind and in `text` (m).

**Links panel.** `surface`, a border on its left. Two sections, "Linked mentions" and "Outgoing links": a heading row
of 28 with a chevron, the title in `text_muted`, semibold, and the count as a badge at the right (m). The rows below
are like file rows.

**Graph controls.** A floating box in the top right corner of the graph, 8 from both edges. Closed it is one icon
button (`SettingsGear`). Open it is 240 wide: a title row "Filters" with a close icon; one row of 28 per switch with
its label and, at the right, a toggle of 34 × 18, fully round, `control` when off and `accent` when on, with a round
knob of 14 in `on_accent` (on) or `text_muted` (off) (m); then the choice between the whole vault and the open note
as two segments, and for the note the depth: 1, 2, 3, the chosen one when it is deeper, and "+" for one more: the chosen segment `accent` with `on_accent`,
the others `control` (c).

Below the filters, a title row "Groups" and one row of 28 per group: a round colour dot of 14, the search term of
the group in a field, and a close icon that removes the group; last a plain button "New group" (o: Graph view,
"Groups": "Create groups of notes to distinguish them from each other using color", made by a search term and a
click on the coloured circle). A click on the dot opens a row of the eight colours of `Theme::palette` to pick
from (c: Obsidian opens a free colour picker). A new group takes the first colour no other group uses.

**Vault picker.** Two columns (m). Left, 280 wide, `surface`, a border on its right: the known vaults, each a row
with the folder name in `text` and its path below in `FONT_UI_SMALLER`, `text_faint`. Right, `background`, centred:
the app icon at 96 × 96 (c), "Olivine" at 20, then a row "Open folder as vault" with one line of explanation in `text_muted` and a plain button
"Open" (`control`, `control_hover` under the pointer, `RADIUS_S`, padding 4 and 12).

## Editor

- The text column is at most 700 wide and stands in the middle of the view, with at least 32 free on both sides (d).
- Text: `FONT_TEXT` (16), line height 1.5 (d), `text`. The caret is `text` (d), 1.5 wide. Selected text has
  `selection` behind it.
- Headings: bold. Level 1 is 1.618 × the text size, level 2 1.462 ×, level 3 1.318 ×, level 4 1.188 ×, level 5
  1.076 ×, level 6 1 × (c, close to Obsidian's steps). The line height of a heading is 1.2 × its size.
- Markdown markup (`#`, `**`, `_`, `` ` ``, `[[`, `]]`, `>`, list markers) is `text_faint` (m).
- A link: `accent_text`, underlined (m). A tag: `accent_text` on a fully round patch of `accent` at 15 % alpha (m).
- Inline code and code blocks: the monospace font, `surface` behind, `RADIUS_S` (d).
- A quote: `text_muted`, with a line of 2 in `accent` at the left edge of the text column (m).
- Front matter: `text_muted`.

## Editor: Live Preview

The editor has two modes (o: "Views and editing mode"). **Source mode** shows every character, as the section
above says. **Live Preview** is the mode a note opens in: it "shows formatted text inline while hiding most Markdown
syntax. When your cursor enters formatted content, the underlying syntax becomes visible for editing" (o). The text
that is edited and saved is always the Markdown source; only what is drawn differs. A one-line input field has no
modes.

What counts as Markdown here is what Obsidian's help lists (o: "Basic formatting syntax", "Advanced formatting
syntax", "Obsidian Flavored Markdown", "Callouts", "Embed files"): CommonMark, the tables, task lists,
strikethrough, footnotes and autolinks of GitHub Flavored Markdown, and Obsidian's wikilinks, embeds, tags,
highlights, comments, block ids, callouts and math.

### What is hidden, and when it shows (c)

1. **Inside a line.** The syntax characters of an element (the `**` of strong text, the `` ` `` of code, the `[[`,
   `]]` and the target of a link with another text, the `(url)` of a link, the `\` of an escape) are hidden. They
   show while the caret is inside the element or at one of its two edges, and while the selection touches it.
2. **Markers of a line.** The `#`s of a heading, the `>` of a quote, the `[!type]` of a callout, the characters of
   a rule, the `[^id]:` of a footnote are hidden, and show while the caret or the selection is on that line.
3. **Edges of a block.** The fence lines of a code block, the `---` lines of front matter, the `$$` lines of a math
   block and the underline of a setext heading are drawn as an empty strip of half a line, and show as text while
   the caret or the selection is anywhere inside the block.
4. **List markers are never hidden.** `-`, `*` and `+` are drawn as a bullet, a task box as a checkbox, a number as
   typed. The source characters of a marker show while the caret is inside the marker.
5. **Comments stay visible**, in `text_faint`: nothing is hidden for good.
6. The caret is never inside hidden text: by rules 1 to 3, where the caret is, the syntax shows.

### Elements

Text sizes, the column and the colours of plain text are those of the section "Editor". All of the following is
chosen (c) unless marked; Obsidian has these elements (o) and its own values are not in its documentation.

| Element | Source | How it is drawn |
|---|---|---|
| Heading | `# Title`, also `Title` over `===` or `---` | As in "Editor": bold, larger by level; 0.5 of a body line free above it. |
| Strong, emphasis, strikethrough | `**a**`, `*a*`, `~~a~~` | Bold, italic, struck through. |
| Highlight | `==a==` | `highlight` behind the text. |
| Inline code | `` `a` `` | Monospace, `surface` behind, `RADIUS_S`. |
| Internal link | `[[Note]]`, `[[Note\|text]]`, `[[Note#Heading]]` | `accent_text`, underlined. Shown: `Note`, `text`, `Note > Heading`. |
| External link | `[text](url)`, `<https://…>`, a bare URL | `accent_text`, underlined; shown: `text`, or the URL. |
| Tag | `#tag` | `accent_text` on a round patch of `accent` at 15 % alpha. |
| Footnote | `[^1]`, and `[^1]: text` | The reference as `[1]` in `accent_text`; the marker of the definition as `1.` in `text_faint`. A click on a reference with the `secondary` modifier held puts the caret at the start of the text of its definition. |
| Comment | `%%a%%` | `text_faint`. |
| Escape, entity | `\*`, `&amp;` | The character itself: `*`, `&`. |
| HTML | `<b>`, an HTML block | Not rendered: monospace, `text_faint`. |
| Math | `$a$`, a `$$` block | Not typeset: monospace, `text_muted`; a block on `surface`. |
| Block id | `^id` at the end of a block | `text_faint`. |
| Bullet list | `- a`, `* a`, `+ a` | A round dot of 5 in `text_faint` in place of the marker. Each level is 24 further in. The text of an item wraps under its own text, not under the marker. |
| Numbered list | `1. a`, `1) a` | The number as typed, `text_faint`, in the same place as a bullet. |
| Task | `- [ ] a`, `- [x] a` | A box of 16 with `RADIUS_S` in place of the marker: a border of 1 in `text_faint`; when done, filled with `accent` and a `Check` icon of 12 in `on_accent`, the text `text_muted` and struck through (o: "Checked text decoration"). A click on the box sets or clears it. |
| Quote | `> a` | `text_muted`; a bar of 2 in `accent` at the left edge, the text 16 further in; a quote inside a quote has its own bar, 16 further in. |
| Callout | `> [!tip] Title` and `>` lines | A box over all its lines: the callout's colour at 10 % alpha over `background`, `RADIUS_S`, 12 free inside at the left and the right. Title line: an icon of 16 and the title, both in the callout's colour, semibold; with no title, the type with a capital first letter. Types, aliases and that an unknown type is a note: (o) "Callouts", "Supported types". A `-` or `+` after the type makes the callout foldable: a chevron at the right end of the title line, a click on the chevron (an area of 24 at the right end of the line) folds or unfolds the body; `-` starts folded. A click anywhere else on the title line puts the caret there. A folded body takes no height. Whether a callout is folded is a state of the view: it is not written into the note. The caret is never in a folded body: the arrow keys step over it, and a callout unfolds when the caret is put into its body. |
| Rule | `---`, `***`, `___` | A line of 2 in `border` across the column, in the middle of the line's height (o: "Horizontal rule border thickness"; the value is chosen). |
| Code block | fenced with `` ``` `` or `~~~`, or indented | Monospace at 0.875 of the text size; `surface` behind the whole block, across the column, `RADIUS_S` at its four corners; 12 free inside at the left; the language of the fence at the right end of the first strip, `FONT_UI_SMALLER`, `text_faint`. Lines do not wrap: a long line is cut off at the edge of the block. The code has colours when the fence names a language ("Colours in code blocks", below). |
| Front matter | `---` … `---` at the start | Like a code block, text `text_muted`. |
| Table | rows of cells between `\|` | See "Tables". |
| Image | `![alt](path or url)`, `![[image.png]]`, with `\|300` or `\|300x200` for a size (o: "Embed files") | The picture below its line, at its size, at most the width of the column, `RADIUS_S`. With a width only, the height follows the picture's proportions. A picture that cannot be loaded: a box with the name in `text_muted`. A picture from the web is not fetched (c: the app makes no network requests): a box with the URL, and a click on it opens the URL with the system. |
| Embedded note | `![[Note]]`, `![[Note#Heading]]` | Below its line, a box with a bar of 2 in `accent` at the left: the name of the note in `text_muted`, `FONT_UI_SMALL`, then the text of the note (or of that section), formatted, as high as the text; it cannot be edited there. A click on the name opens the note. |
| Other embeds | audio, PDF, a whiteboard, a search | A box with the file's name; a click opens the file. |
| An embed alone on its line | `![[image.png]]` with nothing else on the line | The line's own text is hidden while the caret and the selection are not on the line (rule 2): only the picture or the box is drawn. An embed inside a line of text is drawn as a link, and its picture or box below the line. A picture or box is not drawn for an embed in a list item, a quote, a callout or a table, nor inside an embedded note: there the embed is a link (c: not built). |
| Diagram | a code block with the language `mermaid` | A code block. |

The colour and icon of a callout, by type (c; the eight colours are `Theme::palette`):

| Type (aliases) | Colour | Icon |
|---|---|---|
| note | blue | `Edit` |
| abstract (summary, tldr) | cyan | `ListUnordered` |
| info | blue | `Info` |
| todo | blue | `Checklist` |
| tip (hint, important) | cyan | `Lightbulb` |
| success (check, done) | green | `Check` |
| question (help, faq) | orange | `Question` |
| warning (caution, attention) | orange | `Warning` |
| failure (fail, missing) | red | `Close` |
| danger (error) | red | `Flame` |
| bug | red | `Bug` |
| example | purple | `ListOrdered` |
| quote (cite) | `text_muted` | `Quote` |

### Keys in lists (o: "Use `Tab` or `Shift+Tab` to indent or unindent selected list items"; the rest is chosen)

- `enter` in an item of a list starts the next item on a new line: the same inset, the same marker; a number one
  higher; a task box that is empty. `enter` in an item with no text takes the marker away and leaves an empty line.
  `shift-enter` breaks the line without a new item.
- `tab` moves the item of the caret, or all items the selection touches, one level in (as far as one level below the
  item above), `shift-tab` one level out. One level is the width of the marker of the item above. Outside a list and
  a table, `tab` and `shift-tab` do what they did before.
- `enter` in a quote or a callout starts the next line with the same `>` markers; in a line that has only the
  markers, it takes them away.
- A numbered list that is in order stays in order: after a key added, removed or moved an item, the items of that
  list at that level are numbered again from the number of the first item, in the same step of undo. A list
  that was not in order (all `1.`, numbers the user chose) is left as it is (c).

### Tables

A table is drawn as a grid in both of the caret's states: its cells are edited in place, and the `|` and the
delimiter row are never shown in Live Preview (o: tables are edited in place and changed through a menu on a right
click: "you can right-click a table to add or delete columns and rows").

- Lines of 1 in `border` around the table and between all cells. A cell has 6 free above and below its text and 10
  at the left and the right. The header row is semibold on `surface`.
- A column is as wide as its widest cell, at least 48. If the table is wider than the column of the text, the
  columns are made narrower in proportion and the text of a cell wraps inside it.
- A column is aligned left, centre or right as its delimiter cell says (`:--`, `:-:`, `--:`).
- Inline elements in a cell are drawn and revealed as anywhere else.
- `tab` goes to the next cell and `shift-tab` to the one before, with the text of the cell selected; `tab` in the
  last cell adds an empty row. `enter` goes to the cell below, and adds an empty row below the last row. A `|` that
  is typed into a cell is written as `\|`.
- A right click on a cell opens a menu (as "Menu" under "Window"): Insert row above, Insert row below, Insert
  column left, Insert column right, Delete row, Delete column, Align left, Align centre, Align right.
- After every change through the keys or the menu, the source of the table is written again with its columns
  padded to one width: a `|` at both ends of every line, one space on both sides of the text of a cell, at least
  three `-` in a delimiter cell, the colons of the alignment kept. One change is one step of undo.
- The caret is only ever in the text of a cell, also of an empty one. The arrow keys go through the text of a cell
  and on into the next cell; up and down go to the same column of the row above or below, and out of the table at
  its first and last row. `backspace` at the start and `delete` at the end of a cell do nothing.
- "Delete row" on the header row makes the first row below it the header; with no row below, it deletes the table.
  "Delete column" on the only column deletes the table.
- Only while the caret is in the delimiter row, which happens while a table is being typed, the table is drawn as
  its source lines. A table inside a quote, a callout or a list item is drawn as its source lines (c: not built).

## Graph

- Background `background`. A note is `graph_node`, a missing note `graph_node_unresolved`, a tag `graph_node_tag`, an
  attachment or whiteboard `graph_node_attachment`. Links are `graph_edge`. Labels are `graph_text` (d).
- While a node is under the pointer: it and its neighbours are `graph_node_focused`, their links
  `graph_edge_highlight`, and every other node, link and label is drawn at 20 % alpha (m).

- A node that belongs to a group is drawn in the colour of its group, whatever kind it is. Where a node matches
  several groups, the first group in the list wins (c). While a node is under the pointer it is
  `graph_node_focused`; its neighbours keep the colour of their group, or are `graph_node_focused` if they have
  none; all others are drawn at 20 % alpha in their own colour (c).

## Whiteboard

- Background `background`, with a grid of dots: a dot of 1.5 pixels in `canvas_dot` every 20 board units at zoom 1
  or more (m). Below zoom 1 the step doubles as often as needed so that dots are at least 24 pixels apart on screen,
  and never more than 8,000 are drawn in one frame (c).
- A card: `RADIUS_M`, a border of 2. Without a colour: border `canvas_card_border`, fill `background`. With a preset
  colour 1 to 6 (`Theme::canvas_color`) or a hex colour: border in that colour at 70 % alpha, fill in that colour at
  7 % alpha, over `background` (m). A selected card has a border of 2 in `accent` (c).
- A group: the same border and fill rules, and its label above its top left corner at `FONT_UI_MEDIUM` in
  `text_muted` (m).
- A file card has the file's name above its top left corner in `FONT_UI_SMALL`, `text_faint` (m).
- A link: 2 wide, `text_faint`, or its own colour; its label on a patch of `background` in `text` (m).
- Floating controls in the top right corner, 8 from both edges, as groups of icon buttons of 32, stacked: zoom in
  (`ZoomIn`), fit all (`ScreenFull`), zoom out (`ZoomOut`); below, apart by 8: undo (`Discard`), redo (`Redo`) (m).
- A floating group at the bottom, in the middle, 12 from the edge: one icon button of 40 that adds a card in the
  middle of the view (`Note`) (m).

## Stage 5 views

**Command palette.** The modal of the quick switcher, with the same sizes: 640 wide, 96 below the top of the
window, over `scrim` (m, o: "Command palette"). A row: the title of the command, the letters that match in `text`
and semibold, the rest `text_muted`; at the right end its key as one chip per key (`control` behind, `RADIUS_S`,
padding 1 and 6, `FONT_UI_SMALLER`, `text_muted`), written as the system writes keys: "⌘ P" on macOS, "Ctrl P"
elsewhere (c). The foot line: "↑↓ to move", "↵ to run", "esc to close".

**Find bar.** At the top right of the note, over its text, 8 from the top and 16 from the right edge of the view:
`surface`, a border in `border`, `RADIUS_M`, the shadow of a menu, padding 6 (c; Obsidian shows its bar at the top
of the note). One row of 30, or two with the replace row, 6 apart.
- Find row: the field (220 wide, the look of the field of the search panel), then the count in `FONT_UI_SMALLER`,
  `text_muted` ("3 of 17", "No results" in `text_faint`), then icon buttons of 26: match case (`CaseSensitive`),
  whole word (`WholeWord`), previous (`ArrowUp`), next (`ArrowDown`), close (`Close`). A button that is on is
  `accent_text` on `control`.
- Replace row: the field (220 wide), then two plain buttons "Replace" and "Replace all" (`control`,
  `control_hover` under the pointer, `RADIUS_S`, padding 4 and 10, `FONT_UI_SMALL`).
- Every match in the text has `highlight` behind it (o: "Find matches"); the current match is the selection.

**Suggestions.** A list below the caret, its left edge at the start of what is being typed: `surface`, a border,
`RADIUS_M`, the shadow of a menu, at least 240 and at most 420 wide, at most 8 rows of 28 and then it scrolls;
above the caret when there is no room below (c). A row: the label in `text`, `FONT_UI_SMALL`; the detail (the
folder of a file, the level of a heading) after it in `text_faint`; the chosen row `surface_hover`, `RADIUS_S`,
4 from the edges of the list. Nothing to suggest: one row "No match" in `text_faint`.

**Right panel.** The links panel is one tab of the right panel. A strip of 36 at the top of the panel, a border
below it, icon buttons of 28 in a row, 4 apart, 8 from the left: Links (`Link`), Outline (`ListTree`); the open
tab `accent_text` on `control`, the others `text_muted` (m: the tab icons of a sidebar).
- Outline: a row is 26 high as a file row, `text_muted`, 16 further in for each level below the highest level in
  the note; a heading that has headings below it has a chevron before it and folds them (m). Under the pointer
  `surface_hover`. A note without headings: "No headings" in `text_faint`, 12 from the edges.
- Tags (o: "Tags view"): the third tab, icon `Tag`. A row is 26 high as an outline row: a chevron before a tag that
  has tags below it (it folds them), the name of the tag with its `#` in `text_muted`, the last part only for a
  nested tag, and at the right end, 12 from the edge, the count of its notes in `FONT_UI_SMALLER`, `text_faint`.
  16 further in per level. Sorted by name. Under the pointer `surface_hover`. A vault without tags: "No tags" in
  `text_faint`, 12 from the edges.
- Properties (o: "Properties view"): the fourth tab, icon `Info`. One row per property of the open note, 30 high,
  12 from the edges: the key in `text_muted`, `FONT_UI_SMALL`, in a column of 96 (a click makes it a field: `enter`
  renames); then the value as its control over the rest of the row: a text, a number and a date as a field
  without a border until it has the focus (a value the type cannot hold is drawn in `error` and not written); a
  checkbox as the box of a task; a list as its items in chips (`control`, `RADIUS_S`, padding 1 and 6, a cross in
  the chip under the pointer takes the item out) with a field behind them that adds one on `enter`; anything else
  as its source in `text_faint`, not editable, with the tooltip "Edit in the note". Under the pointer the row is
  `surface_hover` and has a cross (`Close`, a button of 22) at its right end that removes the property. Below the
  rows a plain button "Add property" (the look of the buttons of the find bar). A note without properties: "No
  properties" in `text_faint`, 12 from the edges, and the button (c).
- Links, a third section "Unlinked mentions" below "Linked mentions" and "Outgoing links", with the same heading row
  (it folds, and it starts folded) and the count behind it (o: "Backlinks", "Unlinked mentions"). A row: the name
  of the note as a file row, and below it, 24 in, the line of the mention in `FONT_UI_SMALLER`, `text_muted`, the
  mention itself in `text`, semibold, as the search panel draws a match. While the vault is read: "Searching…" in
  `text_faint`.

**Settings.** A modal over `scrim`, in the middle of the window: 860 wide and 600 high, never nearer than 32 to an
edge of the window; `surface`, a border in `border`, `RADIUS_M`, the shadow of a menu (c; o: "Settings").
- At the left a column of 220 with a border at its right, padding 8; it scrolls when it is too high (m: the
  settings window of Obsidian 1.15).
- The close button (`settings-close`) stands in a bar of 44 at the top of the right part, 12 from the top and the right
  edge; the page scrolls below that bar and is cut at its lower edge, so no row and no control ever lies under the
  close button. An open list of a control (a dropdown) is drawn above everything of the dialog, the close button
  included (c).
  - At the top a search field: the field of the search panel, as wide as the column, the icon `Search` in it, the
    placeholder "Search settings…" (m).
  - Below it two groups, 12 apart. A group starts with its name in a row of 24, padding 12, `FONT_UI_SMALLER`,
    `text_faint`: "Options", then "Core features" (m; Obsidian names its second group "Core plugins", Olivine has
    no plugins).
  - The sections as rows of 30, padding 12, `FONT_UI_SMALL`: an icon of 16 in the colour of the text, 8, the name;
    the open one `text` on `control` with `RADIUS_S`, the others `text_muted`, `surface_hover` under the pointer (m).
  - "Options": General (`Info`), Editor (`Edit`), Files and links (`Files`), Appearance (`ColorMode`), Interface
    (`Window`), Hotkeys (`Code`), Agents (`CircuitBoard`, only with a profiles file). "Core features": Daily notes (`Calendar`),
    Templates (`Copy`), Unique notes (`NewFile`), File recovery (`History`) (c).
- At the right the open section, padding 24, it scrolls: its name in `FONT_UI_MEDIUM`, semibold, 16 above the first
  card; a close icon (`Close`) at the top right of the modal.
- The rows of a section stand in cards: `background`, a border of 1 in `border`, `RADIUS_M`, 16 between two cards
  (m). A card can have a heading above it: `FONT_UI_SMALL`, semibold, `text`, 8 above the card (m).
- One setting per row, at least 44 high, padding 12 at the left and the right, a line of 1 in `border` between the
  rows of a card: at the left its name in `text`, `FONT_UI_SMALL`, and below it one line that says what it does in
  `text_muted`, `FONT_UI_SMALLER`; at the right its control.
- Search: while the field holds text, the right part shows, in place of the open section, every row whose name or
  description holds the text: per section one card under the name of the section as heading, in the order of the
  list; no section is marked open at the left. Nothing found: the line "No settings found." in `text_muted` (o:
  "Settings": "search for settings by name or description").
- General (c): one card with the row "Version", the line "Olivine " and the version below it, and at the right the
  plain button "About", which opens the About dialog.
- Controls: a switch (the switch of the graph filters); a choice between a few values as plain buttons in a row
  (the look of the buttons of the find bar; the chosen one `accent_text` on `control`); a text field (the field
  of the search panel, 220 wide).
- Hotkeys: a field "Filter" at the top of the section; per command a row of 32: its title, and at the right its
  key as chips (as the command palette draws them), "Not set" in `text_faint` when it has none. A click on the
  chips makes them "Press a key…" in `accent_text` until the next key press; a cross (`Close`, a button of 22)
  after the chips gives the default back and shows only when the key is not the default. A key that two commands
  have is drawn in `error` in both rows.
- Agents (c): the first row is "Agent API" with a switch and the line "Programs on this computer can steer Olivine.
  Off: no port is open."; while the server runs a second line in `text_faint`, "Listening on 127.0.0.1:" and the
  port; a start that failed has its sentence there in `error`. Below it one block per profile, 16 apart:
  `background`, a border of 1 in `border`, `RADIUS_M`, padding 12.
  - The head of a block: the name in a text field at the left; at the right three plain buttons, 8 apart: "Copy
    token", "New token", "Remove" (its text in `error`). After a click "Remove" reads "Really remove?" until the
    pointer leaves the block; the second click removes. A token is never drawn.
  - A row "Otherwise" with the line "A call that no rule names." and the choice "Deny", "Ask".
  - Three rows "Allow", "Ask", "Deny": the word in a column of 64 in `text_muted`, `FONT_UI_SMALL`; right of it the
    rules as chips that wrap, 6 apart: `control`, `RADIUS_S`, padding 2 and 6, the rule in `text` at
    `FONT_UI_SMALLER`, and behind it a cross (`Close`, a button of 16) that takes the rule away; after the last chip
    a text field of 180 with the placeholder "Add a rule…". A rule the app refuses: the border of the field in
    `error` and the reason below the row in `error`, `FONT_UI_SMALLER`.
  - Below the last block a plain button "Add profile", and 12 below it, in `text_faint`, `FONT_UI_SMALLER`, wrapped:
    "A rule is a method (files.read), a group (files.*) or a class (@read, @write, @control, @admin). Brackets limit
    it to a path or a command: files.write(Projects/**). Deny wins over Ask, Ask over Allow. A command does what
    it does, also to the open file: allow single commands, commands.run(graph:open)."

**File tree: drag and drop.** A row that is dragged follows the pointer as a chip: `surface_hover`, `RADIUS_S`,
padding 2 and 8, its name in `text`, 12 right of and below the pointer (c). The folder it would go into has an
outline of 1 in `accent` around its row and its rows below (c); the empty part of the tree stands for the vault
root and gets the outline around the whole tree. A closed folder under a dragged row for 600 ms opens (c).

**Folding** (o: "Folding"). A heading with lines below it and a list item with items below it have an arrow in the
margin, at the left of their first line: `ChevronDown` of 14 in `text_faint`, its right edge 6 left of the text of
a heading and 6 left of the dot, the number or the box of a list item, in the middle of the first row of the line.
It is drawn while the pointer is over that line; under the pointer itself it is `text`. A folded line always shows
`ChevronRight` in `text_muted`, and behind its text, 6 further, a chip with "…" (`control`, `RADIUS_S`, padding 0
and 6, `text_muted`). A click on the arrow folds and unfolds; a click on the chip unfolds. What is folded takes no
height. The arrows are drawn in Live Preview and in Source mode, not in a field of one line (c).

**Reading view** (o: "Views and editing mode"). The note as Live Preview draws it with the caret nowhere: no line
shows its markup, there is no caret, and nothing can be typed. The pointer is an arrow over text and a hand over a
link, a tag and a task box. Selected text has `selection` behind it. The button of the view header shows
`Eye` in this mode and goes Live Preview, Source, Reading, Live Preview (c).

**File recovery** (o: "File recovery"). A modal with the size, the scrim and the close button of the settings.
Three columns with a border of 1 in `border` between them. Left, 240 wide: a field (the look of the field of the
search panel, 8 from the edges), below it the notes that have snapshots as file rows of 28, the chosen one
`surface_hover`. Middle, 200 wide: the snapshots of the chosen note as rows of 28, the date and the time
("2026-12-09 14:05") in `text`, the size behind it in `text_faint` ("12 KB"), the chosen one `surface_hover`.
Right: the text of the chosen snapshot in the monospace font, `FONT_UI_SMALL`, `text`, 16 from the edges, it
scrolls; below it a row of 44 with a border at its top and, at its right end, the plain buttons "Copy" and
"Restore" (the look of the buttons of the find bar, 8 apart, 12 from the edge). No snapshots: "No snapshots yet"
in `text_faint` in the middle of the modal (c).

**Bookmarks** (o: "Bookmarks"). In place of the file tree, like the search panel; its button in the header is
`Bookmark`, after the one of the search. At the top a row of 40 as the toolbar of the sidebar, with one icon
button in its centre: "Bookmark the active tab" (`Add`). Below it the bookmarks as rows of the file tree (26 high,
the same text and hover colours), each with an icon of 14 in `text_faint` before its name: `File` for a file,
`Folder` for a folder, `Search` for a search. The name is the title, else the name of the file or folder without
`.md`, else the query. A bookmark whose file is gone: `text_faint`. No bookmarks: "No bookmarks" in `text_faint`,
12 from the edges. A right click opens the menu of the bookmark, with the look of the menu of the tree; "Rename"
makes the name a field, as renaming a file in the tree does (c).

**Passages.** A part of another note inside a note.
- An embedded note keeps its box (see "Elements": embedded note). The text in it is edited where it is: the caret
  and the selection are drawn there, and the box of the passage that has the focus has its border in `accent` (c).
- Linked mentions, at the foot of a note: 48 below the last line, a divider of 1 in `border` over the width of the
  column, then the title "Linked mentions" in `FONT_UI_SMALL`, semibold, `text_muted`, with the count as a badge
  behind it (m: "Backlinks in document"). Per note a row of 28: a chevron, the name of the note in `text`, semibold;
  it folds the mentions of that note, and its name opens the note. Per mention, 16 further in: its crumbs in one
  line (`FONT_UI_SMALLER`, `text_faint`, the parts joined by " › "), then the passage, with a bar of 2 in `border`
  at its left, `accent` while it has the focus (c). 12 between mentions, 20 between notes.

**Groups.** With more than one group, the tab part of the header is cut as the centre is: the strip of a group is
above the group and as wide as it (o: "Tabs", "Split a tab group"). Between two groups lies a splitter with the
look of the other splitters (1 px in `border`; 3 wide and `accent` under the pointer and while dragged; the
column-resize cursor), from the bottom of the header to the status bar. No group gets narrower than 240; a double
click makes the two groups equal (c).
- The active tab of the group that has the focus is drawn as the active tab. The active tab of another group has
  the background `background` and its text in `text_muted` (c).
- Each group has its own view header.
- An empty group: in its middle "No file is open" in `text_faint`, `FONT_UI_SMALL` (c).
- The menu of a tab (right click), the menu of the app: "Split right", "Move to the group on the right", "Move to
  the group on the left", "Close".

**Page preview.** A popover: `surface`, a border in `border`, `RADIUS_M`, the shadow of a menu; 440 wide and as
high as its note, up to the room above or below the pointer, at least 320 when the note needs it (c; o: "Page preview"). Its top left corner is 8 below the pointer; above the pointer when there is
no room below; always 8 inside the window. A title row of 32 with a border below it: the name of the note in
`text`, `FONT_UI_SMALL`, semibold, and the part the link names (`# Heading`, `^block`) after it in `text_muted`.
Below it the note as the reading view draws it, padding 12, with its own scroll.

**Pickers of the note composer.** The modal of the quick switcher with the same sizes. The foot line of the merge
picker: "↵ at the end", "⇧↵ at the start", "esc to close"; of the extract picker also "⌘↵ to create" (keys
written as the system writes them, as in the command palette). The question of a merge takes the place of the
list: one row in `text`, `FONT_UI_SMALL`, and the foot line "↵ to merge", "esc to go back".

**Unique notes in the settings.** A section "Unique notes" after "Templates", with three rows as the rows of
"Daily notes": "Format", "Folder", "Template".

**Colours in code blocks.** The kinds of tokens and their colours, the same in both themes by name (o: "Code",
the CSS variables of the default theme, for the first two; the others are chosen):
- comment: `text_faint` (o: `--code-comment`);
- the name of a function: `Hue::Yellow` (o: `--code-function`);
- keyword: `Hue::Pink`; string: `Hue::Green`; number, constant and other fixed values: `Hue::Purple`;
- the name of a type, and a tag of a markup language: `Hue::Red`; property and attribute: `Hue::Cyan`;
- operator and punctuation: `text_muted`; everything else: `text`.
No bold, no italics. The fence lines and the name of the language are drawn as before.

**Footnotes** (o: "Footnotes view"). The fifth tab of the right panel, icon `References`. A row is 26 high as an
outline row, 12 from the edges: the label with a dot behind it (`1.`) in `text_faint` in a column of 32, then the
first line of the text in `text_muted`, cut with an ellipsis. A definition nothing refers to: its text in
`text_faint`. A label with no definition: "No definition" in `error`. Under the pointer the row is
`surface_hover` and has a button of 22 at its right end (`ArrowUp`, tooltip "Go to the reference"). A note
without footnotes: "No footnotes" in `text_faint`, 12 from the edges (c).

**Slides** (o: "Slides"). The presentation is a layer over the whole window in `background`. The slide lies in a
column in the middle, 48 from the edges of the window. At the top right, 16 from both edges, a button of 28
(`Close`, tooltip "End the presentation"). At the bottom right, 16 from both edges, two buttons of 28
(`ChevronLeft`, `ChevronRight`), 4 apart; a button that has no slide to go to is `text_faint` and does nothing.
At the bottom left, 16 from both edges, the count "3 / 12" in `FONT_UI_SMALL`, `text_faint`. The buttons are
`text_muted`, and `surface_hover` under the pointer (c).

**All properties** (o: "Properties view"). At the top of the "Properties" tab a row of 32, 8 from the edges: two
buttons "File" and "All" side by side with the look of the buttons of the find bar, the chosen one `control` with
`text`, the other `text_muted`. In "All" a button of 22 at the right end of that row (`SortPrecedence`) opens the
menu of the app with "Name (A to Z)" and "Count (highest first)", the chosen one with a check. A row is 26 high
as a tag row: the icon of the kind (14, `text_faint`: text `CaseSensitive`, list `ListUnordered`, number `ListOrdered`,
checkbox `Checklist`, date and date with time `Calendar`, anything else `Code`, and `Question` when the notes do
not agree), the key in `text_muted`, and at the right end the count in
`FONT_UI_SMALLER`, `text_faint`. Under the pointer `surface_hover`. A vault without properties: "No properties"
in `text_faint`, 12 from the edges (c).

**Layouts** (o: "Workspaces"). The modal of the quick switcher with the same sizes. The field has the placeholder
"Name of a layout…". A row: the name; under the pointer and when marked, a button of 22 at its right end
(`Close`, tooltip "Delete layout"). When the field holds a name that no row has, the first row is "Save the
layout as "<name>"" with the icon `Save`. The foot line: "↵ to load · ⌘↵ to save over it" with the key names of
the platform, as the other pickers write theirs. No layouts and an empty field: "No layouts" in `text_faint` (c). A layout that this version cannot read has a row like the others (c).

**Math** (o: "Advanced formatting syntax", "Math"). A typeset block: in the middle of the column, 8 above and 8
below it, no surface of its own (the surface of a math block is for its source). A typeset span: in the line, on
the baseline. Both in `text`. A source the typesetter cannot read: its text in `error`; the message below a block
in `error` at the size of a code block's label (c). While the caret is in a block: the source on its surface as
today, and the typeset formula below it with 8 above (c).

**Diagrams** (o: "Advanced formatting syntax", "Diagram"). In the middle of the column, 8 above and 8 below, no
surface, no border. Text: `text`. Lines and arrows: `text_muted`. The fill of a node: `surface`. The border of a
node: `border`. Where the renderer has no option for one of these, its nearest option gets the colour (c). The
message of a diagram that cannot be read: below the code, in `error`, at the size of a code block's label (c).

**HTML in the text.** `<kbd>` and `<code>`: the look of inline code. `<mark>`: the look of a highlight. `<sub>`,
`<sup>`, `<small>`: 0.8 of the size of the line, on the baseline (c: the layout does not raise or lower text). A
colour of `<span>` or `<font>` is taken as written, in both themes. A hidden comment takes no room.

**A split downward** (o: "Tabs", "Split your editor"). The groups at the top of their columns keep their strips
of tabs in the header of the window, as today. A group below another has its strip at its own top: as high as
the tab part of the header, on `surface`, with a line of 1 in `border` above it (c). The border between two
groups of a column: the splitter of the columns, turned by 90 degrees, with the cursor for a vertical resize.
The focused group is marked as today.

**Rename a property.** The menu: the menu of a row in the file tree (sizes, colours), one item "Rename…", with no
icon, as the items there. The modal: the modal of the quick switcher with the same sizes, the field with the name
selected, no rows; the foot line: "↵ to rename in N notes" (c).

**A tab dragged to another group** (o: "Tabs", "Arrange tabs"). Over a strip the line of the place shows, as
today. Outside the strips the tab follows the pointer as the chip of the file tree's drag does: `surface_hover`,
`RADIUS_S`, padding 2 and 8, its title in `text`, 12 right of and below the pointer (c). The zone of a document
that would take the tab is filled with `selection` and has an outline of 1 in `accent` (c): an edge zone is the
outer quarter of the document at that side, the middle zone the whole document.

**A note in more than one group.** No look of its own: each tab of the note is a tab as the others, and each
shows the mark of unsaved text (c).

**Tables, embeds and code blocks inside a quote, a callout or a list item.** Each is drawn as at the top level,
moved to the inset of its container and as wide as the room that is left; the bar of a quote and the box of a
callout run beside and around them as beside lines of text (c).

**Pictures from the web.** A loaded picture is an embedded picture. One that failed: the box of today with the
address in `text_muted`, and below it the reason in `error` at `FONT_UI_SMALLER` (c). The switch in the settings
stands with the settings of files and links, with one line of description below its name, as the other switches
with a description (c).

**Graph: arrows.** With arrows on, a link that is drawn has an arrowhead at the node it points to: a filled
triangle in the colour and with the alpha of its link, its tip at the rim of that node, 6 long and 5 wide in
view pixels (c), both multiplied by the link thickness, at most by 3 (c). A link whose part between the two
rims is shorter than 16 view pixels on screen has no arrowhead (c). The link ends at the base of its arrowhead.

**Search panel: options.** A row of 28 below the field. At its left end the count line of today. At its right
end three icon buttons (`icon_button`): "Match case" (`CaseSensitive`), the order (`SortPrecedence`), "More
options" (`Ellipsis`). The icon of "Match case" is in `accent` while the switch is on (c). The two menus are the
menu of a tab: the same panel, rows and sizes; a row that is on has `Check` at its left, the others the same
room without an icon (c). A line of "Explain search term": `FONT_UI_SMALLER`, `text_muted`, 8 further in for
every two spaces it begins with (c). A line of context: the look of a hit line, in `text_faint` (c). The line
for a search that was cut short: `FONT_UI_SMALLER`, `text_muted` (c).

**Tabs: pin and the empty tab.** A pinned tab shows `Pinned` in `text_muted` where the close button of a tab
stands, at the same size; the tab is as wide as a tab that is not pinned (c). The button for a new tab is an
`icon_button` with `Add` behind the last tab of a strip, with the tooltip "New tab". An empty tab: its
document is `background`; in its middle "No file is open" at `FONT_UI_MEDIUM` in `text_muted`, and 16 below it
the three rows, each 28 high and 260 wide: the name at the left in `accent`, the key of its command at the
right as the command palette draws a key; a row under the pointer has `surface_hover` behind it (c).

**Whiteboard: selecting and sizing.** The selection box: a fill of `accent` at 10 % alpha and a border of 1 in
`accent` (c). The one selected card shows a square handle of 8 view pixels at each of its four corners: fill
`background`, border 1 in `accent` (c); an edge has no mark, and the pointer over an edge or a corner has the
shape of the direction it sizes in. A guide line of snapping: 1 pixel in `accent`, from the far edge of the
moving box to the far edge of the card it snapped to (c).

**Whiteboard: links.** A selected link is 3 wide and in `accent`, with its arrowheads (c). The handle at an end
of a link: a circle of 10 view pixels, fill `background`, border 2 in `accent` (c). The field of a label: at the
middle of the link, the look of the label patch, with a border of 1 in `accent`, at least 80 wide (c).

**Graph controls: search, display, forces.** "Search files" is a field with the look of the field of a group,
with the placeholder "Search files…", above the switches. Below the groups stand the title rows "Display" and
"Forces", as the title row "Groups", each with its rows of 28. A slider row: the label at the left in
`FONT_UI_SMALL`; at the right a track 96 wide and 4 high, fully round, in `control`, its part left of the thumb
in `accent`; the thumb is a circle of 12 in `accent`; the tooltip of the row says the value with one decimal
(c). "Restore default settings" is an `icon_button` (`Discard`) left of the close icon of the box, with that
tooltip (o). The menu of a node is the menu of a tab: the same panel, rows and sizes.

**Whiteboard: controls.** A panel of a control has the look of a group of controls: `surface`, a border of 1 in
`border`, `RADIUS_M`, the same shadow, padding 4 (m). "Board settings" is one icon button of 32 (`Gear`) in a
group of its own above the zoom group, apart by 8; "Reset zoom" is `ScreenNormal` (c). A row of a panel: 28 high,
padding 8 at both sides, `FONT_UI_SMALL` in `text`, `surface_hover` behind the row under the pointer, `RADIUS_S`;
a row that is on has `Check` at its right end in `accent` (c). The panel of "Board settings" opens at the left of
its button, apart by 8, their tops in line (c). The bar at the bottom: three icon buttons of 40 in one panel:
`Note` "Add a card", `FileText` "Add note from vault", `FileMedia` "Add media from vault" (o: "Canvas", "Add
cards"). The bar of the selection: a panel with icon buttons of 28 in a row, apart by 2, each with its name as
tooltip: `Trash` "Remove", `SymbolColor` "Set color", `Target` "Zoom to selection", `Edit` "Edit", `Layout`
"Align", `ArrowSwap` "Line direction", `Edit` "Edit label", `ClearAll` "Remove label" (c). A panel of the bar
opens below the bar, apart by 4, its left edge at the left edge of its button (c). A field of "Set color": a
circle of 20; no colour: fill `background`, border 1 in `border`; a preset: fill `Theme::canvas_color`; the
colour all selected things have has a ring of 2 in `accent` (c).

**Whiteboard: groups and web cards.** A web card has the host of its address above its top left corner, as a
file card has its name: `FONT_UI_SMALL`, `text_faint` (c). The field of the label of a group: the look of the
field of the label of a link, at the place of the label of the group, in `FONT_UI_MEDIUM` (c).

**Menus of a file.** A line between two parts of a menu: 1 high in `border`, with 4 above and below, as wide as
the rows (c). The list of folders of "Move file to…" and the question of a delete for good are the modal of the
quick switcher, with the same sizes; a folder row shows its path from the vault folder, the vault folder as "/"
(c).

**Bookmarks: groups.** A row of a group: a chevron (`ChevronRight` collapsed, `ChevronDown` open) in
`text_faint`, then the title in `text`; the rows inside are 16 further in for each level (c). "New bookmark
group" is an `icon_button` (`NewFolder`) in the bar of the panel, right of "Bookmark the active tab", with that
tooltip (o). The line that shows where a dragged row goes: 2 high in `accent`, as wide as the row; the group a
row is dropped into has `surface_hover` behind it (c). A bookmark of a heading or a block has the icon `Note`; of
the graph `RepoForked` (c).

**A tab for a file.** Background `background`. A picture has no border. The page of another file: in the middle
of the tab, a column with 12 between its parts: the icon `File` at 48 in `text_faint`; the name in
`FONT_UI_MEDIUM`, `text`; the size, and the line of a fault when there is one, in `FONT_UI_SMALL`, `text_muted`;
the button "Open in default app" with the look of the buttons of the settings view (c).

**Editor: line numbers and guides.** A line number: the font of code at `FONT_UI_SMALLER` times the scale of the
text, `text_faint`, the line of the caret `text_muted`, right-aligned, 12 left of the column of the text (c). An
indentation guide: 1 wide in `border`, at the x of the middle of the mark of its item (c). The triangle of a
`<details>` line is the mark of a fold (`ChevronRight` closed, `ChevronDown` open) in
`text_faint`, and its line has `text_muted` (c).

**Whiteboard: drawing.** The tool group: one panel with the look of the controls, icon buttons of 32 in a
column, apart by 2, the panel 12 from the left edge of the view and in the middle of its height (c). Icons from the
Codicon set, each with its name and key as tooltip ("Select (V)", "Connect (L)", "Shape (S)", "Mind map (M)",
"Pen (P)", "Highlighter (H)", "Eraser (E)"; the last three only when drawings have a folder); the
active button has `surface_hover` behind it and its icon in `accent_text` (c). The panel of pen and highlighter
stands right of the group, apart by 8, their tops in line: a column of seven colour circles
of 20 (as "Set color", the chosen one with a ring of 2 in `accent`), a line of 1 in `border`, then three width rows of
28 high with a round dot of the width (capped at 20) in `text` (c). A stroke is drawn with round caps and joins in its
colour; the highlighter's opacity is 0.35 (c). The eraser pointer: a circle of 16 across, border 1 in `text_muted`,
no fill (c).

**Whiteboard: ports and links.** A port is a circle of 10 view pixels in the middle of a side, fill `accent`; the
four ports show on the one selected card and on the card under the pointer, and a press counts up to 12 view pixels
from the middle. The port under the pointer is 14. A card with a side of less than 48 view pixels shows none. The
card a link would end at has an outline of 2 in `accent`, 3 view pixels outside its edge. With the tool "Connect" the
pointer is a cross. The panel "Line" of the bar (`Link`): the rows "Solid", "Dotted", "Short dashes", "Long dashes", a
line of 1 in `border`, "Curved", "Straight", "Square"; `Check` at what all selected links have. Dots: 0 long and 6
apart with round caps, else as near as gpui allows; short dashes 6 and 6; long dashes 14 and 8, all in view pixels (c).

**Whiteboard: shapes.** A shape has the border, the fill and the colours of a card, 2 wide at every zoom. Pill: the
radius is half the shorter side. Ellipse and diamond fill the rectangle of the card. Parallelogram: slanted to the
right by 20 % of the width, at most half of the height. Process: a card with a line at each side, 10 % of the width
in, at most 16. Document: the bottom is one wave, 10 % of the height, at most 16. Database: the top and the bottom are
arcs of 12 % of the height each, at most 20, and the arc of the top is drawn whole. The text of a shape stands in the
middle, in both directions, inside the area where it cannot cross the outline: a diamond the middle half of width and
height, an ellipse 70 % of both, a pill
shorter than twice its height too, the others the card without the parts named here. The panel of shapes: eight rows of
28, 150 wide, each with the shape as an outline of 20 by 14 in `text_muted` and its name; the chosen one has `Check`.
While a shape is drawn: its outline, 2 in `accent` (c).

**Whiteboard: mind maps.** The root is a pill with its fill in the colour at 20 % alpha instead of 7,
`text_muted` when it has none. The branches of
the root take the preset colours 1 to 6 in turn, and every card and link below a branch has its colour. A link of a
branch has no arrowhead. The marks: circles of 18 view pixels at the outer side of a card, their middle 20 from it,
border 1 and the sign in the colour of the card, fill `background`. "+" on the one selected card adds a card under it;
"−" on a card under the pointer with cards below it folds them (when both would stand at one place, the "−" stands
nearer to the card and the "+" 22 further out); a folded card always shows the count of its hidden cards instead. A card less than 24 view
pixels high shows none (c).

**Whiteboard: the menus of the host.** The menu of a board is the menu of a node of the graph (`menu_surface`,
`menu_item`), 200 wide (c), with the line between parts that "Menus of a file" gives. The check mark of a
direction is `Check` at 14 in `accent`, at the right of its row (c). The picker of a board is the panel of the
command palette, unchanged.

**Web viewer: the stand-in of a page.** Shown while the native web view is hidden or missing. Fill `background`.
In the middle, one below the other with a gap of 6 (c), each in one line, cut with an ellipsis, at most 480 wide
(c): the title of the page in `text` at `FONT_UI_MEDIUM`, the address in `text_muted` at `FONT_UI_SMALL`, and,
only when there is no native web view, the reason in `text_faint` at `FONT_UI_SMALL`. While something of the
app lies over the page, a picture of the page stands there instead, on macOS (o).

**Web viewer: the header.** The view header of a web tab (36 high, `background`). Left: back (`ArrowLeft`),
forward (`ArrowRight`), reload (`Refresh`), each an icon button. Then the address field: it fills the rest, 26
high, `RADIUS_S`, fill `control`, a border of 1 in `border` and, with the focus, in `accent`, padding 8 at the
left and right (c). Its text and its placeholder "Enter an address" are those of the single-line field of the
app, as in the search panel. At the right end: open in the browser (`LinkExternal`). Gaps of 4 between the parts, 8 to the edges (c).
While the page loads, a line of 2 in `accent` stands at the bottom edge of the header over its full width (c).
Back and forward have no faint state: the web view does not tell whether it can go.

**Base: the toolbar.** Below the view header of a base tab, 36 high, `background`, a line of 1 in `border` at its
bottom. Left, 8 from the edge: the view switch, a plain button with the icon of the layout (`Table` table,
`Layout` cards, `ListUnordered` list, `SplitHorizontal` kanban), the name of the view in `text` at
`FONT_UI_SMALL` and `ChevronDown` (c). At the right, as icon buttons with tooltips, 4 apart, 8 from the edge:
results (`Ellipsis`), sort (`SortPrecedence`), group (`GroupByRefType`), filter (`Filter`), properties
(`ListFlat`), search (`Search`), and "New" as a plain button with `Add` (c). A button whose setting is in use (a
sort, a group, a filter of the view or of the base, a search text) has its icon in `accent_text` (c). Search: a
press puts a text field of 200 wide in the place of the button, the look of the address field of the web viewer;
Escape with an empty field closes it. Each menu of the toolbar is a menu as "Menu" gives it, 260 wide (c), below
its button.

**Base: a value.** Text `FONT_UI_SMALL` in `text`, one line, cut with an ellipsis. A checkbox: the box of a task.
A chip of a list or a tag: the chip of the properties (`control`, `RADIUS_S`, padding 1 and 6), 4 apart. A link,
a file and a URL: `accent_text`, underlined under the mouse. An error: `error`, its message also as the tooltip.
An icon: 16 in `text_muted`. A picture in a cell: fit into the cell with 2 around it.

**Base: table.** The header row: 30 high, `surface`, the names `FONT_UI_SMALL` in `text_muted`, padding 8; a line
of 1 in `border` under it and between the columns. The 5 at the right edge of a header cell are the handle of
its width (`accent` under the mouse and while dragged); a column is 180 wide without a set width and at least 60
(c). A row: 30 high for `short` and without a setting, 44 `medium`, 72 `tall`, 120 `extra-tall` (c); a line of 1
in `border` under it; `surface_hover` under the mouse; cells with padding 8. The selected cell: a border of 2 in
`accent` inside it; a range: `selection` as its fill. The text field of a cell fills the cell, no border of its
own. A group: a row of 32, `background`, the value of the group in `text` at `FONT_UI_SMALL` in bold, then the
number of its rows in `text_faint`; its summaries stand in their columns in `text_muted`. The summary bar: 30
high at the bottom, `surface`, a line of 1 in `border` above it; in a column with a summary its name in
`text_faint` at `FONT_UI_SMALLER` and its value in `text_muted`. No rows: "No files match" in `text_faint` in the
middle (c).

**Base: cards.** 16 around the grid, 12 between cards. A card: `surface`, a border of 1 in `border`,
`RADIUS_M`; under the mouse the border is `accent` (c). The cover fills the top of the card, its corners follow
the card; without a picture and without a colour there is no cover. Below it, padding 10: the title in `text` at
`FONT_UI_SMALL` in bold, up to two lines; then each further property as its value, with its name before it in
`text_faint` at `FONT_UI_SMALLER`, 4 apart (c).

**Base: list.** Padding 16 at the left and right, 8 at the top. A line is 28 high. The marker (a bullet or the
number with a dot) in `text_faint`, 20 wide; the first property in the look of its value; the others in
`text_muted` after the separator. Indented properties: lines of 24 high, 24 further in, the name in
`text_faint`, a colon, the value (c).

**Base: kanban.** 16 around the board, columns 12 apart, the board scrolls sideways. A column: its head 32 high
with the value of the group in `text` at `FONT_UI_SMALL` in bold, the number of its cards in `text_faint`, and at
its right end `Add` as an icon button; below it the cards, 8 apart, a column scrolls by itself; at its foot "New"
with `Add` as a plain button in `text_muted`. A dragged card follows the mouse at 80 % opacity; the column under
it has the fill `surface_hover` and a line of 2 in `accent` where the card would land (c). A dragged head: the
same line between two columns.

**Kanban.** The board of a Kanban note takes the look of "Base: kanban" with these changes. A lane is 272 wide
(the setting `lane-width`), `surface`, `RADIUS_M`, padding 8 (c). Its head: the title in `text` at `FONT_UI_SMALL`
in bold, the count in `text_faint` (in `error` when the WIP limit is passed), a collapse chevron at the left,
`Ellipsis` for the menu at the right. A collapsed lane is 40 wide with its title turned 90° (c). A complete lane
has `Check` before its title in `text_faint`. A card: `background`, a border of 1 in `border`, `RADIUS_S`, padding
8; under the mouse the border is `accent` (c); its Markdown in the reading look of the editor at
`FONT_UI_SMALL`; its tags as chips below when they are moved to the footer; dates in `text_muted` with `Calendar`
16, coloured by the date colour rules; `Ellipsis` at the top right under the mouse. The form of a new card or lane:
the card look with the editor in `Mode::LivePreview` and a border of 1 in `accent`. The header actions (S21) are
icon buttons in the view header: `Add` add list, `Archive` archive completed, `File` open as Markdown, `Settings`
board settings, `Search` search, and the layout switch with `SplitHorizontal` board, `ListUnordered` list, `Table`
table. The list layout: lanes one below the other, full width with `full-list-lane-width`, else 272 (c). The table:
"Base: table". The board settings dialog: the modal of the settings page, 640 wide (c), each row with
"Inherit" as a plain button at its right when the board sets the key.

**Tasks.** A task row (results of a `tasks` fence, the quick search, the task note list): 28 high (c), the box of
a task (16, as in the editor; a custom status shows its character in `text_muted` inside the box), the description
in `text` at `FONT_UI_SMALL`, then its fields in `text_muted` at `FONT_UI_SMALLER`: priority as its emoji, dates as
`Calendar` 14 and the date, recurrence as `Refresh` 14; an overdue due date in `error`, today in `warning`. Under
the mouse `surface_hover` and at the right end the edit (`Edit`) and postpone (`ArrowRight`) icon buttons. A group
head: as "Base: table" groups. Columns of results and the task note Kanban: "Base: kanban", a column 280 wide until the user sets another width (c).
The two dialogs: the modal of the settings page, 560 wide (c), fields one below the other with their labels in
`text_muted` at `FONT_UI_SMALL` at the left, 120 wide (c). The calendar: a grid of `border` lines of 1; the day
number in `text_muted` at `FONT_UI_SMALLER`, today in `accent_text`; an event a block of `RADIUS_S` with fill
`accent` at 20 % and text in `text`; a pattern occurrence the same with a dashed border and 70 % opacity; the hour
rows 48 high (c); the line of now 2 in `error`.

**PDF.** The reader fills its tab with `background`. The toolbar: 36 high, a line of 1 in `border` at its bottom;
left, 8 from the edge: sidebar (`LayoutSidebarLeft`), back (`ArrowLeft`), forward (`ArrowRight`); in the middle the
page field (48 wide, the look of the address field of the web viewer) with "of N" in `text_muted` at
`FONT_UI_SMALL`; right: zoom out (`Remove`), the zoom in percent in `text_muted`, zoom in (`Add`), display options
(`Settings`), search (`Search`); icon buttons 4 apart (c). The sidebar: 200 wide (c), `surface`, a line of 1 in
`border` at its right; at its top two plain buttons "Thumbnails" and "Outline", the chosen one in `text`, the other
in `text_muted`. A thumbnail: 120 wide (c), the page number under it in `text_faint` at `FONT_UI_SMALLER`, the
current page with a border of 2 in `accent`. Outline: rows of 26 (c) indented 16 per level, the current item in
`accent_text`. The pages: 12 apart (the layout's gap) on `background`, each with a shadow of `shadow` and no border;
selection in `selection`; find matches in `highlight`, the current match in `accent` at 40 %; a highlight of a note
in its colour at 35 % (c); a link under the mouse is underlined in `accent`. The find bar: 36 high under the
toolbar, the field 240 wide, the count in `text_muted`, the option toggles as icon buttons with their state in
`accent_text`. An error: in the middle, the message in `text` and "Open in default app" as a plain button. An
embed: no toolbar until the mouse is over it, then the toolbar over the top edge at `surface` 90 %; no sidebar.

**About.** A modal over `scrim`, in the middle of the window: a panel 360 wide (c), `surface`, a border of 1 in
`border`, `RADIUS_L`, padding 24. One below the other, each centred: the app icon, 96 × 96 as in the vault
picker; 16 below it "Olivine" in `text` at `FONT_TEXT` in bold; 4 below "Version 0.1.0" (the real version) in
`text_muted` at `FONT_UI_SMALL`; 12 below "A local-first knowledge base. Your notes stay plain Markdown files."
in `text_muted` at `FONT_UI_SMALL`, wrapped, centred; 20 below two buttons side by side, 8 apart: "Copy version"
and "Close", the look of the buttons of the dialog that deletes a file (c).

**The question of an agent** (c). The modal of the quick switcher with the same sizes, without a field, drawn above
every other modal. At the top, padding 16: "Agent", the name of the profile and "asks for permission" in `text`,
semibold, `FONT_UI_MEDIUM`; 4 below, "Client: " and the name the program gave in `text_faint`, `FONT_UI_SMALLER`,
one line, cut with "…" (not drawn for an empty name); 12 below, the summary of the method in `text`,
`FONT_UI_SMALL`; 4 below, the rule of the call (`files.delete(Projects/plan.md)`) in `text_muted`, `FONT_UI_SMALL`,
wrapped and whole; one higher than 160 scrolls. Below a border of 1 the three rows, as the results of the quick
switcher: "Deny", "Allow once", "Always allow"; behind "Always allow" in `text_faint`: "adds this rule to the
profile". "Deny" is the row it starts on. For the first 500 ms the rows are `text_faint`, have no mark and take
no input. The foot line: "↑↓ to move", "↵ to choose", "esc to deny", and at its
right the number of questions that wait behind this one ("2 more"), when there is one.

**Settings, the row "Accent colour".** Nine round swatches of 20, 6 apart, in one line. The first is the accent of
the theme ("Default"), the others the eight hues of the palette in the order of `Hue::ALL`, each in the colour
`with_accent` gives as `accent`. The swatch in use has a ring: 2 wide, colour `text`, 2 away from the swatch. A
tooltip names the swatch: "Default", "Red", "Orange", "Yellow", "Green", "Cyan", "Blue", "Purple", "Pink".

## Agent window

As a panel (at the side, 440 wide when it is first opened) or as a tab (the messages and the input in a column of 760
in the middle). All (c).

- **Head**, 40 high, a border of 1 below: `Robot` in `accent_text` (the icon of the agent window everywhere), the title semibold with `ChevronDown` (the open
  conversations), at the right `History`, `Add` (new conversation), `Ellipsis` (open in a tab, close conversation).
- **Messages**, 14 apart, padding 16 and 14; they start at the top, in the panel and in a tab. New
  text keeps the end in view, unless the user scrolled up.
  - The user's message: at the right, 84 % wide at most, `control`, `RADIUS_L`, padding 9 and 13, 14 px.
  - One card per turn of the agent: a border of 1 in `border`, `RADIUS_L`, `background`.
    - Its first row, `text_muted`, padding 9 and 13: the summary ("Read 4 notes, ran 1 search"), at the right the time and
      `ChevronRight`; a click shows the steps, each with its icon of 13. While the turn runs the steps are shown, the
      running one in `text`; one that waits for the user has "waits for you" in `text_faint`.
    - A step that has an output or a command longer than its row has a chevron: a click shows the whole command and the
      output, monospace 12 on `surface`, 240 high at most, scrolls, the end in view.
    - The answer, 14 px, padding 4, 13 and 12.
    - **While the turn runs, the last line of the card, below the answer**: three dots of 5 in `accent` that swell one after the
      other, then what happens now in `text_muted`: "Waiting for Claude Code", "Thinking", "Writing", "Working", "Running
      `cargo test`", "Editing Soundings", "Summarizing the conversation", "Retry 2 of 5" with its reason in `warning`,
      "Waiting for you"; at the right the time. After 20 s without a sign: "No answer for 45 s" and a button "Stop". The
      line goes with the end of the turn. Nothing says what happens now above the answer.
    - Sentences of the program: one row each with `Info` in `text_muted`.
    - After changes, over a border of 1: `SourceControl`, "2 changed notes", at the right the counts, a button "Undo" and
      a chevron that shows the diff. After Undo the button is gone and the row says "Undone".
    - A turn that failed has its sentence in `error`; a stopped one the word "Stopped" in `text_faint`.
- **Diff**: monospace 12, the path above it in `text_muted`; an added line on `Hue::Green` at 13 %, a removed one on
  `Hue::Red` at 13 %, with "+" and "−" in front; three lines around a change, "… 12 lines" in `text_faint` for the rest.
- **Approval bar**, over the input, the frame of a card, 8 above it: `Lock`, what is asked ("Edit **Soundings** +3 −1", "Run
  `git status`" on one line), at the right "View" (shows the diff or the whole command in the bar, 320 high at
  most, scrolls; a command of several lines shows its first line and "+3 lines" in `warning`), "Deny" (`control`), "Allow" (`accent`, `on_accent`, semibold). A file outside the vault shows its whole path.
  Several requests: the first one, and "1 of 3" in `text_faint`. A question shows its text, its options as rows to
  choose, a field for another answer, and "Send".
- **Input**, the frame of a card, padding 10 and 12: the chips (22 high, `control`, `RADIUS_S`, 12 px, a cross on hover);
  the text, 14 px, 8 lines at most, then it scrolls; the placeholder "Message Claude Code…", while a turn runs "Add to the
  queue…"; the last row, 12 px: agent (a menu before the first message when more than one is on, after it only the name), model, rights ("Ask first", "Edit
  freely", "Auto"; the menu says below each name in 11 px `text_faint` what it means) as menus, at the right how full the context is ("38%", `text_faint`), and the button of 28, `accent`: `ArrowUp`,
  while a turn runs a filled square of 10 (stop). **The button is in view at every width.** When the row gets too narrow,
  the names shorten with "…", then each menu is only its icon (agent `Robot`, model `Chip`, rights `Lock`) with its name as
  a tooltip, then the percentage goes. Enter sends, Shift+Enter is a new line, Escape stops a running turn.
- Waiting messages stand between the approval bar and the input as rows of 26 in `text_muted`: `ArrowUp` ("Send now",
  into the running turn; not for a message with pictures) and a cross. What went into the running turn stands as a
  bubble under the message of the turn. When the program takes none: "Claude Code takes it after this turn".
- **Thinking level**: a section "Thinking" in the model menu, under the models; the model button shows the chosen level
  behind the name in `text_faint`, which goes first when the row gets narrow.
- **Commands**: while the input is "/" and a word, a list over the input: name in `text`, description in `text_muted`,
  rows of 26, 320 high at most. Up and Down choose, Tab and Enter take, Escape closes it.
- **Pictures**, pasted or dropped: a chip with `FileMedia`; after sending under the message.
- `Ellipsis` has "Summarize conversation" between two turns: a card without a message, "Conversation summarized".
- Nothing yet: in the middle "Ask about your vault" in `text_muted`.

## Widgets

The icon of a widget everywhere is `Extensions`. All (c).

- **Tab.** Under the view header a bar, 36 high, `background`, a line of 1 in `border` below, padding 8. Left: `ChevronLeft`,
  "Version 3" in `text_muted` at `FONT_UI_SMALL`, `ChevronRight` (a step that is not possible is faint); for an older version
  "Restore" and "Newest" as text buttons in `accent_text`. With one version there are no arrows and no number. Right: the errors as
  `Error` and "2 errors" in `error`, "Change" with `Robot`, `Ellipsis`. Under 420 wide the buttons have only their icons.
  The widget fills the rest.
- **The list of errors** hangs under its button, 360 wide, 240 high at most, `surface`, `RADIUS_M`, a border of 1: one row per error,
  monospace 12, whole; below, after a line, "Ask the agent to fix it".
- **In a note.** The frame of a card: a border of 1 in `border`, `RADIUS_M`. Its bar, 28 high, `surface`: the icon of 14 in `text_muted`,
  the name in `text` at `FONT_UI_SMALL`, then the name of its state in `text_muted`. Below it the widget.
- **Panel.** The head and the filter field as in the panel "Bookmarks", at the right of the head `Add` ("New widget"). A row, 28 high:
  the icon, the name, at the right its folder in `text_faint` when it is not `Widgets`; under the pointer instead `Note`
  ("Insert into note") and `Ellipsis`. A widget that is open in the active tab has the fill of a selected row.
- **The empty panel**: the icon at 32 in `text_faint`, "No widgets yet", in `text_muted` "An agent builds small tools for your vault: a habit
  tracker, a packing list, a chart of your notes.", and a button "New widget". Without an agent that is ready the sentence says "An
  agent makes the widgets. Install Claude Code, Codex or notagent-lite and turn it on." and the button "Open settings".
- **Loading or no web view**: the stand-in of a page with the icon and the reason, no address.
- **The question for the internet**, a row under the bar of a tab or of a widget in a note, 36 high, `surface`, a line of 1 in
  `border` below, padding 8: `Globe` in `accent_text`, "Bitcoin wants to use the internet (api.coinbase.com)" in `text` at
  `FONT_UI_SMALL`, cut with an ellipsis; at the right "Don't allow" as a text button in `text_muted` and "Allow" as a button in
  `accent`, both 24 high and in view at every width. The widget is pushed down, nothing lies over it. (c)
- **The warning for the background** has the look of the question for the internet, with `Warning` in `warning` in place of `Globe`.
- **A widget that runs in the background** has in the panel "Widgets", at the right of its name, `CircleSmallFilled` of 10 in `accent_text` with the tooltip "Runs
  in the background". (c)
- **The bell** in the window header: `Bell` as every button there, `text_muted`, `text` under the pointer, `accent_text` while its list is open. The number: a
  round mark at the upper right corner of the icon, 14 high and at least 14 wide, `accent`, `on_accent`, 9 px, weight 600. It does not dim with the header while another window is active. (c)
- **The list of alerts** hangs under the bell, its right edge at that of the bell, 360 wide, 480 high at most, then it scrolls; `surface`, `RADIUS_M`, a border of 1, a
  shadow. Its head, 32 high: "Alerts" in `text` at `FONT_UI_SMALL`, weight 600, at the right "Clear all" as a text button in `text_muted`, a line below. A row,
  padding 8 and 10: `Extensions` of 14 in `text_muted` (`accent_text` while new), the title in `text`, at the right the time in `text_faint` ("now",
  "5 min", "14:20", "Dec 24"), below it the whole text in `text_muted`, and the name of the widget in `text_faint` at `FONT_UI_SMALLER`. `surface_hover` under
  the pointer, there with `Close` in place of the time. Empty: "No alerts" in `text_faint`, centered, 80 high. (c)

## Pictures in the agent window

All (c). A picture has `RADIUS_S` and a border of 1 in `border`, never cut in the message, always whole.

- **In the input and in the queue**: 56 high, at most 100 wide, cut to fill; the cross in a round mark of 16, `surface` with a border, at its upper right corner under the pointer.
- **In a message**: under the bubble, at the right, 160 high and 260 wide at most, side by side while they fit.
- **Under a step**: 120 high and 220 wide at most, at the left where the text of the step begins.
- **In an answer**: as the reading view draws it, not wider than the answer.
- **Large**: over the whole agent window, `background` at 90 %, the picture in the middle with 24 around it, its name below in `text_muted`, `Close` at the upper right.
- **While files are over the window**: a line of 2 in `accent` around the input card and "Drop to attach" in its place of the placeholder.
- The button `Add` of the input stands at the left of the send button, `text_muted`, tooltip "Attach pictures or files". When the row gets too narrow it stays.
