//! World state the conds, content refreshes and talk handlers read, via seam-installed fns.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::achievement::Status as AchievementStatus;
use open_shen_types::{
    AvatarId, ConfigId, DungeonId, EntityId, GadgetId, GroupId, ItemId, QuestId, SceneId, Uid, Vec3,
};

/// Wire `Achievement.Status` codes, as `WorldReads::achievement_status` returns them.
pub(crate) const ACHIEVEMENT_UNFINISHED: u32 = AchievementStatus::UNFINISHED.0.cast_unsigned();
pub(crate) const ACHIEVEMENT_FINISHED: u32 = AchievementStatus::FINISHED.0.cast_unsigned();
pub(crate) const ACHIEVEMENT_REWARD_TAKEN: u32 = AchievementStatus::REWARD_TAKEN.0.cast_unsigned();

/// Reads answer "unknown" (the checks yes) until the seam installs the world's.
#[derive(Resource, Clone, Copy)]
pub struct WorldReads {
    /// The player's scene and current avatar position. `None` with no scene or mid-transfer.
    pub location: fn(&World, Entity) -> Option<(SceneId, Vec3)>,
    /// An entry the client has not answered still holds the old scene.
    pub cur_scene: fn(&World, Entity) -> Option<SceneId>,
    /// Level tags active in the player's current scene.
    pub level_tags: fn(&World, Entity) -> Vec<u32>,
    /// The state of a loaded group gadget, in whichever scene holds the group.
    pub gadget_state: fn(&World, GroupId, ConfigId) -> Option<u32>,
    pub game_minutes: fn(&World) -> Option<u64>,
    /// The scene whose scripts hold the group.
    pub group_scene: fn(&World, GroupId) -> Option<SceneId>,
    /// Where the scene's block lists the group.
    pub group_pos: fn(&World, GroupId) -> Option<Vec3>,
    /// Answers yes until the seam installs the world's.
    pub cur_avatar_on_scene: fn(&World, Entity) -> bool,
    /// A current avatar not `LIFE_ALIVE`. No avatar or no seam reads no.
    pub cur_avatar_dead: fn(&World, Entity) -> bool,
    /// Found or loaded now in a scene the player's group execs reach. Yes until installed.
    pub reaches_group: fn(&mut World, Uid, SceneId, GroupId) -> bool,
    /// The dungeon the player stands in, if any.
    pub cur_dungeon: fn(&World, Entity) -> Option<DungeonId>,
    /// A named point's position.
    pub dummy_point: fn(&World, SceneId, &str) -> Option<Vec3>,
    /// The player stands in their own world. Yes until installed.
    pub own_world: fn(&World, Uid) -> bool,
    /// A city's level. `None` for a city the player has no record of.
    pub city_level: fn(&World, Entity, u32) -> Option<u32>,
    /// The quest is on one of the player's accepted requests.
    pub reputation_request: fn(&World, Entity, QuestId) -> bool,
    /// The collection state by type and id. `None` for an invalid pair.
    pub aranara_state: fn(&World, Entity, u32, u32) -> Option<u32>,
    /// The piece of intel was bought in Nefer's shop.
    pub intelligence_bought: fn(&World, Entity, u32) -> bool,
    /// The avatar that scanned the NPC, by its intelligence id.
    pub intelligence_scanned_by: fn(&World, Entity, u32) -> Option<AvatarId>,
    /// Whether any opening activity listing the cond has it met.
    pub activity_cond_met: fn(&World, Entity, u32) -> bool,
    /// Whether any opening activity listing the cond has it expired.
    pub activity_cond_expired: fn(&World, Entity, u32) -> bool,
    /// The schedule's activity is opening on that schedule, its cond met.
    ///
    /// Takes the schedule, then the cond.
    pub activity_schedule_cond_met: fn(&World, Entity, u32, u32) -> bool,
    /// The schedule has passed its end.
    ///
    /// One the calendar lacks has, once a calendar arrived.
    pub activity_schedule_ended: fn(&World, u32) -> bool,
    /// The player's record of the activity is opening.
    pub activity_open: fn(&World, Entity, u32) -> bool,
    /// Whether the recipe is unlocked. `None` until the seam installs feature-craft's.
    pub recipe_unlocked: fn(&World, Entity, u32) -> Option<bool>,
    /// An achievement's wire `Achievement.Status` code. `None` for one the pack lacks.
    pub achievement_status: fn(&World, Entity, u32) -> Option<u32>,
    /// Every goods of the shop type is at its buy limit. `None` for a type with no goods.
    pub shop_sold_out: fn(&World, Entity, u32) -> Option<bool>,
    /// An exhibition's accumulable value. `None` until feature-activity's seam installs it.
    pub exhibition_accumulable: fn(&World, Entity, u32) -> Option<u32>,
    /// The widget material sits in a widget slot. `None` until feature-widget's seam installs it.
    pub widget_attached: fn(&World, Entity, ItemId) -> Option<bool>,
    /// The widget material in the quick-use slot. `None` until feature-widget's seam installs it.
    pub quick_use_widget: fn(&World, Entity) -> Option<ItemId>,
    /// The gadget id of the vehicle the player rides.
    pub cur_vehicle: fn(&World, Entity) -> Option<GadgetId>,
    /// Whether an Invokation level's exp has overflowed.
    pub gcg_exp_overflow: fn(&World, Entity, u32) -> bool,
    /// The quest content value by activity and key. `None` unless the record is opening.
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
            intelligence_bought: |_, _, _| false,
            intelligence_scanned_by: |_, _, _| None,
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
