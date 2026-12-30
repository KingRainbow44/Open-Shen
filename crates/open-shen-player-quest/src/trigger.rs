//! The inputs that move contents and re-run accept checks: world triggers and player events.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind, ProfileField};
use open_shen_player_core::item;
use open_shen_resources::{QuestCondType, QuestContentType};
use open_shen_types::{
    AvatarId, ConfigId, DungeonId, GadgetId, GroupId, ItemId, MainQuestId, MonsterId, QuestId,
    SceneId, SkillId,
};

use crate::cond::LuaNotifyParam;
use crate::content::{ContentEvent, ItemChange};
use crate::exec;
use crate::gate::Gate;
use crate::lifecycle;
use crate::ops::{AcceptSource, QuestOp, is_accept_queued, is_remove_queued, push, push_all};
use crate::state::{DungeonSettle, QuestBook};
use crate::tables;

/// What the game seam builds from a world event, for the player it tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestTrigger {
    EnterScene {
        scene_id: SceneId,
        kind: Entered,
    },
    /// A successful `SceneTransToPointReq`.
    ManualTransport,
    /// A transfer finished in `scene_id`, same-scene ones and logins too.
    TransferFinished {
        scene_id: SceneId,
    },
    LeaveQuestSceneRange {
        quest: QuestId,
    },
    /// The player got to the place a step with no finish content guides to.
    ReachQuestPlace {
        quest: QuestId,
    },
    /// The player went in or out of the place that step fields the shooter in.
    CrossShooterPlace {
        quest: QuestId,
    },
    /// To the scene owner, with `state` the gadget's new one.
    GadgetState {
        group_id: GroupId,
        config_id: ConfigId,
        state: u32,
    },
    /// To the player whose avatar fired it, by `TriggerExcelConfigData` id, not the config id.
    GroupTrigger {
        trigger_id: u32,
    },
    /// To the scene owner.
    GroupCleared {
        group_id: GroupId,
    },
    /// The pattern half of a group clear: a pattern group of scene 3 was cleared.
    PatternGroupCleared {
        pattern_id: u32,
        parent_quest: MainQuestId,
    },
    /// To the killer.
    KillMonster {
        monster_id: MonsterId,
    },
    /// To the scene owner, whatever killed it.
    MonsterDie {
        monster_id: MonsterId,
    },
    /// To the scene owner, any gadget, grouped or not.
    GadgetDestroyed {
        gadget_id: GadgetId,
    },
    InteractGadget {
        gadget_id: GadgetId,
    },
    /// To the scene owner, with the chest group's block entry area, else 0.
    ChestOpened {
        scene_id: SceneId,
        gadget_id: GadgetId,
        area_id: u32,
    },
    /// The level tag a change made active.
    LevelTag {
        level_tag: u32,
    },
    GameTime {
        minutes: u64,
    },
    /// The whole team died outside a dungeon.
    TeamDead,
    Skill {
        skill_id: SkillId,
    },
    /// Entering a dungeon, to each entering player.
    EnterDungeon {
        dungeon_id: DungeonId,
    },
    /// A dungeon settled on success, to each settled player.
    FinishDungeon {
        dungeon_id: DungeonId,
    },
    /// A dungeon settled on any other outcome.
    FailDungeon {
        dungeon_id: DungeonId,
    },
    /// To the player whose statue claim went through.
    DungeonOpenStatue {
        dungeon_id: DungeonId,
    },
    /// Group Lua's `NotifyQuestWorktopSelection`, to the context's player.
    WorktopSelect {
        scene_id: SceneId,
        group_id: GroupId,
        config_id: ConfigId,
    },
    /// One per level a statue reached.
    CityLevelUp {
        city_id: u32,
        last_level: u32,
        level: u32,
    },
    /// Only accept checks hear it.
    AranaraState,
    /// An NPC scanned or intel bought, heard only by accept checks.
    Intelligence,
    /// On a new climate area id, heard only by accept checks.
    ClimateArea,
    /// A region entered, to the avatar's player.
    EnterRegion {
        group_id: GroupId,
        region_config_id: ConfigId,
    },
    /// An activity opened: the `PERSONAL_LINE_UNLOCK` accepts.
    ActivityStarted,
    /// An activity settled, also the `ACTIVITY_END` content.
    ActivityEnded,
    /// One per recipe learned from its item.
    RecipeUnlocked {
        recipe_id: u32,
    },
    /// To the player who passed it, with the floor's 1-based index.
    FinishTowerLevel {
        floor_index: u32,
        level_index: u32,
    },
    /// To the player who started the battle.
    SealBattle {
        scene_id: SceneId,
        group_id: GroupId,
        config_id: ConfigId,
        win: bool,
    },
    /// Assumed: the player called their train, world-ability's `PlayerTrainCalled`.
    PlayerTrainCalled,
    /// Feature-activity's accumulable exhibition write, with the value after it.
    ExhibitionAccumulated {
        exhibition_id: u32,
        accumulable: u32,
    },
    /// Feature-widget's slot change after a `SetWidgetSlotReq`, for the content to read the slots.
    WidgetSlotsChanged,
    /// After a bag or quick use went through.
    UseWidget {
        material_id: ItemId,
    },
    EnterVehicle {
        gadget_id: GadgetId,
    },
    /// World-gadget's vehicle exit, to the rider, by the vehicle's gadget id.
    LeaveVehicle {
        gadget_id: GadgetId,
    },
    /// To the player whose widget caught the monster.
    CaptureSucc {
        monster_id: MonsterId,
        material_id: ItemId,
    },
    /// To the angler, once per caught fish.
    FishingSucc {
        fish_id: u32,
        furniture: bool,
    },
    /// After every card game settle, won or lost.
    GcgLevelSettle {
        level_id: u32,
        won: bool,
    },
    /// Exp added at a level with a lock row, heard only by accept checks.
    GcgExpOverflow,
    /// A kind counted `key` on its record.
    ActivityTriggerUpdate {
        activity_id: u32,
        key: u32,
    },
    /// From the delivery kind's failed watcher.
    ActivityTriggerFailed {
        activity_id: u32,
    },
    /// Which only the roguelike dungeon runtime raises.
    EnterRogueDungeon {
        stage_id: u32,
    },
    /// The Irodori flower theme and the two poetry events, by theme.
    Irodori {
        kind: IrodoriKind,
        theme_id: u32,
    },
    /// Assumed: an avatar's own catch of an animal, feature-widget's settle of its net.
    AvatarCaptureAnimal {
        avatar_id: AvatarId,
        monster_id: MonsterId,
    },
    /// Assumed: a dish cooked at a quest pot, by the pot gadget's group and config.
    FoodCooked {
        group_id: GroupId,
        config_id: ConfigId,
        item_id: ItemId,
    },
    /// Assumed: a buy left every goods of the shop type at its limit, from feature-shop.
    ShopSoldOut {
        shop_type: u32,
    },
    /// Assumed: an achievement moved to `status`, the wire `Achievement.Status` code.
    AchievementStatus {
        achievement_id: u32,
        status: u32,
    },
}

