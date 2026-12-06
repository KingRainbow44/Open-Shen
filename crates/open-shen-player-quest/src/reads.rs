//! World state the conds, content refreshes and talk handlers read, via seam-installed fns.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::achievement::Status as AchievementStatus;
use open_shen_types::{
    ConfigId, DungeonId, EntityId, GadgetId, GroupId, ItemId, QuestId, SceneId, Uid, Vec3,
};

/// Wire `Achievement.Status` codes, as `WorldReads::achievement_status` returns them.
pub(crate) const ACHIEVEMENT_UNFINISHED: u32 = AchievementStatus::UNFINISHED.0.cast_unsigned();
pub(crate) const ACHIEVEMENT_FINISHED: u32 = AchievementStatus::FINISHED.0.cast_unsigned();
pub(crate) const ACHIEVEMENT_REWARD_TAKEN: u32 = AchievementStatus::REWARD_TAKEN.0.cast_unsigned();

/// Reads answer "unknown" (the checks yes) until the seam installs the world's.
#[derive(Resource, Clone, Copy)]
pub struct WorldReads {
    /// The player's scene and current avatar position; `None` with no scene or mid-transfer.
    pub location: fn(&World, Entity) -> Option<(SceneId, Vec3)>,
    /// Official `getCurScene`: an entry the client has not answered still holds the old scene.
    pub cur_scene: fn(&World, Entity) -> Option<SceneId>,
    /// Level tags active in the player's current scene.
    pub level_tags: fn(&World, Entity) -> Vec<u32>,
    /// The state of a loaded group gadget, in whichever scene holds the group.
    pub gadget_state: fn(&World, GroupId, ConfigId) -> Option<u32>,
    pub game_minutes: fn(&World) -> Option<u64>,
    /// Official `getSceneIdByGroupId`: the scene whose scripts hold the group.
    pub group_scene: fn(&World, GroupId) -> Option<SceneId>,
    /// Official `findGroupInfoConfig`'s `pos`: where the scene's block lists the group.
    pub group_pos: fn(&World, GroupId) -> Option<Vec3>,
    /// Official `isCurAvatarOnScene`; answers yes until the seam installs the world's.
    pub cur_avatar_on_scene: fn(&World, Entity) -> bool,
    /// A current avatar not `LIFE_ALIVE`; no avatar, or no seam, reads no.
    pub cur_avatar_dead: fn(&World, Entity) -> bool,
    /// Found or loaded now in a scene the player's group execs reach; yes until installed.
    pub reaches_group: fn(&mut World, Uid, SceneId, GroupId) -> bool,
    /// Official `getCurDungeonId`: the dungeon the player stands in, if any.
    pub cur_dungeon: fn(&World, Entity) -> Option<DungeonId>,
    /// Official `SceneScriptConfig::findDummyPointScriptConfig`: a named point's position.
    pub dummy_point: fn(&World, SceneId, &str) -> Option<Vec3>,
    /// Official `findScene`: the player stands in their own world; yes until installed.
    pub own_world: fn(&World, Uid) -> bool,
    /// Official `findCity`'s level; `None` for a city the player has no record of.
    pub city_level: fn(&World, Entity, u32) -> Option<u32>,
    /// Official `isAcceptedByRequest`: the quest is on one of the player's accepted requests.
    pub reputation_request: fn(&World, Entity, QuestId) -> bool,
    /// Official `getCollectionState` by type and id; `None` for an invalid pair.
    pub aranara_state: fn(&World, Entity, u32, u32) -> Option<u32>,
    /// Official `isActivityCondMeet` for any opening activity listing the cond.
    pub activity_cond_met: fn(&World, Entity, u32) -> bool,
    /// Official `isActivityCondExpired` for any opening activity listing the cond.
    pub activity_cond_expired: fn(&World, Entity, u32) -> bool,
    /// The schedule's activity is opening on that schedule, its cond met; schedule, then cond.
    pub activity_schedule_cond_met: fn(&World, Entity, u32, u32) -> bool,
    /// The schedule has passed its end; one the calendar lacks has, once a calendar arrived.
    pub activity_schedule_ended: fn(&World, u32) -> bool,
    /// Official `isActivityOpen`: the player's record of the activity is opening.
    pub activity_open: fn(&World, Entity, u32) -> bool,
    /// Official `isRecipeUnlocked`; `None` until the seam installs feature-craft's.
    pub recipe_unlocked: fn(&World, Entity, u32) -> Option<bool>,
    /// An achievement's wire `Achievement.Status` code; `None` for one the pack lacks.
    pub achievement_status: fn(&World, Entity, u32) -> Option<u32>,
    /// Every goods of the shop type is at its buy limit; `None` for a type with no goods.
    pub shop_sold_out: fn(&World, Entity, u32) -> Option<bool>,
    /// An exhibition's accumulable value; `None` until feature-activity's seam installs it.
    pub exhibition_accumulable: fn(&World, Entity, u32) -> Option<u32>,
    /// The widget material sits in a widget slot; `None` until feature-widget's seam installs it.
    pub widget_attached: fn(&World, Entity, ItemId) -> Option<bool>,
    /// The widget material in the quick-use slot; none until feature-widget's seam installs it.
    pub quick_use_widget: fn(&World, Entity) -> Option<ItemId>,
    /// Official `getCurVehicle`: the gadget id of the vehicle the player rides.
    pub cur_vehicle: fn(&World, Entity) -> Option<GadgetId>,
    /// Official `GCGBasic::isExpOverflow` of an Invokation level.
    pub gcg_exp_overflow: fn(&World, Entity, u32) -> bool,
    /// Official `getQuestContentValue` by activity and key; `None` unless the record is opening.
    pub activity_quest_content: fn(&World, Entity, u32, u32) -> Option<u32>,
    /// The current avatar stands in that region of the group active in the player's scene.
    pub in_group_region: fn(&World, Entity, GroupId, ConfigId) -> bool,
    /// A gadget of the player's scene by entity id: its group and config, both 0 off a group.
    pub talk_gadget: fn(&World, Entity, EntityId) -> Option<(GroupId, ConfigId)>,
}

