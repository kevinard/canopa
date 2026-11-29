# 0163. Keep clipboard history on disk on request

Status: accepted

## Context

Clipboard history lived in memory, so a Shell reload, crash or logout lost it.
That is the main reason to keep running cliphist beside Canopa. Since
[ADR 0162](0162-share-one-data-control-clipboard-worker.md) an entry holds one
copy in a few representations, including images and HTML whose bytes must come
back unchanged. Writing copies to disk keeps whatever was copied, including
secrets a password manager did not mark sensitive.

## Decision

Keeping history is a separate preference, `persist`, off by default and only
meaningful while recording. When it is on, the Shell mirrors history to
`$XDG_STATE_HOME/canopa/shell/clipboard-history/`, an owner-only folder:

- `index.json` lists entries newest first, each with its kind and the MIME types
  of its parts;
- each part is a file named `ID-PART` with the exact bytes, written through the
  private-state helpers (owner-only, atomic, durable).

Entries never change once captured, so one writer thread writes each part once
per session, then only replaces the index and deletes files it no longer names.
Entry IDs restart with each session, so parts from an earlier session are always
rewritten before they are named again. Only the newest history state is written
when updates queue up.

At startup, capture reads the store off the UI thread and merges it below
anything copied since, rebuilding entries through the same validation as fresh
copies. Nothing is written before that merge, so the Shell never overwrites the
store before reading it. Clear before the merge discards the stored history.
Images persist too, within the same entry and memory limits as history.

Removing an entry, Clear, and turning off `persist` or recording delete the
stored copies. A store found while `persist` is off at startup is deleted.

## Consequences

- History survives restarts and reboots for those who ask, with every kept format.
- The files are not encrypted. Owner-only permissions protect them from other
  accounts, not from software running as the user or from disk access. The
  launcher guide says so where the option is described.
- Starting the Shell with a stored history decodes its images, up to the memory
  budget, off the UI thread before capture begins.
- Sensitive offers never enter history, so they are never written either.
