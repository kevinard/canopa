# Session-scoped D-Bus activation

Status: accepted (2026-12-27). Supersedes ADR 0008.

## Context

ADR 0008 started Notify only from its systemd unit and left D-Bus activation for
later. A notification sent before Notify owned `org.freedesktop.Notifications`, or
while it restarted, then failed. If another daemon such as dunst or mako was
installed, its own activation file started that daemon instead, and Notify could no
longer take the name.

Several packages may claim this name in `/usr/share/dbus-1/services/`, where the
order between them is undefined, and a file there applies to every desktop on the
machine.

## Decision

The package keeps the activation file in `/usr/share/canopa/dbus-1/services/`.
`canopa-session` links it into `$XDG_RUNTIME_DIR/dbus-1/services/`, which message
buses search first, before it starts the compositor, and removes the link before it
stops the session. The file names `canopa-notify.service`, so activation and the
session target start the same unit.

Notify requests the bus name last, when its interface answers. D-Bus holds the
notification that started it until then. It still checks at the start that no other
daemon owns the name, before it opens history.

A local installation copies the file to `~/.local/share/dbus-1/services/` if the
user wants activation.

## Consequences

- A notification sent during a restart arrives after Notify is ready. Until then its
  sender waits.
- Other desktops on the same machine never see the file.
- If another daemon takes the name while Notify starts, Notify exits after opening
  history, which has then marked the previous live notifications as stale.
