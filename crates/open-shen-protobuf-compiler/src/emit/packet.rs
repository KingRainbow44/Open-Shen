use crate::emit::{Paths, RT, Writer, literal};
use crate::ir::{MessageId, Schema};
use crate::manifest::ClientCode;
use crate::names::codec_suffix;

/// Base commands sorted by name, as `MessageKind` lists them.
pub(crate) fn commands(schema: &Schema) -> Vec<MessageId> {
    let mut ids: Vec<MessageId> = schema
        .ids()
        .filter(|id| schema.message(*id).command_id.is_some())
        .collect();
    ids.sort_by(|a, b| variant(schema, *a).cmp(variant(schema, *b)));

    ids
}

pub(crate) fn standalones(schema: &Schema) -> Vec<MessageId> {
    let mut ids: Vec<MessageId> = schema
        .ids()
        .filter(|id| schema.message(*id).standalone)
        .collect();
    ids.sort_by(|a, b| variant(schema, *a).cmp(variant(schema, *b)));

    ids
}

pub(crate) fn variant(schema: &Schema, id: MessageId) -> &str {
    schema
        .message(id)
        .rust_path
        .last()
        .expect("rust paths are never empty")
        .trim_start_matches("r#")
}

const VARIANT_ALLOWS: &str = "// Variants are proto message names, kept as spelled so Rust and proto grep the same.\n\
    #[allow(clippy::upper_case_acronyms, clippy::enum_variant_names, non_camel_case_types)]";

pub(crate) fn emit_message_kind(w: &mut Writer, schema: &Schema) {
    let commands = commands(schema);
    for line in VARIANT_ALLOWS.lines() {
        w.line(line);
    }

    w.line("#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]");
    if !commands.is_empty() {
        w.line("#[repr(u16)]");
    }

    w.open("pub enum MessageKind {");
    for id in &commands {
        let id_value = schema.message(*id).command_id.expect("commands have ids");
        w.line(format!("{} = {id_value},", variant(schema, *id)));
    }

    w.close("}");
    w.open("impl MessageKind {");
    let all: Vec<String> = commands
        .iter()
        .map(|id| format!("Self::{}", variant(schema, *id)))
        .collect();
    w.line(format!(
        "pub const ALL: &'static [MessageKind] = &[{}];",
        all.join(", ")
    ));
    w.open("pub const fn name(self) -> &'static str {");
    w.open("match self {");
    for id in &commands {
        let name = variant(schema, *id);
        w.line(format!("Self::{name} => {},", literal(name)));
    }

    w.close("}");
    w.close("}");
    w.open("pub const fn to_u16(self) -> u16 {");
    if commands.is_empty() {
        w.line("match self {}");
    } else {
        w.line("self as u16");
    }

    w.close("}");
    w.open("pub fn from_u16(value: u16) -> ::core::option::Option<MessageKind> {");
    w.open("match value {");
    for id in &commands {
        let id_value = schema.message(*id).command_id.expect("commands have ids");
        w.line(format!(
            "{id_value} => ::core::option::Option::Some(Self::{}),",
            variant(schema, *id)
        ));
    }

    w.line("_ => ::core::option::Option::None,");
    w.close("}");
    w.close("}");
    w.close("}");
}

