# 0185. Magnify the whole screen in the compositor

Status: accepted

## Context

Canopa had no screen magnifier. A Wayland client cannot provide one: it cannot draw
over the lock screen, and it would have to capture its own output. Niri has no zoom.
The usual designs are a lens that follows the pointer, a docked area, and a zoom of
the whole screen.

## Decision

The zoom lives in the Niri fork (`canopa/zoom`) and magnifies whole outputs, up to
ten times. The compositor renders an output into an offscreen buffer and draws that
enlarged, so everything on it is covered: panels, the cursor, the overview and the
lock screen.

The pointer is the fixed point of the enlargement. It appears where it would without
zoom, so pointer and tablet input needs no mapping, and moving the pointer to an edge
of the display reaches that edge. Touch positions are mapped to what is under the
finger. Every output has the same zoom and keeps its last pointer position.

Screenshots and screencasts are not magnified: they show other people the desktop at
its normal size.

There is no lens and no docked area. Each needs its own drawing path, and a lens
hides what is around it.

## Consequences

- Text is enlarged from the rendered image, so it gets softer at high levels. Text
  size in Accessibility stays the sharp option for reading.
- The zoom does not follow the keyboard focus or the text cursor. Niri does not know
  where these are inside a window.
- Someone who only has a touchscreen cannot move the magnified part.
- A magnified output does not use direct scanout or a hardware cursor.
- Settings stores the zoom to start with in `niri-input.kdl`. Shortcuts change it for
  the session only.
