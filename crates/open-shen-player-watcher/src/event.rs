use open_shen_ecs::prelude::Event;
use open_shen_types::Uid;

use crate::global::push_tips::PushTipsState;
use crate::state::{WatcherId, WatcherStatus};

/// On every change of a live watcher, which owners match on `watcher_id.kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WatcherProgressed {
    pub uid: Uid,
    pub watcher_id: WatcherId,
    pub cur: u32,
    pub total: u32,
    pub status: WatcherStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PushTipsChanged {
    pub uid: Uid,
    pub push_tips_id: u32,
    pub state: PushTipsState,
}

impl Event for WatcherProgressed {}
impl Event for PushTipsChanged {}
