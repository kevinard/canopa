#!/usr/bin/env python3
"""Launcher extension: search inside documents through GNOME LocalSearch.

Needs LocalSearch 3 (its index must cover your documents) and PyGObject with
TinySPARQL's introspection data.
"""
import hashlib
import json
import re
import sys

import gi

gi.require_version("Tracker", "3.0")
from gi.repository import Gio, Tracker

# One name for LocalSearch, the other for the same service before its renaming.
SERVICES = ("org.freedesktop.LocalSearch3", "org.freedesktop.Tracker3.Miner.Files")
QUERY = """
SELECT ?file fts:snippet(?document, "", "", "…", 16) {
  GRAPH tracker:Documents {
    ?document a nfo:Document ; fts:match ~match ; nie:isStoredAs ?file .
  }
}
ORDER BY DESC(fts:rank(?document))
LIMIT ~limit
"""


def connect():
    for service in SERVICES:
        try:
            return Tracker.SparqlConnection.bus_new(service, None, None)
        except gi.repository.GLib.Error as error:
            failure = error
    raise failure


def match_expression(query):
    """Every word must appear; the last one may still be incomplete.

    Punctuation and upper-case AND, OR or NOT are full-text search syntax.
    """
    words = re.findall(r"\w+", query.lower())
    return " ".join(words) + "*" if words else None


def search(query, limit):
    match = match_expression(query)
    if match is None:
        return
    statement = connect().query_statement(QUERY, None)
    statement.bind_string("match", match)
    # One more than shown tells whether there are others.
    statement.bind_int("limit", limit + 1)
    cursor = statement.execute(None)
    while cursor.next(None):
        file = Gio.File.new_for_uri(cursor.get_string(0)[0])
        path = file.get_path()
        if path is None or "\\udc" in ascii(path):
            continue  # Not local, or not a name JSON can carry.
        snippet = " ".join((cursor.get_string(1)[0] or "").split())
        yield {
            "id": hashlib.sha256(file.get_uri().encode()).hexdigest(),
            "label": file.get_basename(),
            "description": snippet or file.get_parent().get_path(),
            "icon": "x-office-document",
            "actions": [
                {"label": "Open", "action": {"type": "open", "path": path}},
                {"label": "Copy path", "action": {"type": "copy", "text": path}},
            ],
        }


def main():
    request = json.loads(sys.stdin.buffer.readline(8192))
    if request.get("protocol_version") != 1:
        raise ValueError("unsupported launcher protocol")
    limit = min(int(request["limit"]), 20)
    results = list(search(request["query"], limit))
    print(json.dumps({"protocol_version": 1, "results": results[:limit],
                      "more": len(results) > limit}))


if __name__ == "__main__":
    main()
