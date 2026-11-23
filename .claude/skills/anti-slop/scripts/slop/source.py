"""One source file: its masked code, where its tests sit, and the shape of its functions."""

import re
from dataclasses import dataclass, field
from functools import cache
from pathlib import Path

from slop.scan import PYTHON, RUST, Scanner, block_end

PRIMITIVES = frozenset(
    {"u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "isize"}
    | {"f32", "f64", "bool", "char", "str", "String"}
)

RUST_FN_RE = re.compile(
    r'^\s*(?:pub(?:\([^)]*\))?\s+)?(?:(?:const|async|unsafe|extern(?:\s+"")?)\s+)*fn\s+(\w+)'
)
PYTHON_FN_RE = re.compile(r"^(\s*)(?:async\s+)?def\s+(\w+)")
IMPL_RE = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?(?:impl|trait)\b")
TEST_ATTR_RE = re.compile(
    r"^\s*#\[(?![^\]]*\bnot\s*\(\s*test\b)(?:cfg\((?!not\b)[^\]]*\btest\b|(?:\w+::)?test\b)"
)
ATTRIBUTE_RE = re.compile(r"^\s*#!?\[")
SELF_PARAM_RE = re.compile(r"^&?\s*(?:'\w+\s+)?(?:mut\s+)?self$")
TYPE_DEF_RE = re.compile(
    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:struct|enum|union|type)\s+([A-Z]\w*)", re.MULTILINE
)

RETURN_BAIL_RE = re.compile(r"^\s*return(?:\s+None|\s+Ok\(\(\)\))?\s*;?\s*$")
INLINE_BAIL_RE = re.compile(
    r"\belse\s*\{\s*(?:return(?:\s+None|\s+Ok\(\(\)\))?|continue)\s*;?\s*\}"
)
DISCARDED_ERROR_RE = re.compile(r"\.ok\(\)\?")

LITERAL_RE = re.compile(r"(?<![\w.])(0x[0-9A-Fa-f_]{3,}|\d{3,}(?:_\d+)*)(?![\w.])")
DEFINITION_RE = re.compile(r"\b(?:const|static|enum)\b")
DISCRIMINANT_RE = re.compile(r"^\s*[A-Z]\w*\s*=\s*")
ARM_TO_LITERAL_RE = re.compile(r"=>\s*(?:0x[\da-fA-F_]+|\d[\d_]*)\s*,?\s*$")
ARM_FROM_LITERAL_RE = re.compile(r"^\s*(?:0x[\da-fA-F_]+|\d[\d_]*)(?:\s*\|\s*\S+)*\s*=>")


@dataclass
class FnSpan:
    name: str
    start: int
    end: int
    depth: int
    in_tests: bool
    params: list[str] = field(default_factory=list)
    bailouts: int = 0
    is_free: bool = False

    @property
    def length(self):
        return self.end - self.start + 1

    def contains_any(self, lines):
        return any(self.start <= n <= self.end for n in lines)


