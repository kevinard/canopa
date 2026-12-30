# 0189. Draw password dialogs in software

Status: accepted

## Context

ADR 0150 gave every session surface the GPU renderer, with software as a fallback.
Starting a GPU device takes longer than everything else a password dialog does before
its first frame, and holds several times the dialog's own memory. pinentry pays this
for each prompt, and the polkit agent for each request, since it releases the device
between requests. A dialog is one small window that is still except for a caret, a
spinner and hover.

The wallpaper picker used the same presentation, which is made for one question and its
answer, not for a scrolling grid of pictures.

## Decision

Polkit and pinentry dialogs use the software renderer unless `ICED_BACKEND` names
another. The lock and login screens keep the GPU renderer: they animate whole displays.

The wallpaper picker is an ordinary Iced window built from `canopa-ui`, like Settings.
It enters no secrets and holds no display role, so it needs none of the session
presentation.

## Consequences

- Dialogs open sooner and use less memory, and a broken GPU driver cannot delay them.
- `canopa-session` depends on `canopa-ui` and Iced's window support for the picker. The
  locker is a separate binary and does not start them.
- Controls shared by Settings and the picker live in `canopa_ui::controls`.
