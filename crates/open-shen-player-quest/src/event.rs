use open_shen_ecs::prelude::Event;
use open_shen_types::{ChapterId, MainQuestId, QuestId, Uid};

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

impl Event for QuestStateChanged {}
impl Event for ParentQuestStateChanged {}
impl Event for QuestGlobalVarChanged {}
impl Event for ChapterStateChanged {}
