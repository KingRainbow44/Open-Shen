"""The heuristics: each line, function and file rule, and the limits they share."""

import re
from dataclasses import dataclass

from slop.scan import FORMATTED, PYTHON, RUST, SCRIPT, STYLE
from slop.source import (
    DEFINITION_RE,
    LITERAL_RE,
    PRIMITIVES,
    names_its_literals,
    receiver_type,
)

# Matches .editorconfig; rustfmt and Prettier own the width of their languages.
MAX_LINE = 120
MAX_FN_LINES = 100
MAX_NESTING = 6
MAX_PARAMS = 5
MAX_BAILOUTS = 6
MAX_NAME = 45
MAX_FILE_LINES = 800
MAX_MODULE_DEPTH = 4
FREE_CLUMP_MIN = 4
MAGIC_REPEAT_MIN = 3
CASE_RUN_MIN = 3

NUMBER = r"(?:0x[\da-fA-F_]+|\d[\d_]*)"
CONTEXT_TYPE_RE = re.compile(r"(?:Cx|Ctx|Context|Env)$")
LITERAL_BODY_RE = re.compile(rf"^\s*{NUMBER}\s*,?\s*$")
CASE_RE = re.compile(r"\bcase\s+-?\d+\s*:")
NUMERIC_ARMS_RE = re.compile(rf"^\s*({NUMBER}(?:\s*\|\s*{NUMBER})+)\s*=>(.*)")
LITERAL_INDEX_CALL_RE = re.compile(r"\b[A-Za-z_]\w*\[\d+\]\s*\(")
TUPLE_INDEX_RE = re.compile(r"(?<![\w.])[a-z_]\w*(?:\.\w+)*\.(?:[2-9]|\d{2,})\b")
TIGHT_COMMA_RE = re.compile(r",(?=[^\s)\]}])")
FN_NAME_RE = re.compile(r"\b(?:fn|def|function)\s+(\w+)")
RUST_GLOB_RE = re.compile(r"^\s*(pub(?:\([^)]*\))?\s+)?use\s+([\w:{}, ]*)::\*\s*;")
PYTHON_GLOB_RE = re.compile(r"^\s*from\s+\S+\s+import\s+\*")
CONSOLE_LOG_RE = re.compile(r"\bconsole\.log\(")
INDEX_LOOP_RE = re.compile(r"\bfor\s+i\s+in\s+(.+)")
BYTE_PATTERN_RE = re.compile(r"\[\s*0x[0-9a-fA-F]{2}(?:\s*,\s*0x[0-9a-fA-F]{2}){2,}")
GENERIC_COLLECTION_RE = re.compile(r"\b(?:Vec|VecDeque|Option|Result|(?:BTree|Hash)(?:Map|Set))<.*")
# Not after a word or `>`, so `fn(A, B, C)` and `Fn(A, B, C)` argument lists aren't tuples.
TUPLE_RE = re.compile(r"(?<![\w>])\(([^()]*,[^()]*)\)")
HTML_ENTITY_RE = re.compile(r"&#?\w+;")
TYPE_TOKEN_RE = re.compile(r"^&?(?:'\w+\s+)?(?:mut\s+)?[A-Za-z_][\w:]*(?:<[^()]*>)?$")


@dataclass(frozen=True)
class Finding:
    path: str
    line: int
    rule: str
    message: str

    def __str__(self):
        return f"{self.path}:{self.line}: [{self.rule}] {self.message}"


def top_level_statements(code):
    # A `;` inside () or [] is a for-header or `[T; N]`, not a statement break.
    depth = 0
    count = 0
    pending = False
    for ch in code:
        if ch in "([":
            depth += 1
        elif ch in ")]":
            depth -= 1
        elif ch == ";" and depth <= 0:
            count += pending
            pending = False
            continue
        if not ch.isspace() and ch not in ";{}":
            pending = True
    return count + pending


def check_long_line(src, n):
    raw = src.lines[n - 1]
    if src.ext not in FORMATTED and len(raw) > MAX_LINE and "http" not in raw:
        return f"{len(raw)} cols; wrap it"
    return None


