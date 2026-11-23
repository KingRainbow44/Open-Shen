"""Clippy at limits stricter than the CI gate, kept to what a diff touched."""

import json
import os
import subprocess
import sys
import tomllib
from pathlib import Path

from slop.rules import MAX_PARAMS, Finding
from slop.scan import RUST
from slop.source import crate_root_of

# Diff-only lints: the gate can't carry them while existing code still trips them.
EXTRA_LINTS = ("clippy::too_many_lines", "clippy::print_stdout", "clippy::print_stderr")
REPORTED = frozenset(EXTRA_LINTS) | {"clippy::too_many_arguments"}
PRINT_LINTS = frozenset({"clippy::print_stdout", "clippy::print_stderr"})
STRICTER_CONF = f"\ntoo-many-arguments-threshold = {MAX_PARAMS}\n"
# A fixed path, so the next run with the same config reuses clippy's cache.
CONF_DIR = Path("target", "anti-slop-clippy")


def run_clippy(sources, root):
    """`sources` is (SourceFile, added line numbers) pairs; non-Rust files are ignored."""
    by_path = {src.disk_path.resolve(): (src, touched) for src, touched in sources if src.ext == RUST}
    packages = touched_packages(by_path)
    if not packages:
        return []

    print(f"running clippy on {', '.join(packages)}", file=sys.stderr)
    result = subprocess.run(
        clippy_command(packages),
        cwd=root,
        env={**os.environ, "CLIPPY_CONF_DIR": str(write_conf(root))},
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        tail = result.stderr.strip().splitlines()[-5:]
        return [Finding("-", 0, "CLIPPY_FAILED", "cargo clippy failed: " + " | ".join(tail))]

    findings = {}
    for code, file_name, lineno, message in diagnostics(result.stdout):
        src, touched = by_path.get(Path(root, file_name).resolve(), (None, None))
        if src and is_fresh(src, touched, code, lineno):
            findings[(src.path, lineno, code)] = Finding(src.path, lineno, code.upper(), message)
    return list(findings.values())


def touched_packages(paths):
    roots = {crate_root_of(path) for path in paths}
    return sorted(filter(None, (package_name(root) for root in roots if root)))


def package_name(crate_root):
    with open(crate_root / "Cargo.toml", "rb") as manifest:
        return tomllib.load(manifest).get("package", {}).get("name")


def write_conf(root):
    """The repo's `clippy.toml` plus the stricter thresholds, in a directory clippy reads."""
    conf_dir = Path(root, CONF_DIR)
    conf_dir.mkdir(parents=True, exist_ok=True)
    repo_conf = Path(root, "clippy.toml")
    base = repo_conf.read_text(encoding="utf-8") if repo_conf.is_file() else ""
    conf = conf_dir / "clippy.toml"
    # Only on change: clippy may track this file, and a fresh mtime could force a re-check.
    if not conf.is_file() or conf.read_text(encoding="utf-8") != base + STRICTER_CONF:
        conf.write_text(base + STRICTER_CONF, encoding="utf-8")
    return conf_dir


def clippy_command(packages):
    command = ["cargo", "clippy", "--quiet", "--message-format=json", "--all-targets"]
    command += [arg for package in packages for arg in ("-p", package)]
    command += ["--", *(arg for lint in EXTRA_LINTS for arg in ("-W", lint))]
    return command


def diagnostics(stdout):
    for row in stdout.splitlines():
        try:
            record = json.loads(row)
        except json.JSONDecodeError:
            continue
        message = record.get("message") or {}
        code = (message.get("code") or {}).get("code")
        primary = [span for span in message.get("spans", []) if span["is_primary"]]
        if record.get("reason") == "compiler-message" and code in REPORTED and primary:
            yield code, primary[0]["file_name"], primary[0]["line_start"], message["message"]


def is_fresh(src, touched, code, lineno):
    if code in PRINT_LINTS and (src.in_tests(lineno) or src.is_binary_entry):
        return False
    span = src.span_at(lineno)
    return lineno in touched or bool(span and span.contains_any(touched))
