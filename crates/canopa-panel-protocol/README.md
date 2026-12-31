# canopa-panel-protocol

The `canopa-v5` contract between Canopa Shell and external modules: long-running
programs that supply a bar module, a rich panel, or both as JSON lines. The shell's
own panels use the same content types in memory. The shell renders and owns input;
the program owns its domain and decides what the module and panel say. This crate
has no toolkit, Shell or Notify dependency, so a program depends on it directly.

## Main types

- `v5::ProviderMessage`, a line from the program: a `v5::Response`
  (`protocol_version`, `revision`, `content`) for its panel, or a
  `v5::ModuleUpdate` with the `v5::ModuleState` of its bar module.
- `v5::HostMessage`, a line from the shell: `event` with the captured revision and
  an optional `activation_token`, `open` or `close`.
- `v5::Line`, the trait that gives them `encode`, `decode` and `read`.
- `v5::Content`: `Form` (`FormContent`) or `Rich` (`PanelContent`).
- `v5::Session`: the current interaction contract. Programs call `replace` with
  `Update::Replace` or `Update::PreserveFormEdits`; the shell calls `observe`;
  programs check incoming events with `accepts`.
- `PanelContent`, `PanelSection`, `PanelItem`, `PanelAction`, `PanelControl`,
  `PanelSlider`, `PanelInput`, `PanelAttribution`, `PanelIcon`, `RichBodySegment`,
  and the `InteractionEvent::Invoke` event.
- `ProtocolError` for oversized, truncated, invalid or unexpected input.

Every reader and encoder is bounded: a program's lines to 1 MiB, the shell's to
64 KiB. Content is validated before use, including whether every advertised
control can be sent back within the shell's limit.

## Features

- default: Serde and serde_json only.
- `tokio`: async reading (`Line::read_async`). It adds I/O traits, not a runtime.

Callers own deadlines, queues, cancellation and process lifetime. A read that has
consumed part of a line cannot be resumed after cancellation: keep the read
future alive across unrelated work.

## Documentation

- [Panel protocol architecture](../../docs/architecture/panel-protocol.md):
  contracts, revisions, activation context, compatibility rules and design
  decisions.
- [External modules and panels](../../docs/shell/external-panel-providers.md):
  writing and configuring a program.

Licensed under MIT (`LICENSE`), the option this crate selected from the original
v4 dual license. `LICENSE-MIT` and `LICENSE-APACHE` are those original v4 texts,
kept for attribution; they do not add a license option. See `LICENSES.md` at the
repository root.
