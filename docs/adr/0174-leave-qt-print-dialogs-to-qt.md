# 0174. Leave Qt's own print dialog to Qt

Status: accepted

## Context

GTK applications reach the Print portal through their toolkit. A Qt application
that uses `QPrintDialog` shows Qt's dialog and prints through CUPS directly.

Qt offers no place to change that from outside. `QPlatformTheme::DialogType` lists
only the file, color, font and message dialogs (checked in Qt 6.12.1), so a
platform theme cannot supply a print dialog, and `QPrintDialog` on Unix always
builds its own widget. The options were:

- **Fork Qt.** A second copy of a large library, rebuilt for every Qt release and
  tied to the distribution's binary interface.
- **A print-support plugin.** It can add printers but cannot replace the dialog.
- **Contribute the hook to Qt.** It needs a new platform interface and Qt's
  agreement, and would reach applications only with a later Qt.

## Decision

Canopa does not pursue this. Qt applications keep Qt's dialog. Qt applications that
call the Print portal themselves get Canopa's.

## Consequences

- Printing from most Qt applications works, but does not look like the rest of the
  desktop and does not follow the Lockdown printing switch.
- If Qt adds a print dialog to its platform interface, this can be reopened.
