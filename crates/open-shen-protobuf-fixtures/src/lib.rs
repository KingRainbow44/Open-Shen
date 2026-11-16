//! Facade of the compiler's fixture protocol: `Version` over the enabled version crates.

pub use open_shen_protobuf_fixtures_base::*;

include!(concat!(env!("OUT_DIR"), "/facade.rs"));
