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

#[test]
fn protocol_retcodes_are_found_by_name_in_any_case_with_or_without_the_prefix() {
    for &(name, code) in Retcode::KNOWN {
        assert_eq!(
            game::Retcode::from_name(name),
            Some(game::Retcode(code.0)),
            "{name}"
        );
    }

    let succ = Some(game::Retcode::SUCC);
    assert_eq!(game::Retcode::from_name("RETCODE_SUCC"), succ);
    assert_eq!(game::Retcode::from_name("retcode_succ"), succ);
    assert_eq!(game::Retcode::from_name("Succ"), succ);
    assert_eq!(game::Retcode::from_name("RET_SUCC"), None);
    assert_eq!(game::Retcode::from_name(""), None);
    assert!(game::Retcode::all().contains(&game::Retcode::FAIL));
}
