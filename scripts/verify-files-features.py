#!/usr/bin/env python3
"""Drive Files features through their accessibility tree in a private Niri session.

Controls are found by role and name, never by position. Each case starts its own
session with a temporary HOME; results are checked on disk where possible.
"""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import zipfile

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("desktop", ROOT / "scripts/validate-desktop.py")
desktop = importlib.util.module_from_spec(spec)
spec.loader.exec_module(desktop)
sys.path.insert(0, str(ROOT / "scripts"))
import native_accessibility  # noqa: E402
from native_compositor import helper_program  # noqa: E402

NIRI = ('animations { off; }\nxwayland-satellite { off; }\nhotkey-overlay { skip-at-startup; }\n'
        'layout { gaps 0; border { off; }; focus-ring { off; }; default-column-width { proportion 1.0; }; }\n')


class Files:
    """One Files process on a private bus, operated the way a screen reader does."""

    def __init__(self, session, binary, scheme, scale, settings=""):
        self.session = session
        self.binary = binary
        self.home = session.runtime / "home"
        self.folder = self.home / "Documents"
        self.folder.mkdir(parents=True)
        self.launches = session.runtime / "launches"
        self.launches.mkdir()
        self.config = session.runtime / "config/canopa/config.kdl"
        self.config.parent.mkdir(parents=True)
        self.config.write_text(f'schema-version 1\nappearance {{ color-scheme "{scheme}"; }}\n{settings}')
        self.data = session.runtime / "data"
        # Programs record their arguments, folder and activation token instead of running.
        self.record = session.runtime / "record"
        self.record.write_text(
            f"#!{sys.executable}\nimport json, os, sys, tempfile\n"
            "fd, name = tempfile.mkstemp(dir=" + repr(str(self.launches)) + ", prefix='.')\n"
            "with os.fdopen(fd, 'w') as stream:\n"
            "    json.dump({'argv': sys.argv[1:], 'cwd': os.getcwd(),\n"
            "               'token': os.environ.get('XDG_ACTIVATION_TOKEN')}, stream)\n"
            "os.rename(name, os.path.join(os.path.dirname(name), os.path.basename(name)[1:] + '.json'))\n")
        self.record.chmod(0o755)
        applications = self.data / "applications"
        applications.mkdir(parents=True)
        for name, label in (("fixture-viewer", "Fixture viewer"), ("fixture-editor", "Fixture editor")):
            (applications / f"{name}.desktop").write_text(
                f"[Desktop Entry]\nType=Application\nName={label}\nExec={self.record} {name} %f\n"
                "MimeType=text/plain;\nTerminal=false\n")
        self.mimeapps = self.config.parent.parent / "mimeapps.list"
        self.mimeapps.write_text("[Default Applications]\ntext/plain=fixture-viewer.desktop;\n")
        tools = session.runtime / "bin"
        tools.mkdir()
        (tools / "xdg-terminal-exec").write_text(f'#!/bin/sh\nexec {self.record} terminal "$@"\n')
        (tools / "xdg-terminal-exec").chmod(0o755)
        session.env.update(HOME=str(self.home), PATH=f"{tools}:{session.env['PATH']}", RUST_BACKTRACE="1")
        session.start_niri(NIRI, width=round(1280 * scale), height=round(800 * scale), scale=scale)
        native_accessibility.start(session)
        session.start(["wtype", "-s", "600000"], "keyboard.log")

    def start(self):
        self.process = self.session.start([str(self.binary), str(self.folder)], "files.log")
        self.window("Documents")
        self.wait_listed("folder")

    def windows(self):
        return json.loads(self.session.run(["niri", "msg", "--json", "windows"]))

    def window(self, name):
        title = f"{name} — Canopa Files"
        window = self.session.wait_for(
            lambda: next((w for w in self.windows() if w["title"] == title), None), title)
        time.sleep(.25)
        return window

    def closed(self, name):
        title = f"{name} — Canopa Files"
        self.session.wait_for(lambda: all(w["title"] != title for w in self.windows()), f"{name} closes")

    def key(self, *names, modifiers=()):
        held = [argument for name in modifiers for argument in ("-M", name)]
        freed = [argument for name in reversed(modifiers) for argument in ("-m", name)]
        self.session.run(["wtype", *held, *[a for name in names for a in ("-k", name)], *freed])
        time.sleep(.25)

    def text(self, value):
        self.session.run(["wtype", value])
        time.sleep(.25)

    def node(self, name, *options, role=None):
        return native_accessibility.request(
            self.session, "--window", "canopa-files", "--name", name,
            *(["--role", role] if role else []), *options)

    def click(self, name, role):
        self.node(name, "--click", role=role)
        time.sleep(.3)

    def nodes(self, role):
        found = native_accessibility.request(self.session, "--window", "canopa-files", "--dump")
        return {name: states for kind, name, states in json.loads(found) or [] if kind == role}

    def wait_listed(self, *names, role="list item"):
        self.session.wait_for(lambda: set(names) <= set(self.nodes(role)), f"{role} {names}")

    def wait_unlisted(self, name):
        self.session.wait_for(lambda: name not in self.nodes("list item"), f"{name} leaves the list")

    def menu(self, item, *steps):
        self.click(item, "list item")
        self.key("F10", modifiers=("shift",))
        for step in steps:
            self.click(step, "menu item")

    def actions(self, *steps):
        self.click("Actions", "button")
        for step in steps:
            self.click(step, "menu item")

    def launched(self, description):
        """The next recorded launch."""
        path = self.session.wait_for(lambda: next(self.launches.glob("*.json"), None), description)
        launch = json.loads(path.read_text())
        path.unlink()
        return launch


