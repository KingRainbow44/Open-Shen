use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_types::{ChapterId, DungeonId, MainQuestId, QuestId};

/// The 7.2 client copies this many quest vars from every parent, where 3.4 kept 5.
pub const QUEST_VAR_COUNT: usize = 40;

/// Wire values: proto `QuestState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum QuestState {
    #[default]
    None = 0,
    Unstarted = 1,
    Unfinished = 2,
    Finished = 3,
    Failed = 4,
}

/// Wire values: `ParentQuest.parent_quest_state`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum ParentQuestState {
    #[default]
    None = 0,
    Finished = 1,
    Failed = 2,
    Canceled = 3,
}

/// Wire values: proto `ChapterState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum ChapterState {
    #[default]
    Invalid = 0,
    UnableToBegin = 1,
    Begin = 2,
    End = 3,
}

macro_rules! from_code {
    ($name:ident { $($variant:ident),* }) => {
        impl $name {
            pub const fn code(self) -> u32 {
                self as u32
            }

            pub fn from_code(code: u32) -> Option<Self> {
                [$(Self::$variant),*].into_iter().find(|state| state.code() == code)
            }
        }
    };
}

from_code!(QuestState { None, Unstarted, Unfinished, Finished, Failed });
from_code!(ParentQuestState { None, Finished, Failed, Canceled });
from_code!(ChapterState { Invalid, UnableToBegin, Begin, End });
from_code!(DungeonSettle { Finished, Failed });

/// Whether a chapter's current state reached the client yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Notified {
    #[default]
    No,
    Yes,
}

/// A live sub quest: accepted, and its parent not ended yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubQuest {
    pub id: QuestId,
    pub main: MainQuestId,
    pub state: QuestState,
    /// One counter per finish content, in data order.
    pub finish_progress: Vec<u32>,
    pub fail_progress: Vec<u32>,
    pub accept_time_secs: u32,
    pub start_time_secs: u32,
    pub start_game_minutes: u32,
    /// The row's `isMpBlock`, so the co-op checks walk the book without a table lookup.
    pub mp_block: bool,
    /// The row has a `banType`: the 7.2 client sends no `JoinPlayerSceneReq` while it runs.
    pub client_mp_ban: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParentQuest {
    pub id: MainQuestId,
    pub state: ParentQuestState,
    /// Each child's last state, recorded when the parent finished.
    pub children: BTreeMap<QuestId, QuestState>,
    pub quest_vars: [i32; QUEST_VAR_COUNT],
    /// Bumped on every server var write, and the client sends it back with its own writes.
    pub quest_var_seq: u32,
    pub reward_index: u32,
    pub total_finish_count: u32,
    pub today_finish_count: u32,
    pub last_finish_time_secs: u32,
    pub accept_time_secs: u32,
    /// Key to the unix second `INIT_TIME_VAR` last ran.
    pub time_vars: BTreeMap<u32, u32>,
    /// The deduction words unlocked so far, by word id.
    pub inference_words: BTreeMap<u32, WordState>,
    pub inference_conclusions: BTreeSet<u32>,
    /// Unsaved: only a cancel reads it, to release the quest team lock.
    pub lock_team: bool,
    /// The 7.2 quest checks' results, by check id.
    pub check_records: BTreeMap<u32, CheckRecord>,
}

/// A 7.2 quest check's result, which the client files under the check id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckRecord {
    pub is_success: bool,
    pub dice_point: u32,
    pub total_point: u32,
    /// The `QuestCheckBonusExcelConfigData` rows that added their points.
    pub bonus_ids: Vec<u32>,
}

/// One unlocked deduction word.
///
/// `unlocked_by` is `None` for a `defaultUnlock` word.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WordState {
    pub unlocked_by: Option<u32>,
    pub interpreted: Done,
    pub associated: Done,
    /// The partner the client linked. 7.2 lets a word list several.
    pub associated_with: Option<u32>,
    pub submitted: Done,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Done {
    #[default]
    No,
    Yes,
}

impl Done {
    pub fn is_yes(self) -> bool {
        self == Self::Yes
    }
}

impl From<bool> for Done {
    fn from(done: bool) -> Self {
        if done { Self::Yes } else { Self::No }
    }
}

impl ParentQuest {
    pub fn new(id: MainQuestId) -> Self {
        Self {
            id,
            state: ParentQuestState::None,
            children: BTreeMap::new(),
            quest_vars: [0; QUEST_VAR_COUNT],
            quest_var_seq: 0,
            reward_index: 0,
            total_finish_count: 0,
            today_finish_count: 0,
            last_finish_time_secs: 0,
            accept_time_secs: 0,
            time_vars: BTreeMap::new(),
            inference_words: BTreeMap::new(),
            inference_conclusions: BTreeSet::new(),
            lock_team: false,
            check_records: BTreeMap::new(),
        }
    }
}

/// Saved values: the dungeon settle map's 1 and 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DungeonSettle {
    Finished = 1,
    Failed = 2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chapter {
    pub id: ChapterId,
    pub state: ChapterState,
    pub notified: Notified,
}

