# 0173. Keep Files and its transfers in one process

Status: accepted

## Context

One Files process owns the windows, the operation engine and the journal. If the
interface crashes, running transfers stop with it. Splitting the interface into a
child process would keep them running, but needs a protocol between the two:
bounded snapshots for every window, all commands, and reconnection.

## Decision

Files stays one process. A crash is handled by Recovery: the journal is reviewed on
the next start, and interrupted transfers can be continued, restored or removed.

The crash that raised the question, a surface configured after its window was
gone, is fixed in Canopa's winit fork.

## Consequences

- A crash of the interface still ends running transfers until the next start.
- There is one owner of the journal and no version skew between two processes.
- Crashes during transfers in daily use are the reason to look at this again.
  The operation engine already builds without Iced, so a split stays possible.
