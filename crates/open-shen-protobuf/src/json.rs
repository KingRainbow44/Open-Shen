//! JSON rendering of dynamic messages for traffic inspection.

use crate::encode::put_varint;
use crate::reflect::{
    self, DescriptorSet, DynamicMessage, FieldDescriptor, FieldKind, FieldRule, PayloadBody, Value,
};
use crate::unknown::{UnknownFields, UnknownValue};

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn write_json(set: &DescriptorSet, message: u32, m: &DynamicMessage, out: &mut String) {
    let fields = set
        .messages
        .get(message as usize)
        .map_or(&[][..], |descriptor| &descriptor.fields);
    out.push('{');
    let mut first = true;
    for (index, field) in fields.iter().enumerate() {
        let Some(value) = m.fields.get(index).and_then(Option::as_ref) else {
            continue;
        };
        let explicit = field.rule == FieldRule::Optional || field.oneof.is_some();
        if !explicit && reflect::is_default(value) {
            continue;
        }
        separate(&mut first, out);
        write_string(&field.name, out);
        out.push(':');
        write_value(set, fields, field, field.kind, value, out);
    }
    if !m.unknown_fields.is_empty() {
        separate(&mut first, out);
        write_unknown(&m.unknown_fields, out);
    }
    out.push('}');
}

/// Standard alphabet, padded.
pub fn base64(bytes: &[u8], out: &mut String) {
    for chunk in bytes.chunks(3) {
        let byte = |index: usize| u32::from(chunk.get(index).copied().unwrap_or(0));
        let triple = byte(0) << 16 | byte(1) << 8 | byte(2);
        for sextet in 0..4 {
            if sextet > chunk.len() {
                out.push('=');
            } else {
                let index = (triple >> (18 - 6 * sextet)) & 0x3f;
                out.push(char::from(BASE64_ALPHABET[index as usize]));
            }
        }
    }
}

fn separate(first: &mut bool, out: &mut String) {
    if !std::mem::take(first) {
        out.push(',');
    }
}

fn write_value(
    set: &DescriptorSet,
    siblings: &[FieldDescriptor],
    field: &FieldDescriptor,
    kind: FieldKind,
    value: &Value,
    out: &mut String,
) {
    match value {
        Value::I32(number) => out.push_str(&number.to_string()),
        Value::U32(number) => out.push_str(&number.to_string()),
        Value::I64(number) => write_string(&number.to_string(), out),
        Value::U64(number) => write_string(&number.to_string(), out),
        Value::F32(number) => write_float(f64::from(*number), &number.to_string(), out),
        Value::F64(number) => write_float(*number, &number.to_string(), out),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Enum(number) => write_enum(set, kind, *number, out),
        Value::String(text) => write_string(text, out),
        Value::Bytes(bytes) => write_base64_string(bytes, out),
        Value::Message(inner) => match kind {
            FieldKind::Message(index) => write_json(set, index, inner, out),
            _ => out.push_str("null"),
        },
        Value::List(items) => {
            out.push('[');
            let mut first = true;
            for item in items {
                separate(&mut first, out);
                write_value(set, siblings, field, kind, item, out);
            }
            out.push(']');
        }
        Value::Map(entries) => {
            out.push('{');
            let mut first = true;
            for (key, entry) in entries {
                separate(&mut first, out);
                write_map_key(key, out);
                out.push(':');
                write_value(set, siblings, field, kind, entry, out);
            }
            out.push('}');
        }
        Value::Payload {
            argument,
            origin,
            body,
        } => {
            write_payload(set, siblings, field, *argument, *origin, body, out);
        }
    }
}

fn write_float(number: f64, display: &str, out: &mut String) {
    if number.is_nan() {
        out.push_str("\"NaN\"");
    } else if number.is_infinite() {
        out.push_str(if number > 0.0 {
            "\"Infinity\""
        } else {
            "\"-Infinity\""
        });
    } else {
        out.push_str(display);
    }
}

fn write_enum(set: &DescriptorSet, kind: FieldKind, number: i32, out: &mut String) {
    let FieldKind::Enum(index) = kind else {
        out.push_str(&number.to_string());
        return;
    };
    let name = set.enums.get(index as usize).and_then(|descriptor| {
        descriptor
            .values
            .iter()
            .find(|(value, _)| *value == number)
            .map(|(_, name)| name)
    });
    match name {
        Some(name) => write_string(name, out),
        None => out.push_str(&number.to_string()),
    }
}

fn write_map_key(key: &Value, out: &mut String) {
    match key {
        Value::String(text) => write_string(text, out),
        Value::I32(number) | Value::Enum(number) => write_string(&number.to_string(), out),
        Value::I64(number) => write_string(&number.to_string(), out),
        Value::U32(number) => write_string(&number.to_string(), out),
        Value::U64(number) => write_string(&number.to_string(), out),
        Value::Bool(flag) => write_string(if *flag { "true" } else { "false" }, out),
        _ => write_string("", out),
    }
}

