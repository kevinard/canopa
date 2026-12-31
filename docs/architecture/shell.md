# Canopa Shell architecture

Canopa Shell (`crates/canopa-shell`) is the desktop shell for Niri, and runs on
other Wayland compositors with layer-shell: bars, Quick
settings, panels and menus, the launcher, the taskbar, the on-screen display, the
system tray and the Wallpaper portal's background surfaces. It is written in Rust
with Iced and `iced_exwlshell`. This document describes how it is built; the user
guide is [shell.md](../shell.md), the launcher guide is [launcher.md](../launcher.md)
and the configuration reference is [configuration.md](../configuration.md).

Domain vocabulary (Bar, Bar Surface, Module, Foreground, Panel Menu, External
Module, ...) is defined in [docs/shell/CONTEXT.md](../shell/CONTEXT.md). Shell
decision records live in [docs/shell/adr/](../shell/adr/). Earlier shared decision
records were consolidated into this document; the originals are in the git history
at commit cb300936 under docs/adr/.

## Process model

The crate builds one binary, `canopa-shell` (`src/main.rs`): the shell daemon, its
CLI clients and several internal helper modes. It needs the `desktop` feature (on
by default); the library, with the panels' logic and device-key actions, does not.

One `canopa-shell` process runs per session, started by
`packaging/systemd/canopa-shell.service` (part of `canopa-session.target`, restart
on failure). The same executable is also:

- an IPC client: `reload`, `--open-menu`, `--toggle-menu`, `--open-template`,
  `--launch`, `--dmenu`, `--toggle-panel`, `--toggle-provider`, `--toggle-bar` and the
  device-key commands (`volume`, `microphone`, `brightness`, `keyboard-backlight`,
  `media`) connect to the running instance;
- `canopa-shell lock`, which execs `canopa-lock` (or `loginctl lock-session`), or
  with `--swaylock` Swaylock with the Shell's lock image;
