"""Lets Cargo use again, on GitHub, what a run before this one built from the same files.

Cargo builds again what is newer than the last time it was built, and a fresh copy of the code makes every file new,
LiveKit's too. This goes by what's in each file instead: one that's as it was gets an old date, another gets today's.

    unchanged.py date    after the saved `target` is back, and before the build
    unchanged.py keep    after the build, before `target` is saved
"""

import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

KEPT = Path("target/built-from.json")
# Any date before every build.
OLD = 1_577_836_800


def files() -> dict[str, str]:
    """Each file of the repository, and what's in it."""
    listed = subprocess.run(["git", "ls-files", "-z"], check=True, capture_output=True).stdout.decode()
    names = [name for name in listed.split("\0") if name and Path(name).is_file()]
    return {name: hashlib.sha256(Path(name).read_bytes()).hexdigest() for name in names}


def date() -> tuple[int, int]:
    """How many are as they were, and how many aren't."""
    now = files()
    # Something built before this was kept: nobody knows from what.
    built_from = json.loads(KEPT.read_text(encoding="utf-8")) if KEPT.exists() else {}
    other = [name for name in now if KEPT.parent.exists() and built_from.get(name) != now[name]]
    for name in now:
        os.utime(name, (OLD, OLD))
    for name in other:
        os.utime(name)
    return len(now) - len(other), len(other)


def keep() -> None:
    KEPT.parent.mkdir(parents=True, exist_ok=True)
    KEPT.write_text(json.dumps(files()), encoding="utf-8")


if __name__ == "__main__":
    if sys.argv[1:] == ["date"]:
        same, other = date()
        print(f"{same} files as they were, {other} changed")
    elif sys.argv[1:] == ["keep"]:
        keep()
    else:
        sys.exit(__doc__)
