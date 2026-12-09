//! Command trees: parsing, completion, usage, styled replies and the line path, with no I/O.

pub mod reader;
pub mod text;

pub use text::{Reply, Span, Status, Style, Text};