def watch(files):
    """Changes by other programs show without a refresh, and keep the selection."""
    files.start()
    files.click("notes.txt", "list item")
    (files.folder / "arrived.txt").write_text("new\n")
    files.wait_listed("arrived.txt")
    (files.folder / "arrived.txt").rename(files.folder / "renamed.txt")
    files.wait_listed("renamed.txt")
    files.wait_unlisted("arrived.txt")
    (files.folder / "renamed.txt").unlink()
    files.wait_unlisted("renamed.txt")
    assert "SELECTED" in files.nodes("list item")["notes.txt"], "a refresh lost the selection"
    return ["another program's create, rename and delete appear in the open folder",
            "the selection survives the refreshes"]


def deletion(files):
    """Delete permanently and Empty Trash ask first; Cancel keeps everything."""
    files.start()
    target = files.folder / "notes.txt"
    files.click("notes.txt", "list item")
    files.key("Delete", modifiers=("shift",))
    files.window("Delete permanently?")
    files.click("Cancel", "button")
    files.closed("Delete permanently?")
    assert target.exists(), "Cancel deleted the file"
    files.menu("notes.txt", "Delete permanently…")
    files.window("Delete permanently?")
    files.click("Delete permanently", "button")
    files.session.wait_for(lambda: not target.exists(), "confirmed permanent deletion")
    files.wait_unlisted("notes.txt")
    trash = files.data / "Trash/files"
    assert not trash.exists() or not any(trash.iterdir()), "a permanent deletion went to Trash"

    files.click("folder", "list item")
    files.key("Delete")
    # Trash stores items under names of its own.
    payload = lambda: list(trash.glob("*/inside.txt"))  # noqa: E731
    files.session.wait_for(payload, "the folder in Trash")
    files.click("Trash", "list item")
    files.window("Trash")
    files.wait_listed("folder")
    files.click("Empty Trash…", "button")
    question = next(w["title"] for w in files.windows() if "mpty" in w["title"])
    files.click("Cancel", "button")
    files.closed(question.removesuffix(" — Canopa Files"))
    assert payload(), "Cancel emptied Trash"
    files.click("Empty Trash…", "button")
    files.click("Empty Trash", "button")
    files.session.wait_for(lambda: not any(trash.iterdir()), "an empty Trash folder")
    assert not any((files.data / "Trash/info").iterdir()), "Empty Trash left metadata"
    return ["Cancel keeps the file and the Trash", "Delete permanently bypasses Trash",
            "Empty Trash removes payloads and metadata"]


