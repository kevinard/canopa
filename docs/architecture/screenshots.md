# Screenshot tool

`canopa-screenshot` ([`crates/canopa-screenshot/src/`](../../crates/canopa-screenshot/src/))
is a program that runs for one picture. How to use it: [Screenshots](../screenshots.md).
Why it exists beside Niri's own: [ADR 0182](../adr/0182-take-screenshots-with-our-own-tool.md).

| Module | Role |
| --- | --- |
| `main` | One instance at a time (a lock file in `XDG_RUNTIME_DIR`), capture, then the two steps below |
| `edit` | The selection, the drawings and the pointer, without any toolkit |
| `draw` | Paints drawings through any Iced renderer |
| `board`, `ui` | The frozen screens, one layer surface per output, and the bar |
| `output` | The final picture, the file, the clipboard and notifications |

## One picture

1. [`canopa-capture`](foundations.md#output-capture) copies every output before any
   surface opens, so menus and tooltips are in the picture.
2. Each output gets an overlay surface that shows its copy at full resolution and
   takes the keyboard. Nothing on the live screen changes under the person.
3. `draw` paints on the screen with the session's renderer and, for the final
   picture, with `tiny-skia` at the output's own scale. Both run the same code, so
   what is kept is what was shown.
4. The overlays close before anything slow starts: encoding, writing and copying
   happen afterwards.

Drawings keep logical coordinates of their screen. Pixelating reads the captured
pixels, never the result of another drawing.

## The clipboard

A Wayland client serves its selection for as long as it holds it. The tool starts
itself again as `canopa-screenshot --serve`, passes the PNG on standard input and
exits when the child answers that the selection is set. The child ends when another
program copies something. It has its own process group, so the end of a terminal
does not end it.

## Limits

- One output cannot be selected together with another.
- The clipboard loses the picture if the serving process is stopped and no
  clipboard history kept it.
