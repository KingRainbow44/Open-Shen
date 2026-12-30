use open_shen_ecs::prelude::*;
use open_shen_resources::SubfieldEntityType;
use open_shen_types::{ConfigId, GadgetId, MonsterId, NpcId, Uid};
use open_shen_world_group::GroupError;
use open_shen_world_group::spawn::SpawnError as GroupSpawnError;
use open_shen_world_scene::error::SceneError;

#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error("gadget {0} is not in GadgetExcelConfigData")]
    UnknownGadget(GadgetId),
    #[error("monster {0} is not in MonsterExcelConfigData")]
    UnknownMonster(MonsterId),
    #[error("npc {0} is not in NpcExcelConfigData")]
    UnknownNpc(NpcId),
    /// A prop row with no curve at this level fails the gadget's init.
    #[error("gadget {0} has no GadgetCurveExcelConfigData row for level {1}")]
    NoGadgetCurve(GadgetId, u32),
    /// A monster whose describe names an empty lab is refused.
    #[error("describe {describe} has no special names in lab {lab}")]
    EmptySpecialNameLab { describe: u32, lab: u32 },
    #[error(transparent)]
    Scene(#[from] SceneError),
}

impl From<SpawnError> for GroupSpawnError {
    fn from(error: SpawnError) -> Self {
        let (table, id) = match error {
            SpawnError::UnknownGadget(id) => ("GadgetExcelConfigData", id.0),
            SpawnError::UnknownMonster(id) => ("MonsterExcelConfigData", id.0),
            SpawnError::UnknownNpc(id) => ("NpcExcelConfigData", id.0),
            SpawnError::NoGadgetCurve(_, level) => ("GadgetCurveExcelConfigData", level),
            SpawnError::EmptySpecialNameLab { lab, .. } => {
                ("MonsterSpecialNameExcelConfigData", lab)
            }
            SpawnError::Scene(error) => return Self::Scene(error),
        };
        Self::NoRow { table, id }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GadgetError {
    #[error("{0:?} is not a gadget")]
    NotAGadget(Entity),
    #[error("{0:?} is not a worktop")]
    NotAWorktop(Entity),
    #[error("{0:?} is not a platform")]
    NotAPlatform(Entity),
    #[error("{0:?} is not a gear")]
    NotAGear(Entity),
    #[error("{0:?} is not a monster")]
    NotAMonster(Entity),
    #[error("{0:?} does not move on curves")]
    NotACurveGadget(Entity),
    #[error("route {0} is not in the route data")]
    UnknownRoute(u32),
    #[error("{0:?} follows a point array, its route id is fixed")]
    FixedRoute(Entity),
    #[error("{0:?} is already moving")]
    Started(Entity),
    #[error("{0} can have no train where they are")]
    NoPlayerTrain(Uid),
}

/// Why a gadget play call did nothing, -1 to Lua.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlayError {
    #[error("{0:?} has no gadget play")]
    NoPlay(Entity),
    #[error("{0:?}'s gadget play is already started")]
    Started(Entity),
    #[error("{0:?}'s gadget play is not started")]
    NotStarted(Entity),
    #[error("the scene owner has no open mp play {0}")]
    MpPlayClosed(u32),
    #[error("value {0} is above the int32 range")]
    ValueTooLarge(u32),
    #[error("the uid list is empty")]
    NoUids,
}

/// Why `create_player_vehicle` made no vehicle.
#[derive(Debug, thiserror::Error)]
pub enum VehicleError {
    #[error("gadget {0} is no Vehicle with a vehicle config")]
    NotAVehicle(GadgetId),
    #[error(transparent)]
    Spawn(#[from] SpawnError),
}

/// Why `drop_subfield` dropped nothing, -1 to Lua.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SubfieldError {
    #[error("{0:?} is neither a gadget nor a monster")]
    NotACreature(Entity),
    #[error("{0:?} {1} has no subfield row")]
    NoRow(SubfieldEntityType, u32),
    #[error("{0:?} {1} has dropped its {2} subfields")]
    MaxCount(SubfieldEntityType, u32, u32),
    #[error("{0:?} is in no scene")]
    NotInScene(Entity),
    #[error("{0:?} {1} has no subfield {2:?}")]
    NoSubfield(SubfieldEntityType, u32, String),
}

/// The start is refused on this too.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("no readable CONST_VALUE_ENV_ANIMAL_REFRESH slots 1 and 2 in ConstValueExcelConfigData")]
pub struct NoEnvAnimalRefresh;

/// Why `chest::blossom::create` made no chest, -1 to Lua.
#[derive(Debug, thiserror::Error)]
pub enum BlossomChestError {
    #[error("config {0} already has a live gadget")]
    Alive(ConfigId),
    #[error(transparent)]
    Group(#[from] GroupError),
}
