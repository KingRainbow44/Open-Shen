//! Finish and fail content handlers, keyed by `QuestContentType`, and the progress they move.

mod activity;
mod client;
mod craft;
mod gcg;
mod items;
mod player;
mod quest;
mod records;
pub(crate) mod world;

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game as wire;
use open_shen_resources::{
    PlayMode, QuestContent, QuestContentType, QuestTables, ResourcePack, SubQuestRow,
};
use open_shen_types::{ItemId, MainQuestId, PointId, QuestId, SceneId, TalkId};

use crate::gate::handler::{
    ACHIEVEMENT, ACTIVITY, CRAFT, EXPLORATION, GCG, Handlers, Needs, Provenance, SHOP, TOWER,
    UNBUILT_TRAIN_CALL_GADGET, WIDGET,
};
use crate::lifecycle::check_state;
use crate::notify::audience;
use crate::reads::WorldReads;
use crate::state::{ParentQuestState, QuestBook, QuestState, SubQuest};
use crate::tables;
use crate::trigger::QuestTrigger;
use crate::{giving, pages::bargain, pages::rename, random, story::coop, talk, vars};
use world::{dungeon, group, scene};

/// What a content's update and refresh read besides the world: the quest it belongs to.
pub struct ContentCx<'w> {
    pub world: &'w World,
    pub player: Entity,
    pub quest: QuestId,
    pub main: MainQuestId,
    pub start_game_minutes: u32,
}

/// How a content event moves the quest counter.
///
/// Nothing caps the counter at the content's `count`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Add(u32),
    Set(u32),
    /// Floored at 0.
    Sub(u32),
}

/// A step's finish or fail contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentList {
    Finish,
    Fail,
}

impl Step {
    fn apply(self, counter: u32) -> u32 {
        match self {
            Self::Add(add) => counter.saturating_add(add),
            Self::Set(value) => value,
            Self::Sub(sub) => counter.saturating_sub(sub),
        }
    }
}

pub struct ContentHandler {
    pub kind: QuestContentType,
    pub needs: Needs,
    pub provenance: Provenance,
    /// The param rule and the mode the caller passes, where `None` leaves the counter alone.
    pub update: fn(&ContentCx, &QuestContent, &ContentEvent) -> Option<Step>,
    /// Run on start and at login, where `None` writes nothing.
    pub refresh: Option<fn(&ContentCx, &QuestContent) -> Option<u32>>,
}

/// One content progress input, queued as `QuestOp::Update`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentEvent {
    World(QuestTrigger),
    /// `AddQuestContentProgressReq`, plot types only.
    Plot {
        kind: QuestContentType,
        param: u32,
        add: u32,
    },
    QuestState {
        quest: QuestId,
        state: QuestState,
    },
    QuestVar {
        main: MainQuestId,
    },
    /// A main begun, finished, failed, canceled or dropped, where begun and dropped read `None`.
    ParentQuestState {
        main: MainQuestId,
        state: ParentQuestState,
    },
    GlobalVar,
    /// `held` is the count after the change.
    Item {
        item: ItemId,
        held: u32,
        change: ItemChange,
    },
    LevelUp {
        level: u32,
    },
    ItemUsed {
        item: ItemId,
        count: u32,
    },
    Nickname,
    PointUnlocked {
        scene_id: SceneId,
        point_id: PointId,
    },
    AreaUnlocked {
        scene_id: SceneId,
        area_id: u32,
    },
    /// Exec `ADD_QUEST_PROGRESS`.
    AddProgress {
        id: u32,
        count: u32,
    },
    Talk {
        talk: TalkId,
    },
    ItemGiving {
        giving: u32,
    },
    Bargain {
        bargain: u32,
        succeeded: bool,
    },
    /// Group Lua's `AddQuestProgress`.
    LuaNotify {
        key: Arc<str>,
    },
    /// On the time var check timer.
    TimeVarCheck,
    /// A `QuestRenameAvatarReq` that renamed.
    AvatarRenamed {
        rename_id: u32,
    },
    /// A `QuestRenameMiscReq` that renamed, as `AvatarRenamed`.
    MiscRenamed {
        rename_id: u32,
    },
    /// A save or a finish reached `point` of main coop `coop`.
    CoopSavePoint {
        coop: u32,
        point: u32,
    },
    /// An exec wrote a scenery, Abyss war or events item state of `ExecState`.
    ExecState,
    /// A `QuestCheckReq` recorded the result of `check_id`.
    QuestChecked {
        check_id: u32,
    },
}

impl ContentEvent {
    /// The kinds an update names.
    ///
    /// `None` tries every content.
    pub(crate) fn content_kinds(&self) -> Option<&'static [QuestContentType]> {
        const STATE: &[QuestContentType] = &[
            QuestContentType::QuestStateEqual,
            QuestContentType::QuestStateNotEqual,
        ];
        const VAR: &[QuestContentType] = &[
            QuestContentType::QuestVarEqual,
            QuestContentType::QuestVarGreater,
            QuestContentType::QuestVarLess,
            QuestContentType::QuestVarNotEqual,
        ];
        const PARENT: &[QuestContentType] = &[QuestContentType::ParentQuestStateEqual];

