//! Descriptor-driven encode and decode for remapped and runtime-loaded numberings.

pub mod json;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use crate::encode::{
    put_bytes, put_fixed32, put_fixed64, put_varint, unzigzag32, unzigzag64, zigzag32, zigzag64,
};
use crate::entity_id;
use crate::error::DecodeError;
use crate::mask::Mask;
use crate::wire::decode::Reader;
use crate::wire::unknown::UnknownFields;
use crate::wire::{CARRIER_FIELD, MAX_FIELD_NUMBER, WireType, tag, tag_field};

#[derive(Clone, Debug, PartialEq)]
pub struct DescriptorSet {
    pub messages: Cow<'static, [MessageDescriptor]>,
    pub enums: Cow<'static, [EnumDescriptor]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MessageDescriptor {
    /// Base proto name, `"SceneEntityInfo"`.
    pub name: Cow<'static, str>,
    /// The base `(open_shen.command)` id, its `MessageKind` value, or None for any other message.
    pub command: Option<u16>,
    /// One numbering for base and every version, so its unknown fields pass raw, untagged.
    pub shared: bool,
    pub fields: Cow<'static, [FieldDescriptor]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FieldDescriptor {
    /// Base proto field name.
    pub name: Cow<'static, str>,
    /// Base `(open_shen.alts)`: other version field names that pair with it.
    pub alts: Cow<'static, [Cow<'static, str>]>,
    /// In this set's numbering, or 0 when the field is absent from it.
    pub number: u32,
    pub kind: FieldKind,
    pub rule: FieldRule,
    pub oneof: Option<u16>,
    pub mask: Option<Mask>,
    pub entity_id: bool,
    pub payload: Option<PayloadDescriptor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Double,
    Float,
    Int32,
    Int64,
    UInt32,
    UInt64,
    SInt32,
    SInt64,
    Fixed32,
    Fixed64,
    SFixed32,
    SFixed64,
    Bool,
    String,
    Bytes,
    Enum(u32),    // index into `enums`
    Message(u32), // index into `messages`
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldRule {
    Implicit,
    Optional,
    Repeated,
    Map { key: FieldKind },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PayloadDescriptor {
    /// Field index of the enum sibling that picks the message.
    pub selector: u16,
    /// Selector value to message index.
    pub messages: Cow<'static, [(i32, u32)]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnumDescriptor {
    pub name: Cow<'static, str>,
    /// Prefix-stripped names, `EVT_BEING_HIT` for `COMBAT_TYPE_ARGUMENT_EVT_BEING_HIT`.
    pub values: Cow<'static, [(i32, Cow<'static, str>)]>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    I32(i32),
    I64(i64),
    U32(u32),
    U64(u64),
    F32(f32),
    F64(f64),
    Bool(bool),
    Enum(i32),
    String(String),
    Bytes(Vec<u8>),
    Message(Box<DynamicMessage>),
    Payload {
        argument: i32,
        origin: u16,
        body: PayloadBody,
    },
    List(Vec<Value>),
    Map(Vec<(Value, Value)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PayloadBody {
    Raw(Vec<u8>),
    Message(Box<DynamicMessage>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DynamicMessage {
    /// Parallel to the descriptor's fields.
    pub fields: Vec<Option<Value>>,
    pub unknown_fields: UnknownFields,
}

pub struct Numbering<'a> {
    pub set: &'a DescriptorSet,
    /// None for base and internal numberings.
    pub entity_id_shift: Option<u32>,
    /// Version tag for raw payloads, which is 0 for base.
    pub origin: u16,
}

/// What an encoder left out because the receiver could not read it.
///
/// Base crates re-export it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EncodeDrops {
    pub raw_entries: u64, // `Raw` payload entries decoded under another version
    pub entity_ids: u64,  // ids that do not fit this numbering's layout
}

pub fn encode_dynamic(
    numbering: &Numbering<'_>,
    message: u32,
    dynamic: &DynamicMessage,
    out: &mut Vec<u8>,
) -> EncodeDrops {
    let mut drops = EncodeDrops::default();
    encode_message(numbering, message, dynamic, out, &mut drops);

    drops
}

// Encodes to measure: off the hot path, and it can never disagree with `encode_dynamic`.
pub fn encoded_len_dynamic(
    numbering: &Numbering<'_>,
    message: u32,
    dynamic: &DynamicMessage,
) -> usize {
    let mut out = Vec::new();
    encode_dynamic(numbering, message, dynamic, &mut out);

    out.len()
}

fn encode_message(
    numbering: &Numbering<'_>,
    message: u32,
    dynamic: &DynamicMessage,
    out: &mut Vec<u8>,
    drops: &mut EncodeDrops,
) {
    let fields = fields_of(numbering.set, message);
    for (index, field) in fields.iter().enumerate() {
        if field.number == 0 {
            continue;
        }

        let value = slot(dynamic, index);
        if let Some(Value::Payload { argument, .. }) =
            payload_of_selector(fields, index).and_then(|payload| slot(dynamic, payload))
        {
            encode_singular(numbering, field, Some(&Value::Enum(*argument)), out, drops);
            continue;
        }

        if let (Some(payload), Some(Value::Payload { argument, body, .. })) =
            (&field.payload, value)
        {
            encode_payload(
                numbering,
                field.number,
                payload,
                *argument,
                body,
                out,
                drops,
            );
            continue;
        }

        match field.rule {
            FieldRule::Implicit | FieldRule::Optional => {
                encode_singular(numbering, field, value, out, drops);
            }
            FieldRule::Repeated => encode_repeated(numbering, field, value, out, drops),
            FieldRule::Map { key } => encode_map(numbering, field, key, value, out, drops),
        }
    }

    if numbering.origin == 0 {
        encode_raw_origin(fields, dynamic, out);
    }

    match (is_shared(numbering.set, message), numbering.origin) {
        (true, _) => dynamic.unknown_fields.encode(out),
        (false, 0) => dynamic.unknown_fields.encode_carried(out),
        (false, origin) => dynamic.unknown_fields.encode_for(origin, out),
    }
}

fn slot(dynamic: &DynamicMessage, index: usize) -> Option<&Value> {
    dynamic.fields.get(index).and_then(Option::as_ref)
}

/// The payload field whose argument `selector` holds.
///
/// That payload value decides it.
fn payload_of_selector(fields: &[FieldDescriptor], selector: usize) -> Option<usize> {
    fields.iter().position(|field| {
        field
            .payload
            .as_ref()
            .is_some_and(|payload| usize::from(payload.selector) == selector)
    })
}

fn encode_payload(
    numbering: &Numbering<'_>,
    number: u32,
    payload: &PayloadDescriptor,
    argument: i32,
    body: &PayloadBody,
    out: &mut Vec<u8>,
    drops: &mut EncodeDrops,
) {
    let mut typed = Vec::new();
    let bytes = match body {
        PayloadBody::Raw(bytes) => bytes,
        PayloadBody::Message(inner) => {
            match payload_target(payload, argument) {
                Some(target) if deliverable(numbering, target, inner) => {
                    encode_message(numbering, target, inner, &mut typed, drops);
                }
                Some(_) => drops.raw_entries += 1,
                None => {}
            }
            &typed
        }
    };

    if !bytes.is_empty() {
        put_varint(out, u64::from(tag(number, WireType::LengthDelimited)));
        put_bytes(out, bytes);
    }
}

fn payload_target(payload: &PayloadDescriptor, argument: i32) -> Option<u32> {
    payload
        .messages
        .iter()
        .find(|(value, _)| *value == argument)
        .map(|&(_, message)| message)
}

/// The base numbering keeps a raw payload's origin, so it survives a trip through base.
fn encode_raw_origin(fields: &[FieldDescriptor], dynamic: &DynamicMessage, out: &mut Vec<u8>) {
    for (index, field) in fields.iter().enumerate() {
        let Some(Value::Payload { origin, body: PayloadBody::Raw(bytes), .. }) =
            slot(dynamic, index).filter(|_| field.payload.is_some())
        else {
            continue;
        };

        if !bytes.is_empty() && *origin != 0 {
            put_varint(out, u64::from(tag(MAX_FIELD_NUMBER, WireType::Varint)));
            put_varint(out, u64::from(*origin));
        }
    }
}

/// False for a message holding a non-empty `Raw` from another version.
///
/// Base takes everything.
fn deliverable(numbering: &Numbering<'_>, message: u32, dynamic: &DynamicMessage) -> bool {
    if numbering.origin == 0 {
        return true;
    }

    let fields = fields_of(numbering.set, message);

    fields.iter().enumerate().all(|(index, field)| {
        let Some(Value::Payload { origin, body: PayloadBody::Raw(bytes), .. }) =
            slot(dynamic, index).filter(|_| field.payload.is_some())
        else {
            return true;
        };
        bytes.is_empty() || *origin == numbering.origin
    })
}

pub fn merge_dynamic(
    numbering: &Numbering<'_>,
    message: u32,
    dynamic: &mut DynamicMessage,
    reader: &mut Reader<'_>,
) -> Result<(), DecodeError> {
    let fields = fields_of(numbering.set, message);
    if dynamic.fields.len() < fields.len() {
        dynamic.fields.resize(fields.len(), None);
    }

    let has_payload = fields.iter().any(|field| field.payload.is_some());
    let shared = is_shared(numbering.set, message);
    let mut pending = PendingPayloads::default();
    while !reader.is_empty() {
        let tag = reader.read_tag()?;
        let number = tag_field(tag);
        let wire_type = wire_type_of(tag);
        let is_origin = has_payload && numbering.origin == 0 && number == MAX_FIELD_NUMBER;
        if is_origin && wire_type == WireType::Varint {
            let origin = reader.read_varint()?;
            let origin =
                u16::try_from(origin).map_err(|_| DecodeError::InvalidOrigin { origin })?;
            pending.origin = Some(origin);
            continue;
        }

        let is_carrier = numbering.origin == 0 && !shared && number == CARRIER_FIELD;
        if is_carrier && wire_type == WireType::LengthDelimited {
            dynamic.unknown_fields.merge_carried(reader)?;
            continue;
        }

        let Some(index) = fields.iter().position(|field| field.number == number) else {
            reader.read_unknown(tag, &mut dynamic.unknown_fields)?;
            continue;
        };

        if fields[index].payload.is_some() && wire_type == WireType::LengthDelimited {
            pending.bodies.push((index, reader.nested()?));
            continue;
        }

        if !merge_field(
            numbering,
            fields,
            index,
            wire_type,
            &mut dynamic.fields,
            reader,
        )? {
            reader.read_unknown(tag, &mut dynamic.unknown_fields)?;
        }
    }

    if numbering.origin != 0 && !shared {
        dynamic.unknown_fields.set_origin(numbering.origin);
    }

    keep_last_map_values(fields, &mut dynamic.fields);
    if has_payload {
        fold_payloads(numbering, fields, &mut dynamic.fields, pending)?;
    }

    fill_masked_defaults(numbering, fields, &mut dynamic.fields)
}

/// Payload bodies and the base origin, kept until the selector may have arrived.
#[derive(Default)]
struct PendingPayloads<'a> {
    bodies: Vec<(usize, Reader<'a>)>,
    origin: Option<u16>,
}

/// Turns each payload's body and its selector into one `Value::Payload`, emptying the selector.
fn fold_payloads(
    numbering: &Numbering<'_>,
    fields: &[FieldDescriptor],
    slots: &mut [Option<Value>],
    mut pending: PendingPayloads<'_>,
) -> Result<(), DecodeError> {
    for (index, field) in fields.iter().enumerate() {
        let Some(payload) = &field.payload else {
            continue;
        };

        let selector = usize::from(payload.selector);
        let argument = match slots.get_mut(selector).and_then(Option::take) {
            Some(Value::Enum(argument)) => Some(argument),
            _ => None,
        };

        let body = pending
            .bodies
            .iter()
            .rposition(|(field, _)| *field == index)
            .map(|position| pending.bodies.swap_remove(position).1);
        let current = match &slots[index] {
            Some(Value::Payload { argument, .. }) => *argument,
            _ => 0,
        };

        // A chunk with only the selector keeps the earlier payload, as proto3 keeps absent bytes.
        if body.is_none() && argument.is_none_or(|argument| argument == current) {
            continue;
        }

        let argument = argument.unwrap_or(current);
        let mut body = body.unwrap_or_else(|| Reader::new(&[]));
        // A base payload carrying an origin is in that version's numbering, so it stays raw.
        let keeps_raw = numbering.origin == 0 && pending.origin.is_some();
        let target = payload_target(payload, argument).filter(|_| !keeps_raw);
        let value = match target {
            Some(target) => {
                let mut inner = DynamicMessage::default();
                merge_dynamic(numbering, target, &mut inner, &mut body)?;

                Value::Payload {
                    argument,
                    origin: 0,
                    body: PayloadBody::Message(Box::new(inner)),
                }
            }
            None => {
                let bytes = body.remaining().to_vec();
                let origin = match (bytes.is_empty(), numbering.origin) {
                    (true, _) => 0,
                    (false, 0) => pending.origin.unwrap_or(0),
                    (false, origin) => origin,
                };

                Value::Payload { argument, origin, body: PayloadBody::Raw(bytes) }
            }
        };

        slots[index] = Some(value);
    }

    Ok(())
}

fn fields_of(set: &DescriptorSet, message: u32) -> &[FieldDescriptor] {
    set.messages
        .get(message as usize)
        .map_or(&[], |descriptor| &descriptor.fields)
}

fn is_shared(set: &DescriptorSet, message: u32) -> bool {
    set.messages
        .get(message as usize)
        .is_some_and(|descriptor| descriptor.shared)
}

#[derive(Clone, Copy)]
struct Transform {
    entity_id: bool,
    mask: Option<Mask>,
}

impl Transform {
    const NONE: Self = Self { entity_id: false, mask: None };

    fn of(field: &FieldDescriptor) -> Self {
        Self { entity_id: field.entity_id, mask: field.mask }
    }

    fn key_of(field: &FieldDescriptor) -> Self {
        Self { entity_id: field.entity_id, mask: None }
    }

    /// None when an entity id does not fit the layout.
    ///
    /// It is left out, never truncated.
    fn apply(self, numbering: &Numbering<'_>, value: &Value) -> Option<Value> {
        let mut wide = widen(value)?;
        if let (true, Some(shift)) = (self.entity_id, numbering.entity_id_shift) {
            wide = u64::from(entity_id::to_wire(wide as u32, shift)?);
        }

        if let Some(mask) = self.mask {
            wide = mask.encode(wide);
        }

        Some(narrow(value, wide))
    }

    fn invert(
        self,
        numbering: &Numbering<'_>,
        number: u32,
        value: Value,
    ) -> Result<Value, DecodeError> {
        let Some(mut wide) = widen(&value) else {
            return Ok(value);
        };

        if let Some(mask) = self.mask {
            wide = mask.decode(wide);
        }

        if let (true, Some(shift)) = (self.entity_id, numbering.entity_id_shift) {
            let neutral = entity_id::from_wire(wide as u32, shift);
            wide = u64::from(neutral.ok_or(DecodeError::InvalidEntityId { field: number })?);
        }

        Ok(narrow(&value, wide))
    }

    const fn is_identity(self) -> bool {
        !self.entity_id && self.mask.is_none()
    }
}

/// Integer values widened as generated code does, `as u64`, sign-extending signed ones.
fn widen(value: &Value) -> Option<u64> {
    match *value {
        Value::I32(value) => Some(value as u64),
        Value::I64(value) => Some(value as u64),
        Value::U32(value) => Some(u64::from(value)),
        Value::U64(value) => Some(value),
        _ => None,
    }
}

fn narrow(like: &Value, wide: u64) -> Value {
    match like {
        Value::I32(_) => Value::I32(wide as i32),
        Value::I64(_) => Value::I64(wide as i64),
        Value::U32(_) => Value::U32(wide as u32),
        _ => Value::U64(wide),
    }
}

enum Scalar<'v> {
    Varint(u64),
    Fixed32(u32),
    Fixed64(u64),
    Bytes(&'v [u8]),
}

impl Scalar<'_> {
    fn wire_type(&self) -> WireType {
        match self {
            Self::Varint(_) => WireType::Varint,
            Self::Fixed32(_) => WireType::Fixed32,
            Self::Fixed64(_) => WireType::Fixed64,
            Self::Bytes(_) => WireType::LengthDelimited,
        }
    }

    fn put(&self, out: &mut Vec<u8>) {
        match *self {
            Self::Varint(value) => put_varint(out, value),
            Self::Fixed32(value) => put_fixed32(out, value),
            Self::Fixed64(value) => put_fixed64(out, value),
            Self::Bytes(bytes) => put_bytes(out, bytes),
        }
    }
}

