"""Builds the program to hand out: dist/armchaircopy.exe.

    python tools/build.py
    python tools/build.py --trial     a trial build instead: dist/trial/armchaircopy-<version>-trial.exe

The same as "cargo build --release --locked", but without the folders of this PC in the program. The
compiler puts them in messages about faults, and they show the name of the user.

A trial build can take newer versions from a pretend GitHub on the same PC (tools/pretend_release.py), and says that it is a
trial build. It is not for others.

If Hamlib is in this folder, as it comes out of its zip file, it goes along to dist. It stays whole, with its
licences in it: the program rigctld is under the GPL, and is used as a program of its own.
"""

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HOME = str(Path.home())


def main():
    trial = "--trial" in sys.argv
    cargo = ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]
    target = json.loads(subprocess.run(cargo, cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout)["target_directory"]
    # These replace the flags in .cargo/config.toml, so the one there is repeated.
    flags = ["-C", "target-feature=+crt-static", f"--remap-path-prefix={HOME}=home"]
    env = os.environ | {"CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags)}
    # A folder of its own, or every other build has to start again.
    folder = Path(target) / "dist"
    subprocess.run(["cargo", "build", "--release", "--locked", "--target-dir", str(folder), *(["--features", "trial"] if trial else [])], cwd=ROOT, env=env, check=True)
    exe = folder / "release" / "armchaircopy.exe"
    name = Path(HOME).name.lower().encode()
    if name in exe.read_bytes().lower():
        sys.exit("The name of the user of this PC is still in the program.")
    if trial:
        version = subprocess.run([exe, "--version"], check=True, stdout=subprocess.PIPE, text=True).stdout.split()
        assert version[2:] == ["trial"], version
        to = ROOT / "dist" / "trial" / f"armchaircopy-{version[1]}-trial.exe"
        to.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(exe, to)
        print(to.relative_to(ROOT).as_posix())
        return
    (ROOT / "dist").mkdir(exist_ok=True)
    shutil.copy2(exe, ROOT / "dist")
    for hamlib in ROOT.glob("hamlib*"):
        shutil.copytree(hamlib, ROOT / "dist" / hamlib.name, dirs_exist_ok=True)
        print(f"dist/{hamlib.name}")
    print(f"dist/armchaircopy.exe, {exe.stat().st_size / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
