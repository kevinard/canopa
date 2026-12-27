# 0169. Recognise a finished Move return from its original name alone

Status: accepted

## Context

Undo of a same-filesystem Move renames the moved item back to its original name.
If Files died between that rename and the history commit, restart decided whether
the return had run by requiring the item at its original name *and* absent from the
name it left. When something linked the same item back at the moved name in between,
the second half failed: the finished Move became available to undo again, and a Move
that had replaced a file was not reduced to restoring that file.

Dropping the second half alone is wrong. An item can already be linked at its
original name before Undo starts, and then the rename never ran.

## Decision

The Undo intent records `return_provable`: whether the item was absent from its
original name when the intent was written, before any native call. When it was,
finding the item there on restart proves the return, whatever occupies the name it
left. That name is never read again to decide the outcome.

The fact travels in the intent Files already commits before the rename. A separate
"returning" phase, as saved destinations have, would add one synced transaction per
returned item, and a batch Undo returns hundreds.

Intents without the field, written by an earlier version, keep the old rule.

## Consequences

- A finished return is retired once. A Move that replaced a file keeps only its
  previous destination to restore, and asks if the name is occupied again.
- An item another program links at the original name between the intent and the
  rename counts as returned. Both names keep the item.
- On filesystems without `RENAME_NOREPLACE`, Files links and then unlinks. Death
  between the two also counts as returned and leaves the second name in place.
