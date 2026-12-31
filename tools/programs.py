"""Runs the test programs of one job in another, without building anything there.

    programs.py pack <folder> <said>                   what Cargo built: <said> is a file with its --message-format=json
    programs.py run <folder> <package>... [-- args]    those packages' tests, with what the programs are told
"""

import json
import shutil
import subprocess
import sys
from pathlib import Path

LIST = "programs.json"


def built(messages: list[str]) -> list[dict]:
    """The test programs in what Cargo says, one message on each line."""
    programs = []
    for line in messages:
        said = json.loads(line) if line.startswith("{") else {}
        if said.get("reason") == "compiler-artifact" and said["profile"]["test"] and said.get("executable"):
            home = Path(said["manifest_path"]).parent
            programs.append({"package": home.name, "home": str(home), "file": said["executable"]})
    return programs


def pack(folder: Path, messages: list[str]) -> None:
    programs = built(messages)
    if not programs:
        sys.exit("no test programs were built")
    folder.mkdir(parents=True, exist_ok=True)
    for program in programs:
        name = Path(program["file"]).name
        shutil.copy2(program["file"], folder / name)
        program["file"] = name
        program["home"] = Path(program["home"]).relative_to(Path.cwd()).as_posix()
    (folder / LIST).write_text(json.dumps(programs, indent=1), encoding="utf-8")


def run(folder: Path, packages: list[str], which: list[str]) -> int:
    """How many of the programs failed. All of them run."""
    programs = json.loads((folder / LIST).read_text(encoding="utf-8"))
    missing = set(packages) - {program["package"] for program in programs}
    if missing:
        sys.exit(f"no test programs of {', '.join(sorted(missing))}")
    failed = 0
    for program in programs:
        if program["package"] in packages:
            print(f"== {program['package']}: {program['file']}", flush=True)
            file = (folder / program["file"]).resolve()
            failed += subprocess.run([file, *which], cwd=program["home"]).returncode != 0
    return failed


if __name__ == "__main__":
    args = sys.argv[1:]
    which = args[args.index("--") + 1 :] if "--" in args else []
    match args[: args.index("--")] if "--" in args else args:
        case ["pack", folder, said]:
            pack(Path(folder), Path(said).read_text(encoding="utf-8").splitlines())
        case ["run", folder, *packages] if packages:
            sys.exit(run(Path(folder), packages, which))
        case _:
            sys.exit(__doc__)
