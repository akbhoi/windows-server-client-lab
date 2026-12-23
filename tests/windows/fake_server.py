"""Stands in for Lab Manager's service: answers every report with the JSON in the given file.
It also serves two web pages of one colour each; a click on /one opens /two in a new tab. Their
title tells the page's size and the last mouse and keyboard event."""

import http.server
import socket
import sys


class Server(http.server.ThreadingHTTPServer):
    address_family = socket.AF_INET6

    def server_bind(self):
        # "localhost" is ::1 or 127.0.0.1: listen on both.
        self.socket.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
        super().server_bind()


PAGE = (
    '<title>Test page {0}</title><body style="margin:0;background:#{1}">'
    '<a href="/two" target="_blank" style="display:block;height:100vh"></a>'
    "<script>const name = document.title;"
    "const tell = e => document.title = [name, innerWidth, innerHeight, e.type,"
    " e.clientX, e.clientY, e.key].join(' ');"
    "for (const type of ['resize', 'mousemove', 'mousedown', 'click', 'keydown'])"
    " addEventListener(type, tell);</script>"
)


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        page = {"/one": ("one", "3366CC"), "/two": ("two", "CC6633")}.get(self.path)
        body = PAGE.format(*page).encode() if page else b""
        self.send_response(200 if page else 404)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        with open(sys.argv[1], "rb") as file:
            body = file.read()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


Server(("::", 8471), Handler).serve_forever()
