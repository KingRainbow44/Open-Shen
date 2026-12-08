//! Wire runtime that every generated protobuf message calls into.

pub mod encode;
pub mod entity_id;
mod error;
mod mask;
mod message;
pub mod reflect;
pub mod wire;

pub use error::DecodeError;
pub use mask::{Mask, MaskStep};
pub use message::{CmdId, Message};
pub use wire::WireType;
pub use wire::decode::Reader;
pub use wire::unknown::{UnknownField, UnknownFields, UnknownValue};
