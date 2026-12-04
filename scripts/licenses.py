"""Collects the licences of everything linked into PasteHistory into THIRD-PARTY-LICENSES.txt."""
import json
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"  # what the release workflow builds


def cargo(*args):
    out = subprocess.run(["cargo", *args, "--locked"], cwd=ROOT / "app", capture_output=True, check=True)
    return out.stdout.decode("utf-8")


tree = cargo("tree", "-e", "normal", "--target", TARGET, "--prefix", "none", "-f", "{p}")
used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
meta = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))
out = ["Third-party software in PasteHistory", "",
       "PasteHistory is built with the packages below. Each stays under its own licence.", ""]
texts = {}
for p in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
    if p["source"] is None or (p["name"], "v" + p["version"]) not in used:
        continue
    name = f"{p['name']} {p['version']}"
    out.append(f"{name}  ({p['license'] or 'see text'})  {p['repository'] or ''}".rstrip())
    folder = pathlib.Path(p["manifest_path"]).parent
    files = sorted(f for f in folder.rglob("*") if f.is_file() and f.suffix.lower() not in (".rs", ".py", ".html")
                   and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "OFL", "UFL")))
    for f in files:
        texts.setdefault(f.read_text("utf-8", "replace").replace("\r\n", "\n").strip(), []).append(name)
    if not files:
        print("no licence file inside:", name, p["license"])
# The emoji names and keywords built in by scripts/emoji.py.
emoji = (ROOT / "app" / "src" / "engine" / "emoji-licence.txt").read_text("utf-8").strip()
out.append("Unicode emoji data and CLDR annotations  (Unicode-3.0)  https://www.unicode.org/")
texts.setdefault(emoji, []).append("Unicode emoji data")
# The flag pictures, from the country-flag-emoji-polyfill package (Twemoji art).
flags = (ROOT / "app" / "assets" / "flags-licence.txt").read_text("utf-8").replace("\r\n", "\n").strip()
out.append("Twemoji Country Flags 0.1.10  (MIT AND CC-BY-4.0)  https://github.com/talkjs/country-flag-emoji-polyfill")
texts.setdefault(flags, []).append("Twemoji Country Flags")
for text, names in texts.items():
    out += ["", "=" * 78, "Used by: " + ", ".join(dict.fromkeys(names)), "-" * 78, "", text]
(ROOT / "THIRD-PARTY-LICENSES.txt").write_text("\n".join(out) + "\n", "utf-8", newline="\n")
print(len(texts), "licence texts")
