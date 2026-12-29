# 0184. Window choices on their own page

Status: accepted

## Context

Widths for single applications needed `window-rule` blocks written by hand. A list
of applications is too long for the Window layout section of Personalization, where
Shell ADR 0027 had put the layout so that no page would be renumbered.

## Decision

- A **Windows** page holds the window layout and the applications whose windows open
  in their own way. It sits after Default applications, so Ctrl+1 to Ctrl+9 and the
  public page ids stay as they were.
- Each application is one `window-rule` in a marked block of `niri.kdl`, matched by
  its desktop file ID and its `StartupWMClass`, whole and ignoring case.
- The page applies each choice at once: Settings writes the file, `niri validate`
  accepts it, and Niri reloads it.
- A rule edited by hand stops being Settings' own. It stays in the file, works as
  before, and is no longer listed.
- Rules for floating, maximized and width are offered. Anything else belongs in
  `niri-custom.kdl`.

## Consequences

- An application whose windows report neither its desktop file ID nor its
  `StartupWMClass` does not follow its rule.
- Windows that are already open keep their size, because Niri reads these rules when
  a window opens.

Rejected: a file of its own for the rules, because every existing session would need
a new `include` line in `niri.kdl`.
