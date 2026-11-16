use open_shen_protobuf_compiler::{Part, ProtocolBuild, emit_cargo};

fn main() {
    let part = Part::Version("v99".to_owned());
    let result = ProtocolBuild::from_cargo_env("../protocol.toml", part).and_then(|b| b.run());
    emit_cargo(&result);
}
