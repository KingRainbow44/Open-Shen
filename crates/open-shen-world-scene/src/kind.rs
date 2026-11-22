use open_shen_ecs::prelude::*;
use open_shen_types::{SceneId, SceneType};

use crate::aoi::SightMode;
use crate::error::SceneError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SceneKind {
    BigWorld,
    Dungeon,
    Room,
    HomeWorld,
    HomeRoom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneLifetime {
    WithWorld,
    WhileOccupied,
}

impl SceneKind {
    /// Activity scenes, and hall world and beyond edit scenes (no `SceneType` code), are refused.
    pub fn from_type(scene: SceneId, ty: SceneType) -> Result<Self, SceneError> {
        match ty {
            SceneType::World => Ok(Self::BigWorld),
            SceneType::Dungeon => Ok(Self::Dungeon),
            SceneType::Room => Ok(Self::Room),
            SceneType::HomeWorld => Ok(Self::HomeWorld),
            SceneType::HomeRoom => Ok(Self::HomeRoom),
            SceneType::None | SceneType::Activity | SceneType::Unknown => {
                Err(SceneError::UnsupportedKind(scene, ty))
            }
        }
    }

    pub const fn world_kind(self) -> WorldKind {
        match self {
            Self::HomeWorld | Self::HomeRoom => WorldKind::Home,
            Self::BigWorld | Self::Dungeon | Self::Room => WorldKind::Big,
        }
    }

    /// Official `RoomScene` adds room sight; dungeons use the grid like the big world.
    pub const fn sight(self) -> SightMode {
        match self {
            Self::Room | Self::HomeRoom => SightMode::Room,
            Self::BigWorld | Self::Dungeon | Self::HomeWorld => SightMode::Grid,
        }
    }

    /// Official `isPlayerScene`: the owner's save keeps its points and forces.
    pub const fn is_player_scene(self) -> bool {
        matches!(self, Self::BigWorld | Self::Room)
    }

    pub const fn lifetime(self) -> SceneLifetime {
        match self {
            Self::BigWorld | Self::HomeWorld | Self::HomeRoom => SceneLifetime::WithWorld,
            Self::Dungeon | Self::Room => SceneLifetime::WhileOccupied,
        }
    }
}

#[derive(Component, Clone, Copy, Debug)]
pub struct SceneBigWorld;

#[derive(Component, Clone, Copy, Debug)]
pub struct SceneDungeon;

#[derive(Component, Clone, Copy, Debug)]
pub struct SceneRoom;

/// Both home kinds.
#[derive(Component, Clone, Copy, Debug)]
pub struct SceneHome;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_scenes_use_room_sight_and_dungeons_use_the_grid() {
        assert_eq!(SceneKind::Room.sight(), SightMode::Room);
        assert_eq!(SceneKind::HomeRoom.sight(), SightMode::Room);
        assert_eq!(SceneKind::Dungeon.sight(), SightMode::Grid);
        assert_eq!(SceneKind::BigWorld.sight(), SightMode::Grid);
        assert_eq!(SceneKind::HomeWorld.sight(), SightMode::Grid);
    }

    #[test]
    fn scene_types_map_to_kinds_and_unknown_types_are_unsupported() {
        let scene = SceneId(3);
        let kinds = [
            (SceneType::World, SceneKind::BigWorld),
            (SceneType::Dungeon, SceneKind::Dungeon),
            (SceneType::Room, SceneKind::Room),
            (SceneType::HomeWorld, SceneKind::HomeWorld),
            (SceneType::HomeRoom, SceneKind::HomeRoom),
        ];
        for (ty, kind) in kinds {
            assert_eq!(SceneKind::from_type(scene, ty).unwrap(), kind);
        }
        for ty in [SceneType::None, SceneType::Activity, SceneType::Unknown] {
            assert!(matches!(
                SceneKind::from_type(scene, ty),
                Err(SceneError::UnsupportedKind(SceneId(3), refused)) if refused == ty
            ));
        }
    }
}