        match self {
            Self::QuestState { .. } => Some(STATE),
            Self::QuestVar { .. } => Some(VAR),
            Self::ParentQuestState { .. } => Some(PARENT),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemChange {
    Obtained(u32),
    Lost(u32),
}

const fn recovered(
    kind: QuestContentType,
    update: fn(&ContentCx, &QuestContent, &ContentEvent) -> Option<Step>,
    refresh: Option<fn(&ContentCx, &QuestContent) -> Option<u32>>,
) -> ContentHandler {
    ContentHandler {
        kind,
        needs: Needs::Core,
        provenance: Provenance::Recovered,
        update,
        refresh,
    }
}

/// A recovered content needing `plugin`.
///
/// An `UNBUILT_*` name keeps its mains refused.
const fn recovered_on(
    plugin: &'static str,
    kind: QuestContentType,
    update: fn(&ContentCx, &QuestContent, &ContentEvent) -> Option<Step>,
    refresh: Option<fn(&ContentCx, &QuestContent) -> Option<u32>>,
) -> ContentHandler {
    ContentHandler {
        kind,
        needs: Needs::Plugin(plugin),
        provenance: Provenance::Recovered,
        update,
        refresh,
    }
}

const fn official(
    kind: QuestContentType,
    update: fn(&ContentCx, &QuestContent, &ContentEvent) -> Option<Step>,
    refresh: Option<fn(&ContentCx, &QuestContent) -> Option<u32>>,
) -> ContentHandler {
    ContentHandler {
        kind,
        needs: Needs::Core,
        provenance: Provenance::Official,
        update,
        refresh,
    }
}

/// Sorted by kind, the enum's declaration order, which a test keeps.
pub(crate) static CONTENTS: &[ContentHandler] = &[
    official(QuestContentType::KillMonster, group::kill_monster, None),
    official(QuestContentType::CompleteTalk, talk::complete_talk, None),
    official(QuestContentType::MonsterDie, group::monster_die, None),
    official(QuestContentType::FinishPlot, client::finish_plot, None),
    official(
        QuestContentType::ObtainItem,
        items::obtain_item,
        Some(items::obtain_item_now),
    ),
    official(QuestContentType::TriggerFire, group::trigger_fire, None),
    official(
        QuestContentType::ClearGroupMonster,
        group::clear_group_monster,
        None,
    ),
    official(
        QuestContentType::NotFinishPlot,
        client::not_finish_plot,
        None,
    ),
    official(QuestContentType::EnterDungeon, dungeon::enter_dungeon, None),
    official(QuestContentType::EnterMyWorld, scene::enter_my_world, None),
    official(
        QuestContentType::FinishDungeon,
        dungeon::finish_dungeon,
        Some(dungeon::finish_dungeon_now),
    ),
    official(QuestContentType::DestroyGadget, group::destroy_gadget, None),
    official(
        QuestContentType::ObtainMaterialWithSubtype,
        items::obtain_material_with_subtype,
        Some(items::obtain_material_with_subtype_now),
    ),
    official(QuestContentType::NickName, player::nick_name, None),
    official(QuestContentType::WorktopSelect, group::worktop_select, None),
    official(
        QuestContentType::SealBattleResult,
        group::seal_battle_result,
        None,
    ),
    official(QuestContentType::EnterRoom, scene::enter_room, None),
    official(
        QuestContentType::GameTimeTick,
        scene::game_time_tick,
        Some(scene::game_time_tick_now),
    ),
    official(
        QuestContentType::FailDungeon,
        dungeon::fail_dungeon,
        Some(dungeon::fail_dungeon_now),
    ),
    official(QuestContentType::LuaNotify, group::lua_notify, None),
    official(QuestContentType::TeamDead, player::team_dead, None),
    official(
        QuestContentType::CompleteAnyTalk,
        talk::complete_any_talk,
        None,
    ),
    official(
        QuestContentType::UnlockTransPoint,
        player::unlock_trans_point,
        Some(player::unlock_trans_point_now),
    ),
    official(
        QuestContentType::AddQuestProgress,
        quest::add_quest_progress,
        None,
    ),
    official(
        QuestContentType::InteractGadget,
        group::interact_gadget,
        None,
    ),
    official(
        QuestContentType::FinishItemGiving,
        giving::finish_item_giving,
        None,
    ),
    official(QuestContentType::Skill, player::skill, None),
    ContentHandler {
        kind: QuestContentType::CityLevelUp,
        needs: Needs::Plugin(EXPLORATION),
        provenance: Provenance::Official,
        update: player::city_level_up,
        refresh: Some(player::city_level_up_now),
    },
    official(
        QuestContentType::PatternGroupClearMonster,
        group::pattern_group_clear_monster,
        None,
    ),
    official(
        QuestContentType::ItemLessThan,
        items::item_less_than,
        Some(items::item_less_than_now),
    ),
    official(
        QuestContentType::PlayerLevelUp,
        player::player_level_up,
        Some(player::player_level_up_now),
    ),
    official(
        QuestContentType::DungeonOpenStatue,
        dungeon::dungeon_open_statue,
        None,
    ),
    official(
        QuestContentType::UnlockArea,
        player::unlock_area,
        Some(player::unlock_area_now),
    ),
    official(
        QuestContentType::OpenChestWithGadgetId,
        group::open_chest_with_gadget_id,
        None,
    ),
    official(
        QuestContentType::UnlockTransPointWithType,
        player::unlock_trans_point_with_type,
        Some(player::unlock_trans_point_with_type_now),
    ),
    official(
        QuestContentType::FinishDailyDungeon,
        dungeon::finish_daily_dungeon,
        None,
    ),
    official(
        QuestContentType::FinishWeeklyDungeon,
        dungeon::finish_weekly_dungeon,
        None,
    ),
    official(
        QuestContentType::QuestVarEqual,
        quest::quest_var_equal,
        None,
    ),
    official(
        QuestContentType::QuestVarGreater,
        quest::quest_var_greater,
        None,
    ),
    official(QuestContentType::QuestVarLess, quest::quest_var_less, None),
    official(
        QuestContentType::ObtainVariousItem,
        items::obtain_various_item,
        None,
    ),
    ContentHandler {
        kind: QuestContentType::FinishTowerLevel,
        needs: Needs::Plugin(TOWER),
        provenance: Provenance::Official,
        update: dungeon::finish_tower_level,
        refresh: None,
    },
    official(QuestContentType::BargainSucc, bargain::bargain_succ, None),
    official(QuestContentType::BargainFail, bargain::bargain_fail, None),
    official(
        QuestContentType::ItemLessThanBargain,
        bargain::item_less_than_bargain,
        Some(bargain::item_less_than_bargain_now),
    ),
    ContentHandler {
        kind: QuestContentType::ActivityTriggerFailed,
        needs: Needs::Plugin(ACTIVITY),
        provenance: Provenance::Official,
        update: activity::activity_trigger_failed,
        refresh: None,
    },
    official(
        QuestContentType::MainCoopEnterSavePoint,
        coop::main_coop_enter_save_point_content,
        Some(coop::main_coop_enter_save_point_now),
    ),
    official(
        QuestContentType::AnyManualTransport,
        scene::any_manual_transport,
        None,
    ),
    official(QuestContentType::UseItem, items::use_item, None),
    official(
        QuestContentType::MainCoopEnterAnySavePoint,
        coop::main_coop_enter_any_save_point,
        None,
    ),
    official(
        QuestContentType::EnterMyHomeWorld,
        scene::enter_my_home_world,
        None,
    ),
    official(
        QuestContentType::EnterMyWorldScene,
        scene::enter_my_world_scene,
        None,
    ),
    official(
        QuestContentType::TimeVarGtEq,
        vars::time::time_var_gt_eq,
        None,
    ),
    official(
        QuestContentType::TimeVarPassDay,
        vars::time::time_var_pass_day,
        None,
    ),
    official(
        QuestContentType::QuestStateEqual,
        quest::quest_state_equal,
        Some(quest::quest_state_equal_now),
    ),
    official(
        QuestContentType::QuestStateNotEqual,
        quest::quest_state_not_equal,
        Some(quest::quest_state_not_equal_now),
    ),
    ContentHandler {
        kind: QuestContentType::UnlockedRecipe,
        needs: Needs::Plugin(CRAFT),
        provenance: Provenance::Official,
        update: craft::unlocked_recipe,
        refresh: Some(craft::unlocked_recipe_now),
    },
    ContentHandler {
        kind: QuestContentType::NotUnlockedRecipe,
        needs: Needs::Plugin(CRAFT),
        provenance: Provenance::Official,
        update: craft::not_unlocked_recipe,
        refresh: Some(craft::not_unlocked_recipe_now),
    },
    official(QuestContentType::FishingSucc, items::fishing_succ, None),
    ContentHandler {
        kind: QuestContentType::EnterRogueDungeon,
        needs: Needs::Plugin(ACTIVITY),
        provenance: Provenance::Official,
        update: activity::enter_rogue_dungeon,
        refresh: None,
    },
    official(QuestContentType::UseWidget, items::use_widget, None),
    official(QuestContentType::CaptureSucc, items::capture_succ, None),
    official(
        QuestContentType::CaptureUseCapturetagList,
        items::capture_use_capture_tag_list,
        None,
    ),
    official(
        QuestContentType::CaptureUseMaterialList,
        items::capture_use_material_list,
        None,
    ),
    official(
        QuestContentType::EnterVehicle,
        scene::enter_vehicle,
        Some(scene::enter_vehicle_now),
    ),
    official(
        QuestContentType::SceneLevelTagEq,
        scene::scene_level_tag_eq,
        Some(scene::scene_level_tag_eq_now),
    ),
    official(
        QuestContentType::LeaveScene,
        scene::leave_scene,
        Some(scene::leave_scene_now),
    ),
    official(
        QuestContentType::LeaveSceneRange,
        scene::leave_scene_range,
        Some(scene::leave_scene_range_now),
    ),
    ContentHandler {
        kind: QuestContentType::IrodoriFinishFlowerCombination,
        needs: Needs::Plugin(ACTIVITY),
        provenance: Provenance::Official,
        update: activity::irodori_finish_flower_combination,
        refresh: None,
    },
    ContentHandler {
        kind: QuestContentType::IrodoriPoetryReachMinProgress,
        needs: Needs::Plugin(ACTIVITY),
        provenance: Provenance::Official,
        update: activity::irodori_poetry_reach_min_progress,
        refresh: None,
    },
    ContentHandler {
        kind: QuestContentType::IrodoriPoetryFinishFillPoetry,
        needs: Needs::Plugin(ACTIVITY),
        provenance: Provenance::Official,
        update: activity::irodori_poetry_finish_fill_poetry,
        refresh: None,
    },
    ContentHandler {
        kind: QuestContentType::ActivityTriggerUpdate,
        needs: Needs::Plugin(ACTIVITY),
        provenance: Provenance::Official,
        update: activity::activity_trigger_update,
        refresh: Some(activity::activity_trigger_update_now),
    },
    official(
        QuestContentType::GadgetStateChange,
        group::gadget_state_change,
        Some(group::gadget_state_change_now),
    ),
    official(
        QuestContentType::LeaveSceneRangeAndRoom,
        scene::leave_scene_range_and_room,
        Some(scene::leave_scene_range_and_room_now),
    ),
    ContentHandler {
        kind: QuestContentType::GcgLevelWin,
        needs: Needs::Plugin(GCG),
        provenance: Provenance::Official,
        update: gcg::gcg_level_win,
        refresh: None,
    },
    official(
        QuestContentType::AvatarRenameComplete,
        rename::avatar_rename_complete,
        Some(rename::avatar_rename_complete_now),
    ),
    ContentHandler {
        kind: QuestContentType::GcgGuideProgress,
        needs: Needs::Plugin(GCG),
        provenance: Provenance::Recovered,
        update: gcg::gcg_guide_progress,
        refresh: None,
    },
    official(
        QuestContentType::QuestGlobalVarEqual,
        quest::global_var_equal,
        Some(quest::global_var_equal_now),
    ),
    official(
        QuestContentType::QuestGlobalVarGreater,
        quest::global_var_greater,
        Some(quest::global_var_greater_now),
    ),
    official(
        QuestContentType::QuestGlobalVarLess,
        quest::global_var_less,
        Some(quest::global_var_less_now),
    ),
    recovered_on(
        ACHIEVEMENT,
        QuestContentType::AchievementIsachieved,
        player::achievement_isachieved,
        Some(player::achievement_isachieved_now),
    ),
    recovered(
        QuestContentType::EventsItemStatus,
        records::events_item_status,
        Some(records::events_item_status_now),
    ),
    recovered_on(
        ACHIEVEMENT,
        QuestContentType::AchievementStateEqual,
        player::achievement_state_equal,
        Some(player::achievement_state_equal_now),
    ),
    recovered_on(
        ACTIVITY,
        QuestContentType::ExhibitionAccumulateGtEq,
        activity::exhibition_accumulate_gt_eq,
        Some(activity::exhibition_accumulate_gt_eq_now),
    ),
    recovered(
        QuestContentType::UnlockAnyTransPoint,
        player::unlock_any_trans_point,
        Some(player::unlock_any_trans_point_now),
    ),
    recovered(
        QuestContentType::ItemNumEqual,
        items::item_num_equal,
        Some(items::item_num_equal_now),
    ),
    recovered(
        QuestContentType::ItemNumGreater,
        items::item_num_greater,
        Some(items::item_num_greater_now),
    ),
    recovered(
        QuestContentType::ItemNumLess,
        items::item_num_less,
        Some(items::item_num_less_now),
    ),
    recovered(
        QuestContentType::QuestVarNotEqual,
        quest::quest_var_not_equal,
        None,
    ),
    recovered(
        QuestContentType::QuestGlobalVarNotEqual,
        quest::global_var_not_equal,
        Some(quest::global_var_not_equal_now),
    ),
    recovered_on(
        SHOP,
        QuestContentType::ShopSellOut,
        player::shop_sell_out,
        Some(player::shop_sell_out_now),
    ),
    recovered(
        QuestContentType::QuestCheckEqual,
        records::quest_check_equal,
        Some(records::quest_check_equal_now),
    ),
    recovered(
        QuestContentType::PresentAtSpecificScene,
        scene::present_at_specific_scene,
        Some(scene::present_at_specific_scene_now),
    ),
    recovered(
        QuestContentType::MiscRenameComplete,
        rename::misc_rename_complete,
        Some(rename::misc_rename_complete_now),
    ),
    recovered(
        QuestContentType::EnterFeatureTagVehicle,
        scene::enter_feature_tag_vehicle,
        Some(scene::enter_feature_tag_vehicle_now),
    ),
    recovered(
        QuestContentType::LeaveFeatureTagVehicle,
        scene::leave_feature_tag_vehicle,
        None,
    ),
    recovered(QuestContentType::LeaveVehicle, scene::leave_vehicle, None),
    recovered(
        QuestContentType::AbyssWarLevelStateEqual,
        records::abyss_war_level_state_equal,
        Some(records::abyss_war_level_state_equal_now),
    ),
    recovered(
        QuestContentType::AbyssWarLimitReigonStateEqual,
        records::abyss_war_limit_region_state_equal,
        Some(records::abyss_war_limit_region_state_equal_now),
    ),
    recovered(
        QuestContentType::ParentQuestStateEqual,
        quest::parent_quest_state_equal,
        Some(quest::parent_quest_state_equal_now),
    ),
    recovered_on(
        CRAFT,
        QuestContentType::FinishAnyFoodCook,
        craft::finish_any_food_cook,
        None,
    ),
    recovered(
        QuestContentType::TimeVarPassRefreshPolicy,
        vars::time::time_var_pass_refresh_policy,
        None,
    ),
    recovered(
        QuestContentType::SceneryStateEqual,
        records::scenery_state_equal,
        Some(records::scenery_state_equal_now),
    ),
    ContentHandler {
        kind: QuestContentType::ActivityEnd,
        needs: Needs::Plugin(ACTIVITY),
        provenance: Provenance::Recovered,
        update: activity::activity_end,
        refresh: Some(activity::activity_end_now),
    },
    recovered_on(
        WIDGET,
        QuestContentType::AvatarCaptureAnimal,
        items::avatar_capture_animal,
        None,
    ),
    recovered_on(
        WIDGET,
        QuestContentType::SpecificWidgetAttached,
        items::specific_widget_attached,
        Some(items::specific_widget_attached_now),
    ),
    recovered_on(
        UNBUILT_TRAIN_CALL_GADGET,
        QuestContentType::CallPlayerTrainInRange,
        scene::call_player_train_in_range,
        None,
    ),
    recovered(
        QuestContentType::PlaceOccupied,
        quest::place_occupied,
        Some(quest::place_occupied_now),
    ),
    recovered(
        QuestContentType::PlaceNotOccupied,
        quest::place_not_occupied,
        Some(quest::place_not_occupied_now),
    ),
];

pub fn content_handler(kind: QuestContentType) -> Option<&'static ContentHandler> {
    Handlers::BUILT.content(kind)
}

/// The chest and typed point contents count only here.
const MAIN_WORLD_SCENE: SceneId = SceneId(3);

fn city_of_area(data: &ResourcePack, area: u32) -> Option<u32> {
    let mut cities = data.scene().cities.iter();
    let city = cities.find(|city| city.area_id_vec.contains(&area))?;

    Some(city.city_id)
}

/// The default param rule: `params[0]` names the event's first param.
pub(crate) fn first_is(content: &QuestContent, value: u32) -> bool {
    content.params.first() == Some(&i64::from(value))
}

/// Applies the event over every live `Unfinished` quest.
pub(crate) fn apply_update(world: &mut World, player: Entity, event: &ContentEvent) {
    let data = tables(world);
    let handlers = Handlers::of(world);
    let live = match readers(data.quest(), event) {
        Some(readers) => unfinished_of(world, player, &readers),
        None => unfinished(world, player),
    };

    for (quest, main, start_game_minutes) in live {
        let Some(row) = random::sub_row(world, player, data.quest(), quest) else {
            continue;
        };

        if held_back(world, player, data.quest(), row.main) {
            continue;
        }

        let cx = ContentCx {
            world,
            player,
            quest: row.id,
            main,
            start_game_minutes,
        };

        let Some(progress) = stepped(&cx, &handlers, &row, event) else {
            continue;
        };

        write_progress(world, player, quest, progress);
        send_progress(world, player, quest);
        check_state(world, player, quest);
    }
}

/// The fixed steps whose contents can read `event`, by id.
///
/// `None` when any step may.
fn readers(quests: &QuestTables, event: &ContentEvent) -> Option<Vec<QuestId>> {
    let mut readers = match *event {
        ContentEvent::QuestState { quest, .. } => naming(quests, event, quest.0)?,
        ContentEvent::ParentQuestState { main, .. } => naming(quests, event, main.0)?,
        // Moves only its own parent's contents.
        ContentEvent::QuestVar { main } => quests.subs_of(main).to_vec(),
        _ => return None,
    };
    readers.sort_unstable();
    readers.dedup();

    Some(readers)
}

/// The fixed steps with a content of one of `event`'s kinds whose first param is `id`.
fn naming(quests: &QuestTables, event: &ContentEvent, id: u32) -> Option<Vec<QuestId>> {
    let kinds = event.content_kinds()?.iter();
    let param = i64::from(id);
    let listed = kinds.flat_map(|&kind| quests.content_candidates(kind, param));

    Some(listed.copied().collect())
}

/// [`refresh_progress`], then ends the quest if its counters say so.
pub(crate) fn refresh_quest(world: &mut World, player: Entity, quest: QuestId) {
    refresh_progress(world, player, quest);
    check_state(world, player, quest);
}

/// The progress notify goes out even when nothing moved.
pub(crate) fn refresh_progress(world: &mut World, player: Entity, quest: QuestId) {
    let data = tables(world);
    let handlers = Handlers::of(world);
    let Some(row) = random::sub_row(world, player, data.quest(), quest) else {
        return;
    };

    let Some(cx) = content_cx(world, player, quest) else {
        return;
    };

    let Some(live) = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest))
        .filter(|live| live.state == QuestState::Unfinished)
    else {
        return;
    };

    let mut finish = live.finish_progress.clone();
    let mut fail = live.fail_progress.clone();
    refresh_all(&cx, &handlers, &row.finish_cond, &mut finish);
    refresh_all(&cx, &handlers, &row.fail_cond, &mut fail);

    write_progress(world, player, quest, (finish, fail));
    send_progress(world, player, quest);
}

