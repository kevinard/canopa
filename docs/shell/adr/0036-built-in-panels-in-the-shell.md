# 0036. Run built-in panels in the shell, and external code as long-running modules

Status: accepted (2026-12-31). Supersedes [ADR 0010](0010-external-panel-providers-use-declarative-content.md)
and [ADR 0011](0011-explicit-canopa-panel-protocol-adapter.md).

## Context

Every rich panel was a program that started when its panel opened. The process
existed to isolate crashes and permissions, but these programs were Canopa's
own, came from the same build, and used the same libraries as the bar. What it cost
showed at each click: the panel opened empty, or waited, while a program started
and read again what the bar already knew. Media and Privacy even needed a private
D-Bus interface to get the bar's readings.

People's own programs had two unrelated ways in. A `script` module could only be
polled, and a panel program could not show anything on the bar. Three protocols
were supported for them.

## Decision

- **Built-in panels run in the shell**, each on its own task, from the data sources
  of the bar modules. One that the bar can open runs from the start, so it opens
  with its content. The Notifications panel reads Notify's control socket: Notify
  keeps the notifications, their history and every rule.
- **They keep the content model.** A panel owner publishes the same declarative
  content whether it is a task or a process. There is one renderer, one check for
  stale events and one accessibility tree.
- **External code is one thing: an external module.** It is polled for its output, or
  it is one long-running process that streams its module's text, icon, tooltip,
  state and value, and may also supply a panel. The process lives as long as its
  module is on a bar. A panel without a module runs while it is open.
- **`canopa-v5` is the only protocol**, with a message for the module and one that
  says the panel opened. `niribar-v1` and `canopa-v4` are removed.

The rest of ADR 0010 and 0011 still holds for external code: it runs in its own
process, sends declarative content only, and the shell owns rendering, focus,
placement and input, loads nothing from the network, and never interprets the
program's values.

## Alternatives

- Keep the programs running between openings. It fixes the wait but keeps two copies
  of every service client and the interfaces between them.
- Draw the built-in panels with their own widgets. It would fork the renderer and
  its accessibility for no visible gain.
- Plugins inside the shell, as libraries or WebAssembly. Nobody needs them, and a
  process already gives any language a stable, isolated interface.

## Consequences

- A panic in a panel's task ends that panel, not the shell; opening it again starts a
  new one. A fault that aborts the process now takes the bar with it.
- The shell holds the Wi-Fi password while it is being typed and sent, as it already
  did to draw the field. It stays out of `Debug` and logs.
- Closing a panel cannot kill its work halfway. Undoing a pending NetworkManager
  profile is a task of its own that outlives the panel.
- `canopa-wifi-provider`, `canopa-audio-provider`, `canopa-media-provider`,
  `canopa-shell --hardware-panel`, `canopa-notify panel-provider` and
  `org.canopa.Shell.Privacy` are gone. `org.canopa.Shell.Media` stays for media keys
  and the lock screen.
- Programs written for the older protocols must move to `canopa-v5`.
