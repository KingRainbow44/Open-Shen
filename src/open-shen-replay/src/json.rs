//! The gate log's JSON (`open_shen_protobuf::json`) read back into a `DynamicMessage`.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use open_shen_protobuf::reflect::{
    DescriptorSet, DynamicMessage, FieldDescriptor, FieldKind, FieldRule, PayloadBody,
    PayloadDescriptor, Value,
};
use open_shen_protobuf::{UnknownField, UnknownFields, UnknownValue};
use serde_json::{Map, Value as Json};

#[derive(Debug, thiserror::Error, PartialEq)]
pub(crate) enum JsonError {
    #[error("{message}: no field `{field}`")]
    UnknownField { message: String, field: String },
    #[error("`{field}`: {found} is not a {kind:?}")]
    Mismatch {
        field: String,
        kind: FieldKind,
        found: String,
    },
    #[error("`{field}`: no enum value `{name}`")]
    UnknownEnum { field: String, name: String },
    #[error("`{field}`: bad base64")]
    Base64 { field: String },
    #[error("`_unknown`: malformed entry {0}")]
    Unknown(String),
}

/// `origin` marks the unknown fields as numbered by that version, as the client sent them.
pub(crate) fn read_message(
    set: &DescriptorSet,
    message: u32,
    json: &Json,
    origin: u16,
) -> Result<DynamicMessage, JsonError> {
    let descriptor = &set.messages[message as usize];
    let object = json.as_object().ok_or_else(|| JsonError::Mismatch {
        field: descriptor.name.to_string(),
        kind: FieldKind::Message(message),
        found: json.to_string(),
    })?;

    let mut dynamic = DynamicMessage {
        fields: vec![None; descriptor.fields.len()],
        unknown_fields: UnknownFields::default(),
    };
    for (key, value) in object {
        if key == "_unknown" {
            dynamic.unknown_fields = read_unknown(value, origin)?;
            continue;
        }
        let index = descriptor
            .fields
            .iter()
            .position(|field| field.name == key.as_str())
            .ok_or_else(|| JsonError::UnknownField {
                message: descriptor.name.to_string(),
                field: key.clone(),
            })?;
        let reader = Reader { set, origin };
        dynamic.fields[index] = Some(reader.field(&descriptor.fields, index, value)?);
    }

    Ok(dynamic)
}

#[derive(Clone, Copy)]
struct Reader<'a> {
    set: &'a DescriptorSet,
    origin: u16,
}

impl Reader<'_> {
    fn field(
        self,
        siblings: &[FieldDescriptor],
        index: usize,
        json: &Json,
    ) -> Result<Value, JsonError> {
        let field = &siblings[index];
        if let Some(payload) = &field.payload {
            return self.payload(siblings, field, payload, json);
        }
        match field.rule {
            FieldRule::Implicit | FieldRule::Optional => self.value(field, field.kind, json),
            FieldRule::Repeated => {
                let items = json.as_array().ok_or_else(|| mismatch(field, json))?;
                let values = items.iter().map(|item| self.value(field, field.kind, item));
                Ok(Value::List(values.collect::<Result<_, _>>()?))
            }
            FieldRule::Map { key } => {
                let entries = json.as_object().ok_or_else(|| mismatch(field, json))?;
                let mut map = Vec::with_capacity(entries.len());
                for (text, entry) in entries {
                    let key = self.value(field, key, &Json::String(text.clone()))?;
                    map.push((key, self.value(field, field.kind, entry)?));
                }
                Ok(Value::Map(map))
            }
        }
    }

    fn value(
        self,
        field: &FieldDescriptor,
        kind: FieldKind,
        json: &Json,
    ) -> Result<Value, JsonError> {
        use FieldKind as K;
        let value = match kind {
            K::Double => Value::F64(float(json).ok_or_else(|| mismatch(field, json))?),
            K::Float => Value::F32(float(json).ok_or_else(|| mismatch(field, json))? as f32),
            K::Int32 | K::SInt32 | K::SFixed32 => Value::I32(integer(field, json)?),
            K::Int64 | K::SInt64 | K::SFixed64 => Value::I64(integer(field, json)?),
            K::UInt32 | K::Fixed32 => Value::U32(integer(field, json)?),
            K::UInt64 | K::Fixed64 => Value::U64(integer(field, json)?),
            K::Bool => Value::Bool(match json {
                Json::Bool(flag) => *flag,
                Json::String(text) => text == "true",
                _ => return Err(mismatch(field, json)),
            }),
            K::Enum(index) => Value::Enum(self.enum_value(field, index, json)?),
            K::String => Value::String(json.as_str().ok_or_else(|| mismatch(field, json))?.into()),
            K::Bytes => Value::Bytes(base64(field, json)?),
            K::Message(index) => {
                Value::Message(Box::new(read_message(self.set, index, json, self.origin)?))
            }
        };
        Ok(value)
    }

    fn enum_value(
        self,
        field: &FieldDescriptor,
        index: u32,
        json: &Json,
    ) -> Result<i32, JsonError> {
        let Json::String(name) = json else {
            return integer(field, json);
        };
        let values = &self.set.enums[index as usize].values;
        let named = values.iter().find(|(_, value)| value == name.as_str());
        match named {
            Some((number, _)) => Ok(*number),
            None => name.parse().map_err(|_| JsonError::UnknownEnum {
                field: field.name.to_string(),
                name: name.clone(),
            }),
        }
    }

    /// `{"argument", "message"}` or `{"argument", "origin", "raw"}`; the selector rides inside.
    fn payload(
        self,
        siblings: &[FieldDescriptor],
        field: &FieldDescriptor,
        payload: &PayloadDescriptor,
        json: &Json,
    ) -> Result<Value, JsonError> {
        let object = json.as_object().ok_or_else(|| mismatch(field, json))?;
        let selector = siblings.get(usize::from(payload.selector));
        let argument = match (selector, object.get("argument")) {
            (Some(selector), Some(argument)) => match selector.kind {
                FieldKind::Enum(index) => self.enum_value(selector, index, argument)?,
                _ => integer(selector, argument)?,
            },
            (None, Some(argument)) => integer(field, argument)?,
            (_, None) => 0,
        };

        let (origin, body) = match (object.get("message"), object.get("raw")) {
            (Some(message), _) => {
                let target = payload
                    .messages
                    .iter()
                    .find(|(value, _)| *value == argument)
                    .map(|(_, target)| *target)
                    .ok_or_else(|| mismatch(field, json))?;
                let inner = read_message(self.set, target, message, self.origin)?;
                (0, PayloadBody::Message(Box::new(inner)))
            }
            (None, Some(raw)) => {
                let origin = object.get("origin").map(|origin| integer(field, origin));
                (
                    origin.transpose()?.unwrap_or(0),
                    PayloadBody::Raw(base64(field, raw)?),
                )
            }
            (None, None) => (0, PayloadBody::Raw(Vec::new())),
        };

        Ok(Value::Payload {
            argument,
            origin,
            body,
        })
    }
}

