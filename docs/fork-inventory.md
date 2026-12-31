# Fork inventory

What each fork change does, why Canopa needs it, and whether it should be sent
upstream, replaced by an upstream mechanism, kept, or dropped. This is the
working list behind the upstreaming plan ([issue #49](https://github.com/kevinard/canopa/issues/49));
see [fork maintenance](vendor-maintenance.md) for the workflow.

Upstream status was last reviewed on 2026-11-30 by comparing every patch with the
upstream sources; re-check it before acting on a verdict. ADR numbers refer to the
decision records in the git history at commit `cb300936` (`docs/adr/`,
`docs/files/adr/`, `docs/shell/adr/`); their surviving rationale is in
[`architecture/`](architecture/overview.md).

Recommendation key: **Upstream** (send the change), **Replace** (adopt an
upstream mechanism that now exists), **Keep** (local until an upstream path
exists), **Drop** (no longer needed).

## Overview

| Fork | Base | Patch size | Used by | Main verdict |
| --- | --- | --- | --- | --- |
| winit | 0.30.13 | 29 files, +3,690/−60 | Files, portal, Settings (via iced_winit) | Port to 0.31; upstream focus, inhibitor, parents |
| iced_winit | 0.14.1 | 6 files, +660/−41 | all ordinary Iced windows | Upstream transient/dialog/token/event batching |
| iced_runtime | 0.14.1 | 4 files, +632 | same | Public API for the above |
| exwlshellev, iced_exwlshell | master 996f60f (waycrate, 0.21.4) | six topics | Shell, Notify, Settings labels | Upstream idle inhibition, token binding, RedrawAll; keep the iced-fork replies while those actions exist |
| reis | 0.7.1 | 2 files, +54 | portal | Upstream `read_chunk` |
| Niri + Smithay | Niri 0e0d706c, Smithay 54cf9c10 | 105 files, +26,109/−652 (Niri); 16 files, +261/−23 (Smithay) | the packaged compositor | Upstream fixes; keep capture/remote input optional |
| xdg-desktop-portal | 1.22.1 | 4 patches, +460/−97 | Canopa sessions (packaged) | **Upstream** all four |
| CUPS | 2.4.x `be1026cd` (2.4.21 pre-release) | 11 files, +206/−31 | opt-in Print only | Upstream 5 fixes |

Nothing in the repository records an upstream issue or PR for any fork
(ADR 0001: "No upstream pull request or public fork is published").

## winit 0.30.13

Commit `e9809ef5`. Only `iced_winit` depends on it. Layer surfaces (Shell,
Notify) are unaffected.

| # | Area | Size | What it changes | Why | Upstream (2026-11-10) | Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| W1 | Wayland drag-and-drop, source and target | ~1,515 lines (41%): `drag_drop.rs`, `handlers.rs`, `pipes.rs` | Native data-device drags from the exact left press, file-URI offers, Copy/Move negotiation, offers retained after Leave/Drop, completion after the origin window closes, pipe I/O off the dispatch thread (≤16 workers, 16 MiB, 5 s) | Files drag and drop; winit 0.30 has none (ADR 0023, 0024; Files ADR 0010/0094/0095) | Merged on master (#4571, 0.31 betas); 0.30 backport refused (#4810). Upstream uses `latest_button_serial()` rather than the exact press, aborts a dropped offer on a later enter, and reads pipes without a bound | **Replace** with 0.31's API when Iced moves; upstream the exact-origin, retained-offer and bounded-pipe guarantees |
| W1b | Drag icon (kevinard/winit#8, stacked on W1) | ~150 | `DragDrop::start_with_icon`: an RGBA `DragIcon` with scale and hotspot on a `wl_shm` surface given the drag icon role in `start_drag`, offset with `wl_surface.offset` where available, destroyed when the drag ends | Files shows what is dragged under the pointer (Files ADR 0170) | 0.31's drag source (#4571) has a `DragIcon`, without a buffer scale | **Replace** with W1 on the 0.31 move, keeping an icon |
| W2 | Keyboard-shortcut inhibition scoped to focus | ~545 (15%) | keyboard-shortcuts-inhibit-v1 manager per surface and seat; Active only when every focused seat acknowledges | GlobalShortcuts editor must receive the keys it configures (ADR 0068) | Issue #2776 open; no code upstream (#2787 is a 2023 draft) | **Upstream** |
| W3 | Source-owned shortcut recording | ~1,130 (31%) | Captures base keysym plus effective modifiers before normal dispatch, swallows repeats, cancels on focus/keymap/layout change; xkb helpers | Iced key events lack effective modifiers and arrive after text fields react (ADR 0069) | Nothing upstream | **Keep**; upstream only the xkb helpers |
| W4 | Focus and activation tied to input | ~405 (11%) | Implements Wayland `focus_window()` (empty upstream) with recent-input tokens; `request_activation_token_for_input()` | Files inspector refocused the wrong Browser (ADR 0021); AppChooser needs a fresh token (ADR 0028) | `focus_window` still `{}`; issue #3633 open. Open PR #4782 puts an input serial on stock activation tokens, without an age or focus check | **Upstream** |
| W4b | Configure and close for retired windows (kevinard/winit#9, stacked on W4) | ~16 | `configure` and `request_close` ignore windows winit already retired instead of `expect("got configure for dead window.")` | W4 keeps a closed source window's xdg role alive until its activation answers, so the compositor can still configure it; Files crashed intermittently after a question window returned focus (2026-11-14) | 0.31 ignores configure and close for dead windows (#4819, merged 2026-11-11); 0.30 keeps the `expect` | **Drop** at 0.31 |
| W5 | Transient and foreign parents before first configure | ~105 (3%) | `with_transient_parent`, `with_foreign_parent` (xdg-foreign-v2 plus xdg-dialog-v1 modal) | Quick Look kept its tiled size when parented late (ADR 0019); portal dialogs parent across processes (ADR 0026) | 0.31 sets the parent before the first commit (#4819) and has `WindowType::Dialog` with `with_modal` on xdg-dialog-v1 (#4627, merged 2026-11-24), for windows of the same process; no xdg-foreign | **Replace** the transient parent at 0.31; **Upstream** the foreign parent, sharing #4627's single xdg-dialog object |

Several hunks are not rustfmt-formatted; clean them before submission.

## iced_winit and iced_runtime 0.14.1

The tip of Iced's `0.14` branch, `38237dd2` (`iced_winit` 0.14.1, `iced_widget`
0.14.2), rebased from `595af03a` on 2026-11-30. Iced master (0.15-dev) is a new
generation (generic widgets, `vello_cpu` instead of tiny-skia, a rewritten
`text_input`, a new `UserInterface::update`) on `iced-rs/winit`, which is 0.30.13
plus sctk 0.21 and server-side key repeat; its winit 0.31 move (#3415) is open.
exwlshell targets iced 0.14, so Canopa stays on this branch until 0.15 is released
and the layer-shell crates support it.

| # | Change | Why | Depends on winit | Verdict |
| --- | --- | --- | --- | --- |
| W1/R1 | `window::open_transient` (`OpenResponse`, parent in `CreateWindow`, set before first configure) | Floating Quick Look and dialogs at requested size (ADR 0019) | W5 | **Upstream** |
| W2/R1 | `window::open_dialog[_with_activation]` | Portal FileChooser/AppChooser parenting (ADR 0026, 0028) | W5 | **Upstream** |
| W3/R1 | `window::request_activation_token` (serial-matched, 1 s expiry) | AppChooser hands a fresh token to the chosen app (ADR 0028) | W4 | **Upstream** |
| W4 | Input-transition boundary: stop a batch at the first `State::Outdated` and requeue the tail | Alt+2, Tab, typing ran against the old Preferences tree; Ctrl+L dropped the first character (ADR 0020) | none | **Upstream**: correctness bug still on master; propose stopping inside `UserInterface::update` at the first widget invalidation |
| W5/R2 | Drag-and-drop adapter and types (`window::drag_drop`) | Files DnD (ADR 0023) | W1 | **Keep** until an upstream API is agreed |
| W5b/R2b | Drag icons (`DragDrop::start_with_icon`, `Icon`; kevinard/iced#9, stacked on W5) | Files drag icon (Files ADR 0170) | W1b | **Keep** with W5 |
| W6/R3 | Shortcut inhibition and recording adapter | ADR 0068/0069 | W2, W3 | **Keep**; upstream the inhibitor alone |
| W7 | `try_next` → `try_recv` | futures-channel deprecation under strict Clippy | none | **Drop** at 0.15 (master `8a8d94c0`); the `0.14` branch still calls `try_next` |
| W8 | Wheel-scrolled `text_input` (kevinard/iced#10) | Read a long path or name by scrolling the field sideways without moving the caret | none | **Upstream** as a horizontal scroll action on master's shared text editing core; master's `text_input` is a new implementation |
| W9 | Single-line right-to-left text drawn beside its box (kevinard/iced#11) | Arabic labels with an explicit alignment were shifted out of view (#47) | none | **Drop** at 0.15 (master `39d4b226`, cherry-picked) |

`iced_tiny_skia`, `iced_wgpu` and `iced_graphics` carry five more, none of which
depends on winit. The first four are for the software renderer
([ADR 0190](adr/0190-draw-resident-surfaces-in-software.md)):

| PR | Change | Why | Verdict |
| --- | --- | --- | --- |
| [#12](https://github.com/kevinard/iced/pull/12) | Transparent surfaces, padded rows and real damage, on unreleased softbuffer (`840683cf`) | Software surfaces were opaque, and the compositor uploaded and drew all of a surface for every change | **Upstream** once softbuffer releases its alpha modes |
| [#13](https://github.com/kevinard/iced/pull/13) | Shadows and translucent borders as on a GPU; a shadow counts in the damage | A partial redraw could darken a shadow or leave a piece of it | **Upstream** |
| [#14](https://github.com/kevinard/iced/pull/14) | Scaled images drawn by rows in fixed point | Panel transitions draw one on each frame | **Upstream** |
| [#15](https://github.com/kevinard/iced/pull/15) | Rotated SVGs | They stayed upright and shrank | **Upstream** |
| [#16](https://github.com/kevinard/iced/pull/16) | Fonts loaded only for an SVG that may have text, from the `cosmic-text` database | Each renderer read and kept every system font for its first icon | **Upstream** |

Minor: `OpenDialog` on non-Wayland backends opens an unparented window instead
of returning `None` as documented.

## exwlshellev and iced_exwlshell (waycrate master 996f60f)

`canopa/base` is upstream master `996f60f` (v0.21.4 plus three commits);
Canopa pins `canopa/main` `c2e412f8`, which merges the six topics below
([ADR 0168](adr/0168-move-the-layer-shell-runtime-to-exwlshell-0-21.md)). The
0.19.1 base (`5e39311c`) and its pin `cf808408` stay fetchable as
`canopa/archive/base-5e39311c`.

| # | Change | Why | Upstream | Verdict |
| --- | --- | --- | --- | --- |
| [#1](https://github.com/kevinard/exwlshelleventloop/pull/1) | `SetIdleInhibition { enabled, sink }` (idle-inhibit-v1, per surface, idempotent, ends with the surface) | Shell idle-inhibitor module (Shell ADR 0017) | none | **Upstream** |
| [#4](https://github.com/kevinard/exwlshelleventloop/pull/4) | Activation tokens carry the latest button, touch or key serial only for the surface that received it; a request without a window answers `NoSurface` | Notify banner actions and Shell launches need a serial the compositor accepts for focus | master mints `RequestActivationToken(ActivationTokenSink)` with the latest serial from any surface | **Upstream** |
| [#5](https://github.com/kevinard/exwlshelleventloop/pull/5) | Handle iced `RedrawAll`/`RelayoutAll` | Idle bars kept blank icons after an asynchronous image load | ignored on master | **Upstream** |
| [#6](https://github.com/kevinard/exwlshelleventloop/pull/6) | Answer the kevinard/iced window actions (shortcut inhibition, drag, transient and dialog windows, activation tokens) with `None` | Callers on layer surfaces fall back instead of waiting forever | none (the actions exist only in the iced fork) | Keep while those actions exist |
| [#8](https://github.com/kevinard/exwlshelleventloop/pull/8) | Each surface keeps its own input-method request, sent again when focus returns; the purpose of a field reaches the compositor | A surface closed with its field focused left the input method on for the next one, and a password field was reported as ordinary text ([issue #47](https://github.com/kevinard/canopa/issues/47)) | one flag for all surfaces on master | **Upstream** |
| [#9](https://github.com/kevinard/exwlshelleventloop/pull/9) | `ExWlSettings::renderer_backend` names the default renderer; `ICED_BACKEND` wins | The Shell and Notify draw in software ([ADR 0190](adr/0190-draw-resident-surfaces-in-software.md)); the variable would reach the programs they start | only the environment variable | **Upstream** |

Closed for upstream equivalents: [#2](https://github.com/kevinard/exwlshelleventloop/pull/2)
retired-window cleanup (master answers and drops actions for closed or unknown
windows), [#3](https://github.com/kevinard/exwlshelleventloop/pull/3) output
snapshots (master reports output added, updated and removed events on the shell
broadcast; the Shell builds its names from them) and
[#7](https://github.com/kevinard/exwlshelleventloop/pull/7) background blur
(master has `BlurOption` and `BlurOptionChange` over ext-background-effect-v1).

## reis 0.7.1

`Context::read_chunk()` (+54): one bounded `recv` of at most 2,048 bytes,
1 MiB pending limit, rejects received descriptors, separates EOF from
WouldBlock. Needed so RemoteDesktop and InputCapture notice revocation between
bounded reads (ADR 0046, 0062, 0111); upstream `read()` loops unbounded and
accepts FDs. **Upstream** (small, opt-in).

## uucore (retired)

Files moved its descriptor copy (`copy_with_progress`) out of the
kevinard/coreutils fork and no longer depends on uucore
([ADR 0167](adr/0167-files-copies-bytes-without-uucore.md)).

## Niri and Smithay

The topics were rebased onto Niri `0e0d706c` and Smithay `54cf9c10` on
2026-11-30. Upstream then covered three of them, which were dropped
([ADR 0166](adr/0166-adopt-upstream-niri-shortcuts-and-overview-typing.md)):
`canopa/global-shortcuts` (#10, replaced by upstream's `org.gnome.Shell`
accelerators), `canopa/viewport-ipc` (#14, upstream reports
`tile_pos_in_workspace_view`) and `canopa/overview-typing` (#17, replaced by the
`focus-on-type-in-overview` layer rule), along with Smithay's
`keyboard-keymap-id` (upstream `KeyboardHandle::keymap_file()`). The
framed-overview topic (#23) is folded into `canopa/window-navigation-preview`
(#30).

The cumulative recipes the topics grew from, each extending the previous one:

| Recipe | Extends | Pins | Adds | Lines added over the previous recipe (approx.) |
| --- | --- | --- | --- | --- |
| niri-source-cancellation | — | Niri 8ed0da44 (26.04), Smithay ff5fa7df | Smithay drag-source lifetime fix | +81/−26 (Smithay) |
| niri-screencast-resume | — | Niri b22eb842, Smithay 8a270232 | Screencast resume fix | +13 |
| niri-desktop-compat | screencast-resume | same | Ports the drag-source fix to 8a270232 | +78/−26 (Smithay) |
| niri-remote-input | desktop-compat | same | RemoteDesktop keyboard | +1,257, Smithay +8 |
| niri-desktop-pointer | remote-input | same | RemoteDesktop pointer, stream identity, capture lifetime | ~+2,540/−195, Smithay +23 |
| niri-input-capture | desktop-pointer | same | InputCapture pointer | ~+1,117, Smithay keyboard fix |
| niri-global-shortcuts | input-capture | same | GlobalShortcuts leases | ~+3,318 |
| niri-input-capture-keyboard | global-shortcuts | same | InputCapture keyboard | ~+1,501 |
| niri-remote-touch | input-capture-keyboard | same | RemoteDesktop touch (**shipped**) | ~+1,410 |

No recipe changes `niri-config`; the escape chord Ctrl+Alt+Escape is
hardcoded. EI translation lives in `canopa-portal` (via reis); Niri speaks only
private sockets.

### Bug fixes (small, general; upstream now)

| Change | Why | Upstream | Verdict |
| --- | --- | --- | --- |
| Smithay: `is_alive()` on Pointer/TouchGrab; DnD grabs cancel when their `wl_data_source` is destroyed; dead grab unset on source destruction | GTK `drag_cancel` still produced a Drop on release in Niri (Sway is correct); broke Files cancellation (ADR 0024) | Not in Smithay master; #1968 is related but different | **Upstream to Smithay** |
| Smithay: destroying a drag offer after the drop cancels the source only if the client answered on that offer or it was the last one held (kevinard/smithay#6) | A client with several data devices, such as Files, dropped an ignored offer and the source was told `cancelled` while Files still copied from it | Not in Smithay `54cf9c10` | **Upstream to Smithay** |
| Niri `pw_utils.rs` (+13): reset damage trackers and cursor state on each PipeWire `Streaming` transition | Static windows never delivered a frame after pipewiresrc's pause/resume (ADR 0043) | Still `is_active = true; redraw()` on main | **Upstream to Niri** |
| Smithay keyboard `release_source` forwards a key-up only for forwarded presses and re-advertises modifiers | Consumed keys leaked lone key-ups on source disconnect (ADR 0065) | Not upstream | **Upstream to Smithay** |
| Pointer button ownership (`pointer_buttons.rs`, suppressed-button API, `VirtualPointerDevice::is_alive`) | Overlapping virtual pointers duplicated presses; one source's loss released another's buttons; mid-drag loss became a drop | Not upstream | **Upstream to Niri/Smithay** |
| Cast target pinned on the compositor loop (no lookup by output name at StartCast) | Connector names can outlive their Output (ADR 0048) | PR #1966's `mapping-id` uses the output name, the same flaw | **Upstream** |
| Recording stops when its creator's D-Bus name disappears | SIGKILLed worker left recording alive (ADR 0056) | Issue #3258 proposes this | **Upstream**, referencing #3258 |
| rustfmt import reordering in `handlers/mod.rs` | none | — | **Drop** |

### Private D-Bus services (features)

| Service | Recipe | What it provides | Why | Upstream | Verdict |
| --- | --- | --- | --- | --- | --- |
| `org.canopa.Niri.RemoteInput1`: `OpenKeyboard`, `OpenKeyboardSymbols`, `KeyboardSnapshot` | remote-input | Socket lease per source with real keymap/modifiers; source-owned releases; keysym commands | RemoteDesktop keyboard (ADR 0046) | PR #1966 (Mutter RemoteDesktop on Smithay libei, with touch) open, active 2026-11-08 | **Keep, then replace with #1966**; push source-owned release and keymap retirement into it |
| `RemoteInput1.OpenPointer`, `OpenMappedPointer`; `canopa-source-id`, `mapping-id`, `canopa-physical-scale` stream parameters | desktop-pointer | Relative and stream-mapped absolute pointer; per-Output identity | Absolute input bound to the approved recording (ADR 0049–0053) | #1966 | **Keep, then replace**; use standard `mapping-id` |
| `RemoteInput1.OpenMappedTouch` | remote-touch | 40-byte touch commands on live stream mappings; contact registry where physical touch wins | RemoteDesktop touch (ADR 0117) | #1966 reports working touch | **Keep, then replace**; offer contact rules to #1966 |
| `org.canopa.Niri.InputCapture1` v1 (pointer) and v2 (keyboard, keymap revisions) | input-capture, input-capture-keyboard | Pointer barriers on outer zone edges; keyboard routing before seat XKB with separate capture state | InputCapture portal (ADR 0059–0063, 0111) | No upstream work; no standard protocol | **Keep, optional**; propose a Mutter-compatible interface on Smithay EIS |

### Layout and input features (2026-11-14, tracking PRs #14–#18)

| Change | Topic, base | Why | Upstream | Verdict |
| --- | --- | --- | --- | --- |
| IPC `Window.parent_id` | `canopa/window-parent-ipc`, base (#15) | No longer read: the Shell takes parents from the wlr protocol | Not upstream | **Drop** once nothing reads it |
| wlr-foreign-toplevel `parent` events | `canopa/foreign-toplevel-parent`, base (#28) | Taskbar groups dialogs under their parent (11), on any compositor that sends it | Upstream still has `FIXME: parent` | **Upstream** |
| `canopa-niri-v1` (`canopa-niri-protocol` crate): Niri's ids, workspace membership, layout, focused workspace, active window, overview state and label clicks on the wlr and ext-workspace handles | `canopa/shell-protocol`, on canopa/main (#29) | The Shell reads the Canopa compositor through Wayland ([ADR 0165](adr/0165-read-niri-through-a-wayland-extension.md)) | Canopa-specific | **Keep**, private |
| `SpawnPlaced` action bound to the activation token | `canopa/spawn-placement`, base (#16) | Session restore and workspace templates (09) | Not upstream | **Discuss upstream** |
| Touchscreen 3/4-finger swipes, `gestures { touchscreen-swipe }` | `canopa/touch-gestures`, on remote-input-touch (#18) | Strip and overview by touch (13) | Touchpad-only upstream | **Upstream** after hardware tests |
| `org.canopa.Niri.WindowPreview1.Capture`, `window-previews { off; }` | `canopa/window-preview`, base (#19) | Taskbar and workspace hover-card thumbnails, window bar previews (08) | No upstream service | **Keep**, private |
| Pinned columns: `PinColumn`/`UnpinColumn`/`TogglePinnedColumn`, `open-pinned`, `WindowLayout.pinned` | `canopa/pinned-columns`, base (#20) | Columns that stay on screen (10) | No upstream equivalent | **Discuss upstream** |
| `WindowLayout.column_display` and `is_hidden_tab`, with `tabbed` and `hidden_tab` flags in `canopa-niri-v1` | `canopa/column-display-ipc`, on `canopa/shell-protocol` (#34) | The Shell draws tabbed columns as tabs and announces them | No upstream equivalent | **Upstream** the IPC fields; the protocol flags stay private |
| `Placement.pinned` in `SpawnPlaced` | `canopa/spawn-placement-pin`, on `canopa/window-navigation-base` (#35) | Session restore pins columns again | Not upstream | Goes with `SpawnPlaced` and pinned columns |
| `Output.path`: the kernel's `PATH` connector property | `canopa/output-path-ipc`, base (#36) | Tells identical monitors behind an MST dock apart ([issue #94](https://github.com/kevinard/canopa/issues/94)) | No upstream equivalent | **Upstream** |
| `sticky-keys`, `slow-keys` and `bounce-keys` in `input { keyboard }` | `canopa/keyboard-accessibility`, base ([#37](https://github.com/kevinard/niri/pull/37)) | Typing help on the Accessibility page ([issue #46](https://github.com/kevinard/canopa/issues/46)) | No upstream equivalent | **Upstream** |
| `zoom` and the `zoom-in`, `zoom-out` and `toggle-zoom` actions | `canopa/zoom`, base ([#38](https://github.com/kevinard/niri/pull/38)) | The screen magnifier ([ADR 0185](adr/0185-magnify-the-whole-screen-in-the-compositor.md)) | No upstream equivalent | **Upstream** |
| Optional `layout { titlebar { … } }` (style, button order and side, title alignment, double-click action), `draw-titlebar` window rule, reserved frame geometry and bounds, pointer/touch controls with hover and pressed states | `canopa/titlebars`, base ([#22](https://github.com/kevinard/niri/pull/22)) | Consistent frames for SSD windows ([ADR 0153](adr/0153-compositor-owned-ssd-titlebars.md), style from appearance per [ADR 0155](adr/0155-titlebar-style-from-appearance.md)) | No upstream submission planned | **Keep**, Canopa presentation |
| Work-area clipping, a window bar (always, on demand or off) with app icons, a sliding focus fill, overflow counts and window thumbnails, a titlebar layout menu, folding pinned columns and a floating scratchpad | `canopa/window-navigation-preview`, on canopa/window-navigation-base ([#30](https://github.com/kevinard/niri/pull/30)) | Orient users in scrolling layouts and recover hidden floating windows ([ADR 0160](adr/0160-window-bar-and-scrolling-presentation.md)) | Upstream discussion [#4197](https://github.com/niri-wm/niri/discussions/4197) covers offscreen-window navigation | **Keep**, Canopa presentation |
| `overview { workspace-cards; }`: backdrop layers drawn inside rounded zoomed-out workspaces centred on the working area, a dimmed backdrop, workspace labels, a veiled empty workspace and outlined cards with the current one ringed, window names on the previews, cards that fill the screen and a compact empty workspace | `canopa/overview-workspace-cards`, on window-navigation-preview ([#31](https://github.com/kevinard/niri/pull/31)) | A legible Overview with named workspaces | Upstream draws backdrop layers only in the backdrop | **Discuss upstream** |
| `overview { workspace-labels; }`: workspace names in the regular overview; drag a label to move its workspace, and the `OverviewWorkspaceLabelClicked` IPC event for a click | `canopa/overview-workspace-labels` and `canopa/overview-workspace-label-actions`, on overview-workspace-cards ([#32](https://github.com/kevinard/niri/pull/32), [#27](https://github.com/kevinard/niri/pull/27)) | Named, reorderable workspaces in the Overview | Upstream names workspaces only in its own UI and has no workspace drag | **Discuss upstream** |
| Config watcher on inotify | `canopa/config-watcher-inotify`, base ([#40](https://github.com/kevinard/niri/pull/40)) | It read every config file twice a second | Upstream polls | **Upstream** |
| Bounded wait for a command that cannot start | `canopa/spawn-missing-command`, base ([#41](https://github.com/kevinard/niri/pull/41)) | Each one left a copy of Niri behind | Main starts programs through a spawn server instead (`e7b16514`) | **Drop** at the next base |
| Shader compiler released after start | `canopa/release-shader-compiler`, base ([#42](https://github.com/kevinard/niri/pull/42)) | Memory kept for shaders compiled once | Not upstream | **Discuss upstream** |
| `blocking` 1.6.2 in the lockfile | `canopa/blocking-idle-thread`, base ([#43](https://github.com/kevinard/niri/pull/43)) | An idle thread of 1.7.0 wakes twice a second | Upstream locks 1.7.0 | **Drop** with a fixed release |
| Smithay `DrmDeviceFd::set_keep_last_frame` (surfaces and device left as they are on drop, framebuffers closed with `CLOSEFB`); Niri `NIRI_KEEP_LAST_FRAME_ON_EXIT` | `canopa/keep-last-frame`, base (#21, Smithay #5) | Login screen to desktop handoff without a blank screen ([ADR 0151](adr/0151-niri-login-compositor.md)) | No CLOSEFB support in Smithay master | **Upstream to Smithay**; Niri may prefer a config option |

Most fork behavior lives in dedicated modules: `dbus/remote_input*`, `dbus/input_capture*`, `input/remote_touch*`,
`layout/titlebar.rs` and `input/titlebar_grab.rs`. Upstream input dispatch,
tile sizing/rendering and ScreenCast glue remain the main merge points.

## xdg-desktop-portal 1.22.1 frontend

Installed at `/usr/lib/canopa/xdg-desktop-portal`; a systemd drop-in runs it
only in Canopa sessions. The descriptor routes ScreenCast, RemoteDesktop, Clipboard,
InputCapture, GlobalShortcuts and Usb to Canopa.

| Patch | Change | Why | Upstream main | Verdict |
| --- | --- | --- | --- | --- |
| frontend (+229/−16) | RemoteDesktop `Notify*` admitted on the D-Bus loop into one FIFO worker per session; 64-message/4 KiB/no-FD budget; overflow revokes the session | Worker threads reordered input; a 32-event burst failed on stock 1.22.1 (ADR 0047, 0053, 0058) | Still threaded; no ordering | **Upstream**. Cached authorization uses an API main made private (2026-07-31): rework first |
| session-owner (+132/−7) | Pin the backend proxy to its unique owner; on loss, latch revocation, bounded `Session.Close` to the old owner, close the public session | After SIGKILL of the backend, clients never got `Session.Closed`; a replacement backend could receive old cleanup (ADR 0054, 0055) | No owner watching | **Upstream** |
| input-capture-phase (+2/−19) | Repeated `Enable` keeps Active; `Release` waits for backend signals | Stale phase denied Clipboard reads; rejected activation desynced state (ADR 0062, 0063) | Unchanged | **Upstream** |
| usb-ownership (+97/−55) | Validate grants as a unique subset, never more writable; no late grants after Close; recheck/reopen cached FDs; `O_CLOEXEC`; fix ref leak | Implements upstream TODOs for Canopa's USB consent (ADR 0064) | TODOs and leak still present | **Upstream** |

## CUPS 2.4.x

Commit `be1026cd` on upstream's 2.4.x branch, after v2.4.20 and before the
2.4.21 tag. Re-pin to `v2.4.21` when it ships.

Used only by the opt-in Print backend (`--experimental-print`); packaged
sessions still route Print to xdg-desktop-portal-gtk. The private `libcups.so.2`,
installed by the Arch package and the release archive, is loaded from a sealed memfd by isolated workers
(ADR 0101, 0104). The IPP backend runs only if an administrator configures it.
The receiver is a test fixture.

| Patch | Change | Why | Upstream | Verdict |
| --- | --- | --- | --- | --- |
| auth: qop/default MD5 | Negotiate `qop=auth`; missing algorithm means MD5 | RFC 7616 challenges without `algorithm=` were rejected (ADR 0101) | Not on 2.4.x. Partial on master/2.5 since PR #260 (`5f98700d`): accepts only an exact `qop=auth`, not a list, and writes an empty `algorithm=` when the challenge has none | **Keep** on 2.4.x; at 2.5 adopt upstream's `http->qop` and upstream the gaps |
| auth: legacy `opaque` | Echo `opaque` in RFC 2069 replies | Required by servers | Still missing | **Upstream** |
| auth: credential buffers | 128-byte users, 2,048-byte userpass, refuse truncation, capability symbol | Stock client truncates at 190 bytes (ADR 0094, 0101) | Still 256-byte | **Upstream** the truncation refusal; larger sizes only if required |
| auth: quoted pairs | Decode `\"`/`\\` in challenge fields, escape in Digest output | 30 of 48 oracle cases failed; consent showed a mis-decoded realm (ADR 0103) | Still raw | **Upstream** |
| auth: incomplete headers | EOF in headers is an error even with a cached 401 | `cupsSendRequest` looped forever (ADR 0106) | Still present | **Upstream** (a hang) |
| custom-media | `media-bottom-margin` written to `.bottom`, not `.top` | Custom paper kept a 12.7 mm bottom margin (ADR 0109) | Still present, also libcups3 | **Upstream** (one-line bug) |
| ipp-backend | Re-encode explicit `printer-resolution` after option conversion | PPD path dropped the chosen resolution (ADR 0110) | Not handled | **Upstream**; keep optional |
| ipp-receiver (test-only) | Inclusive range check; keep declared MIME formats | Valid custom sizes rejected (ADR 0107, 0108) | Range check still present. Formats: still present on 2.4.x, fixed on master (`4f05fa3b`) | **Upstream** the range check; drop the formats change at 2.5 |

The base contains upstream `950643d9`, which applies `DigestOptions` (DenyMD5
was silently ignored), so the fork no longer carries that fix. The capability
marker's version 1 relies on it.

## Suggested order

1. **Drop now:** iced_winit W7 and the rustfmt-only Niri hunk (accesskit_unix
   was already dropped for upstream 0.24.1).
2. **Upstream small bug fixes (days each):** Smithay drag-source lifetime,
   shared drag offers, `release_source`; Niri screencast resume, creator lifetime
   (#3258), cast-target pinning, pointer button ownership; the four
   xdg-desktop-portal patches; the five CUPS fixes; reis `read_chunk`;
   iced_winit event batching.
3. **Track PR #1966** and plan RemoteInput and touch as a rebase onto it,
   contributing source ownership and stream identity.
4. **Upstream the layer-shell topics** now that Canopa is on exwlshellev 0.21:
   idle inhibition, surface-bound activation tokens and RedrawAll.
5. **Prepare winit 0.31**: upstream W2, W4, W5 there; move Files DnD to the
   upstream data-transfer API; keep W3 local.
6. **InputCapture:** open an upstream discussion; keep it optional meanwhile.
