"""Keeps app/target from growing without end on a developer's PC.

Every change of features, flags or Rust version leaves a new copy of the build behind, and
cargo never removes the old ones. This removes leftovers cargo no longer uses:

- incremental caches not used for KEEP_DAYS days, though always the newest of each crate;
- when the whole folder is still bigger than --max-gb (8 by default), the debug build is
  cleaned with `cargo clean --profile dev`, so the next build starts fresh. Release builds
  and their pictures are left alone.

Run it now and then, or before a big build:  python scripts/tidy.py
`--dry-run` only says what it would remove. CI doesn't need it: its cache is rebuilt from
main and pruned by rust-cache.
"""
import argparse
import os
import pathlib
import shutil
import subprocess
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
APP = ROOT / "app"
TARGET = APP / "target"
GB = 1024 ** 3
DAY = 24 * 60 * 60
# The app, its tests and its build script each have a cache; a busy week uses them all.
KEEP_DAYS = 3


def size(path):
    total = 0
    for folder, _, files in os.walk(path):
        for f in files:
            try:
                total += os.lstat(os.path.join(folder, f)).st_size
            except OSError:
                pass  # removed while counting
    return total


def stale_incremental():
    """Incremental caches unused for KEEP_DAYS, except the newest one of each crate."""
    old = time.time() - KEEP_DAYS * DAY
    # target/debug/incremental and target/<platform>/debug/incremental
    for inc in [*TARGET.glob("*/incremental"), *TARGET.glob("*/*/incremental")]:
        newest = {}
        for d in inc.iterdir():
            if not d.is_dir():
                continue
            crate = d.name.rsplit("-", 1)[0]  # "PasteHistory-08kdqmh0yn503"
            newest.setdefault(crate, []).append(d)
        for dirs in newest.values():
            dirs.sort(key=lambda d: d.stat().st_mtime)
            yield from (d for d in dirs[:-1] if d.stat().st_mtime < old)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--max-gb", type=float, default=8.0, help="clean the debug build above this size")
    ap.add_argument("--dry-run", action="store_true", help="only say what would be removed")
    args = ap.parse_args()
    if not TARGET.is_dir():
        print("Nothing to tidy: no app/target folder.")
        return

    before = size(TARGET)
    freed = 0
    for d in stale_incremental():
        n = size(d)
        freed += n
        print(f"{'would remove' if args.dry_run else 'removing'} {d.relative_to(ROOT)} ({n / GB:.2f} GB)")
        if not args.dry_run:
            shutil.rmtree(d, ignore_errors=True)

    if before - freed > args.max_gb * GB:
        print(f"app/target is still {(before - freed) / GB:.1f} GB, over {args.max_gb:g} GB: cleaning the debug build")
        if not args.dry_run:
            subprocess.run(["cargo", "clean", "--profile", "dev"], cwd=APP, check=True)

    after = before if args.dry_run else size(TARGET)
    print(f"app/target: {before / GB:.1f} GB before, {after / GB:.1f} GB now")


main()