def open_with(files):
    """Applications and trust prompts start exactly what was chosen."""
    script = files.folder / "run.sh"
    script.write_text(f"#!/bin/sh\nexec {files.record} script\n")
    script.chmod(0o755)
    (files.folder / "local.desktop").write_text(
        f"[Desktop Entry]\nType=Application\nName=Local launcher\nExec={files.record} launcher\n")
    files.start()
    notes = str(files.folder / "notes.txt")
    files.click("notes.txt", "list item")
    files.key("Return")
    launch = files.launched("the default application")
    assert launch["argv"] == ["fixture-viewer", notes], launch
    assert launch["token"], "the default application got no activation token"
    files.menu("notes.txt", "Open with", "Fixture editor")
    assert files.launched("the chosen application")["argv"] == ["fixture-editor", notes]

    files.menu("notes.txt", "Open with", "Other application…")
    files.window("Open With")
    files.click("Fixture editor", "list item")
    files.click("Set as default for text/plain", "check box")
    files.click("Open", "button")
    launch = files.launched("the application chosen in the dialog")
    assert launch["argv"] == ["fixture-editor", notes] and launch["token"], launch
    files.closed("Open With")
    files.session.wait_for(lambda: "text/plain=fixture-editor.desktop" in files.mimeapps.read_text(),
                           "the new default application")
    files.session.wait_for(lambda: next(w for w in files.windows() if w["title"].startswith("Documents"))["is_focused"],
                           "focus returns to the browser")

    files.click("run.sh", "list item")
    files.key("Return")
    files.window("Run this script?")
    files.click("Cancel", "button")
    files.closed("Run this script?")
    files.key("Return")
    files.window("Run this script?")
    files.click("Run", "button")
    launch = files.launched("the script")
    assert launch["argv"] == ["script"] and launch["cwd"] == str(files.folder), launch
    files.click("run.sh", "list item")
    files.key("Return")
    files.window("Run this script?")
    files.click("Run in Terminal", "button")
    assert files.launched("the script in a terminal")["argv"] == ["terminal", str(script)]

    files.click("local.desktop", "list item")
    files.key("Return")
    files.window("Untrusted application launcher")
    files.click("Launch", "button")
    assert files.launched("the reviewed launcher")["argv"] == ["launcher"]
    assert not any(files.launches.glob("*.json")), "a cancelled prompt launched something"
    return ["Return and Open with pass the file and an activation token",
            "the Open With dialog changes the default application and returns focus",
            "scripts and untrusted launchers start only after their prompt"]


def archives(files):
    """Compress and extract through the menu, without replacing anything."""
    files.start()
    for index, (format, suffix) in enumerate(((None, "zip"), (".tar.zst", "tar.zst"))):
        files.menu("folder", "Compress…")
        files.window("Compress")
        if format:
            files.click(format, "radio button")
        files.click("Compress", "button")
        archive = files.folder / f"folder.{suffix}"
        files.session.wait_for(archive.exists, archive.name)
        files.wait_listed(archive.name)
        files.menu(archive.name, "Extract here")
        extracted = files.folder / f"folder ({index + 2})"
        files.session.wait_for((extracted / "inside.txt").exists, f"{extracted.name} from {archive.name}")
        assert (extracted / "inside.txt").read_text() == "inside\n"
    assert (files.folder / "folder/inside.txt").read_text() == "inside\n"
    with zipfile.ZipFile(files.folder / "folder.zip") as archive:
        assert "folder/inside.txt" in archive.namelist()
    return ["zip and tar.zst archives hold the folder",
            "Extract here takes the next free name instead of replacing"]


