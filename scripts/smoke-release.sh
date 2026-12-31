#!/usr/bin/env bash
set -euo pipefail
if [[ $# -lt 1 ]]; then
    echo 'usage: smoke-release.sh ARCHIVE [--require-print-runtime] [--require-print-backend] [--require-desktop-sharing]' >&2
    exit 2
fi
archive=$1
shift
runtime_args=(--check)
backend_args=(--check)
desktop_args=(--check)
while [[ $# -gt 0 ]]; do
    case "$1" in
        --require-print-runtime) runtime_args+=(--required) ;;
        --require-print-backend) backend_args+=(--required); runtime_args+=(--required) ;;
        --require-desktop-sharing) desktop_args+=(--required) ;;
        *) echo "Unknown smoke option: $1" >&2; exit 2 ;;
    esac
    shift
done
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
tar -xzf "$archive" -C "$stage"
bundle="$stage/canopa-x86_64-unknown-linux-gnu"
python3 "$(dirname -- "${BASH_SOURCE[0]}")/package-documentation.py" --check "$bundle"
python3 "$(dirname -- "${BASH_SOURCE[0]}")/package-print-runtime.py" "$bundle" "${runtime_args[@]}"
python3 "$(dirname -- "${BASH_SOURCE[0]}")/package-print-backend.py" "$bundle" "${backend_args[@]}"
python3 "$(dirname -- "${BASH_SOURCE[0]}")/package-desktop-sharing.py" "$bundle" "${desktop_args[@]}"
test -x "$bundle/bin/canopa-files"
"$bundle/bin/canopa-files" --help > /dev/null
"$bundle/bin/canopa-files" --internal-check-copy
"$bundle/bin/canopa-files" --check-config --config "$bundle/share/canopa/canopa.kdl" > /dev/null
test -s "$bundle/share/canopa-files/README.md"
test -s "$bundle/share/canopa-files/LICENSE-MIT"
test -s "$bundle/share/canopa-files/LICENSE-APACHE"
test -s "$bundle/share/canopa/files.md"
desktop-file-validate "$bundle/share/applications/org.canopa.Files.desktop"
desktop-file-validate "$bundle/share/applications/org.canopa.Settings.desktop"
test -s "$bundle/share/metainfo/org.canopa.Files.metainfo.xml"
test -s "$bundle/share/metainfo/org.canopa.Settings.metainfo.xml"
"$bundle/bin/canopa-settings" --help > /dev/null
desktop-file-validate "$bundle/share/applications/org.canopa.Screenshot.desktop"
"$bundle/bin/canopa-screenshot" --help > /dev/null
test -x "$bundle/bin/canopa-wallpaper"
test -x "$bundle/bin/canopa-lock"
test -x "$bundle/bin/canopa-greeter"
test -x "$bundle/bin/canopa-pinentry"
"$bundle/bin/canopa-pinentry" --defaults check-config > /dev/null
test -x "$bundle/bin/canopa-idle"
"$bundle/bin/canopa-idle" --help > /dev/null
test -s "$bundle/share/canopa/stasis/stasis.rune"
test -s "$bundle/share/systemd/user/canopa-idle.service"
test -x "$bundle/bin/canopa-night-light"
"$bundle/bin/canopa-night-light" check-config --defaults > /dev/null
test -s "$bundle/share/systemd/user/canopa-night-light.service"
test -x "$bundle/bin/canopa-polkit"
"$bundle/bin/canopa-polkit" --defaults check-config > /dev/null
test -s "$bundle/share/systemd/user/canopa-polkit.service"
test -s "$bundle/share/systemd/user/canopa-setup.service"
test -s "$bundle/share/systemd/user/canopa-screen-reader.service"
test -s "$bundle/share/systemd/user/canopa-screen-keyboard.service"
"$bundle/bin/canopa-greeter" --defaults check-config > /dev/null
test -s "$bundle/share/canopa/greetd/config.toml"
test -s "$bundle/share/canopa/greetd/config-weston.toml"
test -s "$bundle/share/canopa/greetd/config-cage.toml"
"$bundle/bin/canopa-greeter" --defaults session --compositor niri --print-command > /dev/null
"$bundle/bin/canopa-greeter" --defaults session --compositor cage --print-command > /dev/null
"$bundle/bin/canopa-greeter" --defaults session --compositor weston --print-command > /dev/null
test -s "$bundle/share/canopa/greetd/greeter.kdl"
test -s "$bundle/share/wayland-sessions/canopa.desktop"
"$bundle/bin/canopa-wallpaper" check-config --defaults > /dev/null
"$bundle/bin/canopa-lock" --defaults check-config > /dev/null
test -s "$bundle/share/systemd/user/canopa-wallpaper.service"
test -s "$bundle/share/systemd/user/canopa-lock.service"
test -s "$bundle/share/canopa/pam/canopa-lock.arch"
test -s "$bundle/share/canopa/pam/canopa-lock.debian"
test -s "$bundle/share/canopa/session-tools.md"
test -x "$bundle/bin/canopa"
"$bundle/bin/canopa" config check --file "$bundle/share/canopa/canopa.kdl"
"$bundle/bin/canopa" config check --file "$bundle/share/canopa/examples/canopa-desktop.kdl"
"$bundle/bin/canopa" config check --file "$bundle/share/canopa/examples/custom-theme.kdl"
test -x "$bundle/bin/canopa-shell"
test -x "$bundle/bin/canopa-notify"
"$bundle/bin/xdg-desktop-portal-canopa" --help > /dev/null
test -s "$bundle/share/xdg-desktop-portal/portals/canopa.portal"
rg '^Interfaces=.*org\.freedesktop\.impl\.portal\.Account;' "$bundle/share/xdg-desktop-portal/portals/canopa.portal"
test -s "$bundle/share/canopa/portals.md"
test -s "$bundle/share/xdg-desktop-portal/portals/canopa-notify.portal"
test -x "$bundle/bin/canopa-portal-config"
cat > "$stage/portal-base.conf" <<'EOF'
[preferred]
default=gnome;gtk;
org.freedesktop.impl.portal.ScreenCast=gnome
org.freedesktop.impl.portal.Print=gtk
EOF
"$bundle/bin/canopa-portal-config" --base "$stage/portal-base.conf" \
    --interface Settings --interface FileChooser --interface Notification \
    --output "$stage/portal-candidate.conf"