/// Which of the three Irodori events, one per `IRODORI_*` content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrodoriKind {
    FlowerCombination,
    PoetryMinProgress,
    PoetryFilled,
}

/// The scene types of a scene entry, as seen by the entering player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entered {
    MyWorld,
    MyRoom,
    MyHomeWorld,
    Other,
}

/// Queues the trigger's content update, after the accept checks run first.
pub fn trigger(world: &mut World, player: Entity, trigger: QuestTrigger) {
    match trigger {
        QuestTrigger::CityLevelUp { .. } => {
            accept_by_cond(world, player, QuestCondType::CityLevelEqualGreater, None);
        }
        QuestTrigger::AranaraState => {
            accept_by_cond(world, player, QuestCondType::AranaraCollectionStateEq, None);
            return;
        }
        QuestTrigger::Intelligence => {
            for kind in [
                QuestCondType::IntelligenceShopItemHasBought,
                QuestCondType::CuratoriumIntelligenceFinishScan,
            ] {
                accept_by_cond(world, player, kind, None);
            }
            return;
        }
        QuestTrigger::ClimateArea => {
            accept_by_cond(world, player, QuestCondType::CurClimate, None);
            return;
        }
        QuestTrigger::ActivityStarted => {
            accept_by_cond(world, player, QuestCondType::PersonalLineUnlock, None);
            return;
        }
        QuestTrigger::ActivityEnded => {
            accept_by_cond(world, player, QuestCondType::ActivityEnd, None);
        }
        QuestTrigger::EnterRegion { group_id, region_config_id } => {
            if names_region(world, group_id, region_config_id) {
                accept_by_cond(world, player, QuestCondType::PlayerEnterRegion, None);
            }
            return;
        }
        QuestTrigger::ReachQuestPlace { quest } => {
            lifecycle::arrive(world, player, quest);
            return;
        }
        QuestTrigger::CrossShooterPlace { quest } => {
            exec::cross_shooter_place(world, player, quest);
            return;
        }
        QuestTrigger::GcgExpOverflow => {
            accept_by_cond(world, player, QuestCondType::GcgExpOverflow, None);
            return;
        }
        QuestTrigger::LevelTag { .. } => {
            accept_by_cond(world, player, QuestCondType::SceneLevelTagEq, None);
        }
        QuestTrigger::EnterScene { .. } => {
            lifecycle::rearm_scene_ranges(world, player);
            set_unsettled(world, player, None);
            accept_by_cond(world, player, QuestCondType::PresentAtSpecificScene, None);
            lifecycle::retry_start_rollbacks(world, player);
        }
        QuestTrigger::TransferFinished { .. } => {
            exec::rearm_shooter_places(world, player);
            accept_by_cond(world, player, QuestCondType::PresentAtSpecificScene, None);
            lifecycle::retry_start_rollbacks(world, player);
        }
        QuestTrigger::EnterDungeon { dungeon_id } => {
            set_unsettled(world, player, Some(dungeon_id));
            exec::run_held(world, player, dungeon_id);
            exec::begin_dungeon_loans(world, player, dungeon_id);
        }
        QuestTrigger::FinishDungeon { dungeon_id } => {
            set_unsettled(world, player, None);
            record_settle(world, player, dungeon_id, DungeonSettle::Finished);
        }
        QuestTrigger::FailDungeon { dungeon_id } => {
            set_unsettled(world, player, None);
            record_settle(world, player, dungeon_id, DungeonSettle::Failed);
        }
        _ => {}
    }

    update(world, player, ContentEvent::World(trigger));
}

