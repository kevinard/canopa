# 0175. Lockdown switches trust the user's own programs

Status: accepted

## Context

The Lockdown switches turn the camera, printing and other portal operations off for
every application. Any program on the user's session bus can change them. Sandboxed
applications cannot, because Flatpak's D-Bus proxy does not let them reach the
backend's name.

An allow-list of callers was considered. It would not protect anything: the
switches are stored in a file the user owns, so a program that is refused on D-Bus
can still edit the file, or start Settings and act through it.

## Decision

Every unsandboxed program of the user may change the switches. They limit what
sandboxed applications can do, and are not a defence against the user's own
programs.

An administrator who needs a fixed policy starts the backend with
`--lockdown-policy FILE --lockdown-read-only`, with a file only root can write.

## Consequences

- Settings, `busctl` and scripts can all use the switches without registration.
- Documentation must not present the switches as protection from malware that
  already runs outside a sandbox.
