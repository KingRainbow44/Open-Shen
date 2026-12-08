//! Mp play and scene mp play execs: the seam runs them on the play records.

use open_shen_ecs::prelude::*;
use open_shen_types::{Uid, Vec3};

use crate::activities::water_spirit;
use crate::ids::ActivityId;

/// Opens or closes the mp play of an `MpPlayMatchExcelConfigData` id.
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

/// Activates, opens or closes the scene play of a scene play id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToggleScenePlay {
    pub uid: Uid,
    pub play_id: u32,
    pub change: ScenePlayChange,
    pub activity_id: u32,
}

impl Intent for ToggleScenePlay {}

/// The seam's answer to a `ToggleScenePlay` open that went through.
///
/// A refused one gets none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScenePlayOpened {
    pub uid: Uid,
    pub activity_id: u32,
    pub play_id: u32,
}

impl Event for ScenePlayOpened {}

/// The mp play's scene play records.
///
/// Until the seam installs them no play is activated.
#[derive(Resource, Clone, Copy)]
pub struct ScenePlayReads {
    /// An open play reads false.
    pub activated: fn(&World, Entity, u32) -> bool,
}

impl Default for ScenePlayReads {
    fn default() -> Self {
        Self { activated: |_, _, _| false }
    }
}

/// The mp play's mp play records.
///
/// Until the seam installs them no play has a target.
#[derive(Resource, Clone, Copy)]
pub struct MpPlayReads {
    /// Zero for an entry without one.
    pub target_pos: fn(&World, Entity, u32) -> Option<Vec3>,
}

impl Default for MpPlayReads {
    fn default() -> Self {
        Self { target_pos: |_, _, _| None }
    }
}

pub(crate) fn mp_play_reads(world: &World) -> MpPlayReads {
    world
        .get_resource::<MpPlayReads>()
        .copied()
        .unwrap_or_default()
}

pub(crate) fn scene_play_reads(world: &World) -> ScenePlayReads {
    world
        .get_resource::<ScenePlayReads>()
        .copied()
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenePlayChange {
    Activate,
    Open,
    Close,
}

/// The scene mp play execs.
///
/// The water spirit swaps its held play on the answer.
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

    if change == ScenePlayChange::Close {
        water_spirit::scene_play_closed(world, player, activity, play_id);
    }

    let toggle = ToggleScenePlay { uid, play_id, change, activity_id: activity.0 };
    request(world, toggle);
}
