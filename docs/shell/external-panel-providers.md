# External modules and panels

Your own program can supply a bar module, a panel, or both. It is one
long-running process that writes JSON lines to standard output and reads the
person's actions from standard input, with the `canopa-v5` protocol. Canopa Shell
draws everything: a program sends text, controls and values, never widgets,
markup, menus or commands to run.

| What you want | Configure | Runs |
| --- | --- | --- |
| Text from a command, run again on a timer | a `script` module with `interval` | Once per interval; no protocol, only its output |
| A module that updates by itself | a `script` module with `stream #true` | As long as the module is on a bar |
| A module with a panel | the same module, whose process also sends panel content | As long as the module is on a bar |
| A panel without a module | `panel-providers` | While the panel is open |

The panels Canopa ships (Wi-Fi, Sound, Media, Bluetooth, Power, Privacy and
Notifications) are part of the shell and use none of this. The shell side is
described in [architecture/shell.md](../architecture/shell.md#panels-and-their-content)
and the wire contract in [architecture/panel-protocol.md](../architecture/panel-protocol.md).
Rust programs can use the `canopa-panel-protocol` crate rather than reimplement
message types and validation.

## A streaming module

```kdl
modules {
    module "trains" {
        type "script"
        stream #true
        command { argv "my-trains"; }
        format {
            segment "{icon}"
            segment "{text}" { style state="late" color="critical"; }
        }
        actions {
            click { open-provider "trains"; }
            scroll-up { command "my-trains-line previous"; }
            scroll-down { command "my-trains-line next"; }
        }
    }
}
```

Write one line per update; each replaces the previous one whole:

```json
{"protocol_version":5,"module":{"text":"2 min","icon":"◷","tooltip":"Line 4 to Lyon","state":"late","value":"2"}}
```

| Field | Meaning | Limit |
| --- | --- | --- |
| `text` | The `{text}` (or `{output}`) of the format | 4,096 bytes |
| `icon` | The `{icon}`: a glyph from an icon font | 64 bytes |
| `value` | The `{value}`, for a format that sets it apart | 4,096 bytes |
| `tooltip` | Replaces the configured tooltip | 4,096 bytes |
| `state` | Selects the `style state="…"` configured under this name; any name works | 64 bytes |

Every field is optional; leave one out rather than sending it empty. A module
with no text, icon and value takes no room on the bar. Without a `format`, the
module shows `{icon}` and `{text}`.

A module placed on several bars has one process. If it exits or sends an invalid
line, the module shows as unavailable and the process starts again after 5
seconds, or at once when its panel opens. Write as often as you like: the shell
draws the latest state and skips the ones it had no time for.

## A module with a panel

The same process may also send [panel content](#messages), at any time. The panel
opens with `open-provider` and the module's name, from its own `click` action or
from anywhere else. Send the content before the panel opens and keep it current:
the panel then has it on its first frame.

The process receives `open` when its panel opens and `close` when it closes, so it
can do costly work (a scan, a subscription) only in between. It keeps running after
`close`.

When the module is on no bar, opening its panel starts the process for as long as
the panel is open, without an `open` message.

## A panel without a module

```kdl
panel-providers {
    provider "my-vpn" {
        command { argv "my-vpn-panel"; }
    }
}
```

Open it from any action with `open-provider "my-vpn"`, or with
`canopa-shell --toggle-provider my-vpn`. The process starts when the panel opens
and should send its content within 2 seconds. After `close`, it should exit.

`protocol "canopa-v5"` is accepted and changes nothing: it is the only protocol.

## Names

`open-provider` looks for a declared provider, then a streaming module, then a
built-in panel: `wifi`, `audio`, `media`, `bluetooth`, `power`, `privacy` or
`notifications`. So a provider or module of yours called `wifi` replaces the Wi-Fi
panel everywhere. A name that is none of these is a configuration error, and so is
a provider that shares its name with a streaming module.

Buttons that open `bluetooth` or `power` are hidden while the machine lacks the
hardware behind them. A provider or streaming module of the same name keeps its
button.

Configured actions always win over a module's default click. For the `network`
module, `provider` selects or disables that default:

```kdl
modules {
    module "network" {
        // omitted: the Wi-Fi panel
        provider "my-wifi-panel"
        // provider #false disables the default click action
    }
}
```

## The process

- Commands obey `command-policy`: shell-form commands are rejected when shell
  commands are disabled, and `argv` arguments are not expanded (no
  `$XDG_RUNTIME_DIR`).
- Flush standard output after each line.
- Standard input closes when the shell is done with the process: its module left
  the bar, its panel closed (without a module), its configuration changed, or the
  shell stops. Exit then. Three seconds later the shell kills its process group.
- Read standard input: a process that lets 32 messages wait, or has closed its
  standard input when a message comes, is stopped.
- An invalid or oversized line, or an exit while the panel is open, shows a
  failure in the panel: a plain explanation, the technical message under
  **Details**, and **Retry**, which starts the process again in the same panel.
- The last 4 KiB of standard error go to the shell's debug log. Never write
  secrets there. The shell does not log typed input values.

## Panel size

Panels default to 360 × 600 logical pixels and use the available bar height when
it is smaller. `panel { height ...; max-height ...; }` on the hosting bar controls
the size. New content redraws the panel in place: it never closes or reopens it,
and a replaced control cannot inherit a held click or keyboard focus. Drawers fill
their edge as usual.

## Messages

Every message is one JSON object followed by a newline. The process writes first;
there is no handshake. Its lines may be at most 1 MiB and the shell's 64 KiB,
including the newline.

Panel content is a form or rich content:

```json
{"protocol_version":5,"revision":1,"content":{"kind":"form","body":{"elements":[
  {"type":"status","title":"Wi-Fi","message":"Choose a network","severity":"info"},
  {"type":"button","id":"refresh","label":"Scan"}
]}}}
```

For rich content use `"kind":"rich"` with a [`PanelContent`](#rich-content) as
`body`.

- `revision` is nonzero and never decreases. Increase it for every new interaction
  contract. Repeating the previous revision is allowed only for a compatible form
  update that changes input values or errors, such as a password field edit; any
  other change must advance it (`Session::replace` with `Update::PreserveFormEdits`
  does this check). Breaking this rule counts as an invalid line. A process that
  starts again may count from 1.
- Responses may be sent at any time, not only in reply to an event.

Messages from the shell:

```json
{"type":"open","protocol_version":5}
{"type":"event","protocol_version":5,"revision":1,"interaction":{"kind":"form","event":{"type":"button-activated","element_id":"refresh"}}}
{"type":"close","protocol_version":5}
```

- `open` goes only to the process of a module on a bar, including one that starts
  again because its panel opened. `close` follows even when the panel closes
  before it had anything to show.
- An event echoes the revision it was produced from and names an advertised
  control. Reject events for other revisions (`Session::accepts`).
- A rich action with `"request_activation_token": true` may receive an event with
  an extra `activation_token` (a Wayland `xdg_activation_v1` token from the click,
  at most 4,096 bytes). The Shell sends the event without a token when none can be
  obtained. Pass the token to whatever you launch or activate.
- A rich action with `"dismiss": true` closes the panel once the Shell has sent
  it; `close` follows at once, so finish starting what the action opens before
  exiting.
- After `close`, a process without a module on a bar exits promptly.

## Form content and events

Form content is a list of elements:

| Element | Fields |
| --- | --- |
| `text` | `text` |
| `button` | `id`, `label` |
| `selectable-list` | `id`, `entries` (`id`, `label`, optional `description`, `disabled`, `active`, `status`), optional `allow_custom` |
| `text-input` | `id`, `label`, `value`, optional `secret`, optional `error` |
| `status` | `title`, `message`, `severity` (`info` or `error`) |

An entry's `status` is a short, translated label the Shell shows as a badge at the
row's end (in the accent on the `active` entry), such as "Connected"; leave it out
when the description already says enough. Consecutive buttons share one row, and
an `info` status reads as the panel's subtitle (its title only when it differs
from the panel's).

Interactive IDs are your own opaque strings; the Shell rejects empty or duplicate
ones. The Shell owns list search and ranking. When `allow_custom` is true and the
typed text matches no entry label exactly, the Shell offers a custom-value row;
activating it sends the typed value, not an entry ID.

Events (`type` field):

| Event | Fields |
| --- | --- |
| `button-activated` | `element_id` |
| `selectable-list-entry-activated` | `element_id`, `entry_id` |
| `selectable-list-custom-value-submitted` | `element_id`, `value` |
| `text-input-changed` | `element_id`, `value` |
| `text-input-submitted` | `element_id`, `value` |

The process owns secret input values: keep them out of its output and logs.

## Rich content

Rich content (`PanelContent`) has a `title`, `sections` (each with `id`, `title`,
optional `icon`, `items` and `controls`), content-level `actions` and an optional
`error`. An item has `id`, `title`, optional `attribution` (source label and icon),
`body`, `styled_body` or `rich_body`, `metadata`, `actions` and an optional
`slider`. Interactions are `invoke` events with a `target` (`content`, `section` or
`item`), the `action_key` and the action's opaque `value`, returned unchanged.

How the Shell renders it:

- Grouped sections, controls (radio choices), metadata, all actions, bold, italic
  and underline, and ordered local body images. Images are decoded off the UI
  thread: at most 16 unique images per snapshot, 8 MiB per file, 2048 × 2048 source
  pixels, two decoding jobs at once, shown at most 512 × 512. Failed images show
  their alternative text. Nothing is fetched from the network.
- Icons are a local absolute path or theme names (`{"kind":"theme","names":[...],"theme":...,"scale":1..8}`).
- Action hints, ignored by hosts that do not know them: `"destructive": true` for
  an action that removes or discards something, `"pressed": true|false` for a
  view or setting switch, `"secondary": true` for a view or settings action
  (grouping, settings) rather than one on the content, `"primary": true` for
  an item's main action, and `"symbol": "<icon-name>"` for a symbolic icon the
  host may draw instead of the label (Canopa Shell draws
  `preferences-system-symbolic`, `emblem-system-symbolic`,
  `view-group-symbolic`, `view-refresh-symbolic` and `alarm-symbolic`; names are ASCII letters, digits, `-`, `_` and `.`).
  Content-level actions render as compact chips (a primary one filled with the
  accent) in a footer below the content, secondary ones in the panel heading
  beside Close (as round icon buttons where the shell draws their symbol, with
  the label as tooltip; a switch keeps its label beside the icon and is accented
  while on), destructive content actions apart at the footer's end with danger
  text (and a danger wash under the pointer), and switches with an on/off switch. On an
  attributed item, a destructive item action becomes the card's round close
  control, an action whose symbol the shell draws becomes a round icon button
  beside it (filled with the accent while `pressed`), and actions with a
  `"detail": "<text>"` open as a menu under those buttons, one row each with the
  detail at its end. Presence statuses show their labels, and their actions keep separate
  labeled controls.
- A control with a single option takes one line: its `symbol`, its label and the
  option as a button.
- A `slider` (`key`, `label`, `min`, `max`, `step`, `value`, `unit`) commits its
  value through the item's `invoke` as a decimal string.
- An item with `playback` (`artwork`, a local file; `position_ms`, `at_ms` in
  `CLOCK_MONOTONIC` milliseconds, `rate` in thousandths, `length_ms`) is a media
  card: artwork beside the title, body and the actions with a `symbol`
  (`media-skip-backward`, `media-playback-start`, `media-playback-pause`,
  `media-skip-forward`; the `primary` one larger). Its `slider`, in whole seconds,
  follows the track by itself: publish again only when the track jumps or changes.
- An item with a `symbol` is a compact list row, about 36 px high: the symbol
  (network glyphs and the symbols above; a spinner while `busy`, still under
  reduced motion), the title (medium weight when `current`, with an accent
  symbol) followed on the same line by the body as a muted status (`Title ·
  body`), the trailing `badge`, then actions with a `symbol` as icon buttons.
  Every row keeps one height; `metadata` labels sit under the row as notes, for
  text too long for the status. Consecutive sections of rows part with a quiet
  line, and leading sections of `current` rows stay above the scrolling part. Clicking the row invokes its `primary` action, also drawn as an
  icon button when it names a symbol; a row without one is inert. The other
  actions sit below, under the title: a `pressed` one as a switch row, the rest
  as quiet text buttons. Content-level actions of a list panel become links in
  the footer (the first at the start, the others at the end), content `busy`
  lights a thin progress line under the heading, and a secondary `pressed`
  action labelled like the title is drawn as a bare switch beside it.
- An item `input` is a text field under its row, with its `label` as
  placeholder and its `error` (or `too_short` hint) under it only while there
  is one; a `busy` row keeps its field read-only; a secret field hides
  its text behind an eye button (**Show password**, **Hide password**) the
  host owns. `min_bytes` keeps the submit action inert (and Enter a no-op)
  until the text is that long. It takes focus when it appears and when its error changes, and it
  sits in the keyboard order right after its row's main action. The Shell keeps
  the typed text across replacements while the item and key remain, never logs
  or prints it (even in `Debug`), and sends it once on Enter or the item action
  with the input's key; Escape invokes its `cancel` action and focus returns to
  the row; typing hides an error about earlier text. A row's accessible name adds what its glyphs show (**secured**,
  **fair signal**), and screen readers hear the status of a `current` or `busy`
  row when it changes. A
  submission typed into an earlier revision reaches the provider only when the
  same field stayed open in every revision since; otherwise the host keeps the
  text and says the field changed.
- While any row is `busy`, the panel is held: every action (row, icon
  button, switch, footer link) is drawn dimmed, leaves the keyboard order, is
  disabled for screen readers and sends nothing, until an update without a
  busy row. Fields stay read-only and focusable, and the panel still closes.
  Providers keep those actions published, so nothing shifts.
- While a list row shows a field or actions under it, or is `busy`, the panel
  keeps its height and scrolls the list, stopping at row tops, to that row or
  the focused control: nothing above it moves. A list keeps a gutter for its
  floating scrollbar. The submit action of a row's field is a filled button;
  its other actions are quiet. Providers
  should not republish while a field is open, or an Enter racing the new
  revision is dropped.
- Body links are `link` segments carrying a `uri` and an opaque action. The URI is
  accessibility metadata only; activation sends the action to the provider, which
  decides how to open it.
- Keyboard: arrows and Tab select an action, Enter activates it, Page Up, Page Down,
  Home and End scroll, Escape closes. The selected action and its item context stay
  visible above the scrolling content. A replacement clears keyboard selection and
  invalidates old actions. Native AT-SPI exposes names, button and link roles,
  selection, focus and actions.

## Writing and testing one

- Keep one explicit state machine and render content from it.
  Backend events and the shell's events are inputs; backend objects should not leak into
  content.
- Send semantic state only (active, disabled, known, connecting, failed, secured);
  the Shell owns icons, styling and layout.
- Map backend errors to user-facing categories in content and keep raw errors in
  logs.
- Test the state machine against backend fakes and the protocol through subprocess
  tests; normal tests should not need real system services.