/// The counters `row`'s start refresh would give it, live or not, left unwritten.
pub(crate) fn start_progress(world: &World, player: Entity, row: &SubQuestRow) -> SubQuest {
    let minutes = (WorldReads::of(world).game_minutes)(world).unwrap_or(0);
    let mut quest = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(row.id))
        .cloned()
        .unwrap_or_else(|| SubQuest {
            start_game_minutes: u32::try_from(minutes).unwrap_or(u32::MAX),
            ..SubQuest::default()
        });

    let handlers = Handlers::of(world);
    let cx = ContentCx {
        world,
        player,
        quest: row.id,
        main: row.main,
        start_game_minutes: quest.start_game_minutes,
    };
    refresh_all(&cx, &handlers, &row.finish_cond, &mut quest.finish_progress);
    refresh_all(&cx, &handlers, &row.fail_cond, &mut quest.fail_progress);

    quest
}

/// [`start_progress`] plus the quest vars, which only an update reads.
pub(crate) fn first_progress(world: &World, player: Entity, row: &SubQuestRow) -> SubQuest {
    let mut quest = start_progress(world, player, row);
    let handlers = Handlers::of(world);
    let cx = ContentCx {
        world,
        player,
        quest: row.id,
        main: row.main,
        start_game_minutes: quest.start_game_minutes,
    };

    let vars = ContentEvent::QuestVar { main: row.main };
    let finish_steps = matched(&cx, &handlers, &row.finish_cond, &vars);
    let fail_steps = matched(&cx, &handlers, &row.fail_cond, &vars);
    quest.finish_progress =
        stepped_progress(&quest.finish_progress, row.finish_cond.len(), finish_steps);
    quest.fail_progress = stepped_progress(&quest.fail_progress, row.fail_cond.len(), fail_steps);

    quest
}