/// None for a value of the wrong kind or an entity id that does not fit, which `drops` counts.
fn scalar<'v>(
    numbering: &Numbering<'_>,
    kind: FieldKind,
    transform: Transform,
    value: &'v Value,
    drops: &mut EncodeDrops,
) -> Option<Scalar<'v>> {
    match (kind, value) {
        (FieldKind::String, Value::String(text)) => Some(Scalar::Bytes(text.as_bytes())),
        (FieldKind::Bytes, Value::Bytes(bytes)) => Some(Scalar::Bytes(bytes)),
        _ if transform.is_identity() || widen(value).is_none() => number_scalar(kind, value),
        _ => {
            let Some(wire) = transform.apply(numbering, value) else {
                drops.entity_ids += 1;
                return None;
            };
            number_scalar(kind, &wire)
        }
    }
}

fn number_scalar(kind: FieldKind, value: &Value) -> Option<Scalar<'static>> {
    use FieldKind as K;
    let scalar = match (kind, value) {
        (K::Double, &Value::F64(value)) => Scalar::Fixed64(value.to_bits()),
        (K::Float, &Value::F32(value)) => Scalar::Fixed32(value.to_bits()),
        (K::Int32, &Value::I32(value)) | (K::Enum(_), &Value::Enum(value)) => {
            Scalar::Varint(value as i64 as u64)
        }
        (K::Int64, &Value::I64(value)) => Scalar::Varint(value as u64),
        (K::UInt32, &Value::U32(value)) => Scalar::Varint(u64::from(value)),
        (K::UInt64, &Value::U64(value)) => Scalar::Varint(value),
        (K::SInt32, &Value::I32(value)) => Scalar::Varint(u64::from(zigzag32(value))),
        (K::SInt64, &Value::I64(value)) => Scalar::Varint(zigzag64(value)),
        (K::Fixed32, &Value::U32(value)) => Scalar::Fixed32(value),
        (K::Fixed64, &Value::U64(value)) => Scalar::Fixed64(value),
        (K::SFixed32, &Value::I32(value)) => Scalar::Fixed32(value as u32),
        (K::SFixed64, &Value::I64(value)) => Scalar::Fixed64(value as u64),
        (K::Bool, &Value::Bool(value)) => Scalar::Varint(u64::from(value)),
        _ => return None,
    };

    Some(scalar)
}

