//! Official `guest_ban_drop_`: the script bits that keep co-op guests out of a creature's drops.

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;

use crate::monster::hate::in_monster_scene;

/// The script's nonzero `guest_ban_drop`, on a group monster or gadget.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GuestBanDrop(pub u32);

impl GuestBanDrop {
    /// Official `MonsterGuestBanDrop`; `DIE_EXP` (1) has no reader.
    pub(crate) const MONSTER_DIE_LUA: u32 = 2;
    pub(crate) const MONSTER_DIE_EXCEL: u32 = 4;
    pub(crate) const MONSTER_DIE_ACTIVITY: u32 = 8;
    pub(crate) const MONSTER_DROP_HP: u32 = 16;
    pub(crate) const MONSTER_SUBFIELD: u32 = 32;
    /// Official `GadgetGuestBanDrop`.
    pub(crate) const GADGET_DIE_LUA: u32 = 1;
    pub(crate) const GADGET_SUBFIELD: u32 = 2;
}

/// Official `owner_player_vec` when `bit` is set: the world owner alone, else nobody.
pub(crate) fn drop_players(world: &World, entity: Entity, bit: u32, players: Vec<Uid>) -> Vec<Uid> {
    let banned = world
        .get::<GuestBanDrop>(entity)
        .is_some_and(|ban| ban.0 & bit != 0);
    if !banned {
        return players;
    }

    let owner = world.resource::<WorldOwner>().uid;
    // The entity's scene stands in for official's unrecovered drop surround range.
    if in_monster_scene(world, entity, owner) {
        vec![owner]
    } else {
        Vec::new()
    }
}
