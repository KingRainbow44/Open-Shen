//! Official mp play and scene mp play execs: the seam runs them on 071's play records.

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;

use crate::ids::ActivityId;
use crate::water_spirit;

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

/// Official `activateScenePlay`, `openScenePlay` or `closeScenePlay` of a scene play id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToggleScenePlay {
    pub uid: Uid,
    pub play_id: u32,
    pub change: ScenePlayChange,
    /// Closed once this play opens, as official `WaterSpiritActivity` does with the one it held.
    pub replaces: Option<u32>,
}

impl Intent for ToggleScenePlay {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenePlayChange {
    Activate,
    Open,
    Close,
}

/// Official `execAction`'s scene mp play execs, the water spirit's held play kept as it opens.
pub(crate) fn toggle_scene_play(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    play_id: u32,
    change: ScenePlayChange,
) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let replaces = match change {
        ScenePlayChange::Open => water_spirit::scene_play_opened(world, player, activity, play_id),
        ScenePlayChange::Close => {
            water_spirit::scene_play_closed(world, player, activity, play_id);
            None
        }
        ScenePlayChange::Activate => None,
    };

    let toggle = ToggleScenePlay {
        uid,
        play_id,
        change,
        replaces,
    };
    request(world, toggle);
}
