//! `home`: unlock a player's Serenitea Pot realm module, or set their home trust rank.

use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, Reply, TargetRule, arg, command, literal, player, text,
};
use open_shen_ecs::prelude::{Entity, GameData, PlayerUid, World, WorldCommand, WorldExec};
use open_shen_feature_home::unlock::{HomeModuleId, unlock_module};
use open_shen_proto::game::Retcode as ProtoRetcode;
use open_shen_transport::admin::AdminError;
use open_shen_types::Retcode;

pub(crate) fn home() -> WorldCommand {
    // Official GM `HOME UNLOCK_MODULE` checks no module row, so an id passes unchecked too.
    let module = arg("module", ArgType::lookup_unchecked(LookupKey::HomeModule));
    let rank = arg("rank", ArgType::int(0, i64::from(u32::MAX)));

    command("home", "command.home")
        .summary("Unlock a Serenitea Pot realm, or set the home trust rank of a player.")
        .target(TargetRule::Online)
        .then(
            literal("unlock_module")
                .summary("Unlock a realm module; the first one also creates the home.")
                .then(player().then(module.runs(unlock as WorldExec))),
        )
        .then(
            literal("level")
                .summary("Set the trust rank of the player's own home.")
                .then(player().then(rank.runs(level as WorldExec))),
        )
}

fn unlock(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let module = args.id("module")?;
    unlock_module(world, player, HomeModuleId(module), false);

    Ok(Reply::success(text!(
        "Unlocked home module {module:value}.",
        module
    )))
}

fn level(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let rank = args.u32("rank")?;
    let data = world.resource::<GameData>().0.clone();
    if data.home().levels.get(rank).is_none() {
        return Err(Failure::not_found(format!(
            "There is no trust rank {rank}."
        )));
    }

    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    let uid = uid.ok_or_else(|| Failure::not_found("The target is not a player."))?;
    // The seam answers with the proto's `Retcode`, the router's words take the types one.
    let refused =
        |retcode: ProtoRetcode| AdminError::Rejected(Retcode(retcode.0)).message(args.locale());
    crate::seam::home::set_level_by_gm(world, player, rank)
        .map_err(|retcode| Failure::refused(refused(retcode)))?;

    Ok(Reply::success(text!(
        "Set the trust rank of player {uid:player} to {rank:value}.",
        uid,
        rank
    ))
    .line("An unloaded home starts first, and a failure there shows only in the server log."))
}

#[cfg(test)]
mod tests {
    use open_shen_commands::CommandDef;

    use crate::commands::line::handler::Handler;
    use crate::commands::testing::parsed;

    fn home() -> CommandDef<Handler> {
        super::home().map_runs(Handler::World)
    }

    #[test]
    fn home_takes_the_verb_then_the_target_then_a_module_or_a_rank() {
        let unlock = parsed(home(), "home UNLOCK_MODULE @s 4").unwrap();
        let level = parsed(home(), "home level Lumine 9").unwrap();

        assert_eq!(unlock.id("module").unwrap(), 4);
        assert!(unlock.has("unlock_module"));
        assert_eq!(level.u32("rank").unwrap(), 9);
        for line in [
            "home unlock_module 1",
            "home 1 unlock_module",
            "home unlock_module @s",
            "home unlock_module @s 1 2",
            "home level @s x",
            "home realm @s 1",
        ] {
            assert!(
                parsed(home(), line).unwrap_err().starts_with("Error: "),
                "{line}"
            );
        }
    }
}
