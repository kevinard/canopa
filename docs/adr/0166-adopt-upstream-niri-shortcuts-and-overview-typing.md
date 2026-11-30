# 0166. Adopt upstream Niri for global shortcuts, overview typing and tile positions

Status: accepted

## Context

The compositor fork carried three topics that upstream Niri now covers:

- `org.canopa.Niri.GlobalShortcuts1`, a private lease service for the
  GlobalShortcuts portal (about 3,300 lines). Upstream implements GNOME Shell's
  `GrabAccelerators`/`UngrabAccelerators` on `org.gnome.Shell`, which
  xdg-desktop-portal-gnome uses for the same portal.
- `overview { emit-typed-text; }`, which broadcast text typed in the overview to
  every IPC client so the Shell could open its launcher. Upstream added the
  `focus-on-type-in-overview` layer rule: the first unbound key goes to a mapped
  layer surface with on-demand keyboard focus.
- `tile_pos_in_workspace_view` for scrolling tiles, which upstream now reports
  from the same settled view position, leaving out tiles entirely out of view.

Keeping private versions costs a port on every upstream rebase.

## Decision

The fork drops the three topics.

- The portal holds each session's shortcuts as accelerators on
  `org.gnome.Shell`, owned by the compositor process behind `NIRI_SOCKET`. A
  small task in the portal (`global_shortcuts/transport/gnome_shell.rs`) serves
  the existing lease protocol from those calls, so sessions, the editor and
  their tests are unchanged. A replacement grabs new or changed triggers before
  ungrabbing the old ones, and rolls back if Niri refuses one. Closing a session
  ungrabs its accelerators.
- Canopa's Niri defaults give `focus-on-type-in-overview` to the Shell's bar
  (`canopa-shell` namespace). A text key the bar receives while the overview is
  open opens Applications with it.
- The Shell minimap treats a column without a position as off screen once any
  column of its workspace has one.

## Consequences

- The shortcut editor no longer reports conflicts. Niri never checks
  accelerators against its own binds, and its binds win, so a portal shortcut on
  a key Niri binds is accepted but never fires. Only triggers Niri cannot parse
  are refused.
- Activation timestamps are Niri's 32-bit input time in milliseconds instead of
  64-bit monotonic time. The activation token Niri creates is not passed on.
- Portal shortcuts stay active in the overview and the window switcher, and are
  suspended only by lock, the screenshot UI and shortcut inhibition.
- Typed text no longer reaches every IPC client; only the focused bar sees keys.
- InputCapture keeps its per-keyboard sources, now owned by `InputCapture1`.
- `docs/fork-inventory.md` and `docs/vendor-maintenance.md` list the remaining
  topics; the closed fork PRs (#10, #14, #17) link to this decision.
