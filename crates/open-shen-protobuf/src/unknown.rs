use crate::decode::Reader;
use crate::encode::{bytes_len, put_bytes, put_fixed32, put_fixed64, put_varint, varint_len};
use crate::error::DecodeError;
use crate::wire::{CARRIER_FIELD, WireType, tag};

/// Boxed so the slot stays one pointer wide in every generated struct.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnknownFields(Option<Box<Captured>>);

#[derive(Clone, Debug, Default, PartialEq)]
struct Captured {
    /// The version whose numbering the fields are in; 0 is base or a single numbering.
    origin: u16,
    fields: Vec<UnknownField>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UnknownField {
    pub field: u32,
    pub value: UnknownValue,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UnknownValue {
    Varint(u64),
    Fixed64(u64),
    LengthDelimited(Vec<u8>),
    Fixed32(u32),
}

impl UnknownFields {
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn iter(&self) -> impl Iterator<Item = &UnknownField> {
        self.0.iter().flat_map(|captured| &captured.fields)
    }

    pub fn push(&mut self, field: UnknownField) {
        self.0.get_or_insert_default().fields.push(field);
    }

    pub fn origin(&self) -> u16 {
        self.0.as_ref().map_or(0, |captured| captured.origin)
    }

    /// Marks every captured field as numbered by version `origin`; an empty set stays empty.
    pub fn set_origin(&mut self, origin: u16) {
        if let Some(captured) = &mut self.0 {
            captured.origin = origin;
        }
    }

    /// Writes the fields only for the version that numbered them.
    pub fn encode_for(&self, origin: u16, out: &mut Vec<u8>) {
        if self.numbered_by(origin) {
            self.encode(out);
        }
    }

    pub fn encoded_len_for(&self, origin: u16) -> usize {
        if self.numbered_by(origin) {
            self.encoded_len()
        } else {
            0
        }
    }

    /// `CARRIER_FIELD` holding the origin then the fields; nothing for base-numbered fields.
    pub fn encode_carried(&self, out: &mut Vec<u8>) {
        let origin = self.origin();
        if origin == 0 {
            return;
        }

        put_varint(
            out,
            u64::from(tag(CARRIER_FIELD, WireType::LengthDelimited)),
        );
        put_varint(out, self.carried_body_len() as u64);
        put_varint(out, u64::from(origin));
        self.encode(out);
    }

    pub fn carried_len(&self) -> usize {
        if self.origin() == 0 {
            return 0;
        }
        varint_len(u64::from(tag(CARRIER_FIELD, WireType::LengthDelimited)))
            + bytes_len(self.carried_body_len())
    }

    /// Reads a `CARRIER_FIELD` value into the set and takes its origin.
    pub fn merge_carried(&mut self, r: &mut Reader<'_>) -> Result<(), DecodeError> {
        let mut body = r.nested()?;
        let origin = body.read_varint()?;
        let origin = u16::try_from(origin).map_err(|_| DecodeError::InvalidOrigin { origin })?;
        while !body.is_empty() {
            let tag = body.read_tag()?;
            body.read_unknown(tag, self)?;
        }
        self.set_origin(origin);

        Ok(())
    }

    fn numbered_by(&self, origin: u16) -> bool {
        origin != 0 && self.origin() == origin
    }

    fn carried_body_len(&self) -> usize {
        varint_len(u64::from(self.origin())) + self.encoded_len()
    }

    /// Wire order, original field numbers.
    pub fn encode(&self, out: &mut Vec<u8>) {
        for field in self.iter() {
            let wire_type = field.value.wire_type();
            put_varint(out, u64::from(tag(field.field, wire_type)));
            match &field.value {
                UnknownValue::Varint(value) => put_varint(out, *value),
                UnknownValue::Fixed64(value) => put_fixed64(out, *value),
                UnknownValue::LengthDelimited(bytes) => put_bytes(out, bytes),
                UnknownValue::Fixed32(value) => put_fixed32(out, *value),
            }
        }
    }

    pub fn encoded_len(&self) -> usize {
        let mut len = 0;
        for field in self.iter() {
            len += varint_len(u64::from(tag(field.field, field.value.wire_type())));
            len += match &field.value {
                UnknownValue::Varint(value) => varint_len(*value),
                UnknownValue::Fixed64(_) => 8,
                UnknownValue::LengthDelimited(bytes) => bytes_len(bytes.len()),
                UnknownValue::Fixed32(_) => 4,
            };
        }
        len
    }
}

impl UnknownValue {
    pub(crate) const fn wire_type(&self) -> WireType {
        match self {
            Self::Varint(_) => WireType::Varint,
            Self::Fixed64(_) => WireType::Fixed64,
            Self::LengthDelimited(_) => WireType::LengthDelimited,
            Self::Fixed32(_) => WireType::Fixed32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::Reader;

    // Fields 986 varint, 2 fixed64, 3 length-delimited, 4 fixed32.
    const EVERY_WIRE_TYPE_ROWS: &[&[u8]] = &[
        &[0xd0, 0x3d, 0x96, 0x01],
        &[0x11, 1, 2, 3, 4, 5, 6, 7, 8],
        &[0x1a, 0x02, 0xbe, 0xef],
        &[0x25, 9, 8, 7, 6],
    ];

    fn capture(bytes: &[u8]) -> UnknownFields {
        let mut unknown = UnknownFields::default();
        let mut reader = Reader::new(bytes);
        while !reader.is_empty() {
            let tag = reader.read_tag().unwrap();
            reader.read_unknown(tag, &mut unknown).unwrap();
        }
        unknown
    }

    #[test]
    fn unknown_fields_capture_every_wire_type_with_its_raw_value() {
        let captured: Vec<_> = capture(&EVERY_WIRE_TYPE_ROWS.concat())
            .iter()
            .cloned()
            .collect();
        assert_eq!(
            captured,
            [
                UnknownField {
                    field: 986,
                    value: UnknownValue::Varint(150)
                },
                UnknownField {
                    field: 2,
                    value: UnknownValue::Fixed64(0x0807_0605_0403_0201)
                },
                UnknownField {
                    field: 3,
                    value: UnknownValue::LengthDelimited(vec![0xbe, 0xef])
                },
                UnknownField {
                    field: 4,
                    value: UnknownValue::Fixed32(0x0607_0809)
                },
            ]
        );
    }

    #[test]
    fn unknown_fields_allocate_nothing_until_the_first_capture() {
        let mut unknown = UnknownFields::default();
        assert!(unknown.0.is_none());
        assert!(unknown.is_empty());
        assert_eq!(size_of::<UnknownFields>(), size_of::<usize>());
        unknown.push(UnknownField {
            field: 1,
            value: UnknownValue::Varint(0),
        });
        assert!(!unknown.is_empty());
        assert_eq!(unknown.iter().count(), 1);
    }

    #[test]
    fn unknown_fields_are_written_only_for_the_version_that_numbered_them() {
        let mut unknown = capture(&EVERY_WIRE_TYPE_ROWS.concat());
        unknown.set_origin(72);
        assert_eq!(unknown.origin(), 72);

        let mut out = Vec::new();
        unknown.encode_for(72, &mut out);
        assert_eq!(out, EVERY_WIRE_TYPE_ROWS.concat());
        assert_eq!(unknown.encoded_len_for(72), out.len());
        let mut other = Vec::new();
        unknown.encode_for(70, &mut other);
        assert!(other.is_empty());
        assert_eq!(unknown.encoded_len_for(70), 0);
    }

    #[test]
    fn an_empty_set_takes_no_origin_and_base_fields_reach_no_version() {
        let mut empty = UnknownFields::default();
        empty.set_origin(72);
        assert!(empty.0.is_none());
        assert_eq!(empty.origin(), 0);

        let base = capture(&EVERY_WIRE_TYPE_ROWS.concat());
        let mut out = Vec::new();
        base.encode_for(0, &mut out);
        base.encode_carried(&mut out);
        assert!(out.is_empty());
        assert_eq!(base.encoded_len_for(0) + base.carried_len(), 0);
    }

    #[test]
    fn carried_unknown_fields_come_back_with_their_origin() {
        let mut unknown = capture(&EVERY_WIRE_TYPE_ROWS.concat());
        unknown.set_origin(72);
        let mut out = Vec::new();
        unknown.encode_carried(&mut out);
        assert_eq!(unknown.carried_len(), out.len());

        let mut reader = Reader::new(&out);
        assert_eq!(
            reader.read_tag().unwrap(),
            tag(CARRIER_FIELD, WireType::LengthDelimited)
        );
        let mut back = UnknownFields::default();
        back.merge_carried(&mut reader).unwrap();
        assert!(reader.is_empty());
        assert_eq!(back, unknown);
    }

    #[test]
    fn a_carried_origin_past_16_bits_fails_the_decode() {
        let mut body = Vec::new();
        put_varint(&mut body, 70_000);
        let mut out = Vec::new();
        put_bytes(&mut out, &body);
        let result = UnknownFields::default().merge_carried(&mut Reader::new(&out));
        assert_eq!(result, Err(DecodeError::InvalidOrigin { origin: 70_000 }));
    }

    #[test]
    fn unknown_fields_re_encode_to_their_original_bytes() {
        let unknown = capture(&EVERY_WIRE_TYPE_ROWS.concat());
        let mut out = Vec::new();
        unknown.encode(&mut out);
        assert_eq!(out, EVERY_WIRE_TYPE_ROWS.concat());
        assert_eq!(unknown.encoded_len(), out.len());
    }
}
