# 0172. Start portal helpers from a separate descriptor table

Status: accepted

## Context

The portal backend holds files that applications send it, such as a document to
print. `fork` copied them into every child, and the child closed the copies before
it ran the helper. Closing a file whose server is gone can block for good. The
helper then never started, the runtime thread that launched it stayed blocked, and
other requests could wait with it.

## Decision

One launcher thread starts every helper. It begins before the backend is on the
bus, gives itself its own descriptor table with `close_range` and
`CLOSE_RANGE_UNSHARE`, and lives as long as the process.

- The launcher copies the ends of the standard I/O pipes with `pidfd_getfd`.
- Descriptors that the helper inherits travel over a socket that only the child
  reads, just before exec. Each arrives under the number it has in the backend,
  because requests name descriptors by number.
- The launcher blocks every signal, and its children unblock them before exec. A
  handler on that thread writes to a descriptor its table does not have, so a stop
  or reload that landed there was lost.
- The backend closes an application's document on a thread of its own.

## Consequences

- A stalled file blocks only the worker that was asked to read it, and one thread
  in the backend.
- Tokio cannot start or watch these children, so `process::Child` replaces
  `tokio::process::Child`. It waits on a pidfd.
- New code in the backend must start processes through `DialogProcess`.
- The D-Bus library closes its own copy of a document when the request ends. That
  can still block one runtime thread.
- If exec itself fails after the child received a stalled file, its exit can block
  the launcher. This needs a missing executable at the same moment.

Rejected: `close_range` in the child, which closes the same files and can block the
same way, and a launcher process, whose children the backend could not wait for.