/// Some accept cond waits on this region.
fn names_region(world: &World, group_id: GroupId, region_config_id: ConfigId) -> bool {
    let data = tables(world);
    let quests = data.quest();
    let waiting = quests.accept_candidates(QuestCondType::PlayerEnterRegion, group_id.0.into());
    let conds = waiting
        .iter()
        .filter_map(|&quest| quests.subs.get(quest)?.accept.as_ref())
        .flat_map(|accept| &accept.conds);

    conds
        .filter(|cond| cond.kind.known() == Some(QuestCondType::PlayerEnterRegion))
        .any(|cond| cond.params.get(1) == Some(&i64::from(region_config_id.0)))
}

/// The unsettled run of the save.
///
/// Written only on a change, so a save is not redone for nothing.
fn set_unsettled(world: &mut World, player: Entity, dungeon: Option<DungeonId>) {
    let unchanged = world
        .get::<QuestBook>(player)
        .is_none_or(|book| book.unsettled_dungeon == dungeon);
    if unchanged {
        return;
    }

    if let Some(mut book) = world.get_mut::<QuestBook>(player) {
        book.unsettled_dungeon = dungeon;
    }
}

/// The last settle, kept until the login refresh.
fn record_settle(world: &mut World, player: Entity, dungeon: DungeonId, settle: DungeonSettle) {
    if let Some(mut book) = world.get_mut::<QuestBook>(player) {
        book.last_dungeon_settle.insert(dungeon, settle);
    }
}

/// Contents match the key, accept conds the key read as a number.
pub fn lua_notify(world: &mut World, player: Entity, key: &str) {
    if let Ok(param) = key.parse() {
        world.entity_mut(player).insert(LuaNotifyParam(param));
    }

    update(world, player, ContentEvent::LuaNotify { key: key.into() });
    accept_by_cond(world, player, QuestCondType::LuaNotify, None);

    world.entity_mut(player).remove::<LuaNotifyParam>();
}

/// The `AddQuestContentProgressReq` a client sends on a finished plot, for a server stand-in.
pub fn finish_plot(world: &mut World, player: Entity, plot: u32) {
    let event = ContentEvent::Plot {
        kind: QuestContentType::FinishPlot,
        param: plot,
        add: 1,
    };
    update(world, player, event);
}

pub(crate) fn update(world: &mut World, player: Entity, event: ContentEvent) {
    push(world, player, QuestOp::Update(event));
}

/// Only `PACK_HAVE_ITEM` narrows the quests by its item.
pub(crate) fn accept_by_cond(
    world: &mut World,
    player: Entity,
    kind: QuestCondType,
    item: Option<ItemId>,
) {
    let data = tables(world);
    let quests = match item {
        Some(item) => data
            .quest()
            .accept_candidates(kind, i64::from(item.0))
            .to_vec(),
        None => data.quest().accept_candidates_of(kind),
    };
    accept_all(world, player, quests);
}

/// The recovered count conds can turn true on a gain or a loss, as their contents move on both.
fn accept_by_item_num(world: &mut World, player: Entity, item: ItemId) {
    for kind in [
        QuestCondType::ItemNumEqual,
        QuestCondType::ItemNumGreater,
        QuestCondType::ItemNumLess,
    ] {
        accept_by_cond(world, player, kind, Some(item));
    }
}

/// Plus other mains' readers: steps may accept, then contents move.
pub(crate) fn quest_var_changed(world: &mut World, player: Entity, main: MainQuestId) {
    let data = tables(world);
    let mut candidates = data.quest().subs_of(main).to_vec();
    candidates.extend_from_slice(data.quest().quest_var_readers(main));
    accept_all(world, player, candidates);
    update(world, player, ContentEvent::QuestVar { main });
}

fn accept_all(world: &mut World, player: Entity, quests: Vec<QuestId>) {
    let accepts: Vec<QuestOp> = quests
        .iter()
        .copied()
        .filter(|&quest| !live_or_queued(world, player, quest))
        .map(|quest| QuestOp::Accept {
            quest,
            source: AcceptSource::Cond,
            gate: Gate::Honour,
        })
        .collect();
    push_all(world, player, accepts);
    crate::cond::meet::check(world, player, &quests);
}

/// Live quests, unless a `Remove` is queued, and queued accepts, so parallel steps do not requeue.
fn live_or_queued(world: &World, player: Entity, quest: QuestId) -> bool {
    let live = world
        .get::<QuestBook>(player)
        .is_some_and(|book| book.quest(quest).is_some());
    let staying = live && !is_remove_queued(world, player, quest);

    staying || is_accept_queued(world, player, quest)
}

