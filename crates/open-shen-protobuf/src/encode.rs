//! Append-only writers and size functions, none of which can fail.

pub fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

pub fn put_raw(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(bytes);
}

pub fn put_fixed32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn put_fixed64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    put_varint(out, bytes.len() as u64);
    put_raw(out, bytes);
}

pub const fn varint_len(value: u64) -> usize {
    let bits = 64 - (value | 1).leading_zeros() as usize;
    bits.div_ceil(7)
}

pub const fn bytes_len(len: usize) -> usize {
    varint_len(len as u64) + len
}

pub const fn zigzag32(value: i32) -> u32 {
    ((value << 1) ^ (value >> 31)) as u32
}

pub const fn zigzag64(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

pub const fn unzigzag32(value: u32) -> i32 {
    (value >> 1) as i32 ^ -((value & 1) as i32)
}

pub const fn unzigzag64(value: u64) -> i64 {
    (value >> 1) as i64 ^ -((value & 1) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{WireType, tag};

    fn varint(value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        put_varint(&mut out, value);

        out
    }

    fn decode_varint(bytes: &[u8]) -> u64 {
        let mut value = 0;
        for (i, byte) in bytes.iter().enumerate() {
            value |= u64::from(byte & 0x7f) << (7 * i);
        }

        value
    }

    #[test]
    fn varint_round_trips_at_every_seven_bit_boundary() {
        for bits in (7..64).step_by(7) {
            for value in [(1u64 << bits) - 1, 1u64 << bits] {
                let bytes = varint(value);
                assert_eq!(decode_varint(&bytes), value, "value {value:#x}");
                assert_eq!(bytes.last().map(|b| b & 0x80), Some(0));
            }
        }

        assert_eq!(decode_varint(&varint(u64::MAX)), u64::MAX);
    }

    #[test]
    fn negative_int32_encodes_as_a_ten_byte_varint() {
        let bytes = varint(-1i32 as i64 as u64);
        assert_eq!(
            bytes,
            [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]
        );
    }

    #[test]
    fn zigzag_maps_small_negatives_to_small_varints() {
        assert_eq!(zigzag32(0), 0);
        assert_eq!(zigzag32(-1), 1);
        assert_eq!(zigzag32(1), 2);
        assert_eq!(zigzag32(-2), 3);
        assert_eq!(zigzag32(i32::MAX), u32::MAX - 1);
        assert_eq!(zigzag32(i32::MIN), u32::MAX);
        assert_eq!(zigzag64(-1), 1);
        assert_eq!(zigzag64(i64::MIN), u64::MAX);
        for value in [0, 1, -1, 63, -64, i32::MAX, i32::MIN] {
            assert_eq!(unzigzag32(zigzag32(value)), value);
            assert_eq!(unzigzag64(zigzag64(i64::from(value))), i64::from(value));
        }

        assert_eq!(unzigzag64(zigzag64(i64::MIN)), i64::MIN);
    }

    #[test]
    fn fixed32_and_fixed64_are_little_endian() {
        let mut out = Vec::new();
        put_fixed32(&mut out, 0x0403_0201);
        put_fixed64(&mut out, 0x0807_0605_0403_0201);
        assert_eq!(out, [1, 2, 3, 4, 1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn varint_len_matches_the_bytes_put_varint_writes() {
        let mut values = vec![0, u64::MAX];
        for bits in 1..64 {
            values.extend([(1u64 << bits) - 1, 1u64 << bits]);
        }

        for value in values {
            assert_eq!(varint_len(value), varint(value).len(), "value {value:#x}");
        }

        let mut out = Vec::new();
        put_bytes(&mut out, &[7; 200]);
        assert_eq!(bytes_len(200), out.len());
    }

    #[test]
    fn scalar_encodings_match_the_reference_golden_bytes() {
        let field1 = |wire_type| tag(1, wire_type) as u64;
        let mut cases: Vec<(&str, Vec<u8>, Vec<u8>)> = Vec::new();
        let mut out = Vec::new();

        let mut record = |name, out: &mut Vec<u8>, golden: &[u8]| {
            cases.push((name, std::mem::take(out), golden.to_vec()));
        };

        put_varint(&mut out, field1(WireType::Varint));
        put_varint(&mut out, 150i32 as i64 as u64);
        record("int32 150", &mut out, &[0x08, 0x96, 0x01]);

        put_varint(&mut out, field1(WireType::Varint));
        put_varint(&mut out, u64::from(zigzag32(-1)));
        record("sint32 -1", &mut out, &[0x08, 0x01]);

        put_varint(&mut out, field1(WireType::Varint));
        put_varint(&mut out, zigzag64(-150));
        record("sint64 -150", &mut out, &[0x08, 0xab, 0x02]);

        put_varint(&mut out, field1(WireType::Varint));
        put_varint(&mut out, u64::from(true));
        record("bool true", &mut out, &[0x08, 0x01]);

        put_varint(&mut out, field1(WireType::Fixed32));
        put_fixed32(&mut out, 1);
        record("fixed32 1", &mut out, &[0x0d, 0x01, 0x00, 0x00, 0x00]);

        put_varint(&mut out, field1(WireType::Fixed64));
        put_fixed64(&mut out, (-2i64) as u64);
        record(
            "sfixed64 -2",
            &mut out,
            &[0x09, 0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        );

        put_varint(&mut out, field1(WireType::Fixed32));
        put_fixed32(&mut out, 1.0f32.to_bits());
        record("float 1.0", &mut out, &[0x0d, 0x00, 0x00, 0x80, 0x3f]);

        put_varint(&mut out, field1(WireType::Fixed64));
        put_fixed64(&mut out, 1.0f64.to_bits());
        record(
            "double 1.0",
            &mut out,
            &[0x09, 0, 0, 0, 0, 0, 0, 0xf0, 0x3f],
        );

        put_varint(&mut out, field1(WireType::LengthDelimited));
        put_bytes(&mut out, b"testing");
        record("string testing", &mut out, b"\x0a\x07testing");

        put_raw(&mut out, &[0x92, 0x01]);
        put_varint(&mut out, u64::MAX);
        record(
            "raw tag 18, uint64 max",
            &mut out,
            &[
                0x92, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01,
            ],
        );

        for (name, actual, golden) in cases {
            assert_eq!(actual, golden, "{name}");
        }
    }
}
