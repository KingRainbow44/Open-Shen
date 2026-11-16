//! Storage layer for sdk and dbgate, plus the sealed blob frame every server shares.

mod blob;

pub use blob::{BlobError, BlobKind, MAX_UNCOMPRESSED, SealedBlob};
