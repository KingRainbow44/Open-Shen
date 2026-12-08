//! The reference pipeline spellings of `cmd_id` and `mask`, rewritten to the bundled options.

use std::collections::HashMap;
use std::mem;

use protox::file::File;
use protox::prost_reflect::prost_types::source_code_info::Location;
use protox::prost_reflect::prost_types::uninterpreted_option::NamePart;
use protox::prost_reflect::prost_types::{
    DescriptorProto, FieldDescriptorProto, UninterpretedOption,
};

use crate::diag::{DiagnosticKind, Diagnostics};
use crate::load::OPTIONS_IMPORT;

/// Matched in any case, dumps also write `CmdID:`.
const CMD_ID_COMMENT: &str = "CmdId:";

// Descriptor field numbers, as `SourceCodeInfo` paths spell them.
const FILE_MESSAGE_TYPE: i32 = 4;
const MESSAGE_FIELD: i32 = 2;
const MESSAGE_NESTED_TYPE: i32 = 3;
const FIELD_OPTIONS: i32 = 8;
const UNINTERPRETED_OPTION: i32 = 999;

/// Rewrites `// CmdId: N` and `[mask = "..."]` to `(open_shen.cmd_id)` and `(open_shen.mask)`.
///
/// A message or field given both spellings keeps the option once, or is an error if they differ.
pub(crate) fn normalize(file: File, diags: &mut Diagnostics) -> File {
    let mut descriptor = file.file_descriptor_proto().clone();
    let mut locations = descriptor
        .source_code_info
        .as_mut()
        .map(|info| mem::take(&mut info.location))
        .unwrap_or_default();

    let mut rewrite = Rewrite {
        file: file.name(),
        locations: HashMap::new(),
        removed: Vec::new(),
        changed: false,
        diags,
    };

    for location in &locations {
        rewrite.locations.entry(&location.path).or_insert(location);
    }

    rewrite.messages(&mut descriptor.message_type, &[FILE_MESSAGE_TYPE], "");
    rewrite.stray_cmd_ids(&locations);
    let Rewrite { changed, removed, .. } = rewrite;
    if !changed {
        return file;
    }

    for option in &removed {
        drop_option_location(&mut locations, option);
    }

    if let Some(info) = descriptor.source_code_info.as_mut() {
        info.location = locations;
    }

    if !descriptor
        .dependency
        .iter()
        .any(|name| name == OPTIONS_IMPORT)
    {
        descriptor.dependency.push(OPTIONS_IMPORT.to_owned());
    }

    File::from_file_descriptor_proto(descriptor)
}

struct Rewrite<'a> {
    file: &'a str,
    locations: HashMap<&'a [i32], &'a Location>,
    /// Paths of the bare masks dropped beside a `(open_shen.mask)`.
    removed: Vec<Vec<i32>>,
    changed: bool,
    diags: &'a mut Diagnostics,
}

