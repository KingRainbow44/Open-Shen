use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::HideAndSeekCamp;
use open_shen_types::{ConfigId, DungeonId, GroupId, RewardId, SceneId, Uid};

use crate::gallery::{GalleryId, GalleryResult};
use crate::seal::SealKind;

/// Official `GalleryStartEvent`, once the gallery is past its prepare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GalleryStarted {
    pub scene: Entity,
    /// This run's; a later run of the same gallery id spawns a new one.
    pub gallery: Entity,
    pub gallery_id: GalleryId,
    pub owner: Uid,
    pub players: Vec<Uid>,
}

impl Event for GalleryStarted {}

/// One per gallery player still in the world; 032 builds 062's `PlaySettle` from it.
#[derive(Clone, Debug, PartialEq)]
pub struct GallerySettled {
    pub scene: Entity,
    /// The run's, despawned by the time this is handled.
    pub gallery: Entity,
    pub gallery_id: GalleryId,
    pub uid: Uid,
    pub result: GalleryResult,
}

impl Event for GallerySettled {}

/// Official `SealBattleEndEvent` to the starter; quests read it as `SEAL_BATTLE_RESULT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SealBattleEnded {
    pub uid: Uid,
    pub kind: SealKind,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub win: bool,
}

impl Event for SealBattleEnded {}

/// Official `ChessMultistagePlay::onDungeonSettle`'s `ChessActivity::onDungeonSettle`, per player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChessDungeonSettled {
    pub uid: Uid,
    pub dungeon_id: DungeonId,
    pub success: bool,
    /// Official `countTowerNum`: the play's standing towers, as at its end once it ended.
    pub tower_count: u32,
}

impl Event for ChessDungeonSettled {}

/// Official `MechanicusDungeonSettleEvent`, per settled play player; a cancel raises none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MechanicusDungeonSettled {
    pub uid: Uid,
    pub dungeon_id: DungeonId,
    pub success: bool,
    pub kill_monsters: u32,
}

impl Event for MechanicusDungeonSettled {}

/// Official `FleurFairDungeonFinishEvent`, one per scene player at the fleur fair play's end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FleurFairDungeonFinished {
    pub uid: Uid,
    pub success: bool,
    pub gallery_cost_s: u32,
    pub boss_cost_s: u32,
    pub min_energy: u32,
    pub gallery_ids: Vec<u32>,
    /// The play's uid values of this uid, the scripts' `watcher_*` counters among them.
    pub uid_values: BTreeMap<String, i32>,
    /// The boss stage's ability groups this uid got.
    pub buff_num: u32,
}

impl Event for FleurFairDungeonFinished {}

/// Official `onDungeonSettle` on a won dungeon, per settled player: the section's success reward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FleurFairDungeonWon {
    pub uid: Uid,
    pub reward_id: RewardId,
}

impl Event for FleurFairDungeonWon {}

/// `switch_team` past its checks: the game seam lends each uid's slot of the scene's context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharAmusementTeamSwitch {
    pub scene: Entity,
    pub uids: Vec<Uid>,
}

impl Event for CharAmusementTeamSwitch {}

/// Official `onEnd`'s `CharAmusementActivity::onMultistagePlayEnd`, one per scene player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharAmusementEnded {
    pub uid: Uid,
    pub stage_id: u32,
    pub success: bool,
    /// The gallery stages' summed cost times; 0 on a failure, as official.
    pub cost_time_s: u32,
}

impl Event for CharAmusementEnded {}

/// Official `onEnd`'s `HideAndSeekActivity::onHideAndSeekEnd`, for the owner's activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HideAndSeekEnded {
    pub owner: Uid,
    pub play_index: u32,
}

impl Event for HideAndSeekEnded {}

/// Official `onPostEnterScene`'s first entry: the game seam counts the player's identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HideAndSeekEntered {
    pub uid: Uid,
    pub activity_id: u32,
    pub camp: HideAndSeekCamp,
}

impl Event for HideAndSeekEntered {}

/// Official `doPlayerDisappearPunish`'s players at a matched seek's settle, for the game to ban.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HideAndSeekDisappeared {
    pub activity_id: u32,
    pub match_id: u32,
    pub players: Vec<(Uid, Disappearance)>,
}

impl Event for HideAndSeekDisappeared {}

/// How a player standing in the play's scene at the settle went missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disappearance {
    /// Still disconnected at the settle.
    Disconnected,
    /// Back, after missing this much of the seek.
    Away { secs: u32 },
}

/// Official `ScenePlayBattleSettleEvent` to every world player, plus its result event on a win.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenePlayBattleSettled {
    pub owner: Uid,
    pub play_id: u32,
    pub play_type: u32,
    pub is_win: bool,
    pub cost_time: u32,
    pub score: u32,
    pub players: Vec<SettledPlayer>,
}

impl Event for ScenePlayBattleSettled {}

/// A scene play battle enabled or cleared, so the seam refreshes the match facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScenePlayBattleToggled {
    pub owner: Uid,
    pub play_id: u32,
    pub enabled: bool,
}

impl Event for ScenePlayBattleToggled {}

/// A world player at the settle, with its battle uid values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettledPlayer {
    pub uid: Uid,
    pub values: BTreeMap<String, i64>,
}
