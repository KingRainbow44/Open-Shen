use crate::correlate::Numbering;
use crate::emit::codec::mask_expr;
use crate::emit::{Paths, RT, Writer, literal};
use crate::ir::{FieldIr, FieldType, Label, MessageId, Role, Scalar, Schema};
use crate::names::snake_ident;

const V: &str = "::open_shen_protobuf::reflect::Value";

/// The descriptor set as a `static`; `numbering` gives a version's numbers, 0 where absent.
pub(crate) fn emit_descriptor_set(
    w: &mut Writer,
    schema: &Schema,
    name: &str,
    numbering: Option<&Numbering>,
) {
    let reflect = format!("{RT}::reflect");
    w.open(format!(
        "pub static {name}: {reflect}::DescriptorSet = {reflect}::DescriptorSet {{"
    ));
    w.open("messages: ::std::borrow::Cow::Borrowed(&[");
    for id in schema.ids() {
        let message = schema.message(id);
        w.open(format!("{reflect}::MessageDescriptor {{"));
        w.line(format!(
            "name: ::std::borrow::Cow::Borrowed({}),",
            literal(&message.dotted)
        ));
        w.open("fields: ::std::borrow::Cow::Borrowed(&[");
        for (index, field) in message.fields.iter().enumerate() {
            let (number, mask) = wire_of(schema, numbering, id, index);
            let rule = match (&field.ty, field.label) {
                (FieldType::Map { key, .. }, _) => {
                    format!(
                        "{reflect}::FieldRule::Map {{ key: {reflect}::FieldKind::{} }}",
                        kind_name(*key)
                    )
                }
                (_, Label::Implicit) => format!("{reflect}::FieldRule::Implicit"),
                (_, Label::Optional) => format!("{reflect}::FieldRule::Optional"),
                (_, Label::Repeated) => format!("{reflect}::FieldRule::Repeated"),
            };
            let oneof = match field.oneof {
                Some(oneof) => format!("::core::option::Option::Some({oneof})"),
                None => "::core::option::Option::None".to_owned(),
            };
            let mask = match mask {
                Some(steps) => format!("::core::option::Option::Some({})", mask_expr(steps)),
                None => "::core::option::Option::None".to_owned(),
            };
            w.line(format!(
                "{reflect}::FieldDescriptor {{ name: ::std::borrow::Cow::Borrowed({}), number: {number}, kind: {reflect}::FieldKind::{}, rule: {rule}, oneof: {oneof}, mask: {mask}, entity_id: {}, payload: ::core::option::Option::None }},",
                literal(&field.proto_name),
                field_kind(&field.ty),
                field.entity_id
            ));
        }
        w.close("]),");
        w.close("},");
    }
    w.close("]),");
    w.open("enums: ::std::borrow::Cow::Borrowed(&[");
    for enumeration in &schema.enums {
        let values: Vec<String> = enumeration
            .values
            .iter()
            .map(|value| {
                format!(
                    "({}, ::std::borrow::Cow::Borrowed({}))",
                    value.number,
                    literal(value.rust_name.trim_start_matches("r#"))
                )
            })
            .collect();
        w.line(format!(
            "{reflect}::EnumDescriptor {{ name: ::std::borrow::Cow::Borrowed({}), values: ::std::borrow::Cow::Borrowed(&[{}]) }},",
            literal(&enumeration.dotted),
            values.join(", ")
        ));
    }
    w.close("]),");
    w.close("};");
}

fn wire_of<'n>(
    schema: &Schema,
    numbering: Option<&'n Numbering>,
    id: MessageId,
    index: usize,
) -> (u32, Option<&'n [open_shen_protobuf::MaskStep]>) {
    let field = &schema.message(id).fields[index];
    match numbering {
        Some(numbering) if schema.message(id).role == Role::Base => numbering
            .wire(id, index)
            .map_or((0, None), |wire| (wire.number, wire.mask.as_deref())),
        _ => (field.number, None),
    }
}