/// `unfinished` cut to `readers` and the rolled random steps, whose rows the tables lack.
fn unfinished_of(
    world: &World,
    player: Entity,
    readers: &[QuestId],
) -> Vec<(QuestId, MainQuestId, u32)> {
    let Some(book) = world.get::<QuestBook>(player) else {
        return Vec::new();
    };

    let listed = readers.iter().filter_map(|&quest| book.quest(quest));
    let rolled = book
        .quests
        .range(random::FIRST_RANDOM_QUEST..)
        .map(|(_, quest)| quest);

    listed
        .chain(rolled)
        .filter(|quest| quest.state == QuestState::Unfinished)
        .map(|quest| (quest.id, quest.main, quest.start_game_minutes))
        .collect()
}

/// Each `Unfinished` quest with its main and start minutes, which an update never changes.
fn unfinished(world: &World, player: Entity) -> Vec<(QuestId, MainQuestId, u32)> {
    world
        .get::<QuestBook>(player)
        .map_or_else(Vec::new, |book| {
            book.quests()
                .filter(|quest| quest.state == QuestState::Unfinished)
                .map(|quest| (quest.id, quest.main, quest.start_game_minutes))
                .collect()
        })
}

/// In co-op a guest progresses no quest, and the host no single-mode one.
pub(crate) fn held_back(
    world: &World,
    player: Entity,
    quests: &QuestTables,
    main: MainQuestId,
) -> bool {
    let facts = WorldFacts::of(world, player);
    let is_single = || {
        random::main_row(world, player, quests, main)
            .is_some_and(|main| main.active_mode == PlayMode::Single)
    };

    facts.in_mp() && (!facts.in_own_world || is_single())
}

