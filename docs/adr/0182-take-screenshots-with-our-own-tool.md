# 0182. Take screenshots with our own tool

Status: accepted

## Context

Niri's screenshot screen selects a region and saves it. Drawing on a picture or
hiding part of it needed another application, and Canopa shipped none. The portal's
review dialog serves applications that ask for a picture and must stay about consent.

## Decision

Print opens `canopa-screenshot`, a program of its own.

- It uses layer-shell and the screen capture protocols that `canopa-capture`
  already speaks, so it works on other compositors too. Nothing is added to the
  Niri fork.
- One set of functions paints the drawings on the screen and into the file.
- It runs for one picture. A child process serves the clipboard after the tool has
  closed.
- Saving also copies. Copying does not save.
- Ctrl+Print and Alt+Print keep Niri's immediate screenshots.

## Consequences

- The tool starts with every use. Everything it shows was captured before its first
  surface, so the start time costs no accuracy.
- Pixelating averages large blocks of the captured pixels. It is not a safe way to
  hide short text, and the guide says so.
- A window cannot be picked: no protocol offers the frame of another
  application's window together with its position.

Rejected: extending Niri's screenshot screen, which would grow the fork and work in
one compositor only; bundling an existing tool such as Satty, which brings GTK and
a second design; and drawing in the portal's dialog.
