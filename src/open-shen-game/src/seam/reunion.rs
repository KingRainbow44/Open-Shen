//! Stellar Reunion's relogin read.

use open_shen_ecs::prelude::*;
use open_shen_feature_reunion::ReunionReads;

use crate::login::{LoginInfo, LoginKind};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| world.insert_resource(ReunionReads { is_relogin }));
}

fn is_relogin(world: &World, player: Entity) -> bool {
    world
        .get::<LoginInfo>(player)
        .is_some_and(|info| info.kind == LoginKind::Relogin)
}
