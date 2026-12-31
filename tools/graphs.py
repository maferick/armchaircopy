"""Makes the graphs of docs/decoder.md, from the numbers written here.

    python tools/graphs.py            write the files
    python tools/graphs.py --check    fail if they are not up to date
"""

import sys
from html import escape
from pathlib import Path

DOCS = Path(__file__).resolve().parent.parent / "docs"
WIDE = 960
INK, SOFT, LINE = "#1f2428", "#57606a", "#c9ced4"
# These can also be told apart by who is colour-blind, and in grey.
THEIRS, LIB, OURS, DEEP, SUM = "#8a9199", "#b8860b", "#0072b2", "#003f63", "#d55e00"

# Half of the messages are read at this strength, in dB. Measured, or only calculated.
STRENGTH = [
    ("ft8_lib", -19.2, LIB, True),
    ("Reference program, normal", -21.2, THEIRS, True),
    ("Reference program, newer mode", -21.5, THEIRS, True),
    ("Our trial, ordinary way", -21.3, OURS, True),
    ("Our trial, deep way", -22.6, DEEP, True),
    ("Armchair Copy", -21.6, OURS, True),
    ("The same, with the deep decode", -23.1, DEEP, True),
    ("Limit, sent once", -23.8, SUM, False),
    ("Limit, sent twice", -26.8, SUM, False),
    ("Limit, sent three times", -28.5, SUM, False),
]
# Everybody on the same recordings, one bar for each. For the reference program the most that one of its versions and modes read.
NEXT = [("Reference program", THEIRS), ("ft8_lib", LIB), ("Armchair Copy", OURS), ("The same, with the deep decode", DEEP)]
RECORDINGS = [
    ("FT8, busy 20 m", 1188, 731, 1304, 1394),
    ("FT8, live 40 m", 2015, 988, 2278, 2487),
    ("FT8, live 20 m", 1226, 654, 1426, 1634),
    ("FT8, quiet 30 m", 113, 72, 113, 134),
    ("FT4, contest night", 1529, 880, 2224, None),
]
READ = [
    ("ft8_lib", 731, LIB),
    ("Reference program, normal", 1093, THEIRS),
    ("Reference program, newer mode", 1188, THEIRS),
    ("Armchair Copy 0.1.0", 1234, OURS),
    ("Armchair Copy 0.3", 1302, OURS),
    ("0.3 with the deep decode", 1370, DEEP),
    ("0.4.1 with the deep decode", 1396, DEEP),
    ("0.5.4", 1304, OURS),
    ("0.5.4 with the deep decode", 1394, DEEP),
]
MISSED = [
    ("Its place was not on the list to try", 30, OURS),
    ("Time and pitch were set wrongly", 28, OURS),
    ("The error repair failed", 19, OURS),
    ("Hardly any trace of it in the sound", 11, OURS),
    ("Changed on the way, or partly heard", 8, OURS),
    ("Under another station that was missed", 7, OURS),
    ("Not tried again after others were out", 4, OURS),
    ("Cannot tell", 3, OURS),
]


def text(x, y, words, size=21, color=INK, anchor="start", bold=False):
    weight = ' font-weight="600"' if bold else ""
    return f'<text x="{x:g}" y="{y:g}" font-size="{size}" fill="{color}" text-anchor="{anchor}"{weight}>{escape(words)}</text>'


def picture(title, under, source, inside, high):
    head = [text(28, 46, title, 27, bold=True), text(28, 78, under, 20, SOFT)]
    return "\n".join([
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDE} {high}" width="{WIDE}" height="{high}" role="img" font-family="Segoe UI, Helvetica, Arial, sans-serif">',
        f"<title>{escape(title)}</title>",
        f'<rect width="{WIDE}" height="{high}" rx="8" fill="#ffffff"/>',
        *head, *inside, text(28, high - 22, source, 18, SOFT), "</svg>", ""])


