#!/usr/bin/env python3
"""Lose and replace the compositor under a private Notify daemon; banners must return.

The fixture stands in for systemd's `Restart=on-failure`: it starts the daemon
again only after a failure status. No live desktop or notification is used.
"""
import argparse
import importlib.util
import json
from pathlib import Path
import signal
import socket
import sys
import tempfile
import time

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("validate_desktop", ROOT / "scripts/validate-desktop.py")
desktop = importlib.util.module_from_spec(spec)
spec.loader.exec_module(desktop)


def verify(notify, session):
    control = session.runtime / "canopa-notify/control.sock"

    def ctl(*arguments):
        return json.loads(session.run([str(notify), "ctl", "--socket", str(control), *arguments, "--json"]))

    def center_reply():
        with socket.socket(socket.AF_UNIX) as client:
            client.settimeout(5)
            client.connect(str(control))
            client.sendall(b'control {"command":"notification-center-projection"}\n')
            return client.makefile().read()

    def start_daemon(log):
        process = session.start([str(notify), "daemon", "--service"], log)
        session.wait_for(lambda: "event=startup" in (session.output / log).read_text(), "Notify")
        return process

    def send(summary):
        session.run(["notify-send", "--app-name", "Recovery", "--expire-time", "0", summary])

    def banners():
        layers = json.loads(session.run(["niri", "msg", "--json", "layers"]))
        return [layer for layer in layers if layer["namespace"] == "canopa-notify-banners"]

    def exits(process, seconds):
        deadline = time.monotonic() + seconds
        while process.poll() is None and time.monotonic() < deadline:
            time.sleep(0.05)
        return process.returncode

    session.start_niri("prefer-no-csd\nanimations { off; }\nxwayland-satellite { off; }\n"
                       "hotkey-overlay { skip-at-startup; }\n")
    display = session.env["WAYLAND_DISPLAY"]
    first = start_daemon("notify.log")

    # A blank screen must not count as a lost renderer.
    session.run(["niri", "msg", "action", "power-off-monitors"])
    send("Before")
    if exits(first, 12) is not None:
        raise RuntimeError(f"Notify exited while the monitors were off: {first.returncode}")
    session.run(["niri", "msg", "action", "power-on-monitors"])
    session.wait_for(lambda: len(banners()) == 1, "banner after the monitors came back")

    niri = next(p for p in session.processes if p.args[0] == "niri")
    niri.kill()
    niri.wait()
    session.processes.remove(niri)
    session.wait_for(lambda: ctl("status")["presentation_error"], "reported renderer loss")
    send("While the display is away")
    if exits(first, 3) is not None:
        raise RuntimeError(f"Notify exited without a display to return to: {first.returncode}")

    session.env["WAYLAND_DISPLAY"] = "wayland-parent"
    for stale in session.runtime.glob("niri.*.sock"):
        stale.unlink()
    session.processes.remove(first)
    session.start(["niri", "-c", str(session.runtime / "niri.kdl")], "niri-2.log")
    session.env["NIRI_SOCKET"] = str(session.wait_for(
        lambda: list(session.runtime.glob("niri.*.sock")), "second Niri IPC")[0])
    session.env["WAYLAND_DISPLAY"] = display
    if exits(first, 15) != 1:
        first.kill()
        raise RuntimeError(f"Notify did not exit with a failure status: {first.returncode}")

    start_daemon("notify-2.log")
    if ctl("status")["presentation_error"]:
        raise RuntimeError("The new daemon reports a presentation error")
    center = center_reply()
    if not all(json.dumps(summary) in center for summary in ("Before", "While the display is away")):
        raise RuntimeError(f"The Center lost a notification across the restart: {center}")
    if banners():
        raise RuntimeError("An earlier notification was shown again")
    send("After")
    session.wait_for(lambda: len(banners()) == 1, "banner on the new display")
    session.screenshot("recovered.png")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--notify", type=Path, default=ROOT / "target/debug/canopa-notify")
    parser.add_argument("--output", type=Path, required=True, help="new directory for evidence")
    args = parser.parse_args()
    args.output.mkdir(parents=True)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    with tempfile.TemporaryDirectory(prefix="canopa-notify-recovery-") as runtime:
        session = desktop.Session(Path(runtime), args.output.resolve())
        try:
            verify(args.notify.resolve(strict=True), session)
        finally:
            session.close()
    print("Notify restored banners after the display returned")


if __name__ == "__main__":
    main()
