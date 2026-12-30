"""A pretend GitHub on this PC, to try an update by hand before anything is published.

    python tools/pretend_release.py dist/trial/armchaircopy-0.5.1-trial.exe
    python tools/pretend_release.py dist/trial/armchaircopy-0.5.1-trial.exe --wrong-sum

Put an older trial build in a folder of its own, and start it with --update-server http://127.0.0.1:8123. Only trial builds know
that (python tools/build.py --trial), and they only take a trial build. The page is only there for this PC itself.
"""

import argparse
import hashlib
import json
import subprocess
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


def main():
    p = argparse.ArgumentParser()
    p.add_argument("program", type=Path)
    p.add_argument("--wrong-sum", action="store_true", help="the list of check sums does not fit the program")
    p.add_argument("--port", type=int, default=8123)
    a = p.parse_args()
    program = a.program.read_bytes()
    version = subprocess.run([a.program.resolve(), "--version"], check=True, stdout=subprocess.PIPE, text=True).stdout.split()[1]
    sums = f"{'0' * 64 if a.wrong_sum else hashlib.sha256(program).hexdigest()}  armchaircopy.exe\n".encode()
    assets = [{"name": n, "size": len(b)} for n, b in (("SHA256SUMS.txt", sums), ("armchaircopy.exe", program))]
    newest = {"tag_name": f"v{version}", "draft": False, "prerelease": False, "assets": assets}
    pages = {
        "/releases/latest": json.dumps(newest).encode(),
        f"/releases/download/v{version}/SHA256SUMS.txt": sums,
        f"/releases/download/v{version}/armchaircopy.exe": program,
    }

    class Answer(BaseHTTPRequestHandler):
        def do_GET(self):
            body = pages.get(self.path)
            self.send_response(200 if body else 404)
            self.send_header("Content-Length", str(len(body or b"")))
            self.end_headers()
            self.wfile.write(body or b"")

    print(f"Version {version} is on http://127.0.0.1:{a.port}. Ctrl+C stops it.")
    ThreadingHTTPServer(("127.0.0.1", a.port), Answer).serve_forever()


if __name__ == "__main__":
    main()