/// The quest's counters after `event`, or `None` when no content of it matched.
fn stepped(
    cx: &ContentCx,
    handlers: &Handlers,
    row: &SubQuestRow,
    event: &ContentEvent,
) -> Option<(Vec<u32>, Vec<u32>)> {
    let finish_steps = matched(cx, handlers, &row.finish_cond, event);
    let fail_steps = matched(cx, handlers, &row.fail_cond, event);
    if finish_steps.is_empty() && fail_steps.is_empty() {
        return None;
    }

    let live = cx.world.get::<QuestBook>(cx.player)?.quest(cx.quest)?;
    let finish = stepped_progress(&live.finish_progress, row.finish_cond.len(), finish_steps);
    let fail = stepped_progress(&live.fail_progress, row.fail_cond.len(), fail_steps);

    Some((finish, fail))
}

fn content_cx(world: &World, player: Entity, quest: QuestId) -> Option<ContentCx<'_>> {
    let live = world.get::<QuestBook>(player)?.quest(quest)?;
    Some(ContentCx {
        world,
        player,
        quest,
        main: live.main,
        start_game_minutes: live.start_game_minutes,
    })
}

/// A matched content counts as moved even when its counter keeps its value.
fn matched(
    cx: &ContentCx,
    handlers: &Handlers,
    contents: &[QuestContent],
    event: &ContentEvent,
) -> Vec<(usize, Step)> {
    let mut steps = Vec::new();
    for (index, content) in contents.iter().enumerate() {
        let Some(handler) = content.kind.known().and_then(|kind| handlers.content(kind)) else {
            continue;
        };
        if let Some(step) = (handler.update)(cx, content, event) {
            steps.push((index, step));
        }
    }

    steps
}

