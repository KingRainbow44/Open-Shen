use open_shen_types::{Retcode, Uid};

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
    #[error("energy charge seal battles are not built")]
    EnergyChargeSeal,
    #[error("player {0:?} is not in this world")]
    NotInWorld(Uid),
}

impl PlayError {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::UnknownGallery(_) => Retcode::NOT_FOUND_CONFIG,
            Self::GalleryRefused { code, .. } => *code,
            Self::NotASeal | Self::SealBusy | Self::EnergyChargeSeal | Self::NotInWorld(_) => {
                Retcode::FAIL
            }
        }
    }
}
