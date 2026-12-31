"""Checks src/gui/dutch.txt against the texts in the source.

    python tools/words.py --check

A text is taken for one that the user can see when it has a word in it. What is not for the screen is in NOT_SHOWN.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).parent.parent
LITERAL = re.compile(r'"((?:[^"\\]|\\.)*)"')
# Not a call that puts its text on the screen.
IDS = re.compile(r'(?:from_id_salt|id_salt|push_id|typed|pick|unique|Grid::new|Panel::\w+|item|with)\((?:ui, )?(?:&?\(?&?format!\()?\(?"[^"]*"')
NO_SCREEN = {"pictures.rs", "measure.rs", "painter.rs", "files.rs", "guide.rs", "theme.rs", "words.rs"}
# Names, keys, and hints that are the same in every language.
NOT_SHOWN = re.compile(
    r"Speakers \(Realtek Audio\)|USB Audio CODEC|Armchair Copy|Armchair Copy - \{\}|armchaircopy|AA00aa|Ethernet|Wi-Fi|typed|reset|set|region|device|play|send pc|key port|box|Hz|S, Alt\+N|"
    r"(?:Page Up, Page Down)|(?:(?:Alt|Ctrl|Shift)\+)+\S+(?:, F12)?|\.log|\.qrg\.json|70cm|23cm|\{\} (?:km|mi)|waterfall|it was made above|cannot open the window: \{\}| ppm| ms|\{\} \{\} for other modes were left out\.|\{\} in your log|this PC"
)


def shown():
    """Every text on the screens, with {} for what changes."""
    for f in sorted((ROOT / "src/gui").glob("*.rs")):
        if f.name in NO_SCREEN:
            continue
        text = f.read_text(encoding="utf-8").split("#[cfg(test)]\nmod tests")[0]
        for line in text.splitlines():
            if line.strip().startswith("//"):
                continue
            # Of a group in the settings only the title is shown, and not the words to find it by.
            line = re.sub(r'(g\(Page::\w+, (?:"[^"]*"|[\w:]+)).*', r"\1", line)
            for m in LITERAL.finditer(IDS.sub("", line)):
                t = re.sub(r"\{[^}]*\}", "{}", m[1].replace('\\"', '"'))
                if re.search(r"[a-z]{2}", t) and not NOT_SHOWN.fullmatch(t):
                    yield f.name, re.sub(r"^\{\}  (?!\{)", "", t)


def main():
    lines = [l for l in (ROOT / "src/gui/dutch.txt").read_text(encoding="utf-8").splitlines() if l and not l.startswith("# ")]
    wrong = ["the lines are not in pairs"] if len(lines) % 2 else []
    words = {}
    for a, b in zip(lines[::2], lines[1::2]):
        if a.count("{}") != b.count("{}"):
            wrong.append(f"another number of {{}}: {a}")
        if words.setdefault(a, b) != b:
            wrong.append(f"twice, and not the same: {a}")
    patterns = [re.compile("(.+)".join(map(re.escape, a.split("{}")))) for a in words if "{}" in a and a != "{}: {}"]
    for name, t in dict.fromkeys(shown()):
        if t not in words and not any(p.fullmatch(t) for p in patterns):
            wrong.append(f"{name}: {t}")
    print("\n".join(wrong) or f"All texts of the screens are there: {len(words)} lines.")
    sys.exit(bool(wrong))


if __name__ == "__main__":
    main()
