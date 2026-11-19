use heck::ToUpperCamelCase;

use crate::emit::{RT, Writer, literal};
use crate::manifest::VersionSection;

/// `Version` over the enabled version crates; reads only the manifest.
pub(crate) fn emit_facade(prefix: &str, versions: &[&VersionSection]) -> String {
    let base = format!("::{prefix}_base");
    let crate_of = |version: &VersionSection| format!("::{prefix}_{}", version.name);
    let variant = |version: &VersionSection| version.name.to_upper_camel_case();
    let reflect = format!("{RT}::reflect");
    let mut w = Writer::default();
    w.line("#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]");
    w.open("pub enum Version {");
    for version in versions {
        w.line(format!("{},", variant(version)));
    }
    w.close("}");

    let each = |w: &mut Writer, signature: &str, body: &dyn Fn(&VersionSection) -> String| {
        w.open(format!("{signature} {{"));
        if versions.is_empty() {
            match arguments(signature)[..] {
                [] => {}
                [arg] => w.line(format!("let _ = {arg};")),
                ref args => w.line(format!("let _ = ({});", args.join(", "))),
            }
            w.line("match self {}");
        } else {
            w.open("match self {");
            for version in versions {
                w.line(format!("Self::{} => {},", variant(version), body(version)));
            }
            w.close("}");
        }
        w.close("}");
    };

    w.open("impl Version {");
    let all: Vec<String> = versions
        .iter()
        .map(|v| format!("Self::{}", variant(v)))
        .collect();
    w.line(format!(
        "pub const ALL: &'static [Version] = &[{}];",
        all.join(", ")
    ));
    each(&mut w, "pub const fn name(self) -> &'static str", &|v| {
        format!("{}::NAME", crate_of(v))
    });
    each(&mut w, "pub const fn origin(self) -> u16", &|v| {
        format!("{}::ORIGIN", crate_of(v))
    });
    w.open("pub fn from_name(name: &str) -> ::core::option::Option<Version> {");
    if versions.is_empty() {
        w.line("let _ = name;");
        w.line("::core::option::Option::None");
        w.close("}");
    } else {
        w.open("match name {");
        for version in versions {
            w.line(format!(
                "{} => ::core::option::Option::Some(Self::{}),",
                literal(&version.name),
                variant(version)
            ));
        }
        w.line("_ => ::core::option::Option::None,");
        w.close("}");
        w.close("}");
    }
    w.line("/// `OSRELWin7.2.0`: the first `major.minor` after the leading letters, matched to `client`.");
    w.open("pub fn from_client_version(client_version: &str) -> ::core::option::Option<Version> {");
    if versions.is_empty() {
        w.line("let _ = client_version;");
        w.line("::core::option::Option::None");
        w.close("}");
    } else {
        w.line("let rest = client_version.trim_start_matches(|c: char| c.is_ascii_alphabetic());");
        w.line("let (major, rest) = rest.split_once('.')?;");
        w.line("let minor = rest.find(|c: char| !c.is_ascii_digit()).map_or(rest, |end| &rest[..end]);");
        w.open("match (major, minor) {");
        for version in versions {
            let (major, minor) = version
                .client
                .split_once('.')
                .expect("manifest checked major.minor");
            w.line(format!(
                "({}, {}) => ::core::option::Option::Some(Self::{}),",
                literal(major),
                literal(minor),
                variant(version)
            ));
        }
        w.line("_ => ::core::option::Option::None,");
        w.close("}");
        w.close("}");
    }
    each(
        &mut w,
        &format!("fn first_packets(self) -> &'static [{RT}::CmdId]"),
        &|v| format!("{}::FIRST_PACKETS", crate_of(v)),
    );
    w.open(format!(
        "pub fn first_packet_candidates(cmd_id: {RT}::CmdId) -> &'static [Version] {{"
    ));
    w.line(format!(
        "static TABLE: ::std::sync::OnceLock<::std::vec::Vec<({RT}::CmdId, ::std::vec::Vec<Version>)>> = ::std::sync::OnceLock::new();"
    ));
    w.open("let table = TABLE.get_or_init(|| {");
    w.line(format!("let mut table: ::std::vec::Vec<({RT}::CmdId, ::std::vec::Vec<Version>)> = ::std::vec::Vec::new();"));
    w.open("for &version in Self::ALL {");
    w.open("for &first in version.first_packets() {");
    w.open("match table.binary_search_by_key(&first, |entry| entry.0) {");
    w.line("Ok(index) => table[index].1.push(version),");
    w.line("Err(index) => table.insert(index, (first, ::std::vec![version])),");
    w.close("}");
    w.close("}");
    w.close("}");
    w.line("table");
    w.close("});");
    w.line(
        "table.binary_search_by_key(&cmd_id, |entry| entry.0).map_or(&[], |index| &table[index].1)",
    );
    w.close("}");
    each(
        &mut w,
        &format!(
            "pub fn kind(self, cmd_id: {RT}::CmdId) -> ::core::option::Option<{base}::MessageKind>"
        ),
        &|v| format!("{}::kind(cmd_id)", crate_of(v)),
    );
    each(
        &mut w,
        &format!(
            "pub fn cmd_id(self, kind: {base}::MessageKind) -> ::core::option::Option<{RT}::CmdId>"
        ),
        &|v| format!("{}::cmd_id(kind)", crate_of(v)),
    );
    each(
        &mut w,
        &format!(
            "pub fn decode(self, cmd_id: {RT}::CmdId, body: &[u8]) -> ::core::result::Result<{base}::Packet, {base}::ProtoError>"
        ),
        &|v| format!("{}::decode(cmd_id, body)", crate_of(v)),
    );
    each(
        &mut w,
        &format!(
            "pub fn encode(self, packet: &{base}::Packet, out: &mut ::std::vec::Vec<u8>) -> ::core::result::Result<{RT}::CmdId, {base}::ProtoError>"
        ),
        &|v| format!("{}::encode(packet, out)", crate_of(v)),
    );
    each(
        &mut w,
        &format!(
            "pub fn encode_standalone(self, message: {base}::StandaloneRef<'_>, out: &mut ::std::vec::Vec<u8>) -> ::core::result::Result<(), {base}::ProtoError>"
        ),
        &|v| format!("{}::encode_standalone(message, out)", crate_of(v)),
    );
    each(
        &mut w,
        &format!("pub fn encode_drops(self) -> {base}::EncodeDrops"),
        &|v| format!("{}::encode_drops()", crate_of(v)),
    );
    each(
        &mut w,
        &format!(
            "pub fn remap(self, entries: &[{reflect}::FieldRemap<'_>]) -> ::core::result::Result<(), {reflect}::RemapError>"
        ),
        &|v| format!("{}::remap(entries)", crate_of(v)),
    );
    each(&mut w, "pub fn clear_remaps(self)", &|v| {
        format!("{}::clear_remaps()", crate_of(v))
    });
    let runtime = "::open_shen_protobuf_compiler::runtime";
    w.line("/// Loads and installs `dir`'s `.proto` files for this version; refused whole on any error.");
    w.line("#[cfg(feature = \"runtime-schema\")]");
    each(
        &mut w,
        &format!(
            "pub fn load_schema(self, dir: &::std::path::Path) -> ::core::result::Result<{runtime}::LoadReport, {runtime}::LoadError>"
        ),
        &|v| {
            let first: Vec<String> = v.first_packets.iter().map(|name| literal(name)).collect();
            format!(
                "{runtime}::load_version_schema(&{base}::DESCRIPTORS, {base}::SHARED_FILES, &{runtime}::CompiledVersion {{ name: {0}::NAME, set: &{0}::DESCRIPTORS, first_packets: &[{1}] }}, dir).map(|outcome| {{ {0}::install_schema(outcome.schema); outcome.report }})",
                crate_of(v),
                first.join(", ")
            )
        },
    );
    w.close("}");
    w.finish()
}

/// Parameter names after `self` in a generated signature.
fn arguments(signature: &str) -> Vec<&str> {
    let Some(start) = signature.find("(self") else {
        return Vec::new();
    };
    let params = &signature[start + "(self".len()..];
    let mut names = Vec::new();
    let mut depth = 0;
    let mut segment_start = 0;
    for (index, c) in params.char_indices() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' if depth > 0 => depth -= 1,
            ')' => {
                names.push(&params[segment_start..index]);
                break;
            }
            ',' if depth == 0 => {
                names.push(&params[segment_start..index]);
                segment_start = index + 1;
            }
            _ => {}
        }
    }
    names
        .into_iter()
        .filter_map(|param| param.split(':').next())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facade_without_versions_discards_a_lone_argument_without_parentheses() {
        let text = emit_facade("p", &[]);
        assert!(text.contains("let _ = cmd_id;"), "{text}");
        assert!(text.contains("let _ = (cmd_id, body);"), "{text}");
        assert!(!text.contains("let _ = (cmd_id);"), "{text}");
    }
}
