# 0178. Show who asks for a password instead of covering the screen

Status: accepted

## Context

Any program can draw a window that looks like Canopa's authorization dialog. The
dialog named the requester with text the requester wrote itself. Two stronger
answers were considered:

- a surface only the compositor can grant, with a dimmed backdrop over the whole
  screen;
- a secure attention key, which only the compositor delivers.

The lock screen had a related gap: any program of the user could answer it through
the accessibility bus.

## Decision

The dialog shows the program that asked: its name, the file it runs from, the
package that owns the file, and a warning when the file is outside the system's
program directories or cannot be read. The facts come from `/proc` and the package
manager, not from the request.

The dialog stays an ordinary window. It never covers the screen or blocks other
windows: a password manager is the program people need most while a password prompt
is open. There is no secure attention key: people who do not know to press it get
nothing from it.

The lock screen accepts accessibility actions only while Orca runs. Its tree stays
readable.

## Consequences

- A fake dialog is still possible. It can gain a password, but not make Canopa's own
  dialog call it an installed program.
- A program running as the user can still own Orca's bus name. The check removes the
  open path, not a determined attacker in the same session.
- For an interpreter the dialog says that it can run any script; it cannot vouch for
  the script.
- Screen readers other than Orca can read the lock screen but not press its buttons.
  Typing works with all of them.
- What an outside review should cover is written down in
  [Authentication review](../authentication-review.md).
