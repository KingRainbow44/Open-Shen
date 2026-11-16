//! Ids, values and enums shared by every Open Shen crate.

#[macro_use]
mod macros;

mod ids;

pub use ids::{
    AbilityHash, AccountId, AvatarId, BlockId, ChapterId, ConfigId, DropId, DungeonId, GadgetId,
    GroupId, Guid, ItemId, MainQuestId, MonsterId, NpcId, PeerId, PointId, QuestId, RewardId,
    SceneId, SkillDepotId, SkillId, TalkId, Uid,
};
