//! `fishing cast`: a player's fishing pool chooses a fish, as a cast landing on the pool would.

use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, Reply, TargetRule, arg, command, literal, player, text,
};
use open_shen_ecs::prelude::{Entity, World, WorldCommand, WorldExec};
use open_shen_player_core::item;
use open_shen_transport::admin::AdminError;
use open_shen_types::{EntityId, ItemId};
use open_shen_world_gadget::fish_pool;

pub(crate) fn fishing() -> WorldCommand {
    let fish = arg("fish", ArgType::int(1, i64::from(u32::MAX)));
    let bait = arg("bait", ArgType::lookup(LookupKey::FishBait))
        .optional(fish)
        .runs(cast as WorldExec);

    command("fishing", "command.fishing")
        .summary("Make a player's fishing pool choose a fish for the next bite.")
        .target(TargetRule::Online)
        .then(
            literal("cast")
                .summary("Choose the named fish entity, else the pool's first, for that bait.")
                .then(player().then(bait)),
        )
}

/// GM `FISHING CAST`, mid-cast too to skip the wait; the bite onward stays the client's.
fn cast(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let bait = ItemId(args.id("bait")?);
    let target = match args.get("fish") {
        Some(_) => Some(EntityId::from_raw(args.u32("fish")?)),
        None => None,
    };

    let has_bait = item::count(world, player, bait) >= 1;
    let fish = fish_pool::cast_by_gm(world, player, bait, has_bait, target).map_err(|retcode| {
        Failure::refused(AdminError::Rejected(retcode).message(args.locale()))
    })?;

    Ok(Reply::success(text!(
        "The pool chose fish {fish:value} for bait {bait:value}.",
        fish = fish.raw(),
        bait = bait.0
    )))
}

#[cfg(test)]
mod tests {
    use open_shen_commands::CommandDef;

    use crate::commands::line::handler::Handler;
    use crate::commands::testing::parsed;

    fn fishing() -> CommandDef<Handler> {
        super::fishing().map_runs(Handler::World)
    }

    #[test]
    fn fishing_cast_takes_the_target_a_bait_and_an_optional_fish() {
        let bare = parsed(fishing(), "fishing CAST @s 111023").unwrap();
        let named = parsed(fishing(), "fishing cast @s 111023 33554433").unwrap();

        assert_eq!(bare.id("bait").unwrap(), 111_023);
        assert!(!bare.has("fish"));
        assert_eq!(named.u32("fish").unwrap(), 33_554_433);
        for line in [
            "fishing cast 111023",
            "fishing cast 111023 @s",
            "fishing hook @s 111023",
            "fishing cast @s 111023 fish",
            "fishing cast @s 1 2 3",
        ] {
            assert!(
                parsed(fishing(), line).unwrap_err().starts_with("Error: "),
                "{line}"
            );
        }
    }
}