/// The player's quests.
///
/// A finished parent stays for ever, a failed or cancelled one is dropped.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct QuestBook {
    pub(crate) quests: BTreeMap<QuestId, SubQuest>,
    pub(crate) parents: BTreeMap<MainQuestId, ParentQuest>,
    pub(crate) chapters: BTreeMap<ChapterId, Chapter>,
    /// Chapters a quest was accepted into while pre-open.
    pub(crate) pre_open_chapters: BTreeSet<ChapterId>,
    /// Only values that differ from the row default.
    pub(crate) global_vars: BTreeMap<u32, i32>,
    /// Each dungeon's last settle since the login refresh.
    pub(crate) last_dungeon_settle: BTreeMap<DungeonId, DungeonSettle>,
    /// Cleared only by queued triggers, so a logout saves it.
    pub(crate) unsettled_dungeon: Option<DungeonId>,
    /// The main in focus mode, which only the quest menu enters.
    pub(crate) focus: Option<MainQuestId>,
}

impl QuestBook {
    /// Test support: a book holding only `parents`, public for other crates' tests.
    #[doc(hidden)]
    pub fn with_parents(parents: impl IntoIterator<Item = ParentQuest>) -> Self {
        let parents = parents.into_iter().map(|parent| (parent.id, parent));
        Self { parents: parents.collect(), ..Self::default() }
    }

    /// Test support: adds live `quests` and `chapters`, public for other crates' tests.
    #[doc(hidden)]
    pub fn with_live(
        mut self,
        quests: impl IntoIterator<Item = SubQuest>,
        chapters: impl IntoIterator<Item = Chapter>,
    ) -> Self {
        self.quests
            .extend(quests.into_iter().map(|quest| (quest.id, quest)));
        self.chapters
            .extend(chapters.into_iter().map(|chapter| (chapter.id, chapter)));

        self
    }

    /// A book holding only `main`'s parent and live steps.
    pub fn of_main(&self, main: MainQuestId) -> Self {
        let quests = self.quests.values().filter(|quest| quest.main == main);
        let parents = self.parents.get(&main).cloned();

        Self {
            quests: quests.map(|quest| (quest.id, quest.clone())).collect(),
            parents: parents.map(|parent| (main, parent)).into_iter().collect(),
            ..Self::default()
        }
    }

    /// The live quest first, then the state its ended parent recorded, else `None`.
    pub fn state(&self, quest: QuestId, main: MainQuestId) -> QuestState {
        if let Some(live) = self.quests.get(&quest) {
            return live.state;
        }
        self.parents
            .get(&main)
            .and_then(|parent| parent.children.get(&quest))
            .copied()
            .unwrap_or_default()
    }

    pub fn quest(&self, quest: QuestId) -> Option<&SubQuest> {
        self.quests.get(&quest)
    }

    pub fn parent(&self, main: MainQuestId) -> Option<&ParentQuest> {
        self.parents.get(&main)
    }

    pub fn chapter(&self, chapter: ChapterId) -> Option<&Chapter> {
        self.chapters.get(&chapter)
    }

    pub fn quests(&self) -> impl Iterator<Item = &SubQuest> {
        self.quests.values()
    }

    pub fn parents(&self) -> impl Iterator<Item = &ParentQuest> {
        self.parents.values()
    }

    /// Only the values that differ from their row default.
    pub fn global_vars(&self) -> &BTreeMap<u32, i32> {
        &self.global_vars
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_reads_a_removed_child_from_its_parent() {
        let mut book = QuestBook::default();
        let mut parent = ParentQuest::new(MainQuestId(351));
        parent.children.insert(QuestId(35100), QuestState::Finished);
        book.parents.insert(parent.id, parent);
        book.quests.insert(
            QuestId(35101),
            SubQuest {
                id: QuestId(35101),
                main: MainQuestId(351),
                state: QuestState::Unfinished,
                ..SubQuest::default()
            },
        );

        assert_eq!(
            book.state(QuestId(35100), MainQuestId(351)),
            QuestState::Finished
        );
        assert_eq!(
            book.state(QuestId(35101), MainQuestId(351)),
            QuestState::Unfinished
        );
    }

    #[test]
    fn a_quest_without_a_parent_record_reads_as_none() {
        let book = QuestBook::default();

        assert_eq!(
            book.state(QuestId(35100), MainQuestId(351)),
            QuestState::None
        );
    }

    #[test]
    fn state_codes_round_trip_and_reject_values_outside_the_enum() {
        assert_eq!(QuestState::from_code(3), Some(QuestState::Finished));
        assert_eq!(QuestState::from_code(5), None);
        assert_eq!(
            ParentQuestState::from_code(3),
            Some(ParentQuestState::Canceled)
        );
        assert_eq!(ChapterState::from_code(2), Some(ChapterState::Begin));
        assert_eq!(ChapterState::End.code(), 3);
    }
}