fn wire_type_of_kind(kind: FieldKind) -> WireType {
    use FieldKind as K;
    match kind {
        K::Double | K::Fixed64 | K::SFixed64 => WireType::Fixed64,
        K::Float | K::Fixed32 | K::SFixed32 => WireType::Fixed32,
        K::String | K::Bytes | K::Message(_) => WireType::LengthDelimited,
        _ => WireType::Varint,
    }
}

fn wire_type_of(tag: u32) -> WireType {
    WireType::from_bits((tag & 7) as u8).expect("read_tag validated the wire type")
}

/// A float counts as default only at bit pattern zero, so `-0.0` is written.
pub(crate) fn is_default(value: &Value) -> bool {
    match value {
        Value::I32(value) | Value::Enum(value) => *value == 0,
        Value::I64(value) => *value == 0,
        Value::U32(value) => *value == 0,
        Value::U64(value) => *value == 0,
        Value::F32(value) => value.to_bits() == 0,
        Value::F64(value) => value.to_bits() == 0,
        Value::Bool(value) => !value,
        Value::String(text) => text.is_empty(),
        Value::Bytes(bytes) => bytes.is_empty(),
        Value::List(items) => items.is_empty(),
        Value::Map(entries) => entries.is_empty(),
        Value::Payload { argument, body: PayloadBody::Raw(bytes), .. } => {
            *argument == 0 && bytes.is_empty()
        }
        Value::Message(_) | Value::Payload { .. } => false,
    }
}

fn default_value(kind: FieldKind) -> Value {
    use FieldKind as K;
    match kind {
        K::Double => Value::F64(0.0),
        K::Float => Value::F32(0.0),
        K::Int32 | K::SInt32 | K::SFixed32 => Value::I32(0),
        K::Int64 | K::SInt64 | K::SFixed64 => Value::I64(0),
        K::UInt32 | K::Fixed32 => Value::U32(0),
        K::UInt64 | K::Fixed64 => Value::U64(0),
        K::Bool => Value::Bool(false),
        K::Enum(_) => Value::Enum(0),
        K::String => Value::String(String::new()),
        K::Bytes => Value::Bytes(Vec::new()),
        K::Message(_) => Value::Message(Box::default()),
    }
}