fn kind_name(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Double => "Double",
        Scalar::Float => "Float",
        Scalar::Int32 => "Int32",
        Scalar::Int64 => "Int64",
        Scalar::UInt32 => "UInt32",
        Scalar::UInt64 => "UInt64",
        Scalar::SInt32 => "SInt32",
        Scalar::SInt64 => "SInt64",
        Scalar::Fixed32 => "Fixed32",
        Scalar::Fixed64 => "Fixed64",
        Scalar::SFixed32 => "SFixed32",
        Scalar::SFixed64 => "SFixed64",
        Scalar::Bool => "Bool",
        Scalar::String => "String",
        Scalar::Bytes => "Bytes",
    }
}

fn field_kind(ty: &FieldType) -> String {
    match ty {
        FieldType::Scalar(scalar) => kind_name(*scalar).to_owned(),
        FieldType::Enum(id) => format!("Enum({})", id.0),
        FieldType::Message(id) => format!("Message({})", id.0),
        FieldType::Map { value, .. } => field_kind(value),
    }
}

fn value_variant(ty: &FieldType) -> &'static str {
    match ty {
        FieldType::Scalar(scalar) => match scalar {
            Scalar::Double => "F64",
            Scalar::Float => "F32",
            Scalar::Int32 | Scalar::SInt32 | Scalar::SFixed32 => "I32",
            Scalar::Int64 | Scalar::SInt64 | Scalar::SFixed64 => "I64",
            Scalar::UInt32 | Scalar::Fixed32 => "U32",
            Scalar::UInt64 | Scalar::Fixed64 => "U64",
            Scalar::Bool => "Bool",
            Scalar::String => "String",
            Scalar::Bytes => "Bytes",
        },
        FieldType::Enum(_) => "Enum",
        FieldType::Message(_) => "Message",
        FieldType::Map { value, .. } => value_variant(value),
    }
}

/// A `Value` from `v`, a reference to one element of type `ty`, or the field itself.
fn to_value(schema: &Schema, paths: &Paths, ty: &FieldType, v: &str) -> String {
    let (copied, is_place) = match v.strip_prefix("self.") {
        Some(_) => (v.to_owned(), true),
        None => (format!("*{v}"), false),
    };
    match ty {
        FieldType::Scalar(Scalar::String | Scalar::Bytes) => {
            format!("{V}::{}({v}.clone())", value_variant(ty))
        }
        FieldType::Scalar(_) => format!("{V}::{}({copied})", value_variant(ty)),
        FieldType::Message(_) if is_place => unreachable!("message fields are never implicit"),
        FieldType::Enum(_) => format!("{V}::Enum({v}.0)"),
        FieldType::Message(id) => format!(
            "{V}::Message(::std::boxed::Box::new(<{} as {RT}::Message>::to_dynamic({v})))",
            paths.message(schema, *id)
        ),
        FieldType::Map { value, .. } => to_value(schema, paths, value, v),
    }
}

/// The Rust value from a `Value` payload `v` of type `ty`.
fn from_value(schema: &Schema, paths: &Paths, field: &FieldIr, ty: &FieldType, v: &str) -> String {
    match ty {
        FieldType::Enum(id) => format!("{}({v})", paths.enumeration(schema, *id)),
        FieldType::Message(id) => {
            let inner = format!(
                "<{} as {RT}::Message>::from_dynamic(*{v})",
                paths.message(schema, *id)
            );
            if field.boxed {
                format!("::std::boxed::Box::new({inner})")
            } else {
                inner
            }
        }
        FieldType::Map { value, .. } => from_value(schema, paths, field, value, v),
        FieldType::Scalar(_) => v.to_owned(),
    }
}

fn oneof_variant(
    schema: &Schema,
    paths: &Paths,
    id: MessageId,
    field: &FieldIr,
) -> Option<(String, String)> {
    let message = schema.message(id);
    let oneof = &message.oneofs[field.oneof?];
    Some((
        format!(
            "{}::{}::{}",
            paths.module(schema, id),
            oneof.rust_name,
            heck::ToUpperCamelCase::to_upper_camel_case(field.proto_name.as_str())
        ),
        snake_ident(&oneof.proto_name),
    ))
}

