# Single binary with subcommands

Notify ships as one installed `canopa-notify` binary with modes such as `daemon`, `panel-provider`, and `ctl`. This keeps packaging and version compatibility simple because the daemon, Niribar provider, and CLI tooling come from the same build.

The `panel-provider` mode is gone: Canopa Shell reads the control socket itself ([Shell ADR 0036](../../shell/adr/0036-built-in-panels-in-the-shell.md)).
