# 0171. Limit stuck print workers across restarts

Status: accepted

## Context

A print worker can hang in uninterruptible I/O, for example on a file whose
network server is gone. It then survives its kill and the end of the backend, and
it can hold a sealed document in memory. The backend limited workers per process
only, so each restart could add another stuck set.

## Decision

Workers of all backend processes share 8 slot files in the user's runtime
directory. A worker inherits an exclusive `flock` on its slot and passes it to its
converters. The kernel drops the lock when the last of them exits, so the count
needs no cleanup and is right after any crash.

The slot file records which process supervises the worker. A worker is stuck when
that process is gone or has given up on it. While at least one worker is stuck, no
more than two workers may exist: further print operations fail with an error that
names the cause. Printing resumes when the stuck workers exit.

## Consequences

- One stuck worker leaves room for one print operation at a time.
- With two stuck workers printing is refused, also after a restart of the backend.
  Only the return of the file or printer, or a reboot, ends that.
- Without `XDG_RUNTIME_DIR` only the limits of one process apply.

Rejected: a PID ledger, which must handle PID reuse and lost writes, and one
systemd scope per worker, which needs a service manager that Canopa does not
require.