fn read_unknown(json: &Json, origin: u16) -> Result<UnknownFields, JsonError> {
    let malformed = || JsonError::Unknown(json.to_string());
    let mut unknown = UnknownFields::default();
    for entry in json.as_array().ok_or_else(malformed)? {
        let entry: &Map<String, Json> = entry.as_object().ok_or_else(malformed)?;
        let number = entry
            .get("field")
            .and_then(Json::as_u64)
            .ok_or_else(malformed)?;
        let data = entry
            .get("data")
            .and_then(Json::as_str)
            .and_then(|text| STANDARD.decode(text).ok())
            .ok_or_else(malformed)?;
        let value = match entry.get("wire").and_then(Json::as_str) {
            Some("varint") => UnknownValue::Varint(read_varint(&data).ok_or_else(malformed)?),
            Some("fixed64") => UnknownValue::Fixed64(u64::from_le_bytes(
                data.try_into().map_err(|_| malformed())?,
            )),
            Some("fixed32") => UnknownValue::Fixed32(u32::from_le_bytes(
                data.try_into().map_err(|_| malformed())?,
            )),
            Some("length_delimited") => UnknownValue::LengthDelimited(data),
            _ => return Err(malformed()),
        };
        let field = u32::try_from(number).map_err(|_| malformed())?;
        unknown.push(UnknownField { field, value });
    }
    unknown.set_origin(origin);
    Ok(unknown)
}

fn read_varint(bytes: &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for (index, byte) in bytes.iter().enumerate() {
        value |= u64::from(byte & 0x7f) << (7 * index);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

/// Numbers, or the `"NaN"`, `"Infinity"` and `"-Infinity"` strings the writer uses.
fn float(json: &Json) -> Option<f64> {
    match json {
        Json::Number(number) => number.as_f64(),
        Json::String(text) => text.parse().ok(),
        _ => None,
    }
}

/// 64-bit values come as strings, the rest as numbers.
fn integer<T: TryFrom<i128>>(field: &FieldDescriptor, json: &Json) -> Result<T, JsonError> {
    let wide: Option<i128> = match json {
        Json::Number(number) => number
            .as_i64()
            .map(i128::from)
            .or_else(|| number.as_u64().map(i128::from)),
        Json::String(text) => text.parse().ok(),
        _ => None,
    };
    wide.and_then(|wide| T::try_from(wide).ok())
        .ok_or_else(|| mismatch(field, json))
}

fn base64(field: &FieldDescriptor, json: &Json) -> Result<Vec<u8>, JsonError> {
    json.as_str()
        .and_then(|text| STANDARD.decode(text).ok())
        .ok_or_else(|| JsonError::Base64 {
            field: field.name.to_string(),
        })
}

fn mismatch(field: &FieldDescriptor, json: &Json) -> JsonError {
    JsonError::Mismatch {
        field: field.name.to_string(),
        kind: field.kind,
        found: json.to_string(),
    }
}