/// `{"argument": "EVT_BEING_HIT", "message": {..}}`, or `origin` and `raw` for a raw payload.
fn write_payload(
    set: &DescriptorSet,
    siblings: &[FieldDescriptor],
    field: &FieldDescriptor,
    argument: i32,
    origin: u16,
    body: &PayloadBody,
    out: &mut String,
) {
    let payload = field.payload.as_ref();
    let selector = payload.and_then(|payload| siblings.get(usize::from(payload.selector)));
    let selector_kind = selector.map_or(FieldKind::Int32, |selector| selector.kind);
    out.push_str("{\"argument\":");
    write_enum(set, selector_kind, argument, out);
    match body {
        PayloadBody::Raw(bytes) => {
            out.push_str(",\"origin\":");
            out.push_str(&origin.to_string());
            out.push_str(",\"raw\":");
            write_base64_string(bytes, out);
        }
        PayloadBody::Message(inner) => {
            out.push_str(",\"message\":");
            let messages = payload.map_or(&[][..], |payload| &payload.messages);
            match messages.iter().find(|(value, _)| *value == argument) {
                Some(&(_, index)) => write_json(set, index, inner, out),
                None => out.push_str("null"),
            }
        }
    }
    out.push('}');
}

fn write_unknown(unknown: &UnknownFields, out: &mut String) {
    out.push_str("\"_unknown\":[");
    let mut first = true;
    for field in unknown.iter() {
        separate(&mut first, out);
        let (wire, data) = match &field.value {
            UnknownValue::Varint(value) => {
                let mut data = Vec::new();
                put_varint(&mut data, *value);
                ("varint", data)
            }
            UnknownValue::Fixed64(value) => ("fixed64", value.to_le_bytes().to_vec()),
            UnknownValue::LengthDelimited(bytes) => ("length_delimited", bytes.clone()),
            UnknownValue::Fixed32(value) => ("fixed32", value.to_le_bytes().to_vec()),
        };
        out.push_str(&format!(
            "{{\"field\":{},\"wire\":\"{wire}\",\"data\":",
            field.field
        ));
        write_base64_string(&data, out);
        out.push('}');
    }
    out.push(']');
}

fn write_base64_string(bytes: &[u8], out: &mut String) {
    out.push('"');
    base64(bytes, out);
    out.push('"');
}

