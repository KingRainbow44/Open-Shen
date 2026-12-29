use open_shen_ecs::prelude::Event;
use open_shen_types::{ChapterId, MainQuestId, QuestId, TalkId, Uid};

use crate::state::{ChapterState, ParentQuestState, QuestState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestStateChanged {
    pub uid: Uid,
    pub quest_id: QuestId,
    pub state: QuestState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParentQuestStateChanged {
    pub uid: Uid,
    pub main_id: MainQuestId,
    pub state: ParentQuestState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestGlobalVarChanged {
    pub uid: Uid,
    pub key: u32,
    pub value: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChapterStateChanged {
    pub uid: Uid,
    pub chapter_id: ChapterId,
    pub state: ChapterState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TalkFinished {
    pub uid: Uid,
    pub talk_id: TalkId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemGivingFinished {
    pub uid: Uid,
    pub giving_id: u32,
}

/// A gadget giving given or taken back.
///
/// The group of `group_id` in the player's scene hears it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GadgetGivingChanged {
    pub uid: Uid,
    pub giving_id: u32,
    pub group_id: u32,
    pub config_id: u32,
    pub change: GadgetGivingChange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GadgetGivingChange {
    Finished,
    TakenBack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BargainFinished {
    pub uid: Uid,
    pub bargain_id: u32,
    pub succeeded: bool,
}

/// Once per player a finished task rewarded or withheld, and per claimed encounter stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DailyTaskFinished {
    pub uid: Uid,
    pub rewarded: bool,
}

/// A daily task's variable changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DailyTaskVarChanged {
    pub uid: Uid,
    pub task_id: u32,
    pub index: u32,
    pub value: i32,
}

/// A personal line was unlocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PersonalLineUnlocked {
    pub uid: Uid,
    pub id: u32,
}

/// The running coop's save points after a save or a finish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainCoopSaved {
    pub uid: Uid,
    pub coop_id: u32,
    pub save_points: Vec<u32>,
}

/// One per temp var a save sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MainCoopVarSet {
    pub uid: Uid,
    pub coop_id: u32,
    pub key: u32,
    pub value: i32,
}

impl Event for QuestStateChanged {}
impl Event for ParentQuestStateChanged {}
impl Event for QuestGlobalVarChanged {}
impl Event for ChapterStateChanged {}
impl Event for TalkFinished {}
impl Event for ItemGivingFinished {}
impl Event for GadgetGivingChanged {}
impl Event for BargainFinished {}
impl Event for DailyTaskFinished {}
impl Event for DailyTaskVarChanged {}
impl Event for PersonalLineUnlocked {}
impl Event for MainCoopSaved {}
impl Event for MainCoopVarSet {}
