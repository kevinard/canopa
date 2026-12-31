# Show who records the screen, a camera or the microphone

Date: 2026-12-29
Status: accepted

A screen sharing session has its own control window, but the bar showed nothing
while a program recorded, and nothing at all told about the microphone or a camera.

## Decision

The `privacy` module, part of the default bar, shows one icon for each kind in use and
takes no room otherwise. A panel lists the applications.

- PipeWire's graph is the main source: a running stream fed by an input device, a camera
  or a screen capture. It covers every application that uses PipeWire or its PulseAudio
  server, on every compositor. Level meters (`stream.monitor`) and filters
  (`node.link-group`) don't count.
- Browsers read cameras directly by default, which PipeWire never sees. The Shell watches
  `/dev/video*` with inotify and looks for the program that holds one open only when one
  is opened or closed.
- Niri lists screen recordings in its event stream. It adds those that don't use PipeWire,
  says which display or window is recorded, and can stop one.
- The panel shows since when each application records. (It read `org.canopa.Shell.Privacy`
  until [ADR 0036](0036-built-in-panels-in-the-shell.md) moved it into the shell.)

Every source reports its changes, so nothing is polled.

## Alternatives

- A property of the portal with its sharing sessions, as first proposed. It would miss
  every recording that doesn't go through Canopa's portal, and Niri already knows them.
- PulseAudio's list of recording streams. It misses native PipeWire clients and cameras.

## Consequences

- The Shell links libpipewire, which the portal already needs.
- The camera icon means that a program holds the camera open, not that it reads pictures.
- A program that uses ALSA directly is not seen.
- Names come from the applications. Only a sandboxed application's ID is certain.
