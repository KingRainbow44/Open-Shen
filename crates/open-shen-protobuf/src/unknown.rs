use crate::encode::{bytes_len, put_bytes, put_fixed32, put_fixed64, put_varint, varint_len};
use crate::wire::{WireType, tag};

#[derive(Clone, Debug, Default, PartialEq)]
// Boxed so the slot stays one pointer wide in every generated struct.
#[allow(clippy::box_collection)]
pub struct UnknownFields(Option<Box<Vec<UnknownField>>>);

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
        self.0.as_deref().into_iter().flatten()
    }

    pub fn push(&mut self, field: UnknownField) {
        self.0.get_or_insert_default().push(field);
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
    fn unknown_fields_re_encode_to_their_original_bytes() {
        let unknown = capture(&EVERY_WIRE_TYPE_ROWS.concat());
        let mut out = Vec::new();
        unknown.encode(&mut out);
        assert_eq!(out, EVERY_WIRE_TYPE_ROWS.concat());
        assert_eq!(unknown.encoded_len(), out.len());
    }
}
