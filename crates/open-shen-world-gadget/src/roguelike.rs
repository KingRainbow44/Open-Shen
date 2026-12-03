//! Official `RoguelikeOperatorComp`: the room a roguelike operator gadget belongs to.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::RoguelikeGadgetInfo;

/// Set by its spawner; the room's state is kept current, as official reads it live.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoguelikeOperator {
    pub cell_config_id: u32,
    pub cell_id: u32,
    pub cell_type: u32,
    pub cell_state: u32,
}

impl RoguelikeOperator {
    pub(crate) fn info(&self) -> RoguelikeGadgetInfo {
        RoguelikeGadgetInfo {
            cell_config_id: self.cell_config_id,
            cell_type: self.cell_type,
            cell_state: self.cell_state,
            cell_id: self.cell_id,
            ..RoguelikeGadgetInfo::default()
        }
    }
}
