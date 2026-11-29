# 0165. Read Niri through a Wayland extension

Status: accepted

## Context

[ADR 0164](0164-companions-on-any-wayland-compositor.md) has the Shell read
workspaces and windows from `ext-workspace-v1` and
`wlr-foreign-toplevel-management-v1` on other compositors, but from Niri's IPC
event stream on Niri, because the stream also carries what the protocols lack:
Niri's ids (which IPC actions name), which workspace holds a window, the
scrolling layout and the overview. Every Canopa session therefore took the IPC
path, and the protocol path, the one other compositors rely on, could break
without anyone noticing.

Merging the two sources on Niri would mean reconciling two streams that change at
different moments.

## Decision

The Shell reads compositor state only from Wayland protocols, on every
compositor. The Canopa compositor offers `canopa-niri-v1`, which attaches objects
to the standard handles:

- on a wlr toplevel handle: Niri's window id, its workspace, floating, urgent and
  scratchpad state, pinned side, column and tile, tile and window size, and tile
  position;
- on an ext-workspace handle: Niri's workspace id, whether it is focused, and its
  active window;
- on the global: whether the overview is open, text typed in the overview and
  workspace label clicks.

The extension arrives on the same connection as the handles it extends, so one
ordered stream describes the desktop. With it, the snapshot uses Niri's ids, so
actions without a protocol (spawn placement, workspace names and moves, the
overview) still go over Niri's socket. Focusing and closing windows and switching
workspace always go through the protocols.

The protocol XML and its bindings live in the fork's `canopa-niri-protocol`
crate, which the Shell takes from the same fork commit as `niri-ipc`. Window
parents use the standard `parent` event of the wlr protocol, which the fork now
sends.

Output sizes come from `xdg-output` instead of Niri's output list.

## Consequences

The protocol path runs in every Canopa session, so it is exercised daily, and
Niri-only features switch on when the compositor offers the extension rather
than when `NIRI_SOCKET` is set. Upstream Niri is now treated like any other
compositor: the minimap, workspace membership, window restore, templates, the
workspace menu and the overview are unavailable there.

The fork carries a protocol of its own, kept to what the Shell reads; changing it
means changing the XML, the compositor and the Shell together, pinned by one
commit. IPC remains for actions and for other companions (Notify, the portals)
that read Niri's event stream themselves.
