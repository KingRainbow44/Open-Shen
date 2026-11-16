use open_shen_protobuf_compiler::{Part, ProtocolBuild, emit_cargo};

fn main() {
    let result =
        ProtocolBuild::from_cargo_env("../protocol.toml", Part::Base).and_then(|b| b.run());
    emit_cargo(&result);
}
