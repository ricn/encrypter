"""Loopback-only preview. Expose one prebuilt document, with no request log."""
from deployment import inventory, read_exact
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import argparse

OUT = Path(__file__).resolve().parents[2] / "target/guest-reader"


def reader(port=0, root=OUT):
    try:
        files = read_exact(root, {"index.html", "headers.txt", "SHA256SUMS"})
        saved = files.pop("SHA256SUMS")
    except OSError as error:
        raise ValueError("Missing or unreadable local reader. Rebuild before testing.") from error
    if saved != inventory(files):
        raise ValueError("Mixed or damaged local reader. Rebuild before testing.")
    headers = dict(line.split(": ", 1) for line in files["headers.txt"].decode().splitlines())

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            if self.path != "/" or self.headers.get("Host") != f"127.0.0.1:{self.server.server_port}":
                self.send_error(404)
                return
            self.send_response(200)
            for key, value in headers.items():
                self.send_header(key, value)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(files["index.html"])))
            self.end_headers()
            self.wfile.write(files["index.html"])

    return ThreadingHTTPServer(("127.0.0.1", port), Handler)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8765)
    args = parser.parse_args()
    try:
        server = reader(args.port)
    except ValueError as error:
        parser.error(str(error))
    with server:
        print(f"Local guest test http://127.0.0.1:{server.server_port}/", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
