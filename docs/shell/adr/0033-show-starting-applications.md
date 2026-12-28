# Show starting applications and report failed starts

Date: 2026-12-28
Status: accepted

After the session accepts a launch, nothing told the person that a slow
application was starting, and one that crashed on start failed silently. People
pressed Enter again. The Shell sees windows but not processes: Niri starts
applications detached, in scopes of their own, so that they outlive both.

## Decision

The Shell follows an application it launches from the launcher, the taskbar or a
menu for up to ten seconds.

- The taskbar shows it at once, at the end when it is not there yet, with an accent
  dash moving along a faint track in place of the running marker. The tooltip says
  "Starting X…". An application that already has a window keeps its usual marker.
- A new window of that application ends the wait. So does a new window that no
  desktop entry claims, and any new window for a `Terminal=true` entry, whose window
  belongs to the terminal.
- `canopa-shell --app-scope` stays for the same ten seconds instead of becoming the
  application. As a child subreaper it adopts what `gio launch` leaves behind, waits
  for it, and reports an early end over the Shell's control socket. An error or a
  signal is a failed start; status 0 with nothing left running, such as a second
  instance handing over to the first, only ends the wait.
- A failed start shows a notification with **Try again**. The launcher keeps showing
  launches that could not be handed over in its own panel.

## Alternatives

- Have Niri report how its children exit. This needs a change in the fork and leaves
  other compositors out.
- Watch the systemd scope. A scope has no exit status.

## Consequences

- One more process per launch for up to ten seconds. The application outlives it and
  is then adopted by the user manager, as before.
- D-Bus-activated applications are not the helper's children, so they are marked as
  starting but a crash is not reported. The same goes for files opened with an
  application, extensions and restored windows, which are not followed.
- `scripts/verify-launch-feedback.py` covers a slow, a clean and a crashing
  application in a private session.