impl Default for WorldReads {
    fn default() -> Self {
        Self {
            location: |_, _| None,
            cur_scene: |_, _| None,
            level_tags: |_, _| Vec::new(),
            gadget_state: |_, _, _| None,
            game_minutes: |_| None,
            group_scene: |_, _| None,
            group_pos: |_, _| None,
            cur_avatar_on_scene: |_, _| true,
            cur_avatar_dead: |_, _| false,
            reaches_group: |_, _, _, _| true,
            cur_dungeon: |_, _| None,
            dummy_point: |_, _, _| None,
            own_world: |_, _| true,
            city_level: |_, _, _| None,
            reputation_request: |_, _, _| false,
            aranara_state: |_, _, _, _| None,
            activity_cond_met: |_, _, _| false,
            activity_cond_expired: |_, _, _| false,
            activity_schedule_cond_met: |_, _, _, _| false,
            activity_schedule_ended: |_, _| false,
            activity_open: |_, _, _| false,
            recipe_unlocked: |_, _, _| None,
            achievement_status: |_, _, _| None,
            shop_sold_out: |_, _, _| None,
            exhibition_accumulable: |_, _, _| None,
            widget_attached: |_, _, _| None,
            quick_use_widget: |_, _| None,
            cur_vehicle: |_, _| None,
            gcg_exp_overflow: |_, _, _| false,
            activity_quest_content: |_, _, _, _| None,
            in_group_region: |_, _, _, _| false,
            talk_gadget: |_, _, _| None,
        }
    }
}

impl WorldReads {
    pub fn of(world: &World) -> Self {
        world.get_resource::<Self>().copied().unwrap_or_default()
    }
}