def creation(files):
    """New document from Templates, Open in terminal and bulk Rename with Undo."""
    templates = files.home / "Templates"
    templates.mkdir()
    (templates / "Letter.txt").write_text("Dear reader\n")
    files.start()
    files.actions("New document", "Letter")
    files.window("New document")
    files.key("Return")
    letter = files.folder / "Letter.txt"
    files.session.wait_for(letter.exists, "a document from the template")
    assert letter.read_text() == "Dear reader\n"
    files.closed("New document")
    files.actions("Open in terminal")
    launch = files.launched("a terminal")
    assert launch["argv"][0] == "terminal" and str(files.folder) in "".join(launch["argv"]), launch
    assert launch["cwd"] == str(files.folder)

    before = {path.name for path in files.folder.iterdir()}
    files.click("notes.txt", "list item")
    files.key("a", modifiers=("ctrl",))
    files.key("F2")
    files.window(f"Rename {len(before)} items")
    files.click("Add text", "radio button")
    files.node("Before the name", "--value", "draft-", role="entry")
    time.sleep(.3)
    files.click("Rename", "button")
    names = lambda: {path.name for path in files.folder.iterdir()}  # noqa: E731
    files.session.wait_for(lambda: names() == {f"draft-{name}" for name in before}, "every item renamed")
    files.window("Documents")
    files.key("z", modifiers=("ctrl",))
    files.session.wait_for(lambda: names() == before, "one Undo restores every name")
    return ["a template becomes a new document", "the terminal opens in the folder",
            "bulk Rename previews, applies and undoes as one step"]


def recent(files):
    """Opened files are recorded for the desktop and listed in Recent."""
    files.start()
    files.click("notes.txt", "list item")
    files.key("Return")
    files.launched("the default application")
    bookmarks = files.data / "recently-used.xbel"
    files.session.wait_for(lambda: bookmarks.exists() and "notes.txt" in bookmarks.read_text(),
                           "the shared recent list")
    files.click("Recent", "list item")
    files.window("Recent")
    files.wait_listed("notes.txt")
    files.click("notes.txt", "list item")
    files.click("Show in folder", "button")
    files.window("Documents")
    files.session.wait_for(lambda: "SELECTED" in files.nodes("list item").get("notes.txt", []),
                           "the recent file selected in its folder")
    return ["opening a file records it in recently-used.xbel", "Recent lists it and shows its folder"]


