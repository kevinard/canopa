# 0191. Run idle locking and suspend as a Canopa session service

Status: accepted

## Context

Idle locking, turning the displays off and suspend came from Stasis, a separate
daemon that `canopa-idle` supervised. Stasis polls several times a second to detect
idleness, games and media, most of which Canopa's policy turned off. Canopa also kept
a supervisor process, a second configuration file in another language, an editor
for the numbers in it, and a stream of its state for the Shell. The package was
optional, so a desktop without it never locked by itself.

The compositor already knows when the computer was last used and which windows
inhibit idleness, and reports both through ext-idle-notify.

## Decision

`canopa-idle` is the idle service.

- The delays are the `idle` block of `config.kdl`, for AC power and for battery:
  `lock`, then `displays-off`, then `suspend`. The order is fixed. Settings writes
  the block; the service only reads it.
- The compositor runs the timers. The service sleeps until one is due or something
  it follows changes.
- While the session is unlocked only `lock` is waited for. While it is locked, by
  whichever means, only the other two are. A pause or a logind `idle` block removes
  all of them; a logind `sleep` block removes only suspend.
- The displays are switched through wlr-output-power-management, or through Niri's
  IPC, because Niri does not implement that protocol.
- Locking stays with the lock listener, which also owns the sleep inhibitor. The
  service refuses to start without it and ends with it, so nothing suspends an
  unlocked session.
- Settings and the commands use `org.canopa.Idle1` on the session bus. A pause is
  state, not configuration, and ends with the service.

Kept out on purpose: detection of games, gamepads and media players, profiles, and
commands for the person's own steps. Programs that need the screen inhibit idleness
through the desktop's standard interfaces.

## Consequences

Idle locking works after installation, without another package. An idle desktop has
no polling process for it.

There is no warning before the lock. A player that does not inhibit idleness no
longer has a detector to fall back on; Keep awake covers it. A compositor without
ext-idle-notify has no automatic idle actions.

Stasis can still run in place of `canopa-idle.service` for people who want its
policies; Canopa does not configure it.
