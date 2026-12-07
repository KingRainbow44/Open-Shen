use open_shen_ecs::prelude::*;
use open_shen_types::SceneId;

/// On each player entity, written by the seam (`players: 1` when co-op ends, never removed).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldFacts {
    pub scene_id: SceneId,
    /// Players in this world, this one included.
    pub players: u32,
    pub in_own_world: bool,
    pub is_host: bool,
    pub in_dungeon: bool,
    /// The world's own mp flag: a home world, or a big world its owner turned multiplayer.
    pub world_mp: bool,
}

/// Alone and at home, so a player with no facts written yet acts single-player.
impl Default for WorldFacts {
    fn default() -> Self {
        Self {
            scene_id: SceneId::default(),
            players: 1,
            in_own_world: true,
            is_host: true,
            in_dungeon: false,
            world_mp: false,
        }
    }
}

impl WorldFacts {
    pub fn of(world: &World, player: Entity) -> Self {
        world.get::<Self>(player).copied().unwrap_or_default()
    }

    /// Whether the world is multiplayer or a home world, another player is in it, or it is a visit.
    pub fn in_mp(&self) -> bool {
        self.world_mp || self.players > 1 || !self.in_own_world
    }
}

/// World resource of every avatar on the field, of every player, written by the seam.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct FieldAvatars(pub Vec<Entity>);
