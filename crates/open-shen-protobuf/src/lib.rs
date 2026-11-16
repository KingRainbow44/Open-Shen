//! Wire runtime that every generated protobuf message calls into.

mod decode;
pub mod encode;
pub mod entity_id;
mod error;
pub mod json;
mod mask;
pub mod reflect;
mod unknown;
pub mod wire;

pub use decode::Reader;
pub use error::DecodeError;
pub use mask::{Mask, MaskStep};
pub use unknown::{UnknownField, UnknownFields, UnknownValue};
pub use wire::WireType;