/// Escapes everything outside printable ASCII, so the output survives any log sink.
fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' '..='~' => out.push(character),
            _ => {
                let mut units = [0; 2];
                for unit in character.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::*;
    use crate::reflect::{
        EnumDescriptor, FieldDescriptor, FieldKind, FieldRule, MessageDescriptor,
    };
    use crate::reflect::{PayloadBody, PayloadDescriptor, Value};
    use crate::unknown::{UnknownField, UnknownFields, UnknownValue};

    const NAME: usize = 0;
    const SEQ: usize = 1;
    const LEVEL: usize = 2;
    const GUID: usize = 3;
    const DELTA: usize = 4;
    const KIND: usize = 5;
    const RATIO: usize = 6;
    const ENTRY: usize = 7;
    const ARGUMENT: usize = 8;
    const DATA: usize = 9;

    fn field(name: &'static str, kind: FieldKind, rule: FieldRule) -> FieldDescriptor {
        FieldDescriptor {
            name: Cow::Borrowed(name),
            alts: Cow::Borrowed(&[]),
            number: 1,
            kind,
            rule,
            oneof: None,
            mask: None,
            entity_id: false,
            payload: None,
        }
    }

    fn set() -> DescriptorSet {
        use FieldKind as K;
        use FieldRule as R;
        let sample = vec![
            field("name", K::String, R::Implicit),
            field("seq", K::UInt32, R::Implicit),
            field("level", K::Int32, R::Optional),
            field("guid", K::UInt64, R::Implicit),
            field("delta", K::Int64, R::Repeated),
            field("kind", K::Enum(0), R::Repeated),
            field("ratio", K::Float, R::Map { key: K::UInt32 }),
            field("entry", K::Message(1), R::Implicit),
            field("argument_type", K::Enum(1), R::Implicit),
            FieldDescriptor {
                payload: Some(PayloadDescriptor {
                    selector: ARGUMENT as u16,
                    messages: Cow::Borrowed(&[(1, 1)]),
                }),
                ..field("combat_data", K::Bytes, R::Implicit)
            },
        ];
        let entry = vec![field("flag", K::Bool, R::Implicit)];
        let enter_type = [
            (0, Cow::Borrowed("ENTER_NONE")),
            (1, Cow::Borrowed("ENTER_SELF")),
        ];
        let argument = [
            (0, Cow::Borrowed("NONE")),
            (1, Cow::Borrowed("EVT_BEING_HIT")),
        ];
        DescriptorSet {
            messages: Cow::Owned(vec![
                MessageDescriptor {
                    name: Cow::Borrowed("Sample"),
                    command: None,
                    shared: false,
                    fields: Cow::Owned(sample),
                },
                MessageDescriptor {
                    name: Cow::Borrowed("Entry"),
                    command: None,
                    shared: false,
                    fields: Cow::Owned(entry),
                },
            ]),
            enums: Cow::Owned(vec![
                EnumDescriptor {
                    name: Cow::Borrowed("EnterType"),
                    values: Cow::Owned(enter_type.into()),
                },
                EnumDescriptor {
                    name: Cow::Borrowed("Argument"),
                    values: Cow::Owned(argument.into()),
                },
            ]),
        }
    }

    fn render(values: &[(usize, Value)]) -> String {
        render_with(values, UnknownFields::default())
    }

    fn render_with(values: &[(usize, Value)], unknown_fields: UnknownFields) -> String {
        let mut m = DynamicMessage {
            fields: vec![None; 10],
            unknown_fields,
        };
        for (index, value) in values {
            m.fields[*index] = Some(value.clone());
        }
        let mut out = String::new();
        write_json(&set(), 0, &m, &mut out);
        out
    }

    fn base64_of(bytes: &[u8]) -> String {
        let mut out = String::new();
        base64(bytes, &mut out);
        out
    }

    #[test]
    fn base64_matches_the_rfc_4648_test_vectors() {
        let vectors = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (input, encoded) in vectors {
            assert_eq!(base64_of(input.as_bytes()), encoded, "{input:?}");
        }
        assert_eq!(base64_of(&[0xfb, 0xff]), "+/8=");
    }

    #[test]
    fn json_escapes_quotes_control_characters_and_non_ascii() {
        let name = Value::String("a\"b\\c\n\t\u{1}é😀".into());
        assert_eq!(
            render(&[(NAME, name)]),
            r#"{"name":"a\"b\\c\n\t\u0001\u00e9\ud83d\ude00"}"#
        );
    }

    #[test]
    fn json_writes_64_bit_integers_as_strings() {
        let delta = Value::List(vec![Value::I64(-2), Value::I64(i64::MAX)]);
        assert_eq!(
            render(&[(GUID, Value::U64(u64::MAX)), (DELTA, delta)]),
            r#"{"guid":"18446744073709551615","delta":["-2","9223372036854775807"]}"#
        );
        let ratios = Value::Map(vec![
            (Value::U32(7), Value::F32(1.5)),
            (Value::U32(8), Value::F32(f32::NAN)),
            (Value::U32(9), Value::F32(f32::NEG_INFINITY)),
        ]);
        assert_eq!(
            render(&[(SEQ, Value::U32(4)), (RATIO, ratios)]),
            r#"{"seq":4,"ratio":{"7":1.5,"8":"NaN","9":"-Infinity"}}"#
        );
    }

    #[test]
    fn json_writes_known_enum_values_by_name_and_unknown_ones_by_number() {
        let kinds = Value::List(vec![Value::Enum(1), Value::Enum(7), Value::Enum(0)]);
        assert_eq!(
            render(&[(KIND, kinds)]),
            r#"{"kind":["ENTER_SELF",7,"ENTER_NONE"]}"#
        );
    }

    #[test]
    fn json_omits_implicit_defaults_and_writes_set_optionals() {
        let values = [
            (NAME, Value::String(String::new())),
            (SEQ, Value::U32(0)),
            (LEVEL, Value::I32(0)),
            (DELTA, Value::List(Vec::new())),
            (ENTRY, Value::Message(Box::default())),
        ];
        assert_eq!(render(&values), r#"{"level":0,"entry":{}}"#);
    }

    #[test]
    fn json_lists_unknown_fields_as_base64_in_wire_order() {
        let mut unknown = UnknownFields::default();
        unknown.push(UnknownField {
            field: 986,
            value: UnknownValue::Varint(150),
        });
        unknown.push(UnknownField {
            field: 3,
            value: UnknownValue::LengthDelimited(b"foo".into()),
        });
        unknown.push(UnknownField {
            field: 2,
            value: UnknownValue::Fixed32(1),
        });
        assert_eq!(
            render_with(&[(SEQ, Value::U32(1))], unknown),
            concat!(
                r#"{"seq":1,"_unknown":["#,
                r#"{"field":986,"wire":"varint","data":"lgE="},"#,
                r#"{"field":3,"wire":"length_delimited","data":"Zm9v"},"#,
                r#"{"field":2,"wire":"fixed32","data":"AQAAAA=="}]}"#,
            )
        );
    }

    #[test]
    fn json_writes_typed_and_raw_payloads() {
        let flag = DynamicMessage {
            fields: vec![Some(Value::Bool(true))],
            ..Default::default()
        };
        let typed = Value::Payload {
            argument: 1,
            origin: 0,
            body: PayloadBody::Message(Box::new(flag)),
        };
        assert_eq!(
            render(&[(DATA, typed)]),
            r#"{"combat_data":{"argument":"EVT_BEING_HIT","message":{"flag":true}}}"#
        );
        let raw = Value::Payload {
            argument: 5,
            origin: 72,
            body: PayloadBody::Raw(b"foo".into()),
        };
        assert_eq!(
            render(&[(DATA, raw)]),
            r#"{"combat_data":{"argument":5,"origin":72,"raw":"Zm9v"}}"#
        );
    }
}