pub(crate) fn emit_packet(w: &mut Writer, schema: &Schema, paths: &Paths) {
    let commands = commands(schema);
    let codec = &paths.base_codec;
    for line in VARIANT_ALLOWS.lines() {
        w.line(line);
    }

    w.line("#[derive(Clone, Debug, PartialEq)]");
    w.open("pub enum Packet {");
    for id in &commands {
        w.line(format!(
            "{}(::std::boxed::Box<{}>),",
            variant(schema, *id),
            paths.message(schema, *id)
        ));
    }

    w.close("}");

    let match_inner = |w: &mut Writer, body: &dyn Fn(MessageId) -> String| {
        if commands.is_empty() {
            w.line("match *self {}");
            return;
        }

        w.open("match self {");
        for id in &commands {
            w.line(format!(
                "Self::{}(m) => {},",
                variant(schema, *id),
                body(*id)
            ));
        }

        w.close("}");
    };

    w.open("impl Packet {");
    w.open("pub fn kind(&self) -> MessageKind {");
    if commands.is_empty() {
        w.line("match *self {}");
    } else {
        w.open("match self {");
        for id in &commands {
            let name = variant(schema, *id);
            w.line(format!("Self::{name}(_) => MessageKind::{name},"));
        }

        w.close("}");
    }

    w.close("}");
    w.open("pub fn encode_base(&self, out: &mut ::std::vec::Vec<u8>) {");
    match_inner(w, &|id| {
        format!(
            "{codec}::encode_{}(m, out)",
            codec_suffix(&schema.message(id).rust_path)
        )
    });

    w.close("}");
    w.open(format!(
        "pub fn decode_base(kind: MessageKind, body: &[u8]) -> ::core::result::Result<Packet, {RT}::DecodeError> {{"
    ));
    if commands.is_empty() {
        w.line("let _ = body;");
        w.line("match kind {}");
    } else {
        w.line(format!("let mut reader = {RT}::Reader::new(body);"));
        w.open("match kind {");
        for id in &commands {
            let name = variant(schema, *id);
            w.open(format!("MessageKind::{name} => {{"));
            w.line(format!(
                "let mut m = <{} as ::core::default::Default>::default();",
                paths.message(schema, *id)
            ));
            w.line(format!(
                "{codec}::merge_{}(&mut m, &mut reader)?;",
                codec_suffix(&schema.message(*id).rust_path)
            ));
            w.line(format!("Ok(Self::{name}(::std::boxed::Box::new(m)))"));
            w.close("}");
        }

        w.close("}");
    }

    w.close("}");
    w.line("/// Field numbers in the inner message's top-level `unknown_fields`, wire order, deduplicated.");
    w.open("pub fn unknown_field_numbers(&self) -> ::std::vec::Vec<u32> {");
    if commands.is_empty() {
        w.line("match *self {}");
    } else {
        w.line(format!("let unknown: &{RT}::UnknownFields = match self {{"));
        for id in &commands {
            w.line(format!(
                "    Self::{}(m) => &m.unknown_fields,",
                variant(schema, *id)
            ));
        }

        w.line("};");
        w.line("let mut numbers = ::std::vec::Vec::new();");
        w.open("for field in unknown.iter() {");
        w.open("if !numbers.contains(&field.field) {");
        w.line("numbers.push(field.field);");
        w.close("}");
        w.close("}");
        w.line("numbers");
    }

    w.close("}");
    w.open("pub fn to_json(&self) -> ::std::string::String {");
    match_inner(w, &|id| {
        format!(
            "<{} as {RT}::Message>::to_json(m)",
            paths.message(schema, id)
        )
    });

    w.close("}");
    w.close("}");

    w.line(format!(
        "pub trait Command: {RT}::Message + ::core::convert::Into<Packet> + ::core::convert::TryFrom<Packet, Error = Packet> {{"
    ));
    w.line("    const KIND: MessageKind;");
    w.line("}");

    for id in &commands {
        let name = variant(schema, *id);
        let ty = paths.message(schema, *id);
        w.open(format!("impl Command for {ty} {{"));
        w.line(format!("const KIND: MessageKind = MessageKind::{name};"));
        w.close("}");
        w.open(format!("impl ::core::convert::From<{ty}> for Packet {{"));
        w.open(format!("fn from(m: {ty}) -> Self {{"));
        w.line(format!("Self::{name}(::std::boxed::Box::new(m))"));
        w.close("}");
        w.close("}");
        w.open(format!("impl ::core::convert::TryFrom<Packet> for {ty} {{"));
        w.line("type Error = Packet;");
        w.open("fn try_from(packet: Packet) -> ::core::result::Result<Self, Packet> {");
        if commands.len() == 1 {
            w.line(format!("let Packet::{name}(m) = packet;"));
            w.line("Ok(*m)");
        } else {
            w.open("match packet {");
            w.line(format!("Packet::{name}(m) => Ok(*m),"));
            w.line("other => Err(other),");
            w.close("}");
        }

        w.close("}");
        w.close("}");
    }
}

