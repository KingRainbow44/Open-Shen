use std::path::Path;

use open_shen_protobuf_compiler::{InternalBuild, emit_cargo};

fn main() {
    let result = InternalBuild::from_cargo_env("proto").and_then(|build| build.run());
    emit_cargo(&result);
    // Dependents read this as `DEP_OPEN_SHEN_COMMON_PROTO_DIR` to resolve the common import.
    let proto_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto");
    println!("cargo::metadata=proto_dir={}", proto_dir.display());
}