class SourceFile:
    def __init__(self, path, lines, disk_path):
        self.path = path
        self.disk_path = disk_path
        self.ext = Path(path).suffix.lower()
        self.lines = lines
        self.code, self.comments = Scanner(self.ext).scan(lines)
        self.test_lines = self.find_test_lines()
        self.module_depth = module_depth(path)
        self.owned_types = self.find_owned_types()
        self.spans = self.find_spans()
        self.literal_counts = self.count_literals()

    @property
    def is_test_file(self):
        stem = Path(self.path).stem
        in_tests_dir = "/tests/" in "/" + self.path
        return in_tests_dir or stem in {"tests", "testing"} or stem.startswith("test_")

    @property
    def is_binary_entry(self):
        padded = "/" + self.path
        return Path(self.path).name == "main.rs" or "/bin/" in padded or "/examples/" in padded

    @property
    def production_lines(self):
        return sum(1 for n in range(1, len(self.lines) + 1) if not self.in_tests(n))

    def in_tests(self, lineno):
        return self.is_test_file or lineno in self.test_lines

    def span_at(self, lineno):
        return next((span for span in self.spans if span.start <= lineno <= span.end), None)

    def find_test_lines(self):
        tested = set()
        if self.ext != RUST:
            return tested
        n = 0
        while n < len(self.code):
            if not TEST_ATTR_RE.match(self.code[n]):
                n += 1
                continue
            after_attribute = self.code[n][attribute_end(self.code[n]) :]
            item = n if after_attribute.strip() else self.next_item(n + 1)
            block = block_end(self.code, item)
            end = block[0] if block else n
            tested.update(range(n + 1, end + 2))
            n = end + 1
        return tested

    def next_item(self, n):
        """First line at or after `n` that isn't blank or another attribute."""
        while n < len(self.code) and (ATTRIBUTE_RE.match(self.code[n]) or not self.code[n].strip()):
            n += 1
        return n

    def find_owned_types(self):
        if self.ext != RUST:
            return frozenset()
        root = crate_root_of(self.disk_path)
        return crate_types(root) if root else frozenset()

    def find_spans(self):
        if self.ext == RUST:
            return self.rust_spans()
        if self.ext == PYTHON:
            return self.python_spans()
        return []

    def rust_spans(self):
        impl_lines = set()
        for n, code in enumerate(self.code):
            block = block_end(self.code, n) if IMPL_RE.match(code) else None
            if block:
                impl_lines.update(range(n + 1, block[0] + 2))

        spans = []
        for n, code in enumerate(self.code):
            match = RUST_FN_RE.match(code)
            block = block_end(self.code, n) if match else None
            if not block:
                continue
            end, deepest = block
            body = self.code[n : end + 1]
            span = FnSpan(
                name=match.group(1),
                start=n + 1,
                end=end + 1,
                depth=max(deepest - 1, 0),
                in_tests=self.in_tests(n + 1),
                params=split_params(" ".join(body)[match.end() :], self.ext),
                bailouts=count_bailouts(body),
                is_free=n + 1 not in impl_lines,
            )
            spans.append(span)
        return spans

    def python_spans(self):
        spans = []
        for n, code in enumerate(self.code):
            match = PYTHON_FN_RE.match(code)
            if not match:
                continue
            last, deepest = self.indented_block(n, len(match.group(1)))
            span = FnSpan(
                name=match.group(2),
                start=n + 1,
                end=last + 1,
                depth=max(deepest - 1, 0),
                in_tests=self.in_tests(n + 1),
                params=split_params(" ".join(self.code[n : last + 1]), self.ext),
            )
            spans.append(span)
        return spans

    def indented_block(self, start, indent):
        """Last line of the block opened at `start`, and its deepest nesting in 4-space steps."""
        last = start
        deepest = 0
        for n in range(start + 1, len(self.code)):
            code = self.code[n]
            if not code.strip():
                continue
            current = len(code) - len(code.lstrip())
            if current <= indent:
                break
            last = n
            deepest = max(deepest, (current - indent) // 4)
        return last, deepest

    def count_literals(self):
        counts = {}
        for n, code in enumerate(self.code, start=1):
            if self.in_tests(n) or names_its_literals(code):
                continue
            for literal in LITERAL_RE.findall(code):
                if literal.strip("0x_"):
                    counts[literal] = counts.get(literal, 0) + 1
        return counts


def param_list_start(text):
    """Index of the `(` opening the parameter list, past any `<...>` generics."""
    depth = 0
    for i, ch in enumerate(text):
        if ch == "<":
            depth += 1
        elif ch == ">":
            depth -= 1
        elif ch == "(" and depth == 0:
            return i
    return len(text)


def split_params(text, ext):
    """Parameters of the first top-level list in `text`, minus receivers and Python's `*`, `/`."""
    # Python's `<` and `>` are comparisons, never brackets.
    openers, closers = ("(<[{", ")>]}") if ext == RUST else ("([{", ")]}")
    text = text.replace("->", "  ")
    text = text[param_list_start(text) :]
    depth = 0
    current = ""
    params = []
    for ch in text:
        if ch in openers:
            depth += 1
            if depth == 1 and ch == "(":
                continue
        elif ch in closers:
            depth -= 1
            if depth == 0:
                break
        if ch == "," and depth == 1:
            params.append(current.strip())
            current = ""
        elif depth >= 1:
            current += ch
    if current.strip():
        params.append(current.strip())
    if ext == PYTHON:
        params = [param for param in params if param not in {"*", "/"}]
        if params and params[0].split(":")[0].strip() == "cls":
            params = params[1:]
    return [param for param in params if not SELF_PARAM_RE.match(param.split(":")[0].strip())]


def module_depth(path):
    """Levels under the last `src/`, or 0 for a path outside any `src/`."""
    padded = "/" + path
    return len(padded.rsplit("/src/", 1)[1].split("/")) if "/src/" in padded else 0


def attribute_end(code):
    """Index just past the `]` closing the attribute `code` opens with."""
    depth = 0
    for i, ch in enumerate(code):
        if ch == "[":
            depth += 1
        elif ch == "]":
            depth -= 1
            if depth == 0:
                return i + 1
    return len(code)


def receiver_type(params):
    """Base name of the first parameter's type, or None for primitives and anonymous types."""
    if not params or ":" not in params[0]:
        return None
    ty = params[0].split(":", 1)[1]
    ty = re.sub(r"&|'\w+|\b(?:mut|dyn|impl)\b", " ", ty).strip()
    name = re.match(r"(?:\w+::)*([A-Z]\w*)", ty)
    if not name or name.group(1) in PRIMITIVES:
        return None
    return name.group(1)


def count_bailouts(body):
    count = 0
    previous = ""
    for line in body:
        stripped = line.strip()
        continue_after_else = stripped == "continue;" and previous.endswith("else {")
        if RETURN_BAIL_RE.match(line) or continue_after_else:
            count += 1
        count += len(INLINE_BAIL_RE.findall(line)) + len(DISCARDED_ERROR_RE.findall(line))
        if stripped:
            previous = stripped
    return count


def names_its_literals(code):
    """Definitions and lookup tables, where a bare literal is the name's other half."""
    return bool(
        DEFINITION_RE.search(code)
        or ATTRIBUTE_RE.match(code)
        or DISCRIMINANT_RE.match(code)
        or ARM_TO_LITERAL_RE.search(code)
        or ARM_FROM_LITERAL_RE.match(code)
    )


@cache
def crate_types(crate_root):
    names = set()
    for path in (crate_root / "src").rglob("*.rs"):
        names.update(TYPE_DEF_RE.findall(path.read_text(encoding="utf-8", errors="replace")))
    return frozenset(names)


def crate_root_of(path):
    for parent in Path(path).resolve().parents:
        if (parent / "Cargo.toml").is_file() and (parent / "src").is_dir():
            return parent
    return None
