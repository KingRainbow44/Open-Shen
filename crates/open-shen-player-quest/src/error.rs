use open_shen_types::{MainQuestId, QuestId, Retcode};

use crate::gate::BlockReason;

#[derive(Debug, thiserror::Error)]
pub enum QuestError {
    #[error("quest {0} has no row")]
    UnknownQuest(QuestId),
    #[error("main quest {0} has no row")]
    UnknownMain(MainQuestId),
    #[error("main quest {0} is blocked: {1:?}")]
    Blocked(MainQuestId, Vec<BlockReason>),
    #[error("quest {0} already exists")]
    Exists(QuestId),
    #[error("quest {0} is not live")]
    NotLive(QuestId),
    #[error("parent {0} is not live")]
    ParentNotLive(MainQuestId),
    #[error("parent {0} has ended")]
    ParentEnded(MainQuestId),
    #[error("accept conds of {0} do not hold")]
    CondsNotMet(QuestId),
    #[error("single-mode quest {0} refused in multiplayer")]
    SingleMode(QuestId),
    #[error("parent {0} is finished and not repeatable")]
    ParentDone(MainQuestId),
    #[error("quest {0} is not under the current coop point")]
    CoopPoint(QuestId),
    #[error("quest {0} is not a rewind step")]
    NotRewind(QuestId),
}

impl QuestError {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::UnknownQuest(_)
            | Self::UnknownMain(_)
            | Self::NotLive(_)
            | Self::ParentNotLive(_) => Retcode::QUEST_NOT_EXIST,
            _ => Retcode::FAIL,
        }
    }
}
