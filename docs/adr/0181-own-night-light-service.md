# 0181. Run Night light as a Canopa session service

Status: accepted

## Context

Displays should turn warmer in the evening, with a switch in Quick settings and a
schedule in Settings. Niri implements wlr-gamma-control, which gives one client per
display its gamma ramp and restores the display when that client goes away.

Existing programs (wlsunset, gammastep, wl-gammarelay-rs) either have no control
interface or leave the schedule to someone else. Canopa would still need a process
for the schedule, the place and the switch.

## Decision

`canopa-session` gains `canopa-night-light`, a user service that owns the ramps, the
schedule and the switch.

- The policy is the `night-light` block of `config.kdl`. Settings writes it; the
  service only reads it.
- The switch is state, not configuration. It holds until the schedule's next change,
  so turning Night light off one evening does not turn off the schedule. It is kept
  in `night-light.json` with the place.
- Sunset uses GeoClue, asked once per time zone and only with the sunset schedule.
  Only a tenth of a degree is kept, enough for a minute or so of error. Without an
  answer the time zone's principal city is used, so location services are optional.
- Clients use `org.canopa.NightLight1` on the session bus. The Shell does not own the
  ramps: a Shell restart would flash the displays.
- `Supported` comes from trying each display, because the protocol says only on
  request whether a driver has a ramp.

The feature is off until the person turns it on or chooses a schedule.

## Consequences

One more small process runs in each session. Another gamma client cannot run at the
same time; the display then reports as unsupported. Displays without a gamma ramp
(virtual ones, some drivers) cannot take part, because the ramp is the only path:
a color matrix would need compositor work. On compositors without wlr-gamma-control
the tile hides.
