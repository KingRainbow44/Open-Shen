#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("buffer ends inside a value at offset {offset}")]
    Truncated { offset: usize },
    #[error("varint at offset {offset} overflows 64 bits")]
    VarintOverflow { offset: usize },
    #[error("field number outside 1..=2^29-1 at offset {offset}")]
    InvalidFieldNumber { offset: usize },
    #[error("unknown wire type {wire_type} at offset {offset}")]
    InvalidWireType { wire_type: u8, offset: usize },
    #[error("field {field} uses a group, which is not supported")]
    Group { field: u32 },
    #[error("string field {field} is not UTF-8")]
    InvalidUtf8 { field: u32 },
    #[error("messages nest deeper than {limit}")]
    RecursionLimit { limit: u32 },
    #[error("entity id field {field} has a category above 31")]
    InvalidEntityId { field: u32 },
    #[error("payload origin {origin} does not fit 16 bits")]
    InvalidOrigin { origin: u64 },
}
