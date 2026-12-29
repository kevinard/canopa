#!/usr/bin/env python3
"""Start slow, crashing and well-behaved applications from the launcher in private Niri.

The taskbar must mark an application that is starting, and Notify must report one
that exits before its first window, with a button that starts it again. No live
desktop, notification or installed application is used.
"""
import argparse
import importlib.util
import json
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("validate_desktop", ROOT / "scripts/validate-desktop.py")
desktop = importlib.util.module_from_spec(spec)
spec.loader.exec_module(desktop)

APPLICATIONS = {
    # The window opens after three seconds.
    "slow": ("Slowpoke", "sh -c 'sleep 3; exec foot --app-id slow'"),
    "crash": ("Crashdummy", "sh -c 'echo run >> {runs}; exit 1'"),
    "quiet": ("Quietone", "sh -c 'exit 0'"),
}


def verify(shell, notify, session):
    runtime, output = session.runtime, session.output
    runs = runtime / "runs"
    runs.touch()
    applications = runtime / "data/applications"
    applications.mkdir(parents=True)
    for key, (name, command) in APPLICATIONS.items():
        (applications / f"{key}.desktop").write_text(
            f"[Desktop Entry]\nType=Application\nName={name}\nIcon=utilities-terminal\n"
            f"Exec={command.format(runs=runs)}\n")
    data = runtime / "system-data"
    data.mkdir()
    (data / "icons").symlink_to("/usr/share/icons", target_is_directory=True)
    session.env["XDG_DATA_DIRS"] = str(data)
    config = runtime / "config/shell.kdl"
    config.parent.mkdir(exist_ok=True)
    config.write_text('''menus { menu "Applications" { source "launcher"; } }
bar "main" { edge "left"; modules { start "taskbar"; }
 panel { width 650; height 430; animation { open-ms 0; close-ms 0; } }
}
modules { module "taskbar" { type "taskbar"; pinned "crash.desktop"; } }
''')
    session.start_niri('layout { background-color "#000000"; }\nanimations { off; }\n'
                       "xwayland-satellite { off; }\nhotkey-overlay { skip-at-startup; }\n")
    session.start([str(notify), "daemon", "--service"], "notify.log")
    session.wait_for(lambda: "event=startup" in (output / "notify.log").read_text(), "Notify")
    session.start(["wtype", "-s", "600000"], "keyboard.log")
    session.start([str(shell), "--config", str(config)], "shell.log")
    session.wait_for(lambda: (runtime / "canopa-shell.sock").is_socket(), "Shell IPC")
    session.wait_for_layers(1)
    control = runtime / "canopa-notify/control.sock"

    def active():
        listed = session.run([str(notify), "ctl", "--socket", str(control), "active", "--json"])
        return json.loads(listed)

    def failures():
        return {item["id"]: summary for item in active() for summary in
                [item["accepted_notification"]["summary"]] if summary.endswith("did not start")}

    def try_again(notification):
        command = {"command": "invoke-notification-action", "notification_id": notification,
                   "action_key": "launch"}
        with socket.socket(socket.AF_UNIX) as client:
            client.settimeout(5)
            client.connect(str(control))
            client.sendall(f"control {json.dumps(command)}\n".encode())
            return client.makefile().read()

    def windows():
        return [w["app_id"] for w in json.loads(session.run(["niri", "msg", "--json", "windows"]))]

    def layers():
        return len(json.loads(session.run(["niri", "msg", "--json", "layers"])))

    def launch(query):
        before = layers()
        session.run([str(shell), "--open-menu", "Applications"])
        session.wait_for(lambda: layers() > before, "launcher")
        time.sleep(0.8)
        session.run(["wtype", query])
        time.sleep(0.8)
        session.run(["wtype", "-k", "Return"])

    def capture():
        path = runtime / "frame.ppm"
        session.run(["grim", "-t", "ppm", "-g", "0,0 60x600", str(path)])
        return path.read_bytes()

    def marker():
        """The bar's pixels between two moments: a starting application's marker moves."""
        frames = []
        for _ in range(3):
            frames.append(capture())
            time.sleep(0.25)
        return len(set(frames)) > 1

    launch("Slowpoke")
    session.wait_for(marker, "moving marker", timeout=2.5)
    session.screenshot("starting.png")
    session.wait_for(lambda: "slow" in windows(), "slow application's window")
    time.sleep(0.5)
    if marker():
        raise RuntimeError("The marker still moves after the window opened")
    session.screenshot("started.png")

    # As a keyboard shortcut starts it.
    session.run([str(shell), "--launch", "slow.desktop"])
    session.wait_for(lambda: windows().count("slow") == 2, "window of a launch by ID")
    if subprocess.run([str(shell), "--launch", "gone.desktop"], env=session.env, capture_output=True).returncode != 1:
        raise RuntimeError("A missing application was accepted")

    launch("Quietone")
    time.sleep(2)
    if marker() or failures():
        raise RuntimeError(f"A clean exit was reported: {failures()}")

    launch("Crashdummy")
    failed = session.wait_for(failures, "failure notification")
    if list(failed.values()) != ["Crashdummy did not start"]:
        raise RuntimeError(f"Unexpected notifications: {failed}")
    time.sleep(2)
    session.screenshot("failed.png")
    reply = try_again(*failed)
    session.wait_for(lambda: runs.read_text().count("run") == 2, f"second start ({reply})")
    session.wait_for(lambda: failures().keys() - failed.keys(), "second failure notification")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--shell", type=Path, default=ROOT / "target/debug/canopa-shell")
    parser.add_argument("--notify", type=Path, default=ROOT / "target/debug/canopa-notify")
    parser.add_argument("--output", type=Path, required=True, help="new directory for evidence")
    args = parser.parse_args()
    args.output.mkdir(parents=True)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    with tempfile.TemporaryDirectory(prefix="canopa-launch-") as runtime:
        session = desktop.Session(Path(runtime), args.output.resolve())
        try:
            verify(args.shell.resolve(strict=True), args.notify.resolve(strict=True), session)
        finally:
            session.close()
    print("Launches were marked, settled and reported")


if __name__ == "__main__":
    main()
