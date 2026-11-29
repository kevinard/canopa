# 0162. Share one data-control clipboard worker and keep each copy as one entry

Status: accepted

## Context

Three components talk to the Wayland clipboard outside their toolkit. Files
publishes and reads file selections, the portal bridges a remote peer's
clipboard for RemoteDesktop and InputCapture, and the Shell records clipboard
history. Files and the portal each had their own `ext-data-control-v1` worker of
about 1,200 lines, with the same connection, registry, offer, source and
deadline handling. The Shell instead ran two `wl-paste --watch` processes, one
typed `text` and one typed `image`, and restored images with `wl-copy`.

The Shell's approach recorded one copy twice when it offered both text and an
image: a browser's Copy Image became an image row and a row of raw `<img>`
markup, because `--type text` also matches `text/html`. Restoring kept a single
type, so formatted text came back plain and copied files came back as
`file://` strings. `wl-paste` reports an emptied selection the same way whether
it was cleared on purpose or its owner quit, so no client can treat a clear as a
signal to forget a secret.

## Decision

`canopa-clipboard` is the only data-control client. It binds
`ext-data-control-v1`, or the wlroots `zwlr_data_control_manager_v1` it was
standardized from when that is all the compositor offers. Each consumer starts
its own worker, a thread with a private named connection that owns the current
offer, every source it published and every transfer pipe. The worker provides
mechanism only: bounded reads of chosen types, streamed reads, in-memory or
forwarded sources, in-place replacement of a payload source, ownership markers,
metadata limits and deadlines. Consumers keep policy: Files encodes selections and
keeps Cut remainders monotonic, the portal pins the compositor, validates remote
types and ends a grant on invalid metadata or an unaccepted publication, and the
Shell chooses what history keeps.

Clipboard history keeps each copy as one entry with a primary representation for
display and search, plus a short allowlist of companions restored with it:
copied files (`text/uri-list`, `x-special/gnome-copied-files`), an image with its
plain text, or plain text with its `text/html`. Everything else an offer carries
is ignored, including application-private types. Files are restored as a copy.
Sensitive and HTML-only offers are not recorded, and an empty selection never
changes history.

## Consequences

- The Shell keeps clipboard history on wlroots-based compositors that only offer
  `wlr-data-control`, as it did through `wl-paste`, and Files gains them too.
- One implementation of the protocol's edge cases (stalled owners, silent
  compositors, selection changes during a read, revocation) serves all three
  consumers, and the Files and portal fixtures exercise it.
- The Shell no longer needs `wl-clipboard` at runtime or the `--clipboard-frame`
  helpers. A restored entry is served by the Shell, so it leaves the clipboard
  when the Shell exits, as text copied from the launcher already did.
- Ownership markers share the `application/x-canopa-owner-` prefix, so no worker
  mistakes another Canopa process's selection for its own and the portal refuses
  the prefix from remote peers.
- Opaque storage of every offered type was rejected: sources render some types
  only on request, private types are meaningless once their owner exits, and
  history could neither search nor show them.
- A password manager that clears the clipboard without marking its copy sensitive
  leaves that copy in history until it is removed. Telling a deliberate clear
  from an exiting owner would need a protocol change.
