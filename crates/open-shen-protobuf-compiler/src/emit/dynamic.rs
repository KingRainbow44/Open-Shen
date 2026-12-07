use crate::correlate::Numbering;
use crate::emit::codec::mask_expr;
use crate::emit::{Paths, RT, Writer, literal};
use crate::ir::{FieldIr, FieldType, Label, MessageId, PayloadIr, Role, Scalar, Schema};
use crate::names::snake_ident;

const V: &str = "::open_shen_protobuf::reflect::Value";

/// The descriptor set as a `static`.
///
/// `numbering` gives a version's numbers, 0 where absent.
pub(crate) fn emit_descriptor_set(
    w: &mut Writer,
    schema: &Schema,
    name: &str,
    numbering: Option<&Numbering>,
) {
    let reflect = format!("{RT}::reflect");
    if has_plain_field(schema, numbering) {
        // One call per field type-checks and const-evaluates faster than the full literal.
        w.line(format!(
            "const fn {PLAIN_FIELD}(name: &'static str, number: u32, kind: {reflect}::FieldKind, rule: {reflect}::FieldRule) -> {reflect}::FieldDescriptor {{ {reflect}::FieldDescriptor {{ name: ::std::borrow::Cow::Borrowed(name), alts: ::std::borrow::Cow::Borrowed(&[]), number, kind, rule, oneof: ::core::option::Option::None, mask: ::core::option::Option::None, entity_id: false, payload: ::core::option::Option::None }} }}"
        ));
    }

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
        let command = match message.command_id {
            Some(id) => format!("::core::option::Option::Some({id})"),
            None => "::core::option::Option::None".to_owned(),
        };

        w.line(format!("command: {command},"));
        w.line(format!("shared: {},", message.role == Role::Shared));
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

            if is_plain(field, mask) {
                w.line(format!(
                    "{PLAIN_FIELD}({}, {number}, {reflect}::FieldKind::{}, {rule}),",
                    literal(&field.proto_name),
                    field_kind(&field.ty)
                ));
                continue;
            }

            let oneof = match field.oneof {
                Some(oneof) => format!("::core::option::Option::Some({oneof})"),
                None => "::core::option::Option::None".to_owned(),
            };

            let mask = match mask {
                Some(steps) => format!("::core::option::Option::Some({})", mask_expr(steps)),
                None => "::core::option::Option::None".to_owned(),
            };

            let payload = match &field.payload {
                Some(payload) => format!(
                    "::core::option::Option::Some({reflect}::PayloadDescriptor {{ selector: {}, messages: ::std::borrow::Cow::Borrowed(&[{}]) }})",
                    payload.selector,
                    payload_table(schema, numbering, payload)
                ),
                None => "::core::option::Option::None".to_owned(),
            };

            let alts: Vec<String> = field
                .alts
                .iter()
                .map(|alt| format!("::std::borrow::Cow::Borrowed({})", literal(alt)))
                .collect();
            w.line(format!(
                "{reflect}::FieldDescriptor {{ name: ::std::borrow::Cow::Borrowed({}), alts: ::std::borrow::Cow::Borrowed(&[{}]), number: {number}, kind: {reflect}::FieldKind::{}, rule: {rule}, oneof: {oneof}, mask: {mask}, entity_id: {}, payload: {payload} }},",
                literal(&field.proto_name),
                alts.join(", "),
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

const PLAIN_FIELD: &str = "__plain_field";

/// No alts, oneof, mask, entity id or payload: the descriptor `PLAIN_FIELD` builds.
fn is_plain(field: &FieldIr, mask: Option<&[open_shen_protobuf::MaskStep]>) -> bool {
    field.alts.is_empty()
        && field.oneof.is_none()
        && mask.is_none()
        && !field.entity_id
        && field.payload.is_none()
}

fn has_plain_field(schema: &Schema, numbering: Option<&Numbering>) -> bool {
    for id in schema.ids() {
        for (index, field) in schema.message(id).fields.iter().enumerate() {
            if is_plain(field, wire_of(schema, numbering, id, index).1) {
                return true;
            }
        }
    }

    false
}

/// `(selector value, message index)` for each mapping whose message this numbering has.
fn payload_table(schema: &Schema, numbering: Option<&Numbering>, payload: &PayloadIr) -> String {
    let entries: Vec<String> = payload
        .variants
        .iter()
        .filter(|variant| match numbering {
            Some(numbering) => {
                schema.message(variant.message).role == Role::Shared
                    || numbering.messages.contains_key(&variant.message)
            }
            None => true,
        })
        .map(|variant| format!("({}, {})", variant.number, variant.message.0))
        .collect();
    entries.join(", ")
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
            crate::names::camel_ident(&field.proto_name)
        ),
        snake_ident(&oneof.proto_name),
    ))
}

fn payload_enum(paths: &Paths, schema: &Schema, id: MessageId, payload: &PayloadIr) -> String {
    format!("{}::{}", paths.module(schema, id), payload.rust_name)
}

