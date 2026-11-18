use open_shen_ecs::prelude::*;
use open_shen_types::GadgetId;
use open_shen_world_scene::error::SceneError;

#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error("gadget {0} is not in GadgetExcelConfigData")]
    UnknownGadget(GadgetId),
    #[error(transparent)]
    Scene(#[from] SceneError),
}

#[derive(Debug, thiserror::Error)]
pub enum GadgetError {
    #[error("{0:?} is not a gadget")]
    NotAGadget(Entity),
    #[error("{0:?} is not a worktop")]
    NotAWorktop(Entity),
}
