use open_shen_protobuf::entity_id::NEUTRAL_SHIFT;

use crate::correlate::Numbering;
use crate::emit::codec::Codec;
use crate::emit::dynamic::emit_descriptor_set;
use crate::emit::packet::{commands, standalones, variant};
use crate::emit::{Paths, RT, Writer, literal};
use crate::ir::{MessageId, Schema};
use crate::manifest::VersionSection;

/// One version crate's codecs, cmd id tables, descriptors and entry points.
pub(crate) fn emit_version(
    schema: &Schema,
    numbering: &Numbering,
    version: &VersionSection,
    base_crate: &str,
) -> String {
    let paths = Paths {
        types: format!("::{base_crate}::game"),
        base_codec: format!("::{base_crate}::__codec"),
        descriptors: "crate::DESCRIPTORS".to_owned(),
    };

    let base = format!("::{base_crate}");
    let shift = version.entity_id_shift;
    let mut w = Writer::default();
    w.line(format!(
        "pub const NAME: &str = {};",
        literal(&version.name)
    ));
    w.line(format!(
        "pub const CLIENT: &str = {};",
        literal(&version.client)
    ));
    w.line(format!("pub const ORIGIN: u16 = {};", version.origin()));
    w.line(format!("pub const ENTITY_ID_SHIFT: u32 = {shift};"));
    w.line(format!(
        "pub const ENTITY_INDEX_BITS: u32 = {};",
        version.entity_index_bits
    ));
    w.line(format!(
        "pub const CLIENT_ENTITY_MARK: u32 = {:#x};",
        version.client_entity_mark
    ));
    let first: Vec<String> = version
        .first_packets
        .iter()
        .filter_map(|name| schema.by_name.get(&format!("{}.{name}", schema.package)))
        .filter_map(|id| {
            let cmd_id = numbering.cmd_ids.get(id)?;
            let kind = variant(schema, *id);

            Some(format!(
                "({base}::MessageKind::{kind}, {RT}::CmdId({cmd_id}))"
            ))
        })
        .collect();

    w.line(format!(
        "pub const FIRST_PACKETS: &[({base}::MessageKind, {RT}::CmdId)] = &[{}];",
        first.join(", ")
    ));
    w.line("static ENTITY_DROPS: ::core::sync::atomic::AtomicU64 = ::core::sync::atomic::AtomicU64::new(0);");
    w.line("static RAW_DROPS: ::core::sync::atomic::AtomicU64 = ::core::sync::atomic::AtomicU64::new(0);");

    let codec = Codec {
        schema,
        paths: &paths,
        numbering: Some(numbering),
        shift: (shift != NEUTRAL_SHIFT).then_some(shift),
        version: true,
    };

    emit_tables(&mut w, schema, numbering, &base);
    emit_entry_points(&mut w, &codec, numbering, &base);
    emit_remap(&mut w, schema, numbering, &base);

    w.line("// `__` joins the path segments of a nested type in codec names.");
    w.line("#[allow(non_snake_case)]");
    w.line("#[doc(hidden)]");
    w.open("pub mod __codec {");
    codec.emit_all(&mut w);
    w.close("}");

    w.finish()
}

fn emit_tables(w: &mut Writer, schema: &Schema, numbering: &Numbering, base: &str) {
    let commands = commands(schema);
    w.open(format!(
        "fn compiled_kind(cmd_id: {RT}::CmdId) -> ::core::option::Option<{base}::MessageKind> {{"
    ));
    w.open("match cmd_id.0 {");
    for id in &commands {
        if let Some(cmd_id) = numbering.cmd_ids.get(id) {
            w.line(format!(
                "{cmd_id} => ::core::option::Option::Some({base}::MessageKind::{}),",
                variant(schema, *id)
            ));
        }
    }

    w.line("_ => ::core::option::Option::None,");
    w.close("}");
    w.close("}");

    w.open(format!(
        "fn compiled_cmd_id(kind: {base}::MessageKind) -> ::core::option::Option<{RT}::CmdId> {{"
    ));
    if commands.is_empty() {
        w.line("match kind {}");
    } else {
        w.open("match kind {");
        for id in &commands {
            if let Some(cmd_id) = numbering.cmd_ids.get(id) {
                w.line(format!(
                    "{base}::MessageKind::{} => ::core::option::Option::Some({RT}::CmdId({cmd_id})),",
                    variant(schema, *id)
                ));
            }
        }

        if numbering.cmd_ids.len() < commands.len() {
            w.line("_ => ::core::option::Option::None,");
        }

        w.close("}");
    }

    w.close("}");
}

