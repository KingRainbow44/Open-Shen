//! Stellar Reunion's relogin read and the privilege read the reward claims use.

use open_shen_ecs::prelude::*;
use open_shen_feature_reunion::{PrivilegeKind, ReunionReads, privilege_valid};
use open_shen_world_gadget::loot::reward::{PrivilegeClaim, ReunionPrivilegeRead};

use crate::login::{LoginInfo, LoginKind};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(ReunionReads { is_relogin });
        world.insert_resource(ReunionPrivilegeRead(privilege_read));
    });
}

fn is_relogin(world: &World, player: Entity) -> bool {
    world
        .get::<LoginInfo>(player)
        .is_some_and(|info| info.kind == LoginKind::Relogin)
}

fn privilege_read(world: &World, player: Entity, claim: PrivilegeClaim<'_>) -> bool {
    let (kind, sub_type) = match claim {
        PrivilegeClaim::Dungeon(dungeon_type) => (PrivilegeKind::Dungeon, dungeon_type),
        PrivilegeClaim::Blossom(refresh_type) => (PrivilegeKind::Blossom, refresh_type),
    };

    privilege_valid(world, player, kind, sub_type)
}