/// One counter per content, missing ones at 0, each matched step applied.
fn stepped_progress(progress: &[u32], contents: usize, steps: Vec<(usize, Step)>) -> Vec<u32> {
    let mut progress = progress.to_vec();
    progress.resize(contents, 0);
    for (index, step) in steps {
        progress[index] = step.apply(progress[index]);
    }

    progress
}

fn refresh_all(
    cx: &ContentCx,
    handlers: &Handlers,
    contents: &[QuestContent],
    progress: &mut Vec<u32>,
) {
    progress.resize(contents.len(), 0);
    for (content, counter) in contents.iter().zip(progress.iter_mut()) {
        let refresh = content
            .kind
            .known()
            .and_then(|kind| handlers.content(kind))
            .and_then(|handler| handler.refresh);
        if let Some(value) = refresh.and_then(|refresh| refresh(cx, content)) {
            *counter = value;
        }
    }
}

fn write_progress(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    progress: (Vec<u32>, Vec<u32>),
) {
    let Some(mut book) = world.get_mut::<QuestBook>(player) else {
        return;
    };
    if let Some(live) = book.quests.get_mut(&quest) {
        (live.finish_progress, live.fail_progress) = progress;
    }
}

/// Sets one finish content of a live step to its count, as if its event came, and checks it.
pub(crate) fn reach(world: &mut World, player: Entity, quest: QuestId, index: usize) {
    let data = tables(world);
    let Some(row) = data.quest().subs.get(quest) else {
        return;
    };

    let Some(content) = row.finish_cond.get(index) else {
        return;
    };

    let Some(live) = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest))
    else {
        return;
    };

    let mut finish = live.finish_progress.clone();
    finish.resize(row.finish_cond.len(), 0);
    finish[index] = content.target();
    let fail = live.fail_progress.clone();

    write_progress(world, player, quest, (finish, fail));
    send_progress(world, player, quest);
    check_state(world, player, quest);
}

/// Sets one counter of a live step and tells the client, without checking the step.
pub(crate) fn set_progress(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    list: ContentList,
    index: usize,
    progress: u32,
) {
    rewrite(world, player, quest, list, |_, counters| {
        if let Some(counter) = counters.get_mut(index) {
            *counter = progress;
        }
    });
}

/// Sets every counter of `list` to its count and tells the client, without checking the step.
pub(crate) fn fill(world: &mut World, player: Entity, quest: QuestId, list: ContentList) {
    rewrite(world, player, quest, list, |contents, counters| {
        for (content, counter) in contents.iter().zip(counters.iter_mut()) {
            *counter = content.target();
        }
    });
}

fn rewrite(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    list: ContentList,
    edit: impl FnOnce(&[QuestContent], &mut Vec<u32>),
) {
    let data = tables(world);
    let Some(row) = random::sub_row(world, player, data.quest(), quest) else {
        return;
    };

    let Some(live) = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest))
    else {
        return;
    };

    let mut finish = live.finish_progress.clone();
    let mut fail = live.fail_progress.clone();
    let (contents, counters) = match list {
        ContentList::Finish => (&row.finish_cond, &mut finish),
        ContentList::Fail => (&row.fail_cond, &mut fail),
    };
    counters.resize(contents.len(), 0);
    edit(contents, counters);

    write_progress(world, player, quest, (finish, fail));
    send_progress(world, player, quest);
}