fn payload_to_value(
    schema: &Schema,
    paths: &Paths,
    id: MessageId,
    access: &str,
    payload: &PayloadIr,
) -> String {
    let path = payload_enum(paths, schema, id, payload);
    let mut arms = vec![format!(
        "{path}::Raw {{ argument, origin, bytes }} => {V}::Payload {{ argument: argument.0, origin: *origin, body: {RT}::reflect::PayloadBody::Raw(bytes.clone()) }},"
    )];
    for variant in &payload.variants {
        arms.push(format!(
            "{path}::{}(v) => {V}::Payload {{ argument: {}, origin: 0, body: {RT}::reflect::PayloadBody::Message(::std::boxed::Box::new(<{} as {RT}::Message>::to_dynamic(v))) }},",
            variant.rust_name,
            variant.number,
            paths.message(schema, variant.message)
        ));
    }

    format!(
        "::core::option::Option::Some(match &{access} {{ {} }})",
        arms.join(" ")
    )
}

fn payload_from_value(
    schema: &Schema,
    paths: &Paths,
    id: MessageId,
    access: &str,
    payload: &PayloadIr,
) -> String {
    let path = payload_enum(paths, schema, id, payload);
    let argument = paths.enumeration(schema, payload.argument);
    let unmapped = format!(
        "{path}::Raw {{ argument: {argument}(argument), origin, bytes: ::std::vec::Vec::new() }}"
    );
    let message_arm = if payload.variants.is_empty() {
        format!("{RT}::reflect::PayloadBody::Message(_) => {unmapped},")
    } else {
        let mut arms: Vec<String> = payload
            .variants
            .iter()
            .map(|variant| {
                let inner = format!(
                    "<{} as {RT}::Message>::from_dynamic(*inner)",
                    paths.message(schema, variant.message)
                );
                let inner = if variant.boxed {
                    format!("::std::boxed::Box::new({inner})")
                } else {
                    inner
                };

                format!(
                    "{} => {path}::{}({inner}),",
                    variant.number, variant.rust_name
                )
            })
            .collect();

        arms.push(format!("_ => {unmapped},"));

        format!(
            "{RT}::reflect::PayloadBody::Message(inner) => match argument {{ {} }},",
            arms.join(" ")
        )
    };

    format!(
        "if let ::core::option::Option::Some(::core::option::Option::Some({V}::Payload {{ argument, origin, body }})) = fields.next() {{ {access} = match body {{ {RT}::reflect::PayloadBody::Raw(bytes) => {path}::Raw {{ argument: {argument}(argument), origin, bytes }}, {message_arm} }}; }}"
    )
}

pub(crate) fn to_dynamic_lines(schema: &Schema, paths: &Paths, id: MessageId) -> Vec<String> {
    let message = schema.message(id);
    let mut lines = vec![
        format!("{RT}::reflect::DynamicMessage {{"),
        "    fields: ::std::vec![".to_owned(),
    ];
    for (index, field) in message.fields.iter().enumerate() {
        let access = format!("self.{}", field.rust_name);
        if message.payload_of_selector(index).is_some() {
            lines.push("        ::core::option::Option::None,".to_owned());
            continue;
        }

        if let Some(payload) = &field.payload {
            let value = payload_to_value(schema, paths, id, &access, payload);
            lines.push(format!("        {value},"));
            continue;
        }

        // Loops and matches, not closures: each closure is a body and a `collect` instance.
        let value = match (&field.ty, field.label) {
            _ if field.oneof.is_some() => {
                let (variant, slot) = oneof_variant(schema, paths, id, field).expect("checked");
                format!(
                    "if let ::core::option::Option::Some({variant}(v)) = &self.{slot} {{ ::core::option::Option::Some({}) }} else {{ ::core::option::Option::None }}",
                    to_value(schema, paths, &field.ty, "v")
                )
            }
            (FieldType::Map { key, .. }, _) => format!(
                "{{ let mut entries = ::std::vec::Vec::with_capacity({access}.len()); for (k, v) in &{access} {{ entries.push(({}, {})); }} ::core::option::Option::Some({V}::Map(entries)) }}",
                to_value(schema, paths, &FieldType::Scalar(*key), "k"),
                to_value(schema, paths, &field.ty, "v")
            ),
            (_, Label::Repeated) => format!(
                "{{ let mut items = ::std::vec::Vec::with_capacity({access}.len()); for v in &{access} {{ items.push({}); }} ::core::option::Option::Some({V}::List(items)) }}",
                to_value(schema, paths, &field.ty, "v")
            ),
            (FieldType::Message(_), _) | (_, Label::Optional) => format!(
                "match &{access} {{ ::core::option::Option::Some(v) => ::core::option::Option::Some({}), ::core::option::Option::None => ::core::option::Option::None }}",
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
    for (index, field) in message.fields.iter().enumerate() {
        let access = format!("m.{}", field.rust_name);
        if message.payload_of_selector(index).is_some() {
            lines.push("let _ = fields.next();".to_owned());
            continue;
        }

        if let Some(payload) = &field.payload {
            lines.push(payload_from_value(schema, paths, id, &access, payload));
            continue;
        }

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
