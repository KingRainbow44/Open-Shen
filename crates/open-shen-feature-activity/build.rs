use open_shen_protobuf_compiler::{InternalBuild, emit_cargo};

fn main() {
    let result = InternalBuild::from_cargo_env("proto").and_then(|build| build.run());
    emit_cargo(&result);
}
