use std::borrow::Cow;

const REQUIRE: &[u8] = b"require";

/// Which file and line each line of an inlined chunk came from.
#[derive(Debug, Default)]
pub(crate) struct LineMap {
    spans: Vec<Span>,
}

/// From chunk line `first` on, lines are `path` lines counted from `line`.
#[derive(Debug)]
struct Span {
    first: u32,
    path: String,
    line: u32,
}

impl LineMap {
    /// Rewrites every `<chunk>:<line>` in `message` to the file and line it came from.
    pub(crate) fn relocate(&self, chunk: &str, message: &str) -> String {
        if self.spans.is_empty() {
            return message.to_owned();
        }
        let prefix = format!("{chunk}:");
        let mut relocated = String::with_capacity(message.len());
        let mut rest = message;
        while let Some(at) = rest.find(&prefix) {
            let after = &rest[at + prefix.len()..];
            let digits = after.bytes().take_while(u8::is_ascii_digit).count();
            relocated.push_str(&rest[..at]);
            match after[..digits].parse::<u32>() {
                Ok(line) => {
                    let (path, line) = self.locate(line);
                    relocated.push_str(&format!("{path}:{line}"));
                }
                Err(_) => relocated.push_str(&prefix),
            }
            rest = &after[digits..];
        }
        relocated.push_str(rest);
        relocated
    }

    fn locate(&self, line: u32) -> (&str, u32) {
        let index = self.spans.partition_point(|span| span.first <= line);
        let span = &self.spans[index.saturating_sub(1)];
        (&span.path, span.line + line.saturating_sub(span.first))
    }
}

/// `source` with each `require "<name>"` line replaced by the text of `Common/<name>.lua`.
pub(crate) fn inline_requires<'a>(
    path: &str,
    source: &'a [u8],
    module: impl Fn(&str) -> Option<&'a [u8]>,
) -> Result<(Cow<'a, [u8]>, LineMap), String> {
    if find(source, REQUIRE).is_none() {
        return Ok((Cow::Borrowed(source), LineMap::default()));
    }
    let mut text = Vec::with_capacity(source.len());
    let mut spans = vec![Span {
        first: 1,
        path: path.to_owned(),
        line: 1,
    }];
    let mut offset = 0;
    let mut pieces = source.split(|&byte| byte == b'\n').peekable();
    while let Some(piece) = pieces.next() {
        let end = offset + piece.len() + usize::from(pieces.peek().is_some());
        let Some(name) = required_module(piece) else {
            if find(piece, REQUIRE).is_some() {
                let number = line_at(source, offset);
                return Err(format!(
                    "line {number}: `require` outside `require \"<name>\"`"
                ));
            }
            text.extend_from_slice(&source[offset..end]);
            offset = end;
            continue;
        };
        let module_path = format!("Common/{}.lua", String::from_utf8_lossy(name));
        let number = || line_at(source, offset);
        let Some(module_text) = module(&module_path) else {
            return Err(format!("line {}: {module_path} not found", number()));
        };
        if find(module_text, REQUIRE).is_some() {
            return Err(format!("line {}: {module_path} holds `require`", number()));
        }
        spans.push(Span {
            first: line_at(&text, text.len()),
            path: module_path,
            line: 1,
        });
        text.extend_from_slice(module_text);
        // A last line without a newline would swallow the next one into a `--` comment.
        if !module_text.is_empty() && !module_text.ends_with(b"\n") {
            text.push(b'\n');
        }
        spans.push(Span {
            first: line_at(&text, text.len()),
            path: path.to_owned(),
            line: line_at(source, end),
        });
        offset = end;
    }
    Ok((Cow::Owned(text), LineMap { spans }))
}

/// Line of byte `offset` as Lua's lexer counts: `\n`, `\r`, and `\r\n` or `\n\r` as one break.
fn line_at(text: &[u8], offset: usize) -> u32 {
    let mut line = 1;
    let mut bytes = text[..offset].iter().peekable();
    while let Some(&byte) = bytes.next() {
        if byte == b'\n' || byte == b'\r' {
            line += 1;
            bytes.next_if(|&&next| (next == b'\n' || next == b'\r') && next != byte);
        }
    }
    line
}

