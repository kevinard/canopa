#!/usr/bin/env python3
"""Read-only WebDAV server for one fixture folder, on a loopback port it reports."""
from email.utils import formatdate
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sys
from urllib.parse import quote, unquote, urlsplit
from xml.sax.saxutils import escape

root, port_file = Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2])


class Handler(SimpleHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def __init__(self, *arguments):
        super().__init__(*arguments, directory=str(root))

    def reply(self, status, body=b"", **headers):
        self.send_response(status)
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_OPTIONS(self):
        self.reply(200, DAV="1", Allow="OPTIONS, GET, HEAD, PROPFIND")

    def do_PROPFIND(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        path = (root / unquote(urlsplit(self.path).path).strip("/")).resolve()
        if not path.is_relative_to(root) or not path.exists():
            return self.reply(404)
        paths = [path, *(path.iterdir() if path.is_dir() and self.headers.get("Depth") != "0" else ())]
        self.reply(207, ('<?xml version="1.0" encoding="utf-8"?><D:multistatus xmlns:D="DAV:">'
                         + "".join(map(self.properties, paths)) + "</D:multistatus>").encode(),
                   Content_Type='application/xml; charset="utf-8"')

    @staticmethod
    def properties(path):
        stat = path.stat()
        href = quote("/" + str(path.relative_to(root)).removeprefix("."))
        kind = "<D:collection/>" if path.is_dir() else ""
        return (f"<D:response><D:href>{escape(href + '/' * path.is_dir() if href != '/' else href)}</D:href>"
                f"<D:propstat><D:prop><D:resourcetype>{kind}</D:resourcetype>"
                f"<D:getcontentlength>{stat.st_size}</D:getcontentlength>"
                f"<D:getlastmodified>{formatdate(stat.st_mtime, usegmt=True)}</D:getlastmodified>"
                "</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>")


server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
pending = port_file.with_suffix(".new")
pending.write_text(str(server.server_port))
pending.rename(port_file)
server.serve_forever()
