# The look of Olivin

How every part of the app looks: sizes, colours by their theme field, icons. Views are built against this file the
same way they are built against `docs/contracts.md`.

The look follows the default look of Obsidian. The values come from three sources, marked on each line:

- **(m)** measured in a screenshot of Obsidian (20 screenshots from obsidian.md and its public help and developer
  documentation; they are third-party material and are not in this repository);
- **(d)** a default from Obsidian's developer documentation, "CSS variables";
- **(c)** chosen for Olivin.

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

**Tabs.** In the header, after its left part. A tab is 32 high and sits on the bottom edge of the header (m), at most
200 wide (m, d), at least 80 (c), text `FONT_UI_SMALL`, 12 padding left, 8 right.
- The active tab: background `background`, text `text`, the two top corners `RADIUS_M` (m). The header has no bottom
  border, so the active tab runs into the document below it (m).
- Other tabs: no background, text `text_muted` (m); under the pointer `surface_hover` with `RADIUS_S` (c). Between two
  tabs that are both not active: a divider 1 wide, 16 high (m).
- A tab of a whiteboard or the graph has its icon (`Layout`, `RepoForked`) before the title; a note has none (m).
- Unsaved changes: a dot of 6 in `accent` after the title (c).
- The close icon (`Close`, 14) is shown on the active tab and on the tab under the pointer (m).
- After the last tab: an icon button `Add` that makes a new note (m).

**Ribbon.** 44 wide (m), `surface`, a border on its right. Icon buttons, 8 apart, a group at the top and a group at
the bottom (m). Top: quick switcher (`GoToFile`), graph (`RepoForked`), new whiteboard (`Layout`). Bottom: theme
(`ColorMode`), which goes System → Dark → Light → System and says the mode in its tooltip (c).

**View header.** Above the document, 36 high (m), `background`. Left: back (`ArrowLeft`) and forward (`ArrowRight`);
one that cannot go is `text_faint` (m). Centre: the path of the open file as "folder / folder / Name": folders
`text_muted`, the slashes `text_faint`, the name `text`, without the `.md` (m). The graph shows "Graph".

**Status box.** In the bottom right corner of the document, over it: `surface`, a border at its top and left, the
top left corner `RADIUS_M`, text `FONT_UI_SMALLER` in `text_muted`, padding 4 and 10, entries 12 apart (m). A note:
"N backlinks", "N words", "N characters" (m). A whiteboard: "N cards". The graph: "N nodes", "N links". A message
(a warning, "Moved … to the trash") stands before the entries, in `text`.

**Sidebar.** `surface`, a border on its right.
- Toolbar: 40 high, icon buttons in the centre, 4 apart (m): New note (`Edit`), New folder (`NewFolder`), New
  whiteboard (`Layout`), Graph (`RepoForked`), Collapse all (`CollapseAll`).
- File tree: a row is 26 high (d), text `text_muted`, 8 away from both edges of the sidebar, `RADIUS_S` (m). The row
  of the open file: `surface_hover` and `text` (m). A level is 16 further in (c), with a guide line of 1 in `border`
  down each open folder (m). A folder has `ChevronRight` or `ChevronDown` (14, `text_faint`) before its name; a file
  has no icon (m). A file that is not Markdown has its extension as a badge at the right end of the row: capitals,
  10, semibold, `badge` behind, `text_muted`, `RADIUS_S`, padding 1 and 4 (m).
- Foot: 40 high, a border on top; the vault name in `text`, semibold; at the right an icon button to close the vault
  (`ArrowSwap`) (m).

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
as two segments, and for the note the depth 1 to 3 as three segments: the chosen segment `accent` with `on_accent`,
the others `control` (c).

**Vault picker.** Two columns (m). Left, 280 wide, `surface`, a border on its right: the known vaults, each a row
with the folder name in `text` and its path below in `FONT_UI_SMALLER`, `text_faint`. Right, `background`, centred:
"Olivin" at 20, then a row "Open folder as vault" with one line of explanation in `text_muted` and a plain button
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

## Graph

- Background `background`. A note is `graph_node`, a missing note `graph_node_unresolved`, a tag `graph_node_tag`, an
  attachment or whiteboard `graph_node_attachment`. Links are `graph_edge`. Labels are `graph_text` (d).
- While a node is under the pointer: it and its neighbours are `graph_node_focused`, their links
  `graph_edge_highlight`, and every other node, link and label is drawn at 20 % alpha (m).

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
