#!/usr/bin/env python3
"""Copy, cancel and save with the screenshot tool in private Niri.

The frozen screen must leave at once while the clipboard keeps the picture, and
what is saved must be what the screen showed. No live desktop is used.
"""
import argparse
import importlib.util
import json
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("validate_desktop", ROOT / "scripts/validate-desktop.py")
desktop = importlib.util.module_from_spec(spec)
spec.loader.exec_module(desktop)


def verify(binary, session):
    runtime, output = session.runtime, session.output
    home = runtime / "home"
    home.mkdir(exist_ok=True)
    session.env["HOME"] = str(home)
    session.start_niri('layout { background-color "#204060"; }\nanimations { off; }\n'
                       "xwayland-satellite { off; }\nhotkey-overlay { skip-at-startup; }\n")
    session.start(["wtype", "-s", "600000"], "keyboard.log")

    def overlays():
        layers = json.loads(session.run(["niri", "msg", "--json", "layers"]))
        return [layer for layer in layers if layer["namespace"] == "canopa-screenshot"]

    def launch(name):
        process = session.start([str(binary)], f"{name}.log")
        session.wait_for(lambda: any(layer["keyboard_interactivity"] == "Exclusive" for layer in overlays()),
                         f"{name}: overlay")
        time.sleep(1.5)
        # It is about to exit, which `wait_for` would report.
        session.processes.remove(process)
        return process

    def finished(process, name):
        session.wait_for(lambda: not overlays(), f"{name}: overlay gone")
        session.wait_for(lambda: process.poll() is not None, f"{name}: exit")
        if process.returncode:
            raise RuntimeError(f"{name}: exit status {process.returncode}")

    def serving():
        found = subprocess.run(["pgrep", "-f", f"^{binary} --serve"], capture_output=True, text=True)
        return found.stdout.split()

    def pasted():
        return subprocess.run(["wl-paste", "--type", "image/png"], env=session.env, check=True,
                              capture_output=True, timeout=10).stdout

    before = output / "before.png"
    session.run(["grim", str(before)])

    process = launch("escape")
    # A second launch leaves the open one alone.
    session.run([str(binary)])
    session.screenshot("open.png")
    session.run(["wtype", "-k", "Escape"])
    finished(process, "escape")
    if serving():
        raise RuntimeError("A canceled screenshot is on the clipboard")

    process = launch("save")
    session.run(["wtype", "-M", "ctrl", "s"])
    finished(process, "save")
    files = list(home.rglob("*.png"))
    if len(files) != 1:
        raise RuntimeError(f"Expected one saved file: {files}")
    if pasted() != files[0].read_bytes():
        raise RuntimeError("The clipboard and the file differ")
    session.run(["compare", "-metric", "AE", str(before), str(files[0]), "null:"])

    subprocess.run(["wl-copy", "other"], env=session.env, check=True, timeout=10)
    session.wait_for(lambda: not serving(), "end of the serving process")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/canopa-screenshot")
    parser.add_argument("--output", type=Path, required=True, help="new directory for evidence")
    args = parser.parse_args()
    args.output.mkdir(parents=True)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    with tempfile.TemporaryDirectory(prefix="canopa-shot-") as runtime:
        session = desktop.Session(Path(runtime), args.output.resolve())
        try:
            verify(args.binary.resolve(strict=True), session)
        finally:
            session.close()
    print("The screenshot was canceled, saved and copied")


if __name__ == "__main__":
    main()
