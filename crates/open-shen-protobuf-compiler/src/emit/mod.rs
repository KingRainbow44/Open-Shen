//! Rust source for generated protocol crates, written as plain text.

pub(crate) mod codec;
pub(crate) mod dynamic;
pub(crate) mod facade;
pub(crate) mod packet;
pub(crate) mod types;
pub(crate) mod version;

use crate::ir::{EnumId, MessageId, Role, Scalar, Schema};

pub(crate) const RT: &str = "::open_shen_protobuf";
pub(crate) const COMMON_TYPES: &str = "::open_shen_common::proto";

/// Indenting line writer.
#[derive(Default)]
pub(crate) struct Writer {
    out: String,
    depth: usize,
}

impl Writer {
    pub(crate) fn line(&mut self, text: impl AsRef<str>) {
        let text = text.as_ref();
        if !text.is_empty() {
            for _ in 0..self.depth {
                self.out.push_str("    ");
            }
            self.out.push_str(text);
        }

        self.out.push('\n');
    }

    pub(crate) fn open(&mut self, text: impl AsRef<str>) {
        self.line(text);
        self.depth += 1;
    }

    pub(crate) fn close(&mut self, text: impl AsRef<str>) {
        self.depth -= 1;
        self.line(text);
    }

    /// `} else {`: one level out for the line, then back in.
    pub(crate) fn reopen(&mut self, text: impl AsRef<str>) {
        self.depth -= 1;
        self.line(text);
        self.depth += 1;
    }

    pub(crate) fn finish(self) -> String {
        self.out
    }
}

/// Where one generated file finds the types and codecs it names.
pub(crate) struct Paths {
    /// `crate::game` in the base crate, `::<prefix>_base::game` in a version crate.
    pub(crate) types: String,
    /// The module holding the base and shared codecs.
    pub(crate) base_codec: String,
    pub(crate) descriptors: String,
}

impl Paths {
    pub(crate) fn message(&self, schema: &Schema, id: MessageId) -> String {
        let message = schema.message(id);
        let root = if message.role == Role::Common {
            COMMON_TYPES
        } else {
            &self.types
        };

        format!("{root}::{}", message.rust_path.join("::"))
    }

    pub(crate) fn enumeration(&self, schema: &Schema, id: EnumId) -> String {
        let enumeration = schema.enumeration(id);
        let root = if enumeration.role == Role::Common {
            COMMON_TYPES
        } else {
            &self.types
        };

        format!("{root}::{}", enumeration.rust_path.join("::"))
    }

    /// The module path of a message's nested items.
    pub(crate) fn module(&self, schema: &Schema, id: MessageId) -> String {
        let message = schema.message(id);
        let mut path = message.rust_path.clone();
        path.pop();
        path.push(crate::names::snake_ident(&message.proto_name));

        format!("{}::{}", self.types, path.join("::"))
    }
}

pub(crate) fn scalar_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Double => "f64",
        Scalar::Float => "f32",
        Scalar::Int32 | Scalar::SInt32 | Scalar::SFixed32 => "i32",
        Scalar::Int64 | Scalar::SInt64 | Scalar::SFixed64 => "i64",
        Scalar::UInt32 | Scalar::Fixed32 => "u32",
        Scalar::UInt64 | Scalar::Fixed64 => "u64",
        Scalar::Bool => "bool",
        Scalar::String => "::std::string::String",
        Scalar::Bytes => "::std::vec::Vec<u8>",
    }
}

/// A string literal with Rust escapes.
pub(crate) fn literal(text: &str) -> String {
    format!("{text:?}")
}
