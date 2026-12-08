pub(crate) mod decode;
pub(crate) mod unknown;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum WireType {
    Varint = 0,
    Fixed64 = 1,
    LengthDelimited = 2,
    StartGroup = 3,
    EndGroup = 4,
    Fixed32 = 5,
}

impl WireType {
    pub const fn from_bits(bits: u8) -> Option<Self> {
        match bits {
            0 => Some(Self::Varint),
            1 => Some(Self::Fixed64),
            2 => Some(Self::LengthDelimited),
            3 => Some(Self::StartGroup),
            4 => Some(Self::EndGroup),
            5 => Some(Self::Fixed32),
            _ => None,
        }
    }
}

pub const MAX_FIELD_NUMBER: u32 = (1 << 29) - 1;

/// Where the base codec carries a version's unknown fields, with the origin that numbered them.
pub const CARRIER_FIELD: u32 = MAX_FIELD_NUMBER - 1;

/// Deeper nesting is rejected.
///
/// A hostile client could otherwise overflow the gate's stack.
pub const RECURSION_LIMIT: u32 = 100;

pub const fn tag(field: u32, wire_type: WireType) -> u32 {
    field << 3 | wire_type as u32
}

pub const fn tag_field(tag: u32) -> u32 {
    tag >> 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_packs_the_field_above_three_wire_type_bits() {
        assert_eq!(tag(1, WireType::Varint), 0x08);
        assert_eq!(tag(5, WireType::LengthDelimited), 0x2a);
        assert_eq!(tag(MAX_FIELD_NUMBER, WireType::Fixed32), u32::MAX - 2);
        assert_eq!(tag_field(tag(986, WireType::Fixed64)), 986);
        assert_eq!(WireType::from_bits(5), Some(WireType::Fixed32));
        assert_eq!(WireType::from_bits(6), None);
    }
}
