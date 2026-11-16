use std::path::PathBuf;

use open_shen_protobuf_compiler::{CompileError, InternalBuild, emit_cargo};

fn main() {
    let result = std::env::var_os("OUT_DIR")
        .ok_or(CompileError::MissingEnv("OUT_DIR"))
        .map(|out_dir| {
            let common = PathBuf::from("../common/proto");
            InternalBuild::new("proto".into(), out_dir.into(), Some(common))
        })
        .and_then(|build| build.run());
    emit_cargo(&result);
}
