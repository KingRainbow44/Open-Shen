//! The Theater's act settle: a `DUNGEON_ROLE_COMBAT` dungeon's settle info from feature-role-combat.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::dungeon_settle_notify::Detail;
use open_shen_world_dungeon::DungeonSettled;

const ROLE_COMBAT_DUNGEON: &str = "DUNGEON_ROLE_COMBAT";

/// The creator's act settle, when the dungeon is a Theater one and a run is going.
pub(super) fn settle_detail(world: &mut World, settled: &DungeonSettled) -> Option<Detail> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().dungeons.get(settled.dungeon_id)?;
    if row.dungeon_type != ROLE_COMBAT_DUNGEON {
        return None;
    }
    let player = world
        .resource::<PlayerIndex>()
        .get(settled.result.creator)?;

    let use_time = u32::try_from(settled.result.use_time.as_secs()).unwrap_or(u32::MAX);
    let info = open_shen_feature_role_combat::on_act_settled(world, player, use_time)?;
    Some(Detail::RoleCombatSettleInfo(info))
}
