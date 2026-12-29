"""Gets the recordings of WSJT-X that some tests need. They are not in this repository.

    python tools/samples.py

Where each comes from and its SHA-256 are in test-material/wsjtx-samples/WHERE-FROM.md. A file that is not
exactly the one meant is not kept.
"""

import hashlib
import re
import sys
import urllib.request
from pathlib import Path

FOLDER = Path(__file__).resolve().parent.parent / "test-material/wsjtx-samples"
ROW = re.compile(r"^\| `([^`]+)` \| <(https://[^>]+)> \| ([0-9a-f]{64}) \|$", re.M)


def main():
    rows = ROW.findall((FOLDER / "WHERE-FROM.md").read_text("utf-8"))
    assert len(rows) == 6, "WHERE-FROM.md cannot be read"
    wrong = 0
    for name, url, wanted in rows:
        fits = lambda b: hashlib.sha256(b).hexdigest() == wanted
        path = FOLDER / name
        if path.is_file() and fits(path.read_bytes()):
            print(f"{name}: is here")
            continue
        try:
            with urllib.request.urlopen(url, timeout=60) as answer:
                got = answer.read(10_000_000)
        except OSError as e:
            print(f"{name}: {e}")
            wrong += 1
            continue
        if fits(got):
            path.write_bytes(got)
        else:
            wrong += 1
        print(f"{name}: {'fetched' if fits(got) else 'is not the right file, and was not kept'}")
    sys.exit(bool(wrong))


if __name__ == "__main__":
    main()
