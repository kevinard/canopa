# 0167. Files copies bytes itself instead of through uucore

Status: accepted

## Context

Files copied file contents with `uucore::buf_copy::copy_with_progress`, a
function Canopa added to uucore 0.12.0 in the kevinard/coreutils fork. It
splices held descriptors through a pipe in 64 KiB windows, reports each window
for progress and cancellation, and falls back to bounded reads and writes.
uucore itself exposes only `copy_fast`, with no progress hook.

The fork was the only reason Canopa depended on uucore. The upstream helpers the
function used were about 30 lines (`pipes::splice`, `pipes::drain_pipe`,
`io::RawWriter`). uucore ships a breaking 0.x release every few weeks (0.13.0
followed with about 200 uucore commits in two months), and upstream keeps removing
`buf_copy` code that no utility uses, so the function was unlikely to be accepted.
Keeping it meant rebasing a fork for code Canopa wrote.

## Decision

Move the copy loop into `canopa-files` (`operations/copy_backend.rs`) on rustix's
`splice`, and drop uucore and the coreutils fork.

The behavior is unchanged: `progress(0)` before any I/O, one call per window of at
most 64 KiB, a pipe owned by each call so a failed write never leaves bytes for
another copy, and a read/write fallback when either end refuses splice. A window
that splice cannot finish writing is an error instead of a retry loop.

The fallback reads and writes through a buffer rather than `io::copy`, which
specializes file-to-file copies to `copy_file_range`. That call may offload or
reflink the copy, bypassing the write-behind sync and hole punching that follow
each window. Clones stay an explicit btrfs path
([ADR 0152](0152-files-btrfs-clones-and-subvolume-trash.md)).

## Consequences

Canopa no longer builds uucore, uucore_procs, os_display or wild, and has one
fork less to rebase. The byte mover is Canopa code with its own unit tests.
`uu_cp` and `uu_mv` remain rejected for the reasons in the Files architecture
page; nothing else in Canopa uses uutils. The `uutils_copy` test target keeps its
name and still checks the shared copy's metadata and link policy.
