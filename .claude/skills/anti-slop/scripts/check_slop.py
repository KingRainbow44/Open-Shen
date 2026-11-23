#!/usr/bin/env python3
"""Flags golfed, oversized and hard-to-review code in a diff or a set of files."""

import argparse
import re
import statistics
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True

from slop.clippy import run_clippy
from slop.rules import MAX_FILE_LINES, MAX_FN_LINES, Finding, check_source, owned_free_fns
from slop.scan import CHECKED, RUST
from slop.source import SourceFile

EXAMPLES = """
examples:
  check_slop.py --staged                  staged changes
  check_slop.py --diff main               working tree against main
  check_slop.py --diff main --clippy      the same, plus the clippy pass
  check_slop.py --diff main...HEAD        commits on this branch only
  check_slop.py crates/open-shen-kcp      whole files or folders
  check_slop.py --summary src crates      size and shape numbers, no findings

Line rules look only at added lines. Function and file rules fire when an added
line sits inside the offender. Hits are hints, not verdicts.

With --clippy in diff mode, Rust function length, parameter count and stray
prints come from `cargo clippy` on the touched packages, at limits stricter
than the CI gate.
"""

MAX_ADDED_LINES = 400
SKIPPED_DIRS = frozenset({".git", "target", "node_modules", "__pycache__"})
DIFF_FLAGS = ("--no-color", "--no-ext-diff", "--no-relative", "--src-prefix=a/", "--dst-prefix=b/")


def main():
    args = parse_args()
    targets, root, rev = collect_targets(args)
    sources = load_sources(targets, root, rev)
    if args.summary:
        summarize([src for src, _ in sources])
        return

    findings = [finding for src, touched in sources for finding in check_source(src, touched)]
    if root and args.clippy:
        findings += run_clippy(sources, root)
    findings.sort(key=lambda finding: (finding.path, finding.line))
    for finding in findings:
        print(finding)

    checked = (lines for path, lines in targets.items() if Path(path).suffix.lower() in CHECKED)
    total_added = sum(len(lines) for lines in checked if lines)
    if root and total_added > MAX_ADDED_LINES:
        print(f"\nBIG_DIFF: {total_added} added lines (limit {MAX_ADDED_LINES}); split the change")
        findings.append(Finding("-", 0, "BIG_DIFF", ""))

    if findings:
        print(f"\n{len(findings)} thing(s) to look at. Hints only; judge each one.")
    else:
        print("Nothing flagged.")
    sys.exit(0 if args.warn_only or not findings else 1)


