"""Makes assets/country/land.bin and reach.txt: which locator squares have land in them, and how far each country goes.

    python tools/land.py <folder with the Natural Earth files>

They are made once, and a new list of countries does not need new ones. From Natural Earth, which is in the public domain
(naturalearthdata.com), these three files in the form of GeoJSON, version 5.1.2:
    ne_10m_land.geojson, ne_10m_minor_islands.geojson, ne_10m_admin_0_map_subunits.geojson
The middle of each country comes from cty.dat, which is in the program already.
"""

import json
import re
import sys
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent.parent / "assets" / "country"


def polygons(path):
    """All polygons of a file, each a list of rings, with the number of its feature."""
    for n, f in enumerate(json.loads(Path(path).read_text("utf-8"))["features"]):
        g = f["geometry"]
        for rings in [g["coordinates"]] if g["type"] == "Polygon" else g["coordinates"]:
            yield n, [np.array(r, float)[:, :2] for r in rings]


def square(lon, lat):
    """The number of a square, in the order that FT8 counts them."""
    x, y = np.clip(((lon + 180) / 2).astype(int), 0, 179), np.clip((lat + 90).astype(int), 0, 179)
    return x // 10 * 1800 + y // 10 * 100 + x % 10 * 10 + y % 10


def squares_with_land(files):
    land = np.zeros(32400, bool)
    middle = -179 + 2.0 * np.arange(180)
    for path in files:
        for _, rings in polygons(path):
            inside = np.zeros((180, 180), bool)
            for r in rings:
                # The coast itself, in steps of at most a twentieth of a degree.
                a, b = r[:-1], r[1:]
                for piece in np.split(np.arange(len(a)), np.arange(5000, len(a), 5000)):
                    n = int(np.ceil(np.abs(b[piece] - a[piece]).max() / 0.05)) + 1
                    t = np.linspace(0, 1, min(n, 8000))[:, None, None]
                    p = (a[piece] + t * (b[piece] - a[piece])).reshape(-1, 2) if n * len(piece) < 4e7 else r
                    land[square(p[:, 0], p[:, 1])] = True
                # The middle of a square is inside when a line to the west crosses the coast an odd number of times.
                for row in range(180):
                    y = row - 89.5
                    cross = (a[:, 1] > y) != (b[:, 1] > y)
                    if cross.any():
                        c, d = a[cross], b[cross]
                        x = np.sort(c[:, 0] + (y - c[:, 1]) / (d[:, 1] - c[:, 1]) * (d[:, 0] - c[:, 0]))
                        inside[row] ^= np.searchsorted(x, middle) % 2 == 1
            rows, columns = np.nonzero(inside)
            land[square(middle[columns], rows - 89.5)] = True
    return land


def km(lon, lat, points):
    a, b = np.radians([lon, lat]), np.radians(points)
    h = np.sin((b[:, 1] - a[1]) / 2) ** 2 + np.cos(a[1]) * np.cos(b[:, 1]) * np.sin((b[:, 0] - a[0]) / 2) ** 2
    return 2 * 6371 * np.arcsin(np.sqrt(np.clip(h, 0, 1)))


def countries():
    for record in (HERE / "cty.dat").read_text("latin-1").split(";"):
        f = [x.strip() for x in record.rsplit(":", 1)[0].split(":")]
        if len(f) == 8:
            # This list counts to the west.
            yield f[7].lstrip("*"), f[0], -float(f[5]), float(f[4])


def reach(path):
    """How far the land goes from the middle of each country, in hundreds of km."""
    shapes = {}
    for n, rings in polygons(path):
        shapes.setdefault(n, []).append(rings[0])
    for prefix, name, lon, lat in countries():
        # A country without a shape of its own is near something, and small.
        far = {n: 0 if any(inside(r, lon, lat) for r in s) else min(km(lon, lat, r).min() for r in s) for n, s in shapes.items()}
        mine = min(far, key=far.get)
        yield prefix, name, int(np.ceil(max(km(lon, lat, r).max() for r in shapes[mine]) / 100))


def inside(s, lon, lat):
    a, b = s[:-1], s[1:]
    cross = (a[:, 1] > lat) != (b[:, 1] > lat)
    c, d = a[cross], b[cross]
    return (c[:, 0] + (lat - c[:, 1]) / (d[:, 1] - c[:, 1]) * (d[:, 0] - c[:, 0]) < lon).sum() % 2 == 1


def main():
    folder = Path(sys.argv[1])
    land = squares_with_land([folder / "ne_10m_land.geojson", folder / "ne_10m_minor_islands.geojson"])
    # The smallest islands are on no map, but in the list of countries.
    middles = np.array([(lon, lat) for *_, lon, lat in countries()])
    land[square(middles[:, 0], middles[:, 1])] = True
    (HERE / "land.bin").write_bytes(np.packbits(land, bitorder="little").tobytes())
    lines = [f"{prefix} {far}" for prefix, _, far in reach(folder / "ne_10m_admin_0_map_subunits.geojson")]
    (HERE / "reach.txt").write_text("\n".join(lines) + "\n", "utf-8", newline="\n")
    print(f"{land.sum()} of 32400 squares have land, and {len(lines)} countries.")


if __name__ == "__main__":
    main()
