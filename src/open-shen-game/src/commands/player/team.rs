//! `team set`: a player's field team, as Party Setup would send it.

use open_shen_commands::{
    ArgType, Args, CommandDef, Failure, LookupKey, Reply, TargetRule, arg, command, literal,
    player, text,
};
use open_shen_ecs::prelude::{Entity, ObjectGuid, World, target_uid};
use open_shen_player_core::avatar::by_id;
use open_shen_transport::admin::AdminError;
use open_shen_types::{AvatarId, Guid, Retcode, Uid};

use crate::commands::line::handler::Handler;

pub(in crate::commands) fn team() -> CommandDef<Handler> {
    let avatars = ArgType::repeat(ArgType::lookup(LookupKey::Avatar), 1);

    command("team", "command.team")
        .summary("Replace a player's field team, the first avatar leading it.")
        .target(TargetRule::Online)
        .then(literal("set").then(player().then(arg("avatars", avatars).runs(Handler::World(set)))))
}

/// The Party Setup screen's `SetUpAvatarTeamReq` on the current team, every check applied.
fn set(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let ids = args.ids("avatars")?;
    let uid = target_uid(world, player)?;
    let guids = guids(world, player, uid, &ids)?;
    crate::seam::set_up_current_team(world, player, &guids).map_err(|retcode| {
        Failure::refused(AdminError::Rejected(Retcode(retcode.0)).message(args.locale()))
    })?;

    let ids: Vec<String> = ids.iter().map(u32::to_string).collect();

    Ok(Reply::success(text!(
        "Set the team of player {uid:player} to {ids:value}.",
        uid,
        ids = ids.join(", ")
    )))
}

/// The owned avatars' guids, in the order given, the first one leading the team.
fn guids(world: &World, player: Entity, uid: Uid, ids: &[u32]) -> Result<Vec<Guid>, Failure> {
    let mut guids = Vec::with_capacity(ids.len());
    for &id in ids {
        let guid =
            by_id(world, player, AvatarId(id)).and_then(|avatar| world.get::<ObjectGuid>(avatar));
        let guid = guid
            .ok_or_else(|| Failure::not_found(format!("Player {uid} does not own avatar {id}.")))?;
        guids.push(guid.0);
    }

    Ok(guids)
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::{AddNotify, obtain};
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::commands::testing::{ME, TRAVELLER, XINGQIU, avatar_world, refused, world_args};

    #[test]
    fn team_set_takes_the_target_then_one_or_more_avatars() {
        let args = world_args(team(), "team SET @s 10000025 10000901");

        assert_eq!(args.ids("avatars"), Ok(vec![XINGQIU, TRAVELLER]));
        for line in ["team set 10000025", "team set @s", "team @s set 10000025"] {
            assert!(refused(team(), line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn the_guids_follow_the_given_order_and_refuse_an_avatar_not_owned() {
        let (mut world, player) = avatar_world();
        let reason = ActionReasonType::GM;
        obtain(
            &mut world,
            player,
            AvatarId(XINGQIU),
            reason,
            AddNotify::Skip,
        );
        let guid = |id| {
            let avatar = by_id(&world, player, AvatarId(id)).unwrap();
            world.get::<ObjectGuid>(avatar).unwrap().0
        };

        let ordered = guids(&world, player, ME, &[XINGQIU, TRAVELLER]);
        let missing = guids(&world, player, ME, &[TRAVELLER, 10000030]);

        assert_eq!(ordered, Ok(vec![guid(XINGQIU), guid(TRAVELLER)]));
        let missing = missing.unwrap_err().text.to_plain();
        assert_eq!(missing, "Player 100000001 does not own avatar 10000030.");
    }
}