impl Rewrite<'_> {
    fn messages(&mut self, messages: &mut [DescriptorProto], path: &[i32], scope: &str) {
        for (index, message) in messages.iter_mut().enumerate() {
            let path = [path, &[index as i32]].concat();
            let dotted = match scope {
                "" => message.name().to_owned(),
                scope => format!("{scope}.{}", message.name()),
            };

            self.cmd_id(message, &path, &dotted);
            for (index, field) in message.field.iter_mut().enumerate() {
                let path = [&path[..], &[MESSAGE_FIELD, index as i32]].concat();
                let location = format!("{dotted}.{}", field.name());
                self.mask(field, &path, &location);
            }

            let nested = [&path[..], &[MESSAGE_NESTED_TYPE]].concat();
            self.messages(&mut message.nested_type, &nested, &dotted);
        }
    }

    fn cmd_id(&mut self, message: &mut DescriptorProto, path: &[i32], dotted: &str) {
        let comment = self
            .locations
            .get(path)
            .and_then(|location| location.leading_comments.as_deref())
            .unwrap_or_default();
        let mut values = cmd_id_lines(comment);
        let Some(value) = values.next() else {
            return;
        };

        if values.next().is_some() {
            let text = format!("more than one `{CMD_ID_COMMENT}` line above the message");
            self.error(path, dotted, text);
            return;
        }

        let Ok(cmd_id) = value.parse::<u32>().map(u64::from) else {
            let text = format!("`{CMD_ID_COMMENT} {value}` is not a decimal `u32` cmd id");
            self.error(path, dotted, text);
            return;
        };

        let explicit = message.options.as_ref().and_then(|options| {
            let list = &options.uninterpreted_option;
            list.iter().find(|option| is_option(option, "cmd_id"))
        });

        match explicit.map(|option| option.positive_int_value) {
            Some(value) if value == Some(cmd_id) => {}
            Some(_) => {
                let text = format!("`{CMD_ID_COMMENT} {cmd_id}` disagrees with the option");
                self.error(path, dotted, text);
            }
            None => {
                let options = message.options.get_or_insert_default();
                options.uninterpreted_option.push(UninterpretedOption {
                    name: option_name("cmd_id"),
                    positive_int_value: Some(cmd_id),
                    ..UninterpretedOption::default()
                });
                self.changed = true;
            }
        }
    }

    fn mask(&mut self, field: &mut FieldDescriptorProto, path: &[i32], location: &str) {
        let Some(options) = field.options.as_mut() else {
            return;
        };

        let list = &mut options.uninterpreted_option;
        let bare: Vec<usize> = (0..list.len())
            .filter(|&index| is_bare_mask(&list[index]))
            .collect();
        let Some(&first) = bare.first() else {
            return;
        };

        self.changed = true;

        if bare.len() > 1 {
            let text = "`mask` is given more than once".to_owned();
            self.error(path, location, text);
        }

        let dropped = match list.iter().find(|option| is_option(option, "mask")) {
            Some(explicit) => {
                if explicit.string_value != list[first].string_value {
                    let text = "`mask` disagrees with `(open_shen.mask)`".to_owned();
                    self.error(path, location, text);
                }

                &bare[..]
            }
            None => {
                list[first].name = option_name("mask");
                &bare[1..]
            }
        };

        // We drop them on a mismatch too, so protox doesn't also reject them.
        for &index in dropped.iter().rev() {
            list.remove(index);
            let option = [path, &[FIELD_OPTIONS, UNINTERPRETED_OPTION, index as i32]].concat();
            self.removed.push(option);
        }
    }

    /// Reports each `CmdId:` line outside a message's leading comment, which nothing reads.
    fn stray_cmd_ids(&mut self, locations: &[Location]) {
        let file = self.file;
        for location in locations {
            let path = &location.path[..];
            let leading = location.leading_comments.as_deref();
            let trailing = location.trailing_comments.as_deref();
            let detached = location
                .leading_detached_comments
                .iter()
                .map(String::as_str);
            let mut stray = leading
                .filter(|_| !is_message(path))
                .into_iter()
                .chain(trailing)
                .chain(detached);
            if stray.any(|comment| cmd_id_lines(comment).next().is_some()) {
                let text = format!("`{CMD_ID_COMMENT}` is only read directly above a message");
                self.error(path, file, text);
            }
        }
    }

    /// Reports at `location`, with the line `path` starts on.
    fn error(&mut self, path: &[i32], location: &str, text: String) {
        let line = self
            .locations
            .get(path)
            .and_then(|location| location.span.first())
            .map_or(0, |line| line + 1);
        let text = format!("{}:{line}: {text}", self.file);
        self.diags
            .error(DiagnosticKind::OptionSpelling, location, text);
    }
}

/// `N` from each `CmdId: N` line of `comment`.
fn cmd_id_lines(comment: &str) -> impl Iterator<Item = &str> {
    comment.lines().filter_map(|line| {
        let (key, value) = line.trim().split_at_checked(CMD_ID_COMMENT.len())?;
        key.eq_ignore_ascii_case(CMD_ID_COMMENT)
            .then(|| value.trim())
    })
}

fn is_message(path: &[i32]) -> bool {
    let [FILE_MESSAGE_TYPE, _, nested @ ..] = path else {
        return false;
    };

    nested
        .chunks(2)
        .all(|pair| matches!(pair, [MESSAGE_NESTED_TYPE, _]))
}

fn is_bare_mask(option: &UninterpretedOption) -> bool {
    matches!(option.name.as_slice(), [part] if !part.is_extension && part.name_part == "mask")
}