def bars(title, under, source, rows, left):
    most, room, out = max(n for _, n, _ in rows), WIDE - left - 110, []
    for i, (name, n, color) in enumerate(rows):
        y = 104 + 46 * i
        out += [text(left - 16, y + 25, name, anchor="end"),
                f'<rect x="{left}" y="{y}" width="{room * n / most:.1f}" height="34" fill="{color}"/>',
                text(left + room * n / most + 12, y + 25, str(n), bold=True)]
    return picture(title, under, source, out, 104 + 46 * len(rows) + 58)


def groups():
    left, thick, out, y = 210, 22, [], 0
    most, room = max(n for _, *all in RECORDINGS for n in all if n), WIDE - left - 100
    for i, (name, color) in enumerate(NEXT):
        x, line = 28 + 450 * (i % 2), 104 + 32 * (i // 2)
        out += [f'<rect x="{x}" y="{line}" width="20" height="20" fill="{color}"/>', text(x + 32, line + 17, name, 19)]
    y = 188
    for name, *all in RECORDINGS:
        here = [(n, color) for n, (_, color) in zip(all, NEXT) if n]
        out.append(text(left - 16, y + thick * len(here) / 2 + 7, name, anchor="end"))
        for n, color in here:
            out += [f'<rect x="{left}" y="{y}" width="{room * n / most:.1f}" height="{thick - 3}" fill="{color}"/>',
                    text(left + room * n / most + 10, y + 16, str(n), 18, bold=True)]
            y += thick
        y += 22
    return picture("Messages read, on the same recordings", "Longer is more. The deep decode is for FT8.",
                   "The recordings in order. Reference program: WSJT-X 3.0.2 and 3.3 beta, the most that one of its modes read.", out, y + 46)


def strength():
    left, top, step = 350, 146, 46
    at = lambda db: left + (-19 - db) * (WIDE - left - 60) / 11
    low, out = top + step * len(STRENGTH), []
    for db in range(-20, -31, -2):
        out += [f'<line x1="{at(db):g}" y1="{top - 10}" x2="{at(db):g}" y2="{low}" stroke="{LINE}"/>',
                text(at(db), top - 20, f"−{-db} dB", 18, SOFT, "middle")]
    for i, (name, db, color, measured) in enumerate(STRENGTH):
        y = top + step * i + 22
        fill = color if measured else "#ffffff"
        dashes = "" if measured else ' stroke-dasharray="7 6"'
        out += [text(left - 24, y + 7, name, anchor="end"),
                f'<line x1="{left}" y1="{y}" x2="{at(db):.1f}" y2="{y}" stroke="{color}" stroke-width="3"{dashes}/>',
                f'<circle cx="{at(db):.1f}" cy="{y}" r="9" fill="{fill}" stroke="{color}" stroke-width="3"/>',
                text(at(db) + 18, y + 7, f"−{-db}", bold=True)]
    return picture("How far under the noise", "Half of the messages are read at this strength. Further to the right is weaker.",
                   "Full dots: measured, made-up steady signals. Open dots: calculated. Reference program: WSJT-X 3.3 beta.", out, low + 56)


GRAPHS = {
    "graph-others.svg": groups(),
    "graph-strength.svg": strength(),
    "graph-messages.svg": bars("Messages read in the same 38 busy periods", "One after the other, everything at its deepest setting.",
                               "38 periods of a busy 20 m band. Reference program: WSJT-X 3.0.2. 0.1.0 and later are Armchair Copy.", READ, 350),
    "graph-missed.svg": bars("Why 110 messages were missed", "Read by the reference program and not by ours, before the better eye for the place.",
                             "Our own trial, 41 periods of live 40 m. Reference program: WSJT-X 3.0.2 and 3.3 beta.", MISSED, 420),
}


def main():
    if "--check" in sys.argv:
        old = [n for n, svg in GRAPHS.items() if not (DOCS / n).is_file() or (DOCS / n).read_text(encoding="utf-8") != svg]
        print(f"Not up to date: {', '.join(old)}. Run python tools/graphs.py" if old else "The graphs are up to date.")
        sys.exit(bool(old))
    for name, svg in GRAPHS.items():
        (DOCS / name).write_text(svg, encoding="utf-8", newline="\n")
        print(f"docs/{name}")


if __name__ == "__main__":
    main()
