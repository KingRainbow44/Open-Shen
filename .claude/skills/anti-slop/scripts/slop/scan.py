"""Splits source lines into code, with string contents blanked, and comment text."""

import re
from dataclasses import dataclass

RUST = ".rs"
PYTHON = ".py"
SCRIPT = frozenset({".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs"})
STYLE = frozenset({".css", ".html"})
CHECKED = frozenset({RUST, PYTHON}) | SCRIPT | STYLE
FORMATTED = frozenset({RUST}) | SCRIPT

CHAR_LITERAL_RE = re.compile(r"'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^'\\])'")
RAW_STRING_RE = re.compile(r'(?:b|c)?r(#*)"')


@dataclass(frozen=True)
class Syntax:
    line_comment: str | None
    block_comment: tuple[str, str] | None
    nested_comments: bool
    # Each entry is (quote, whether the string may run past the end of its line).
    strings: tuple[tuple[str, bool], ...]


SCRIPT_SYNTAX = Syntax("//", ("/*", "*/"), False, (('"', False), ("'", False), ("`", True)))
STYLE_SYNTAX = Syntax(None, ("/*", "*/"), False, (('"', False), ("'", False)))
SYNTAX = {
    RUST: Syntax("//", ("/*", "*/"), True, (('"', True),)),
    PYTHON: Syntax("#", None, False, (('"""', True), ("'''", True), ('"', False), ("'", False))),
    **{ext: SCRIPT_SYNTAX for ext in SCRIPT},
    **{ext: STYLE_SYNTAX for ext in STYLE},
}


@dataclass
class ScanState:
    closer: str = ""
    in_comment: bool = False
    escapes: bool = True
    spans_lines: bool = True
    depth: int = 0

    def open_string(self, closer, escapes, spans_lines):
        self.closer = closer
        self.in_comment = False
        self.escapes = escapes
        self.spans_lines = spans_lines

    def open_comment(self, closer):
        self.closer = closer
        self.in_comment = True
        self.escapes = False
        self.spans_lines = True
        self.depth = 1


class Scanner:
    def __init__(self, ext):
        self.syntax = SYNTAX[ext]
        self.rust = ext == RUST
        self.state = ScanState()

    def scan(self, lines):
        code = []
        comments = []
        for line in lines:
            line_code, line_comment = self.scan_line(line)
            code.append(line_code)
            comments.append(line_comment)
            if self.state.closer and not self.state.spans_lines:
                self.state.closer = ""
        return code, comments

    def scan_line(self, line):
        syntax = self.syntax
        code = []
        comment = []
        i = 0
        while i < len(line):
            if self.state.closer:
                i = self.consume_open(line, i, comment)
            elif syntax.line_comment and line.startswith(syntax.line_comment, i):
                comment.append(line[i + len(syntax.line_comment) :])
                break
            elif syntax.block_comment and line.startswith(syntax.block_comment[0], i):
                self.state.open_comment(syntax.block_comment[1])
                i += len(syntax.block_comment[0])
            else:
                i = self.scan_code(line, i, code)
        return "".join(code), "".join(comment)

    def scan_code(self, line, i, code):
        if self.rust:
            char = CHAR_LITERAL_RE.match(line, i)
            if char:
                code.append("''")
                return char.end()

            raw = RAW_STRING_RE.match(line, i)
            joined_to_identifier = i > 0 and (line[i - 1].isalnum() or line[i - 1] == "_")
            if raw and not joined_to_identifier:
                self.state.open_string('"' + raw.group(1), escapes=False, spans_lines=True)
                code.append('""')
                return raw.end()

        for quote, spans_lines in self.syntax.strings:
            if line.startswith(quote, i):
                self.state.open_string(quote, escapes=True, spans_lines=spans_lines)
                code.append('""')
                return i + len(quote)

        code.append(line[i])
        return i + 1

    def consume_open(self, line, i, comment):
        state = self.state
        opener = self.syntax.block_comment[0] if self.syntax.block_comment else None
        while i < len(line):
            if state.in_comment and self.syntax.nested_comments and line.startswith(opener, i):
                state.depth += 1
                i += len(opener)
            elif state.escapes and line[i] == "\\":
                i += 2
            elif line.startswith(state.closer, i):
                i += len(state.closer)
                state.depth -= 1
                if not state.in_comment or state.depth == 0:
                    state.closer = ""
                    return i
            else:
                if state.in_comment:
                    comment.append(line[i])
                i += 1
        return i


def block_end(code, start):
    """Index of the line closing the block opened at or after `start`, and its deepest nesting."""
    depth = 0
    deepest = 0
    opened = False
    for n in range(start, len(code)):
        for ch in code[n]:
            if ch == "{":
                depth += 1
                deepest = max(deepest, depth)
                opened = True
            elif ch == "}":
                depth -= 1
        if not opened and code[n].rstrip().endswith(";"):
            return None
        if opened and depth <= 0:
            return n, deepest
    return None