/// The player-core events the quest comp handles, in its handlers' order.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let player = event.player;
    match &event.kind {
        PlayerEventKind::LevelUp { new, .. } => {
            accept_by_cond(world, player, QuestCondType::PlayerLevelEqualGreater, None);
            lifecycle::start_all(world, player);
            update(world, player, ContentEvent::LevelUp { level: *new });
        }
        PlayerEventKind::ItemsObtained { items, .. } => {
            for obtained in items {
                let change = ItemChange::Obtained(obtained.count);
                item_changed(world, player, obtained.item_id, change);
                let item = Some(obtained.item_id);
                accept_by_cond(world, player, QuestCondType::PackHaveItem, item);
                accept_by_cond(world, player, QuestCondType::HistoryGotAnyItem, None);
                accept_by_item_num(world, player, obtained.item_id);
            }
        }
        PlayerEventKind::ItemsLost { items, .. } => {
            for lost in items {
                item_changed(world, player, lost.item, ItemChange::Lost(lost.count));
                accept_by_item_num(world, player, lost.item);
            }
        }
        PlayerEventKind::ItemUsed { item, count } => {
            let used = ContentEvent::ItemUsed { item: *item, count: *count };
            update(world, player, used);
        }
        PlayerEventKind::OpenStateChanged { .. } => {
            accept_by_cond(world, player, QuestCondType::OpenStateEqual, None);
        }
        PlayerEventKind::PropChanged { prop: PlayerProp::WorldLevelLimit, .. } => {
            accept_by_cond(world, player, QuestCondType::WorldLevelReach, None);
        }
        PlayerEventKind::AvatarObtained { .. } => {
            accept_by_cond(world, player, QuestCondType::PlayerHaveAvatar, None);
            accept_by_cond(world, player, QuestCondType::AvatarFetterEqualGreater, None);
        }
        PlayerEventKind::FetterLevelUp { .. } => {
            accept_by_cond(world, player, QuestCondType::AvatarFetterEqualGreater, None);
        }
        PlayerEventKind::ElementChanged { .. } => {
            accept_by_cond(world, player, QuestCondType::AvatarElementEqual, None);
            accept_by_cond(world, player, QuestCondType::AvatarElementNotEqual, None);
        }
        PlayerEventKind::CurrentAvatarChanged { .. } => {
            accept_by_cond(world, player, QuestCondType::AvatarCanChangeElement, None);
            accept_by_cond(world, player, QuestCondType::AvatarElementEqual, None);
            accept_by_cond(world, player, QuestCondType::AvatarElementNotEqual, None);
        }
        PlayerEventKind::ProfileChanged { field: ProfileField::Nickname } => {
            update(world, player, ContentEvent::Nickname)
        }
        PlayerEventKind::PointUnlocked { scene_id, point_id } => {
            let unlocked = ContentEvent::PointUnlocked { scene_id: *scene_id, point_id: *point_id };
            update(world, player, unlocked);
        }
        PlayerEventKind::AreaUnlocked { scene_id, area_id } => {
            let unlocked = ContentEvent::AreaUnlocked { scene_id: *scene_id, area_id: *area_id };
            update(world, player, unlocked);
        }
        _ => {}
    }
}

