//! Ids, values and enums shared by every Open Shen crate.

#[macro_use]
mod macros;

mod codes;
mod command_grants;
mod ids;
mod math;
mod permission;
mod season;
mod session;
mod time;

pub use codes::enums::{
    ElementType, EquipType, ItemType, LifeState, PlayerDieType, SceneType, WeaponType,
};
pub use codes::fight_prop::FightProp;
pub use codes::retcode::Retcode;
pub use command_grants::{GrantMigration, SPLIT_COMMANDS, SplitCommand};
pub use ids::entity::{EntityCategory, EntityId, EntityIdError};
pub use ids::item::ItemCount;
pub use ids::{
    AbilityHash, AccountId, ActivityScheduleId, AvatarId, BlockId, ChapterId, ConfigId, DropId,
    DungeonId, GadgetId, GroupId, Guid, ItemId, ItemLimitType, MainQuestId, MonsterId, NpcId,
    PeerId, PointId, QuestId, RewardId, SceneId, SkillDepotId, SkillId, TalkId, Uid,
};
pub use macros::shared_prefix;
pub use math::{Vec2, Vec3};
pub use permission::{PermissionError, PermissionNode, PermissionSet};
pub use season::{LocalWindow, Season, SeasonRow, current_season, next_season};
pub use session::{ClientSeq, CloseReason};
pub use time::{TimeZone, UnixMillis, UnknownTimeZone};
