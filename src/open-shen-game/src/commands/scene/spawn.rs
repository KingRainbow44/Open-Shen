//! `spawn monster|gadget`: entities at a player, or some metres ahead of them.

use std::ops::RangeInclusive;

use open_shen_commands::{
    ArgType, Args, CommandDef, Failure, LookupKey, ParamDef, TargetRule, arg, command, literal,
    param, player,
};
use open_shen_transport::admin::{AdminOp, SpawnKind, SpawnOp, admin_op};

use crate::commands::line::handler::Handler;
use crate::commands::stock_op;

/// The executor checks these again: `admin.command` also arrives from other senders.
pub(crate) const SPAWN_COUNT: RangeInclusive<u32> = 1..=50;
pub(crate) const MONSTER_LEVEL: RangeInclusive<u32> = 1..=200;
pub(crate) const SPAWN_AHEAD_M: RangeInclusive<u32> = 0..=100;

pub(in crate::commands) fn spawn() -> CommandDef<Handler> {
    let affixes = ArgType::repeat(ArgType::lookup(LookupKey::MonsterAffix), 1);
    let monster = arg("monster", ArgType::lookup(LookupKey::Monster))
        .optional(arg("affixes", affixes))
        .param(count())
        .param(param("lv", "level", within(&MONSTER_LEVEL)).summary("The monsters' level."))
        .param(ahead())
        .runs(Handler::Op(monster_op));
    let gadget = arg("gadget", ArgType::lookup(LookupKey::SpawnableGadget))
        .param(count())
        .param(ahead())
        .runs(Handler::Op(gadget_op));

    command("spawn", "command.spawn")
        .summary("Spawn monsters or gadgets at a player.")
        .target(TargetRule::Online)
        .then(
            literal("monster")
                .summary("Spawn monsters, with affixes, at a level.")
                .then(player().then(monster)),
        )
        .then(
            literal("gadget")
                .summary("Spawn gadgets.")
                .then(player().then(gadget)),
        )
}

fn count() -> ParamDef {
    param("x", "count", within(&SPAWN_COUNT)).summary("How many to spawn.")
}

fn ahead() -> ParamDef {
    param("ah", "ahead", within(&SPAWN_AHEAD_M)).summary("Metres ahead of the player.")
}

fn within(range: &RangeInclusive<u32>) -> ArgType {
    ArgType::int(i64::from(*range.start()), i64::from(*range.end()))
}

fn monster_op(args: &Args) -> Result<AdminOp, Failure> {
    Ok(stock_op(admin_op::Op::Spawn(SpawnOp {
        kind: SpawnKind::MONSTER,
        id: args.id("monster")?,
        count: args.u32_or("count", 1)?,
        level: args.u32_or("level", 1)?,
        affixes: match args.get("affixes") {
            Some(_) => args.ids("affixes")?,
            None => Vec::new(),
        },
        ahead_m: args.u32_or("ahead", 0)?,
        ..SpawnOp::default()
    })))
}

/// A gadget has no level or affixes, so level 0 travels for it.
fn gadget_op(args: &Args) -> Result<AdminOp, Failure> {
    Ok(stock_op(admin_op::Op::Spawn(SpawnOp {
        kind: SpawnKind::GADGET,
        id: args.id("gadget")?,
        count: args.u32_or("count", 1)?,
        ahead_m: args.u32_or("ahead", 0)?,
        ..SpawnOp::default()
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::testing::{op, refused};

    fn spawned(line: &str) -> SpawnOp {
        match op(spawn(), line) {
            admin_op::Op::Spawn(spawn) => spawn,
            other => panic!("{line} built {other:?}"),
        }
    }

    #[test]
    fn spawn_monster_takes_affixes_then_named_count_level_and_ahead_in_any_order() {
        let spawn = spawned("spawn monster @s 21010101 7 8 x5 lv=90 ahead=3");

        assert_eq!(spawn.kind, SpawnKind::MONSTER);
        assert_eq!(
            (spawn.id, spawn.affixes.as_slice()),
            (21010101, &[7, 8][..])
        );
        assert_eq!((spawn.count, spawn.level, spawn.ahead_m), (5, 90, 3));
        let plain = spawned("spawn monster @s 21010101");
        assert_eq!((plain.count, plain.level, plain.ahead_m), (1, 1, 0));
        assert!(plain.affixes.is_empty());
    }

    #[test]
    fn spawn_gadget_takes_a_count_and_ahead_but_no_level() {
        let spawn = spawned("spawn gadget @s 70211101 ah5 count=2");

        assert_eq!((spawn.kind, spawn.id), (SpawnKind::GADGET, 70211101));
        assert_eq!((spawn.count, spawn.level, spawn.ahead_m), (2, 0, 5));
        assert!(refused(super::spawn(), "spawn gadget @s 70211101 lv5").starts_with("Error: "));
    }

    #[test]
    fn spawn_refuses_the_retired_forms_and_values_out_of_range() {
        for line in [
            "spawn monster 21010101",
            "spawn monster @s 21010101 --ahead 5",
            "spawn monster @s 21010101 x51",
            "spawn gadget @s 70211101 ah101",
            "spawn npc @s 1",
        ] {
            assert!(refused(spawn(), line).starts_with("Error: "), "{line}");
        }
    }
}
