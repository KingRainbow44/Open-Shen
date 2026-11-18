//! The avatar roster: obtaining avatars, the `Roster` index, the avatar save part and notifies.

mod info;
mod obtain;
mod persist;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::{AvatarId, SkillDepotId, UnixMillis};

pub use info::{avatar_data_notify, avatar_info, notify_all};
pub use obtain::{AddNotify, ObtainOutcome, obtain};
pub use persist::AVATARS;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarCore {
    pub level: u32,
    pub exp: u32,
    pub promote_level: u32,
    pub born: UnixMillis,
}

/// Only the current depot: per-depot skills wait for the depot rows' skill lists.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarDepots {
    pub current: SkillDepotId,
}

/// Player entity, runtime only: every formal avatar by id, rebuilt on `Spawned`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster(BTreeMap<AvatarId, Entity>);

pub fn by_id(world: &World, player: Entity, avatar_id: AvatarId) -> Option<Entity> {
    world.get::<Roster>(player)?.0.get(&avatar_id).copied()
}

/// Formal avatars; 0 means the born screen has not been passed yet.
pub fn count(world: &World, player: Entity) -> usize {
    world
        .get::<Roster>(player)
        .map_or(0, |roster| roster.0.len())
}

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.persist(AVATARS);
    registrar.on_player(PlayerPhase::Spawned, on_spawned);
    registrar.login_notify(LoginRank(500), notify_all);
}

fn on_spawned(world: &mut World, player: Entity) {
    let children: Vec<Entity> = world
        .get::<Children>(player)
        .map(|children| children.iter().copied().collect())
        .unwrap_or_default();
    let mut roster = Roster::default();
    for child in children {
        let Some(avatar) = world.get::<Avatar>(child) else {
            continue;
        };
        if world.get::<AvatarCore>(child).is_some() {
            roster.0.insert(avatar.avatar_id, child);
            info::write_scene_info(world, child);
        }
    }
    world.entity_mut(player).insert(roster);
}