fn init(codec: &Codec<'_>, id: MessageId) -> String {
    if codec.has_fresh(id) {
        format!("__codec::{}()", codec.fn_name("fresh", id))
    } else {
        format!(
            "<{} as ::core::default::Default>::default()",
            codec.paths.message(codec.schema, id)
        )
    }
}

fn emit_entry_points(w: &mut Writer, codec: &Codec<'_>, numbering: &Numbering, base: &str) {
    let schema = codec.schema;
    let commands = commands(schema);
    w.open(format!(
        "fn compiled_decode(cmd_id: {RT}::CmdId, body: &[u8]) -> ::core::result::Result<{base}::Packet, {base}::ProtoError> {{"
    ));
    w.open("match cmd_id.0 {");
    for id in &commands {
        let Some(cmd_id) = numbering.cmd_ids.get(id) else {
            continue;
        };

        let name = variant(schema, *id);
        let suffix = crate::names::codec_suffix(&schema.message(*id).rust_path);
        w.open(format!("{cmd_id} => {{"));
        w.line(format!("let mut m = {};", init(codec, *id)));
        // No `map_err` closure: one per arm costs a body and an instance per command.
        w.open(format!(
            "match __codec::merge_{suffix}(&mut m, &mut {RT}::Reader::new(body)) {{"
        ));
        w.line(format!(
            "Ok(()) => Ok({base}::Packet::{name}(::std::boxed::Box::new(m))),"
        ));
        w.line(format!(
            "Err(source) => Err({base}::ProtoError::Decode {{ kind: {base}::MessageKind::{name}, source }}),"
        ));
        w.close("}");
        w.close("}");
    }

    w.line(format!(
        "_ => Err({base}::ProtoError::UnknownCmdId {{ version: NAME, cmd_id }}),"
    ));
    w.close("}");
    w.close("}");

    let encoded: Vec<_> = commands
        .iter()
        .filter_map(|id| numbering.cmd_ids.get(id).map(|cmd_id| (*id, *cmd_id)))
        .collect();
    let out = if encoded.is_empty() { "_out" } else { "out" };
    w.open(format!(
        "fn compiled_encode(packet: &{base}::Packet, {out}: &mut ::std::vec::Vec<u8>) -> ::core::result::Result<{RT}::CmdId, {base}::ProtoError> {{"
    ));
    if commands.is_empty() {
        w.line("match *packet {}");
    } else {
        w.open("match packet {");
        for (id, cmd_id) in &encoded {
            let suffix = crate::names::codec_suffix(&schema.message(*id).rust_path);
            w.open(format!("{base}::Packet::{}(m) => {{", variant(schema, *id)));
            w.line(format!("out.reserve(__codec::len_{suffix}(m));"));
            w.line(format!("__codec::encode_{suffix}(m, out);"));
            w.line(format!("Ok({RT}::CmdId({cmd_id}))"));
            w.close("}");
        }

        if encoded.len() < commands.len() {
            w.line(format!(
                "other => Err({base}::ProtoError::NotInVersion {{ version: NAME, message: other.kind().name() }}),"
            ));
        }

        w.close("}");
    }

    w.close("}");

    let standalones = standalones(schema);
    let paired: Vec<bool> = standalones
        .iter()
        .map(|id| numbering.messages.contains_key(id))
        .collect();
    let out = if paired.contains(&true) {
        "out"
    } else {
        "_out"
    };

    w.open(format!(
        "pub fn encode_standalone(message: {base}::StandaloneRef<'_>, {out}: &mut ::std::vec::Vec<u8>) -> ::core::result::Result<(), {base}::ProtoError> {{"
    ));
    w.open("match message {");
    for (id, paired) in standalones.iter().zip(paired) {
        let name = variant(schema, *id);
        if paired {
            let suffix = crate::names::codec_suffix(&schema.message(*id).rust_path);
            w.open(format!("{base}::StandaloneRef::{name}(m) => {{"));
            w.line(format!("__codec::encode_{suffix}(m, out);"));
            w.line("Ok(())");
            w.close("}");
        } else {
            w.line(format!(
                "{base}::StandaloneRef::{name}(_) => Err({base}::ProtoError::NotInVersion {{ version: NAME, message: {} }}),",
                literal(name)
            ));
        }
    }

    if standalones.is_empty() {
        w.line(format!(
            "{base}::StandaloneRef::__Never(never, _) => match never {{}},"
        ));
    }

    w.close("}");
    w.close("}");

    w.line("/// Totals since start; relaxed atomics bumped by the encoders.");
    w.open(format!("pub fn encode_drops() -> {base}::EncodeDrops {{"));
    w.open(format!("{base}::EncodeDrops {{"));
    w.line("raw_entries: RAW_DROPS.load(::core::sync::atomic::Ordering::Relaxed),");
    w.line("entity_ids: ENTITY_DROPS.load(::core::sync::atomic::Ordering::Relaxed),");
    w.close("}");
    w.close("}");
}

