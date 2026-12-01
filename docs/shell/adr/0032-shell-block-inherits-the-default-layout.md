# A shell block inherits the default layout

Date: 2026-12-02
Status: accepted

A `shell` block used to replace the whole embedded layout. A block that only added
a launcher extension to the Applications menu lost the default bar, its modules and
the session menus, and fell back to one bar with no modules: an empty, almost
invisible strip that still passed `canopa config check`. Keeping one change meant
copying about 140 lines of defaults, which then stopped following new releases.

## Decision

The Shell parses its embedded defaults and fills in what a user `shell` block
leaves out (`Config::inherit`):

- Bars are a layout, so they are all or nothing: without a `bar`, the default bars
  stay; declaring any `bar` replaces them all.
- Modules and menus merge by name. A declaration replaces the default with the same
  name whole; undeclared defaults stay, so bars and actions that refer to them
  still resolve.
- Other sections already fall back to their defaults when omitted.

Settings follows the same rules: the Widgets page edits the default bars of a block
that declares none and writes them on the first edit, and the clock preference
starts a new `clock` declaration from the default one.

## Consequences

Small blocks stay small and keep following the shipped layout. A default module or
menu cannot be removed, only replaced or left unplaced; unplaced declarations cost
nothing. An empty `shell {}` is now the default layout instead of an empty bar.