def parse_args():
    parser = argparse.ArgumentParser(
        description=__doc__, epilog=EXAMPLES, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("paths", nargs="*", help="files or directories to scan in full")
    parser.add_argument("--staged", action="store_true", help="check staged changes")
    parser.add_argument("--diff", metavar="RANGE", help="check a git diff range, e.g. main...HEAD")
    parser.add_argument("--summary", action="store_true", help="print size and shape numbers instead")
    parser.add_argument("--clippy", action="store_true", help="add the clippy pass in diff mode")
    parser.add_argument("--warn-only", action="store_true", help="always exit 0")
    args = parser.parse_args()
    if not (args.staged or args.diff or args.paths):
        parser.error("give --staged, --diff RANGE, or file/dir paths")
    return args


def collect_targets(args):
    """{path: added lines, or None for a whole file}, the root, and the rev to read (None: disk)."""
    if args.staged:
        diff = run_git(["diff", "--cached", "-U0", *DIFF_FLAGS])
        rev = ""
    elif args.diff:
        diff = run_git(["diff", "-U0", *DIFF_FLAGS, args.diff])
        rev = range_rev(args.diff)
    else:
        return {path: None for path in expand_paths(args.paths)}, "", None
    root = run_git(["rev-parse", "--show-toplevel"]).strip()
    return added_lines_from_diff(diff), root, rev


def range_rev(spec):
    """The side of `git diff <spec>` that holds the added lines; None for the working tree."""
    for dots in ("...", ".."):
        if dots in spec:
            return spec.split(dots, 1)[1] or "HEAD"
    return None


def run_git(args):
    result = subprocess.run(["git", *args], capture_output=True, text=True)
    if result.returncode != 0:
        sys.exit(f"git {' '.join(args)} failed:\n{result.stderr.strip()}")
    return result.stdout


def added_lines_from_diff(diff_text):
    """{path: line numbers} for every added line in a -U0 diff."""
    added = {}
    path = None
    lineno = 0
    header = None
    for row in diff_text.splitlines():
        if row.startswith("diff --git "):
            path = None
            header = "git"
        elif header == "git" and row.startswith("--- "):
            header = "old"
        elif header == "old" and row.startswith("+++ "):
            target = row[4:]
            path = None if target == "/dev/null" else target.removeprefix("b/")
            header = None
        elif row.startswith("@@"):
            header = None
            match = re.search(r"\+(\d+)", row)
            lineno = int(match.group(1)) if match else 0
        elif row.startswith("+") and path:
            added.setdefault(path, set()).add(lineno)
            lineno += 1
    return added


def expand_paths(paths):
    for path in map(Path, paths):
        if not path.is_dir():
            yield str(path)
            continue
        for child in sorted(path.rglob("*")):
            skipped = SKIPPED_DIRS.intersection(child.parts)
            if child.is_file() and child.suffix.lower() in CHECKED and not skipped:
                yield str(child)


def load_sources(targets, root, rev):
    sources = []
    for path, touched in targets.items():
        if Path(path).suffix.lower() not in CHECKED:
            continue
        disk_path = Path(root, path)
        try:
            text = read_text(path, disk_path, rev)
        except OSError as error:
            print(f"skip {path}: {error}", file=sys.stderr)
            continue
        lines = text.replace("\r", "").split("\n")
        sources.append((SourceFile(path, lines, disk_path), touched))
    return sources


def read_text(path, disk_path, rev):
    """`path` as `rev` holds it: "" is the index, None the working tree."""
    if rev is None:
        return disk_path.read_text(encoding="utf-8", errors="replace")
    result = subprocess.run(["git", "show", f"{rev}:{path}"], capture_output=True)
    if result.returncode != 0:
        raise OSError(result.stderr.decode("utf-8", errors="replace").strip())
    return result.stdout.decode("utf-8", errors="replace")


def summarize(sources):
    spans = [span for src in sources for span in src.spans if not span.in_tests]
    lengths = sorted(span.length for span in spans)
    loc = sum(len(src.lines) for src in sources)
    print(f"files: {len(sources)}   lines: {loc}   production functions: {len(lengths)}")
    if not lengths:
        return

    p90 = lengths[int(len(lengths) * 0.9)]
    over = sum(1 for length in lengths if length > MAX_FN_LINES)
    bailouts = sum(span.bailouts for span in spans)
    big = sum(1 for src in sources if src.production_lines > MAX_FILE_LINES)
    print(f"fn length: avg {statistics.mean(lengths):.1f}, p90 {p90}, over {MAX_FN_LINES}: {over}")
    print(f"silent exits: {bailouts} ({bailouts / max(loc, 1) * 1000:.1f} per 1000 lines)")
    print(f"files over {MAX_FILE_LINES} production lines: {big}")
    summarize_rust_shape(sources)


def summarize_rust_shape(sources):
    rust = [span for src in sources if src.ext == RUST for span in src.spans if not span.in_tests]
    free = [span for span in rust if span.is_free]
    if not free:
        return

    print(f"free fns: {len(free)} ({len(free) / len(rust):.0%} of fns)")
    receivers = {}
    for src in sources:
        for _, receiver in owned_free_fns(src):
            receivers[receiver] = receivers.get(receiver, 0) + 1
    top = sorted(receivers.items(), key=lambda item: -item[1])[:5]
    if top:
        print("free fns taking a crate's own type first: " + ", ".join(f"{ty} x{n}" for ty, n in top))


if __name__ == "__main__":
    main()