def thumbnails(files):
    """Image previews are generated once into the shared thumbnail cache."""
    Image.new("RGB", (640, 480), (24, 160, 120)).save(files.folder / "photo.png")
    files.start()
    files.click("View: Columns", "button")
    files.click("Icons", "menu item")
    cache = Path(files.session.env["XDG_CACHE_HOME"]) / "thumbnails"
    stored = files.session.wait_for(lambda: list(cache.glob("*/*.png")), "a cached thumbnail")
    with Image.open(stored[0]) as image:
        assert image.info["Thumb::URI"] == (files.folder / "photo.png").as_uri(), image.info
        color = image.convert("RGB").getpixel((image.width // 2, image.height // 2))
    assert all(abs(a - b) < 12 for a, b in zip(color, (24, 160, 120))), color
    files.session.wait_for(lambda: shows(files.session.capture("thumbnail.png"), (24, 160, 120)),
                           "the thumbnail in the listing")
    return ["the thumbnail is cached under its file URI", "the listing draws it"]


def search_filters(files):
    """Type, date and size narrow a search on their own and together."""
    Image.new("RGB", (32, 32)).save(files.folder / "old.png")
    os.utime(files.folder / "old.png", (1262304000,) * 2)
    Image.new("RGB", (32, 32)).save(files.folder / "folder/new.png")
    with (files.folder / "large.png").open("wb") as stream:
        stream.truncate(2 << 20)
    files.start()

    def results():
        listed = json.loads(native_accessibility.request(files.session, "--window", "canopa-files", "--dump"))
        start = next((i for i, row in enumerate(listed) if row[:2] == ["list box", "Search results"]), None)
        return start is not None and {name for kind, name, _ in listed[start:] if kind == "list item"}

    def expect(names):
        files.session.wait_for(lambda: results() == names, f"search results {names}")

    files.click("Search filenames", "button")
    for _ in ("Folders", "Documents", "Images"):
        files.click("Type", "combo box")
    expect({"old.png", "large.png"})
    files.click("Include subfolders", "check box")
    expect({"old.png", "new.png", "large.png"})
    files.click("Modified", "combo box")
    expect({"new.png", "large.png"})
    files.click("Size", "combo box")
    expect({"new.png"})
    files.click("Close search", "button")
    files.wait_listed("notes.txt", "folder")
    return ["a type filter searches without a name, with or without subfolders", "date and size filters narrow it further",
            "closing the search returns to the folder"]


def network(files):
    """A server is reached from Connect to Server, browsed, copied from and bookmarked."""
    share = files.session.runtime / "share"
    (share / "Reports").mkdir(parents=True)
    (share / "Reports/summary.txt").write_text("from the server\n")
    port = files.session.runtime / "webdav-port"
    files.session.start([sys.executable, str(ROOT / "scripts/desktop-fixture/files-webdav.py"),
                         str(share), str(port)], "webdav.log")
    files.session.wait_for(port.exists, "private WebDAV server")
    files.session.start([str(helper_program("gvfsd"))], "gvfsd.log")
    files.session.wait_for((files.session.runtime / "gvfs").is_dir, "private GVFS")
    files.start()
    files.click("Other Locations…", "list item")
    files.window("Connect to Server")
    files.node("Server address", "--value", f"dav://127.0.0.1:{port.read_text()}/", role="entry")
    files.click("Add to bookmarks", "check box")
    files.click("Connect", "button")
    files.closed("Connect to Server")
    files.wait_listed("Reports")
    files.click("Reports", "list item")
    files.key("Return")
    files.window("Reports")
    files.wait_listed("summary.txt")
    files.click("summary.txt", "list item")
    files.key("c", modifiers=("ctrl",))
    files.click("Documents", "list item")
    files.window("Documents")
    files.key("v", modifiers=("ctrl",))
    copy = files.folder / "summary.txt"
    files.session.wait_for(copy.exists, "a copy from the server")
    assert copy.read_text() == "from the server\n"
    bookmarks = files.config.parent.parent / "gtk-3.0/bookmarks"
    assert f"dav://127.0.0.1:{port.read_text()}" in bookmarks.read_text(), bookmarks.read_text()
    return ["Connect to Server mounts and opens a WebDAV address", "a file copies from the server",
            "the server is bookmarked for GTK applications too"]


def live_preferences(files):
    """Preferences apply to open windows; Properties can sit beside the listing."""
    files.start()
    files.click("View: Columns", "button")
    files.click("List", "menu item")
    files.actions("Preferences…")
    files.window("Preferences")
    files.click("In a side panel", "button")
    files.session.wait_for(lambda: re.search(r'properties "?panel', files.config.read_text()),
                           "the saved preference")
    files.click("Close window", "button")
    files.closed("Preferences")
    files.session.wait_for(lambda: "Kind" in files.nodes("label"), "Properties beside the listing")
    assert len(files.windows()) == 1, "the panel opened a window"
    files.click("notes.txt", "list item")
    notes = files.folder / "notes.txt"
    files.click("Access", "button")
    files.click("Allow executing as a program", "check box")
    files.session.wait_for(lambda: notes.stat().st_mode & 0o100, "the executable permission")
    files.click("folder", "list item")
    files.session.wait_for(lambda: "Allow executing as a program" not in files.nodes("check box"),
                           "the panel follows the selection")
    return ["a changed preference applies to the open window", "the panel edits permissions",
            "the panel follows the selection"]


def custom_actions(files):
    """Conditions decide where an action is offered, however it is invoked."""
    files.config.write_text(files.config.read_text() + f"""
files {{
  toolbar "back" "action:text" "location" "search"
  action "text" name="One text file" command="{files.record} text %F" shortcut="<Control><Alt>t" toolbar=#true {{
    selection min=1 max=1 files=#true directories=#false
    patterns "*.txt"
  }}
  action "folders" name="Folders only" command="{files.record} folders %F" {{
    selection min=1 files=#false directories=#true
  }}
  action "pair" name="Exactly two" command="{files.record} pair %N" shortcut="<Control><Alt>p" {{
    selection min=2 max=2 files=#true directories=#true
  }}
}}
""")
    (files.folder / "picture.png").write_bytes(b"")
    files.start()
    notes, folder = files.folder / "notes.txt", files.folder / "folder"
    offered = {"One text file", "Folders only", "Exactly two"}

    def expect(names):
        """What the selection's context menu offers."""
        files.key("F10", modifiers=("shift",))
        files.session.wait_for(lambda: "Copy" in files.nodes("menu item"), "the context menu")
        assert offered & set(files.nodes("menu item")) == names, files.nodes("menu item")
        files.key("Escape")

    def refused(shortcut):
        files.key(shortcut, modifiers=("ctrl", "alt"))
        time.sleep(.5)
        assert not any(files.launches.glob("*.json")), f"{shortcut} ran an action that does not apply"

    window = files.window("Documents")
    for width in (window["layout"]["window_size"][0], 480):
        files.session.run(["niri", "msg", "action", "set-window-width", "--id", str(window["id"]), str(width)])
        files.session.wait_for(lambda: files.windows()[0]["layout"]["window_size"][0] == width, f"a {width} px window")
        time.sleep(.3)
        files.click("picture.png", "list item")
        expect(set())
        refused("t")
        files.click("folder", "list item")
        expect({"Folders only"})
        refused("t")
        files.menu("folder", "Folders only")
        assert files.launched("the folder action")["argv"] == ["folders", str(folder)]
        files.click("notes.txt", "list item")
        expect({"One text file"})
        refused("p")
        files.click("One text file", "button")
        launch = files.launched("the toolbar action")
        assert launch["argv"] == ["text", str(notes)] and launch["cwd"] == str(files.folder), launch
        files.key("t", modifiers=("ctrl", "alt"))
        assert files.launched("the shortcut action")["argv"] == ["text", str(notes)]
        # Three items, then the folder and one file.
        files.key("a", modifiers=("ctrl",))
        expect(set())
        refused("p")
        files.click("folder", "list item")
        files.key("Down", modifiers=("shift",))
        expect({"Exactly two"})
        files.key("p", modifiers=("ctrl", "alt"))
        launch = files.launched("the action on two items")
        assert launch["argv"][0] == "pair" and set(launch["argv"][1:]) == {"folder", "notes.txt"}, launch
    return ["patterns, kinds and selection size decide what the context menu offers",
            "the toolbar, context menu and shortcut run the same command, also in a narrow window",
            "a shortcut never runs an action that does not apply"]


def interrupted_actions(files):
    """A killed Files shows its unfinished actions, and runs none by itself."""
    release = files.session.runtime / "release"
    files.config.write_text(files.config.read_text() + f"""
files {{
  action "wait" name="Wait and record" command="sh -c 'echo x >> \\"$1/starts\\"; while [ ! -e {release} ]; do sleep 0.1; done' sh %d" shortcut="<Control><Alt>w"
  action "record" name="Record" command="{files.record} record %f" shortcut="<Control><Alt>r"
}}
""")
    files.start()
    files.click("notes.txt", "list item")
    files.key("r", modifiers=("ctrl", "alt"))
    files.launched("the finished action")
    files.key("w", modifiers=("ctrl", "alt"))
    starts = files.folder / "starts"
    files.session.wait_for(starts.exists, "the running action")
    files.process.kill()
    files.process.wait()
    files.session.retire(files.process)
    files.start()
    files.key("j", modifiers=("ctrl",))
    files.window("Operations")
    files.session.wait_for(lambda: {"Run again", "Show output", "Dismiss"} <= set(files.nodes("button")),
                           "the interrupted and the finished action")
    files.session.capture("interrupted.png")
    time.sleep(1)
    assert starts.read_text() == "x\n", "the interrupted action ran by itself"
    release.touch()
    files.click("Run again", "button")
    files.session.wait_for(lambda: starts.read_text() == "x\nx\n", "the second run")
    files.session.wait_for(lambda: "Run again" not in files.nodes("button"), "the replaced request")
    for _ in range(2):
        files.click("Dismiss", "button")
    files.session.wait_for(lambda: "Dismiss" not in files.nodes("button"), "no saved actions")
    assert not any(files.session.runtime.glob("**/custom-actions/*.json")), "a dismissed action is still saved"
    return ["after a kill, the finished action keeps its result and the unfinished one is interrupted",
            "it runs again only on request", "Dismiss forgets both"]


def changed_version(files):
    """Undo asks before it returns a saved version that changed after the Replace."""
    report, incoming = files.folder / "report.txt", files.home / "Downloads/report.txt"
    incoming.parent.mkdir()
    report.write_text("first version\n")
    incoming.write_text("second version\n")
    files.start()
    files.click("Downloads", "list item")
    files.window("Downloads")
    files.click("report.txt", "list item")
    files.key("c", modifiers=("ctrl",))
    files.click("Documents", "list item")
    files.window("Documents")
    files.key("v", modifiers=("ctrl",))
    files.window("File conflict")
    files.click("Replace", "button")
    files.closed("File conflict")
    files.session.wait_for(lambda: report.read_text() == "second version\n", "the replaced file")
    saved = next(path for path in files.folder.rglob("*")
                 if path.is_file() and path.read_text() == "first version\n")

    def answer(choice, write=None):
        files.key("z", modifiers=("ctrl",))
        files.window("Undo needs a decision")
        assert report.read_text() == "second version\n", "Undo wrote before the decision"
        if write:
            saved.write_text(write)
        files.click(choice, "button")
        files.closed("Undo needs a decision")

    saved.write_text("first version, edited\n")
    answer("Skip")
    # The answer covers only the version it was asked about.
    answer("Use saved version", write="first version, edited again\n")
    time.sleep(1)
    assert report.read_text() == "second version\n", "Undo used a version nobody reviewed"
    assert saved.read_text() == "first version, edited again\n"
    answer("Use saved version")
    files.session.wait_for(lambda: report.read_text() == "first version, edited again\n", "the reviewed version")
    assert incoming.read_text() == "second version\n", "Undo changed the copied source"
    return ["Undo asks about a changed saved version, and Skip leaves both versions",
            "a version that changes during the review is not used", "the reviewed version returns"]


def offline_recovery(files):
    """An Undo interrupted on a drive waits for it, and Reconcile finishes it."""
    session = files.session
    modules = session.runtime / "gio-modules"
    modules.mkdir()
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "gio-2.0"], text=True).split()
    session.run(["cc", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror",
                 str(ROOT / "scripts/desktop-fixture/files-volume-monitor.c"),
                 "-o", str(modules / "libcanopa-volume-fixture.so"), *flags])
    volumes = session.runtime / "volumes"
    drive = volumes / "Fixture USB"
    drive.mkdir(parents=True)
    session.env.update(GIO_EXTRA_MODULES=str(modules), GIO_USE_VOLUME_MONITOR="unix",
                       GIO_USE_VFS="local", CANOPA_FIXTURE_VOLUMES=str(volumes))
    source = files.folder / "report.bin"
    source.write_bytes(b"Kept on the drive.\n" * (1 << 20))
    files.start()
    files.click("report.bin", "list item")
    files.key("c", modifiers=("ctrl",))
    files.click("Fixture USB", "list item")
    files.window("Fixture USB")
    files.key("v", modifiers=("ctrl",))
    copy = drive / "report.bin"
    files.wait_listed("report.bin")
    session.wait_for(lambda: copy.exists() and copy.stat().st_size == source.stat().st_size, "the copy on the drive")
    time.sleep(1)

    evidence = session.output / "interrupted-process.json"
    watcher = session.start([sys.executable, str(ROOT / "scripts/desktop-fixture/files-interrupted.py"),
                             str(files.process.pid), str(drive), str(evidence)], "interruption-watcher.log")
    # The watcher kills Files mid-Undo; both exits are expected.
    exits = (files.process, watcher)
    for process in exits:
        session.processes.remove(process)
    try:
        files.key("z", modifiers=("ctrl",))
        assert watcher.wait(timeout=50) == 0, "the Undo was not interrupted"
        files.process.wait(timeout=10)
    finally:
        session.processes += [process for process in exits if process.poll() is None]
    taken = Path(json.loads(evidence.read_text())["quarantine"])
    payload = taken.read_bytes()
    assert payload == source.read_bytes()
    (volumes / "unmounted").touch()
    before = sorted(drive.rglob("*"))

    # Whether the drive is mounted is the monitor's word; its folder stays reachable.
    files.start()
    files.window("Recovery")
    unavailable = "The device for this location is unavailable. Reconnect the intended device and retry the operation."
    assert unavailable not in files.nodes("label")
    files.click("Reconcile interrupted work", "button")
    session.wait_for(lambda: unavailable in files.nodes("label"), "the refusal while the drive is offline")
    session.capture("offline.png")
    assert sorted(drive.rglob("*")) == before and taken.read_bytes() == payload, "an offline drive was changed"

    files.click("Fixture USB", "list item")
    files.window("Fixture USB")
    files.click("Reconcile interrupted work", "button")
    preserved = lambda: any("work folder still holds preserved work" in label for label in files.nodes("label"))  # noqa: E731
    session.wait_for(preserved, "the finished Undo")
    assert not copy.exists() and taken.read_bytes() == payload, "finishing the Undo lost the copy it had taken"
    files.click("Working files", "list item")
    files.click("Keep in Recovery", "button")
    session.wait_for(lambda: not preserved(), "the copy kept in Recovery")
    session.wait_for(lambda: "Reconcile interrupted work" not in files.nodes("button"), "nothing left to reconcile")
    session.capture("kept.png")
    session.retire(files.process)
    files.start()
    time.sleep(2)
    assert len(files.windows()) == 1, "Recovery still asks about finished work"
    assert taken.read_bytes() == payload and source.read_bytes() == payload
    return ["startup and Reconcile leave an offline drive untouched and name the missing device",
            "once the drive is back, Reconcile finishes the Undo and keeps the copy it had taken",
            "after Keep in Recovery, nothing is left to reconcile and the next start asks nothing"]