python3 - "$stage/portal-candidate.conf" <<'PY'
import configparser, sys
config = configparser.ConfigParser(interpolation=None)
config.optionxform = str
config.read(sys.argv[1])
values = config['preferred']
prefix = 'org.freedesktop.impl.portal.'
assert values['default'] == 'gnome;gtk;'
assert values[prefix + 'FileChooser'] == 'canopa;gnome;gtk;'
assert values[prefix + 'Settings'] == 'canopa;gnome;gtk;'
assert values[prefix + 'Notification'] == 'canopa-notify;gnome;gtk;'
assert values[prefix + 'ScreenCast'] == 'gnome'
assert values[prefix + 'Print'] == 'gtk'
print('Portal configuration: relocated generator preserves existing routing and selects the separate Notify backend.')
PY
cat > "$stage/portal-disabled-base.conf" <<'EOF'
[preferred]
default=gnome;none;gtk;
org.freedesktop.impl.portal.FileChooser=none
org.freedesktop.impl.portal.Print=none
EOF
"$bundle/bin/canopa-portal-config" --base "$stage/portal-disabled-base.conf" \
    --output "$stage/portal-enabled-candidate.conf"
python3 - "$stage/portal-enabled-candidate.conf" <<'PY'
import configparser, sys
config = configparser.ConfigParser(interpolation=None)
config.optionxform = str
config.read(sys.argv[1])
values = config['preferred']
prefix = 'org.freedesktop.impl.portal.'
assert values[prefix + 'FileChooser'] == 'canopa;'
assert values[prefix + 'Settings'] == 'canopa;'
assert values['default'] == 'gnome;none;gtk;'
assert values[prefix + 'Print'] == 'none'
print('Portal configuration: selecting an interface removes its none veto without enabling other disabled backends.')
PY
rg -Fx 'Interfaces=org.freedesktop.impl.portal.Notification;' "$bundle/share/xdg-desktop-portal/portals/canopa-notify.portal"
rg -Fx 'Name=org.freedesktop.impl.portal.desktop.canopa.notify' "$bundle/share/dbus-1/services/org.freedesktop.impl.portal.desktop.canopa.notify.service"
rg -Fx 'Exec=/usr/bin/env canopa-notify daemon --service' "$bundle/share/dbus-1/services/org.freedesktop.impl.portal.desktop.canopa.notify.service"
test -s "$bundle/share/dbus-1/services/org.freedesktop.impl.portal.desktop.canopa.service"
test -s "$bundle/share/dbus-1/services/org.freedesktop.FileManager1.service"
rg -Fx 'Name=org.freedesktop.FileManager1' "$bundle/share/dbus-1/services/org.freedesktop.FileManager1.service"
rg -Fx 'Exec=/usr/bin/env canopa-files --daemon' "$bundle/share/dbus-1/services/org.freedesktop.FileManager1.service"
rg -Fx 'Name=org.freedesktop.Notifications' "$bundle/share/dbus-1/services/org.freedesktop.Notifications.service"
rg -Fx 'SystemdService=canopa-notify.service' "$bundle/share/dbus-1/services/org.freedesktop.Notifications.service"
rg -Fx 'Name=org.canopa.Settings' "$bundle/share/dbus-1/services/org.canopa.Settings.service"
rg -Fx 'Exec=/usr/bin/env canopa-settings' "$bundle/share/dbus-1/services/org.canopa.Settings.service"
test -s "$bundle/share/systemd/user/xdg-desktop-portal-canopa.service"
test -s "$bundle/share/canopa/dependency-attributions.md"
test -s "$bundle/share/canopa-notify/LICENSE-MIT"
test -s "$bundle/share/systemd/user/canopa-notify.service"
"$bundle/bin/canopa-notify" --help > /dev/null
test -s "$bundle/share/canopa-shell/LICENSE"
test -s "$bundle/share/canopa-shell/default.kdl"
test -s "$bundle/share/systemd/user/canopa-shell.service"
test -s "$bundle/share/systemd/user/canopa-session.target"
test -s "$bundle/share/canopa/notifications.md"
test -s "$bundle/share/canopa/shell.md"
test -s "$bundle/share/canopa/launcher.md"
PATH="$bundle/bin" canopa-shell --version
env -u WAYLAND_DISPLAY PATH="$bundle/bin" canopa-shell --help > /dev/null
if env -u WAYLAND_DISPLAY PATH="$bundle/bin" canopa-shell --unknown-smoke-argument 2> /dev/null; then
  echo "canopa-shell accepted an unknown argument" >&2
  exit 1
fi
python3 - "$bundle/bin/canopa" <<'PY'
import json
import subprocess
import sys
import tempfile
from pathlib import Path

with tempfile.TemporaryDirectory(prefix='canopa-release-files-config-') as directory:
    config = Path(directory) / 'config.kdl'
    config.write_text('schema-version 1\nfiles { view mode="list"; }\n')
    checked = subprocess.run([sys.argv[1], 'config', 'check', '--file', str(config)],
                             capture_output=True, text=True, timeout=15, check=True)
    reports = [json.loads(line) for line in checked.stdout.splitlines()]
    assert {report['component'] for report in reports} == {'shell', 'notifications', 'files', 'wallpaper', 'lockscreen', 'greeter', 'polkit', 'pinentry', 'night-light'}
    assert all('source' in report for report in reports), checked.stdout

print('Release bundle: all bundled binaries execute; the shared configuration check passes.')
PY