def check_semi_chain(src, n):
    code = src.code[n - 1]
    if src.ext in STYLE:
        code = HTML_ENTITY_RE.sub("", code)
    if src.ext not in FORMATTED and top_level_statements(code) > 1:
        return "several statements on one line; split them"
    return None


def check_tight_comma(src, n):
    if src.ext == PYTHON and TIGHT_COMMA_RE.search(src.code[n - 1]):
        return "no space after a comma; format it"
    return None


def check_case_run(src, n):
    code = src.code[n - 1]
    if src.ext in SCRIPT and len(CASE_RE.findall(code)) >= CASE_RUN_MIN:
        return "run of numeric case labels; use a named enum or table"
    arms = NUMERIC_ARMS_RE.match(code) if src.ext == RUST else None
    if not arms or arms.group(1).count("|") + 1 < CASE_RUN_MIN:
        return None
    body = arms.group(2)
    if re.match(r"\s*[A-Z]", body) or LITERAL_BODY_RE.match(body):
        return None
    return "match arm on a run of bare numbers; match on an enum instead"


def check_magic_index(src, n):
    code = src.code[n - 1]
    if src.ext != RUST and LITERAL_INDEX_CALL_RE.search(code):
        return "calling x[N](...) by slot number; use named fields"
    if src.ext == RUST and not src.in_tests(n) and TUPLE_INDEX_RE.search(code):
        return "tuple field .2 or later; give the fields names with a struct"
    return None


def check_long_name(src, n):
    name = FN_NAME_RE.search(src.code[n - 1])
    if name and len(name.group(1)) > MAX_NAME and not src.in_tests(n):
        return f"{len(name.group(1))}-char name; if it needs 'and', it does two things"
    return None


def check_glob_import(src, n):
    code = src.code[n - 1]
    if src.in_tests(n):
        return None
    if src.ext == PYTHON and PYTHON_GLOB_RE.match(code):
        return "glob import; import what you use"
    glob = RUST_GLOB_RE.match(code) if src.ext == RUST else None
    re_export = glob and glob.group(1)
    if glob and not re_export and glob.group(2).rsplit("::", 1)[-1] != "prelude":
        return "glob import outside a prelude; import what you use"
    return None


def check_debug_print(src, n):
    if src.ext in SCRIPT and CONSOLE_LOG_RE.search(src.code[n - 1]) and not src.in_tests(n):
        return "leftover console.log; remove it or use the logger"
    return None


def check_index_name(src, n):
    loop = INDEX_LOOP_RE.search(src.code[n - 1]) if src.ext in {RUST, PYTHON} else None
    if loop and not any(marker in loop.group(1) for marker in ("..", "range(", "enumerate")):
        return "'i' is for indexes; name what you're iterating"
    return None


def check_anon_tuple(src, n):
    code = src.code[n - 1]
    if src.ext != RUST or src.in_tests(n) or code.lstrip().startswith("let "):
        return None
    zones = GENERIC_COLLECTION_RE.findall(code)
    if "->" in code:
        zones.append(code.split("->", 1)[1])
    for zone in zones:
        for group in TUPLE_RE.findall(zone):
            parts = [part.strip() for part in group.split(",") if part.strip()]
            if not parts or not all(TYPE_TOKEN_RE.match(part) for part in parts):
                continue
            same_primitive = len(parts) == 2 and parts[0] == parts[1] and parts[0] in PRIMITIVES
            if len(parts) >= 3 or same_primitive:
                return f"({group.strip()}) has no field names; use a struct"
    return None


def check_byte_pattern(src, n):
    code = src.code[n - 1]
    if src.ext != RUST or src.in_tests(n) or DEFINITION_RE.search(code):
        return None
    if BYTE_PATTERN_RE.search(code):
        return "inline byte pattern; give it a named const"
    return None


def check_magic_repeat(src, n):
    code = src.code[n - 1]
    if src.ext in STYLE or src.in_tests(n) or names_its_literals(code):
        return None
    for literal in LITERAL_RE.findall(code):
        count = src.literal_counts.get(literal, 0)
        if count >= MAGIC_REPEAT_MIN:
            return f"{literal} appears {count}x in this file; name it, one name per meaning"
    return None


