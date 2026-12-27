"""dav-serve.py PORT-FILE: a small WebDAV server in memory for the desktop
test's `servers` case (roadmap M8.118), on a free port of 127.0.0.1, which
the VM reaches as 10.0.2.2. It writes the port to PORT-FILE, answers what
GVfs asks to list a folder and to send, fetch and delete a file, and runs
until it is killed. No package has one small enough for the test image."""
import sys
from email.utils import formatdate
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import quote, unquote
from xml.sax.saxutils import escape

files = {}


class Dav(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def answer(self, status, body=b"", **headers):
        self.send_response(status)
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def body(self):
        if self.headers.get("Transfer-Encoding", "").lower() != "chunked":
            return self.rfile.read(int(self.headers.get("Content-Length", 0)))
        whole = b""
        while size := int(self.rfile.readline().split(b";")[0], 16):
            whole += self.rfile.read(size)
            self.rfile.readline()
        self.rfile.readline()
        return whole

    def name(self):
        return unquote(self.path).strip("/")

    def do_OPTIONS(self):
        self.body()
        self.answer(200, DAV="1", Allow="OPTIONS, GET, HEAD, PUT, DELETE, PROPFIND")

    def do_PROPFIND(self):
        self.body()
        name = self.name()
        if name and name not in files:
            return self.answer(404)
        shown = [name]
        if not name and self.headers.get("Depth") != "0":
            shown += files
        rows = "".join(
            f"<D:response><D:href>/{escape(quote(one))}</D:href><D:propstat><D:prop>"
            + (f"<D:resourcetype/><D:getcontentlength>{len(files[one])}</D:getcontentlength>" if one
               else "<D:resourcetype><D:collection/></D:resourcetype>")
            + f"<D:getlastmodified>{formatdate(usegmt=True)}</D:getlastmodified></D:prop>"
            "<D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
            for one in shown)
        page = f'<?xml version="1.0" encoding="utf-8"?><D:multistatus xmlns:D="DAV:">{rows}</D:multistatus>'
        self.answer(207, page.encode(), Content_Type='application/xml; charset="utf-8"')

    def do_GET(self):
        self.body()
        if self.name() in files:
            self.answer(200, files[self.name()], Content_Type="application/octet-stream")
        else:
            self.answer(404 if self.name() else 200)

    do_HEAD = do_GET

    def do_PUT(self):
        new = self.name() not in files
        files[self.name()] = self.body()
        self.answer(201 if new else 204)

    def do_DELETE(self):
        self.body()
        self.answer(404 if files.pop(self.name(), None) is None else 204)

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    server = ThreadingHTTPServer(("127.0.0.1", 0), Dav)
    with open(sys.argv[1], "w") as port:
        port.write(str(server.server_port))
    server.serve_forever()
