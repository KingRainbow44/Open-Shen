//! Wire runtime that every generated protobuf message calls into.

mod decode;
pub mod encode;
mod error;
mod unknown;
pub mod wire;

pub use decode::Reader;
pub use error::DecodeError;
pub use unknown::{UnknownField, UnknownFields, UnknownValue};
pub use wire::WireType;
