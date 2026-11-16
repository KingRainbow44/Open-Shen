use crate::error::DecodeError;
use crate::unknown::{UnknownField, UnknownFields, UnknownValue};
use crate::wire::{self, MAX_FIELD_NUMBER, RECURSION_LIMIT, WireType};

pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
    depth: u32,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self {
            buf,
            pos: 0,
            depth: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pos >= self.buf.len()
    }

    pub fn offset(&self) -> usize {
        self.pos
    }

    /// The unread rest of the buffer; a payload decodes from it at its nested reader's depth.
    pub fn remaining(&self) -> &'a [u8] {
        &self.buf[self.pos.min(self.buf.len())..]
    }

    /// Validated raw tag: field number in 1..=MAX_FIELD_NUMBER, wire type known, not a group.
    pub fn read_tag(&mut self) -> Result<u32, DecodeError> {
        let offset = self.pos;
        let raw = self.read_varint()?;
        let field = raw >> 3;
        if field == 0 || field > u64::from(MAX_FIELD_NUMBER) {
            return Err(DecodeError::InvalidFieldNumber { offset });
        }
        let bits = (raw & 7) as u8;
        match WireType::from_bits(bits) {
            None => Err(DecodeError::InvalidWireType {
                wire_type: bits,
                offset,
            }),
            Some(WireType::StartGroup | WireType::EndGroup) => Err(DecodeError::Group {
                field: field as u32,
            }),
            Some(_) => Ok(raw as u32),
        }
    }

    pub fn read_varint(&mut self) -> Result<u64, DecodeError> {
        let offset = self.pos;
        let mut value = 0;
        for index in 0..10 {
            let Some(&byte) = self.buf.get(self.pos) else {
                return Err(DecodeError::Truncated { offset });
            };
            self.pos += 1;
            // The tenth byte holds bit 63 only; anything more is an eleventh byte or overflow.
            if index == 9 && byte > 0x01 {
                return Err(DecodeError::VarintOverflow { offset });
            }
            value |= u64::from(byte & 0x7f) << (7 * index);
            if byte < 0x80 {
                return Ok(value);
            }
        }
        Err(DecodeError::VarintOverflow { offset })
    }

    pub fn read_fixed32(&mut self) -> Result<u32, DecodeError> {
        let bytes = self.take(4, self.pos)?;
        Ok(u32::from_le_bytes(
            bytes.try_into().expect("take returned 4 bytes"),
        ))
    }

    pub fn read_fixed64(&mut self) -> Result<u64, DecodeError> {
        let bytes = self.take(8, self.pos)?;
        Ok(u64::from_le_bytes(
            bytes.try_into().expect("take returned 8 bytes"),
        ))
    }

    pub fn read_bytes(&mut self) -> Result<&'a [u8], DecodeError> {
        let offset = self.pos;
        let len = self.read_varint()?;
        let len = usize::try_from(len).map_err(|_| DecodeError::Truncated { offset })?;
        self.take(len, offset)
    }

    pub fn read_string(&mut self, field: u32) -> Result<&'a str, DecodeError> {
        let bytes = self.read_bytes()?;
        std::str::from_utf8(bytes).map_err(|_| DecodeError::InvalidUtf8 { field })
    }

    /// Length-delimited sub-reader one level deeper; fails past RECURSION_LIMIT.
    pub fn nested(&mut self) -> Result<Reader<'a>, DecodeError> {
        if self.depth >= RECURSION_LIMIT {
            return Err(DecodeError::RecursionLimit {
                limit: RECURSION_LIMIT,
            });
        }
        let buf = self.read_bytes()?;
        Ok(Reader {
            buf,
            pos: 0,
            depth: self.depth + 1,
        })
    }

    /// Length-delimited sub-reader at the same depth, for packed repeated scalars.
    pub fn packed(&mut self) -> Result<Reader<'a>, DecodeError> {
        let buf = self.read_bytes()?;
        Ok(Reader {
            buf,
            pos: 0,
            depth: self.depth,
        })
    }

    pub fn skip(&mut self, tag: u32) -> Result<(), DecodeError> {
        self.read_value(tag).map(drop)
    }

    pub fn read_unknown(&mut self, tag: u32, into: &mut UnknownFields) -> Result<(), DecodeError> {
        let value = self.read_value(tag)?;
        into.push(UnknownField {
            field: wire::tag_field(tag),
            value,
        });
        Ok(())
    }

    fn read_value(&mut self, tag: u32) -> Result<UnknownValue, DecodeError> {
        let bits = (tag & 7) as u8;
        match WireType::from_bits(bits) {
            Some(WireType::Varint) => self.read_varint().map(UnknownValue::Varint),
            Some(WireType::Fixed64) => self.read_fixed64().map(UnknownValue::Fixed64),
            Some(WireType::LengthDelimited) => self
                .read_bytes()
                .map(|bytes| UnknownValue::LengthDelimited(bytes.to_vec())),
            Some(WireType::Fixed32) => self.read_fixed32().map(UnknownValue::Fixed32),
            Some(WireType::StartGroup | WireType::EndGroup) => Err(DecodeError::Group {
                field: wire::tag_field(tag),
            }),
            None => Err(DecodeError::InvalidWireType {
                wire_type: bits,
                offset: self.pos,
            }),
        }
    }

    fn take(&mut self, len: usize, offset: usize) -> Result<&'a [u8], DecodeError> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|&end| end <= self.buf.len());
        let Some(end) = end else {
            return Err(DecodeError::Truncated { offset });
        };
        let bytes = &self.buf[self.pos..end];
        self.pos = end;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode::put_bytes;
    use crate::wire::RECURSION_LIMIT;

    fn wrap(depth: u32) -> Vec<u8> {
        let mut message = Vec::new();
        for _ in 0..depth {
            let mut outer = vec![0x0a];
            put_bytes(&mut outer, &message);
            message = outer;
        }
        message
    }

    fn descend(reader: &mut Reader<'_>) -> Result<u32, DecodeError> {
        let mut levels = 0;
        let mut current = Reader {
            buf: reader.buf,
            pos: reader.pos,
            depth: reader.depth,
        };
        while !current.is_empty() {
            current.read_tag()?;
            current = current.nested()?;
            levels += 1;
        }
        Ok(levels)
    }

    #[test]
    fn varint_with_an_eleventh_byte_is_rejected() {
        let mut bytes = vec![0x80; 10];
        bytes.push(0x00);
        let result = Reader::new(&bytes).read_varint();
        assert_eq!(result, Err(DecodeError::VarintOverflow { offset: 0 }));
    }

    #[test]
    fn varint_overflowing_64_bits_in_the_tenth_byte_is_rejected() {
        let mut bytes = vec![0xff; 9];
        bytes.push(0x02);
        assert_eq!(
            Reader::new(&bytes).read_varint(),
            Err(DecodeError::VarintOverflow { offset: 0 })
        );
        bytes[9] = 0x01;
        assert_eq!(Reader::new(&bytes).read_varint(), Ok(u64::MAX));
    }

    #[test]
    fn truncated_length_delimited_value_reports_its_offset() {
        let bytes = [0x08, 0x01, 0x12, 0x05, b'a', b'b'];
        let mut reader = Reader::new(&bytes);
        reader.read_tag().unwrap();
        reader.read_varint().unwrap();
        reader.read_tag().unwrap();
        assert_eq!(
            reader.read_bytes(),
            Err(DecodeError::Truncated { offset: 3 })
        );
        assert_eq!(
            Reader::new(&[0x01, 0x02]).read_fixed32(),
            Err(DecodeError::Truncated { offset: 0 })
        );
        assert_eq!(
            Reader::new(&[0x80]).read_varint(),
            Err(DecodeError::Truncated { offset: 0 })
        );
    }

    #[test]
    fn field_number_zero_is_rejected() {
        assert_eq!(
            Reader::new(&[0x00]).read_tag(),
            Err(DecodeError::InvalidFieldNumber { offset: 0 })
        );
        let past_max = [0x80, 0x80, 0x80, 0x80, 0x20];
        assert_eq!(
            Reader::new(&past_max).read_tag(),
            Err(DecodeError::InvalidFieldNumber { offset: 0 })
        );
        assert_eq!(
            Reader::new(&[0x0e]).read_tag(),
            Err(DecodeError::InvalidWireType {
                wire_type: 6,
                offset: 0
            })
        );
    }

    #[test]
    fn group_wire_types_are_rejected() {
        assert_eq!(
            Reader::new(&[0x0b]).read_tag(),
            Err(DecodeError::Group { field: 1 })
        );
        assert_eq!(
            Reader::new(&[0x14]).read_tag(),
            Err(DecodeError::Group { field: 2 })
        );
        assert_eq!(
            Reader::new(&[]).skip(0x0b),
            Err(DecodeError::Group { field: 1 })
        );
    }

    #[test]
    fn nesting_beyond_the_recursion_limit_is_rejected() {
        let at_limit = wrap(RECURSION_LIMIT);
        assert_eq!(descend(&mut Reader::new(&at_limit)), Ok(RECURSION_LIMIT));
        let past_limit = wrap(RECURSION_LIMIT + 1);
        assert_eq!(
            descend(&mut Reader::new(&past_limit)),
            Err(DecodeError::RecursionLimit {
                limit: RECURSION_LIMIT
            })
        );
    }

    #[test]
    fn packed_reader_does_not_count_towards_the_recursion_limit() {
        let mut bytes = Vec::new();
        put_bytes(&mut bytes, &[0x01, 0x02]);
        let mut reader = Reader::new(&bytes);
        let mut packed = reader.packed().unwrap();
        assert_eq!(packed.depth, 0);
        assert_eq!(packed.read_varint(), Ok(1));
        assert_eq!(packed.read_varint(), Ok(2));
        assert!(packed.is_empty());
        assert!(reader.is_empty());
    }

    #[test]
    fn invalid_utf8_string_is_rejected() {
        let bytes = [0x02, 0xc3, 0x28];
        assert_eq!(
            Reader::new(&bytes).read_string(5),
            Err(DecodeError::InvalidUtf8 { field: 5 })
        );
        assert_eq!(Reader::new(b"\x02hi").read_string(5), Ok("hi"));
    }

    #[test]
    fn skip_consumes_exactly_one_value_of_each_wire_type() {
        let cases: [(u32, &[u8]); 4] = [
            (0x08, &[0x96, 0x01]),
            (0x09, &[1, 2, 3, 4, 5, 6, 7, 8]),
            (0x0a, &[0x03, b'a', b'b', b'c']),
            (0x0d, &[1, 2, 3, 4]),
        ];
        for (tag, value) in cases {
            let mut bytes = value.to_vec();
            bytes.push(0x7f);
            let mut reader = Reader::new(&bytes);
            reader.skip(tag).unwrap();
            assert_eq!(reader.offset(), value.len(), "tag {tag:#x}");
        }
    }
}