fn emit_remap(w: &mut Writer, schema: &Schema, numbering: &Numbering, base: &str) {
    let reflect = format!("{RT}::reflect");
    emit_descriptor_set(w, schema, "DESCRIPTORS", Some(numbering));
    let count = schema.messages.len();
    w.line(format!(
        "static GATES: [::core::sync::atomic::AtomicBool; {count}] = [const {{ ::core::sync::atomic::AtomicBool::new(false) }}; {count}];"
    ));
    w.line(format!(
        "static REMAP: {reflect}::RemapState = {reflect}::RemapState::new(&GATES);"
    ));
    w.line("#[doc(hidden)]");
    w.open(format!(
        "pub fn remapped(message: u32) -> ::core::option::Option<::std::sync::Arc<{reflect}::LoadedSchema>> {{"
    ));
    w.open("if REMAP.is_remapped(message) {");
    w.line("REMAP.current()");
    w.reopen("} else {");
    w.line("::core::option::Option::None");
    w.close("}");
    w.close("}");
    w.line("#[doc(hidden)]");
    w.open(format!(
        "pub fn numbering(set: &{reflect}::DescriptorSet) -> {reflect}::Numbering<'_> {{"
    ));
    w.line(format!(
        "{reflect}::Numbering {{ set, entity_id_shift: ::core::option::Option::Some(ENTITY_ID_SHIFT), origin: ORIGIN }}"
    ));
    w.close("}");
    for line in REMAP_GATES.lines() {
        w.line(line.replace("RT::", &format!("{RT}::")));
    }

    w.line(
        "/// Overrides field numbers on top of the current numbering; refused whole on any error.",
    );
    w.open(format!(
        "pub fn remap(entries: &[{reflect}::FieldRemap<'_>]) -> ::core::result::Result<(), {reflect}::RemapError> {{"
    ));
    for line in REMAP_BODY.lines() {
        w.line(line.replace("REFLECT", &reflect));
    }

    w.close("}");
    w.line("/// Drops every remap and an installed schema.");
    w.open("pub fn clear_remaps() {");
    w.line("REMAP.clear();");
    w.close("}");

    for line in LOADED.lines() {
        w.line(
            line.replace("RT::", &format!("{RT}::"))
                .replace("BASE::", &format!("{base}::")),
        );
    }
}

/// Remapped path of every `len_`, `encode_` and `merge_`, emitted once per crate.
const REMAP_GATES: &str = r#"fn remap_len<M: RT::Message>(message: u32, m: &M) -> ::core::option::Option<usize> {
    let schema = remapped(message)?;
    ::core::option::Option::Some(RT::reflect::encoded_len_dynamic(&numbering(&schema.set), message, &m.to_dynamic()))
}
fn remap_encode<M: RT::Message>(message: u32, m: &M, out: &mut ::std::vec::Vec<u8>) -> bool {
    let ::core::option::Option::Some(schema) = remapped(message) else {
        return false;
    };
    let drops = RT::reflect::encode_dynamic(&numbering(&schema.set), message, &m.to_dynamic(), out);
    ENTITY_DROPS.fetch_add(drops.entity_ids, ::core::sync::atomic::Ordering::Relaxed);
    RAW_DROPS.fetch_add(drops.raw_entries, ::core::sync::atomic::Ordering::Relaxed);
    true
}
fn remap_merge<M: RT::Message>(message: u32, m: &mut M, r: &mut RT::Reader<'_>) -> ::core::option::Option<::core::result::Result<(), RT::DecodeError>> {
    let schema = remapped(message)?;
    let mut dynamic = m.to_dynamic();
    if let ::core::result::Result::Err(error) = RT::reflect::merge_dynamic(&numbering(&schema.set), message, &mut dynamic, r) {
        return ::core::option::Option::Some(::core::result::Result::Err(error));
    }
    *m = M::from_dynamic(dynamic);
    ::core::option::Option::Some(::core::result::Result::Ok(()))
}"#;

