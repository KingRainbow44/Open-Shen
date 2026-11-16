#!/usr/bin/env python3
"""Structural check for every INDEX.md under a root (default: cwd). Exit 1 on any problem."""

import glob
import os
import re
import sys

SKIP = {"target", "node_modules"}
ENTRY = re.compile(r"^- `([^`]+)`")
TITLE = re.compile(r"^# Index of `([^`]+)/`\s*$")


def check(path):
    folder = os.path.dirname(os.path.abspath(path))
    lines = open(path, encoding="utf-8").read().splitlines()
    errs = []
    if not any(line.strip() for line in lines):
        return ["file is empty"]

    title = TITLE.match(lines[0])
    if not title:
        errs.append("line 1: title must be '# Index of `<folder>/`'")
    elif title.group(1) != os.path.basename(folder):
        errs.append(f"line 1: title names `{title.group(1)}/`, folder is `{os.path.basename(folder)}/`")

    seps = [i for i, line in enumerate(lines) if line.strip() == "---"]
    notes = [i for i, line in enumerate(lines) if line.strip() == "## Notes"]
    if len(seps) != 1:
        errs.append(f"expected exactly one '---' line, found {len(seps)}")
    if len(notes) != 1:
        errs.append(f"expected exactly one '## Notes' heading, found {len(notes)}")
    if len(seps) == 1 and len(notes) == 1 and notes[0] > seps[0]:
        errs.append("'## Notes' must come before the '---' line")

    agent_paths = []
    for i, line in enumerate(lines, 1):
        m = ENTRY.match(line)
        if not m:
            continue
        p = m.group(1)
        if len(seps) == 1 and i - 1 < seps[0]:
            # Notes are the human's: an agent can't fix them, so warn without failing.
            if not glob.glob(os.path.join(folder, p)):
                print(f"{path}: warning, line {i}: human note names `{p}`, which does not exist")
            continue
        if p.startswith(("/", "./", "../")) or "/../" in p:
            errs.append(f"line {i}: `{p}` must be relative to this folder, no './' or '../'")
            continue
        if not glob.glob(os.path.join(folder, p)):
            errs.append(f"line {i}: `{p}` does not exist")
        elif os.path.isdir(os.path.join(folder, p)) != p.endswith("/"):
            errs.append(f"line {i}: `{p}` folders end in '/', files don't")
        agent_paths.append(p)

    if agent_paths != sorted(agent_paths):
        errs.append("entries below '---' are not sorted by path")
    for p in sorted({p for p in agent_paths if agent_paths.count(p) > 1}):
        errs.append(f"`{p}` is listed more than once below '---'")
    return errs


def main():
    root = sys.argv[1] if len(sys.argv) > 1 else "."
    failed = 0
    count = 0
    for dirpath, dirs, files in os.walk(root):
        dirs[:] = [d for d in dirs if d not in SKIP and not d.startswith(".")]
        if "INDEX.md" in files:
            count += 1
            path = os.path.join(dirpath, "INDEX.md")
            for e in check(path):
                failed += 1
                print(f"{path}: {e}")
    print(f"{count} index file(s), {failed} problem(s)")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
