# Canopa Shell

Canopa Shell draws the desktop's bar, its panels and menus, the
[Applications launcher](launcher.md), the taskbar, the on-screen display for device
keys and the Notification Center. It runs as `canopa-shell.service` in the Canopa
session (see [installation](installation.md)), and on other Wayland compositors
with layer-shell (see [Other compositors](#other-compositors)).

Everything here can be changed in the `shell` block of `~/.config/canopa/config.kdl`,
and the bar layout on the Settings **Widgets** page. The
[configuration reference](configuration.md#shell) lists every key. Saved changes
apply in about half a second; `canopa-shell reload` applies them at once and reports
the result. An invalid file never stops the Shell: it keeps the last working
configuration, shows a red badge on the bar and a notification naming the line, and
applies the next valid save.

## The bar

The default bar is a 64-pixel rounded frame on the left edge of every output, 12
pixels from the left and top screen edges and 16 from the bottom, where it lines up
with the windows (76 pixels reserved from windows; the compositor adds the same gap
beside the rail as between windows). From top to bottom:

| Zone | Modules |
| --- | --- |
| start | **Search** (opens Applications), **Overview** (Niri's overview), workspaces, then the taskbar after a short break |
| end | tray, recordings, network, volume, battery, notifications, clock |

Clicking the empty bar opens Quick settings. Every button has a tooltip and an
accessible name, and the button whose panel is open is highlighted.

To move the bar, edit its `edge`, or add more bars for other outputs:

```kdl
shell {
    bar "main" {
        edge "top"
        modules {
            start "launcher" "workspaces"
            center "focused-window"
            end "tray" "network" "volume" "battery" "notifications" "clock"
        }
    }
}
```

### Hiding the bar

With `visibility "auto-hide"` the bar gives its space to windows and waits out of
view. Touch its screen edge with the pointer and it slides in over the windows; it
slides away half a second after the pointer leaves, but stays while one of its
panels, menus, tooltips or hover cards is open, while a button is held on it, or
while it has keyboard focus. A panel opened by a shortcut brings the bar along.
With reduced motion the bar appears and disappears without sliding.

```kdl
bar "main" {
    visibility "auto-hide"
}
```

**Super+B** (`canopa-shell --toggle-bar`) switches every bar between staying on
screen and hiding automatically. The switch lasts until the configuration is reloaded
or the Shell restarts. In Settings, **Widgets** > **Bar** > **Hide automatically** saves
the choice. An auto-hiding bar needs layer `top` (the default) or `overlay`.

A `shell` block builds on the embedded layout in
[`default.kdl`](../crates/canopa-shell/config/default.kdl) (installed as
`/usr/share/canopa-shell/default.kdl`). Declaring a `bar` replaces the default bars;
a module or menu replaces the default with the same name, and the others stay.

### Modules

| Module | What it shows and does |
| --- | --- |
| `workspaces` | One pill per Niri workspace: accent for the focused one, filled when occupied, faint when empty, and tinted and outlined in the warning color while one of its windows asks for attention. Click or scroll to switch; right-click for **Rename…** (a prompt; **Use the numbered name** clears it) and **Move up** / **Move down**. A named workspace stays, even when empty, until Niri restarts; a name another workspace already has is ignored. Name workspaces in Niri's configuration to keep them across restarts. Labels and icons per workspace with `workspace N { label; icon; }`. Hover a pill for its card (see [Workspace cards](#workspace-cards)). |
| `taskbar` | Pinned applications, then, after a short divider, the other running ones in screen order (see [Taskbar](#taskbar)). |
| `minimap` | Optional map of the active workspace's scrolling strip, drawn like the workspace cards. Each column is divided into its stacked windows; a tabbed column shows its front window under a row of marks, one per tab. The focused window uses the accent, the viewport is outlined when part of the strip lies offscreen, and pinned columns sit apart in an accent-tinted tray with a rail along the edge they are pinned to. Click a window or a tab's mark to focus it, or scroll over the map to move between columns. |
| `focused-window` | Icon and title of the focused window, shortened in the middle to 50 characters (`max-length`). The tooltip has the full title. |
| `tray` | StatusNotifierItem icons. Click activates, right-click opens the item's menu. The Shell owns `org.kde.StatusNotifierWatcher` while a tray is placed. |
| `network` | The primary connection: Ethernet while it carries traffic, else Wi-Fi with its signal (0 to 4 bars), Wi-Fi off or airplane mode. A dot marks a connection without internet or behind a sign-in page, a shield an active VPN, and the icon pulses while Wi-Fi connects (still under reduced motion). The tooltip says it in words, leading with what the icon shows: **Ethernet, connected** or **Wi-Fi, Home, strong signal**. Hidden while network status is unavailable. |
| `airplane-mode` | **Airplane mode** switch for Quick settings: turns every radio off through rfkill. Hidden on machines without radios. |
| `night-light` | **Night light** switch for Quick settings: makes the displays warmer, and says until when. Hidden when no display can change its colors. See [Night light](session-tools.md#night-light). |
| `volume` | Default output level. Scroll to change it by `step` (5%). |
| `battery` | Charge and charging state from UPower; shown only when a battery is present. Turns critical at 15%. The tooltip adds the time until empty or full when UPower has an estimate (see [Low battery](#low-battery)). |
| `notifications` | Bell with the count of notifications that still need attention. Click opens the Notification Center; right-click toggles Do Not Disturb. `?` means Notify is unreachable. |
| `clock` | Time, and date in expanded views. Click opens a calendar that starts weeks on the region's first weekday, with the coming week's events from local calendars above the month (see [Calendar agenda](#calendar-agenda)). |
| `privacy` | Who records right now: an icon each for the screen, a camera and the microphone. Hidden otherwise. The tooltip names the applications; click for the list (see [Recording indicators](#recording-indicators)). |
| `media` | The selected media player; hidden when none is open (see [Media](#media)). |
| `idle-inhibitor` | **Keep awake**: prevents idle actions while on, even with no display connected. Starts off at every login. |
| `keyboard-layout` | The active keyboard layout as its code (`FR`), with the full name in the tooltip. Click or scroll down for the next layout, scroll up for the previous one. Hidden with a single layout, and on compositors other than Niri. Not on the default bar: add it to a zone when you type with several layouts. |
| `script` | The output of a command, rerun every `interval` seconds. |
| `button` | A label or icon with your own actions. |

The default network, volume and battery icons form one status group that opens
Quick settings. Add the `system` button for a separate Quick settings button.

#### Recording indicators

An icon appears within a second when a program starts to record, and leaves when it
stops. Click it to see which application it is and since when. **Sound…** opens the
Sound page of Settings. **Stop** ends a screen recording, on Niri.

- The microphone and the camera are seen through PipeWire on every compositor. A
  camera that a program opens itself, as browsers do, is seen too, for as long as the
  program holds it open.
- Level meters, such as the one in Settings, and recordings of what the speakers play
  don't count.
- Recordings of the screen that don't go through PipeWire are seen on Niri only. Single
  screenshots don't count.
- A program that reads the sound card without PipeWire is not seen.

Text uses 12 logical pixels and icons 20 by default; bar `style` and segment styles
override them. Icon names starting with `canopa:` (such as `canopa:lock`,
`canopa:search`, `canopa:bell`) select monochrome icons built into the Shell.
Standalone Nerd Font glyphs use `Symbols Nerd Font Mono` when it is installed.

### Low battery

While a bar shows the `battery` module, as the default one does, the Shell sends one
notification when the battery is low and one when it is almost empty, with the charge
and the time left. They follow UPower's levels (`PercentageLow` and
`PercentageCritical` in `/etc/UPower/UPower.conf`). The second one stays on screen.
Plugging in removes them, and the next discharge warns again.

### Taskbar

The taskbar shows the desktop files listed in `pinned`, then the other open
applications in screen order (by workspace, then column), grouped by desktop file.
A dot on the bar's edge marks a running application, a short pill several windows,
and a long pill in the accent color the focused one. A short divider sets the pinned
applications apart; `divider #false` on the taskbar module removes it.
An application you just started shows a moving dash until its window opens, for up
to ten seconds. If it exits with an error before that, a notification says so and
offers **Try again**.

- **Click** focuses the application's most recent window, or launches it. Click
  again to cycle through its windows from left to right.
- **Middle-click** starts another instance.
- **Right-click** opens the application menu, headed by the application's name:
  Open (or New window while it runs),
  the desktop file's own actions, **Pin to taskbar** / **Unpin from taskbar**, and
  **Quit** in the danger tone while it runs (**Quit · close N windows** with several), which asks
  each of its windows to close (applications still confirm unsaved work). Window sizes, tabs, floating and column pins live
  in the window titlebars; a single window closes from the hover card.
- **Hover** a running application to see its windows in screen order, each with a
  thumbnail, its title and its workspace (or **Scratchpad** for a window in the
  scratchpad); the focused one is highlighted. Click a window to focus it, or its
  **×** to close it. The card stays while you move the pointer into it and closes
  shortly after the pointer leaves both. Moving to another application switches
  cards at once. Up to eight windows are listed, then a count of the rest; a window
  titled like its application shows where it is instead. A single window is shown
  as a large thumbnail in the window's own shape, the card as wide as it, captioned
  with its title (unless
  it only repeats the application's name) and workspace, with **×** beside
  the application's name. An
  application with no open window shows its name instead.
  `tooltip #false` on the taskbar module turns the card off.

Pins changed from the menu are saved in `$XDG_STATE_HOME/canopa/shell/taskbar-pins.json`
as changes to the configured list, so later additions to `pinned` still appear.

```kdl
modules {
    module "taskbar" {
        pinned "org.canopa.Files.desktop" "firefox.desktop" "org.canopa.Settings.desktop"
    }
}
```

Launched applications each run in their own systemd user scope,
`app-canopa-<desktop id>-<random>.scope`.

### Workspace cards

Hovering a workspace pill shows that workspace's columns drawn to scale, like the
`minimap` module: stacked windows share their column, a tabbed column shows its
front window under a mark for each tab, the focused window has an
accent ring, a frame always outlines the part on screen (every window the screen shows,
measured when the card opens, so it follows a resized or rescaled output; a window
scrolled under a side bar counts as off screen), and
pinned columns sit apart in the same tinted tray with a rail along their pinned
edge, and a pin badge on their top window when it has room. Each window shows its
live thumbnail, or its application's icon until the thumbnail arrives, and
each column is captioned below the strip by its window's application icon and
window title (the front window's in a tabbed column; the focused window's in bold), with the application's name on a
second line when the title says more; a title too long for one line takes both. Floating windows are counted below the strip. Click a window to focus it; Niri switches to
its workspace. An empty workspace says **Empty**. `tooltip #false` on the
workspaces module turns the cards off.

## Calendar agenda

The calendar is headed with today's date; where weeks start on Monday, the ISO
week number follows the month's name. Above the month, the calendar lists the
next four events (and the rest of the last day listed) under their days' names
and dates, and counts the others of the coming week; an event that runs past
midnight ends "next day"; an event under way or starting within
the hour leads with **Now** or **In N min** in the accent color. Days with
events carry a dot; choosing a day lists that day's events instead, and choosing
it again returns to what is coming. The
agenda reads iCalendar files that are already on this computer, six weeks ahead
at most, and never writes them or goes online:

- Evolution's local calendars, `$XDG_DATA_HOME/evolution/calendar/*/calendar.ics`
  (GNOME Calendar's on-this-computer calendar is one of them);
- vdir folders such as vdirsyncer and khal keep, `$XDG_DATA_HOME/calendars/**/*.ics`.

One-off, all-day and repeating events (daily, weekly by weekday, monthly and
yearly, with an interval, a count or an end date) are shown; cancelled events
are not. Times with a time zone name are read as local time. The files are
reread every minute. Without any calendar file, the calendar shows no agenda.

## Quick settings

Quick settings is the bar's panel. By default it opens in a 448-pixel side drawer
and contains:

- **Wi-Fi**, whenever the machine has a Wi-Fi device, with NetworkManager or
  iwd alike. It describes Wi-Fi alone: the network (**Home**), **Off**, **Not
  connected**, **Connecting to Home**, or **Off** (also during airplane mode,
  which the Airplane tile and the bar icon say). The switch turns the radio on or off; a refused switch says why in
  the row, beside the switch, until the next click or a few seconds pass. The chevron opens the Wi-Fi panel. A machine with only
  Ethernet shows an **Ethernet** row without a switch.
- **Bluetooth** and **Airplane mode**: two tiles side by side when the Bluetooth
  service reports its switch, otherwise full rows. Bluetooth appears only with
  an adapter. Airplane mode turns every
  radio off; it appears only when the machine has radios of two kinds or more
  (with Wi-Fi alone, its switch is Wi-Fi's) and says nothing but its switch
  unless a switch was refused. Airplane mode means every radio is blocked:
  turning Wi-Fi back on while it is on ends it (as on Windows), and turning it
  off restores the radios that were on before it began, not every radio.
- **Do Not Disturb** and **Keep awake** tiles. A tile that is on is filled with
  the accent, with dark text.
- **Sound**: the default output with a **Volume** slider and mute button.
- **Power & display**: battery charge, the time left and, with a built-in
  backlight, a **Brightness** slider. Hidden when the machine has no battery,
  backlight or power profiles.
- Media, while a player is open: its artwork, title and artist, **Previous**,
  **Play**/**Pause** and **Next**, and a slider to move along the track. The rest
  of the card opens **Media**.
- A footer with **Lock**, **Suspend** and **Power** (Hibernate, Log out…,
  Reboot… and Power off…).

Tab and Shift+Tab move between cards and Enter activates them. **Back** in a panel
returns to Quick settings, with focus on the row that opened it, at the same
edge of the screen. Edit the bar's `panel { start …; center …; end …; }` to
change the contents; `session-hibernate`, `session-logout`, `session-reboot` and
`session-poweroff` are ready-made buttons for one-click access.

### Panel presentation

| `presentation` | Behavior |
| --- | --- |
| `"adaptive"` (shipped) | Quick settings, the launcher and providers open in a side drawer; single module details, such as Calendar, open in a popover beside the module. |
| `"drawer"` | Every panel opens in a full-height drawer. |
| `"auto"` (default when omitted) | Content-sized panels. |

`drawer-mode "overlay"` keeps the bar at the edge and opens the drawer beside it;
`"push-bar"` opens the drawer at the edge and moves the bar inward. Both overlay
windows without resizing them, and apply to left and right bars. Remove `height` and
`max-height` to let a drawer fill the screen height. Panels slide and fade in
(`animation { open-ms 240; close-ms 150; }`; `0` disables a transition, as does
`appearance { reduced-motion #true; }`). Escape clears an active search, then closes
the panel.

## Panels

Panels are opened by modules, Quick settings, the launcher, or any action with
`open-provider "NAME"`. A provider you configure with the same name replaces the
built-in one.

| Provider | Opened by | Program |
| --- | --- | --- |
| `wifi` | network module, Wi-Fi tile | `canopa-wifi-provider` |
| `audio` | volume module, Sound card | `canopa-audio-provider` |
| `media` | media module | `canopa-media-provider` |
| `bluetooth` | Bluetooth tile | `canopa-shell --hardware-panel bluetooth` |
| `power` | Power & display card | `canopa-shell --hardware-panel power` |
| `privacy` | privacy module | `canopa-shell --hardware-panel privacy` |
| `notifications` | notifications module | `canopa-notify panel-provider` |

The provider programs must be installed beside `canopa-shell` or on `PATH`; the
packages and the updater install them together.

### Wi-Fi

One single-line row per network, all the same height: its signal, its name
followed by its state in muted text (**Home · Connected**, **Atelier · Saved**,
**Cafe Lumen · Connecting…**; a long name shortens its state first, then ends
in an ellipsis) and a lock when it is secured; locks line
up down the list, and the network in use stays above the scrolling list, set
apart by a quiet line. The chevron beside the title goes back, and the switch turns Wi-Fi on or
off.

- The network in use leads in the accent, with **Connected**, **No internet** or
  **Sign in required** after its name, from the Wi-Fi link itself (iwd does not
  measure it, so a joined network there is **Connected**). Clicking it opens
  **Disconnect**, **Forget** and **Details** (Settings), and
  **Open sign-in page** behind a captive portal NetworkManager detected.
- Clicking another row joins it. An unknown secured network first opens a
  password field in its row, with an eye that shows the password: **Join**
  (filled) and Enter wait for 8 characters (until then Join is out of the
  keyboard order and disabled for screen readers, and **Use at least 8
  characters** shows under the field), Escape or **Cancel** closes it and returns to the
  row. A pasted password WPA cannot use is caught before any
  attempt (**A Wi-Fi password has 8 to 63 characters.**). While the password is
  tried, the row keeps its text in a read-only field (the eye still works) with
  Join and Cancel shown disabled. A password the
  network refuses says **Wrong password. Check it and try again.**; a failure
  that may have another cause (iwd does not tell) says **Couldn't connect.
  Check the password and try again.** Either keeps the text and focus, screen
  readers hear it, and typing clears it. An unknown enterprise network offers **Set up
  in Settings** with NetworkManager, and says under its row that it needs a
  provisioning file with iwd.
- Opening a row, or a row joining, never moves the heading or the rows above
  it: the panel keeps its height and the list scrolls, a whole row at a time, to
  the open row or the focused control; the scrollbar floats in a gutter, so
  locks stay put. While a field is open,
  background refreshes wait for it, unless its network leaves the list, which
  the row then says.
- While a network joins, a spinner replaces its signal and **Connecting…**
  follows its name. Until it ends, the Wi-Fi switch, the network in use, the other rows,
  **Join other network…** and **Network settings** are shown disabled and do
  nothing (for the keyboard and screen readers too); the panel still closes.
- The list shows at once and refreshes in the background under a thin progress
  line; a refresh that fails keeps the list and offers **Try again**.
- **Join other network…** opens Settings' form for hidden networks, which knows
  every security they use; **Network settings** opens Settings' **Network**
  page. The panel closes as Settings (or a sign-in page) opens.
- While airplane mode is on, the panel says **Airplane mode** and offers **Turn
  off airplane mode**.

Arrow keys and Tab move through the rows, a row's field, its eye and its
buttons in one order, and Enter activates; screen readers hear each row's name, security and
signal (**Neighbour, secured, fair signal**) and connection changes without
focus moving. It uses NetworkManager, or iwd
when NetworkManager is absent. The system service keeps the credentials and decides who
may change them. Enterprise (802.1X) networks are set up in Settings' **Network**
page with NetworkManager, or with a provisioning file in `/var/lib/iwd` with iwd. `CANOPA_WIFI_PROVIDER_BACKEND=networkmanager|iwd|none` restricts the choice.

### Bluetooth

Uses BlueZ. The **Bluetooth** row switches the adapter and says the name other
devices see; **My devices** lists the paired ones with their state and battery, to
connect, disconnect or **Forget** (which removes the pairing at once); **Find devices** adds **Other devices** in range, to pair,
while it searches. Passkey and PIN requests appear in the panel.
Closing the panel stops discovery and cancels an unfinished pairing. Settings'
**Bluetooth** page also manages trust and visibility.

### Sound

Lists **Speakers and headphones** and **Microphones** with a volume slider, mute
button and default marker. Output monitors are not offered as microphones.

- The slider goes from 0 to 100% in one-point steps. Dragging previews the value and
  releasing applies it. With the keyboard, use the arrow keys, Home and End.
- The level is the loudest channel. Changes keep the balance between channels and do
  not unmute. A device already above 100% (amplified by another program) stays as it
  is until you lower it.
- **Mute** / **Unmute** change that device's mute state.
- **Set as output** / **Set as input** make the device the default. Existing streams
  move according to the audio session manager's policy.

The panel follows external changes and shows a reconnecting message if the audio
server goes away. It works with PulseAudio or PipeWire's PulseAudio service
(`pipewire-pulse`), and only reads device information. Per-application volume and
card profiles are on Settings' **Sound** page.

### Media

Shows players that implement [MPRIS 2](https://specifications.freedesktop.org/mpris/latest/).
The player stays in charge of playback; the Shell only displays and controls it.

Add `"media"` to a bar zone or panel to show it (it is in the default Quick
settings). On horizontal bars it shows a playback icon and a compact artist
and title label of up to 48 characters; the tooltip has the full label and player. Clicking opens **Media** with the artwork, title, artist, the Previous,
Play/Pause and Next controls the player supports and, when it can seek, the
position. Drag the slider or use the arrow keys (5 seconds) to move along the track.

Artwork comes from the player: a file, an embedded picture or a web address
(Spotify), which the Shell downloads. Pictures over 8 MiB, or that do not arrive,
show a note instead.

**Automatic** selection prefers a playing player, then a paused one, then a stopped
one, and keeps the current choice among equals. With several players, choosing a player in the panel pins
it until you choose Automatic again, the player exits, or the Shell restarts. With
no player open the module hides. Media keys control the same selected player.

```kdl
modules {
    module "media" {
        horizontal-format "{icon}" "{value}"
        expanded-format "{title}" "{artist}"
        tooltip "{label}" "{player}" "{state}"
    }
}
```

Artwork, seeking, playlists, shuffle, repeat and per-player volume are not
available.

### Power & brightness

Shows the built-in display's brightness (through logind, without root) and the
power profiles offered by power-profiles-daemon: Power saver, Balanced and
Performance. Settings' **Power** page has battery health, the lid action and idle
timeouts.

### Notification Center

The notifications module opens Canopa Notify's Center, 480 pixels wide and the
height of the screen. See [notifications](notifications.md).

## Session actions

| Button | Action |
| --- | --- |
| **Lock** | Runs `canopa-lock`. |
| **Suspend**, **Hibernate** | Ask logind at once. |
| **Log out…**, **Reboot…**, **Power off…** | Open a confirmation menu with **Cancel** selected first. Log out sends Niri's quit action over the Shell's compositor socket (`session "log-out"`), so it works without the stock `niri` CLI. |

Suspend, hibernate, reboot and power off use the `session "…"` action, which calls
systemd-logind directly, so polkit can ask for a password (for example while other
users are logged in). Actions logind refuses are hidden; Hibernate appears only when
logind answers `yes`. A confirmation lists applications that block the action, and a
failed request is reported in a notification. The same actions are available from
the launcher by typing `lock`, `suspend`, `reboot` and so on.

## Device keys and on-screen display

The session's Niri defaults bind the hardware keys to Shell commands:

```sh
canopa-shell volume up [STEP]       # also: down [STEP], mute
canopa-shell microphone mute        # "mic" also works
canopa-shell brightness up [STEP]   # also: down [STEP]
canopa-shell keyboard-backlight up  # also: down, toggle
canopa-shell media play-pause       # also: play, pause, stop, next, previous
```

Volume, microphone, display brightness and media keys also work while the screen is
locked. After each press, a small display above the bottom of the focused output
shows the device, a level bar and the value; repeated presses update it in place. It
also appears when another program or the firmware changes the volume, default
output, microphone mute or brightness (but not at login). It takes no focus, lets
clicks through and is announced to screen readers.

- Volume changes the default output through the audio server, stops at 100%, and
  raising it unmutes.
- Brightness uses logind in perceptual steps and never goes below 1%.
- Media keys control the player selected by the media module, or the one Automatic
  would choose. They show nothing on screen and do nothing without a player.
- The commands work without a running Shell, but then nothing is displayed.

Change the steps and timing in the `osd` block (see
[configuration](configuration.md#osd)); a STEP argument overrides it (up to 100 for
volume, 50 for brightness). Rebind the keys on the Settings **Shortcuts** page.

## Windows, workspaces and the overview

These features use the Canopa Niri fork that the `canopa-compositor` package
installs.

The taskbar keeps marking the focused application while Overview is open, in
the accent that rings its workspace there.

- **Window bar** lists the workspace's windows in layout order at the top of
  the work area, each with its application icon and title. It appears when there
  are multiple tiled columns or a floating window. A column with stacked windows
  shows a count. The focused window is filled with the accent; the fill slides
  when focus moves to a neighbour and fades across when it jumps further. Windows
  at least half on screen have a faint accent outline. Floating windows form a
  separate group on the right, with a button that shows or hides them.
  Choose a window name to bring it into view and focus it. Point to a window that
  is out of view to see a thumbnail of it. Arrows at the ends of the bar appear
  when windows lie out of view, with a `+N` badge counting them; point to an
  arrow to see how many windows lie that way and a thumbnail of the next one, and
  click it to bring that window into view and focus it. A window that only partly
  fits beside the focused one stays partly in view, cut one gap from the panel.
  When floating windows cover the tiles, choose a tiled window to reveal the
  tiles. Choose a floating window or the floating button to restore the layer.
- **Overview**: Niri's overview zooms the workspaces out and stacks them, each
  named above it: its configured name or **Workspace N**, marked **Empty** for
  the empty one at the end, the current workspace's name brighter and in the
  focus ring's colour (or the active border's, with the ring off). The shipped
  Niri defaults turn the names on with `overview { workspace-labels; }`. Click a
  name to rename the workspace (the same prompt as the bar's **Rename…**), or
  drag it up or down to move the workspace: it follows the pointer, ringed, while
  the others slide aside and a faint slot shows where it lands. The
  fork's `workspace-cards` option presents the workspaces as rounded cards with
  the wallpaper behind their windows instead. The Overview button stays
  highlighted while it is open. Click a window, or move with the arrow keys and
  press Enter, to open it.
- **Overview typing**: typing in Niri's overview (Super+O, or the top-left hot
  corner) opens Applications with that text. Closing the launcher closes the
  overview. Niri hands the first key to the bar through the
  `focus-on-type-in-overview` layer rule, which the shipped Niri defaults set
  for the `canopa-shell` namespace.
- **Window thumbnails** in taskbar and workspace cards and portal window pickers
  come from Niri's window preview service. `window-previews { off; }` in Niri
  turns off thumbnails in all three; the cards then show application icons.
- **Pinned columns**: Super+P and Super+Shift+P pin a column to the left or right
  edge of the view while the rest scrolls. Super+Ctrl+P folds pinned columns past
  their edges, giving their space to the other windows, and unfolds them. A folded
  column leaves a slim tab at the middle of its edge: point at it to see the
  window's name, click it (or focus the window) to bring the column back.
- **Scratchpad**: a set of floating windows laid over any workspace, like a
  special workspace. Super+Shift+` moves a window into it, floating and hidden;
  Super+` brings them all to the current workspace, each where you left it, and
  hides them again. While one has focus, everything behind the scratchpad dims.
- **Floating windows** snap to the edges of the work area and of other floating
  windows, and to its middle, as you drag or resize them.
  The titlebar layout menu offers both under **Hide**: **Fold** for a pinned column
  and **Scratchpad** for any window. While the scratchpad holds windows, the window
  bar ends with a scratchpad button (with their count when there are several);
  click it to show or hide the scratchpad. The window rule
  `open-in-scratchpad true` in `niri-custom.kdl` sends an application there when
  it opens.
- **Window restore**: with `windows { restore #true; }`, the Shell records open
  applications with their workspace, column, width and pin in
  `$XDG_STATE_HOME/canopa/shell/windows.json`, and reopens them in place at the next
  login if no windows are open yet. Only applications with a desktop file are
  recorded; stacked or tabbed windows after the first in a column and dialogs are
  not restored. Applications that declare a single main window start once.
- **Workspace templates** open several applications together, one column each, on
  the empty workspace at the end of the focused output:

  ```kdl
  templates {
      template "dev" {
          app "code.desktop" width=66.667
          app "foot.desktop" width=33.333
      }
  }
  ```

  Run `canopa-shell --open-template dev`, for example from a Niri key binding.

## Wallpaper from applications

Applications that set a wallpaper through the Wallpaper portal hand it to the Shell
(`org.canopa.Shell.Wallpaper`), which stores it in
`$XDG_STATE_HOME/canopa/shell/wallpaper/` and draws it behind windows. The
`canopa-wallpaper` daemon and its picker are described in
[session tools](session-tools.md).

## Command line

| Command | Effect |
| --- | --- |
| `canopa-shell` | Run the Shell (one instance per session). A second instance exits with status 1 and draws nothing while another Shell owns `$XDG_RUNTIME_DIR/canopa-shell.sock`. |
| `canopa-shell --canopa-config PATH`, `--config PATH`, `--defaults` | Run with an explicit shared file, a legacy file, or the embedded defaults. |
| `canopa-shell --check-config [--show-source]` | Validate the configuration and print one JSON line; exit 0 or 1. |
| `canopa-shell reload` (or `--reload`) | Reload the running Shell's configuration and wait for the result (up to 10 s). |
| `canopa-shell --toggle-menu NAME` | Open a named menu, or close it if open. The shipped menus are `Applications`, `Power`, `Log out?`, `Reboot?` and `Power off?`. |
| `canopa-shell --open-menu NAME` | Open a named menu; repeating it reopens instead of closing. |
| `canopa-shell --open-template NAME` | Open a workspace template. |
| `canopa-shell --launch ID` | Start an installed application by its desktop file ID, such as `org.canopa.Files.desktop`, as the launcher does. |
| `canopa-shell --toggle-panel` | Toggle the bar's panel, Quick settings by default (Super+A). |
| `canopa-shell --toggle-provider NAME` | Open a panel provider's panel, or close it if open. Built-in providers include `notifications` (Super+N), `wifi`, `bluetooth`, `audio`, `media` and `power`. |
| `canopa-shell --toggle-bar` | Switch bars between staying on screen and hiding automatically, until the configuration is reloaded (Super+B). |
| `canopa-shell volume …`, `microphone …`, `brightness …`, `keyboard-backlight …`, `media …` | Device keys (above). |
| `canopa-shell --dmenu [-p PROMPT] [-d DELIM] [--json] [--no-custom]` | Choose from lines on stdin; print the choice. |
| `canopa-shell clipboard list [--json]`, `copy ID`, `decode ID [--type MIME]`, `delete ID`, `clear` | Read or manage the running Shell's clipboard history; see [Launcher](launcher.md#clipboard-history-from-the-command-line). |
| `canopa-shell lock [--swaylock]` | Lock through Canopa Lock (`canopa-lock`, or `loginctl lock-session` without it), which shows the lock image set through the Wallpaper portal. `--swaylock` runs Swaylock with that image instead. |
| `canopa-shell --version` | Print the version. |
| `canopa-shell --help` (or `-h`) | Print usage and exit. |

Unknown arguments are a usage error (exit 2) and never start the Shell; only
`--dmenu` ignores words it does not know, so dmenu-style callers can keep passing
their launcher's other flags.

Menu names are exact and case-sensitive; quote names with spaces, and use
`--toggle-menu=NAME` for a name starting with `-`. Menus open on the bar of Niri's
focused output, on another output's bar when that one has none, and on the focused output
itself when no connected output has a bar. Menu, provider and template commands exit 0 when
the running Shell accepts the request, 1 for an unknown name or no running Shell, and 2 for a
usage error.
For example, in `~/.config/canopa/niri-custom.kdl`:

```kdl
binds {
    Mod+D { spawn "canopa-shell" "--toggle-menu" "Power"; }
}
```

### dmenu mode

`--dmenu` reads up to 1 MiB of entries from stdin, shows them in a panel of the
running Shell and prints the selected entry. `-d` sets the delimiter (`\n`, `\t`,
`\0` and `\\` escapes work). `--json` (or `--entry-format jsonl`) reads one JSON
object per line with `label`, `value`, `icon` and `keywords`, and prints the chosen
entry's `value` (its label when there is none); it cannot be combined with `-d`.
Without `--no-custom`, typed text that matches no entry can be returned as the
choice. Exit status:
0 selected, 1 cancelled, 2 usage error, 3 request failed.

```sh
printf 'First\nSecond\n' | canopa-shell --dmenu --prompt 'Choose' --no-custom
```

## External providers

Any program can supply a panel through the panel protocol. Declare it in
`panel-providers` and open it with `open-provider "NAME"`. See
[external panel providers](shell/external-panel-providers.md) for the protocol and
[configuration](configuration.md#panel-providers) for the declaration.

## Files

| Path | Contents |
| --- | --- |
| `$XDG_RUNTIME_DIR/canopa-shell.sock` | Control socket for `reload`, menus, templates, the bar toggle and device keys |
| `$XDG_STATE_HOME/canopa/shell/taskbar-pins.json` | Taskbar pin changes |
| `$XDG_STATE_HOME/canopa/shell/windows.json` | Window restore record |
| `$XDG_STATE_HOME/canopa/shell/launcher-history.json` | Launcher selection history |
| `$XDG_STATE_HOME/canopa/shell/clipboard.json` | Clipboard options and snippets |
| `$XDG_STATE_HOME/canopa/shell/launcher-extensions.json` | Extension catalog published for Settings |
| `$XDG_STATE_HOME/canopa/shell/wallpaper/` | Wallpaper set through the portal |
| `$XDG_CONFIG_HOME/canopa/launcher.json` | Launcher preferences |

Logs: `journalctl --user -u canopa-shell`. Set `RUST_LOG=canopa_shell=debug` in a
unit drop-in (`systemctl --user edit canopa-shell.service`) for more detail.

## Other compositors

The Shell reads workspaces from `ext-workspace-v1` and windows from
`wlr-foreign-toplevel-management-v1` on every compositor; Canopa's compositor
adds its layout and overview through an extension of its own. On another
compositor, such as Sway, Hyprland, labwc or upstream Niri, workspaces, the
taskbar and the focused window work, and clicking focuses windows and switches
workspaces. Log out ends the login session. The minimap, the workspace menu,
window restore, templates, the overview and the features of the Canopa Niri fork
are unavailable, and workspace cards do not list windows. A compositor without
either protocol shows the workspaces and focused window as unavailable.

## Known limitations

- Window restore may open D-Bus-activated applications in Niri's usual place.
- Window thumbnails, pinned columns, overview typing and window restore need the
  Canopa Niri fork.
- Hover cards work with the pointer only. From the keyboard, the taskbar and
  workspace pills and the launcher's window search reach the same windows.
- The Wi-Fi panel sends new enterprise (802.1X) networks to Settings.
- The media panel has no per-player volume, shuffle or repeat.
