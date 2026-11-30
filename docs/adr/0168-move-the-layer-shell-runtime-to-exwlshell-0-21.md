# 0168. Move the layer-shell runtime to exwlshell 0.21

Status: accepted

## Context

The Shell, Notify banners and the Settings display labels run on the
layer-shell runtime from kevinard/exwlshelleventloop. Canopa pinned
`iced_layershell`/`layershellev` 0.19.1 plus seven fork topics. Upstream never
released another 0.19 and merged those crates into `exwlshellev` and
`iced_exwlshell`, rewritten for 0.21. Every fix Canopa needed from upstream now
lands only there, and three of the topics have upstream equivalents:

- Retired-window cleanup: actions queued for a window that closes are answered
  and dropped, and actions for unknown windows are not retried.
- Output snapshots: the shell broadcast reports `OutputAdded`, `OutputUpdated`
  and `OutputRemoved`, and replays every connected output to a new subscriber.
- Background blur: `BlurOption` and `BlurOptionChange` drive
  ext-background-effect-v1 with surface-local rectangles.

## Decision

Canopa pins `canopa/main` `4a2ddcd7`: upstream master `996f60f` (0.21.4) plus
four topics, each an open fork PR:

- #1 per-surface idle inhibition (`SetIdleInhibition`);
- #4 activation tokens that carry the latest input serial only for the surface
  that received that input, and answer `NoSurface` without a window;
- #5 iced's `RedrawAll` and `RelayoutAll` window actions;
- #6 `None` replies to the kevinard/iced window actions layer surfaces cannot
  serve.

Fork PRs #2, #3 and #7 are closed. Canopa uses upstream's mechanisms instead:

- The Shell keeps connector names by `wl_registry` global from the output
  events and plans Bar Surfaces from the resulting names. An output whose name
  is not known yet is skipped until an update names it.
- Glass surfaces send `BlurOptionChange(BlurOption::Region(..))`, or
  `BlurOption::None` when they have no shape.

Every per-surface action names its window. Notify now passes the banner window
for activation tokens and input regions. Tokens never get an app id: setting one
on a token the runtime already committed is a protocol error.

## Consequences

- Applications no longer implement `From<WaylandOutputSnapshot>`; Notify and
  Settings drop their placeholder messages.
- Outputs arrive one event at a time, so the Shell may plan bars for one output
  before the next is reported. If the compositor reports no output at all, the
  Eligible Outputs stay unknown instead of becoming an empty known set; either
  way no bar opens.
- Input region callbacks start from an empty region, so the old "clear the
  reused region" step is gone.
- Notify sets `keep_compositor_alive: false`, keeping the renderer release when
  idle reclamation closes the banner surface; upstream keeps it alive by default.
- The lock gains a third smithay-client-toolkit (0.21.1) and moves the
  layer-shell crates to winit-core 0.31.0-beta.3.
- `docs/fork-inventory.md` and `docs/vendor-maintenance.md` list the remaining
  topics and the removed ones.