const REMAP_BODY: &str = r#"let current = REMAP.current();
let mut set = match &current {
    ::core::option::Option::Some(schema) => schema.set.clone(),
    ::core::option::Option::None => DESCRIPTORS.clone(),
};
let cmd_ids = current.map(|schema| schema.cmd_ids.clone()).unwrap_or_default();
let mut changed: ::std::vec::Vec<u32> = ::std::vec::Vec::new();
for entry in entries {
    let messages = set.messages.to_mut();
    let ::core::option::Option::Some(index) = messages.iter().position(|m| m.name == entry.message) else {
        return Err(REFLECT::RemapError::UnknownMessage(entry.message.to_owned()));
    };
    let path = ::std::format!("{}.{}", entry.message, entry.field);
    let fields = messages[index].fields.to_mut();
    let ::core::option::Option::Some(field) = fields.iter_mut().find(|f| f.name == entry.field) else {
        return Err(REFLECT::RemapError::UnknownField(path));
    };
    if field.number == 0 {
        return Err(REFLECT::RemapError::FieldAbsent(path));
    }
    field.number = entry.number;
    let index = index as u32;
    if !changed.contains(&index) {
        changed.push(index);
    }
}
for &index in &changed {
    let message = &set.messages[index as usize];
    for (position, field) in message.fields.iter().enumerate() {
        let taken = message.fields[..position].iter().any(|other| other.number == field.number);
        if field.number != 0 && taken {
            return Err(REFLECT::RemapError::DuplicateNumber { message: message.name.to_string(), number: field.number });
        }
    }
}
REMAP.publish(::std::sync::Arc::new(REFLECT::LoadedSchema { set, cmd_ids }), &changed);
Ok(())"#;

