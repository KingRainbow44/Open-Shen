use crate::emit::dynamic::{from_dynamic_lines, to_dynamic_lines};
use crate::emit::{Paths, RT, Writer, literal, scalar_type};
use crate::ir::{EnumId, FieldIr, FieldType, Label, MessageId, Role, Schema};
use crate::names::{codec_suffix, snake_ident};

/// Structs, enums, oneof enums and `Message` impls for every non-common type.
pub(crate) fn emit_types(w: &mut Writer, schema: &Schema, paths: &Paths) {
    emit_scope(w, schema, paths, None);
}

fn emit_scope(w: &mut Writer, schema: &Schema, paths: &Paths, parent: Option<MessageId>) {
    for (index, enumeration) in schema.enums.iter().enumerate() {
        if enumeration.parent == parent && enumeration.role != Role::Common {
            emit_enum(w, schema, EnumId(index));
        }
    }
    for id in schema.ids() {
        let message = schema.message(id);
        if message.parent != parent || message.role == Role::Common {
            continue;
        }
        emit_struct(w, schema, paths, id);
        if message.has_module {
            w.open(format!("pub mod {} {{", snake_ident(&message.proto_name)));
            for (index, oneof) in message.oneofs.iter().enumerate() {
                emit_oneof(w, schema, paths, id, index, &oneof.rust_name);
            }
            emit_scope(w, schema, paths, Some(id));
            w.close("}");
        }
    }
}

pub(crate) fn leaf_type(schema: &Schema, paths: &Paths, ty: &FieldType) -> String {
    match ty {
        FieldType::Scalar(scalar) => scalar_type(*scalar).to_owned(),
        FieldType::Enum(id) => paths.enumeration(schema, *id),
        FieldType::Message(id) => paths.message(schema, *id),
        FieldType::Map { value, .. } => leaf_type(schema, paths, value),
    }
}

fn boxed(field: &FieldIr, inner: String) -> String {
    if field.boxed {
        format!("::std::boxed::Box<{inner}>")
    } else {
        inner
    }
}

fn field_type(schema: &Schema, paths: &Paths, field: &FieldIr) -> String {
    let leaf = leaf_type(schema, paths, &field.ty);
    match (&field.ty, field.label) {
        (FieldType::Map { key, .. }, _) => {
            format!(
                "::std::collections::BTreeMap<{}, {leaf}>",
                scalar_type(*key)
            )
        }
        (_, Label::Repeated) => format!("::std::vec::Vec<{leaf}>"),
        (FieldType::Message(_), _) | (_, Label::Optional) => {
            format!("::core::option::Option<{}>", boxed(field, leaf))
        }
        (_, Label::Implicit) => leaf,
    }
}

fn emit_struct(w: &mut Writer, schema: &Schema, paths: &Paths, id: MessageId) {
    let message = schema.message(id);
    let name = message
        .rust_path
        .last()
        .expect("rust paths are never empty");
    w.line("#[derive(Clone, Debug, Default, PartialEq)]");
    w.open(format!("pub struct {name} {{"));
    let mut written_oneofs = Vec::new();
    for field in &message.fields {
        match field.oneof {
            Some(oneof) if written_oneofs.contains(&oneof) => {}
            Some(oneof) => {
                written_oneofs.push(oneof);
                let oneof = &message.oneofs[oneof];
                w.line(format!(
                    "pub {}: ::core::option::Option<{}::{}>,",
                    snake_ident(&oneof.proto_name),
                    paths.module(schema, id),
                    oneof.rust_name
                ));
            }
            None => w.line(format!(
                "pub {}: {},",
                field.rust_name,
                field_type(schema, paths, field)
            )),
        }
    }
    w.line(format!("pub unknown_fields: {RT}::UnknownFields,"));
    w.close("}");

    let suffix = codec_suffix(&message.rust_path);
    let codec = &paths.base_codec;
    w.open(format!("impl {RT}::Message for {name} {{"));
    w.open("fn encode(&self, out: &mut ::std::vec::Vec<u8>) {");
    w.line(format!("{codec}::encode_{suffix}(self, out);"));
    w.close("}");
    w.open("fn encoded_len(&self) -> usize {");
    w.line(format!("{codec}::len_{suffix}(self)"));
    w.close("}");
    w.open(format!(
        "fn merge(&mut self, reader: &mut {RT}::Reader<'_>) -> ::core::result::Result<(), {RT}::DecodeError> {{"
    ));
    w.line(format!("{codec}::merge_{suffix}(self, reader)"));
    w.close("}");
    w.open(format!(
        "fn descriptor() -> (&'static {RT}::reflect::DescriptorSet, u32) {{"
    ));
    w.line(format!("(&{}, {})", paths.descriptors, id.0));
    w.close("}");
    w.open(format!(
        "fn to_dynamic(&self) -> {RT}::reflect::DynamicMessage {{"
    ));
    for line in to_dynamic_lines(schema, paths, id) {
        w.line(line);
    }
    w.close("}");
    w.open(format!(
        "fn from_dynamic(dynamic: {RT}::reflect::DynamicMessage) -> Self {{"
    ));
    for line in from_dynamic_lines(schema, paths, id) {
        w.line(line);
    }
    w.close("}");
    w.close("}");
}

fn emit_oneof(
    w: &mut Writer,
    schema: &Schema,
    paths: &Paths,
    id: MessageId,
    index: usize,
    name: &str,
) {
    w.line("// Members are inline and named after their fields, as the schema has them.");
    w.line("#[allow(clippy::large_enum_variant, clippy::enum_variant_names)]");
    w.line("#[derive(Clone, Debug, PartialEq)]");
    w.open(format!("pub enum {name} {{"));
    for field in &schema.message(id).fields {
        if field.oneof == Some(index) {
            w.line(format!(
                "{}({}),",
                heck::ToUpperCamelCase::to_upper_camel_case(field.proto_name.as_str()),
                boxed(field, leaf_type(schema, paths, &field.ty))
            ));
        }
    }
    w.close("}");
}

fn emit_enum(w: &mut Writer, schema: &Schema, id: EnumId) {
    let enumeration = schema.enumeration(id);
    let name = enumeration
        .rust_path
        .last()
        .expect("rust paths are never empty");
    w.line("#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]");
    w.line(format!("pub struct {name}(pub i32);"));
    w.open(format!("impl {name} {{"));
    for value in &enumeration.values {
        w.line(format!(
            "pub const {}: Self = Self({});",
            value.rust_name, value.number
        ));
    }
    w.open("pub const fn name(self) -> ::core::option::Option<&'static str> {");
    w.open("match self.0 {");
    let mut seen = Vec::new();
    for value in &enumeration.values {
        if seen.contains(&value.number) {
            continue;
        }
        seen.push(value.number);
        w.line(format!(
            "{} => ::core::option::Option::Some({}),",
            value.number,
            literal(value.rust_name.trim_start_matches("r#"))
        ));
    }
    w.line("_ => ::core::option::Option::None,");
    w.close("}");
    w.close("}");
    w.close("}");
    w.open(format!("impl ::core::fmt::Debug for {name} {{"));
    w.open("fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {");
    w.open("match self.name() {");
    w.line("::core::option::Option::Some(name) => f.write_str(name),");
    w.line("::core::option::Option::None => ::core::write!(f, \"{}\", self.0),");
    w.close("}");
    w.close("}");
    w.close("}");
}