fn item_changed(world: &mut World, player: Entity, item: ItemId, change: ItemChange) {
    let held = item::count(world, player, item);
    update(world, player, ContentEvent::Item { item, held, change });
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_core::avatar::{self, AddNotify, AvatarDepots, AvatarFetter};
    use open_shen_player_core::basic::set_prop;
    use open_shen_player_core::item::{Cost, check_cost, grant, pay};
    use open_shen_player_core::team::facts::WorldFacts;
    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::{AvatarId, ElementType, Guid, ItemCount, SkillDepotId, Vec3};

    use super::*;
    use crate::api::state;
    use crate::cond::CONDS;
    use crate::cond::LuaNotifyParam;
    use crate::gate::handler::Handlers;
    use crate::ops::{RemoveKind, Tell, guarded, push_with};
    use crate::reads::WorldReads;
    use crate::state::QuestState;
    use crate::testing::{
        ACTIVITY_END_QUEST, AMBER, ARANARA_QUEST, CAN_CHANGE_QUEST, CITY_QUEST, CLIMATE_QUEST,
        COMMON_DEPOT, CRICKET, CRICKET_OR_QUEST, CRICKET_QUEST, ELEMENT_QUEST, ENDED_SCHEDULE,
        FAN_FOLLOW, FAN_GATE, FAN_STEPS, FETTER_QUEST, GAIN_COUNT_QUEST, GCG_LOCK_LEVEL, GCG_QUEST,
        GLOBAL_NOT_QUEST, HAVE_AVATAR_QUEST, HISTORY_QUEST, Harness, INTEL_QUEST, INTERVAL_QUEST,
        ITEM_COUNT_QUEST, LUA_QUEST, MAIN, MATERIAL, PRESENT_QUEST, PRESENT_STEP, QUEST, REGION,
        REGION_GROUP, REGION_QUEST, ROOM_QUEST, SCANNED_QUEST, TAG_QUEST, TRAVELER, UID,
        VAR_READER_QUEST, WIND_DEPOT, WORLD_LEVEL_QUEST, fan_step, plot,
    };
    use crate::vars::{VarOp, VarWrite, set_global_var, write_quest_vars};

    fn with_built_conds() -> Harness {
        let mut harness = Harness::new();
        let handlers = Handlers {
            conds: CONDS,
            ..*harness.world.resource::<Handlers>()
        };
        harness.world.insert_resource(handlers);

        harness
    }

    #[test]
    fn a_stand_in_plot_finishes_the_step_waiting_on_it_and_no_other() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;
        let plot = u32::try_from(plot(QUEST)).unwrap();

        finish_plot(&mut harness.world, player, plot + 1);
        assert_eq!(state(&harness.world, player, QUEST), QuestState::Unfinished);
        finish_plot(&mut harness.world, player, plot);
        assert_eq!(state(&harness.world, player, QUEST), QuestState::Finished);
    }

    #[test]
    fn a_quest_accepted_by_a_level_tag_change_also_takes_its_update() {
        let mut harness = with_built_conds();
        harness.world.insert_resource(WorldReads {
            level_tags: |_, _| vec![7],
            ..WorldReads::default()
        });

        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::LevelTag { level_tag: 8 },
        );
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, TAG_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_city_level_up_accepts_quests_waiting_on_it_then_moves_their_contents() {
        let mut harness = with_built_conds();
        harness.world.insert_resource(WorldReads {
            city_level: |_, _, city| (city == 1).then_some(2),
            ..WorldReads::default()
        });

        let up = |last_level, level| QuestTrigger::CityLevelUp { city_id: 1, last_level, level };

        trigger(&mut harness.world, harness.player, up(1, 2));
        harness.settle();
        assert_eq!(
            state(&harness.world, harness.player, CITY_QUEST),
            QuestState::Unfinished
        );

        trigger(&mut harness.world, harness.player, up(2, 3));
        harness.settle();
        assert_eq!(
            state(&harness.world, harness.player, CITY_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn an_aranara_state_change_accepts_quests_waiting_on_that_state() {
        let mut harness = with_built_conds();

        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::AranaraState,
        );
        harness.settle();
        assert!(harness.book().quest(ARANARA_QUEST).is_none());

        harness.world.insert_resource(WorldReads {
            aranara_state: |_, _, kind, id| (kind, id).eq(&(1, 1)).then_some(2),
            ..WorldReads::default()
        });

        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::AranaraState,
        );
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, ARANARA_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn a_purchase_or_a_scan_accepts_quests_waiting_on_it() {
        let mut harness = with_built_conds();
        let player = harness.player;
        let told = |harness: &mut Harness| {
            trigger(&mut harness.world, player, QuestTrigger::Intelligence);
            harness.settle();
            [INTEL_QUEST, SCANNED_QUEST].map(|quest| harness.book().quest(quest).is_some())
        };

        assert_eq!(told(&mut harness), [false, false]);

        harness.world.insert_resource(WorldReads {
            intelligence_bought: |_, _, goods| goods == 4,
            ..WorldReads::default()
        });
        assert_eq!(told(&mut harness), [true, false]);

        harness.world.insert_resource(WorldReads {
            intelligence_scanned_by: |_, _, npc| (npc == 670_005).then_some(AMBER),
            ..WorldReads::default()
        });
        assert_eq!(told(&mut harness), [true, true]);
    }

    #[test]
    fn an_element_change_accepts_quests_waiting_on_the_new_element() {
        let mut harness = with_built_conds();
        let depots = AvatarDepots { current: COMMON_DEPOT, depots: BTreeMap::new() };
        let avatar_id = TRAVELER;
        let avatar = harness.world.spawn((Avatar { avatar_id }, depots)).id();
        let team = ActiveTeam { avatars: vec![avatar], current: avatar };
        let player = harness.player;
        harness.world.entity_mut(player).insert(team);
        let changed = |old, new| PlayerEvent {
            uid: UID,
            player,
            kind: PlayerEventKind::ElementChanged { guid: Guid(1), old, new },
        };

        on_player_event(
            &mut harness.world,
            &changed(ElementType::Wind, ElementType::None),
        );
        harness.settle();
        assert!(harness.book().quest(ELEMENT_QUEST).is_none());

        harness
            .world
            .get_mut::<AvatarDepots>(avatar)
            .unwrap()
            .current = WIND_DEPOT;
        on_player_event(
            &mut harness.world,
            &changed(ElementType::None, ElementType::Wind),
        );
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, ELEMENT_QUEST),
            QuestState::Unfinished
        );
    }

    fn spawn_avatar(harness: &mut Harness, avatar_id: AvatarId, current: SkillDepotId) -> Entity {
        let depots = AvatarDepots { current, depots: BTreeMap::new() };
        harness.world.spawn((Avatar { avatar_id }, depots)).id()
    }

    #[test]
    fn a_current_avatar_change_accepts_quests_waiting_on_the_new_avatar_s_element() {
        let mut harness = with_built_conds();
        let elementless = spawn_avatar(&mut harness, AvatarId(10000021), SkillDepotId(90101));
        let traveler = spawn_avatar(&mut harness, TRAVELER, WIND_DEPOT);
        let team = ActiveTeam {
            avatars: vec![elementless, traveler],
            current: elementless,
        };

        let player = harness.player;
        harness.world.entity_mut(player).insert(team);
        let kind = PlayerEventKind::CurrentAvatarChanged { old: Guid(2), new: Guid(1) };
        let changed = PlayerEvent { uid: UID, player, kind };

        on_player_event(&mut harness.world, &changed);
        harness.settle();
        assert!(harness.book().quest(ELEMENT_QUEST).is_none());
        assert!(harness.book().quest(CAN_CHANGE_QUEST).is_none());

        harness.world.get_mut::<ActiveTeam>(player).unwrap().current = traveler;
        on_player_event(&mut harness.world, &changed);
        harness.settle();

        for quest in [ELEMENT_QUEST, CAN_CHANGE_QUEST] {
            assert_eq!(state(&harness.world, player, quest), QuestState::Unfinished);
        }
    }

    #[test]
    fn a_world_level_limit_change_accepts_quests_waiting_on_that_limit() {
        let mut harness = with_built_conds();
        let player = harness.player;
        let raised = PlayerEvent {
            uid: UID,
            player,
            kind: PlayerEventKind::PropChanged {
                prop: PlayerProp::WorldLevelLimit,
                old: 0,
                new: 1,
            },
        };

        set_prop(&mut harness.world, player, PlayerProp::WorldLevelLimit, 1);
        on_player_event(&mut harness.world, &raised);
        harness.settle();

        assert_eq!(
            state(&harness.world, player, WORLD_LEVEL_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn a_climate_area_change_accepts_quests_waiting_on_that_climate() {
        let mut harness = with_built_conds();

        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::ClimateArea,
        );
        harness.settle();
        assert!(harness.book().quest(CLIMATE_QUEST).is_none());

        let (world, player) = (&mut harness.world, harness.player);
        set_prop(world, player, PlayerProp::CurClimateAreaClimateType, 1);
        set_prop(world, player, PlayerProp::CurClimateAreaId, 7);
        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::ClimateArea,
        );
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, CLIMATE_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn entering_a_region_an_accept_cond_names_accepts_quests_standing_in_it() {
        let mut harness = with_built_conds();
        let entered = |region_config_id| QuestTrigger::EnterRegion {
            group_id: REGION_GROUP,
            region_config_id,
        };

        trigger(&mut harness.world, harness.player, entered(REGION));
        harness.settle();
        assert!(harness.book().quest(REGION_QUEST).is_none());

        harness.world.insert_resource(WorldReads {
            in_group_region: |_, _, _, _| true,
            ..WorldReads::default()
        });

        trigger(
            &mut harness.world,
            harness.player,
            entered(ConfigId(REGION.0 + 1)),
        );
        harness.settle();
        assert!(harness.book().quest(REGION_QUEST).is_none());

        trigger(&mut harness.world, harness.player, entered(REGION));
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, REGION_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn an_activity_settle_accepts_quests_waiting_on_their_schedule_s_end() {
        let mut harness = with_built_conds();

        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::ActivityEnded,
        );
        harness.settle();
        assert!(harness.book().quest(ACTIVITY_END_QUEST).is_none());

        harness.world.insert_resource(WorldReads {
            activity_schedule_ended: |_, schedule| schedule == ENDED_SCHEDULE,
            ..WorldReads::default()
        });

        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::ActivityEnded,
        );
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, ACTIVITY_END_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn an_exp_overflow_accepts_quests_waiting_on_its_level_and_moves_no_content() {
        let mut harness = with_built_conds();

        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::GcgExpOverflow,
        );
        harness.settle();
        assert!(harness.book().quest(GCG_QUEST).is_none());

        harness.world.insert_resource(WorldReads {
            gcg_exp_overflow: |_, _, level| level == GCG_LOCK_LEVEL,
            ..WorldReads::default()
        });

        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::GcgExpOverflow,
        );
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, GCG_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn entering_a_scene_accepts_quests_waiting_on_being_there() {
        let mut harness = with_built_conds();
        let entered = QuestTrigger::EnterScene { scene_id: SceneId(20299), kind: Entered::Other };

        trigger(&mut harness.world, harness.player, entered);
        harness.settle();
        assert!(harness.book().quest(PRESENT_QUEST).is_none());

        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(20299), Vec3::default())),
            ..WorldReads::default()
        });

        trigger(&mut harness.world, harness.player, entered);
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, PRESENT_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn a_finished_transfer_accepts_quests_waiting_on_being_there() {
        let mut harness = with_built_conds();
        let finished = QuestTrigger::TransferFinished { scene_id: SceneId(20299) };

        trigger(&mut harness.world, harness.player, finished);
        harness.settle();
        assert!(harness.book().quest(PRESENT_QUEST).is_none());

        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(20299), Vec3::default())),
            ..WorldReads::default()
        });

        trigger(&mut harness.world, harness.player, finished);
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, PRESENT_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn a_present_step_started_before_the_location_exists_finishes_on_the_transfer() {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: PRESENT_STEP,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });

        assert_eq!(
            state(&harness.world, harness.player, PRESENT_STEP),
            QuestState::Unfinished
        );

        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(20299), Vec3::default())),
            ..WorldReads::default()
        });
        let finished = |scene| QuestTrigger::TransferFinished { scene_id: SceneId(scene) };

        trigger(&mut harness.world, harness.player, finished(3));
        harness.settle();
        assert_eq!(
            state(&harness.world, harness.player, PRESENT_STEP),
            QuestState::Unfinished
        );

        trigger(&mut harness.world, harness.player, finished(20299));
        harness.settle();
        assert_eq!(
            state(&harness.world, harness.player, PRESENT_STEP),
            QuestState::Finished
        );
    }

    #[test]
    fn entering_a_scene_arms_a_room_content_s_range_again_and_moves_it() {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            dummy_point: |_, _, _| Some(Vec3::new(100.0, 0.0, 100.0)),
            location: |_, _| Some((SceneId(1072), Vec3::default())),
            ..WorldReads::default()
        });

        let armed = |harness: &Harness| {
            let intents = harness.intents();
            let ranges = intents
                .iter()
                .filter(|intent| intent.starts_with("RegisterQuestSceneRange"));

            ranges.count()
        };

        let enter = |scene, kind| QuestTrigger::EnterScene { scene_id: SceneId(scene), kind };

        harness.push(QuestOp::Accept {
            quest: ROOM_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });

        assert_eq!(armed(&harness), 1);

        trigger(
            &mut harness.world,
            harness.player,
            enter(1072, Entered::MyRoom),
        );
        harness.settle();
        assert_eq!(armed(&harness), 2);
        assert_eq!(
            state(&harness.world, harness.player, ROOM_QUEST),
            QuestState::Unfinished
        );

        harness.world.insert_resource(WorldReads {
            dummy_point: |_, _, _| Some(Vec3::new(100.0, 0.0, 100.0)),
            location: |_, _| Some((SceneId(5), Vec3::default())),
            ..WorldReads::default()
        });

        trigger(&mut harness.world, harness.player, enter(5, Entered::Other));
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, ROOM_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_lua_notify_accepts_quests_waiting_on_its_number_only_while_raised() {
        let mut harness = with_built_conds();

        for key in ["41", "Q42", ""] {
            lua_notify(&mut harness.world, harness.player, key);
            harness.settle();
        }

        assert!(harness.book().quest(LUA_QUEST).is_none());

        lua_notify(&mut harness.world, harness.player, "42");
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, LUA_QUEST),
            QuestState::Unfinished
        );
        assert!(
            harness
                .world
                .get::<LuaNotifyParam>(harness.player)
                .is_none()
        );
    }

    #[test]
    fn an_obtained_item_accepts_quests_waiting_on_the_obtain_history() {
        let mut harness = with_built_conds();
        let line = ItemCount { item: MATERIAL, count: 1 };

        grant(
            &mut harness.world,
            harness.player,
            &[line],
            ActionReasonType::GM.into(),
        );
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, HISTORY_QUEST),
            QuestState::Unfinished
        );
    }

    fn gain(harness: &mut Harness, count: u32) {
        let line = ItemCount { item: MATERIAL, count };
        let reason = ActionReasonType::GM.into();
        grant(&mut harness.world, harness.player, &[line], reason);
        harness.settle();
    }

    fn accept_gain_count(harness: &mut Harness) {
        harness.push(QuestOp::Accept {
            quest: GAIN_COUNT_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });
    }

    fn gained(harness: &Harness) -> (QuestState, u32) {
        let quest = harness.book().quest(GAIN_COUNT_QUEST).unwrap();
        (quest.state, quest.finish_progress[0])
    }

    #[test]
    fn an_item_gain_exhibition_counts_only_what_came_in_since_the_step_began() {
        let mut harness = Harness::new();
        gain(&mut harness, 2);

        accept_gain_count(&mut harness);
        assert_eq!(gained(&harness), (QuestState::Unfinished, 0));
        gain(&mut harness, 2);
        assert_eq!(gained(&harness), (QuestState::Unfinished, 2));

        let cost = Cost(vec![ItemCount { item: MATERIAL, count: 3 }]);
        let reason = ActionReasonType::QUEST_ITEM;
        let token = check_cost(&harness.world, harness.player, &cost, reason).unwrap();
        pay(&mut harness.world, token);
        harness.settle();
        harness.login();
        assert_eq!(gained(&harness), (QuestState::Unfinished, 2));

        gain(&mut harness, 1);
        assert_eq!(gained(&harness).0, QuestState::Finished);
    }

    #[test]
    fn an_item_gain_exhibition_starts_over_with_its_step() {
        let mut harness = Harness::new();
        accept_gain_count(&mut harness);
        gain(&mut harness, 2);

        harness.push(QuestOp::Remove {
            quest: GAIN_COUNT_QUEST,
            tell: Tell::Client,
            kind: RemoveKind::Rollback,
        });
        accept_gain_count(&mut harness);

        assert_eq!(gained(&harness), (QuestState::Unfinished, 0));
    }

    fn obtain_amber(harness: &mut Harness) -> Entity {
        let (world, player) = (&mut harness.world, harness.player);
        avatar::obtain(
            world,
            player,
            AMBER,
            ActionReasonType::NONE,
            AddNotify::Skip,
        );
        harness.settle();

        avatar::by_id(&harness.world, harness.player, AMBER).unwrap()
    }

    #[test]
    fn a_rising_friendship_accepts_quests_waiting_on_that_level() {
        let mut harness = with_built_conds();
        let amber = obtain_amber(&mut harness);
        let player = harness.player;
        let mut befriend = |level| {
            let fetter = AvatarFetter { level, ..AvatarFetter::default() };
            harness.world.entity_mut(amber).insert(fetter);
            let kind = PlayerEventKind::FetterLevelUp { guid: Guid(1), level };
            on_player_event(&mut harness.world, &PlayerEvent { uid: UID, player, kind });
            harness.settle();
            harness.book().quest(FETTER_QUEST).map(|quest| quest.state)
        };

        assert_eq!(befriend(2), None);
        assert_eq!(befriend(4), Some(QuestState::Unfinished));
    }

    #[test]
    fn a_new_avatar_accepts_quests_waiting_on_it() {
        let mut harness = with_built_conds();

        obtain_amber(&mut harness);

        assert_eq!(
            state(&harness.world, harness.player, HAVE_AVATAR_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn an_item_count_change_either_way_accepts_quests_waiting_on_that_count() {
        let mut harness = with_built_conds();
        let line = |count| ItemCount { item: MATERIAL, count };

        grant(
            &mut harness.world,
            harness.player,
            &[line(2)],
            ActionReasonType::GM.into(),
        );
        harness.settle();
        assert!(harness.book().quest(ITEM_COUNT_QUEST).is_none());

        let cost = Cost(vec![line(1)]);
        let reason = ActionReasonType::QUEST_ITEM;
        let token = check_cost(&harness.world, harness.player, &cost, reason).unwrap();
        pay(&mut harness.world, token);
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, ITEM_COUNT_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn a_global_var_write_accepts_quests_waiting_on_it_leaving_a_value() {
        let mut harness = with_built_conds();

        set_global_var(&mut harness.world, harness.player, 9001, 0);
        harness.settle();
        assert!(harness.book().quest(GLOBAL_NOT_QUEST).is_none());
        set_global_var(&mut harness.world, harness.player, 9001, 2);
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, GLOBAL_NOT_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn a_quest_var_change_accepts_other_mains_naming_that_parent() {
        let mut harness = with_built_conds();
        harness.push(QuestOp::Accept {
            quest: QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });

        harness.settle();
        assert!(harness.book().quest(VAR_READER_QUEST).is_none());

        let write = VarWrite { index: 0, value: 1, op: VarOp::Set };
        write_quest_vars(&mut harness.world, harness.player, MAIN, &[write]).unwrap();
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, VAR_READER_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn starting_a_quest_accepts_quests_waiting_on_its_state_interval() {
        let mut harness = with_built_conds();

        harness.push(QuestOp::Accept {
            quest: QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, INTERVAL_QUEST),
            QuestState::Unfinished
        );
    }

    #[derive(Resource, Default)]
    struct OpsRun(usize);

    fn count_and_run(world: &mut World, player: Entity, op: QuestOp) {
        world.resource_mut::<OpsRun>().0 += 1;
        lifecycle::run(world, player, op);
    }

    #[test]
    fn parallel_steps_accepted_together_leave_the_drain_room_for_other_quests() {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: FAN_GATE,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });

        harness.world.init_resource::<OpsRun>();

        let finish = QuestOp::Finish { quest: FAN_GATE };
        push_with(&mut harness.world, harness.player, [finish], count_and_run);
        harness.settle();

        for index in 1..=FAN_STEPS {
            let step = fan_step(index);
            assert_eq!(
                state(&harness.world, harness.player, step),
                QuestState::Unfinished,
                "{step}"
            );
        }

        assert_eq!(
            state(&harness.world, harness.player, FAN_FOLLOW),
            QuestState::Unfinished
        );

        // About four ops a step; each start requeuing its siblings runs about 5000.
        let ran = harness.world.resource::<OpsRun>().0;
        assert!(ran < 5 * FAN_STEPS as usize, "{ran} ops");
    }

    #[test]
    fn a_live_quest_with_its_removal_queued_is_accepted_again_behind_it() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;

        guarded(&mut harness.world, player, |world| {
            let remove = QuestOp::Remove {
                quest: QUEST,
                tell: Tell::Nobody,
                kind: RemoveKind::ParentEnded,
            };
            push(world, player, remove);
            accept_all(world, player, vec![QUEST]);
        });

        assert_eq!(state(&harness.world, player, QUEST), QuestState::Unfinished);
    }

    fn accept_crickets(harness: &mut Harness) {
        for quest in [CRICKET_QUEST, CRICKET_OR_QUEST] {
            harness.push(QuestOp::Accept {
                quest,
                source: AcceptSource::Gm,
                gate: Gate::Honour,
            });
        }
    }

    fn give_crickets(harness: &mut Harness, count: u32) {
        let line = ItemCount { item: CRICKET, count };
        grant(
            &mut harness.world,
            harness.player,
            &[line],
            ActionReasonType::GM.into(),
        );
        harness.settle();
    }

    fn finish_progress(harness: &Harness, quest: QuestId) -> Vec<u32> {
        harness.book().quest(quest).unwrap().finish_progress.clone()
    }

    #[test]
    fn a_granted_cricket_moves_the_material_type_content_and_no_comb_waits_on_the_plot() {
        let mut harness = Harness::new();
        let player = harness.player;
        accept_crickets(&mut harness);

        give_crickets(&mut harness, 1);
        assert_eq!(finish_progress(&harness, CRICKET_QUEST), [1, 0]);
        assert_eq!(
            state(&harness.world, player, CRICKET_QUEST),
            QuestState::Unfinished
        );
        assert_eq!(
            state(&harness.world, player, CRICKET_OR_QUEST),
            QuestState::Finished
        );

        harness.login();
        assert_eq!(
            state(&harness.world, player, CRICKET_QUEST),
            QuestState::Unfinished
        );

        let plot = u32::try_from(plot(CRICKET_QUEST)).unwrap();
        finish_plot(&mut harness.world, player, plot);
        assert_eq!(
            state(&harness.world, player, CRICKET_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_host_alone_in_co_op_moves_a_single_mode_step_only_at_the_login_refresh() {
        let mut harness = Harness::new();
        let player = harness.player;
        accept_crickets(&mut harness);
        let alone_in_co_op = WorldFacts { world_mp: true, ..WorldFacts::default() };
        harness.world.entity_mut(player).insert(alone_in_co_op);

        give_crickets(&mut harness, 2);
        assert_eq!(finish_progress(&harness, CRICKET_QUEST), [0, 0]);
        assert_eq!(finish_progress(&harness, CRICKET_OR_QUEST), [0, 0]);

        harness.login();
        assert_eq!(finish_progress(&harness, CRICKET_QUEST), [2, 0]);
        assert_eq!(
            state(&harness.world, player, CRICKET_QUEST),
            QuestState::Unfinished
        );
        assert_eq!(
            state(&harness.world, player, CRICKET_OR_QUEST),
            QuestState::Finished
        );
    }
}
