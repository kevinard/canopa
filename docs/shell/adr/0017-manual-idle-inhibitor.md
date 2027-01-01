# Manual idle inhibition through the session and bar surfaces

The `idle-inhibitor` Module provides a manual keep-awake toggle, initially off on
each shell launch. Multiple instances share one preference and source state.
While it is on, the Shell holds an `org.freedesktop.ScreenSaver.Inhibit` request on a
session-bus connection of its own. Closing that connection is the release, so the
inhibition ends with the toggle, with the last Module or with the Shell, even
after a crash. It does not depend on a surface: it holds while no output is
connected, such as after a KVM switch, when every bar surface is gone. Niri owns
that name and stops its idle notifications, which hold off every idle action.

The Shell also uses `zwp_idle_inhibit_manager_v1` on its bar surfaces, for
compositors without the ScreenSaver service.

A logind `idle` lock was rejected: idle daemons other than `canopa-idle` may let it
hold off only automatic suspend, and would still lock and power the displays off.

Module Data Source Runtime owns the preference and per-surface acknowledgements.
It sends at most one request per Bar Surface at a time, coalescing further clicks
until completion. A newly opened Bar Surface acquires the current preference;
removing all outputs keeps the preference and the session inhibition. Removing the final Module resets the preference and releases
any remaining inhibitors. Nothing is persisted across shell launches.

The shared Wayland adapter binds the optional protocol and owns an inhibitor per
surface. Requests are idempotent, absence is reported, and surface destruction
destroys the inhibitor. Retired-window requests complete without accumulating
adapter retries. Shell messages explicitly convert to adapter actions, matching
Notify's existing approach and allowing the added protocol operation without
forking the upstream message-generation macro.

Active means the service accepted the request or the adapter created an inhibitor;
neither says whether the idle daemon honours it. Neither prevents explicit lock, suspend,
or shutdown actions. With neither service nor compositor support the Module shows
Unavailable and remains visible.
