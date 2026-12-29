#!/usr/bin/env python3
"""Puts the notices that belong beside the program into a folder.

Usage: python scripts/licenses.py <folder> [target-triple]

Copies `licenses/` and writes `rust-packages.txt`: every Rust package that
the program contains, with the text of its license. Packages that are only
used to build or to test are left out.
"""

import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROGRAM = "gosh-app"
NAMES = re.compile(r"^(licen[cs]e|copying|notice|unlicense|copyright)", re.I)


def host() -> str:
    text = subprocess.run(["rustc", "-vV"], check=True, capture_output=True, text=True).stdout
    return re.search(r"^host: (\S+)", text, re.M).group(1)


def packages(target: str) -> list[dict]:
    """The packages inside of the program, by name."""
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    command += ["--filter-platform", target]
    run = subprocess.run(command, cwd=ROOT, check=True, capture_output=True, encoding="utf-8")
    data = json.loads(run.stdout)
    known = {package["id"]: package for package in data["packages"]}
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    todo = [key for key, package in known.items() if package["name"] == PROGRAM]
    found = set(todo)
    while todo:
        for dependency in nodes[todo.pop()]["deps"]:
            # A kind of `null` is an ordinary dependency.
            inside = any(kind["kind"] is None for kind in dependency["dep_kinds"])
            macro = any(
                "proc-macro" in part["kind"] for part in known[dependency["pkg"]]["targets"]
            )
            if inside and not macro and dependency["pkg"] not in found:
                found.add(dependency["pkg"])
                todo.append(dependency["pkg"])
    others = found - set(data["workspace_members"])
    return sorted((known[key] for key in others), key=lambda item: (item["name"], item["version"]))


def texts(package: dict) -> list[str]:
    folder = Path(package["manifest_path"]).parent
    folders = [folder]
    if (package["source"] or "").startswith("git+"):
        # The files can lie at the top of a repository with several packages.
        folders += list(folder.parents)[:3]
    for place in folders:
        files = sorted(path for path in place.iterdir() if path.is_file() and NAMES.match(path.name))
        if package["license_file"] and place == folder:
            named = (folder / package["license_file"]).resolve()
            if named.is_file() and named not in files:
                files.append(named)
        if files:
            return [path.read_text(encoding="utf-8", errors="replace").strip() for path in files]
    return []


def main() -> None:
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    out = Path(sys.argv[1])
    target = sys.argv[2] if len(sys.argv) == 3 else host()
    out.mkdir(parents=True, exist_ok=True)
    for path in sorted((ROOT / "licenses").iterdir()):
        shutil.copyfile(path, out / path.name)

    everything = packages(target)
    lines = [f"The Rust packages in this program ({target}), and their licenses.", ""]
    apache = (ROOT / "licenses" / "Carbon.txt").read_text(encoding="utf-8").strip()
    # Many packages have the very same text, so each text is there once.
    numbers: dict[str, int] = {}
    without = []
    for package in everything:
        license_ = package["license"] or "see the text"
        own = texts(package)
        if not own and "Apache-2.0" in license_:
            # This license has one text, which names nobody.
            own = [apache]
        places = [str(numbers.setdefault(text, len(numbers) + 1)) for text in own]
        lines.append(f"{package['name']} {package['version']}: {license_}")
        if package["repository"]:
            lines.append(f"    {package['repository']}")
        if places:
            lines.append(f"    Text {', '.join(places)}")
        else:
            without.append(package["name"])
            lines.append("    The package contains no text of its license.")
    for text, number in numbers.items():
        lines += ["", "=" * 72, f"Text {number}", "=" * 72, "", text]
    (out / "rust-packages.txt").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    print(f"{len(everything)} packages, {len(numbers)} texts: {out}")
    if without:
        print(f"{len(without)} packages contain no text: {', '.join(without)}")


if __name__ == "__main__":
    main()
