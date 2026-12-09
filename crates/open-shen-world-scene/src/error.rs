use open_shen_ecs::prelude::*;
use open_shen_types::{EntityId, QuestId, Retcode, SceneId, SceneType, TalkId, Uid};

use crate::ids::{LevelTagId, SceneTagId, WeatherAreaId};

#[derive(Debug, thiserror::Error)]
pub enum SceneError {
    #[error("scene {0} is not in the resource pack")]
    UnknownScene(SceneId),
    #[error("scene {0} has type {1:?}, which this server does not run")]
    UnsupportedKind(SceneId, SceneType),
    #[error("scene {0} belongs to a {1:?} world, not this one")]
    OtherWorld(SceneId, WorldKind),
    #[error("entity id space exhausted in this scene")]
    IdsExhausted,
    #[error("entity id {0:?} is already taken")]
    IdTaken(EntityId),
    #[error("entity id {0:?} is malformed, of another category or its index is in use")]
    InvalidId(EntityId),
    #[error("{0} does not exist or is not a scene")]
    UnknownEntity(Entity),
    #[error("world already has four peers")]
    WorldFull,
    #[error("{0} is not a player entity in a scene")]
    NotInScene(Entity),
    #[error("game time {game_time} plus {extra_days} days is out of range")]
    GameTimeOutOfRange { game_time: u32, extra_days: u32 },
    #[error("{0} does not own the scene it is in")]
    NotSceneOwner(Uid),
    #[error("tag {tag:?} does not belong to scene {scene}")]
    ForeignTag { scene: SceneId, tag: SceneTagId },
    #[error("scene tag {0:?} has no row")]
    UnknownTag(SceneTagId),
    #[error("quest {quest} isn't running, or talk {talk} isn't its parent's")]
    QuestNotRunning { quest: QuestId, talk: TalkId },
    #[error("scene {0} has no tags the owner can reach")]
    UnreachableTags(SceneId),
    #[error("level tag {tag:?} does not belong to scene {scene}")]
    ForeignLevelTag { scene: SceneId, tag: LevelTagId },
    #[error("level tag {0:?} is already active")]
    LevelTagActive(LevelTagId),
    #[error("weather area {0:?} has no row")]
    UnknownWeatherArea(WeatherAreaId),
    #[error("weather area {0:?} is already open")]
    WeatherAreaOpen(WeatherAreaId),
    #[error("weather area {0:?} is not open")]
    WeatherAreaNotOpen(WeatherAreaId),
    #[error("climate area {area} of scene {scene} has no config")]
    UnknownClimateArea { scene: SceneId, area: u32 },
    #[error("the scene still waits on cutscene {0}")]
    CutSceneWaiting(u32),
}

impl SceneError {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::UnknownScene(_) => Retcode::INVALID_SCENE_ID,
            Self::NotInScene(_) => Retcode::CUR_SCENE_IS_NULL,
            Self::UnknownTag(_) => Retcode::NOT_FOUND_CONFIG,
            _ => Retcode::FAIL,
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::Retcode as WireRetcode;

    use super::*;

    #[test]
    fn scene_retcodes_match_the_protocol() {
        let pairs = [
            (Retcode::AREA_NOT_IN_SCENE, WireRetcode::AREA_NOT_IN_SCENE),
            (Retcode::INVALID_SCENE_ID, WireRetcode::INVALID_SCENE_ID),
            (Retcode::IN_TRANSFER, WireRetcode::IN_TRANSFER),
            (
                Retcode::ENTER_SCENE_TOKEN_INVALID,
                WireRetcode::ENTER_SCENE_TOKEN_INVALID,
            ),
            (Retcode::CUR_SCENE_IS_NULL, WireRetcode::CUR_SCENE_IS_NULL),
            (Retcode::POINT_TOO_FAR, WireRetcode::POINT_TOO_FAR),
            (Retcode::NOT_FOUND_CONFIG, WireRetcode::NOT_FOUND_CONFIG),
        ];
        for (ours, wire) in pairs {
            assert_eq!(ours.0, wire.0, "{wire:?}");
        }
    }
}
