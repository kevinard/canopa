# 0164. Run the companions on any Wayland compositor

Status: accepted; the Shell's Niri source is amended by [0165](0165-read-niri-through-a-wayland-extension.md)

## Context

Canopa ships its own Niri fork, and the Arch session always runs it. The
companion applications (Shell, Files, Notify, Wallpaper, Lock, Polkit, the
launcher) were written against that session: the Shell read workspaces and
windows only from Niri's IPC socket, and on any other compositor its workspace,
taskbar and focused-window modules stayed unavailable. The portable install
claimed to work with upstream Niri, but nothing tested it.

Settings is different. It edits the compositor's own configuration, display
layout, input and key bindings, and those pages only make sense against the
compositor Canopa ships.

## Decision

Settings and the Canopa session require the Canopa compositor. Settings runs
`CANOPA_NIRI_BIN` or `/usr/lib/canopa/niri` and no longer falls back to a
`niri` found on `PATH`.

Every other application works on any Wayland compositor that offers what it
draws with (layer-shell for bars, wallpaper and banners; session-lock for the
lock screen; ordinary windows for Files), and degrades where compositor
features are missing.

Where the companions need something from the compositor, they use a standard
Wayland protocol when one exists, and Niri IPC only for what no protocol covers.
The Shell reads Niri IPC when `NIRI_SOCKET` is set, since it carries everything
the standard protocols do plus layout and workspace membership. Otherwise it
reads `ext-workspace-v1` for workspaces and `wlr-foreign-toplevel-management-v1`
for windows, and focuses and closes windows and switches workspaces through
them. Compositor-specific IPC of other compositors (sway, Hyprland) is not used.

## Consequences

On a compositor without Niri IPC the Shell shows workspaces, the taskbar and the
focused window, focuses and closes windows and switches workspaces. It does not
know which workspace holds a window, so workspace hover cards list no windows,
and the minimap, window session restore, workspace templates, the workspace
menu (rename and move), the overview and typing in it are Niri-only. Log out
asks logind to end the session instead of asking Niri to quit.

Both Shell backends fill the same compositor state, so modules do not branch on
the compositor beyond the Niri-only features above. Niri IPC types remain the
shape of that state; the standard backend leaves Niri-only fields empty.

Window previews still come from the fork's `WindowPreview1` D-Bus interface.
Upstream Niri is adding window sources for `ext-image-copy-capture-v1`; when it
lands, previews move to that protocol.
