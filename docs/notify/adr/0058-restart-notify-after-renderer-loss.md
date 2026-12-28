# Restart Notify after the banner renderer stops

Status: accepted (2026-12-28). Amends ADR 0043, which required an explicit restart.

## Context

If the banner renderer stopped after startup, for example because the compositor
connection was lost, Notify kept receiving notifications but showed no banner until
someone restarted the service. The process never failed, so `Restart=on-failure` in
the systemd unit had no effect. ADR 0043 accepted this to keep live sender identities
and transient notifications.

Restarting only the renderer inside the process would keep them. It needs the
layer-shell runtime in the exwlshell fork to start a second time in one process, and
every live banner, timer and accessibility tree to move to the new renderer.

## Decision

When the renderer stops, Notify keeps receiving notifications and checks once a
second for a Wayland display that has an output. When it finds one, it shuts down as
it does on SIGTERM and exits with a failure status, so systemd starts a new daemon
with a new renderer.

Waiting for the display keeps notifications arriving during the loss, and does not
spend the unit's five starts a minute on a display that cannot draw yet. That limit
also ends a loop if the renderer fails at every start.

## Consequences

- Banners return without manual action. Notifications received earlier are not shown
  as banners again.
- History and unread state survive. Notifications that were live lose their sender
  actions, and transient ones disappear, as in any restart.
- A daemon started by hand, without a supervisor, exits instead of continuing
  without banners.
- `scripts/verify-notify-recovery.py` replaces the compositor under a private daemon.
