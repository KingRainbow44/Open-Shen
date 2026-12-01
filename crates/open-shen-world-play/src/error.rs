use open_shen_types::{GadgetId, GroupId, Retcode, Uid};

use crate::gallery::GalleryId;

#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    #[error("gallery {0:?} is not in the pack")]
    UnknownGallery(GalleryId),
    #[error("gallery {id:?} refused: {code:?}")]
    GalleryRefused { id: GalleryId, code: Retcode },
    #[error("entity is not a seal gadget")]
    NotASeal,
    #[error("a seal battle is already running on this gadget")]
    SealBusy,
    #[error("player {0:?} is not in this world")]
    NotInWorld(Uid),
    #[error("a multistage play needs at least one uid")]
    NoMultistagePlayers,
    #[error("group {group:?} already runs multistage play {play_index}")]
    MultistageExists { group: GroupId, play_index: u32 },
    #[error("multistage play type {0} is not built")]
    MultistageKind(u32),
    #[error("multistage play refused: {0}")]
    MultistageRefused(&'static str),
    #[error("the multistage play has no setter for {0}")]
    NoPlayValueSetter(String),
    #[error("scene play {0} has no battle")]
    NoScenePlayBattle(u32),
    #[error("scene play {0}'s battle is in the wrong state")]
    ScenePlayBattleState(u32),
    #[error("scene play entry {0} is not in the pack")]
    UnknownScenePlayEntry(u32),
    #[error("gadget {0} is not in the pack")]
    UnknownGadget(GadgetId),
}

impl PlayError {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::UnknownGallery(_) => Retcode::FAIL,
            Self::GalleryRefused { code, .. } => *code,
            Self::NotASeal | Self::SealBusy | Self::NotInWorld(_) => Retcode::FAIL,
            Self::NoMultistagePlayers
            | Self::MultistageExists { .. }
            | Self::MultistageKind(_)
            | Self::MultistageRefused(_)
            | Self::NoPlayValueSetter(_) => Retcode::FAIL,
            Self::NoScenePlayBattle(_)
            | Self::ScenePlayBattleState(_)
            | Self::UnknownScenePlayEntry(_)
            | Self::UnknownGadget(_) => Retcode::FAIL,
        }
    }
}
