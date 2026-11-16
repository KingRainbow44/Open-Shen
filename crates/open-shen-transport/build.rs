fn main() {
    let result = open_shen_protobuf_compiler::InternalBuild::from_cargo_env("proto")
        .and_then(|build| build.run());
    open_shen_protobuf_compiler::emit_cargo(&result);
}
