//! Ids, values and enums shared by every Open Shen crate.

#[macro_use]
mod macros;

mod entity;
mod enums;
mod fight_prop;
mod ids;
mod item;
mod math;
mod retcode;
mod time;

pub use entity::{EntityCategory, EntityId, EntityIdError};
pub use enums::{ElementType, ItemType, LifeState, PlayerDieType, SceneType, WeaponType};
pub use fight_prop::FightProp;
pub use ids::{
    AbilityHash, AccountId, AvatarId, BlockId, ChapterId, ConfigId, DropId, DungeonId, GadgetId,
    GroupId, Guid, ItemId, MainQuestId, MonsterId, NpcId, PeerId, PointId, QuestId, RewardId,
    SceneId, SkillDepotId, SkillId, TalkId, Uid,
};
pub use item::ItemCount;
pub use math::{Vec2, Vec3};
pub use retcode::Retcode;
pub use time::UnixMillis;
