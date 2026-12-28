#!/usr/bin/env python3
"""Check that a file that never finishes closing cannot take over printing.

A private FUSE file never finishes closing, which leaves each print worker in
uninterruptible I/O that SIGKILL cannot end. Checks that the portal still answers
and starts helpers beside such a file, and that restarting it never adds workers
to stuck ones. Runs in its own user and mount namespace. Needs fuse3 with its
headers, a C compiler, dbus-daemon, PyGObject and the portal's library test
executable (`cargo test -p canopa-portal --lib --no-run`).
"""
import argparse
from contextlib import contextmanager
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from gi.repository import Gio, GLib

ROOT = Path(__file__).resolve().parents[1]
TEST = "print::worker::client::slots::tests::native_stalled_backend"
PDF = b"%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n"
BUS_CONFIG = """<busconfig><type>session</type><listen>unix:path={}</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy></busconfig>"""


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


def helpers(portal):
    """The last argument of each child: the helper's name once it runs, not before."""
    found = subprocess.run(["ps", "--ppid", str(portal), "-o", "args="], text=True, stdout=subprocess.PIPE).stdout
    return [line.split()[-1] for line in found.splitlines()]


EARLIER = {int(p.name) for p in Path("/proc").iterdir() if p.name.isdigit()}


@contextmanager
def stalled_file(root, name, *arguments):
    """A document whose close stalls for processes started with one of `arguments`."""
    mount = root / name
    mount.mkdir()
    server = subprocess.Popen([str(root / "fuse"), str(mount), str(root / "source.pdf"), *arguments],
                              stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)

    def release():
        if not server.stdin.closed:
            server.stdin.write(b"r")
            server.stdin.close()

    try:
        wait_for((mount / "source.pdf").exists, "the FUSE mount")
        yield mount / "source.pdf", release
    finally:
        release()
        deadline = time.monotonic() + 20
        while subprocess.run(["umount", str(mount)], check=False, stderr=subprocess.DEVNULL).returncode:
            if time.monotonic() > deadline:
                break
            time.sleep(.1)
        server.wait(timeout=10)


def check_portal(root, binary):
    """The running portal answers and starts helpers while a document stalls."""
    runtime = root / "portal"
    runtime.mkdir(mode=0o700)
    (runtime / "bus.conf").write_text(BUS_CONFIG.format(runtime / "bus"))
    address = f"unix:path={runtime / 'bus'}"
    environment = {"PATH": os.environ["PATH"], "HOME": str(runtime), "XDG_RUNTIME_DIR": str(runtime),
                   "DBUS_SESSION_BUS_ADDRESS": address}
    log = runtime / "log"
    with stalled_file(root, "portal-mount", "--experimental-print", "--print-worker") as (stalled, release), \
            log.open("w") as output:
        bus = subprocess.Popen(["dbus-daemon", "--nofork", f"--config-file={runtime / 'bus.conf'}"])
        portal = None
        try:
            wait_for((runtime / "bus").exists, "the private bus")
            portal = subprocess.Popen([str(binary), "--defaults", "--experimental-print",
                                       "--lockdown-policy", str(runtime / "policy.db"),
                                       "--print-recovery-store", str(runtime / "recovery")],
                                      env=environment, stdout=output, stderr=subprocess.STDOUT)
            connection = Gio.DBusConnection.new_for_address_sync(
                address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
                | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
            name = "org.freedesktop.impl.portal.desktop.canopa"
            path = "/org/freedesktop/portal/desktop"

            def read_setting():
                try:
                    connection.call_sync(name, path, "org.freedesktop.impl.portal.Settings", "Read", GLib.Variant(
                        "(ss)", ("org.freedesktop.appearance", "color-scheme")), None, 0, 2000, None)
                    return True
                except GLib.Error:
                    return False

            replies = {}

            def print_file(label, source):
                descriptors = Gio.UnixFDList.new()
                with source.open("rb") as file:
                    descriptors.append(file.fileno())
                request = f"{path}/request/{connection.get_unique_name()[1:].replace('.', '_')}/{label}"

                def finished(caller, result):
                    try:
                        replies[label] = caller.call_with_unix_fd_list_finish(result)[0].unpack()
                    except GLib.Error as error:
                        replies[label] = error.message

                connection.call_with_unix_fd_list(
                    name, path, "org.freedesktop.impl.portal.Print", "Print",
                    GLib.Variant("(osssha{sv})", (request, "", "", "Test", 0, {})),
                    None, 0, 60000, descriptors, None, finished)
                connection.flush_sync()

            def pump(condition, what, seconds=20):
                def ready():
                    while GLib.MainContext.default().iteration(False):
                        pass
                    return condition()
                wait_for(ready, what, seconds)

            wait_for(read_setting, "the portal")
            print_file("stalled", stalled)
            pump(lambda: helpers(portal.pid) == ["--print-worker"], "the worker of the stalled document")
            for _ in range(20):
                assert read_setting(), "Settings.Read did not answer"
            print_file("ordinary", root / "source.pdf")
            pump(lambda: "ordinary" in replies, "helpers beside the stalled worker", 8)
            # Its snapshot worker finished, and its dialog ran until it found no display.
            assert "neither WAYLAND_DISPLAY" in log.read_text(), log.read_text()
            for _ in range(20):
                assert read_setting(), "Settings.Read did not answer"
            assert "stalled" not in replies, replies
            release()
            pump(lambda: "stalled" in replies, "the released document")
        finally:
            release()
            if portal:
                portal.terminate()
                portal.wait(timeout=30)
            bus.terminate()
            bus.wait(timeout=10)


def check_restarts(root, binary, harness, restarts):
    """Restarted backends count the stuck workers of earlier ones."""
    with stalled_file(root, "mount", "--print-worker") as (stalled, release):
        def backend():
            # Stuck workers keep the output open, so read it from a file.
            with (root / "output").open("w") as output:
                subprocess.run([str(harness), "--ignored", "--exact", TEST, "--nocapture"], check=True, timeout=60,
                               stdout=output, stderr=subprocess.STDOUT, env=dict(
                                   os.environ, CANOPA_PRINT_BINARY=str(binary), CANOPA_PRINT_SLOTS=str(root / "slots"),
                                   CANOPA_PRINT_STALLED_SOURCE=str(stalled)))
            return [line.split("snapshot=", 1)[1] for line in (root / "output").read_text().splitlines()
                    if "snapshot=" in line]

        first = backend()
        assert len(first) == 2 and all("retirement is pending" in line for line in first), first
        stuck = workers(binary)
        assert len(stuck) == 2 and set(stuck.values()) == {"D"}, stuck
        for restart in range(restarts):
            refused = backend()
            assert len(refused) == 2 and all("Printing is paused" in line for line in refused), refused
            assert workers(binary) == stuck, f"restart {restart + 1}: {workers(binary)}"
        release()
        wait_for(lambda: not workers(binary), "released workers")
        assert backend() == ["complete", "complete"]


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
        (root / "source.pdf").write_bytes(PDF)
        flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "fuse3"], text=True).split()
        subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", str(ROOT / "scripts/desktop-fixture/print-stalled-fuse.c"),
                        "-o", str(root / "fuse"), *flags], check=True)
        check_portal(root, binary)
        print("passed: the portal answered and started helpers beside a stalled document")
        check_restarts(root, binary, harness, args.restarts)
        print(f"passed: 2 stuck workers stayed 2 across {args.restarts} restarts; printing resumed after release")


if __name__ == "__main__":
    main()
