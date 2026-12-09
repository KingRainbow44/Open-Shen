//! A line's target down to one uid, and the grants aiming there adds.

use open_shen_commands::{Caller, CommandTree, PlayerSpec, Reply, TargetRule};
use open_shen_types::{PermissionNode, PermissionSet, Uid};

/// The uid a line aims at, `None` server-wide; a legacy line's first `@<uid>` leaves `words`.
pub(crate) fn aim(
    rule: TargetRule,
    typed: Option<PlayerSpec>,
    words: &mut Vec<String>,
    remembered: Option<PlayerSpec>,
    caller: Caller,
) -> Result<Option<Uid>, Reply> {
    if rule == TargetRule::None {
        return Ok(None);
    }

    let typed = typed.or_else(|| take_at_uid(words).map(PlayerSpec::Uid));
    match typed.or(remembered) {
        Some(PlayerSpec::Uid(uid)) => Ok(Some(uid)),
        Some(PlayerSpec::Caller) | None => caller.uid().map(Some).ok_or_else(|| {
            Reply::error(
                "This command needs a target. Add @<uid> to the line, or remember one with target.",
            )
        }),
        Some(PlayerSpec::All | PlayerSpec::World) => Err(Reply::error(
            "This command cannot aim at @a or @w yet. Name one player instead.",
        )),
    }
}

/// The first grant aiming at `uid` needs that `held` lacks: `.others` for anyone but the caller.
pub(crate) fn refused<H>(
    tree: &CommandTree<H>,
    uid: Uid,
    caller: Caller,
    held: &PermissionSet,
) -> Option<PermissionNode> {
    tree.for_target(PlayerSpec::Uid(uid), &[uid], caller)
        .into_iter()
        .find(|node| !held.allows(node))
}

fn take_at_uid(words: &mut Vec<String>) -> Option<Uid> {
    let at = words.iter().position(|word| at_uid(word).is_some())?;

    at_uid(&words.remove(at))
}

fn at_uid(word: &str) -> Option<Uid> {
    let digits = word.strip_prefix('@')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    digits.parse().ok().map(Uid)
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{CommandRegistry, legacy};

    use super::*;

    const ME: Uid = Uid(100_000_001);
    const OTHER: Uid = Uid(100_000_002);

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    fn legacy_aim(
        line: &str,
        remembered: Option<PlayerSpec>,
        caller: Caller,
    ) -> (Result<Option<Uid>, Reply>, Vec<String>) {
        let mut words = words(line);
        let aimed = aim(TargetRule::Player, None, &mut words, remembered, caller);

        (aimed, words)
    }

    #[test]
    fn a_server_wide_command_aims_at_nobody_and_keeps_its_words() {
        let mut words = words("30 ask @100000002 for help");

        let aimed = aim(TargetRule::None, None, &mut words, None, Caller::Operator);

        assert_eq!(aimed, Ok(None));
        assert_eq!(words.len(), 5);
    }

    #[test]
    fn an_at_uid_anywhere_in_a_legacy_line_is_its_target_and_leaves_the_words() {
        for line in ["@100000002 202 5", "202 5 @100000002", "202 @100000002 5"] {
            let (aimed, words) = legacy_aim(line, None, Caller::Operator);

            assert_eq!(aimed, Ok(Some(OTHER)), "{line}");
            assert_eq!(words, ["202", "5"], "{line}");
        }
    }

    #[test]
    fn a_word_that_only_looks_like_a_target_stays_a_word() {
        let (aimed, words) = legacy_aim("@abc @ 202", None, Caller::Player(ME));

        assert_eq!(aimed, Ok(Some(ME)));
        assert_eq!(words, ["@abc", "@", "202"]);
    }

    #[test]
    fn a_typed_target_beats_the_remembered_one() {
        let remembered = Some(PlayerSpec::Uid(OTHER));

        let (aimed, _) = legacy_aim("202 @100000001", remembered, Caller::Operator);

        assert_eq!(aimed, Ok(Some(ME)));
    }

    #[test]
    fn a_remembered_target_aims_a_line_that_types_none() {
        let other = Some(PlayerSpec::Uid(OTHER));
        let caller = Some(PlayerSpec::Caller);

        assert_eq!(
            legacy_aim("202", other, Caller::Operator).0,
            Ok(Some(OTHER))
        );
        assert_eq!(
            legacy_aim("202", caller, Caller::Player(ME)).0,
            Ok(Some(ME))
        );
    }

    #[test]
    fn a_player_with_no_target_at_all_aims_at_themselves() {
        assert_eq!(legacy_aim("202", None, Caller::Player(ME)).0, Ok(Some(ME)));
    }

    #[test]
    fn an_operator_with_no_target_at_all_is_refused() {
        let (aimed, _) = legacy_aim("202", None, Caller::Operator);

        assert!(aimed.is_err());
    }

    #[test]
    fn a_selector_for_several_players_is_refused_until_it_expands() {
        for many in [PlayerSpec::All, PlayerSpec::World] {
            let (aimed, _) = legacy_aim("202", Some(many), Caller::Operator);

            assert!(aimed.is_err(), "{many}");
        }
    }

    #[test]
    fn a_typed_player_slot_is_used_as_parsed() {
        let mut words = Vec::new();
        let typed = Some(PlayerSpec::Caller);

        let aimed = aim(
            TargetRule::Online,
            typed,
            &mut words,
            None,
            Caller::Player(ME),
        );

        assert_eq!(aimed, Ok(Some(ME)));
    }

    #[test]
    fn aiming_at_another_player_needs_the_others_grant() {
        let registry =
            CommandRegistry::new(vec![legacy("give", "command.give", TargetRule::Player, ())])
                .unwrap();
        let give = &registry.commands()[0];
        let held = PermissionSet::parse("command.give").unwrap();
        let both = PermissionSet::parse("command.give,command.give.others").unwrap();

        let others = refused(give, OTHER, Caller::Player(ME), &held);

        assert_eq!(
            others.as_ref().map(PermissionNode::as_str),
            Some("command.give.others")
        );
        assert_eq!(refused(give, ME, Caller::Player(ME), &held), None);
        assert_eq!(refused(give, OTHER, Caller::Player(ME), &both), None);
        assert!(refused(give, ME, Caller::Operator, &held).is_some());
    }
}
