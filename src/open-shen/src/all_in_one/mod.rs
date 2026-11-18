//! The `open-shen` binary: every server whose section is present, in one process.

mod stages;

pub use stages::{BoxError, RunOutcome, Stage, StageRunner};