def shows(frame, color):
    """Whether a visible area of the frame has this color."""
    small = frame.reduce(4)
    matching = sum(all(abs(a - b) < 16 for a, b in zip(pixel, color)) for pixel in small.getdata())
    return matching >= 20


CASES = {
    "watch": watch,
    "deletion": deletion,
    "open-with": open_with,
    "archives": archives,
    "creation": creation,
    "recent": recent,
    "thumbnails": thumbnails,
    "search-filters": search_filters,
    "network": network,
    "live-preferences": live_preferences,
    "custom-actions": custom_actions,
    "interrupted-actions": interrupted_actions,
    "changed-version": changed_version,
    "offline-recovery": offline_recovery,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--case", choices=CASES, required=True)
    parser.add_argument("--scheme", choices=("dark", "light"), default="dark")
    parser.add_argument("--scale", type=float, default=1.)
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    result = {"status": "failed", "case": args.case, "scheme": args.scheme, "scale": args.scale, "checks": []}
    with tempfile.TemporaryDirectory(prefix="canopa-files-native-") as directory:
        session = desktop.Session(Path(directory), output)
        try:
            files = Files(session, args.binary.resolve(), args.scheme, args.scale)
            (files.folder / "notes.txt").write_text("notes\n")
            (files.folder / "folder").mkdir()
            (files.folder / "folder/inside.txt").write_text("inside\n")
            result["checks"] = CASES[args.case](files)
            assert files.process.poll() is None, "Files exited"
            log = (output / "files.log").read_text()
            assert "panicked" not in log, log
            result["status"] = "passed"
        except BaseException as error:
            result["error"] = str(error)
            try:
                result["windows"] = files.windows()
                result["tree"] = json.loads(native_accessibility.request(session, "--window", "canopa-files", "--dump"))
                session.capture("failure.png")
            except Exception:
                pass
            raise
        finally:
            try:
                session.close()
                # A stopped gvfsd-fuse leaves its mount point behind.
                if args.case == "network":
                    subprocess.run(["fusermount3", "-uqz", session.runtime / "gvfs"])
            finally:
                desktop.write_json(output / "summary.json", result)
    print(json.dumps(result))


if __name__ == "__main__":
    main()
