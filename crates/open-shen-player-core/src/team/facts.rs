use open_shen_ecs::prelude::*;
use open_shen_types::SceneId;

/// On each player entity; the seam writes it (`players: 1` when co-op ends, never removed).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldFacts {
    pub scene_id: SceneId,
    /// Players in this world, this one included.
    pub players: u32,
    pub in_own_world: bool,
    pub is_host: bool,
    pub in_dungeon: bool,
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
        }
    }
}

impl WorldFacts {
    pub fn of(world: &World, player: Entity) -> Self {
        world.get::<Self>(player).copied().unwrap_or_default()
    }

    /// The official `isInMpMode`: another player here, or a visit to someone else's world.
    pub fn in_mp(&self) -> bool {
        self.players > 1 || !self.in_own_world
    }
}

/// World resource: every avatar on the field, of every player; the seam writes it.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct FieldAvatars(pub Vec<Entity>);
