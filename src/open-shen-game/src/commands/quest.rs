//! `quest`: accept, finish or fail a player's quest steps, end or roll back mains, set vars.

use open_shen_commands::{
    ArgType, Args, CommandDef, Failure, LookupKey, NodeDef, TargetRule, arg, command, literal,
    player,
};
use open_shen_player_quest::state::QUEST_VAR_COUNT;
use open_shen_transport::admin::{AdminOp, QuestAction, QuestOp, admin_op};

use super::handler::{Handler, OpBuilder};
use super::stock_op;

/// Also on `SPLIT_COMMANDS`, so the grant migration denies it to holders who lacked it.
const FORCE_NODE: &str = "command.quest.force";

pub(super) fn quest() -> CommandDef<Handler> {
    let force = literal("force").value().requires(FORCE_NODE);
    let accept = arg("quest", ArgType::lookup(LookupKey::Quest))
        .runs(Handler::Op(accept_op))
        .optional(force);

    command("quest", "command.quest")
        .alias("q")
        .summary("Accept, finish or fail a player's quests, or clear, finish or roll back a main.")
        .target(TargetRule::Online)
        .then(
            literal("accept")
                .summary("Accept a quest step; force skips the startability gate.")
                .then(player().then(accept)),
        )
        .then(
            verb("finish", LookupKey::RunningQuest, finish_op)
                .summary("Finish a running quest step, as its own finish would."),
        )
        .then(
            verb("fail", LookupKey::RunningQuest, fail_op)
                .summary("Fail a running quest step, running its fail execs."),
        )
        .then(
            verb("clear", LookupKey::MainQuest, clear_op)
                .summary("Clear a main quest and its steps, so it can start again."),
        )
        .then(
            verb("finish-parent", LookupKey::MainQuest, finish_parent_op)
                .summary("Finish a running main quest and its open steps."),
        )
        .then(
            verb("rollback", LookupKey::MainQuest, rollback_op)
                .summary("Offer a running main quest's steps again from its first."),
        )
        .then(
            literal("var")
                .summary("Set one of a started main quest's quest vars.")
                .then(player().then(main_quest().then(var_index().then(value(var_op))))),
        )
        .then(
            literal("global")
                .summary("Set a quest global var.")
                .then(player().then(global_var().then(value(global_op)))),
        )
}

fn main_quest() -> NodeDef<Handler> {
    arg("main_quest", ArgType::lookup(LookupKey::MainQuest))
}

fn var_index() -> NodeDef<Handler> {
    arg("index", ArgType::int(0, QUEST_VAR_COUNT as i64 - 1))
}

fn global_var() -> NodeDef<Handler> {
    arg("global_var", ArgType::int(0, i64::from(u32::MAX)))
}

fn value(build: OpBuilder) -> NodeDef<Handler> {
    let ty = ArgType::int(i64::from(i32::MIN), i64::from(i32::MAX));

    arg("value", ty).runs(Handler::Op(build))
}

/// `<verb> <player> <quest>`.
fn verb(name: &str, key: LookupKey, build: OpBuilder) -> NodeDef<Handler> {
    let id = match key {
        LookupKey::MainQuest => "main_quest",
        _ => "quest",
    };

    literal(name).then(player().then(arg(id, ArgType::lookup(key)).runs(Handler::Op(build))))
}

fn accept_op(args: &Args) -> Result<AdminOp, Failure> {
    let quest = quest_op(QuestAction::ACCEPT, args.id("quest")?);

    Ok(stock_op(admin_op::Op::Quest(QuestOp {
        force: args.has("force"),
        ..quest
    })))
}

fn finish_op(args: &Args) -> Result<AdminOp, Failure> {
    let quest = quest_op(QuestAction::FINISH, args.id("quest")?);

    Ok(stock_op(admin_op::Op::Quest(quest)))
}

fn fail_op(args: &Args) -> Result<AdminOp, Failure> {
    let quest = quest_op(QuestAction::FAIL, args.id("quest")?);

    Ok(stock_op(admin_op::Op::Quest(quest)))
}

fn clear_op(args: &Args) -> Result<AdminOp, Failure> {
    let quest = quest_op(QuestAction::CLEAR, args.id("main_quest")?);

    Ok(stock_op(admin_op::Op::Quest(quest)))
}

fn finish_parent_op(args: &Args) -> Result<AdminOp, Failure> {
    let quest = quest_op(QuestAction::FINISH_PARENT, args.id("main_quest")?);

    Ok(stock_op(admin_op::Op::Quest(quest)))
}

