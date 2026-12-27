# 0170. Follow Canopa's appearance in GTK applications

Status: accepted

## Context

GTK 3 on Wayland takes its theme, icon theme, font and cursor from the
`org.gnome.desktop.interface` settings: sandboxed applications through the
Settings portal, others from GSettings (dconf). Canopa set neither, so GTK 3
applications stayed light with default icons and font, and changing the appearance
in Settings never reached them.

## Decision

`canopa_config::gtk` derives these settings from Canopa's own sources: the
`appearance` block, GTK's `settings.ini` and the compositor's cursor size. Two
publishers use that one derivation:

- the Settings portal backend serves them next to `org.freedesktop.appearance`;
- the Canopa session's observer (`canopa-settings watch-display-profiles`) writes
  them with `gsettings` when it starts and when one of the files changes.

The observer writes, not the Settings window: it also covers login, edits made
without Settings and the cursor size, and it cannot delay login. Outside the Canopa
session nothing is written.

A key without a Canopa source is left alone. A key that loses its source while the
session runs is reset to its default.

## Consequences

- In the Canopa session these keys belong to Canopa. Values set by hand with
  `gsettings` for the color scheme, GTK theme and font are replaced at login.
- Canopa still reads icon and cursor themes from `settings.ini`, never from dconf.
- Other desktops on the same account see the last values Canopa wrote.
- Packages without `canopa-display-profiles.service` only get the portal half.
