# Panel protocol

Canopa Shell draws every panel from declarative content: a title, sections, rows,
controls and actions, with opaque values that come back when the person uses them.
The types live in [`canopa-panel-protocol`](../../crates/canopa-panel-protocol/), a
crate with no toolkit, Shell or Notify dependency. Two kinds of owner produce that
content:

- The shell's own panels (Wi-Fi, Sound, Media, Bluetooth, Power, Privacy,
  Notifications) run as tasks inside the shell and pass the messages in memory.
- An **external process** writes them as `canopa-v5` JSON lines. The same process
  can also say what its bar module shows.

Both go through one `Session` with the same validation, so a panel behaves the
same whoever owns it. This page describes the contract. For writing and
configuring a program, see
[../shell/external-panel-providers.md](../shell/external-panel-providers.md); for
how the shell runs both kinds, see [shell.md](shell.md#panels-and-their-content).

Earlier decision records were consolidated into this document; the originals are
in the git history at commit `cb300936` under `docs/adr/`.

## Ownership

| Host (Canopa Shell's panel) | Owner of the content |
| --- | --- |
| Panel window, placement, size, styling, scrolling | Domain state and backend connections |
| Rendering of every control, keyboard focus and selection | Which controls exist, their labels and values |
| List search text, image and icon decoding | Domain validation of each interaction |
| Accessibility tree and native input | Ordering of accepted operations, credential handling |
| Process start, bounded cleanup, stale-event rejection | When an interaction revision changes |

An owner cannot supply toolkit widgets, executable commands, menus or tooltips for
its panel, and the host never interprets its opaque action values.

## The contract

| | `canopa-v5` |
| --- | --- |
| Start | The process sends first; there is no handshake |
| Framing | One JSON object per line |
| Size limit | 1 MiB per line from the process, 64 KiB per host message, including the newline |
| Panel content | `Form` (text, button, selectable list, text input, status) or `Rich` (sections, items, controls, styled text, links, images, sliders) |
| Module | `ModuleState`: text, icon, tooltip, state, value |
| Input | Typed events, wrapped with the captured revision |
| Revisions | Explicit, nonzero, never decreasing |
| Opening and closing | `open` and `close` messages; end of standard input means the shell is done with the process |

It is the only protocol. `protocol "canopa-v5"` may be written in a
`panel-providers` declaration, and any other value is a configuration error.

## Messages

A process writes `ProviderMessage` lines. A `Response` replaces its panel:

```json
{"protocol_version":5,"revision":3,"content":{"kind":"rich","body":{"title":"Sound","sections":[],"actions":[],"error":null}}}
```

and a `ModuleUpdate` replaces what its bar module shows:

```json
{"protocol_version":5,"module":{"text":"2 min","state":"late"}}
```

The host writes `HostMessage` lines:

```json
{"type":"open","protocol_version":5}
{"type":"event","protocol_version":5,"revision":3,"interaction":{"kind":"rich","event":{"type":"invoke","target":{"target":"item","id":"output"},"action_key":"volume","value":"40"}}}
{"type":"close","protocol_version":5}
```

`open` is sent only to a process that already runs, for its module: another one
starts because its panel opens. `activation_token` is an optional string on `event` (at most 4,096 bytes,
nonempty, no NUL) that the host adds only for actions that asked for one.

Validation, applied by both sides before a message is used:

- the version is exactly 5 and the revision is nonzero;
- a module's text, tooltip and value are at most 4,096 bytes, its icon and state 64,
  and an optional field that is present is not empty;
- `Form` content has at most 4,096 elements and at most 8,192 elements plus list
  entries; `Rich` content passes `PanelContent::validate` (unique section and item
  IDs, nonempty keys and labels, unique action key/value pairs per scope, valid
  icons, links and sliders; at most 1,024 sections, 4,096 items and 8,192
  interactive controls);
- every interaction the content advertises must itself fit in a 64 KiB host
  message, computed with the longest possible revision, JSON escaping and, for
  opted-in actions, the maximum activation token. Content that fits in 1 MiB but
  advertises an unsendable control is rejected before it is installed.

Readers distinguish clean EOF from a truncated frame and read at most one byte
beyond the limit. Encoders refuse oversized output instead of building it.

### Interaction revisions

`v5::Session` holds the one current contract and is shared by both sides:

- An owner calls `Session::replace(content, Update::Replace)` for a new view
  or operation; the revision advances. `Update::PreserveFormEdits` keeps the
  revision only when the new form is identical apart from text-input values and
  input errors; any other change (status text, IDs, labels, secret flags, order,
  buttons, list entries) advances it. Rich replacements always advance it.
- `panels::Host::relay` calls `Session::observe(response)` on every line of a
  process, and a decreasing revision or an incompatible reuse stops the process.
- An owner calls `Session::accepts(message)` and drops events with a stale
  revision, a wrong control kind, a disabled or unknown list entry, a disallowed
  custom value, an unpublished rich action, a slider value off its grid, or an
  activation token on an action that did not ask for one.

The owner decides when meaning changes. This is what makes buffered password
entry safe: input echoes share the prompt's revision, while starting a connection
or returning a failed attempt retires it, so a late submit cannot apply to a
different operation.

A process keeps its own `Session`. For the shell's panels, `panels::Host` holds it:
`publish` skips content that repeats what is shown, so actions on screen stay
valid, and `next` returns only accepted events.

The host adds its own guards on top. Form control IDs are rewritten to include
the panel session ID and the wire revision, and rich controls carry a
host-generated snapshot generation, so a late event from a replaced or closed
panel is never sent. The panel reads only the latest frame, so each frame says
since which revision its text field has been open: text typed into a field that
closed in between never moves to the next one. Domain guards stay with the owner: Notify keeps its
daemon-instance, notification-revision and per-view page checks.

## Rich content

| Type | Fields |
| --- | --- |
| `PanelContent` | `title`, `sections`, content-level `actions`, optional `error`, `busy` |
| `PanelSection` | `id`, `title`, optional `icon`, `items`, `controls` |
| `PanelItem` | `id`, `title`, optional `attribution`, `body`, `styled_body`, `rich_body`, `metadata`, `actions`, optional `slider`; list-row `symbol`, `badge`, `current`, `busy`, `input`; `playback` |
| `PanelInput` | `key`, `label`, `secret`, optional `error`, `max_bytes` (1–1,024), `min_bytes` (submission disabled until reached), optional `too_short` (the reason shown meanwhile), optional `cancel` (an item action key) |
| `PanelAction` | `key`, `label`, optional `value`, optional `request_activation_token`, `destructive`, `pressed`, `secondary`, `primary`, `symbol`, `dismiss`, `detail` |
| `PanelControl` | `key`, `label`, current `value`, `options` (value/label pairs), optional `symbol` |
| `PanelSlider` | `key`, `label`, `min`, `max`, `step`, `value` (all `u16`), `unit` |
| `PanelAttribution` | nonempty `label`, optional `icon` |
| `PanelIcon` | `local_path` (absolute) or `theme` (one or two names, theme name, scale 1–8) |
| `RichBodySegment` | `text`, `link` (URI for assistive technology plus an opaque action), `image` (absolute local path, optional alt text) |
| `PanelMetadata` | `key`, `label`, `value` (empty value: a presence marker) |

All rich input is one event: `Invoke { target, action_key, value }`, where the
target is `content`, `section { id }` (a control; `value` is the chosen option)
or `item { id }` (an action, a body link, the slider or the input). A slider commit carries
the slider's key and the canonical decimal value (`"40"`, never `"040"`). An
input submission carries the input's key and the typed text, from
`min_bytes` to `max_bytes` long and without NUL; the host keeps the text while it is typed and
sends it only on Enter or on an item action with the input's key and no value.

An item with a `symbol` is a **list row**: the host draws the symbol (or
progress while `busy`), the title with the body as a second line, the trailing
`badge`, and actions that name a `symbol` as icon buttons. Activating the row
invokes its `primary` action. Other actions and the input sit below the row, so
the owner expands a row by publishing them and collapses it by withdrawing
them. `current` marks the item in use, and content `busy` marks a background
refresh that leaves the content usable.

Presentation hints are optional and a host may ignore them: `destructive` marks
an action that removes something, `pressed` marks a toggle's state, `secondary`
marks a view or settings action the host may set apart from the others, `primary`
marks an item's main action the host may fill, `symbol` names a symbolic icon
(`preferences-system-symbolic`) a host may draw for the action instead of its
label, which stays the tooltip and accessible name, item
`attribution` names the source of a card (the Center uses it for the sending
application), and a section `icon` sits beside its title. The host owns how they
look; see the program reference for the current rendering.

`detail` is a short text a choice leads to, such as the time a snooze ends. A host
may draw consecutive item actions that carry one as a menu, with the detail at the
end of each row. The owner opens and closes such a menu by publishing and
withdrawing those actions, usually behind an action whose `pressed` says whether
it is open. A control with one option is a button beside its label, not a choice,
and its `symbol` leads that line.

`dismiss` marks an action that opens something outside the panel, such as a
settings window: the host closes the panel once it has sent the event, so the
owner then receives `close` and should finish handling that event (start the
program it opens) first.

## Activation context

Some actions need to start or raise another application with compositor
permission: the Center's notification actions are the main case. Notify cannot
get a valid activation token on its own, because the click happened on the
Shell's surface. So an action opts in with `request_activation_token: true`, and
the Shell attaches a token to that one event:

```mermaid
sequenceDiagram
    participant Shell as Shell panel surface
    participant Center as Notifications panel
    participant Daemon as Notify daemon
    Shell->>Shell: Capture source surface and recent input serial
    Shell->>Shell: Request xdg_activation token (bounded wait)
    Shell->>Center: Event with opaque action + activation_token
    Center->>Center: Session checks the revision and the control
    Center->>Daemon: Target, action and token as separate fields
    Daemon->>Daemon: Revalidate notification revision, hand token to the sender
```

The token is requested through the Shell's existing layer-shell connection with
the input serial of the click (input at most two seconds old, reply within one
second, at most 64 pending requests). If the protocol is missing or the request
fails or expires, the same event is sent without a token. A token is never reused
for another click, and the owner's action value is never modified. Only an
action in the currently advertised content can receive one; `Session::accepts`
rejects a token on any other event.

## Crate API

- `v5`: `Response`, `ModuleUpdate`, `ModuleState`, `ProviderMessage` (either of
  the first two), `HostMessage`, `Content`, `Interaction`, `Session` and `Update`. The `Line` trait gives each message `encode`, `decode`, `read` and
  (feature `tokio`) `read_async`.
- The crate root has the content types: `PanelContent` and friends,
  `InteractionEvent`, `FormContent`, `FormElement` and `FormEvent`.
- `ProtocolError` distinguishes oversized, truncated, invalid JSON, I/O,
  incompatible-version, invalid-content and unexpected-message outcomes.

The default dependency graph is Serde and serde_json only. The `tokio` feature adds
async read traits, not a runtime. Callers own deadlines, backpressure,
cancellation and process management. Stream reads are not cancellation-safe once
they have consumed part of a line: keep the read future alive across unrelated
updates rather than restarting it.

## Compatibility

- Optional fields of rich content serialize only when set, and readers ignore the
  fields of rich content they do not know. A program written for an older shell
  keeps working, and one that uses a newer field loses only that field on an
  older shell.
- Envelopes (`Response`, `ModuleUpdate`, `HostMessage`) reject unknown fields.
- A program that does not ask for activation tokens never receives one, and one
  that does must accept their absence.
- `tests/wire_compatibility.rs` and `tests/v5_sessions.rs` pin these behaviours.
- `scripts/check-panel-protocol.sh` checks that Shell and Notify use this one
  crate and that its default graph has no application, runtime or desktop
  dependency.

## Design decisions

**One protocol.** The host once spoke three: a framed form protocol, a JSON-lines
rich one and `canopa-v5`, which carries the content of both. Nothing Canopa ships
needed the older two, so they are gone rather than kept for programs that may not
exist ([Shell ADR 0036](../shell/adr/0036-built-in-panels-in-the-shell.md)).

**The same messages with and without a process.** The shell's own panels could
have had their own interface to the renderer. Using the protocol's types keeps one
renderer, one set of stale-event checks and one accessibility tree, and lets a
panel move in or out of the shell without a redesign.

**One toolkit-free crate.** An external program must be buildable without the
Shell, Iced, Wayland or a runtime. Keeping types, validation and bounded codecs in
one crate, with Tokio I/O behind a feature, gives that. The cost is that callers
own all execution policy: deadlines, queues and cleanup.

**Two content modes.** v5 has form and rich content over one envelope, revision
and close lifecycle. Mixing form fields into rich sections is not supported
until something needs it.

**Revisions that track meaning, owned by the content.** A per-message counter
would break buffered password edits; no counter would let late events act on a
new operation. The owner decides when the meaning of the interaction changed,
and the shared `Session` enforces the rest identically for everyone.

**Reject unsendable content up front.** Checking every advertised interaction
against the host-message limit when content arrives means a click can never
produce an event that cannot be sent. An oversized edit keeps the last sendable
value and shows an error; values, including credentials, are never truncated.

**Additive presentation fields.** Source attribution, section icons, sliders and
action hints are generic presentation data. They carry no notification policy:
Notify decides what the attribution says and what an action does.

**Sliders commit once.** A slider is one control with an opaque key and an
integer grid. Dragging and held keys preview in host widget state and commit the
final value once on release, so the owner sees one command per gesture. A
content replacement cancels an unfinished gesture rather than applying it to the
new contract.

**A track moves by itself.** `playback` says where a track was, when
(`CLOCK_MONOTONIC`) and how fast it moves, with a local artwork file. The host
draws a media card and advances the item's slider, in whole seconds, without new
content, so a playing track does not retire interactions every second.

**Activation context is opt-in and host-captured.** Only the Shell holds the input
that authorizes activation, and only the owner knows which actions need it.
An opt-in flag on the action plus a separate envelope field keeps the opaque
action value untouched.

**External code is a process.** Someone else's code runs outside the shell, so its
crash, its dependencies and its permissions stay its own. The shell's own panels
do not need that border: they use the libraries the bar already links, and a
process only made them open empty.

## Known limitations

- Form and rich content cannot be mixed in one v5 response.
- Rich content accepts only local images and icons; there is no network fetching.
