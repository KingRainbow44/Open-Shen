//! A line's target down to the players it means, and the grants aiming there adds.

use open_shen_commands::{Caller, CommandTree, PlayerSpec, Reply, TargetRule};
use open_shen_types::{PermissionNode, PermissionSet, Uid};

use crate::dispatch::Remembers;

/// Who a line aims at once its words and the remembered target are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Aim {
    /// A server-wide command.
    Nobody,
    One(Uid),
    /// Still to be asked who it means.
    Many(Many),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Many {
    /// `@a`
    All,
    /// `@w`
    World,
}

impl Aim {
    /// The target as the canonical line writes it.
    pub(crate) fn spec(self) -> Option<PlayerSpec> {
        match self {
            Self::Nobody => None,
            Self::One(uid) => Some(PlayerSpec::Uid(uid)),
            Self::Many(many) => Some(many.spec()),
        }
    }
}

impl Many {
    pub(crate) fn spec(self) -> PlayerSpec {
        match self {
            Self::All => PlayerSpec::All,
            Self::World => PlayerSpec::World,
        }
    }
}

/// The target a line aims at; a legacy line's first `@<uid>`, `@s`, `@a` or `@w` leaves `words`.
pub(crate) fn aim<W: AsRef<str>>(
    rule: TargetRule,
    typed: Option<PlayerSpec>,
    words: &mut Vec<W>,
    remembered: Option<PlayerSpec>,
    remembers: Remembers,
    caller: Caller,
) -> Result<Aim, Reply> {
    if rule == TargetRule::None {
        return Ok(Aim::Nobody);
    }

    let typed = typed.or_else(|| take_selector(words));
    match typed.or(remembered) {
        Some(PlayerSpec::Uid(uid)) => Ok(Aim::One(uid)),
        Some(PlayerSpec::All) => Ok(Aim::Many(Many::All)),
        Some(PlayerSpec::World) => Ok(Aim::Many(Many::World)),
        Some(PlayerSpec::Caller) => caller.uid().map(Aim::One).ok_or_else(|| {
            Reply::error("Only a player can target @s. Add @<uid> to the line instead.")
        }),
        None => caller.uid().map(Aim::One).ok_or_else(|| {
            Reply::error(match remembers {
                Remembers::Target => {
                    "This command needs a target. Add @<uid> to the line, or remember one with target."
                }
                Remembers::Nothing => "This command needs a target. Add @<uid> to the line.",
            })
        }),
    }
}

/// The player whose world `@w` means: the caller, else the remembered player.
pub(crate) fn anchor(caller: Caller, remembered: Option<PlayerSpec>) -> Option<Uid> {
    let remembered = match remembered {
        Some(PlayerSpec::Uid(uid)) => Some(uid),
        _ => None,
    };

    caller.uid().or(remembered)
}

/// The first grant aiming at `uids`, expanded from `target`, needs that `held` lacks.
///
/// One player alone needs no selector grant, so `@w` alone in a world is like `@s`.
/// A player the line `named` elsewhere, such as a position's, needs `.others` the same way.
pub(crate) fn refused<H>(
    tree: &CommandTree<H>,
    target: PlayerSpec,
    uids: &[Uid],
    named: &[Uid],
    caller: Caller,
    held: &PermissionSet,
) -> Option<PermissionNode> {
    let target = match uids {
        [uid] => PlayerSpec::Uid(*uid),
        _ => target,
    };

    tree.for_target(target, uids, named, caller)
        .into_iter()
        .find(|node| !held.allows(node))
}

fn take_selector<W: AsRef<str>>(words: &mut Vec<W>) -> Option<PlayerSpec> {
    let at = words
        .iter()
        .position(|word| selector(word.as_ref()).is_some())?;

    selector(words.remove(at).as_ref())
}

