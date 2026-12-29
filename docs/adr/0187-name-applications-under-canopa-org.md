# 0187. Name applications under canopa.org

Status: accepted

## Context

Launchers, windows, D-Bus services and portals already use names that start with
`org.canopa.`. AppStream metainfo makes the application IDs public: software centers
attach reviews, permissions and updates to them, so they cannot change later. Such a
name should come from a domain that its owner controls.

## Decision

The project owns `canopa.org`, and `org.canopa.` stays the prefix of every
application ID, D-Bus name and polkit action. A published application ID is never
renamed or reused.

Files and Settings ship metainfo under their launcher's ID. Screenshot has a launcher
but no metainfo: it is a tool of the desktop, not something to look for in a store.

## Consequences

The domain has to stay registered for as long as the names are in use. An application
that is renamed keeps its ID, and only its visible name changes.