fn rollback_op(args: &Args) -> Result<AdminOp, Failure> {
    let quest = quest_op(QuestAction::ROLLBACK, args.id("main_quest")?);

    Ok(stock_op(admin_op::Op::Quest(quest)))
}

fn var_op(args: &Args) -> Result<AdminOp, Failure> {
    let quest = quest_op(QuestAction::VAR, args.id("main_quest")?);

    Ok(stock_op(admin_op::Op::Quest(QuestOp {
        index: args.u32("index")?,
        value: var_value(args)?,
        ..quest
    })))
}

fn global_op(args: &Args) -> Result<AdminOp, Failure> {
    let quest = quest_op(QuestAction::GLOBAL, args.u32("global_var")?);

    Ok(stock_op(admin_op::Op::Quest(QuestOp {
        value: var_value(args)?,
        ..quest
    })))
}

fn var_value(args: &Args) -> Result<i32, Failure> {
    let value = args.i64("value")?;

    i32::try_from(value)
        .map_err(|_| Failure::internal(format!("{value} does not fit a quest var.")))
}

fn quest_op(action: QuestAction, quest_id: u32) -> QuestOp {
    QuestOp { action, quest_id, ..QuestOp::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::testing::{Ran, op, refused, run_as};

    fn refused_as(held: &str, line: &str) -> Option<String> {
        match run_as(quest(), held, line) {
            Ran::Refused(lines) => lines.into_iter().next(),
            _ => None,
        }
    }

    fn quested(line: &str) -> (QuestAction, u32, bool) {
        match op(quest(), line) {
            admin_op::Op::Quest(quest) => (quest.action, quest.quest_id, quest.force),
            other => panic!("{line} built {other:?}"),
        }
    }

    #[test]
    fn quest_takes_the_verb_then_the_target_then_the_quest() {
        assert_eq!(
            quested("quest accept @s 35104"),
            (QuestAction::ACCEPT, 35104, false)
        );
        assert_eq!(
            quested("q ACCEPT @s 35104 force"),
            (QuestAction::ACCEPT, 35104, true)
        );
        assert_eq!(
            quested("quest finish Lumine 35104"),
            (QuestAction::FINISH, 35104, false)
        );
        assert_eq!(
            quested("quest clear @s 351"),
            (QuestAction::CLEAR, 351, false)
        );
        assert_eq!(
            quested("quest finish-parent @100000002 351"),
            (QuestAction::FINISH_PARENT, 351, false)
        );
    }

    #[test]
    fn fail_rollback_var_and_global_take_the_target_then_their_ids_and_values() {
        let set = |line| match op(quest(), line) {
            admin_op::Op::Quest(quest) => (quest.action, quest.quest_id, quest.index, quest.value),
            other => panic!("{line} built {other:?}"),
        };

        assert_eq!(set("quest fail @s 35104"), (QuestAction::FAIL, 35104, 0, 0));
        assert_eq!(
            set("q rollback Lumine 351"),
            (QuestAction::ROLLBACK, 351, 0, 0)
        );
        assert_eq!(
            set("quest var @s 351 39 -2"),
            (QuestAction::VAR, 351, 39, -2)
        );
        assert_eq!(
            set("quest global @s 1001 2"),
            (QuestAction::GLOBAL, 1001, 0, 2)
        );
        for line in [
            "quest fail @s 35104 force",
            "quest var @s 351 40 1",
            "quest var @s 351 0",
            "quest global @s 1001 2147483648",
            "quest rollback 351",
        ] {
            assert!(refused(quest(), line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn force_follows_accept_only_and_the_retired_forms_are_refused() {
        for line in [
            "quest finish @s 35104 force",
            "quest accept @s 35104 --force",
            "quest accept 35104",
            "quest @s accept 35104",
        ] {
            assert!(refused(quest(), line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn force_needs_its_own_grant_on_top_of_accept() {
        let accept = "command.quest.accept";

        assert_eq!(refused_as(accept, "quest accept @s 35104"), None);
        assert_eq!(
            refused_as(accept, "quest accept @s 35104 force").as_deref(),
            Some(
                "Error: You do not have the permission command.quest.force, which this command needs."
            )
        );
    }

    #[test]
    fn a_wildcard_with_one_subcommand_denied_runs_every_other_subcommand() {
        let held = "command.quest.*,-command.quest.clear";

        assert_eq!(refused_as(held, "quest accept @s 35104"), None);
        assert!(refused_as(held, "quest clear @s 351").is_some());
        assert!(refused_as("*,-command.quest", "quest finish @s 35104").is_some());
    }
}
