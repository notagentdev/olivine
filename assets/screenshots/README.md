# Screenshots

The pictures the `README.md` of the repository shows.

| File | What it is |
|---|---|
| `hero-dark.png`, `hero-light.png` | The window with a note, the graph and the links panel, in the dark and in the light theme, on a card with a gradient. |
| `editor.png`, `graph.png`, `whiteboard.png`, `pdf.png`, `kanban.png`, `tasks.png`, `bases.png`, `terminal.png` | One view each, in the dark theme. |
| `widget.png` | A note with an embedded widget and the open list of alerts, in the dark theme. |
| `make_hero.sh` | Puts a window capture on the card: `make_hero.sh <capture.png> <out.png>`. Needs ImageMagick (`magick`). |

Every picture is a capture of the real window on macOS, 1600 × 1000, taken on 2026-12-13 from a development
build of the branch `settings`; `widget.png` on 2026-12-26 (1601 × 1000).
The vault in them is "Soundings", an example vault written for these pictures.
`make_hero.sh` does not scale or change a capture: it adds the shadow and the card behind it.

To renew a picture, capture the window again at the same size and run `make_hero.sh` for the two hero pictures.