/// Masked fields are written even at zero, since the client unmasks whatever the wire holds.
fn is_always_written(field: &FieldDescriptor) -> bool {
    field.mask.is_some() && field.rule == FieldRule::Implicit && field.oneof.is_none()
}

fn encode_singular(
    numbering: &Numbering<'_>,
    field: &FieldDescriptor,
    value: Option<&Value>,
    out: &mut Vec<u8>,
    drops: &mut EncodeDrops,
) {
    let default;
    let value = match value {
        Some(value) => {
            let explicit = field.rule == FieldRule::Optional || field.oneof.is_some();
            if !explicit && !is_always_written(field) && is_default(value) {
                return;
            }

            value
        }
        None if is_always_written(field) => {
            default = default_value(field.kind);
            &default
        }
        None => return,
    };

    encode_value(
        numbering,
        field.number,
        field.kind,
        Transform::of(field),
        value,
        out,
        drops,
    );
}

fn encode_value(
    numbering: &Numbering<'_>,
    number: u32,
    kind: FieldKind,
    transform: Transform,
    value: &Value,
    out: &mut Vec<u8>,
    drops: &mut EncodeDrops,
) {
    if let (FieldKind::Message(index), Value::Message(inner)) = (kind, value) {
        if !deliverable(numbering, index, inner) {
            drops.raw_entries += 1;
            return;
        }

        let mut body = Vec::new();
        encode_message(numbering, index, inner, &mut body, drops);
        put_varint(out, u64::from(tag(number, WireType::LengthDelimited)));
        put_bytes(out, &body);

        return;
    }

    let Some(scalar) = scalar(numbering, kind, transform, value, drops) else {
        return;
    };

    put_varint(out, u64::from(tag(number, scalar.wire_type())));
    scalar.put(out);
}

fn encode_repeated(
    numbering: &Numbering<'_>,
    field: &FieldDescriptor,
    value: Option<&Value>,
    out: &mut Vec<u8>,
    drops: &mut EncodeDrops,
) {
    let Some(Value::List(items)) = value else {
        return;
    };

    let transform = Transform::of(field);
    if wire_type_of_kind(field.kind) == WireType::LengthDelimited {
        for item in items {
            encode_value(
                numbering,
                field.number,
                field.kind,
                transform,
                item,
                out,
                drops,
            );
        }
        return;
    }

    let mut packed = Vec::new();
    for item in items {
        if let Some(scalar) = scalar(numbering, field.kind, transform, item, drops) {
            scalar.put(&mut packed);
        }
    }

    if !packed.is_empty() {
        put_varint(out, u64::from(tag(field.number, WireType::LengthDelimited)));
        put_bytes(out, &packed);
    }
}

/// Field numbers inside a map entry message, fixed by the protobuf spec.
const MAP_KEY: u32 = 1;
const MAP_VALUE: u32 = 2;

fn encode_map(
    numbering: &Numbering<'_>,
    field: &FieldDescriptor,
    key_kind: FieldKind,
    value: Option<&Value>,
    out: &mut Vec<u8>,
    drops: &mut EncodeDrops,
) {
    let Some(Value::Map(entries)) = value else {
        return;
    };

    for (key, value) in entries {
        if let (FieldKind::Message(index), Value::Message(inner)) = (field.kind, value)
            && !deliverable(numbering, index, inner)
        {
            drops.raw_entries += 1;
            continue;
        }

        let Some(key) = scalar(numbering, key_kind, Transform::key_of(field), key, drops) else {
            continue;
        };

        let mut entry = Vec::new();
        put_varint(&mut entry, u64::from(tag(MAP_KEY, key.wire_type())));
        key.put(&mut entry);
        encode_value(
            numbering,
            MAP_VALUE,
            field.kind,
            Transform::NONE,
            value,
            &mut entry,
            drops,
        );
        put_varint(out, u64::from(tag(field.number, WireType::LengthDelimited)));
        put_bytes(out, &entry);
    }
}

/// Runs after the fields are read, so only a field truly absent can fail as an entity id.
fn fill_masked_defaults(
    numbering: &Numbering<'_>,
    fields: &[FieldDescriptor],
    slots: &mut [Option<Value>],
) -> Result<(), DecodeError> {
    for (field, slot) in fields.iter().zip(slots.iter_mut()) {
        if slot.is_some() || field.number == 0 || !is_always_written(field) {
            continue;
        }
        let wire_zero = default_value(field.kind);
        *slot = Some(Transform::of(field).invert(numbering, field.number, wire_zero)?);
    }

    Ok(())
}

/// False when the wire type does not fit the field, so the caller keeps it as unknown.
fn merge_field(
    numbering: &Numbering<'_>,
    fields: &[FieldDescriptor],
    index: usize,
    wire_type: WireType,
    slots: &mut [Option<Value>],
    reader: &mut Reader<'_>,
) -> Result<bool, DecodeError> {
    let field = &fields[index];
    let expected = wire_type_of_kind(field.kind);
    let transform = Transform::of(field);
    match field.rule {
        FieldRule::Repeated => {
            let packed = wire_type == WireType::LengthDelimited && expected != wire_type;
            if !packed && wire_type != expected {
                return Ok(false);
            }

            if !matches!(slots[index], Some(Value::List(_))) {
                slots[index] = Some(Value::List(Vec::new()));
            }

            let Some(Value::List(items)) = &mut slots[index] else {
                unreachable!("the slot was just made a list");
            };

            if packed {
                let mut packed = reader.packed()?;
                while !packed.is_empty() {
                    items.push(read_value(
                        numbering,
                        field.number,
                        field.kind,
                        transform,
                        &mut packed,
                    )?);
                }
            } else {
                items.push(read_value(
                    numbering,
                    field.number,
                    field.kind,
                    transform,
                    reader,
                )?);
            }
        }
        FieldRule::Map { key } => {
            if wire_type != WireType::LengthDelimited {
                return Ok(false);
            }

            let (key, value) = read_map_entry(numbering, field, key, reader)?;
            if !matches!(slots[index], Some(Value::Map(_))) {
                slots[index] = Some(Value::Map(Vec::new()));
            }

            let Some(Value::Map(entries)) = &mut slots[index] else {
                unreachable!("the slot was just made a map");
            };

            entries.push((key, value));
        }
        FieldRule::Implicit | FieldRule::Optional => {
            if wire_type != expected {
                return Ok(false);
            }

            match (field.kind, &mut slots[index]) {
                (FieldKind::Message(message), Some(Value::Message(existing))) => {
                    merge_dynamic(numbering, message, existing, &mut reader.nested()?)?;
                }
                (kind, slot) => {
                    *slot = Some(read_value(
                        numbering,
                        field.number,
                        kind,
                        transform,
                        reader,
                    )?)
                }
            }

            clear_oneof_siblings(fields, index, slots);
        }
    }

    Ok(true)
}

