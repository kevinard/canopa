#!/usr/bin/env python3
"""Measure how fast Files opens windows and what it costs while idle.

Times come from the client's own Wayland protocol log, so debug and release
builds are measured alike, without tracing code. Each launch splits into:

- `connected`: loading the program, its state and the installed fonts;
- `configured`: creating the window until Niri gives it a size;
- `first_frame`: creating the renderer and drawing the window.

A budget option fails the run when the median, or the idle use, exceeds it.
"""
import argparse
from datetime import datetime, timedelta, timezone
import importlib.util
import json
import os
from pathlib import Path
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("desktop", ROOT / "scripts/validate-desktop.py")
desktop = importlib.util.module_from_spec(spec)
spec.loader.exec_module(desktop)

NIRI = ('animations { off; }\nxwayland-satellite { off; }\nhotkey-overlay { skip-at-startup; }\n'
        'layout { gaps 0; border { off; }; focus-ring { off; }; default-column-width { proportion 1.0; }; }\n')
STAMP = re.compile(r"^\[(\d\d):(\d\d):(\d\d)\.(\d{6})\]")


def milliseconds(line, started):
    """Time from `started` to a protocol line, which carries only a UTC time of day."""
    hours, minutes, seconds, micros = map(int, STAMP.match(line).groups())
    then = started.replace(hour=hours, minute=minutes, second=seconds, microsecond=micros)
    if then < started - timedelta(hours=12):
        then += timedelta(days=1)
    return (then - started).total_seconds() * 1000


def window(log, offset, started):
    """The phases of the first window created after `offset`, once it has a frame."""
    with log.open("rb") as stream:
        stream.seek(offset)
        lines = [line for line in stream.read().decode(errors="replace").splitlines(keepends=True)
                 if line.endswith("\n") and STAMP.match(line)]
    phases, role, surface = {}, None, None
    for index, line in enumerate(lines):
        if index == 0:
            phases["connected"] = milliseconds(line, started)
        if role is None:
            # The surface becomes a window, not a popup, in the request after this one.
            created = re.search(r"get_xdg_surface\(new id (xdg_surface#\d+), (wl_surface#\d+)\)", line)
            if created and any(f"{created[1]}.get_toplevel(" in later for later in lines[index:]):
                role, surface = created.groups()
        elif f"{role}.configure(" in line:
            phases.setdefault("configured", milliseconds(line, started))
        elif f"{surface}.attach(wl_buffer" in line:
            return {**phases, "first_frame": milliseconds(line, started)}
    return None


class Files:
    """One Files process with its own HOME and history."""

    def __init__(self, session, binary, name, *, resident=False):
        self.session, self.binary = session, binary
        self.home = session.runtime / name
        (self.home / "Documents").mkdir(parents=True)
        for index in range(200):
            (self.home / "Documents" / f"document {index}.txt").touch()
        session.env.update(HOME=str(self.home), XDG_STATE_HOME=str(self.home / "state"), WAYLAND_DEBUG="client")
        self.log = session.output / f"{name}.log"
        self.started = datetime.now(timezone.utc)
        opening = "--daemon" if resident else str(self.home / "Documents")
        self.process = session.start([str(binary), "--defaults", opening], self.log.name)

    def first_window(self, offset=0, started=None):
        return self.session.wait_for(lambda: window(self.log, offset, started or self.started), "a drawn window")

    def open(self):
        """Ask the running process for another window, as a launcher or terminal does."""
        offset, started = self.log.stat().st_size, datetime.now(timezone.utc)
        subprocess.run([str(self.binary), str(self.home / "Documents")], env=self.session.env, check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=15)
        phases = self.first_window(offset, started)
        # `connected` belongs to a launch; here it is only the first request.
        phases.pop("connected")
        return phases

    def close_windows(self):
        def windows():
            return json.loads(self.session.run(["niri", "msg", "--json", "windows"]))
        for shown in windows():
            self.session.run(["niri", "msg", "action", "close-window", "--id", str(shown["id"])])
        self.session.wait_for(lambda: not windows(), "closed windows")

    def idle(self, seconds=5):
        """CPU of one core and resident memory of the process once it has settled."""
        time.sleep(2)
        before = desktop.sample_process(self.process.pid)
        time.sleep(seconds)
        after = desktop.sample_process(self.process.pid)
        ticks = after["cpu_ticks"] - before["cpu_ticks"]
        elapsed = after["monotonic_seconds"] - before["monotonic_seconds"]
        return {"cpu_percent": 100 * ticks / os.sysconf("SC_CLK_TCK") / elapsed, "rss_mib": after["rss_kib"] / 1024}