pub(crate) fn to_dynamic_lines(schema: &Schema, paths: &Paths, id: MessageId) -> Vec<String> {
    let message = schema.message(id);
    let mut lines = vec![
        format!("{RT}::reflect::DynamicMessage {{"),
        "    fields: ::std::vec![".to_owned(),
    ];
    for field in &message.fields {
        let access = format!("self.{}", field.rust_name);
        let value = match (&field.ty, field.label) {
            _ if field.oneof.is_some() => {
                let (variant, slot) = oneof_variant(schema, paths, id, field).expect("checked");
                format!(
                    "if let ::core::option::Option::Some({variant}(v)) = &self.{slot} {{ ::core::option::Option::Some({}) }} else {{ ::core::option::Option::None }}",
                    to_value(schema, paths, &field.ty, "v")
                )
            }
            (FieldType::Map { key, .. }, _) => format!(
                "::core::option::Option::Some({V}::Map({access}.iter().map(|(k, v)| ({}, {})).collect()))",
                to_value(schema, paths, &FieldType::Scalar(*key), "k"),
                to_value(schema, paths, &field.ty, "v")
            ),
            (_, Label::Repeated) => format!(
                "::core::option::Option::Some({V}::List({access}.iter().map(|v| {}).collect()))",
                to_value(schema, paths, &field.ty, "v")
            ),
            (FieldType::Message(_), _) | (_, Label::Optional) => format!(
                "{access}.as_ref().map(|v| {})",
                to_value(schema, paths, &field.ty, "v")
            ),
            (_, Label::Implicit) => format!(
                "::core::option::Option::Some({})",
                to_value(schema, paths, &field.ty, &access)
            ),
        };
        lines.push(format!("        {value},"));
    }
    lines.push("    ],".to_owned());
    lines.push("    unknown_fields: self.unknown_fields.clone(),".to_owned());
    lines.push("}".to_owned());
    lines
}

pub(crate) fn from_dynamic_lines(schema: &Schema, paths: &Paths, id: MessageId) -> Vec<String> {
    let message = schema.message(id);
    if message.fields.is_empty() {
        return vec![
            format!("let {RT}::reflect::DynamicMessage {{ unknown_fields, .. }} = dynamic;"),
            "Self { unknown_fields }".to_owned(),
        ];
    }
    let mut lines = vec![
        format!("let {RT}::reflect::DynamicMessage {{ fields, unknown_fields }} = dynamic;"),
        "let mut fields = fields.into_iter();".to_owned(),
        "let mut m = Self { unknown_fields, ..::core::default::Default::default() };".to_owned(),
    ];
    for field in &message.fields {
        let access = format!("m.{}", field.rust_name);
        let variant = value_variant(&field.ty);
        let line = match (&field.ty, field.label) {
            _ if field.oneof.is_some() => {
                let (oneof, slot) = oneof_variant(schema, paths, id, field).expect("checked");
                format!(
                    "if let ::core::option::Option::Some(::core::option::Option::Some({V}::{variant}(v))) = fields.next() {{ m.{slot} = ::core::option::Option::Some({oneof}({})); }}",
                    from_value(schema, paths, field, &field.ty, "v")
                )
            }
            (FieldType::Map { key, .. }, _) => format!(
                "if let ::core::option::Option::Some(::core::option::Option::Some({V}::Map(entries))) = fields.next() {{ for (k, v) in entries {{ if let ({V}::{}(k), {V}::{variant}(v)) = (k, v) {{ {access}.insert(k, {}); }} }} }}",
                value_variant(&FieldType::Scalar(*key)),
                from_value(schema, paths, field, &field.ty, "v")
            ),
            (_, Label::Repeated) => format!(
                "if let ::core::option::Option::Some(::core::option::Option::Some({V}::List(items))) = fields.next() {{ for item in items {{ if let {V}::{variant}(v) = item {{ {access}.push({}); }} }} }}",
                from_value(schema, paths, field, &field.ty, "v")
            ),
            (FieldType::Message(_), _) | (_, Label::Optional) => format!(
                "if let ::core::option::Option::Some(::core::option::Option::Some({V}::{variant}(v))) = fields.next() {{ {access} = ::core::option::Option::Some({}); }}",
                from_value(schema, paths, field, &field.ty, "v")
            ),
            (_, Label::Implicit) => format!(
                "if let ::core::option::Option::Some(::core::option::Option::Some({V}::{variant}(v))) = fields.next() {{ {access} = {}; }}",
                from_value(schema, paths, field, &field.ty, "v")
            ),
        };
        lines.push(line);
    }
    lines.push("m".to_owned());
    lines
}
