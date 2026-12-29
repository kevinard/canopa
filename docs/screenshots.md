# Screenshots

Press Print, choose **Screenshot** in the launcher, or run `canopa screenshot`. The
screens freeze: select a part, draw on it if you need to, then copy or save it.

Without a selection, you keep the whole screen that the bar is on. Move the pointer
to another screen to work there.

| Key | Action |
| --- | --- |
| R | Region: drag a rectangle; drag inside it to move it, or its edges to resize it |
| S | Select the whole screen |
| A, B, P, H | Arrow, rectangle, pen, highlighter |
| T | Text: click, type, then Enter |
| X | Pixelate a rectangle |
| C | Next color |
| Arrow keys | Move the pointer; with Shift, in larger steps |
| Space | Press or release the pointer, to select and draw without a mouse |
| Ctrl+Z | Undo the last drawing |
| Enter or Ctrl+C | Copy the picture and close |
| Ctrl+S | Save the picture, copy it and close |
| Escape | Close and keep nothing |

Saved pictures are PNG files in `Screenshots` in your pictures folder, named after
the date and time. An existing file is never replaced.

Pixelate hides faces and pictures. Large blocks can still give away short text such
as a password or a number: leave those out of the selection, or paint over them with
the pen.

## Shortcuts

Canopa binds Print to this tool. Ctrl+Print and Alt+Print stay with Niri: they
capture the focused screen or window at once, without a frozen screen. Change all
three in **Settings > Shortcuts**.

On another compositor, bind a key to `canopa-screenshot`. The compositor needs
layer-shell, and `ext-image-copy-capture` or `wlr-screencopy`.

## Limits

- It takes still pictures, without the pointer. It does not record video.
- Applications that ask for a screenshot get the [portal's dialog](portals.md#screenshot),
  not this tool.