/// A key projection that hashes, so kinds proto forbids as map keys never collapse.
#[derive(PartialEq, Eq, Hash)]
enum MapKey<'v> {
    I32(i32),
    I64(i64),
    U32(u32),
    U64(u64),
    Bool(bool),
    String(&'v str),
    Unhashable(usize),
}

impl<'v> MapKey<'v> {
    fn of(key: &'v Value, position: usize) -> Self {
        match *key {
            Value::I32(key) => Self::I32(key),
            Value::I64(key) => Self::I64(key),
            Value::U32(key) => Self::U32(key),
            Value::U64(key) => Self::U64(key),
            Value::Bool(key) => Self::Bool(key),
            Value::String(ref key) => Self::String(key),
            _ => Self::Unhashable(position),
        }
    }
}

/// A repeated key keeps its first position and its last value, as proto's last-one-wins says.
fn keep_last_map_values(fields: &[FieldDescriptor], slots: &mut [Option<Value>]) {
    for (field, slot) in fields.iter().zip(slots.iter_mut()) {
        if let (FieldRule::Map { .. }, Some(Value::Map(entries))) = (field.rule, slot) {
            dedup_map_entries(entries);
        }
    }
}

fn dedup_map_entries(entries: &mut Vec<(Value, Value)>) {
    let mut first_of = Vec::with_capacity(entries.len());
    let mut first_seen = HashMap::with_capacity(entries.len());
    for (position, (key, _)) in entries.iter().enumerate() {
        let first = *first_seen
            .entry(MapKey::of(key, position))
            .or_insert(position);
        first_of.push(first);
    }

    drop(first_seen);
    for (position, &first) in first_of.iter().enumerate() {
        if first != position {
            let (earlier, rest) = entries.split_at_mut(position);
            std::mem::swap(&mut earlier[first].1, &mut rest[0].1);
        }
    }

    let mut position = 0;
    entries.retain(|_| {
        let kept = first_of[position] == position;
        position += 1;

        kept
    });
}

fn clear_oneof_siblings(fields: &[FieldDescriptor], index: usize, slots: &mut [Option<Value>]) {
    let Some(oneof) = fields[index].oneof else {
        return;
    };

    for (sibling, field) in fields.iter().enumerate() {
        if sibling != index && field.oneof == Some(oneof) {
            slots[sibling] = None;
        }
    }
}

fn read_map_entry(
    numbering: &Numbering<'_>,
    field: &FieldDescriptor,
    key_kind: FieldKind,
    reader: &mut Reader<'_>,
) -> Result<(Value, Value), DecodeError> {
    let mut entry = reader.nested()?;
    let mut key = None;
    let mut value = None;
    while !entry.is_empty() {
        let tag = entry.read_tag()?;
        let wire_type = wire_type_of(tag);

        match tag_field(tag) {
            MAP_KEY if wire_type == wire_type_of_kind(key_kind) => {
                let transform = Transform::key_of(field);
                key = Some(read_value(
                    numbering,
                    field.number,
                    key_kind,
                    transform,
                    &mut entry,
                )?);
            }
            MAP_VALUE if wire_type == wire_type_of_kind(field.kind) => {
                let transform = Transform::NONE;
                value = Some(read_value(
                    numbering,
                    field.number,
                    field.kind,
                    transform,
                    &mut entry,
                )?);
            }
            _ => entry.skip(tag)?,
        }
    }

    let key = key.unwrap_or_else(|| default_value(key_kind));
    let value = value.unwrap_or_else(|| default_value(field.kind));

    Ok((key, value))
}

fn read_value(
    numbering: &Numbering<'_>,
    number: u32,
    kind: FieldKind,
    transform: Transform,
    reader: &mut Reader<'_>,
) -> Result<Value, DecodeError> {
    use FieldKind as K;
    let value = match kind {
        K::Double => Value::F64(f64::from_bits(reader.read_fixed64()?)),
        K::Float => Value::F32(f32::from_bits(reader.read_fixed32()?)),
        K::Int32 => Value::I32(reader.read_varint()? as i32),
        K::Int64 => Value::I64(reader.read_varint()? as i64),
        K::UInt32 => Value::U32(reader.read_varint()? as u32),
        K::UInt64 => Value::U64(reader.read_varint()?),
        K::SInt32 => Value::I32(unzigzag32(reader.read_varint()? as u32)),
        K::SInt64 => Value::I64(unzigzag64(reader.read_varint()?)),
        K::Fixed32 => Value::U32(reader.read_fixed32()?),
        K::Fixed64 => Value::U64(reader.read_fixed64()?),
        K::SFixed32 => Value::I32(reader.read_fixed32()? as i32),
        K::SFixed64 => Value::I64(reader.read_fixed64()? as i64),
        K::Bool => Value::Bool(reader.read_varint()? != 0),
        K::Enum(_) => Value::Enum(reader.read_varint()? as i32),
        K::String => Value::String(reader.read_string(number)?.to_owned()),
        K::Bytes => Value::Bytes(reader.read_bytes()?.to_vec()),
        K::Message(message) => {
            let mut inner = DynamicMessage::default();
            merge_dynamic(numbering, message, &mut inner, &mut reader.nested()?)?;

            Value::Message(Box::new(inner))
        }
    };

    if transform.is_identity() {
        return Ok(value);
    }

    transform.invert(numbering, number, value)
}

/// One version's live overrides, generated as a `static` in each version crate.
pub struct RemapState {
    /// One per message: true takes the reflective path.
    gates: &'static [AtomicBool],
    published: AtomicBool,
    current: RwLock<Option<Arc<LoadedSchema>>>,
}

/// A replacement numbering for one version: remapped, or loaded at runtime.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedSchema {
    pub set: DescriptorSet,
    /// Message index to cmd id, overriding the compiled table.
    pub cmd_ids: Vec<(u32, u16)>,
}

/// An operator's override of one field's wire number, by base proto names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldRemap<'a> {
    pub message: &'a str,
    pub field: &'a str,
    pub number: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RemapError {
    #[error("no message {0}")]
    UnknownMessage(String),
    #[error("no field {0}")]
    UnknownField(String),
    #[error("{0} is not in this version")]
    FieldAbsent(String),
    #[error("{message} would use number {number} twice")]
    DuplicateNumber { message: String, number: u32 },
}

impl RemapState {
    pub const fn new(gates: &'static [AtomicBool]) -> Self {
        Self {
            gates,
            published: AtomicBool::new(false),
            current: RwLock::new(None),
        }
    }

    /// One relaxed load.
    ///
    /// What every generated encode and merge checks first.
    pub fn is_remapped(&self, message: u32) -> bool {
        self.gates
            .get(message as usize)
            .is_some_and(|gate| gate.load(Ordering::Relaxed))
    }