def evict(paths):
    """Drop files from the page cache so that the next launch reads them from disk."""
    for path in paths:
        try:
            handle = os.open(path, os.O_RDONLY)
        except OSError:
            continue
        os.posix_fadvise(handle, 0, 0, os.POSIX_FADV_DONTNEED)
        os.close(handle)


def median(samples):
    return {phase: round(statistics.median(sample[phase] for sample in samples), 1) for phase in samples[0]}


def measure(session, args):
    binary = args.binary.resolve()
    session.start_niri(NIRI)
    fonts = subprocess.check_output(["fc-list", ":", "file"], text=True).splitlines()
    files = {line.rstrip(": ") for line in fonts}
    launches = []
    for attempt in range(1, args.attempts + 1):
        if args.cold:
            evict(files)
        launched = Files(session, binary, f"launch-{attempt:02d}")
        launches.append(launched.first_window())
        files.update(re.findall(r" (/usr/\S+)$", Path(f"/proc/{launched.process.pid}/maps").read_text(), re.M))
        files.add(str(binary))
        session.retire(launched.process)
        print(f"Launch {attempt}: {launches[-1]['first_frame']:.0f} ms", flush=True)

    resident = Files(session, binary, "resident", resident=True)
    session.wait_for((resident.home / "state/canopa-files/operations.sqlite3").exists, "the resident process")
    before = resident.idle()
    first = resident.open()
    later = [resident.open() for _ in range(args.attempts)]
    visible = resident.idle()
    resident.close_windows()
    return {
        "launch": {"median": median(launches), "slowest": max(x["first_frame"] for x in launches), "samples": launches},
        "resident": {
            "first_window": first,
            "next_window": {"median": median(later), "slowest": max(x["first_frame"] for x in later), "samples": later},
            "idle_before_any_window": before, "idle_with_windows": visible, "idle_after_closing": resident.idle(),
            "windows": len(later) + 1,
        },
    }


def exceeded(result, args):
    """Budgets the measurements do not meet."""
    resident = result["resident"]
    measured = [
        ("first window", args.first_window_ms, result["launch"]["median"]["first_frame"], "ms"),
        ("next window", args.next_window_ms, resident["next_window"]["median"]["first_frame"], "ms"),
        ("idle CPU", args.idle_cpu_percent, max(resident["idle_with_windows"]["cpu_percent"],
                                                resident["idle_after_closing"]["cpu_percent"]), "%"),
        ("idle memory", args.idle_rss_mib, resident["idle_after_closing"]["rss_mib"], "MiB"),
    ]
    return [f"{name}: {value:.1f} {unit}, budget {budget:g} {unit}"
            for name, budget, value, unit in measured if budget is not None and value > budget]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--attempts", type=int, choices=range(1, 33), default=5, metavar="1..32")
    parser.add_argument("--cold", action="store_true", help="read the program, its libraries and fonts from disk")
    parser.add_argument("--load", type=int, default=0, metavar="N", help="keep N busy processes running")
    parser.add_argument("--first-window-ms", type=float, help="budget from launch to the first frame")
    parser.add_argument("--next-window-ms", type=float, help="budget for a window of the running process")
    parser.add_argument("--idle-cpu-percent", type=float, help="budget of one core, with and without windows")
    parser.add_argument("--idle-rss-mib", type=float, help="budget after closing every window")
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    result = {"status": "failed", "machine": {"cpus": os.cpu_count(), "kernel": platform.release()},
              "cold": args.cold, "load": args.load}
    busy = [subprocess.Popen([sys.executable, "-c", "while True: pass"]) for _ in range(args.load)]
    try:
        with tempfile.TemporaryDirectory(prefix="canopa-files-") as directory:
            session = desktop.Session(Path(directory), output)
            try:
                result.update(measure(session, args))
                result["exceeded"] = exceeded(result, args)
                result["status"] = "failed" if result["exceeded"] else "passed"
            except BaseException as error:
                result["error"] = str(error)
                raise
            finally:
                try:
                    session.close()
                finally:
                    desktop.write_json(output / "summary.json", result)
    finally:
        for process in busy:
            process.kill()
            process.wait()
    print(json.dumps({**result["launch"]["median"], **result["resident"]}, indent=2))
    for line in result["exceeded"]:
        print(f"Over budget: {line}", file=sys.stderr)
    return int(bool(result["exceeded"]))


if __name__ == "__main__":
    sys.exit(main())
