//! What this crate tells the rest of the server, and asks the world to do.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::ActionReason;
use open_shen_types::{GroupId, ItemCount, MonsterId, PointId, SceneId, Uid, Vec3};

use crate::CityId;
use crate::blossom::BagReward;

/// One per level reached, official `CityLevelupEvent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CityLevelChanged {
    pub uid: Uid,
    pub city_id: CityId,
    pub level: u32,
}

impl Event for CityLevelChanged {}

/// Official `replaceAmberWindWithNewGadgetId` in the owner's scene; it reads `param1Vec` only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CityActionRequested {
    pub uid: Uid,
    pub city_id: CityId,
    pub scene_id: SceneId,
    pub old_gadget_id: u32,
}

impl Intent for CityActionRequested {}

/// `EVENT_OFFERING_LEVELUP` for a loaded group, `param1` the offering and `param2` its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotifyOfferingGroup {
    pub uid: Uid,
    pub group_id: GroupId,
    pub offering_id: u32,
    pub level: u32,
}

impl Intent for NotifyOfferingGroup {}

/// `EVENT_UNLOCK_TRANS_POINT` for a loaded group of the scene; `param1` scene, `param2` point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotifyTransPointGroup {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub point_id: PointId,
    pub group_id: GroupId,
}

impl Intent for NotifyTransPointGroup {}

/// One per level reached, official `OfferingLevelupEvent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfferingLevelChanged {
    pub uid: Uid,
    pub offering_id: u32,
    pub level: u32,
}

impl Event for OfferingLevelChanged {}

/// Official `FinishBlossomProgressEvent`, once per player in the camp owner's world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlossomProgressFinished {
    pub uid: Uid,
    pub refresh_id: u32,
    /// A `BlossomRefreshType::code`.
    pub refresh_type: u32,
    /// The camp group's variables when the script set the reward state, as official reads them.
    pub group_variables: BTreeMap<String, i64>,
}

impl Event for BlossomProgressFinished {}

/// Official `tryGrantBagReward`'s player loop: each player near the camp's group takes the roll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrantBlossomBagReward {
    pub group_id: GroupId,
    pub reward: BagReward,
}

impl Intent for GrantBlossomBagReward {}

/// Official `CityReputationFinishRequest`, after the request's reward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReputationRequestFinished {
    pub uid: Uid,
    pub city_id: CityId,
    pub request_id: u32,
}

impl Event for ReputationRequestFinished {}

/// Official `AranaraCollectionStateChangeEvent`; player-quest's state cond re-checks on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AranaraStateChanged {
    pub uid: Uid,
    pub collection_type: u32,
    pub id: u32,
    pub state: u32,
}

impl Event for AranaraStateChanged {}

/// Official `RoutineFinishEvent`, once per player credited, guests included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoutineFinished {
    pub uid: Uid,
    pub routine_type: u32,
    pub routine_id: u32,
}

impl Event for RoutineFinished {}

/// Official `HuntingFinishEvent` and `HuntingFailEvent`; a give-up or a new week raises neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HuntingSettled {
    pub uid: Uid,
    pub outcome: HuntingOutcome,
}

impl Event for HuntingSettled {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HuntingOutcome {
    Finished,
    /// The time limit only.
    Failed,
}

/// A bounty's `abilityGroup` on or off one player's avatars, official's none filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HuntingAbilityGroup {
    pub uid: Uid,
    pub ability_group: String,
    pub change: AbilityChange,
}

impl Intent for HuntingAbilityGroup {}

/// The Natlan bounty monster in the owner's main scene, one per owner, run by the game seam.
#[derive(Clone, Debug, PartialEq)]
pub enum NatlanBountyMonster {
    /// `level` is the revised row level; the seam lifts it at `world_level` as a group's.
    Spawn {
        uid: Uid,
        monster_id: MonsterId,
        level: u32,
        world_level: u32,
        affixes: Vec<u32>,
        pos: Vec3,
    },
    /// Gone already (killed, or the scene left) is fine.
    Remove { uid: Uid },
}

impl Intent for NatlanBountyMonster {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityChange {
    Attach,
    Detach,
}

/// `EVENT_HUNTING_FINISH_FINAL` for the loaded final group, `param1` 1 on success, 0 on time out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotifyHuntingFinal {
    pub group_id: GroupId,
    pub succeeded: bool,
}

impl Intent for NotifyHuntingFinal {}
/// Official `GroupBundleFinishEvent`, after the reward; activities react to their own bundles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupBundleFinished {
    pub uid: Uid,
    pub bundle_id: u32,
}

impl Event for GroupBundleFinished {}

/// Official `RegionSearchFinishSearchEvent`, once per search reaching its total.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionSearchFinished {
    pub uid: Uid,
    pub play_id: u32,
    pub search_id: u32,
}

impl Event for RegionSearchFinished {}

/// A region search play's `abilityGroup` on or off one player's avatars, official's none filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionSearchAbilityGroup {
    pub uid: Uid,
    pub ability_group: String,
    pub change: AbilityChange,
}

impl Intent for RegionSearchAbilityGroup {}

/// A finish reward the bag refused; the seam lands it as official `Scene::dropItems`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropBundleReward {
    pub uid: Uid,
    pub items: Vec<ItemCount>,
    /// Where it lands when the owner has no current avatar.
    pub hint_group: GroupId,
    /// The roll's reason; its bag lines and trifles take it, as official `Scene::dropItems`.
    pub reason: ActionReason,
}

impl Intent for DropBundleReward {}
