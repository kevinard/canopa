# Canopa Shell

Canopa's desktop shell for the Niri compositor, written in Rust with Iced and
layer-shell surfaces. It draws the bar, Quick settings and other panels, the
Applications launcher, the taskbar, the tray, the on-screen display for device
keys, and hosts the Notification Center.

This crate builds one program, `canopa-shell`: the shell, its command line
(`reload`, `--toggle-menu`, device keys, `--dmenu`) and its panels (Wi-Fi, Sound,
Media, Bluetooth, Power, Privacy and Notifications). Install `canopa-notify` beside
it or on `PATH` for notifications.

## Documentation

- [Canopa Shell user guide](../../docs/shell.md): the bar, modules, Quick settings,
  panels, device keys and the command line.
- [Launcher](../../docs/launcher.md): search, calculator, extensions and clipboard
  history.
- [Configuration reference](../../docs/configuration.md#shell): every `shell` key.
  The embedded defaults are in [config/default.kdl](config/default.kdl).
- [Theme customization](../../docs/theme-customization.md).
- [Installation](../../docs/installation.md): packages, the session and updates.
- [External modules and panels](../../docs/shell/external-panel-providers.md): your
  own modules and panels.

## Development

This crate is part of the Canopa workspace; run commands from the repository root.
The `canopa-shell` binary needs the default `desktop` feature.

```sh
bash scripts/cargo.sh build --locked -p canopa-shell --bins
target/debug/canopa-shell --defaults
```

Run it inside a Niri session with the session D-Bus environment (`WAYLAND_DISPLAY`,
`NIRI_SOCKET`). Stop the session's `canopa-shell.service` first: only one Shell
runs per session. See [building](../../docs/building.md) and
[testing](../../docs/testing.md) for checks, and
[docs/shell/CONTEXT.md](../../docs/shell/CONTEXT.md) for the domain vocabulary.

Canopa Shell is [MIT licensed](LICENSE).
