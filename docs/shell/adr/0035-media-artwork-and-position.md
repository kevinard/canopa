# The Shell fetches artwork and moves the position itself

Extends [ADR 0018](0018-mpris-media-controls.md), whose first version left out
artwork, seeking, a media widget and a protocol extension.

Players send artwork as a file, a web address or the picture itself, up to
megabytes of text. The media source keeps that address in its own process and
publishes only `artwork`, a local file: the player's own, or one it wrote for
the current track in the user's runtime directory. Web pictures go through the
bounded downloader the Wallpaper portal already used (`canopa_assets::remote`),
8 MiB at most. The bar, the Media panel and any other client read the same file
and decode it off the UI thread under the usual raster limits, so a slow or
oversized picture leaves a placeholder and never delays the title or controls.
Following a web address tells its server which track is shown; the player has
already done the same.

MPRIS does not announce `Position`. Asking again every second would wake the
player and the Shell for nothing, so a reading carries the position, the
monotonic time it was true at and the playback rate, and whoever draws it moves
it. Only `Seeked`, a property change or a control corrects it. A new reading
within a second of where the last one leads is not a change.

A media card is the one rich item whose slider moves by itself. `PanelItem`
gained `playback` (artwork, position, rate, length), an optional field older
hosts ignore, and Quick settings draws the same pieces directly. The slider
counts whole seconds because it is the protocol's ordinary slider: focus,
accessibility and stale-event checks stay as they were. A seek names the track
it was made on, so it never lands in the next one. Tracks a player cannot seek,
streams and tracks over 18 hours show no slider.
