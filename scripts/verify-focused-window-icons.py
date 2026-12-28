#!/usr/bin/env python3
"""Verify focused-window icons update without unrelated application events.

Uses a private software-rendered Weston/Niri desktop with idle terminals as the
focused windows. Checks fresh PNG and SVG icons, cached switches, both rotation
directions, horizontal rendering, and XWayland-style app ID casing. Requires
Weston, Niri, D-Bus, foot and Pillow.
"""

import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import time

from PIL import Image

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location(
    "desktop", Path(__file__).with_name("validate-desktop.py")
)
desktop = importlib.util.module_from_spec(spec)
spec.loader.exec_module(desktop)

COLORS = {"Red": (255, 0, 0), "Blue": (0, 0, 255), "Green": (0, 255, 0)}
EDGES = ("left", "right", "top")


def capture(session, name, scale):
    session.screenshot(name)
    with Image.open(session.output / name) as screenshot:
        image = screenshot.convert("RGB")
    width, height = image.size
    inset, thickness = round(3 * scale), round(48 * scale)
    boxes = {
        "left": (inset, thickness + inset, thickness - inset, height - inset),
        "right": (width - thickness + inset, thickness + inset, width - inset, height - inset),
        "top": (thickness + inset, inset, width - thickness - inset, thickness - inset),
    }
    result = {}
    for edge, box in boxes.items():
        data = image.crop(box).tobytes()
        pixels = list(zip(data[0::3], data[1::3], data[2::3]))
        # Only white/gray title ink contributes; icon colors are saturated.
        ink = bytes(255 if min(pixel) > 100 and max(pixel) - min(pixel) < 8 else 0
                    for pixel in pixels)
        result[edge] = {
            "icons": {app: pixels.count(color) for app, color in COLORS.items()},
            "title_pixels": ink.count(255),
            "title_sha256": hashlib.sha256(ink).hexdigest(),
        }
    return result


def verify(binary, output, session, scale):
    runtime = session.runtime
    session.env["ICED_BACKEND"] = "wgpu"
    session.start_niri(
        "prefer-no-csd\nanimations { off; }\nxwayland-satellite { off; }\n"
        "hotkey-overlay { skip-at-startup; }\n", scale=scale,
    )
    applications = runtime / "data/applications"
    applications.mkdir(parents=True)
    for name, color in COLORS.items():
        icon = runtime / (name + (".svg" if name == "Green" else ".png"))
        if name == "Red":
            icon = runtime / "data/pixmaps/red.png"
            icon.parent.mkdir(parents=True)
        if icon.suffix == ".svg":
            icon.write_text('<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32">'
                            '<path fill="#00ff00" d="M0 0h32v32H0z"/></svg>')
        else:
            Image.new("RGB", (32, 32), color).save(icon)
        # Like Chatgpt -> chatgpt.desktop, the XWayland class differs in case.
        desktop_id = "red" if name == "Red" else "org.canopa." + name
        icon_value = "red" if name == "Red" else str(icon)
        (applications / f"{desktop_id}.desktop").write_text(
            f"[Desktop Entry]\nType=Application\nName={name}\nExec=true\nIcon={icon_value}\n"
        )
    config = runtime / "config/niribar/config.kdl"
    config.parent.mkdir(parents=True)
    config.write_text("".join(f'''bar "{edge}" {{
    edge "{edge}"
    collapsed-width 48
    style size=16 color="#ffffff"
    modules {{ center "focused-window"; }}
}}
''' for edge in EDGES) + 'modules { module "focused-window" {}; }\n')

    # Neither a clock nor these idle windows may accidentally refresh the bar
    # after the renderer finishes loading a previously unseen image.
    def windows():
        return {window["title"]: window for window in
                json.loads(session.run(["niri", "msg", "--json", "windows"]))}

    names = ["Warmup", *COLORS]
    for name in names:
        app_id = name if name in ("Warmup", "Red") else "org.canopa." + name
        session.start(["foot", "--config=/dev/null", "--override=locked-title=yes",
                       "--title", name + " focused window", "--app-id", app_id,
                       "sleep", "infinity"], f"window-{name}.log")
        session.wait_for(lambda: name + " focused window" in windows(), f"{name} window")

    def focus(name):
        index = windows()[name + " focused window"]["id"]
        session.run(["niri", "msg", "action", "focus-window", "--id", str(index)])

    focus("Warmup")
    session.start([str(binary)], "canopa-shell.log")
    session.wait_for_layers(len(EDGES))
    attempts = 0

    def warmup():
        nonlocal attempts
        attempts += 1
        rows = capture(session, f"warmup-{attempts}.png", scale)
        return rows if all(row["title_pixels"] > 100 for row in rows.values()) else None

    previous = session.wait_for(warmup, "initial title", timeout=30)
    time.sleep(0.5)
    results = []
    for cycle, name in enumerate(("Red", "Blue", "Green", "Red", "Blue")):
        started = time.monotonic()
        focus(name)
        frame = 0
        passed = False
        while time.monotonic() - started < 3:
            rows = capture(session, f"focus-{cycle}-{frame}.png", scale)
            frame += 1
            passed = all(
                row["icons"][name] > 100
                and all(count == 0 for app, count in row["icons"].items() if app != name)
                and row["title_pixels"] > 100
                and row["title_sha256"] != previous[edge]["title_sha256"]
                for edge, row in rows.items()
            )
            if passed:
                break
            time.sleep(0.05)
        result = {"app": name, "scale": scale, "passed": passed,
                  "observed_seconds": round(time.monotonic() - started, 3), "bars": rows}
        results.append(result)
        desktop.write_json(output / "result.json", results)
        print(json.dumps(result), flush=True)
        assert passed, f"{name} icon/title did not update while the bar was idle"
        previous = rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--scale", type=float, choices=[1.0, 1.25, 1.5, 2.0], default=1.25)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="canopa-focused-icons-") as directory:
        session = desktop.Session(Path(directory), output)
        try:
            verify(binary, output, session, args.scale)
        finally:
            session.close()


if __name__ == "__main__":
    main()
