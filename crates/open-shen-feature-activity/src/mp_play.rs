//! Official `OPEN_MP_PLAY` and `CLOSE_MP_PLAY`: the seam runs them on 071's mp play records.

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;

/// Official `openMpPlay` or `closeMpPlay` of an `MpPlayMatchExcelConfigData` id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToggleMpPlay {
    pub uid: Uid,
    pub play_id: u32,
    pub change: MpPlayChange,
}

impl Intent for ToggleMpPlay {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MpPlayChange {
    Open,
    Close,
}