/// `require\s*"(.*)"` as official matches it: leftmost `require`, name up to the last `"`.
fn required_module(line: &[u8]) -> Option<&[u8]> {
    let mut start = 0;
    while let Some(offset) = find(&line[start..], REQUIRE) {
        let after = &line[start + offset + REQUIRE.len()..];
        let open = after.iter().position(|byte| !byte.is_ascii_whitespace());
        if let Some(open) = open
            && after[open] == b'"'
        {
            let quoted = &after[open + 1..];
            if let Some(close) = quoted.iter().rposition(|&byte| byte == b'"') {
                return Some(&quoted[..close]);
            }
        }
        start += offset + 1;
    }
    None
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use mlua::Value;

    use super::*;
    use crate::vm::{ChunkKey, Vm, test_vm};
    use crate::{LuaError, TableReader};

    const PATH: &str = "Gadget/probe.lua";

    const COMMON: [(&str, &str); 2] = [
        (
            "Common/V3_0/Appender.lua",
            "loads = (loads or 0) + 1\n\
             table.insert(triggers, { config_id = 9, name = \"APPENDED\" })",
        ),
        ("Common/Helper.lua", "function helper() return 7 end"),
    ];

    /// The `Vm` rides along: its reader is dead once the state drops.
    fn load(source: &str, common: &[(&str, &str)]) -> Result<(Vm, TableReader), LuaError> {
        let mut sources = vec![(PATH, source)];
        sources.extend_from_slice(common);
        let mut vm = test_vm(&sources);
        let reader = vm.load_chunk(ChunkKey::Gadget("probe".into()), PATH)?;
        Ok((vm, reader))
    }

    fn inline(source: &str) -> Result<(String, LineMap), String> {
        let modules = |path: &str| {
            COMMON
                .iter()
                .find(|(name, _)| *name == path)
                .map(|(_, text)| text.as_bytes())
        };
        let (text, lines) = inline_requires(PATH, source.as_bytes(), modules)?;
        Ok((String::from_utf8(text.into_owned()).unwrap(), lines))
    }

    #[test]
    fn require_runs_the_common_module_in_the_callers_environment() {
        let (_vm, reader) = load(
            "triggers = {}\n\
             require \"V3_0/Appender\"\n\
             require \"Helper\"\n\
             result = #triggers == 1 and triggers[1].name == 'APPENDED' and helper() == 7",
            &COMMON,
        )
        .unwrap();
        assert_eq!(
            reader.opt::<Value>("result").unwrap(),
            Some(Value::Boolean(true))
        );
    }

    #[test]
    fn a_required_module_reads_the_callers_locals() {
        let (_vm, reader) = load(
            "local defs = { gadget = 70360001 }\nrequire \"Reader\"",
            &[("Common/Reader.lua", "seen = defs.gadget")],
        )
        .unwrap();
        assert_eq!(reader.req::<i64>("seen").unwrap(), 70360001);
    }

    #[test]
    fn require_inlines_every_occurrence() {
        let (_vm, reader) = load(
            "triggers = {}\nrequire \"V3_0/Appender\"\nrequire \"V3_0/Appender\"",
            &COMMON,
        )
        .unwrap();
        assert_eq!(reader.req::<i64>("loads").unwrap(), 2);
    }

    #[test]
    fn a_missing_required_module_fails_with_its_name() {
        let error = load("x = 1\nrequire \"V9_9/NoSuchModule\"", &[])
            .err()
            .unwrap();
        assert!(matches!(error, LuaError::Runtime { .. }), "{error}");
        let message = error.to_string();
        assert!(
            message.contains("Common/V9_9/NoSuchModule.lua"),
            "{message}"
        );
        assert!(message.contains("line 2"), "{message}");
    }

    #[test]
    fn a_require_line_that_does_not_match_fails_the_compile() {
        let error = inline("x = 1\nlocal m = require(name)").err().unwrap();
        assert!(error.contains("line 2"), "{error}");
        let error = load("local m = require(name)", &[]).err().unwrap();
        assert!(matches!(error, LuaError::Runtime { .. }), "{error}");
    }

    #[test]
    fn a_common_module_holding_require_fails_the_requiring_script() {
        let common = [("Common/Nested.lua", "required_count = 1")];
        let error = load("require \"Nested\"", &common).err().unwrap();
        assert!(error.to_string().contains("Common/Nested.lua"), "{error}");
    }

    #[test]
    fn the_require_line_is_replaced_whole_and_the_name_runs_to_the_last_quote() {
        let (text, _) = inline("a = 1\n  require  \"Helper\"\nb = 2\n").unwrap();
        assert_eq!(text, "a = 1\nfunction helper() return 7 end\nb = 2\n");
        let error = inline("require \"Helper\" -- \"note\"").err().unwrap();
        assert!(error.contains("Common/Helper\" -- \"note.lua"), "{error}");
    }

    #[test]
    fn a_script_without_require_is_borrowed_unchanged() {
        let (text, lines) = inline_requires(PATH, b"x = 1", |_| None).unwrap();
        assert!(matches!(text, Cow::Borrowed(b"x = 1")));
        assert_eq!(
            lines.relocate(PATH, "Gadget/probe.lua:1: boom"),
            "Gadget/probe.lua:1: boom"
        );
    }

    #[test]
    fn relocate_maps_module_lines_and_the_lines_after_them() {
        let (_, lines) = inline("a = 1\nrequire \"V3_0/Appender\"\nb = 2\nc = 3").unwrap();
        let message =
            "Gadget/probe.lua:3: x; in function <Gadget/probe.lua:5>; Gadget/probe.lua:1:";
        assert_eq!(
            lines.relocate(PATH, message),
            "Common/V3_0/Appender.lua:2: x; in function <Gadget/probe.lua:4>; Gadget/probe.lua:1:"
        );
    }

    #[test]
    fn an_error_inside_an_inlined_module_names_the_module_and_its_line() {
        let common = [(
            "Common/V3_0/Broken.lua",
            "local fine = defs.a\nlocal broken = defs.missing.field",
        )];
        let error = load(
            "local defs = { a = 1 }\nrequire \"V3_0/Broken\"\nx = 1",
            &common,
        )
        .err()
        .unwrap();
        let message = error.to_string();
        assert!(message.contains("Common/V3_0/Broken.lua:2:"), "{message}");
        assert!(!message.contains("Gadget/probe.lua:3:"), "{message}");
    }

    #[test]
    fn an_error_after_an_inlined_module_names_the_group_line() {
        let error = load(
            "triggers = {}\nrequire \"V3_0/Appender\"\nx = 1\nlocal broken = nothing.field",
            &COMMON,
        )
        .err()
        .unwrap();
        let message = error.to_string();
        assert!(message.contains("Gadget/probe.lua:4:"), "{message}");
    }

    #[test]
    fn lone_carriage_returns_before_a_require_count_as_lines_the_way_lua_does() {
        let common = [("Common/Broken.lua", "local broken = nothing.field")];
        for source in [
            "a = 1\r b = 2\r c = 3\nrequire \"Broken\"",
            "a = 1\r\nb = 2\n\rc = 3\r\nrequire \"Broken\"\r\nx = 1",
        ] {
            let error = load(source, &common).err().unwrap();
            assert!(
                error.to_string().contains("Common/Broken.lua:1:"),
                "{error}"
            );
        }
        let error = load(
            "a = 1\r b = 2\nrequire \"Helper\"\nlocal broken = nothing.field",
            &COMMON,
        )
        .err()
        .unwrap();
        assert!(error.to_string().contains("Gadget/probe.lua:4:"), "{error}");
    }

    #[test]
    fn a_syntax_error_inside_an_inlined_module_names_the_module() {
        let common = [("Common/Typo.lua", "ok = 1\nbad = = 2")];
        let error = load("require \"Typo\"", &common).err().unwrap();
        assert!(matches!(error, LuaError::Syntax { .. }), "{error}");
        assert!(error.to_string().contains("Common/Typo.lua:2:"), "{error}");
    }
}
