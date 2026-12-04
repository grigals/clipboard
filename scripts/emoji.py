"""Builds app/src/engine/emoji.txt, the emoji the popup can find, from Unicode's own lists.

Run it again when Windows supports a newer emoji version (change EMOJI and CLDR below).
Each line: group, emoji, name, keywords (separated by "|"), and "1" when it takes a skin tone.
"""
import json
import pathlib
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
# Windows 11 draws every emoji of 15.1; newer ones would show as empty boxes on many PCs.
EMOJI = "15.1"
CLDR = "44.1.0"  # the CLDR release that goes with emoji 15.1
TEST = f"https://www.unicode.org/Public/emoji/{EMOJI}/emoji-test.txt"
WORDS = f"https://cdn.jsdelivr.net/npm/cldr-annotations-full@{CLDR}/annotations/en/annotations.json"
# Keywords for flags, people with a gender or hair, and other combined emoji.
DERIVED = f"https://cdn.jsdelivr.net/npm/cldr-annotations-derived-full@{CLDR}/annotationsDerived/en/annotations.json"
LICENCE = "https://www.unicode.org/license.txt"
TONES = [chr(c) for c in range(0x1F3FB, 0x1F400)]
# Short names for the tabs; "Component" (bare skin tones and hair) is left out.
GROUPS = {
    "Smileys & Emotion": "Smileys",
    "People & Body": "People",
    "Animals & Nature": "Animals",
    "Food & Drink": "Food",
    "Travel & Places": "Travel",
    "Activities": "Activities",
    "Objects": "Objects",
    "Symbols": "Symbols",
    "Flags": "Flags",
}


def fetch(url):
    with urllib.request.urlopen(url, timeout=60) as r:
        return r.read().decode("utf-8")


def toned(e, tone):
    """The rule the app uses too: the tone goes after the first character, which loses its FE0F."""
    rest = e[1:]
    if rest.startswith("\ufe0f"):
        rest = rest[1:]
    return e[0] + tone + rest


def main():
    rows, qualified = [], set()
    group = None
    for line in fetch(TEST).splitlines():
        if line.startswith("# group:"):
            group = GROUPS.get(line.split(":", 1)[1].strip())
            continue
        if not line or line.startswith("#") or ";" not in line:
            continue
        codes, rest = line.split(";", 1)
        status, comment = rest.split("#", 1)
        if status.strip() != "fully-qualified":
            continue
        e = "".join(chr(int(c, 16)) for c in codes.split())
        qualified.add(e)
        if group is None or any(t in e for t in TONES):
            continue
        # "# 😀 E1.0 grinning face"
        name = comment.strip().split(" ", 2)[2]
        rows.append((group, e, name))

    notes = json.loads(fetch(DERIVED))["annotationsDerived"]["annotations"]
    notes.update(json.loads(fetch(WORDS))["annotations"]["annotations"])
    out = []
    for group, e, name in rows:
        bare = e.replace("\ufe0f", "")
        words = notes.get(e, notes.get(bare, {})).get("default", [])
        words = [w for w in words if w.lower() != name.lower()]
        tone = all(toned(e, t) in qualified for t in TONES)
        for field in (name, *words):
            assert "\t" not in field and "|" not in field and "\n" not in field, field
        out.append("\t".join([group, e, name, "|".join(words), "1" if tone else ""]))

    target = ROOT / "app" / "src" / "engine" / "emoji.txt"
    target.write_text("\n".join(out) + "\n", "utf-8", newline="\n")
    # First line: the entry in THIRD-PARTY-LICENSES.txt (appkit.py notices); the rest: the licence.
    (ROOT / "app" / "notices" / "unicode-emoji.txt").write_text(
        "Unicode emoji data and CLDR annotations  (Unicode-3.0)  https://www.unicode.org/\n"
        + fetch(LICENCE).replace("\r\n", "\n").strip() + "\n", "utf-8", newline="\n")
    print(len(out), "emoji,", sum(1 for x in out if x.endswith("1")), "with skin tones")


main()