/// Entry points over a loaded schema's cmd ids.
///
/// Compiled pairs it left alone still answer.
const LOADED: &str = r#"/// Publishes a runtime-loaded schema; messages it numbers differently take the reflective path.
pub fn install_schema(schema: RT::reflect::LoadedSchema) {
    let mut changed: ::std::vec::Vec<u32> = ::std::vec::Vec::new();
    for (index, message) in DESCRIPTORS.messages.iter().enumerate() {
        if schema.set.messages.get(index) != ::core::option::Option::Some(message) {
            changed.push(index as u32);
        }
    }
    REMAP.publish(::std::sync::Arc::new(schema), &changed);
}
// Linear scans: a loaded schema is an operator's stopgap, not the steady state.
fn loaded_index(schema: &RT::reflect::LoadedSchema, cmd_id: RT::CmdId) -> ::core::option::Option<u32> {
    schema.cmd_ids.iter().find(|entry| entry.1 == cmd_id.0).map(|entry| entry.0)
}
fn loaded_kind(schema: &RT::reflect::LoadedSchema, index: u32) -> ::core::option::Option<BASE::MessageKind> {
    schema.set.messages.get(index as usize)?.command.and_then(BASE::MessageKind::from_u16)
}
fn loaded_entry(schema: &RT::reflect::LoadedSchema, kind: BASE::MessageKind) -> ::core::option::Option<(u32, u16)> {
    schema.cmd_ids.iter().copied().find(|entry| loaded_kind(schema, entry.0) == ::core::option::Option::Some(kind))
}
fn base_numbering() -> RT::reflect::Numbering<'static> {
    RT::reflect::Numbering { set: &BASE::DESCRIPTORS, entity_id_shift: ::core::option::Option::None, origin: 0 }
}
pub fn kind(cmd_id: RT::CmdId) -> ::core::option::Option<BASE::MessageKind> {
    let ::core::option::Option::Some(schema) = REMAP.current() else {
        return compiled_kind(cmd_id);
    };
    if let ::core::option::Option::Some(index) = loaded_index(&schema, cmd_id) {
        return loaded_kind(&schema, index);
    }
    // A kind the loaded table gives another id no longer answers on its compiled one.
    compiled_kind(cmd_id).filter(|&kind| loaded_entry(&schema, kind).is_none())
}
pub fn cmd_id(kind: BASE::MessageKind) -> ::core::option::Option<RT::CmdId> {
    let ::core::option::Option::Some(schema) = REMAP.current() else {
        return compiled_cmd_id(kind);
    };
    if let ::core::option::Option::Some((_, cmd_id)) = loaded_entry(&schema, kind) {
        return ::core::option::Option::Some(RT::CmdId(cmd_id));
    }
    // A compiled id the loaded table gives another kind is that kind's now.
    compiled_cmd_id(kind).filter(|&cmd_id| loaded_index(&schema, cmd_id).is_none())
}
pub fn decode(cmd_id: RT::CmdId, body: &[u8]) -> ::core::result::Result<BASE::Packet, BASE::ProtoError> {
    let ::core::option::Option::Some(schema) = REMAP.current() else {
        return compiled_decode(cmd_id, body);
    };
    let ::core::option::Option::Some(index) = loaded_index(&schema, cmd_id) else {
        if kind(cmd_id).is_none() {
            return ::core::result::Result::Err(BASE::ProtoError::UnknownCmdId { version: NAME, cmd_id });
        }
        return compiled_decode(cmd_id, body);
    };
    let ::core::option::Option::Some(kind) = loaded_kind(&schema, index) else {
        return ::core::result::Result::Err(BASE::ProtoError::UnknownCmdId { version: NAME, cmd_id });
    };
    if let ::core::option::Option::Some(compiled) = compiled_cmd_id(kind) {
        return compiled_decode(compiled, body);
    }
    // No compiled codec: read the loaded numbering, then re-read its base encoding.
    let mut dynamic = RT::reflect::DynamicMessage::default();
    let mut reader = RT::Reader::new(body);
    if let ::core::result::Result::Err(source) = RT::reflect::merge_dynamic(&numbering(&schema.set), index, &mut dynamic, &mut reader) {
        return ::core::result::Result::Err(BASE::ProtoError::Decode { kind, source });
    }
    let mut base_body = ::std::vec::Vec::new();
    RT::reflect::encode_dynamic(&base_numbering(), index, &dynamic, &mut base_body);
    BASE::Packet::decode_base(kind, &base_body).map_err(|source| BASE::ProtoError::Decode { kind, source })
}
pub fn encode(packet: &BASE::Packet, out: &mut ::std::vec::Vec<u8>) -> ::core::result::Result<RT::CmdId, BASE::ProtoError> {
    let ::core::option::Option::Some(schema) = REMAP.current() else {
        return compiled_encode(packet, out);
    };
    let ::core::option::Option::Some((index, cmd_id)) = loaded_entry(&schema, packet.kind()) else {
        if cmd_id(packet.kind()).is_none() {
            return ::core::result::Result::Err(BASE::ProtoError::NotInVersion { version: NAME, message: packet.kind().name() });
        }
        return compiled_encode(packet, out);
    };
    if compiled_cmd_id(packet.kind()).is_some() {
        compiled_encode(packet, out)?;
        return ::core::result::Result::Ok(RT::CmdId(cmd_id));
    }
    let mut base_body = ::std::vec::Vec::new();
    packet.encode_base(&mut base_body);
    let mut dynamic = RT::reflect::DynamicMessage::default();
    RT::reflect::merge_dynamic(&base_numbering(), index, &mut dynamic, &mut RT::Reader::new(&base_body)).expect("the base codec reads its own encoding");
    let drops = RT::reflect::encode_dynamic(&numbering(&schema.set), index, &dynamic, out);
    ENTITY_DROPS.fetch_add(drops.entity_ids, ::core::sync::atomic::Ordering::Relaxed);
    RAW_DROPS.fetch_add(drops.raw_entries, ::core::sync::atomic::Ordering::Relaxed);
    ::core::result::Result::Ok(RT::CmdId(cmd_id))
}"#;