/// `@<uid>`, `@s`, `@a` or `@w` in any case.
fn selector(word: &str) -> Option<PlayerSpec> {
    let selector = word.strip_prefix('@')?;
    if selector.eq_ignore_ascii_case("s") {
        return Some(PlayerSpec::Caller);
    }
    if selector.eq_ignore_ascii_case("a") {
        return Some(PlayerSpec::All);
    }
    if selector.eq_ignore_ascii_case("w") {
        return Some(PlayerSpec::World);
    }

    if selector.is_empty() || !selector.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    selector.parse().ok().map(|uid| PlayerSpec::Uid(Uid(uid)))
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
    ) -> (Result<Aim, Reply>, Vec<String>) {
        let mut words = words(line);
        let aimed = aim(
            TargetRule::Player,
            None,
            &mut words,
            remembered,
            Remembers::Target,
            caller,
        );

        (aimed, words)
    }

    fn give() -> CommandRegistry<()> {
        CommandRegistry::new(vec![legacy("give", "command.give", TargetRule::Player, ())]).unwrap()
    }

    fn texts(node: Option<PermissionNode>) -> Option<String> {
        node.map(|node| node.as_str().to_owned())
    }

    #[test]
    fn a_server_wide_command_aims_at_nobody_and_keeps_its_words() {
        let mut words = words("30 ask @100000002 for help");

        let aimed = aim(
            TargetRule::None,
            None,
            &mut words,
            None,
            Remembers::Target,
            Caller::Operator,
        );

        assert_eq!(aimed, Ok(Aim::Nobody));
        assert_eq!(words.len(), 5);
    }

    #[test]
    fn an_at_uid_anywhere_in_a_legacy_line_is_its_target_and_leaves_the_words() {
        for line in ["@100000002 202 5", "202 5 @100000002", "202 @100000002 5"] {
            let (aimed, words) = legacy_aim(line, None, Caller::Operator);

            assert_eq!(aimed, Ok(Aim::One(OTHER)), "{line}");
            assert_eq!(words, ["202", "5"], "{line}");
        }
    }

    #[test]
    fn at_a_or_at_w_in_a_legacy_line_aims_at_several_players_in_any_case() {
        for (line, many) in [("202 @A 5", Many::All), ("@w 202 5", Many::World)] {
            let (aimed, words) = legacy_aim(line, None, Caller::Operator);

            assert_eq!(aimed, Ok(Aim::Many(many)), "{line}");
            assert_eq!(words, ["202", "5"], "{line}");
        }
    }

    #[test]
    fn an_at_s_in_a_legacy_line_aims_at_the_player_who_typed_it() {
        let remembered = Some(PlayerSpec::Uid(OTHER));

        let (aimed, words) = legacy_aim("202 @S 5", remembered, Caller::Player(ME));

        assert_eq!(aimed, Ok(Aim::One(ME)));
        assert_eq!(words, ["202", "5"]);
    }

    #[test]
    fn an_at_s_from_the_console_is_refused() {
        let (aimed, words) = legacy_aim("@s 202", None, Caller::Operator);

        let refused = aimed.unwrap_err();
        assert_eq!(
            open_shen_commands::render::plain(&refused),
            ["Error: Only a player can target @s. Add @<uid> to the line instead."]
        );
        assert_eq!(words, ["202"]);
    }

    #[test]
    fn a_word_that_only_looks_like_a_target_stays_a_word() {
        let (aimed, words) = legacy_aim("@abc @ @all 202", None, Caller::Player(ME));

        assert_eq!(aimed, Ok(Aim::One(ME)));
        assert_eq!(words, ["@abc", "@", "@all", "202"]);
    }

    #[test]
    fn a_typed_target_beats_the_remembered_one() {
        let remembered = Some(PlayerSpec::Uid(OTHER));

        let (aimed, _) = legacy_aim("202 @100000001", remembered, Caller::Operator);

        assert_eq!(aimed, Ok(Aim::One(ME)));
    }

    #[test]
    fn a_remembered_target_aims_a_line_that_types_none() {
        let other = Some(PlayerSpec::Uid(OTHER));
        let caller = Some(PlayerSpec::Caller);
        let all = Some(PlayerSpec::All);

        assert_eq!(
            legacy_aim("202", other, Caller::Operator).0,
            Ok(Aim::One(OTHER))
        );
        assert_eq!(
            legacy_aim("202", caller, Caller::Player(ME)).0,
            Ok(Aim::One(ME))
        );
        assert_eq!(
            legacy_aim("202", all, Caller::Operator).0,
            Ok(Aim::Many(Many::All))
        );
    }

    #[test]
    fn a_player_with_no_target_at_all_aims_at_themselves() {
        assert_eq!(
            legacy_aim("202", None, Caller::Player(ME)).0,
            Ok(Aim::One(ME))
        );
    }

    #[test]
    fn an_operator_with_no_target_at_all_is_refused() {
        let (aimed, _) = legacy_aim("202", None, Caller::Operator);

        assert_eq!(
            open_shen_commands::render::plain(&aimed.unwrap_err()),
            [
                "Error: This command needs a target. Add @<uid> to the line, or remember one with target."
            ]
        );
    }

    #[test]
    fn an_operator_on_a_frontend_that_remembers_nothing_is_not_told_to_remember_one() {
        let mut words = words("202");

        let aimed = aim(
            TargetRule::Player,
            None,
            &mut words,
            None,
            Remembers::Nothing,
            Caller::Operator,
        );

        assert_eq!(
            open_shen_commands::render::plain(&aimed.unwrap_err()),
            ["Error: This command needs a target. Add @<uid> to the line."]
        );
    }

    #[test]
    fn a_typed_player_slot_is_used_as_parsed() {
        let mut words: Vec<String> = Vec::new();
        let typed = Some(PlayerSpec::Caller);

        let aimed = aim(
            TargetRule::Online,
            typed,
            &mut words,
            None,
            Remembers::Target,
            Caller::Player(ME),
        );

        assert_eq!(aimed, Ok(Aim::One(ME)));
    }

    #[test]
    fn at_w_means_the_callers_world_else_the_remembered_players() {
        let other = Some(PlayerSpec::Uid(OTHER));

        assert_eq!(anchor(Caller::Player(ME), other), Some(ME));
        assert_eq!(anchor(Caller::Operator, other), Some(OTHER));
        assert_eq!(anchor(Caller::Operator, Some(PlayerSpec::World)), None);
        assert_eq!(anchor(Caller::Operator, None), None);
    }

    #[test]
    fn aiming_at_another_player_needs_the_others_grant() {
        let registry = give();
        let give = &registry.commands()[0];
        let held = PermissionSet::parse("command.give").unwrap();
        let both = PermissionSet::parse("command.give,command.give.others").unwrap();
        let one = |uid| {
            refused(
                give,
                PlayerSpec::Uid(uid),
                &[uid],
                &[],
                Caller::Player(ME),
                &held,
            )
        };

        assert_eq!(texts(one(OTHER)).as_deref(), Some("command.give.others"));
        assert_eq!(one(ME), None);
        let with_both = refused(
            give,
            PlayerSpec::Uid(OTHER),
            &[OTHER],
            &[],
            Caller::Player(ME),
            &both,
        );
        assert_eq!(with_both, None);
        let to_other = refused(
            give,
            PlayerSpec::Uid(ME),
            &[ME],
            &[OTHER],
            Caller::Player(ME),
            &held,
        );
        assert_eq!(texts(to_other).as_deref(), Some("command.give.others"));
        let console = refused(
            give,
            PlayerSpec::Uid(ME),
            &[ME],
            &[],
            Caller::Operator,
            &held,
        );
        assert!(console.is_some());
    }

    #[test]
    fn several_players_also_need_the_selector_grant() {
        let registry = give();
        let give = &registry.commands()[0];
        let held = PermissionSet::parse("command.give,command.give.others").unwrap();
        let many = PermissionSet::parse("command.give.others,command.selector.many").unwrap();

        let refused_all = refused(
            give,
            PlayerSpec::All,
            &[ME, OTHER],
            &[],
            Caller::Player(ME),
            &held,
        );
        let allowed = refused(
            give,
            PlayerSpec::World,
            &[ME, OTHER],
            &[],
            Caller::Operator,
            &many,
        );

        assert_eq!(texts(refused_all).as_deref(), Some("command.selector.many"));
        assert_eq!(allowed, None);
    }

    #[test]
    fn a_selector_that_is_only_the_caller_needs_neither_grant() {
        let registry = give();
        let give = &registry.commands()[0];
        let held = PermissionSet::parse("command.give").unwrap();

        for many in [PlayerSpec::World, PlayerSpec::All] {
            assert_eq!(
                refused(give, many, &[ME], &[], Caller::Player(ME), &held),
                None,
                "{many}"
            );
        }
    }
}