    /// One relaxed load while nothing is published, so decode can check it per packet.
    pub fn current(&self) -> Option<Arc<LoadedSchema>> {
        if !self.published.load(Ordering::Relaxed) {
            return None;
        }
        self.current
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Publishes a whole replacement and the messages it changes, as one snapshot.
    pub fn publish(&self, schema: Arc<LoadedSchema>, changed: &[u32]) {
        let mut current = self.current.write().unwrap_or_else(PoisonError::into_inner);
        *current = Some(schema);
        self.published.store(true, Ordering::Relaxed);

        // Gates open after the schema lands; a racing `clear` or stale `published` reads None.
        for &message in changed {
            if let Some(gate) = self.gates.get(message as usize) {
                gate.store(true, Ordering::Relaxed);
            }
        }
    }

    pub fn clear(&self) {
        let mut current = self.current.write().unwrap_or_else(PoisonError::into_inner);
        for gate in self.gates {
            gate.store(false, Ordering::Relaxed);
        }

        self.published.store(false, Ordering::Relaxed);
        *current = None;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::*;
    use crate::mask::MaskStep;

    const OUTER: u32 = 0;
    const INNER: u32 = 1;
    const TARGET: u32 = 2;
    const ENTRY: u32 = 3;
    const HOLDER: u32 = 4;
    const OUTER_FIELDS: usize = 13;
    const OUTER_REMOVED: usize = 8;

    fn field(name: &'static str, number: u32, kind: FieldKind, rule: FieldRule) -> FieldDescriptor {
        FieldDescriptor {
            name: Cow::Borrowed(name),
            alts: Cow::Borrowed(&[]),
            number,
            kind,
            rule,
            oneof: None,
            mask: None,
            entity_id: false,
            payload: None,
        }
    }

    fn message(name: &'static str, fields: Vec<FieldDescriptor>) -> MessageDescriptor {
        MessageDescriptor {
            name: Cow::Borrowed(name),
            command: None,
            shared: false,
            fields: Cow::Owned(fields),
        }
    }

    fn set() -> DescriptorSet {
        use FieldKind as K;
        use FieldRule as R;
        let outer = vec![
            field("seq", 1, K::UInt32, R::Implicit),
            field("name", 2, K::String, R::Implicit),
            field("tags", 3, K::UInt32, R::Repeated),
            field("inner", 4, K::Message(INNER), R::Implicit),
            FieldDescriptor {
                entity_id: true,
                ..field("target_id", 5, K::UInt32, R::Implicit)
            },
            FieldDescriptor {
                mask: Some(Mask::new(&[MaskStep::Xor(49009), MaskStep::Sub(34315)])),
                ..field("token", 6, K::UInt32, R::Implicit)
            },
            field("kind", 7, K::Enum(0), R::Implicit),
            field("props", 8, K::Float, R::Map { key: K::UInt32 }),
            field("removed", 0, K::Int32, R::Implicit),
            field("level", 9, K::Int32, R::Optional),
            field("children", 10, K::Message(INNER), R::Repeated),
            FieldDescriptor {
                oneof: Some(0),
                ..field("a", 11, K::Int64, R::Implicit)
            },
            FieldDescriptor {
                oneof: Some(0),
                ..field("b", 12, K::String, R::Implicit)
            },
        ];
        let inner = vec![
            field("value", 1, K::SInt32, R::Implicit),
            field("ratio", 2, K::Double, R::Implicit),
            field("flag", 3, K::Bool, R::Implicit),
        ];
        let target = vec![FieldDescriptor {
            entity_id: true,
            mask: Some(Mask::new(&[MaskStep::Sub(6)])),
            ..field("entity_id", 1, K::UInt32, R::Implicit)
        }];

        let entry = vec![
            FieldDescriptor {
                payload: Some(PayloadDescriptor {
                    selector: 1,
                    messages: Cow::Borrowed(&[(1, INNER)]),
                }),
                ..field("data", 1, K::Bytes, R::Implicit)
            },
            field("argument", 2, K::Enum(1), R::Implicit),
            field("forward", 3, K::UInt32, R::Implicit),
        ];
        let holder = vec![
            field("entries", 1, K::Message(ENTRY), R::Repeated),
            field("last", 2, K::Message(ENTRY), R::Implicit),
            field("by_id", 3, K::Message(ENTRY), R::Map { key: K::UInt32 }),
        ];

        DescriptorSet {
            messages: Cow::Owned(vec![
                message("Outer", outer),
                message("Inner", inner),
                message("Target", target),
                message("Entry", entry),
                message("Holder", holder),
            ]),
            enums: Cow::Owned(vec![
                EnumDescriptor {
                    name: Cow::Borrowed("Kind"),
                    values: Cow::Borrowed(&[]),
                },
                EnumDescriptor {
                    name: Cow::Borrowed("Argument"),
                    values: Cow::Borrowed(&[]),
                },
            ]),
        }
    }

    fn base(set: &DescriptorSet) -> Numbering<'_> {
        Numbering { set, entity_id_shift: None, origin: 0 }
    }

    fn inner(value: i32, flag: bool) -> Value {
        let fields = vec![
            Some(Value::I32(value)),
            None,
            flag.then_some(Value::Bool(true)),
        ];
        Value::Message(Box::new(DynamicMessage { fields, ..Default::default() }))
    }

    fn outer() -> DynamicMessage {
        let mut fields = vec![None; OUTER_FIELDS];
        fields[0] = Some(Value::U32(150));
        fields[1] = Some(Value::String("hi".into()));
        fields[2] = Some(Value::List(vec![Value::U32(1), Value::U32(300)]));
        fields[3] = Some(inner(-1, true));
        fields[4] = Some(Value::U32(0x0800_0001));
        fields[5] = Some(Value::U32(1000));
        fields[6] = Some(Value::Enum(2));
        fields[7] = Some(Value::Map(vec![(Value::U32(7), Value::F32(1.0))]));
        fields[9] = Some(Value::I32(0));
        fields[10] = Some(Value::List(vec![inner(1, false)]));
        fields[11] = Some(Value::I64(-2));

        DynamicMessage { fields, unknown_fields: UnknownFields::default() }
    }

    // One row per field of `outer()` in field order; `token` is 1000 masked to 13966.
    const OUTER_GOLDEN_ROWS: &[&[u8]] = &[
        &[0x08, 0x96, 0x01],
        &[0x12, 0x02, b'h', b'i'],
        &[0x1a, 0x03, 0x01, 0xac, 0x02],
        &[0x22, 0x04, 0x08, 0x01, 0x18, 0x01],
        &[0x28, 0x81, 0x80, 0x80, 0x40],
        &[0x30, 0x8e, 0x6d],
        &[0x38, 0x02],
        &[0x42, 0x07, 0x08, 0x07, 0x15, 0x00, 0x00, 0x80, 0x3f],
        &[0x48, 0x00],
        &[0x52, 0x02, 0x08, 0x02],
        &[
            0x58, 0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01,
        ],
    ];

    fn encode(n: &Numbering<'_>, index: u32, m: &DynamicMessage) -> Vec<u8> {
        encode_counting(n, index, m).0
    }

    fn encode_counting(
        n: &Numbering<'_>,
        index: u32,
        m: &DynamicMessage,
    ) -> (Vec<u8>, EncodeDrops) {
        let mut out = Vec::new();
        let drops = encode_dynamic(n, index, m, &mut out);
        assert_eq!(encoded_len_dynamic(n, index, m), out.len());

        (out, drops)
    }

    fn merge(n: &Numbering<'_>, index: u32, bytes: &[u8]) -> Result<DynamicMessage, DecodeError> {
        let mut m = DynamicMessage::default();
        merge_dynamic(n, index, &mut m, &mut Reader::new(bytes))?;

        Ok(m)
    }

    #[test]
    fn dynamic_encode_matches_hand_built_golden_bytes() {
        let set = set();
        let mut m = outer();
        m.fields[OUTER_REMOVED] = Some(Value::I32(9));
        assert_eq!(encode(&base(&set), OUTER, &m), OUTER_GOLDEN_ROWS.concat());
    }

    #[test]
    fn dynamic_merge_reads_what_dynamic_encode_wrote() {
        let set = set();
        let n = base(&set);
        assert_eq!(merge(&n, OUTER, &encode(&n, OUTER, &outer())), Ok(outer()));

        let mut unpacked = OUTER_GOLDEN_ROWS.concat();
        unpacked.extend([0x18, 0x05, 0x62, 0x01, b'x']);
        let merged = merge(&n, OUTER, &unpacked).unwrap();
        let tags = vec![Value::U32(1), Value::U32(300), Value::U32(5)];
        assert_eq!(merged.fields[2], Some(Value::List(tags)));
        assert_eq!(merged.fields[11], None, "b replaced a in the oneof");
        assert_eq!(merged.fields[12], Some(Value::String("x".into())));

        let empty = merge(&n, OUTER, &[]).unwrap();
        assert_eq!(
            empty.fields[5],
            Some(Value::U32(14714)),
            "absent token reads as decode(0)"
        );
        assert_eq!(empty.fields.iter().flatten().count(), 1);
    }

    #[test]
    fn absent_number_is_neither_written_nor_read() {
        let mut set = set();
        set.messages.to_mut()[0].fields.to_mut()[0].number = 0;
        let n = base(&set);
        let mut m = DynamicMessage {
            fields: vec![None; OUTER_FIELDS],
            ..Default::default()
        };

        m.fields[0] = Some(Value::U32(150));
        assert_eq!(
            encode(&n, OUTER, &m),
            encode(&n, OUTER, &DynamicMessage::default())
        );

        let merged = merge(&n, OUTER, &[0x08, 0x96, 0x01, 0x10, 0x01]).unwrap();
        assert_eq!(merged.fields[0], None);
        let unknown: Vec<_> = merged
            .unknown_fields
            .iter()
            .map(|field| field.field)
            .collect();
        assert_eq!(
            unknown,
            [1, 2],
            "a varint on the string field is unknown too"
        );
    }

    fn v21(set: &DescriptorSet) -> Numbering<'_> {
        Numbering { set, entity_id_shift: Some(21), origin: 21 }
    }

