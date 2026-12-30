"""Makes the installer, dist/armchaircopy-setup.exe, the list of check sums of both files, and the text for the release page.

    python tools/build.py          first, for the program itself
    python tools/installer.py
    python tools/installer.py --only-sums     without the installer, for a trial without Inno Setup

It needs Inno Setup 6 (https://jrsoftware.org/isinfo.php), which is free. GitHub's PC for Windows has it.
"""

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "dist"


def compiler():
    places = [Path(os.environ[p]) / "Inno Setup 6" / "ISCC.exe" for p in ("ProgramFiles(x86)", "ProgramFiles") if p in os.environ]
    found = shutil.which("iscc") or next((str(p) for p in places if p.is_file()), None)
    return found or sys.exit("Inno Setup 6 is not on this PC.")


def version():
    cargo = ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]
    packages = json.loads(subprocess.run(cargo, cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout)["packages"]
    return next(p["version"] for p in packages if p["name"] == "armchaircopy")


def what_is_new():
    """The part of docs/new.md about this version. The button "See what is new" in the program leads there."""
    whole = (ROOT / "docs/new.md").read_text("utf-8")
    part = re.search(rf"^## Version {re.escape(version())}\n(.*?)(?=^## Version |\Z)", whole, re.M | re.S)
    if not part:
        sys.exit(f"docs/new.md has nothing about version {version()}.")
    # A link to another page of docs has to work on the release page too.
    pages = f"https://github.com/maferick/armchaircopy/blob/v{version()}/docs/"
    return re.sub(r"\]\((?!https?:)", f"]({pages}", part.group(1)).strip() + "\n"


def main():
    files = ["armchaircopy.exe"]
    says = subprocess.run([DIST / files[0], "--version"], check=True, stdout=subprocess.PIPE, text=True).stdout.strip()
    if says != f"armchaircopy {version()}":
        sys.exit(f"dist/armchaircopy.exe is {says}. Run tools/build.py first.")
    # Only a trial build knows this. With --version it opens no window.
    if subprocess.run([DIST / files[0], "--update-server", "http://127.0.0.1:9", "--version"], capture_output=True).returncode == 0:
        sys.exit("dist/armchaircopy.exe takes newer versions from elsewhere. That is only for trial builds.")
    if "--only-sums" not in sys.argv:
        files.insert(0, "armchaircopy-setup.exe")
        (DIST / files[0]).unlink(missing_ok=True)
        subprocess.run([compiler(), "/Qp", f"/DAppVersion={version()}", str(ROOT / "tools/installer.iss")], check=True)
    # The program reads this list before it updates itself, see src/update/release.rs.
    lines = [f"{hashlib.sha256((DIST / f).read_bytes()).hexdigest()}  {f}\n" for f in files]
    (DIST / "SHA256SUMS.txt").write_text("".join(lines), "ascii", newline="\n")
    (DIST / "new.md").write_text(what_is_new(), "utf-8", newline="\n")
    print("".join(lines), end="")


if __name__ == "__main__":
    main()
