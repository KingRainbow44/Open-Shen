use open_shen_proto::game;
use open_shen_types::Retcode;

#[test]
fn every_known_retcode_matches_the_protocol_enum() {
    for &(name, code) in Retcode::KNOWN {
        assert_eq!(
            game::Retcode(code.0).name(),
            Some(name),
            "{name} = {}",
            code.0
        );
    }
}