- `--check-config [--show-source]`, a validator that prints one JSON line;
- internal helpers that other processes spawn: `--launcher-extension web|date-time
  ...` (bundled launcher extensions), `--clipboard-frame` and `--clipboard-image-frame` (`wl-paste`
  callbacks) and `--app-scope ID -- PROGRAM...` (launch helper, see
  [Application launches](#application-launches)).

The CLI is hand-written in `src/cli.rs`, not clap. The instance owns
`$XDG_RUNTIME_DIR/canopa-shell.sock` (owner-only, guarded by a lock file; a
second instance cannot take it over and runs without IPC, logging that the
listener is unavailable). Requests are framed JSON (`src/ipc/protocol.rs`:
`Reload`, `DmenuSelection`, `OpenMenu`, `ToggleMenu`, `OpenTemplate`, `DeviceKey`,
`ToggleBar`);
the line command `toggle-panel` is also accepted. At most 64 clients are served at
once, each with two-second read and write deadlines.

Panels run in the daemon; only a user's own modules and panels are other processes.
The Shell looks for `canopa-notify` next to its own executable first, then on `PATH`
(`external_panel.rs` `companion_binary`).

### Source map

| Path | Contents |
| --- | --- |
| `src/app.rs`, `src/app/` | The Iced daemon: update loop, surfaces, Foreground, panels, launcher UI, taskbar, OSD, wallpaper surfaces, accessibility |
| `src/config/`, `config/default.kdl` | `shell` namespace parser and the embedded default configuration |
| `src/modules/` | Module kinds, data sources and bar renderers |
| `src/surface/` | Bar geometry, placement, panel and popup views |
| `src/panels.rs`, `src/panels/` | The built-in panels, and the link between a panel and the owner of its content |
| `src/app/panels.rs` | Which panels and external processes run, and what the bar's sources tell them |
| `src/external_panel.rs`, `src/external_panel/` | An open panel's session, the names panels open by, and external processes |
| `src/niri.rs` | Compositor state and its subscription |
| `src/wayland_windows.rs` | Workspaces, windows, output sizes and the overview from Wayland protocols |
| `src/launcher.rs`, `src/launcher/` | Launcher sources: applications, files, windows, controls, calculator, characters, clipboard, history, extensions |
| `src/device_keys.rs`, `src/osd.rs` | Device-key actions (library) and OSD model |
| `src/session.rs` | Session actions through logind |
| `src/notice.rs` | The Shell's own notifications (configuration errors, failed session actions) |
| `src/wallpaper/` | Wallpaper store, D-Bus owner and lock handoff |
| `src/dbus/` | StatusNotifierWatcher and host, DBusMenu, UPower and NetworkManager status |
| `src/media.rs` | MPRIS selection, artwork and the `org.canopa.Shell.Media` interface |
| `src/surface/media.rs`, `src/surface/slider.rs` | The media card's pieces and the slider that follows a track, for Quick settings and rich panels |
| `src/privacy.rs` | Who records |
| `src/command/` | Bounded commands, application launches and the scope helper |

Shared crates it uses: `canopa-config` (configuration discovery and the
`appearance` block), `canopa-theme` and `canopa-ui` (theme, panel chrome),
`canopa-services` (D-Bus and Pulse clients), `canopa-panel-protocol`,
`canopa-launcher`, `canopa-notify-client`, `canopa-widgets`, `canopa-assets` and
`canopa-apps`. See [foundations.md](foundations.md).

## Rendering and memory

The Shell draws with Iced's software renderer unless `ICED_BACKEND` names another
([ADR 0190](../adr/0190-draw-resident-surfaces-in-software.md)). It runs on two
Tokio workers and two heap arenas, and returns free memory to the system shortly
after a panel or menu closes (`canopa_ui::resident`).

Configuration, launcher preferences and clipboard options follow inotify, and
brightness follows the kernel's sysfs notifications, rather than polling.

## Configuration and live reload

The Shell reads the `shell` namespace of `$XDG_CONFIG_HOME/canopa/config.kdl`
(through `canopa-config`; the legacy `$XDG_CONFIG_HOME/niribar/config.kdl` is used
only when the shared file is absent). `--canopa-config PATH`, `--config PATH`
(legacy flat format) and `--defaults` select a source explicitly. The embedded
defaults are `config/default.kdl`. A user `shell` block inherits from them
(`Config::inherit`): the default bars when it declares none, and every module and
menu it does not declare by name ([Shell ADR 0032](../shell/adr/0032-shell-block-inherits-the-default-layout.md)).

Reload (`src/app/configuration.rs`, [Shell ADR 0021](../shell/adr/0021-live-configuration-reload.md)):

- A runtime sleeps on inotify until an entry on the way to the configuration or
  its theme file changes (`src/file_events.rs`, `canopa_file::watch::entries`):
  every directory and symbolic link along the path, so replacing any of them is
  noticed. It then repeats discovery off the UI thread and accepts a change after
  two equal metadata observations 250 ms apart. If the inotify budget is
  exhausted it looks every 2 s instead. `canopa-shell reload` (or `--reload`)
  requests the same path and waits up to 10 s for the result; it is also the way
  to apply an edit made by another machine on a network filesystem, which inotify
  does not report.
- One candidate is prepared at a time on a blocking worker; newer requests
  coalesce. Read, parse or validation failure keeps the last good configuration.
- Installation builds the new Module Runtime, then commits in one update.
  Unchanged modules keep their readings and subscriptions; changed bars replace
  only the affected windows; open panels close. An external process
  restarts only when its command changed.
  The shared `appearance` block is reinstalled as a new theme snapshot.
- An invalid configuration at startup starts the Shell on the embedded defaults
  and keeps watching the file. While the selection is rejected, every bar shows a
  warning badge and the Shell keeps one notification naming the file, line and
  parser message, with **Open file** and **Open Settings** buttons.

## Surfaces

All surfaces are layer-shell surfaces owned by the one Iced daemon:

| Surface | Layer | Namespace | Input |
| --- | --- | --- | --- |
| Bar Surface (one per Bar per eligible output) | configured `layer` (default `top`) | `canopa-shell` | Pointer and keyboard; reserves space unless `reserve-space #false` or `visibility "auto-hide"` |
| Panel, Panel Menu, drawer | `overlay` | `canopa-shell` | Keyboard on demand |
| Dismissal surface (one per output while a panel is open) | `top` | `canopa-shell-dismissal` | Pointer only; transparent; consumes the first outside click |
| Tooltips and hover cards | `overlay` | — | Pointer only on hover cards; no keyboard |
| Menu popups | popups of the bar surface | — | Menus use the popup grab |
| On-screen display | `overlay` | `canopa-shell-osd` | None (empty input region) |
| Wallpaper (one per output while a background is selected) | `background` | `canopa-shell-wallpaper` | None |

An auto-hiding Bar Surface (`visibility "auto-hide"`, `src/app/auto_hide.rs`,
`src/surface/auto_hide.rs`) has no exclusive zone. Its bar is drawn translated
toward the edge and clipped by its own surface, so a slide only redraws; the input
region shrinks to a 2-pixel edge strip while it is out of view. A policy pass after
every update reveals it while the pointer is on it, a button is held, it has
keyboard focus, or one of its panels, menus, tooltips or hover cards is open, and
hides it 500 ms after the last of these ends. `--toggle-bar` flips each bar's mode
at runtime and sends `ExclusiveZoneChange`; a configuration install restores the
configured mode ([Shell ADR 0028](../shell/adr/0028-auto-hiding-bars-and-hover-cards.md)).

A message redraws every surface unless `Message::redraw_scope` (`src/app.rs`)
narrows it. Messages that a frame itself sends (accessibility bounds, blur regions)
must redraw nothing, or drawing never stops.

Bar Surfaces open only after Wayland reports named outputs. The runtime starts
without a surface and reports output added, updated and removed events on its
shell broadcast; `app/wayland_outputs.rs` keeps the connector name of each output
by its `wl_registry` global, skips outputs not named yet, and plans Bar Surfaces
and wallpapers from the names after every change
([ADR 0168](../adr/0168-move-the-layer-shell-runtime-to-exwlshell-0-21.md)). A Bar is a named
configuration and a Bar Surface is its instance on one output; output-specific
behaviour is another named Bar with an `output` target
([Shell ADR 0001](../shell/adr/0001-named-bars-for-output-specific-behavior.md)).
Wayland, not Niri, decides which outputs exist
([Shell ADR 0002](../shell/adr/0002-niri-as-first-compositor-integration.md)).

## Modules and bar layout

A bar has `start`, `center` and `end` zones of module names. Module kinds
(`src/modules.rs`): `airplane-mode`, `battery`, `button`, `clock`, `focused-window`,
`idle-inhibitor`, `keyboard-layout`, `media`, `minimap`, `network`,
`night-light`, `notifications`, `privacy`, `script`, `taskbar`, `tray`, `volume` and `workspaces`. A module
named after a kind infers that kind.

- **Module Data Sources** own one subscription per source (Niri's keyboard
  layouts, UPower, Pulse, MPRIS, Notify summary, Stasis, ...) shared by every
  instance of that kind.
- **Dynamic modules** (workspace buttons, tray items) are children with a
  structural identity separate from configured names
  ([Shell ADR 0019](../shell/adr/0019-structural-module-identities.md)).
- Ordinary modules render through one shared presentation path that handles edge
  orientation, templates and content rotation
  ([Shell ADR 0020](../shell/adr/0020-shared-module-presentation.md)).
- Command-backed modules (`script`, `button`, `command` actions) run explicit
  user commands under `command-policy`: shell form is allowed by default and every
  command has a timeout (default 3000 ms)
  ([Shell ADR 0003](../shell/adr/0003-allow-explicit-shell-commands-by-default.md)).
  A `script` with `stream #true` instead keeps one process, which writes its module's
  text, icon, tooltip, state and value; see
  [Panels and their content](#panels-and-their-content).

Built-in default actions (`src/app/module_graph.rs`): `volume` opens the `audio`
panel, `media` opens `media`, `network` opens its `provider` (default `wifi`),
and `notifications` opens the Center on click and runs `canopa-notify ctl dnd
toggle` on right-click. Configured actions always win.

## Foreground: panels, menus and drawers

The active interactive overlay is the **Foreground**: nothing, a Menu, or a Panel.
It owns the window identity together with interaction state, so stale closes and
replacements cannot affect newer content
([Shell ADR 0008](../shell/adr/0008-model-interactive-overlays-as-foreground.md);
ADR 0007 is superseded).

- Panels present as popovers or edge drawers (`presentation auto|drawer|adaptive`,
  `drawer-mode overlay|push-bar`). Shared chrome and metrics come from
  `canopa-ui::panel`; open and close use a short slide and fade (`animation
  { open-ms 180; close-ms 160 }`), rendered from a captured image of the panel.
  A transition captures the panel once; an entry captures it again only when its
  content may have changed (`Message::may_change_panel`, or a widget that asked to
  be redrawn), so data that arrives during the entry shows at once
  ([Shell ADR 0014](../shell/adr/0014-share-panel-chrome-and-bound-transition-lifetime.md)).
- The first click outside an overlay dismisses it without reaching the window
  underneath ([Shell ADR 0015](../shell/adr/0015-dismiss-foreground-on-outside-click.md)).
- Panel Menus (`menus { menu "NAME" { ... } }`) hold items or a `source`
  (`installed-apps` or `launcher`). Icons are prepared off the UI thread with a
  bounded cache ([Shell ADR 0013](../shell/adr/0013-prepare-panel-menu-icons-off-the-ui-thread.md)).
- `canopa-shell --dmenu` sends entries to the running instance, which shows them
  in a Panel Menu and returns the selection over IPC
  ([Shell ADR 0004](../shell/adr/0004-broker-dmenu-selection-through-running-instance.md),
  [ADR 0005](../shell/adr/0005-rich-dmenu-input-uses-json-lines.md)).
- Tray menus (DBusMenu) and taskbar application menus use the same menu popup.

## Panels and their content

A rich panel draws declarative content; the Shell's panel code owns rendering,
focus, sizing and input ([panel-protocol.md](panel-protocol.md)). Whoever makes the
content holds one end of a **link** (`src/panels/link.rs`) and runs on its own
task; the app holds the other end. The link carries the latest content, with its
pictures decoded, and the person's events. Dropping either end stops the other.

| Name | Owner | Follows |
| --- | --- | --- |
| `wifi` | `src/panels/wifi.rs` | NetworkManager, else iwd (`canopa-services`) |
| `audio` | `src/panels/audio.rs` | libpulse |
| `media` | `src/panels/media.rs` | The `media` module's source |
| `bluetooth` | `src/panels/bluetooth.rs` | BlueZ, through the source Quick settings reads |
| `power` | `src/panels/power.rs` | The backlight and power profile readings of Quick settings |
| `privacy` | `src/panels/privacy.rs` | The `privacy` module's source |
| `notifications` | `src/panels/notifications.rs` | Notify's control socket (`canopa-notify-client`) |
| a streaming module's | `src/external_panel/process.rs` | The module's own process |
| a `panel-providers` entry | `src/external_panel/process.rs` | A process per open panel |

`PanelCatalog` resolves a name in the order declared provider, streaming module,
built-in.

- **First frame.** `src/app/panels.rs` runs a built-in panel from the start when
  the bar or Quick settings can open it, and a streaming module's process while the
  module is on a bar. Their content is ready before the click, and the panel opens
  with it. Other panels start when they open and end when they close; one that has
  nothing to show after 2 seconds opens with a failure.
- **What only an open panel does.** A panel learns that it opened and closed. A
  Wi-Fi scan, Bluetooth discovery and pairing, and errors belong to the open panel
  and end with it.
- **Wi-Fi.** `src/panels/wifi/session.rs` holds expanded rows, the background scan
  and the join in progress. Closing the panel drops a join; a pending NetworkManager
  profile call is then rolled back by its own cleanup task in `canopa-services`,
  bounded to 30 s for the call and 2 s for the rollback. Backend changes wait while
  a row's field is open, so a submission never meets newer content. The host keeps
  typed text in the snapshot, out of `Debug` and logs, until Enter or the submit
  action sends it once. NetworkManager status is never paired with iwd control
  ([Shell ADR 0009](../shell/adr/0009-bundle-wifi-control-with-network-status-integration.md)).
- **Lists.** Items with a `symbol` are compact list rows
  (`src/app/canopa_panel/list_row.rs`). While a row is open the panel holds its
  height (`canopa_panel/steady.rs`) and the list scrolls to the row.
- **Processes.** A module's process restarts 5 s after it stops, or at once when its
  panel opens. When a link drops, the process's standard input closes, and its
  process group is killed 3 s later if it has not exited.

Why the panels moved into the Shell, and what stays a process, is
[Shell ADR 0036](../shell/adr/0036-built-in-panels-in-the-shell.md). The behaviour
of the audio and media panels is in
[Shell ADR 0016](../shell/adr/0016-audio-device-panel-provider.md) and
[ADR 0018](../shell/adr/0018-mpris-media-controls.md), with artwork and position in
[ADR 0035](../shell/adr/0035-media-artwork-and-position.md). The reference for
writing a program is
[external-panel-providers.md](../shell/external-panel-providers.md).

Quick settings also has in-process controls (`src/app/quick_toggles.rs`): the
Wi-Fi radio switch (NetworkManager or iwd, through
`canopa_services::network::set_wifi_enabled`), the Bluetooth switch (BlueZ),
airplane mode (rfkill), Night light (`org.canopa.NightLight`), the Sound card and the brightness slider. A refused
switch is shown in its row until the next status reading. The network source
(`src/dbus/networkmanager.rs`) merges the network status with rfkill, so the
`network` and `airplane-mode` modules read one state. A panel opened from
Quick settings keeps its edge of the screen and returns focus to its row.

## Compositor integration

`NiriState` holds workspaces, windows, the focused window, overview visibility,
output sizes and window layout positions, in the shape of Niri's IPC types.
`src/wayland_windows.rs` fills it from Wayland protocols on every compositor, on
a thread with its own Wayland connection
([ADR 0164](../adr/0164-companions-on-any-wayland-compositor.md),
[ADR 0165](../adr/0165-read-niri-through-a-wayland-extension.md)):

- `ext-workspace-v1` for workspaces, `wlr-foreign-toplevel-management-v1` for
  windows and their parents, `xdg-output` for each output's logical size.
- On the Canopa compositor, `canopa-niri-v1` (bindings from the
  `canopa-niri-protocol` crate of the `kevinard/niri` fork, pinned with
  `niri-ipc` in the root `Cargo.toml`) adds Niri's window and workspace ids,
  which workspace holds a window, its scrolling-layout place, sizes and tile
  position, the focused workspace, each workspace's active window, the overview
  state, text typed in the overview and workspace label clicks
  (`Source::Niri`). Windows and workspaces wait out of the snapshot until their
  extension object has reported.
- Elsewhere (`Source::Wayland`), ids are the Shell's own, workspaces are numbered
  per output in coordinate order, the focused workspace is the active one on the
  focused window's output, and windows have no workspace or layout position.

Each completed change becomes a full snapshot; overview typing and label clicks
follow it as their own events. The Shell no longer reads Niri's IPC event stream.

`command::compositor_action` focuses and closes windows and switches workspaces
through the protocols, by the snapshot's ids. Log out sends `Action::Quit` over
Niri's socket in a Niri session and ends the logind session elsewhere. Other
actions go over Niri's socket, whose ids the extension's match, and fail as
unsupported without it. Consumers:

- `workspaces`, `focused-window`, `minimap` and `taskbar` modules;
- the launcher's open-windows source and the overview action (`niri msg action
  toggle-overview`);
- application launches through `Action::Spawn`, and focus through
  `Action::FocusWindow`.

Without the extension, including on stock Niri, the minimap is unavailable,
workspace cards list no windows, and window session restore, workspace
templates, the workspace menu and the overview are off (`NiriState::has_niri`).
Features that need the fork (the Shell degrades without them):

- `canopa-niri-v1` itself, above.
- Overview typing: text typed in the overview opens the Applications
  launcher with that text. Upstream Niri's `focus-on-type-in-overview` layer
  rule, set for the bar in `packaging/niri/defaults.kdl`, gives the first key to
  the bar, which turns text keys into the launcher query while the overview is
  open (`App::overview_typed_text`).
- `Action::SpawnPlaced`: window session restore (`windows { restore #true; }`)
  and workspace templates (`--open-template NAME`) start applications at a given
  workspace, column and width (`src/app/session_restore.rs`, record in
  `$XDG_STATE_HOME/canopa/shell/windows.json`).
- `org.canopa.Niri.WindowPreview1` on the session bus: hover card thumbnails,
  through the same `canopa-services` client used by the portal window pickers.

Log out (`session "log-out"`, `PanelAction::Compositor`) sends `Action::Quit` with
`skip_confirmation` over Niri's socket from the default Power menu, as
`toggle-overview` sends `ToggleOverview`; the Shell never runs a `niri` executable.
Without Niri, log out asks logind to terminate the session.

## Taskbar

The taskbar (`src/modules/taskbar.rs`, `src/app/taskbar.rs`) shows pinned
applications, then other running applications in screen order (output, workspace,
column, tile; floating windows after columns). A click focuses an application or
cycles its windows in that order; middle-click launches a new instance; right-click
opens an application menu with Open or New window, the desktop file's actions and
Pin or Unpin; window management stays in the compositor's titlebars.

Hover cards (`src/app/hover_card.rs`, `src/surface/hover_card.rs`) are tooltips
with interactive content, opened after the tooltip dwell in the tooltip's
layer surface: a running taskbar application's windows, and a workspace
indicator's columns drawn with the minimap's strip layout (`draw_strip`). A card is
centered on its module's measured bounds, stays while the pointer moves into it,
closes 300 ms after the pointer leaves both, and is rebuilt in place when Niri
reports changes or thumbnails arrive. Clicks send `FocusWindow` or `CloseWindow`
over the Niri socket
([Shell ADR 0028](../shell/adr/0028-auto-hiding-bars-and-hover-cards.md)).

While Niri's overview is open, the taskbar shows running
applications with a neutral marker and the compositor highlights the preview
selection. Pins changed from the bar are Shell state, stored as edits to each
taskbar's configured `pinned` list in `$XDG_STATE_HOME/canopa/shell/taskbar-pins.json`;
the Shell never rewrites the KDL file
([Shell ADR 0026](../shell/adr/0026-taskbar-menus-and-saved-pins.md)).

## Application launches

`launch "program" args...` actions, desktop entries and launcher results are
handed to the session, not run as bounded commands
([Shell ADR 0012](../shell/adr/0012-session-owned-application-launches.md)):

- With a Niri socket, the Shell asks Niri to spawn `canopa-shell --app-scope ID --
  PROGRAM...`. The helper moves itself into `app-canopa-<desktop id>-<random>.scope`
  and execs the program, so applications survive a Shell restart and get their own
  systemd scope. Without a systemd user manager the scope step is skipped.
- Applications started from the launcher, the taskbar and menus also pass
  `--watch LAUNCH`. The Shell (`src/app/launches.rs`) marks them as starting until
  their window opens or ten seconds pass; the helper adopts the application as a
  subreaper meanwhile and sends `launch-ended` over the control socket if it exits
  first ([Shell ADR 0033](../shell/adr/0033-show-starting-applications.md)).
- Without a Niri socket, `systemd-run --user --scope` is used.
- Desktop entries launch through GIO (`gio launch`); `DBusActivatable` entries get
  `org.freedesktop.Application.Activate` or `Open` directly. A failed handoff is
  reported and never retried through another launcher.

Niri's activation tokens shape focus on launch: a `Spawn` creates an external
token (without the urgent-only marker, so the new window takes focus) that lives
10 seconds. Niri accepts an input serial only if it is no older than the last
keyboard or pointer enter. The Shell asks for a token on the surface the user
just used (the launcher or panel), without an app id; the runtime gives it the
serial of the latest button, touch or key event only if that input reached this
surface, so the token is empty of a serial otherwise. Callers wait at most one
second for it.

## Launcher

The launcher is the `launcher` Panel Menu source used by the default Applications
menu ([Shell ADR 0023](../shell/adr/0023-unified-launcher-providers.md)). It
introduces no new window or placement: the Panel Menu and Foreground own those.

- **Session model.** A launcher session has an identity, a query generation and
  displayed result revisions. Asynchronous results must match the current session
  and query; configuration changes and dismissal retire them. In-process sources
  debounce 100 ms, process-backed sources 250 ms.
- **Sources** (`src/launcher/`): applications (`canopa-apps`), open windows (Niri),
  file and folder names, desktop controls (open a panel), session actions
  (logind `Can*`), Settings pages (`canopa-settings pages`, opened through
  `org.canopa.Settings` `OpenPage`), calculator, emoji and symbols, clipboard
  history and snippets, and extensions. Scoped keywords (`apps`, `files`,
  `recent`, `windows`, `settings`, `clip`, `snip`, `emoji`, `symbol`, `=`, `>`) restrict a query.
  A Web search row stands in when every source has answered and none matched.
- **Files.** A blocking worker scans the configured roots (default `~`) without
  following symlinks, crossing devices or listing hidden entries, bounded by
  `max-paths` (default 100,000) and 10 s. The index is kept across opens and
  refreshed every minute while the launcher is open. It is a name index, not
  content search.
- **Recent files** (`recent`) come from `canopa_file::recent`, the reader Files uses.
- **Commands** (`>`). `src/launcher/commands.rs` turns the text into one row whose
  actions launch `sh -c`, in a terminal or directly. The scope has no background
  source, so typing never starts anything.
- **Calculator.** A closed local grammar validates arithmetic and unit conversions,
  then `qalc` evaluates them with personal definitions, currencies and network
  updates disabled and bounded time and output.
- **File actions.** Open with (GIO MIME recommendations first), Reveal
  (`org.freedesktop.FileManager1.ShowItems`), Quick Look (`canopa-files
  --quick-look`) and Copy path. Local file URIs keep the original Unix path bytes.
- **Extensions.** Configured executables receive one routed query per debounced
  input as version-1 JSON lines on stdin and return bounded typed results (open,
  copy, launch, open URL). Each query runs in its own process group, cancelled when
  the query changes. The bundled Web and Date/time extensions are executable modes
  of `canopa-shell` (`--launcher-extension`) using the same contract.
- **History.** Selected applications and files are ranked by a private, bounded
  recent/frequent history (`$XDG_STATE_HOME/canopa/shell/launcher-history.json`).
  Query text is never stored. `history #false` disables it.
- **Preferences** (`crates/canopa-launcher`): `$XDG_CONFIG_HOME/canopa/launcher.json`
  holds extension enablement and keywords, the web search template, search
  shortcuts, pins and aliases. Shell and Settings take the same owner-only lock,
  reread before a field-level edit and publish atomically; the Shell rereads the
  file off-thread when it changes and keeps the last valid snapshot. The Shell also
  writes a read-only extension catalog
  (`$XDG_STATE_HOME/canopa/shell/launcher-extensions.json`) for Settings.
- **Clipboard.** When recording is turned on (off by default), the Shell runs
  separate bounded `wl-paste --watch` subscriptions for text and, if enabled,
  images. History (up to 64 entries) lives in memory only; saved snippets and the
  options persist in `$XDG_STATE_HOME/canopa/shell/clipboard.json`. Selecting an
  image hands its original bytes and MIME type to `wl-copy`.

## Device keys and OSD

Device keys are typed IPC requests from `canopa-shell volume|microphone|brightness|keyboard-backlight|media ...`,
bound in `packaging/niri/defaults.kdl`
([Shell ADR 0025](../shell/adr/0025-device-keys-and-on-screen-display.md)). The
actions live in the library (`src/device_keys.rs`) and use `canopa-services`:

- volume through the Pulse protocol (raise caps the loudest channel at 100 % and
  unmutes);
- display brightness through logind `SetBrightness` with perceptual steps and a
  1 % floor; keyboard backlights through logind on `*::kbd_backlight` LEDs;
- media through `org.canopa.Shell.Media`, so keys, bar and panel agree on the
  selected player.

When no Shell owns the socket, the command performs the action itself without an
OSD. The OSD is a passive overlay surface on Niri's focused output with one
indicator at a time (default timeout 1500 ms, configurable under `osd`). It also
follows outside changes from event sources (Pulse default devices,
`actual_brightness`, `brightness_hw_changed`) without polling; the first reading is
a baseline, so nothing shows at login. It has its own AccessKit live region.

## Session actions

`session "suspend|hibernate|reboot|power-off"` calls the logind Manager on the
system bus with interactive authorization, through `canopa_services::logind`
([Shell ADR 0024](../shell/adr/0024-session-actions-through-logind.md)). Items whose
`Can*` answer is `no` or `na` are hidden; Hibernate needs a definite `yes`. Reboot
and Power off open confirmation menus that list blocking inhibitors. Failures are
reported through the notice service.

## Notifications integration

- **Summary.** All `notifications` module instances share one
  `canopa-notify-client` `SummarySubscription` on Notify's control socket. It
  carries the attention count, DND state and reason, and the suppression state; the
  Shell never reads notification history. While Notify is absent the
  Shell waits for the socket to be created, with a retry that backs off from one
  second to one minute, then replaces its state from a fresh snapshot.
- **Center.** The `notifications` panel holds one `CenterSession` of
  `canopa-notify-client` on Notify's control socket: Notify sends the content of the
  view after each change, and the Shell sends back what the person does. The Shell
  sizes it 480 logical pixels wide and full height. While Notify is absent it says
  so and connects again by itself. Center actions that ask for an activation token get one from
  the Shell's own input serial and surface (see [notify.md](notify.md)).
- **Notices.** `src/notice.rs` is one long-lived session-bus client of
  `org.freedesktop.Notifications` with one slot per purpose (configuration error,
  failed session action). It never D-Bus-activates a server; it waits for the name
  to appear and re-sends current notices to a restarted server.

## Other integrations

| Feature | Owner in the Shell | External service |
| --- | --- | --- |
| Tray | `src/dbus/sni_watcher.rs`, `src/dbus/sni/` | Owns `org.kde.StatusNotifierWatcher` while a `tray` module is placed; DBusMenu for menus |
| Network status | `network` module, `canopa-services` network bundle | NetworkManager, or networkd for status |
| Battery | `battery` module, `canopa-widgets` | UPower |
| Volume | `volume` module | Pulse protocol, event-driven ([Shell ADR 0022](../shell/adr/0022-event-driven-volume-observation.md)) |
| Media | `src/media.rs` exports `org.canopa.Shell.Media` at `/org/canopa/Shell/Media` | MPRIS 2 players |
| Recording indicators | `src/privacy.rs`; `src/niri_events.rs` | PipeWire and `/dev/video*` through `canopa_services::recording`; Niri's screen recordings ([Shell ADR 0034](../shell/adr/0034-show-who-records.md)) |
| Idle inhibitor | `idle-inhibitor` module | `org.freedesktop.ScreenSaver.Inhibit` and `zwp_idle_inhibit_manager_v1` per bar surface, or `canopa-idle toggle` with `backend "stasis"` ([Shell ADR 0017](../shell/adr/0017-manual-idle-inhibitor.md)) |
| Night light | `night-light` module | `canopa-night-light` ([session.md](session.md#night-light)) |
| Lock | Quick settings `session-lock` and `canopa-shell lock` run `canopa-lock`; `canopa-shell lock --swaylock` execs Swaylock | See [session.md](session.md) |

Runtime diagnostics go through `tracing` to stderr (journal); `RUST_LOG` raises
detail and `CANOPA_SHELL_PERF=1` adds periodic performance summaries. Logs never
include user content such as window titles, commands or search text
([Shell ADR 0006](../shell/adr/0006-use-tracing-for-runtime-diagnostics.md)).
Bars, panels and the OSD expose AccessKit trees over AT-SPI.

## Wallpaper

The Shell owns the desktop and lock-image selection made through the Wallpaper
portal. It is separate from `canopa-wallpaper` in `canopa-session`, which has its own
configuration and outputs (see [session.md](session.md)).

- D-Bus: `org.canopa.Shell.Wallpaper`, interface `org.canopa.Shell.Wallpaper1` at
  `/org/canopa/Shell/Wallpaper` (`src/wallpaper/runtime.rs`). `Apply` takes a PNG
  descriptor and a destination mask (1 desktop, 2 lock image, 3 both); the
  `Destinations` property offers the lock image only when `canopa-lock` or
  `swaylock` is installed; `canopa-lock` reads it from the store. The portal backend in `crates/canopa-portal` calls it after the user
  accepts a preview.
- Store: canonical PNGs named by SHA-256 plus an atomic versioned `selection.json`
  in `$XDG_STATE_HOME/canopa/shell/wallpaper/`, all under one file lock. Input is
  bounded (128 MiB PNG, 16,384 pixels per side, 64 Mi pixels).
- Surfaces: while a desktop image is selected, one `background`-layer surface per
  output (`canopa-shell-wallpaper`; Niri's `place-within-backdrop` rule keeps it
  behind the overview). When a new wallpaper surface is configured, bars on the
  `background` layer of that output are recreated so they stack above it.
- `canopa-shell lock` execs `canopa-lock`. With `--swaylock` it opens the lock
  image under the state lock and execs `swaylock --image /proc/self/fd/N`; if the
  selection is unreadable or its lock is busy, it starts Swaylock without an image
  rather than waiting.

## State files

| Path | Contents |
| --- | --- |
| `$XDG_STATE_HOME/canopa/shell/taskbar-pins.json` | Pins changed from the bar |
| `$XDG_STATE_HOME/canopa/shell/windows.json` | Window session record |
| `$XDG_STATE_HOME/canopa/shell/launcher-history.json` | Launcher ranking history |
| `$XDG_STATE_HOME/canopa/shell/launcher-extensions.json` | Extension catalog for Settings |
| `$XDG_STATE_HOME/canopa/shell/clipboard.json` | Clipboard options and snippets |
| `$XDG_STATE_HOME/canopa/shell/wallpaper/` | Wallpaper images and selection |
| `$XDG_CONFIG_HOME/canopa/launcher.json` | Launcher preferences (shared with Settings) |

## Design decisions

**Shell owns wallpaper images and surfaces.** Writing GNOME preferences would not
change the Niri desktop or the Swaylock image, so the Shell owns the
portal-selected images independently of bar configuration and draws its own
background surfaces. Images are copied from the caller's descriptor into a
content-addressed store before publication, so no caller path is kept and an
in-progress locker cannot lose its image. Consequence: compositor bindings and
custom lockers must opt into `canopa-shell lock` to use the lock image, and the
Wallpaper portal depends on a running Shell.

**Launcher file actions reuse their owners.** Reveal uses the standard
FileManager1 interface and Quick Look is a Files activation intent
(`canopa-files --quick-look PATH_OR_URI`); the Shell adds no preview renderer or
placement. Settings shortcuts launch `canopa-settings` pages. Consequence: Quick
Look needs Canopa Files, and an older Files owner may refuse the intent rather than
start a second runtime.

**Launcher preferences are a shared library, not a service.** `canopa-launcher`
holds the preference and catalog schemas and the locked atomic store; Shell owns
searching, extension processes and presentation, and Settings edits preferences.
Settings never installs or runs discovered extension code: executable extensions
stay in the Shell's KDL configuration. Bundled Web and Date/time providers are
Shell executable modes using the ordinary extension contract, so no network
request happens during matching. Consequence: configured keywords win over bundled
defaults, and conflicts are shown rather than resolved silently.

**Clipboard history is Shell-owned and opt-in.** Capture, in-memory history and
thumbnails stay in the Shell; only options and explicitly saved snippets are
persisted. Image capture is a separate opt-in that depends on recording, and
offers marked sensitive are ignored. Consequence: history does not survive a Shell
restart.

**The notifications module reads a summary, never history.** A small client crate
carries a bounded summary stream so the bar does not depend on Notify's storage or
policy, and Notify keeps delivering banners while the Shell is stopped. Each
process restarts independently. Consequence: an open Center starts again from its
first page when Notify restarts; actions are not replayed.

## Known limitations

- Window previews, overview typing and window session restore need the Niri fork.
- Without the Canopa compositor, the taskbar orders windows as the compositor lists them, not by workspace.
- Window session restore does not restore stacked columns after their first window or dialogs.
- The launcher's file search is a name index refreshed every minute; content search needs the example LocalSearch extension.
- External monitor brightness (DDC/CI) is not controlled by the brightness keys.