/// Is `option` `(open_shen.<name>)`, or the `(<name>)` that resolves to it under `open_shen`?
fn is_option(option: &UninterpretedOption, name: &str) -> bool {
    let [part] = option.name.as_slice() else {
        return false;
    };

    let qualified = part
        .name_part
        .trim_start_matches('.')
        .strip_prefix("open_shen.");

    part.is_extension && (part.name_part == name || qualified == Some(name))
}

fn option_name(name: &str) -> Vec<NamePart> {
    let name_part = format!("open_shen.{name}");
    vec![NamePart { name_part, is_extension: true }]
}

/// Drops the location of the uninterpreted option at `removed` and shifts its later siblings.
fn drop_option_location(locations: &mut Vec<Location>, removed: &[i32]) {
    let (&index, list) = removed
        .split_last()
        .expect("an option path ends in its index");

    locations.retain(|location| !location.path.starts_with(removed));
    for location in locations {
        let Some(sibling) = location.path.strip_prefix(list) else {
            continue;
        };

        if sibling.first().is_some_and(|&sibling| sibling > index) {
            location.path[list.len()] -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_protobuf::MaskStep;
    use protox::file::{FileResolver, GoogleFileResolver};

    use super::*;
    use crate::diag::DiagnosticKind::*;
    use crate::diag::Scope;
    use crate::ir::{Options, option_str, option_u32};
    use crate::load;
    use crate::test_support::{base, files, version};

    const SHARED: &str = "message Vector { float x = 1; }";
    const PING: &str = "message PingReq { option (open_shen.command) = 1; int32 c = 3; }";

    #[test]
    fn cmd_id_comment_and_bare_mask_act_as_the_options() {
        let (result, kinds, _) = version(
            PING,
            SHARED,
            "// CmdId: 101\nmessage PingReq { int32 c = 8 [mask = \"(value - 7) ^ 555\"]; }",
        );
        assert_eq!(kinds, []);
        let (schema, numbering) = result.unwrap();
        let ping = schema.by_name["open_shen.proto.PingReq"];
        assert_eq!(numbering.cmd_ids.get(&ping), Some(&101));
        let wire = numbering.wire(ping, 0).unwrap();
        assert_eq!(wire.mask, Some(vec![MaskStep::Sub(7), MaskStep::Xor(555)]));
    }

    #[test]
    fn reference_spellings_need_no_options_import() {
        let text = "syntax = \"proto3\";\npackage open_shen.proto.v72;\n\n// CmdId: 4254\n\
                    message SetUpAvatarTeamRsp {\n  \
                      uint64 cur_avatar_guid = 9 [mask = \"(value + 3667) ^ 14049\"];\n}\n";
        let mut diags = Diagnostics::new(Scope::Version("v72".to_owned()));
        let pool = load::compile(&files(&[("cmd.proto", text)]), &[], &mut diags).unwrap();
        assert!(diags.list.is_empty(), "{:?}", diags.list);
        let options = Options::of(&pool);
        let message = pool
            .get_message_by_name("open_shen.proto.v72.SetUpAvatarTeamRsp")
            .unwrap();
        assert_eq!(option_u32(&message.options(), &options.cmd_id), Some(4254));
        let field = message.get_field_by_name("cur_avatar_guid").unwrap();
        assert_eq!(
            option_str(&field.options(), &options.mask).as_deref(),
            Some("(value + 3667) ^ 14049")
        );
    }

    #[test]
    fn both_spellings_that_agree_are_accepted() {
        let (result, kinds, _) = version(
            PING,
            SHARED,
            "// CmdId: 101\nmessage PingReq {\n  option (open_shen.cmd_id) = 101;\n  \
             int32 c = 8 [mask = \"value ^ 5\", (open_shen.mask) = \"value ^ 5\"];\n}",
        );
        assert_eq!(kinds, []);
        let (schema, numbering) = result.unwrap();
        let ping = schema.by_name["open_shen.proto.PingReq"];
        assert_eq!(numbering.cmd_ids.get(&ping), Some(&101));
        let wire = numbering.wire(ping, 0).unwrap();
        assert_eq!(wire.mask, Some(vec![MaskStep::Xor(5)]));
    }

    #[test]
    fn both_spellings_that_disagree_are_an_error_naming_the_line() {
        let (_, kinds, messages) = version(
            PING,
            SHARED,
            "// CmdId: 101\nmessage PingReq {\n  option (open_shen.cmd_id) = 102;\n  \
             int32 c = 8 [mask = \"value ^ 5\", (open_shen.mask) = \"value ^ 6\"];\n}",
        );
        assert_eq!(kinds, [OptionSpelling, OptionSpelling]);
        assert!(messages[0].starts_with("cmd.proto:6:"), "{messages:?}");
        assert!(messages[1].starts_with("cmd.proto:8:"), "{messages:?}");
    }

    /// A version body whose first diagnostic should be `OptionSpelling` on `line`.
    struct Misplaced {
        body: &'static str,
        line: u32,
    }

    fn assert_spelling_error(cases: &[Misplaced]) {
        for case in cases {
            let (_, kinds, messages) = version(PING, SHARED, case.body);
            assert_eq!(kinds.first(), Some(&OptionSpelling), "{}", case.body);
            let line = format!("cmd.proto:{}:", case.line);
            assert!(messages[0].starts_with(&line), "{messages:?}");
        }
    }

    #[test]
    fn cmd_id_comment_that_is_not_a_u32_is_an_error_naming_the_line() {
        for value in ["0x65", "-1", "4294967296"] {
            let body = format!("// CmdId: {value}\nmessage PingReq {{}}");
            let (_, kinds, messages) = version(PING, SHARED, &body);
            assert_eq!(kinds, [OptionSpelling, FieldMissing, CommandMissing]);
            assert!(messages[0].starts_with("cmd.proto:6:"), "{messages:?}");
        }
    }

    #[test]
    fn cmd_id_comment_in_any_case_is_read() {
        for key in ["CmdID", "cmdid"] {
            let body = format!("// {key}: 101\nmessage PingReq {{ int32 c = 3; }}");
            let (result, kinds, _) = version(PING, SHARED, &body);
            assert_eq!(kinds, []);
            let (schema, numbering) = result.unwrap();
            let ping = schema.by_name["open_shen.proto.PingReq"];
            assert_eq!(numbering.cmd_ids.get(&ping), Some(&101));
        }
    }

    #[test]
    fn cmd_id_line_below_other_comment_lines_is_read() {
        let (_, kinds, _) = version(
            PING,
            SHARED,
            "// Pings the server.\n// CmdId: 101\nmessage PingReq { int32 c = 3; }",
        );
        assert_eq!(kinds, []);
    }

    #[test]
    fn cmd_id_comment_that_is_not_read_is_an_error_naming_the_line() {
        assert_spelling_error(&[
            Misplaced {
                body: "// CmdId: 101\n\nmessage PingReq { int32 c = 3; }",
                line: 4,
            },
            Misplaced {
                body: "\n// CmdId: 101\n\nmessage PingReq { int32 c = 3; }",
                line: 8,
            },
            Misplaced {
                body: "\n// CmdId: 101\n  \nmessage PingReq { int32 c = 3; }",
                line: 8,
            },
            Misplaced {
                body: "message PingReq { // CmdId: 101\n  int32 c = 3;\n}",
                line: 5,
            },
            Misplaced {
                body: "message PingReq {\n  int32 c = 3; // CmdId: 101\n}",
                line: 6,
            },
        ]);
    }

    #[test]
    fn cmd_id_comment_on_anything_but_a_message_is_an_error() {
        assert_spelling_error(&[
            Misplaced {
                body: "message PingReq { int32 c = 3; }\n\
                       // CmdId: 101\nenum Kind { KIND_NONE = 0; }",
                line: 7,
            },
            Misplaced {
                body: "message PingReq {\n  // CmdId: 101\n  int32 c = 3;\n}",
                line: 7,
            },
        ]);
    }

    #[test]
    fn two_cmd_id_lines_in_one_comment_are_an_error() {
        assert_spelling_error(&[Misplaced {
            body: "// CmdId: 101\n// CmdId: 101\nmessage PingReq { int32 c = 3; }",
            line: 7,
        }]);
    }

    #[test]
    fn relative_option_names_take_part_in_the_spelling_check() {
        let (_, kinds, _) = version(
            PING,
            SHARED,
            "// CmdId: 101\nmessage PingReq {\n  option (cmd_id) = 101;\n  \
             int32 c = 8 [mask = \"value ^ 5\", (mask) = \"value ^ 5\"];\n}",
        );
        assert_eq!(kinds, []);

        let (_, kinds, _) = version(
            PING,
            SHARED,
            "// CmdId: 101\nmessage PingReq {\n  option (cmd_id) = 102;\n  \
             int32 c = 8 [mask = \"value ^ 5\", (mask) = \"value ^ 6\"];\n}",
        );
        assert_eq!(kinds, [OptionSpelling, OptionSpelling]);
    }

    #[test]
    fn bare_mask_given_twice_is_an_error() {
        let (_, kinds, messages) = version(
            PING,
            SHARED,
            "// CmdId: 101\nmessage PingReq {\n  \
             int32 c = 8 [mask = \"value ^ 5\", mask = \"value ^ 6\"];\n}",
        );
        assert_eq!(kinds, [OptionSpelling]);
        assert!(messages[0].starts_with("cmd.proto:7:"), "{messages:?}");
    }

    #[test]
    fn cmd_id_comments_on_nested_messages_around_a_map_field_are_read() {
        let text = "syntax = \"proto3\";\npackage open_shen.proto.v72;\n\nmessage Outer {\n  \
                    // CmdId: 6\n  message First {}\n  map<uint32, uint32> table = 1;\n  \
                    // CmdId: 7\n  message Second {\n    uint32 a = 1 [mask = \"value ^ 3\"];\n  \
                    }\n}\n";
        let mut diags = Diagnostics::new(Scope::Version("v72".to_owned()));
        let pool = load::compile(&files(&[("cmd.proto", text)]), &[], &mut diags).unwrap();
        assert!(diags.list.is_empty(), "{:?}", diags.list);

        let options = Options::of(&pool);
        let cmd_id = |name: &str| {
            let message = pool.get_message_by_name(name).unwrap();
            option_u32(&message.options(), &options.cmd_id)
        };
        assert_eq!(cmd_id("open_shen.proto.v72.Outer"), None);
        assert_eq!(cmd_id("open_shen.proto.v72.Outer.First"), Some(6));
        assert_eq!(cmd_id("open_shen.proto.v72.Outer.TableEntry"), None);
        assert_eq!(cmd_id("open_shen.proto.v72.Outer.Second"), Some(7));

        let second = pool
            .get_message_by_name("open_shen.proto.v72.Outer.Second")
            .unwrap();
        let field = second.get_field_by_name("a").unwrap();
        assert_eq!(
            option_str(&field.options(), &options.mask).as_deref(),
            Some("value ^ 3")
        );
    }

    #[test]
    fn path_constants_match_descriptor_proto() {
        let file = GoogleFileResolver::new()
            .open_file("google/protobuf/descriptor.proto")
            .unwrap();
        let descriptor = file.file_descriptor_proto();
        let number = |message: &str, field: &str| {
            let message = descriptor.message_type.iter().find(|m| m.name() == message);
            let fields = &message.unwrap().field;
            fields.iter().find(|f| f.name() == field).unwrap().number()
        };

        assert_eq!(
            number("FileDescriptorProto", "message_type"),
            FILE_MESSAGE_TYPE
        );
        assert_eq!(number("DescriptorProto", "field"), MESSAGE_FIELD);
        assert_eq!(
            number("DescriptorProto", "nested_type"),
            MESSAGE_NESTED_TYPE
        );
        assert_eq!(number("FieldDescriptorProto", "options"), FIELD_OPTIONS);
        assert_eq!(
            number("FieldOptions", "uninterpreted_option"),
            UNINTERPRETED_OPTION
        );
    }

    #[test]
    fn reference_spellings_are_rejected_where_the_options_are() {
        let (_, reference) = base("// CmdId: 3\nmessage A {}");
        let (_, option) = base("message A { option (open_shen.cmd_id) = 3; }");
        assert_eq!(reference, [OptionOutsideRole]);
        assert_eq!(reference, option);

        let (_, reference) = base("message A { uint32 a = 1 [mask = \"value ^ 3\"]; }");
        let (_, option) = base("message A { uint32 a = 1 [(open_shen.mask) = \"value ^ 3\"]; }");
        assert_eq!(reference, [MaskOutsideVersion]);
        assert_eq!(reference, option);
    }
}