/// Sends a quest's progress with both lists whole.
///
/// The 7.2 wire drops the fail list.
fn send_progress(world: &mut World, player: Entity, quest: QuestId) {
    let Some(uid) = audience(world, player) else {
        return;
    };

    let Some(live) = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest))
    else {
        return;
    };

    let notify = wire::QuestProgressUpdateNotify {
        quest_id: quest.0,
        finish_progress_list: live.finish_progress.clone(),
        fail_progress_list: live.fail_progress.clone(),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::team::facts::WorldFacts;
    use open_shen_proto::MessageKind;
    use open_shen_resources::{Table, TypeName};

    use super::*;
    use crate::api::state;
    use crate::gate::Gate;
    use crate::gate::handler::is_sorted_without_repeats;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::testing::{
        Harness, MAIN, NEXT, PARENT_NONE_QUEST, PARENT_WAIT_QUEST, QUEST, SINGLE_QUEST, VAR_QUEST,
        kinds, of, plot,
    };
    use crate::vars::{VarOp, VarWrite, set_global_var, write_quest_vars};

    fn plot_of(quest: QuestId, add: u32) -> QuestOp {
        QuestOp::Update(ContentEvent::Plot {
            kind: QuestContentType::FinishPlot,
            param: u32::try_from(plot(quest)).unwrap(),
            add,
        })
    }

    fn accept_by_gm(harness: &mut Harness, quest: QuestId) {
        harness.push(QuestOp::Accept {
            quest,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });
    }

    fn progress(harness: &Harness, quest: QuestId) -> (Vec<u32>, Vec<u32>) {
        let live = harness.book().quest(quest).unwrap();
        (live.finish_progress.clone(), live.fail_progress.clone())
    }

    #[test]
    fn the_content_table_is_sorted_by_kind_without_repeats() {
        assert!(is_sorted_without_repeats(CONTENTS, |handler| handler.kind));
    }

    #[test]
    fn no_handler_outside_an_events_content_kinds_moves_on_it() {
        let harness = Harness::with_live_quest();
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        };

        let events = [
            ContentEvent::QuestState { quest: QUEST, state: QuestState::Finished },
            ContentEvent::QuestVar { main: MAIN },
            ContentEvent::ParentQuestState { main: MAIN, state: ParentQuestState::Finished },
        ];
        let params = [
            vec![],
            vec![0, 0],
            vec![i64::from(QUEST.0), 2],
            vec![i64::from(MAIN.0), 1],
            vec![1, 1, 1],
        ];

        for event in &events {
            let kinds = event.content_kinds().unwrap();
            let others = CONTENTS
                .iter()
                .filter(|handler| !kinds.contains(&handler.kind));

            for handler in others {
                for params in &params {
                    let content = QuestContent {
                        kind: TypeName::Known(handler.kind),
                        params: params.clone(),
                        ..QuestContent::default()
                    };
                    let step = (handler.update)(&cx, &content, event);
                    assert_eq!(step, None, "{:?} on {event:?}", handler.kind);
                }
            }
        }
    }

    #[test]
    fn a_quest_state_reaches_the_steps_naming_it_and_a_quest_var_its_mains_steps() {
        let step = |id: u32, order: u32, finish_cond: Vec<QuestContent>| SubQuestRow {
            id: QuestId(id),
            main: MainQuestId(id / 100),
            order,
            finish_cond,
            ..SubQuestRow::default()
        };

        let named = |kind: QuestContentType| QuestContent {
            kind: TypeName::Known(kind),
            params: vec![i64::from(QUEST.0), 3],
            ..QuestContent::default()
        };

        let subs = vec![
            step(70001, 2, vec![named(QuestContentType::QuestStateNotEqual)]),
            step(70002, 1, vec![named(QuestContentType::QuestStateEqual)]),
            step(70101, 1, vec![named(QuestContentType::FinishPlot)]),
        ];
        let quests = QuestTables::new(
            Default::default(),
            Table::from_rows("subs", subs).unwrap(),
            Default::default(),
            Default::default(),
        );
        let finished = ContentEvent::QuestState { quest: QUEST, state: QuestState::Finished };
        let var = ContentEvent::QuestVar { main: MainQuestId(700) };

        assert_eq!(
            readers(&quests, &finished),
            Some(vec![QuestId(70001), QuestId(70002)])
        );
        assert_eq!(
            readers(&quests, &var),
            Some(vec![QuestId(70001), QuestId(70002)])
        );
        assert_eq!(readers(&quests, &ContentEvent::GlobalVar), None);
    }

    #[test]
    fn progress_is_notified_before_the_finish() {
        let mut harness = Harness::with_live_quest();

        harness.push(plot_of(QUEST, 1));

        let sent = harness.sent();
        let sent_kinds = kinds(&sent);
        let progress = sent_kinds
            .iter()
            .position(|&kind| kind == MessageKind::QuestProgressUpdateNotify);
        let finished = sent_kinds
            .iter()
            .position(|&kind| kind == MessageKind::QuestListUpdateNotify);
        assert!(progress.unwrap() < finished.unwrap(), "{sent_kinds:?}");
        let notify: Vec<wire::QuestProgressUpdateNotify> = of(&sent);
        assert_eq!(notify[0].quest_id, QUEST.0);
        assert_eq!(notify[0].finish_progress_list, [1]);
        assert_eq!(notify[0].fail_progress_list, [0]);
        assert_eq!(
            state(&harness.world, harness.player, QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn an_event_step_is_not_capped_at_the_target() {
        let mut harness = Harness::with_live_quest();

        harness.push(plot_of(QUEST, 3));

        assert_eq!(progress(&harness, QUEST).0, [3]);
        assert_eq!(
            state(&harness.world, harness.player, QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_matched_content_notifies_even_when_its_counter_keeps_its_value() {
        let mut harness = Harness::with_live_quest();

        harness.push(plot_of(QUEST, 0));
        harness.push(plot_of(SINGLE_QUEST, 1));

        let notify: Vec<wire::QuestProgressUpdateNotify> = of(&harness.sent());
        assert_eq!(notify.len(), 1);
        assert_eq!(notify[0].finish_progress_list, [0]);
        assert_eq!(
            state(&harness.world, harness.player, QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn a_guest_does_not_progress_any_quest() {
        let mut harness = Harness::with_live_quest();
        harness.world.entity_mut(harness.player).insert(WorldFacts {
            in_own_world: false,
            is_host: false,
            players: 2,
            ..WorldFacts::default()
        });

        harness.push(plot_of(QUEST, 1));

        assert_eq!(progress(&harness, QUEST).0, [0]);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_single_mode_quest_does_not_progress_in_multiplayer() {
        let mut harness = Harness::with_live_quest();
        accept_by_gm(&mut harness, SINGLE_QUEST);
        harness.set_players(2);
        harness.sent();

        harness.push(plot_of(SINGLE_QUEST, 1));
        harness.push(plot_of(QUEST, 1));

        assert_eq!(progress(&harness, SINGLE_QUEST).0, [0]);
        assert_eq!(
            state(&harness.world, harness.player, QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_host_left_alone_in_co_op_mode_still_holds_back_single_mode_quests() {
        let mut harness = Harness::with_live_quest();
        accept_by_gm(&mut harness, SINGLE_QUEST);
        let alone_in_co_op = WorldFacts {
            scene_id: SceneId(3),
            players: 1,
            in_own_world: true,
            is_host: true,
            in_dungeon: false,
            world_mp: true,
        };

        harness
            .world
            .entity_mut(harness.player)
            .insert(alone_in_co_op);

        harness.push(plot_of(SINGLE_QUEST, 1));

        assert_eq!(progress(&harness, SINGLE_QUEST).0, [0]);
    }

    #[test]
    fn a_finished_quest_ignores_later_triggers() {
        let mut harness = Harness::with_live_quest();
        harness.push(plot_of(QUEST, 1));
        harness.sent();

        harness.push(plot_of(QUEST, 1));

        assert_eq!(progress(&harness, QUEST).0, [1]);
        let notify: Vec<wire::QuestProgressUpdateNotify> = of(&harness.sent());
        assert!(notify.is_empty());
    }

    #[test]
    fn a_state_content_is_refreshed_on_start() {
        let mut harness = Harness::new();
        set_global_var(&mut harness.world, harness.player, 9001, 3);
        harness.sent();

        accept_by_gm(&mut harness, VAR_QUEST);

        assert_eq!(
            state(&harness.world, harness.player, VAR_QUEST),
            QuestState::Finished
        );
        let notify: Vec<wire::QuestProgressUpdateNotify> = of(&harness.sent());
        assert_eq!(notify[0].finish_progress_list, [1]);
    }

    #[test]
    fn a_main_finishing_finishes_a_step_waiting_on_its_parent_state() {
        let mut harness = Harness::with_live_quest();
        accept_by_gm(&mut harness, PARENT_WAIT_QUEST);
        let waiting = state(&harness.world, harness.player, PARENT_WAIT_QUEST);

        harness.push(QuestOp::Finish { quest: QUEST });
        harness.push(QuestOp::Finish { quest: NEXT });

        assert_eq!(waiting, QuestState::Unfinished);
        assert_eq!(
            state(&harness.world, harness.player, PARENT_WAIT_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_step_on_an_already_finished_parent_finishes_as_it_starts() {
        let mut harness = Harness::with_finished_parent();

        accept_by_gm(&mut harness, PARENT_WAIT_QUEST);

        assert_eq!(
            state(&harness.world, harness.player, PARENT_WAIT_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_step_on_state_0_waits_until_its_main_starts() {
        let mut harness = Harness::new();

        accept_by_gm(&mut harness, PARENT_NONE_QUEST);
        accept_by_gm(&mut harness, PARENT_WAIT_QUEST);
        let early = state(&harness.world, harness.player, PARENT_NONE_QUEST);
        accept_by_gm(&mut harness, QUEST);

        assert_eq!(early, QuestState::Unfinished);
        assert_eq!(
            state(&harness.world, harness.player, PARENT_NONE_QUEST),
            QuestState::Finished
        );
        assert_eq!(
            state(&harness.world, harness.player, PARENT_WAIT_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn a_main_dropped_moves_no_step_waiting_on_its_state_0() {
        let mut harness = Harness::with_finished_parent();
        accept_by_gm(&mut harness, PARENT_NONE_QUEST);

        harness.push(QuestOp::RemoveParent { main: MAIN });

        assert_eq!(
            state(&harness.world, harness.player, PARENT_NONE_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn a_global_var_write_moves_its_contents() {
        let mut harness = Harness::new();
        accept_by_gm(&mut harness, VAR_QUEST);
        assert_eq!(progress(&harness, VAR_QUEST), (vec![0], vec![0]));

        set_global_var(&mut harness.world, harness.player, 9001, 3);

        assert_eq!(
            state(&harness.world, harness.player, VAR_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_quest_var_write_moves_only_its_own_parents_contents() {
        let mut harness = Harness::with_live_quest();
        accept_by_gm(&mut harness, VAR_QUEST);
        let two = VarWrite { index: 0, value: 2, op: VarOp::Set };
        let var_main = harness.book().quest(VAR_QUEST).unwrap().main;

        write_quest_vars(&mut harness.world, harness.player, MAIN, &[two]).unwrap();
        assert_eq!(progress(&harness, VAR_QUEST).1, [0]);

        write_quest_vars(&mut harness.world, harness.player, var_main, &[two]).unwrap();
        assert_eq!(
            state(&harness.world, harness.player, VAR_QUEST),
            QuestState::Failed
        );
    }
}
