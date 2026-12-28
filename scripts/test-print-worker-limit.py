#!/usr/bin/env python3
"""Check that restarting the portal never adds print workers to stuck ones.

A private FUSE file never finishes closing, which leaves each worker in
uninterruptible I/O that SIGKILL cannot end. Runs in its own user and mount
namespace. Needs fuse3 with its headers, a C compiler and the portal's library
test executable (`cargo test -p canopa-portal --lib --no-run`).
"""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
TEST = "print::worker::client::slots::tests::native_stalled_backend"
PDF = b"%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n"


def wait_for(condition, what, seconds=20):
    deadline = time.monotonic() + seconds
    while not condition():
        assert time.monotonic() < deadline, f"timed out: {what}"
        time.sleep(.05)


def workers(binary):
    """This run's print workers: PID to kernel state. They keep their name while exiting."""
    found = {}
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            status = dict(line.split(":\t", 1) for line in (entry / "status").read_text().splitlines() if ":\t" in line)
            if status["Name"] == binary.name[:15] and int(entry.name) not in EARLIER:
                found[int(entry.name)] = status["State"][0]
        except (OSError, KeyError):
            pass
    return found


EARLIER = {int(p.name) for p in Path("/proc").iterdir() if p.name.isdigit()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/xdg-desktop-portal-canopa")
    parser.add_argument("--harness", type=Path, required=True, help="canopa-portal library test executable")
    parser.add_argument("--restarts", type=int, default=4)
    args = parser.parse_args()
    if os.environ.get("CANOPA_PRINT_LIMIT_NAMESPACE") != "1":
        os.environ["CANOPA_PRINT_LIMIT_NAMESPACE"] = "1"
        os.execvp("unshare", ["unshare", "--user", "--map-root-user", "--mount", sys.executable, *sys.argv])
    binary, harness = args.binary.resolve(strict=True), args.harness.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="canopa-print-fuse-", dir="/tmp") as directory:
        root = Path(directory)
        mount = root / "mount"
        mount.mkdir()
        (root / "source.pdf").write_bytes(PDF)
        flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "fuse3"], text=True).split()
        subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", str(ROOT / "scripts/desktop-fixture/print-stalled-fuse.c"),
                        "-o", str(root / "fuse"), *flags], check=True)
        server = subprocess.Popen([str(root / "fuse"), str(mount), str(root / "source.pdf"), "workers"],
                                  stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)

        def backend():
            # Stuck workers keep the output open, so read it from a file.
            with (root / "output").open("w") as output:
                subprocess.run([str(harness), "--ignored", "--exact", TEST, "--nocapture"], check=True, timeout=60,
                               stdout=output, stderr=subprocess.STDOUT, env=dict(
                                   os.environ, CANOPA_PRINT_BINARY=str(binary), CANOPA_PRINT_SLOTS=str(root / "slots"),
                                   CANOPA_PRINT_STALLED_SOURCE=str(mount / "source.pdf")))
            return [line.split("snapshot=", 1)[1] for line in (root / "output").read_text().splitlines()
                    if "snapshot=" in line]

        try:
            wait_for((mount / "source.pdf").exists, "the FUSE mount")
            first = backend()
            assert len(first) == 2 and all("retirement is pending" in line for line in first), first
            stuck = workers(binary)
            assert len(stuck) == 2 and set(stuck.values()) == {"D"}, stuck
            for restart in range(args.restarts):
                refused = backend()
                assert len(refused) == 2 and all("Printing is paused" in line for line in refused), refused
                assert workers(binary) == stuck, f"restart {restart + 1}: {workers(binary)}"
            server.stdin.write(b"r")
            server.stdin.close()
            wait_for(lambda: not workers(binary), "released workers")
            assert backend() == ["complete", "complete"]
            print(f"passed: 2 stuck workers stayed 2 across {args.restarts} restarts; printing resumed after release")
        finally:
            if not server.stdin.closed:
                server.stdin.close()
            wait_for(lambda: not workers(binary), "workers left at teardown")
            subprocess.run(["umount", str(mount)], check=False)
            server.wait(timeout=10)


if __name__ == "__main__":
    main()
