# Protect the names of sandboxed applications

Status: accepted (2026-12-29). Amends ADR 0002 and ADR 0029.

## Context

App Identity comes from the sender: its `desktop-entry` hint, else its application
name. It selects the user's rules, sound and lock-screen preferences, and any program
could use any name. Live notification IDs were shared by everyone, so any program could
also replace or close another's notification.

For programs outside a sandbox nothing better is possible at a reasonable price. They
run as the user, can change Notify's own files, and often send through helpers such as
`notify-send` whose process says nothing about the application.

## Decision

Notification rules are a convenience for programs outside a sandbox and a boundary for
Flatpak applications.

- The ID of an installed Flatpak application counts only when the sender runs in that
  application's sandbox. Notify reads the mark Flatpak puts there (`/.flatpak-info`),
  as the portal frontend does. Notifications from the Notification portal carry an ID
  the frontend already checked.
- Anyone else who uses such an ID gets a separate App Identity, `unverified:ID`, with
  its own group and rules and "(unverified)" after its name.
- A live notification of a Flatpak application can be replaced or closed only by that
  application. Others get `AccessDenied`.
- Every other name is taken as it is: a missing desktop entry falls back to the
  application name, scripts keep fixed replacement IDs, and unsandboxed programs may
  replace each other's notifications.
- Decision logs say whether the identity was verified.

## Consequences

Stored rules and history stay valid and need no migration: they keep the plain ID, which
now belongs to the application itself.

Not covered: Snap applications, Flatpak installations outside the system and user
defaults, and a program that forges a sandbox of its own to impersonate one. The portal
frontend has the last limit too.
