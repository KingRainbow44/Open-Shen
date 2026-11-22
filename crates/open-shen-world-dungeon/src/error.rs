use open_shen_types::{DungeonId, PointId, Retcode, SceneId};

#[derive(Debug, thiserror::Error)]
pub enum DungeonError {
    #[error("dungeon {0} is not in the pack")]
    UnknownDungeon(DungeonId),
    #[error("entity is not in a dungeon scene")]
    NotInDungeon,
    #[error("dungeon {0} refused: {1:?}")]
    Refused(DungeonId, Retcode),
    #[error("point {0} is not a way point of scene {1}")]
    BadPoint(PointId, SceneId),
    #[error("refused: {0}")]
    Rejected(&'static str),
}

impl DungeonError {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::UnknownDungeon(_) => Retcode::NOT_FOUND_CONFIG,
            Self::NotInDungeon | Self::BadPoint(..) | Self::Rejected(_) => Retcode::FAIL,
            Self::Refused(_, retcode) => *retcode,
        }
    }
}
