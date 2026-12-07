//! Events the crate publishes, which the seam writes into the quest facts.

use open_shen_ecs::prelude::Event;
use open_shen_types::Uid;

use crate::ids::{ActivityCondId, ActivityId, ActivityScheduleId};
use crate::play::PlayOutcome;
use crate::record::CondState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityStarted {
    pub uid: Uid,
    pub activity_id: ActivityId,
    pub schedule_id: ActivityScheduleId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivitySettled {
    pub uid: Uid,
    pub activity_id: ActivityId,
    pub schedule_id: ActivityScheduleId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityCondChanged {
    pub uid: Uid,
    pub activity_id: ActivityId,
    pub cond_id: ActivityCondId,
    pub state: CondState,
}

/// The update-quest trigger event, after `update_quest_content` counted `key`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityTriggerUpdated {
    pub uid: Uid,
    pub activity_id: ActivityId,
    pub key: u32,
}

/// The quest trigger event, once per unfinished delivery quest a watcher fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityTriggerFailed {
    pub uid: Uid,
    pub activity_id: ActivityId,
}

/// The flower theme finish event, once per theme a player satisfies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IrodoriFlowerThemeFinished {
    pub uid: Uid,
    pub theme_id: u32,
}

/// The poetry min progress event, once a theme's scans reach its minimum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IrodoriPoetryMinReached {
    pub uid: Uid,
    pub theme_id: u32,
}

/// The poetry theme finish event, once per filled poem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IrodoriPoetryFilled {
    pub uid: Uid,
    pub theme_id: u32,
}

/// An accumulable exhibition write landed.
///
/// `accumulable` is the value after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExhibitionAccumulated {
    pub uid: Uid,
    pub exhibition_id: u32,
    pub accumulable: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityPlaySettled {
    pub uid: Uid,
    pub activity_id: ActivityId,
    pub outcome: PlayOutcome,
    pub score: u32,
}

impl Event for ActivityStarted {}
impl Event for ActivitySettled {}
impl Event for ActivityCondChanged {}
impl Event for ActivityPlaySettled {}
impl Event for ActivityTriggerUpdated {}
impl Event for ActivityTriggerFailed {}
impl Event for IrodoriFlowerThemeFinished {}
impl Event for IrodoriPoetryFilled {}
impl Event for IrodoriPoetryMinReached {}
impl Event for ExhibitionAccumulated {}
