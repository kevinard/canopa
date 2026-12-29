# 0177. Leave formatting drives to GNOME Disks

Status: accepted

## Context

Files mounts, unlocks and ejects removable drives. Formatting, encrypting and
partitioning them needed another program, and Settings did not say which.

A Disks page would have to cover file systems, encryption, partition tables,
drives in use and long operations. A mistake in it destroys data, and few people
need it more than a few times a year.

## Decision

Settings does not format drives. **About > Hardware > Format or encrypt a drive**
opens GNOME Disks, which uses the same UDisks2 service as Files. The packages list it
as an optional dependency.

## Consequences

- Canopa has no code that can erase a drive.
- GNOME Disks looks like a GTK application, with Canopa's dark or light appearance.
- A page can still be added later. It would be limited to removable drives.