    fn target(id: u32) -> DynamicMessage {
        DynamicMessage {
            fields: vec![Some(Value::U32(id))],
            ..Default::default()
        }
    }

    #[test]
    fn dynamic_encode_shifts_the_entity_id_before_masking() {
        let set = set();
        let v21 = v21(&set);

        // Sub(6) borrows into the category bits, so the two orders give different bytes.
        let wire = encode(&v21, TARGET, &target(0x0800_0001));
        assert_eq!(wire, [0x08, 0xfb, 0xff, 0x7f], "0x0020_0001 - 6");
        assert_eq!(merge(&v21, TARGET, &wire), Ok(target(0x0800_0001)));

        assert_eq!(
            encode(&v21, TARGET, &target(1 << 27 | 1 << 21)),
            [],
            "index too wide"
        );
        let category_32 = [0x08, 0x85, 0x80, 0x80, 0x80, 0x01];
        assert_eq!(
            merge(&v21, TARGET, &category_32),
            Err(DecodeError::InvalidEntityId { field: 1 })
        );
    }

    #[test]
    fn entity_id_that_does_not_fit_is_counted_in_the_returned_drops() {
        let set = set();
        let (wire, drops) = encode_counting(&v21(&set), TARGET, &target(1 << 27 | 1 << 21));
        assert_eq!(wire, []);
        let expected = EncodeDrops { raw_entries: 0, entity_ids: 1 };
        assert_eq!(drops, expected);
        let (_, drops) = encode_counting(&v21(&set), TARGET, &target(0x0800_0001));
        assert_eq!(drops, EncodeDrops::default());
    }

    fn inner_message(value: i32) -> DynamicMessage {
        DynamicMessage {
            fields: vec![Some(Value::I32(value)), None, None],
            ..Default::default()
        }
    }

    fn entry(argument: i32, origin: u16, body: PayloadBody) -> DynamicMessage {
        let payload = Value::Payload { argument, origin, body };
        DynamicMessage {
            fields: vec![Some(payload), None, None],
            ..Default::default()
        }
    }

    fn hit(value: i32) -> DynamicMessage {
        entry(1, 0, PayloadBody::Message(Box::new(inner_message(value))))
    }

    fn raw(argument: i32, origin: u16, bytes: &[u8]) -> DynamicMessage {
        entry(argument, origin, PayloadBody::Raw(bytes.to_vec()))
    }

    fn renumbered(numbers: &[u32]) -> DescriptorSet {
        let mut set = set();
        let fields = set.messages.to_mut()[ENTRY as usize].fields.to_mut();
        for (field, &number) in fields.iter_mut().zip(numbers) {
            field.number = number;
        }

        set
    }

    #[test]
    fn dynamic_payload_fields_are_written_in_field_order() {
        let set = set();
        let mut m = hit(-1);
        m.fields[2] = Some(Value::U32(3));
        let golden = [0x0a, 0x02, 0x08, 0x01, 0x10, 0x01, 0x18, 0x03];
        assert_eq!(encode(&base(&set), ENTRY, &m), golden);

        let set = renumbered(&[5, 1, 3]);
        let golden = [0x2a, 0x02, 0x08, 0x01, 0x08, 0x01, 0x18, 0x03];
        assert_eq!(encode(&v21(&set), ENTRY, &m), golden, "data still first");
    }

    #[test]
    fn empty_default_payload_writes_nothing() {
        let set = set();
        let n = base(&set);
        assert_eq!(encode(&n, ENTRY, &raw(0, 0, &[])), []);
        assert_eq!(encode(&n, ENTRY, &DynamicMessage::default()), []);
        assert!(is_default(&raw(0, 0, &[]).fields[0].clone().unwrap()));
        assert_eq!(encode(&n, ENTRY, &raw(5, 21, &[])), [0x10, 0x05]);
        let empty_hit = entry(1, 0, PayloadBody::Message(Box::default()));
        assert_eq!(encode(&n, ENTRY, &empty_hit), [0x10, 0x01]);
    }

