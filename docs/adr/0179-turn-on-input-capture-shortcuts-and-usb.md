# 0179. Turn on InputCapture, GlobalShortcuts and Usb

Status: accepted

## Context

The backend implements these three portals and the packaged compositor and frontend
support them, but the descriptor left them out until someone had tried real
applications and devices ([ADR 0149](0149-distribution-principles-and-scope.md)).
GTK's backend does not provide them, so applications in a Canopa session had none.
Nobody could try them without editing portal files.

## Decision

All six sharing interfaces are one set. Every package that contains the compositor and
frontend builds advertises them all; there is no option to leave three out. The
documentation calls these three experimental.

## Consequences

Each of them asks before it does anything, so an application gains nothing without the
user's consent. Problems with real applications will now show up. A user turns one off
with `none` in the portal routing. Print stays opt-in.
