use crate::emit::dynamic::{from_dynamic_lines, to_dynamic_lines};
use crate::emit::{Paths, RT, Writer, literal, scalar_type};
use crate::ir::{EnumId, FieldIr, FieldType, Label, MessageId, PayloadIr, Role, Schema};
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

            for (_, payload) in message.payload_fields() {
                emit_payload(w, schema, paths, payload);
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
    for (index, field) in message.fields.iter().enumerate() {
        if message.payload_of_selector(index).is_some() {
            continue;
        }

        if let Some(payload) = &field.payload {
            w.line(format!(
                "pub {}: {}::{},",
                field.rust_name,
                paths.module(schema, id),
                payload.rust_name
            ));
            continue;
        }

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
    w.line("// `Option::map` takes a closure, a body and an instance per field to compile.");
    w.line("#[allow(clippy::manual_map)]");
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
                crate::names::camel_ident(&field.proto_name),
                boxed(field, leaf_type(schema, paths, &field.ty))
            ));
        }
    }

    w.close("}");
}

fn emit_payload(w: &mut Writer, schema: &Schema, paths: &Paths, payload: &PayloadIr) {
    let argument = paths.enumeration(schema, payload.argument);
    let name = &payload.rust_name;
    w.line("// Variants are inline, as oneof members are.");
    w.line("#[allow(clippy::large_enum_variant)]");
    w.line("#[derive(Clone, Debug, PartialEq)]");
    w.open(format!("pub enum {name} {{"));
    w.line("/// `bytes` are in version `origin` (`v72` is 72); 0 is base, which no client reads.");
    w.line(format!(
        "Raw {{ argument: {argument}, origin: u16, bytes: ::std::vec::Vec<u8> }},"
    ));
    for variant in &payload.variants {
        let inner = paths.message(schema, variant.message);
        let inner = if variant.boxed {
            format!("::std::boxed::Box<{inner}>")
        } else {
            inner
        };
        w.line(format!("{}({inner}),", variant.rust_name));
    }

    w.close("}");
    w.open(format!("impl ::core::default::Default for {name} {{"));
    w.open("fn default() -> Self {");
    w.line("Self::Raw { argument: ::core::default::Default::default(), origin: 0, bytes: ::std::vec::Vec::new() }");
    w.close("}");
    w.close("}");
    w.open(format!("impl {name} {{"));
    w.open(format!("pub fn argument(&self) -> {argument} {{"));
    w.open("match self {");
    w.line("Self::Raw { argument, .. } => *argument,");
    for variant in &payload.variants {
        w.line(format!(
            "Self::{}(_) => {argument}({}),",
            variant.rust_name, variant.number
        ));
    }

    w.close("}");
    w.close("}");
    w.line("/// False for a non-empty `Raw` from another version.");
    w.open("pub fn deliverable_to(&self, origin: u16) -> bool {");
    w.line("!::core::matches!(self, Self::Raw { origin: from, bytes, .. } if !bytes.is_empty() && *from != origin)");
    w.close("}");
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

    let mut numbers = Vec::new();
    let mut firsts = Vec::new();
    for value in &enumeration.values {
        if !numbers.contains(&value.number) {
            numbers.push(value.number);
            firsts.push(value);
        }
    }

    // A function, as `ChatChannel` and others have a value named `ALL`.
    w.open("pub const fn all() -> &'static [Self] {");
    w.open("&[");
    for value in &firsts {
        w.line(format!("Self::{},", value.rust_name));
    }

    w.close("]");
    w.close("}");
    w.open("pub const fn name(self) -> ::core::option::Option<&'static str> {");
    w.open("match self.0 {");
    for value in &firsts {
        w.line(format!(
            "{} => ::core::option::Option::Some({}),",
            value.number,
            literal(value.rust_name.trim_start_matches("r#"))
        ));
    }

    w.line("_ => ::core::option::Option::None,");
    w.close("}");
    w.close("}");
    w.line("/// The proto name less the shared prefix if `from_name` takes it, for completion.");
    w.open("pub const fn short_name(self) -> ::core::option::Option<&'static str> {");
    w.open("match self.0 {");
    for value in &firsts {
        w.line(format!(
            "{} => ::core::option::Option::Some({}),",
            value.number,
            literal(&value.short_name)
        ));
    }

    w.line("_ => ::core::option::Option::None,");
    w.close("}");
    w.close("}");
    w.line("/// Any case, with or without the prefix every value shares; full names win.");
    w.open("pub fn from_name(name: &str) -> ::core::option::Option<Self> {");
    w.open("match name.to_ascii_uppercase().as_str() {");
    for value in &enumeration.values {
        if value.lookup_names.is_empty() {
            continue;
        }

        let names: Vec<String> = value
            .lookup_names
            .iter()
            .map(|name| literal(name))
            .collect();
        w.line(format!(
            "{} => ::core::option::Option::Some(Self::{}),",
            names.join(" | "),
            value.rust_name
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

#[cfg(test)]
mod tests {
    use crate::compile_internal;
    use crate::diag::{Diagnostics, Scope};
    use crate::test_support::files;

    /// The generated file with every line's indent dropped.
    fn emitted(body: &str) -> String {
        let source = format!("syntax = \"proto3\";\npackage open_shen.fixture;\n{body}");
        let mut diags = Diagnostics::new(Scope::Internal);
        let (_, output) =
            compile_internal(&files(&[("a.proto", &source)]), &[], &mut diags).expect("compiles");

        output.lines().map(str::trim).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn enums_list_each_number_once_and_look_up_every_name() {
        let output = emitted(
            "enum Kind { option allow_alias = true; KIND_NONE = 0; KIND_FIRE = 1; KIND_BURN = 1; \
             Kind_burn = 1; }",
        );
        let all = "pub const fn all() -> &'static [Self] {\n&[\nSelf::NONE,\nSelf::BURN,\n]\n}";
        assert!(output.contains(all), "{output}");
        let from_name = "\
            pub fn from_name(name: &str) -> ::core::option::Option<Self> {\n\
            match name.to_ascii_uppercase().as_str() {\n\
            \"KIND_NONE\" | \"NONE\" => ::core::option::Option::Some(Self::NONE),\n\
            \"KIND_BURN\" | \"BURN\" => ::core::option::Option::Some(Self::BURN),\n\
            \"KIND_FIRE\" | \"FIRE\" => ::core::option::Option::Some(Self::FIRE),\n\
            _ => ::core::option::Option::None,\n\
            }\n\
            }";
        assert!(output.contains(from_name), "{output}");
        let short_name = "\
            match self.0 {\n\
            0 => ::core::option::Option::Some(\"NONE\"),\n\
            1 => ::core::option::Option::Some(\"BURN\"),\n\
            _ => ::core::option::Option::None,";
        assert!(output.contains(short_name), "{output}");
    }
}
