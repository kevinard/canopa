# 0183. Choose icon and cursor themes in their owners' files

Status: accepted

## Context

Settings had no way to choose fonts, an icon theme or a cursor theme. Canopa reads the
icon theme from GTK's `settings.ini` and Niri draws the cursor from its own
configuration; both reach GTK applications through one derivation
([0170](0170-follow-canopa-appearance-in-gtk-applications.md)). Settings could add its
own keys to `config.kdl`, or write the files that already decide.

## Decision

- **Icons**: Settings writes `gtk-icon-theme-name` to `settings.ini` of GTK 3 and GTK 4,
  changing that line only. Both are read before either is written, so a file managed by
  a dotfile tool refuses the change as a whole.
- **Cursor**: `niri-input.kdl`, next to the size. The cursor the compositor draws wins
  over `gtk-cursor-theme-name` for GTK applications, as its size already did.
- **Fonts** belong to `appearance { typography … }`, which gains `monospace`. Settings
  writes a family only when it was changed there, so a theme file's fonts are not
  pinned. `canopa_ui::font` also makes Iced's generic fixed-width font the chosen one,
  so views keep using `Font::MONOSPACE`.
- The lock screen's font is written only when it differs from the interface's.

## Consequences

- No second source of truth: a theme chosen in another tool shows as chosen here.
- Icon and cursor themes apply at once while the page's other choices wait for Save.
- Icon themes that hide themselves are not offered, except Adwaita and the one in use.
- Outside the Canopa session the icon theme can be chosen and the cursor cannot.
- Running Iced windows keep their default font: Settings shows a new interface font the
  next time it opens. Files, Notify and the Shell name the font in each view and follow.