pub(crate) fn emit_standalone_ref(w: &mut Writer, schema: &Schema, paths: &Paths) {
    let standalones = standalones(schema);
    w.line("/// Every message marked `standalone`, by reference, for per-version encoding outside a packet.");
    for line in VARIANT_ALLOWS.lines() {
        w.line(line);
    }

    w.line("#[derive(Clone, Copy, Debug)]");
    w.open("pub enum StandaloneRef<'a> {");
    for id in &standalones {
        w.line(format!(
            "{}(&'a {}),",
            variant(schema, *id),
            paths.message(schema, *id)
        ));
    }

    if standalones.is_empty() {
        w.line("#[doc(hidden)]");
        w.line("__Never(::core::convert::Infallible, ::core::marker::PhantomData<&'a ()>),");
    }

    w.close("}");
}

pub(crate) struct BaseExtras<'a> {
    pub(crate) entity_max_index: u32,
    pub(crate) entity_client_mark: u32,
    /// Per manifest version name, its `client_entity_mark`.
    pub(crate) client_entity_marks: &'a [(String, u32)],
    /// Per manifest version name, its recovered client codes.
    pub(crate) client_codes: &'a [(String, Vec<ClientCode>)],
    pub(crate) schema_lock: &'a str,
}

pub(crate) fn emit_base_extras(w: &mut Writer, extras: &BaseExtras<'_>) {
    w.line("/// Largest index every manifest version can carry, below the client mark.");
    w.line(format!(
        "pub const ENTITY_MAX_INDEX: u32 = {:#x};",
        extras.entity_max_index
    ));
    w.line(
        "/// Index bits of which a client sets at least one on ids it allocates; 0 marks nothing.",
    );
    w.line(format!(
        "pub const ENTITY_CLIENT_MARK: u32 = {:#x};",
        extras.entity_client_mark
    ));
    w.line("/// One manifest version's client mark by name (\"v72\"), enabled or not; None for an unknown name.");
    w.open("pub fn client_entity_mark(version: &str) -> ::core::option::Option<u32> {");
    w.open("match version {");
    for (name, mark) in extras.client_entity_marks {
        w.line(format!(
            "{} => ::core::option::Option::Some({mark:#x}),",
            literal(name)
        ));
    }

    w.line("_ => ::core::option::Option::None,");
    w.close("}");
    w.close("}");
    w.line(format!("pub use {RT}::reflect::EncodeDrops;"));
    w.line("/// A recovered client enum code; `family` is \"activity_type\", \"activity_cond_type\", \"gacha_type\".");
    w.line("#[derive(Clone, Copy, Debug, PartialEq, Eq)]");
    w.open("pub struct ClientCode {");
    w.line("pub family: &'static str,");
    w.line("pub name: &'static str,");
    w.line("pub code: u32,");
    w.close("}");
    w.line("/// Codes of one manifest version by name (\"v72\"), enabled or not; empty for an unknown name.");
    w.open("pub fn client_codes(version: &str) -> &'static [ClientCode] {");
    w.open("match version {");
    for (name, codes) in extras.client_codes {
        if codes.is_empty() {
            continue;
        }

        let entries: Vec<String> = codes
            .iter()
            .map(|code| {
                format!(
                    "ClientCode {{ family: {}, name: {}, code: {} }}",
                    literal(&code.family),
                    literal(&code.name),
                    code.code
                )
            })
            .collect();

        w.line(format!("{} => &[{}],", literal(name), entries.join(", ")));
    }

    w.line("_ => &[],");
    w.close("}");
    w.close("}");
    w.line("/// This build's base schema lock, for the lock test.");
    w.line(format!(
        "pub const SCHEMA_LOCK: &str = {};",
        literal(extras.schema_lock)
    ));
    w.line("#[derive(Debug, ::thiserror::Error)]");
    w.open("pub enum ProtoError {");
    w.line("#[error(\"{version} has no command with cmd id {}\", cmd_id.0)]");
    w.line(format!(
        "UnknownCmdId {{ version: &'static str, cmd_id: {RT}::CmdId }},"
    ));
    w.line("#[error(\"{message} does not exist in {version}\")]");
    w.line("NotInVersion { version: &'static str, message: &'static str },");
    w.line("#[error(\"decoding {kind:?}: {source}\")]");
    w.line(format!(
        "Decode {{ kind: MessageKind, source: {RT}::DecodeError }},"
    ));
    w.close("}");
}