LINE_CHECKS = {
    "LONG_LINE": check_long_line,
    "SEMI_CHAIN": check_semi_chain,
    "TIGHT_COMMA": check_tight_comma,
    "CASE_RUN": check_case_run,
    "MAGIC_INDEX": check_magic_index,
    "LONG_NAME": check_long_name,
    "GLOB_IMPORT": check_glob_import,
    "DEBUG_PRINT": check_debug_print,
    "INDEX_NAME": check_index_name,
    "ANON_TUPLE": check_anon_tuple,
    "BYTE_PATTERN": check_byte_pattern,
    "MAGIC_REPEAT": check_magic_repeat,
}


def check_source(src, touched):
    """Every finding for one file; `touched` is its added line numbers, or None for all of it."""
    findings = check_lines(src, touched)
    findings += check_spans(src, touched)
    findings += check_free_fns(src, touched)
    findings += check_file(src, touched)
    return findings


def check_lines(src, touched):
    findings = []
    for n in range(1, len(src.lines) + 1):
        if touched is not None and n not in touched:
            continue
        for rule, check in LINE_CHECKS.items():
            message = check(src, n)
            if message:
                findings.append(Finding(src.path, n, rule, message))
    return findings


def check_spans(src, touched):
    findings = []
    for span in src.spans:
        if touched is not None and not span.contains_any(touched):
            continue
        findings.extend(check_span_shape(src, span))
        if span.bailouts >= MAX_BAILOUTS and not span.in_tests:
            message = f"'{span.name}' has {span.bailouts} silent exits; return a typed outcome"
            findings.append(Finding(src.path, span.start, "SILENT_BAILOUTS", message))
    return findings


def check_span_shape(src, span):
    """Length, nesting and parameter count; clippy covers these for Rust."""
    if src.ext == RUST:
        return []
    findings = []
    if span.length > MAX_FN_LINES:
        message = f"'{span.name}' is {span.length} lines; split it (limit {MAX_FN_LINES})"
        findings.append(Finding(src.path, span.start, "FN_TOO_LONG", message))
    if span.depth > MAX_NESTING and not span.in_tests:
        message = f"'{span.name}' nests {span.depth} levels deep; extract the inner parts"
        findings.append(Finding(src.path, span.start, "NESTING", message))
    if len(span.params) > MAX_PARAMS:
        message = f"'{span.name}' takes {len(span.params)} parameters; group the ones that travel together"
        findings.append(Finding(src.path, span.start, "PARAM_CLUMP", message))
    return findings


def owned_free_fns(src):
    """Production free functions whose first parameter is a data type this crate defines."""
    for span in src.spans:
        receiver = receiver_type(span.params)
        owned = receiver in src.owned_types and not CONTEXT_TYPE_RE.search(receiver)
        if span.is_free and not span.in_tests and owned:
            yield span, receiver


def check_free_fns(src, touched):
    groups = {}
    for span, receiver in owned_free_fns(src):
        groups.setdefault(receiver, []).append(span)

    findings = []
    for receiver, spans in groups.items():
        fresh = [span for span in spans if touched is None or span.start in touched]
        if len(spans) < FREE_CLUMP_MIN or not fresh:
            continue
        names = ", ".join(span.name for span in spans[:3])
        message = f"{len(spans)} free fns take {receiver} first ({names}...); make them methods on it"
        findings.append(Finding(src.path, fresh[0].start, "FREE_FN_CLUMP", message))
    return findings


def check_file(src, touched):
    if touched is not None and not touched:
        return []
    findings = []
    if src.production_lines > MAX_FILE_LINES:
        message = f"{src.production_lines} lines outside tests; split by responsibility"
        findings.append(Finding(src.path, 1, "FILE_TOO_LONG", message))
    if src.ext == RUST and src.module_depth > MAX_MODULE_DEPTH:
        message = f"{src.module_depth} levels under src/; flatten so each level says something"
        findings.append(Finding(src.path, 1, "DEEP_MODULE", message))
    return findings