    #[test]
    fn dynamic_merge_folds_the_selector_into_the_payload_in_either_order() {
        let set = set();
        let n = base(&set);
        assert_eq!(
            merge(&n, ENTRY, &[0x10, 0x01, 0x0a, 0x02, 0x08, 0x01]),
            Ok(hit(-1))
        );
        assert_eq!(
            merge(&n, ENTRY, &[0x0a, 0x02, 0x08, 0x01, 0x10, 0x01]),
            Ok(hit(-1))
        );

        let v21 = v21(&set);
        let unmapped = [0x0a, 0x01, 0xff, 0x10, 0x07];
        assert_eq!(merge(&v21, ENTRY, &unmapped), Ok(raw(7, 21, &[0xff])));
        assert_eq!(merge(&v21, ENTRY, &[0x10, 0x07]), Ok(raw(7, 0, &[])));
        assert!(merge(&v21, ENTRY, &[0x0a, 0x01, 0xff, 0x10, 0x01]).is_err());
    }

    fn holder(
        entries: Vec<DynamicMessage>,
        last: DynamicMessage,
        by_id: Vec<(u32, DynamicMessage)>,
    ) -> DynamicMessage {
        let message = |m| Value::Message(Box::new(m));
        let entries = entries.into_iter().map(message).collect();
        let by_id = by_id
            .into_iter()
            .map(|(key, m)| (Value::U32(key), message(m)))
            .collect();

        DynamicMessage {
            fields: vec![
                Some(Value::List(entries)),
                Some(message(last)),
                Some(Value::Map(by_id)),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn raw_payload_from_another_origin_is_left_out_and_counted() {
        let set = set();
        let m = holder(
            vec![raw(7, 98, &[1]), raw(7, 21, &[2]), raw(7, 98, &[])],
            raw(7, 98, &[3]),
            vec![(1, raw(7, 98, &[4])), (2, hit(1))],
        );
        let (wire, drops) = encode_counting(&v21(&set), HOLDER, &m);
        let golden = [
            &[0x0a, 0x05, 0x0a, 0x01, 0x02, 0x10, 0x07][..],
            &[0x0a, 0x02, 0x10, 0x07],
            &[
                0x1a, 0x0a, 0x08, 0x02, 0x12, 0x06, 0x0a, 0x02, 0x08, 0x02, 0x10, 0x01,
            ],
        ]
        .concat();
        assert_eq!(wire, golden);
        let expected = EncodeDrops { raw_entries: 3, entity_ids: 0 };
        assert_eq!(drops, expected);
        let (_, drops) = encode_counting(&base(&set), HOLDER, &m);
        assert_eq!(drops, EncodeDrops::default(), "base keeps every entry");
    }

    #[test]
    fn base_numbering_keeps_a_raw_payloads_origin() {
        let set = set();
        let n = base(&set);
        let with_origin = [
            0x0a, 0x01, 0x01, 0x10, 0x07, 0xf8, 0xff, 0xff, 0xff, 0x0f, 0x62,
        ];
        assert_eq!(encode(&n, ENTRY, &raw(7, 98, &[1])), with_origin);
        assert_eq!(merge(&n, ENTRY, &with_origin), Ok(raw(7, 98, &[1])));
        let mut mapped = with_origin;
        mapped[4] = 0x01;
        assert_eq!(
            merge(&n, ENTRY, &mapped),
            Ok(raw(1, 98, &[1])),
            "bytes in v98's numbering are not decoded as base"
        );
        assert_eq!(encode(&n, ENTRY, &raw(7, 0, &[1])), with_origin[..5]);
        assert_eq!(
            encode(&v21(&set), ENTRY, &raw(7, 21, &[1])),
            with_origin[..5],
            "versions never write it"
        );
    }

    #[test]
    fn absent_masked_entity_id_reads_as_the_unmasked_zero_or_fails_the_message() {
        let mut set = set();
        assert_eq!(merge(&v21(&set), TARGET, &[]), Ok(target(6)));

        let field = &mut set.messages.to_mut()[TARGET as usize].fields.to_mut()[0];
        field.mask = Some(Mask::new(&[MaskStep::Add(5)]));
        let v21 = v21(&set);
        assert_eq!(
            merge(&v21, TARGET, &[]),
            Err(DecodeError::InvalidEntityId { field: 1 }),
            "decode(0) wraps to a category above 31"
        );
        assert_eq!(merge(&v21, TARGET, &[0x08, 0x05]), Ok(target(0)));
    }

    #[test]
    fn repeated_map_key_keeps_the_last_value_at_the_first_position() {
        let set = set();
        let n = base(&set);
        let entry = |key: u8, value: u8| [0x42, 0x07, 0x08, key, 0x15, 0x00, 0x00, value, 0x3f];
        let bytes = [entry(7, 0x80), entry(9, 0x80), entry(7, 0x00)].concat();
        let merged = merge(&n, OUTER, &bytes).unwrap();
        let props = vec![
            (Value::U32(7), Value::F32(0.5)),
            (Value::U32(9), Value::F32(1.0)),
        ];
        assert_eq!(merged.fields[7], Some(Value::Map(props)));
    }

    #[test]
    fn negative_zero_float_is_not_a_default_value() {
        let set = set();
        let n = base(&set);
        let ratio = |ratio| DynamicMessage {
            fields: vec![None, Some(Value::F64(ratio)), None],
            ..Default::default()
        };
        assert_eq!(encode(&n, INNER, &ratio(0.0)), []);
        assert_eq!(
            encode(&n, INNER, &ratio(-0.0)),
            [0x11, 0, 0, 0, 0, 0, 0, 0, 0x80]
        );
    }

    #[test]
    fn publish_switches_only_the_changed_messages_to_the_reflective_path() {
        static GATES: [AtomicBool; 3] = [const { AtomicBool::new(false) }; 3];
        static REMAP: RemapState = RemapState::new(&GATES);
        assert!(REMAP.current().is_none());

        let schema = Arc::new(LoadedSchema { set: set(), cmd_ids: vec![(OUTER, 2401)] });
        REMAP.publish(schema.clone(), &[INNER]);
        assert!(!REMAP.is_remapped(OUTER));
        assert!(REMAP.is_remapped(INNER));
        assert!(!REMAP.is_remapped(TARGET));
        assert!(!REMAP.is_remapped(99));
        assert_eq!(REMAP.current(), Some(schema));
    }

    #[test]
    fn publish_without_changed_messages_still_exposes_the_schema() {
        static GATES: [AtomicBool; 3] = [const { AtomicBool::new(false) }; 3];
        static REMAP: RemapState = RemapState::new(&GATES);

        let schema = Arc::new(LoadedSchema { set: set(), cmd_ids: vec![(TARGET, 2402)] });
        REMAP.publish(schema.clone(), &[]);
        assert!((0..3).all(|message| !REMAP.is_remapped(message)));
        assert_eq!(REMAP.current(), Some(schema));
    }

    #[test]
    fn clear_returns_every_message_to_the_compiled_path() {
        static GATES: [AtomicBool; 3] = [const { AtomicBool::new(false) }; 3];
        static REMAP: RemapState = RemapState::new(&GATES);

        let schema = Arc::new(LoadedSchema { set: set(), cmd_ids: Vec::new() });
        REMAP.publish(schema, &[OUTER, TARGET]);
        REMAP.clear();
        assert!((0..3).all(|message| !REMAP.is_remapped(message)));
        assert!(REMAP.current().is_none());
    }
}
