//! Routes from quest and world events into player-watcher's `feed` and `add_raw`.

#[cfg(feature = "world-play")]
use std::collections::BTreeSet;

#[cfg(feature = "world-play")]
use open_shen_ecs::prelude::WorldLevel;
use open_shen_ecs::prelude::{
    Avatar, Entity, GameData, PausableClock, PlayerIndex, PlayerUid, Registrar, World, WorldOwner,
    owner_of,
};
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::arena_challenge::{ArenaChallengeKey, level_won, report_level_won};
#[cfg(feature = "feature-gcg")]
use open_shen_feature_gcg::progress::GcgLeveledUp;
use open_shen_player_core::avatar::AvatarDepots;
use open_shen_player_core::dungeon_records::RunMode;
use open_shen_player_core::team::facts::{FieldAvatars, WorldFacts};
use open_shen_player_quest::daily;
use open_shen_player_quest::event::{
    ChapterStateChanged, DailyTaskFinished, DailyTaskVarChanged, MainCoopSaved, MainCoopVarSet,
    ParentQuestStateChanged, QuestGlobalVarChanged, QuestStateChanged, TalkFinished,
};
use open_shen_player_quest::state::{ChapterState, ParentQuestState, QuestBook, QuestState};
use open_shen_player_quest::vars::quest_global_var;
#[cfg(feature = "feature-gcg")]
use open_shen_player_watcher::on_gcg_level_up;
use open_shen_player_watcher::stats::{self, Activity, MotionStep};
use open_shen_player_watcher::table::{Cx, RefreshFn, id_set};
use open_shen_player_watcher::{
    ChallengeSuccess, SceneClass, Step, WatcherConfig, WatcherEvent, WeeklyBoss, add_raw, feed,
    on_current_avatar_changed, report_with, report_with_cx, set_leaf_refresh,
};
#[cfg(feature = "world-play")]
use open_shen_player_watcher::{
    WatcherId, WatcherKind, WatcherStatus, add, delete, progress, remove,
};
use open_shen_proto::game::MotionState;
use open_shen_resources::{AvatarTables, WatcherTriggerType};
use open_shen_types::{
    ChapterId, ConfigId, DungeonId, EntityCategory, GroupId, SceneId, SkillId, Uid,
};
use open_shen_world_ability::{
    AbilityStateChanged, AbilityStatePassed, AvatarSkillStarted, ShieldSourceNumUpdated,
    StateChange, StateTimerHooks,
};
use open_shen_world_combat::{
    AvatarDied, AvatarFellHurt, AvatarMotionChanged, AvatarSatDown, AvatarSatiationFull,
    CreatureDamaged, ElementEnergyItemUsed, ReactionSite, WatchedReaction, satiation_full,
};
use open_shen_world_dungeon::{ChallengeLeftTimes, DungeonOutcome, DungeonScene, DungeonSettled};
use open_shen_world_gadget::chest::ChestOpened;
use open_shen_world_gadget::gather::Gathered;
use open_shen_world_gadget::interact::{EnvAnimalCaught, GadgetInteracted};
use open_shen_world_gadget::platform::PlatformStarted;
use open_shen_world_gadget::reward::GeneralRewardTaken;
use open_shen_world_gadget::state::InteractEnabled;
use open_shen_world_gadget::vehicle::{
    Vehicle, VehicleDashEnded, VehicleEntered, VehicleExitHooks, VehicleExited, VehicleKilled,
    rider_vehicle_type, riding,
};
use open_shen_world_gadget::{
    BossKilledByHate, Gadget, GadgetDied, Monster, MonsterDied, MonsterKind, WatcherProgressAdded,
};
use open_shen_world_group::api::find_group;
use open_shen_world_group::challenge::{ChallengeFinished, ChallengeResult};
use open_shen_world_group::event::PlayerActionMarked;
use open_shen_world_group::group::Group;
use open_shen_world_group::variable::GroupVariableSet;
#[cfg(feature = "world-play")]
use open_shen_world_play::scene_play::BattleWatchers;
#[cfg(feature = "world-play")]
use open_shen_world_play::{
    CoinCollectResult, GalleryId, GallerySettled, ScenePlayBattleSettled, SettleDetail, StopReason,
};
use open_shen_world_scene::enter::{ScenePresence, is_entering};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::events::{
    AvatarSwitched, ClimateAreaEntered, EnteredScene, PointJumpStarted,
};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{dummy_point, scene_entity};
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::trace;

/// Official `findTopOwner` gives up after ten owners.
const OWNER_HOPS: usize = 10;

/// Official `SitDownInPointWatcher` counts a seat closer than this to its point.
const SIT_DOWN_RADIUS_M: f32 = 10.0;

pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(quest_state_changed);
    r.on_event(parent_quest_state_changed);
    r.on_event(chapter_state_changed);
    r.on_event(daily_task_finished);
    r.on_event(quest_global_var_changed);
    r.on_event(daily_task_var_changed);
    r.on_event(main_coop_saved);
    r.on_event(main_coop_var_set);
    r.on_event(talk_finished);

    r.init_world(|world, _| {
        set_leaf_refresh(
            world,
            WatcherTriggerType::QuestGlobalVarEqual,
            quest_var_equal,
        );
        set_leaf_refresh(
            world,
            WatcherTriggerType::DailyTaskVarEqual,
            daily_var_equal,
        );
        set_leaf_refresh(world, WatcherTriggerType::FinishChapter, finish_chapter);
    });
}

pub(super) fn register_world(r: &mut Registrar) {
    r.on_event(monster_died);
    r.on_event(boss_killed_by_hate);
    r.on_event(entered_scene);
    r.on_event(avatar_died);
    r.on_event(challenge_finished);
    r.on_event(chest_opened);
    r.on_event(gadget_interacted);
    r.on_event(element_energy_item_used);
    r.on_event(vehicle_entered);
    r.on_event(vehicle_killed);
    r.on_event(vehicle_dash_ended);
    r.on_event(watcher_progress_added);
    r.on_event(player_action_marked);
    r.on_event(avatar_skill_started);
    r.on_event(creature_damaged);
    r.on_event(watched_reaction);
    r.on_event(avatar_fell_hurt);
    r.on_event(ability_state_changed);
    r.on_event(ability_state_passed);
    r.on_event(avatar_motion_changed);
    r.on_event(gathered);
    r.on_event(world_gathered);
    r.on_event(platform_started);
    r.on_event(interact_enabled);
    r.on_event(general_reward_taken);
    r.on_event(group_variable_set);
    r.on_event(gadget_died);
    r.on_event(climate_area_entered);
    r.on_event(point_jump_started);
    r.on_event(dungeon_settled);
    r.on_event(shield_source_num_updated);
    r.on_event(avatar_satiation_full);
    r.on_event(avatar_sat_down);
    r.on_event(env_animal_caught);
    r.on_event(avatar_switched);

    r.init_world(|world, _| {
        set_leaf_refresh(
            world,
            WatcherTriggerType::FullSatiationTeamAvatarNum,
            full_satiation_team,
        );
        let mut hooks = world.resource_mut::<VehicleExitHooks>();
        hooks.0.push(vehicle_exited);
        world.resource_mut::<StateTimerHooks>().timed = Some(is_non_animal_monster);
    });
}

#[cfg(feature = "feature-gcg")]
pub(super) fn register_gcg(r: &mut Registrar) {
    r.on_event(gcg_leveled_up);
}

#[cfg(feature = "world-play")]
pub(super) fn register_play(r: &mut Registrar) {
    r.init_world(|world, _| {
        let watchers = BattleWatchers {
            join: join_mp_play_watchers,
            exit: exit_mp_play_watchers,
        };
        world.insert_resource(watchers);
    });
    r.on_event(gallery_settled);
    r.on_event(gallery_scored);
    r.on_event(coin_collect_settled);
    r.on_event(scene_play_settled);
}

fn quest_state_changed(world: &mut World, event: &QuestStateChanged) {
    if event.state == QuestState::Finished {
        let input = WatcherEvent::QuestFinished {
            quest_id: event.quest_id,
        };
        feed_uid(world, event.uid, &input);
    }
}

fn parent_quest_state_changed(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state == ParentQuestState::Finished {
        let input = WatcherEvent::ParentQuestFinished {
            main_id: event.main_id,
        };
        feed_uid(world, event.uid, &input);
    }
}

fn chapter_state_changed(world: &mut World, event: &ChapterStateChanged) {
    if event.state == ChapterState::End {
        let kind = WatcherTriggerType::FinishChapter;
        recheck(world, event.uid, kind, finish_chapter);
    }
}

/// Recovered, assumed pending the maintainer: p0 a chapter, done once it ends, even before the add.
fn finish_chapter(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let chapter = ChapterId(config.param(0)?);
    let book = cx.world.get::<QuestBook>(cx.player)?;
    let ended = book.chapter(chapter)?.state == ChapterState::End;
    ended.then_some(Step::Set(1))
}

/// Official `KillMonsterEvent` reaches the killer alone.
fn monster_died(world: &mut World, event: &MonsterDied) {
    let Some(killer) = event.killer else {
        return;
    };
    let input = WatcherEvent::MonsterKilled {
        group_id: event.group_id,
        config_id: event.config_id,
    };
    feed_uid(world, killer, &input);
}

/// Official `Monster::onDie`: each hater's events, then the round death for the drop players.
fn boss_killed_by_hate(world: &mut World, event: &BossKilledByHate) {
    let data = &world.resource::<GameData>().0;
    let describe_id = data
        .monster()
        .creature_describe_id(event.monster_id)
        .unwrap_or(0);
    let per_hater = hater_events(event, describe_id);
    for &uid in &event.uids {
        for input in &per_hater {
            feed_uid(world, uid, input);
        }
        if let Some(input) = without_vehicle(world, event, uid) {
            feed_uid(world, uid, &input);
        }
    }

    // The haters stand in for official `getDropSurroundPlayers`, as world-gadget's drops do.
    let area_id = event.uids.first().and_then(|&uid| {
        let player = world.resource::<PlayerIndex>().get(uid)?;
        let scene_id = WorldFacts::of(world, player).scene_id;
        monster_area(world, scene_id, event.group_id, event.config_id)
    });
    let died = WatcherEvent::MonsterDied {
        monster_id: event.monster_id,
        mode: run_mode(world),
        area_id,
        describe_id,
    };
    for &uid in &event.uids {
        feed_uid(world, uid, &died);
    }
}

/// Official `triggerMpKillMonsterNum` comes only when more than one player fought the monster.
pub(crate) fn hater_events(event: &BossKilledByHate, describe_id: u32) -> Vec<WatcherEvent> {
    let monster_id = event.monster_id;
    let mut events = vec![WatcherEvent::BossKilledByHate { monster_id }];
    if event.uids.len() > 1 {
        events.push(WatcherEvent::MpMonsterKilled {
            describe_id,
            monster_id,
        });
    }
    events.push(WatcherEvent::WeeklyBossKilled(WeeklyBoss::World {
        group_id: event.group_id,
        config_id: event.config_id,
    }));
    events
}

/// Official `triggerKillMonstersWithoutVehicle`, a hater's last event when it rides nothing.
fn without_vehicle(world: &World, event: &BossKilledByHate, uid: Uid) -> Option<WatcherEvent> {
    if riding(world, uid).is_some() {
        return None;
    }

    Some(WatcherEvent::KilledWithoutVehicle {
        group_id: event.group_id,
        monster_id: event.monster_id,
    })
}

/// Official `PlayerMpComp::isInMpMode`.
fn run_mode(world: &World) -> RunMode {
    match world.resource::<WorldState>().mode {
        WorldMode::Multi => RunMode::Multi,
        WorldMode::Single => RunMode::Single,
    }
}

fn player_action_marked(world: &mut World, event: &PlayerActionMarked) {
    let input = WatcherEvent::GroupActionMarked {
        area_id: event.area_id,
        params: event.params,
    };
    feed_uid(world, event.uid, &input);
}

fn daily_task_finished(world: &mut World, event: &DailyTaskFinished) {
    feed_uid(world, event.uid, &WatcherEvent::DailyTaskFinished);
}

fn watcher_progress_added(world: &mut World, event: &WatcherProgressAdded) {
    let WatcherProgressAdded { uid, watcher_id } = *event;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        trace!("watcher {watcher_id} step for {uid}, who is not in this world, skipped");
        return;
    };

    add_raw(world, player, watcher_id, 1);
}

fn entered_scene(world: &mut World, event: &EnteredScene) {
    feed_uid(world, event.uid, &scene_entered(event.kind));
}

pub(crate) fn scene_entered(kind: SceneKind) -> WatcherEvent {
    let scene = if kind == SceneKind::Dungeon {
        SceneClass::Dungeon
    } else {
        SceneClass::Other
    };
    WatcherEvent::SceneEntered { scene }
}

/// Official `Avatar::onDie`: the killer monster's describe id, then the killing ability's name.
fn avatar_died(world: &mut World, event: &AvatarDied) {
    if let Some(input) = killed_by(world, event.killer) {
        feed_uid(world, event.uid, &input);
    }

    let Some(ability) = &event.ability else {
        return;
    };
    let input = WatcherEvent::KilledByAbility {
        ability: ability.name.clone(),
    };
    feed_uid(world, event.uid, &input);
}

/// Official `Avatar::onDie` reads the killer's top owner, so a gadget a monster owns counts too.
fn killed_by(world: &World, killer: Option<Entity>) -> Option<WatcherEvent> {
    let top = top_owner_or_self(world, killer?);
    let monster_id = world.get::<Monster>(top)?.monster_id;
    let data = &world.resource::<GameData>().0;
    let describe_id = data.monster().creature_describe_id(monster_id)?;
    Some(WatcherEvent::AvatarKilled { describe_id })
}

/// Official `findTopOwnerOrSelf` over gadget owners, the only ones kept; past ten hops, self.
fn top_owner_or_self(world: &World, entity: Entity) -> Entity {
    let owner = |of| world.get::<Gadget>(of).and_then(|gadget| gadget.owner);
    let mut top = entity;
    for _ in 0..OWNER_HOPS {
        let Some(next) = owner(top) else {
            return top;
        };
        top = next;
    }

    if owner(top).is_none() { top } else { entity }
}

/// Official `onGalleryTimer` tells the gallery's players standing in its scene, no one else.
#[cfg(feature = "world-play")]
fn gallery_settled(world: &mut World, event: &GallerySettled) {
    let Some(input) = gallery_time_up(event.result.reason, event.gallery_id) else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let in_scene = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene == event.scene);

    if in_scene {
        feed(world, player, &input);
    }
}

/// Official `onBattleStop`: the settle event to every player, then on a win its result event.
#[cfg(feature = "world-play")]
fn scene_play_settled(world: &mut World, event: &ScenePlayBattleSettled) {
    let battle_world_level = world
        .resource::<PlayerIndex>()
        .get(event.owner)
        .and_then(|owner| world.get::<WorldLevel>(owner))
        .map_or(0, |level| level.0);

    for player in &event.players {
        let settled = WatcherEvent::ScenePlayBattleSettled {
            play_id: event.play_id,
            play_type: event.play_type,
            is_win: event.is_win,
            values: player.values.clone(),
        };
        feed_uid(world, player.uid, &settled);
    }
    if !event.is_win {
        return;
    }

    for player in &event.players {
        let result = WatcherEvent::ScenePlayBattleSettleResult {
            is_win: true,
            score: event.score,
            battle_world_level,
            finished_watchers: finished_mp_play_watchers(world, player.uid, event.play_id),
        };
        feed_uid(world, player.uid, &result);
    }
}

/// Official `onPlayerJoin`: each of the play's watchers is dropped if held, then added afresh.
#[cfg(feature = "world-play")]
fn join_mp_play_watchers(world: &mut World, uid: Uid, play_id: u32) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();

    for row in data.dungeon().mp_play_watchers_of(play_id) {
        let id = WatcherId::new(WatcherKind::MpPlay, row.id);
        let config = WatcherConfig::new(&row.trigger_config, row.progress);
        remove(world, player, id);
        delete(world, player, id);
        add(world, player, id, &config);
    }
}

/// Official `onPlayerExit`: `delWatcher`, with no change notify.
#[cfg(feature = "world-play")]
fn exit_mp_play_watchers(world: &mut World, uid: Uid, play_id: u32) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();

    for row in data.dungeon().mp_play_watchers_of(play_id) {
        delete(world, player, WatcherId::new(WatcherKind::MpPlay, row.id));
    }
}

/// Official `fireSettleResultEvent`'s `finished_watcher_set`.
#[cfg(feature = "world-play")]
pub(super) fn finished_mp_play_watchers(world: &World, uid: Uid, play_id: u32) -> BTreeSet<u32> {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return BTreeSet::new();
    };
    let data = &world.resource::<GameData>().0;
    let rows = data.dungeon().mp_play_watchers_of(play_id);

    let finished = rows.into_iter().filter(|row| {
        let id = WatcherId::new(WatcherKind::MpPlay, row.id);
        progress(world, player, id).is_some_and(|held| held.status == WatcherStatus::Finished)
    });

    finished.map(|row| row.id).collect()
}

/// What a balloon or fall reach score watcher reads: the gallery and the owner's own score.
#[cfg(feature = "world-play")]
#[derive(Debug, PartialEq, Eq)]
struct GalleryScore {
    gallery_id: u32,
    score: u32,
}

/// Official raises the balloon and fall settle events on the gallery's owner alone.
#[cfg(feature = "world-play")]
fn gallery_scored(world: &mut World, event: &GallerySettled) {
    if let Some((kind, reached)) = reached_score(event)
        && let Some(owner) = world.resource::<PlayerIndex>().get(event.uid)
    {
        report_with(world, owner, kind, &reached, reach_score_step);
    }

    #[cfg(feature = "feature-activity")]
    fleur_fair_settled(world, event);
}

/// Official's fleur fair hears the same owner-only settle events, co-op runs included.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
fn fleur_fair_settled(world: &mut World, event: &GallerySettled) {
    use open_shen_feature_activity::fleur_fair::minigame_settled;

    let Some(settle) = fleur_fair_settle(event) else {
        return;
    };
    let Some(owner) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    minigame_settled(world, owner, &settle);
}

/// The owner's balloon or fall settle as the fleur fair reads it; `None` for any other.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
fn fleur_fair_settle(
    event: &GallerySettled,
) -> Option<open_shen_feature_activity::fleur_fair::MinigameSettle> {
    use open_shen_feature_activity::fleur_fair::{MinigameSettle, ScoredMinigame};

    let (minigame, settle) = match &event.result.detail {
        SettleDetail::Balloon(settle) => (ScoredMinigame::Balloon, settle),
        SettleDetail::Fall(settle) => (ScoredMinigame::Fall, settle),
        _ => return None,
    };
    if event.uid != settle.owner {
        return None;
    }

    Some(MinigameSettle {
        minigame,
        gallery_id: event.gallery_id.0,
        single: settle.single,
        scores: settle.scores.clone(),
    })
}

/// The owner's report of a single player balloon or fall gallery; `None` for any other.
#[cfg(feature = "world-play")]
fn reached_score(event: &GallerySettled) -> Option<(WatcherTriggerType, GalleryScore)> {
    let (kind, settle) = match &event.result.detail {
        SettleDetail::Balloon(settle) => (WatcherTriggerType::GalleryBalloonReachScore, settle),
        SettleDetail::Fall(settle) => (WatcherTriggerType::GalleryFallReachScore, settle),
        _ => return None,
    };
    if event.uid != settle.owner || !settle.single {
        return None;
    }

    let reached = GalleryScore {
        gallery_id: event.gallery_id.0,
        score: *settle.scores.get(&settle.owner)?,
    };

    Some((kind, reached))
}

/// Official `GalleryBalloonReachScoreWatcher` and `GalleryFallReachScoreWatcher`: p0, p1 least.
#[cfg(feature = "world-play")]
fn reach_score_step(config: &WatcherConfig, reached: &GalleryScore) -> Option<Step> {
    let gallery = config.param(0) == Some(reached.gallery_id);
    let enough = reached.score >= config.param(1).unwrap_or(0);
    (gallery && enough).then_some(Step::Add(1))
}

/// Official `CoinCollectGalleryFinishEvent`, to each gallery player standing in its scene.
#[cfg(feature = "world-play")]
fn coin_collect_settled(world: &mut World, event: &GallerySettled) {
    let SettleDetail::CoinCollect(result) = event.result.detail else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let in_scene = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene == event.scene);

    if in_scene {
        let kind = WatcherTriggerType::CoinCollectResultReach;
        report_with(world, player, kind, &result, coin_collect_step);
    }
}

/// Official `CoinCollectResultReachWatcher`: p0 the level, p1 the most ms, p2 the least coins.
#[cfg(feature = "world-play")]
fn coin_collect_step(config: &WatcherConfig, result: &CoinCollectResult) -> Option<Step> {
    let level = config.param(0) == Some(result.level_id);
    let coins = result.coin_num >= config.param(2).unwrap_or(0);
    let time = result.time_ms <= config.param(1).unwrap_or(0);
    (level && coins && time).then_some(Step::Add(1))
}

/// Official `GalleryTimeUpEvent` comes from the timer alone, not from any other stop.
#[cfg(feature = "world-play")]
fn gallery_time_up(reason: StopReason, gallery_id: GalleryId) -> Option<WatcherEvent> {
    let input = WatcherEvent::GalleryTimeUp {
        gallery_id: gallery_id.0,
    };
    (reason == StopReason::TimeUp).then_some(input)
}

/// Official `triggerMpAreaGatherTimes`, for a gather in someone else's world or scene.
fn gathered(world: &mut World, event: &Gathered) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    if !in_other_world_or_scene(world, player, event.uid) {
        return;
    }

    let input = WatcherEvent::MpAreaGathered {
        area_id: event.area_id,
    };
    feed(world, player, &input);
}

/// Official `WorldGatherEvent` reaches the scene's own player.
fn world_gathered(world: &mut World, event: &Gathered) {
    let input = WatcherEvent::WorldGathered {
        group_id: event.group_id,
        point_type: event.point_type,
    };
    let owner = world.resource::<WorldOwner>().uid;
    feed_uid(world, owner, &input);
}

/// Official `PlatformStartMoveEvent` reaches the scene's own player.
fn platform_started(world: &mut World, event: &PlatformStarted) {
    let input = WatcherEvent::PlatformStarted {
        gadget_id: event.gadget_id,
    };
    let owner = world.resource::<WorldOwner>().uid;
    feed_uid(world, owner, &input);
}

/// Official `GadgetInteractableEvent` reaches the scene's own player.
fn interact_enabled(world: &mut World, event: &InteractEnabled) {
    let input = WatcherEvent::GadgetInteractable {
        gadget_id: event.gadget_id,
    };
    let owner = world.resource::<WorldOwner>().uid;
    feed_uid(world, owner, &input);
}

/// Official `TakeGeneralRewardEvent` reaches the taker.
fn general_reward_taken(world: &mut World, event: &GeneralRewardTaken) {
    let input = WatcherEvent::GeneralRewardTaken {
        gadget_id: event.gadget_id,
    };
    feed_uid(world, event.uid, &input);
}

/// Official `GroupVariableSetValueToEvent` reaches the group's owner player.
fn group_variable_set(world: &mut World, event: &GroupVariableSet) {
    let input = WatcherEvent::GroupVariableSet {
        group_id: event.group_id,
        name: event.name.clone(),
        value: event.value,
    };
    let owner = world.resource::<WorldOwner>().uid;
    feed_uid(world, owner, &input);
}

/// Official `Gadget::onDie` tells every player in the scene which ability killed the gadget.
fn gadget_died(world: &mut World, event: &GadgetDied) {
    let Some(ability) = &event.ability else {
        return;
    };
    let input = WatcherEvent::GadgetKilledByAbility {
        ability: ability.clone(),
        gadget_id: event.gadget_id,
        group_id: event.group_id,
    };
    for uid in open_shen_world_scene::scene::players_in_scene(world, event.scene) {
        feed_uid(world, uid, &input);
    }
}

fn climate_area_entered(world: &mut World, event: &ClimateAreaEntered) {
    let input = WatcherEvent::ClimateAreaEntered {
        climate_type: event.climate_type,
    };
    feed_uid(world, event.uid, &input);
}

fn point_jump_started(world: &mut World, event: &PointJumpStarted) {
    let input = WatcherEvent::PointJumped {
        scene_id: event.scene_id,
        point_id: event.point_id,
    };
    feed_uid(world, event.uid, &input);
}

fn env_animal_caught(world: &mut World, event: &EnvAnimalCaught) {
    let input = WatcherEvent::EnvAnimalCaught {
        animal_id: event.animal_id,
    };
    feed_uid(world, event.uid, &input);
}

fn avatar_sat_down(world: &mut World, event: &AvatarSatDown) {
    let kind = WatcherTriggerType::SitDownInPoint;
    report_with_cx(world, event.player, kind, event, sit_down_in_point);
}

/// Official `SitDownInPointWatcher`: p0 the scene, p1 the dummy point its parser reads as a spot.
fn sit_down_in_point(cx: &Cx, config: &WatcherConfig, sat: &AvatarSatDown) -> Option<Step> {
    let scene_id = SceneId(config.param(0)?);
    if scene_id != sat.scene_id {
        return None;
    }
    let point = dummy_point(cx.world, scene_id, config.params[1].trim())?;
    (point.pos.distance(sat.pos) < SIT_DOWN_RADIUS_M).then_some(Step::Add(1))
}

fn talk_finished(world: &mut World, event: &TalkFinished) {
    feed_uid(world, event.uid, &WatcherEvent::TalkCompleted);
}

/// Official `isInOtherWorldOrScene`: the scene's owner (a dungeon's creator) or the world's.
fn in_other_world_or_scene(world: &World, player: Entity, uid: Uid) -> bool {
    let scene = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene);
    let dungeon = scene.and_then(|scene| world.get::<DungeonScene>(scene));
    let other_scene = dungeon.is_some_and(|dungeon| dungeon.creator != uid);

    other_scene || world.resource::<WorldOwner>().uid != uid
}

/// A won dungeon, as `FINISH_DUNGEON_AND_CHALLENGE_REMAIN_TIME_GREATER_THAN` reads it.
#[derive(Debug)]
struct WonDungeon {
    dungeon_id: DungeonId,
    left_times: ChallengeLeftTimes,
}

/// Official `FinishDungeonEvent` of a win, to each player the dungeon settles.
fn dungeon_settled(world: &mut World, event: &DungeonSettled) {
    if event.result.outcome != DungeonOutcome::Success {
        return;
    }
    let Some(instance) = world.get::<DungeonScene>(event.scene) else {
        return;
    };
    let won = WonDungeon {
        dungeon_id: event.dungeon_id,
        left_times: instance.challenge_left_times.clone(),
    };

    let kind = WatcherTriggerType::FinishDungeonAndChallengeRemainTimeGreaterThan;
    for settle in &event.players {
        if let Some(player) = world.resource::<PlayerIndex>().get(settle.uid) {
            report_with(world, player, kind, &won, remain_time_step);
        }
    }
}

/// Official `FinishDungeonAndChallengeRemainTimeGreaterWatcher`: dungeon, challenge index, seconds.
fn remain_time_step(config: &WatcherConfig, won: &WonDungeon) -> Option<Step> {
    if config.param(0) != Some(won.dungeon_id.0) {
        return None;
    }
    let left = won.left_times.least(config.param(1)?).unwrap_or(0);

    (config.param(2)? <= left).then_some(Step::Add(1))
}

/// Official `ChallengeFinishEvent` and `DungeonChallengeSuccessEvent` reach the group's owner.
fn challenge_finished(world: &mut World, event: &ChallengeFinished) {
    let dungeon_id = scene_entity(world, event.scene_id)
        .and_then(|scene| world.get::<DungeonScene>(scene))
        .map(|dungeon| dungeon.def.id);
    let Some(input) = challenge_success(event, dungeon_id) else {
        return;
    };
    let owner = world.resource::<WorldOwner>().uid;
    feed_uid(world, owner, &input);

    // After the feed: official runs the level's `FINISH_CHALLENGE` (601) before this 945 kind.
    #[cfg(feature = "feature-activity")]
    arena_level_won(world, owner, event);
}

/// Official `onChallengeFinishEvent`'s win and `FinishAllArenaChallengeWatcherInScheduleWatcher`.
#[cfg(feature = "feature-activity")]
fn arena_level_won(world: &mut World, owner: Uid, event: &ChallengeFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };
    let key = ArenaChallengeKey {
        scene_id: event.scene_id,
        group_id: event.group_id,
        index: event.index.0,
    };
    level_won(world, player, key);
    report_level_won(world, player, key);
}

pub(crate) fn challenge_success(
    event: &ChallengeFinished,
    dungeon_id: Option<DungeonId>,
) -> Option<WatcherEvent> {
    if event.result != ChallengeResult::Success {
        return None;
    }
    let success = ChallengeSuccess {
        dungeon_id,
        scene_id: event.scene_id,
        group_id: event.group_id,
        challenge_id: event.challenge_id.0,
        index: event.index.0,
        duration_s: event.time_cost_s,
        left_time_s: event.left_time_s,
    };
    Some(WatcherEvent::ChallengeSucceeded(success))
}

/// Official `ChestOpenEvent` reaches the scene's own player with the chest's script area.
fn chest_opened(world: &mut World, event: &ChestOpened) {
    let Some(opener) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let scene_id = WorldFacts::of(world, opener).scene_id;
    let input = WatcherEvent::ChestOpened {
        scene_id,
        gadget_id: event.gadget_id,
        area_id: gadget_area(world, scene_id, event.group_id, event.config_id).unwrap_or(0),
        group_area_id: group_area(world, scene_id, event.group_id).unwrap_or(0),
    };
    let owner = world.resource::<WorldOwner>().uid;
    feed_uid(world, owner, &input);
}

/// Official `GadgetInteractComp::interact`, for a gadget its script gives an interact row.
fn gadget_interacted(world: &mut World, event: &GadgetInteracted) {
    let Some(interact_id) = event.interact_id else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let scene_id = WorldFacts::of(world, player).scene_id;
    let input = WatcherEvent::GadgetInteractConsumed {
        gadget_id: event.gadget_id,
        area_id: gadget_area(world, scene_id, event.group_id, event.config_id).unwrap_or(0),
        interact_id,
    };
    feed(world, player, &input);
}

fn element_energy_item_used(world: &mut World, event: &ElementEnergyItemUsed) {
    feed(world, event.player, &WatcherEvent::ElementEnergyItemUsed);
}

/// Official `Gadget::getAreaId`: its group script entry's area, none outside a group.
fn gadget_area(
    world: &World,
    scene_id: SceneId,
    group_id: GroupId,
    config_id: ConfigId,
) -> Option<u32> {
    let scene = scene_entity(world, scene_id)?;
    let group = world.get::<Group>(find_group(world, scene, group_id)?)?;
    let mut gadgets = group.script.gadgets.iter();
    gadgets
        .find(|gadget| gadget.config_id == config_id)?
        .area_id
}

/// Official `Group::getAreaId`: the block's area for the group, none outside a group.
fn group_area(world: &World, scene_id: SceneId, group_id: GroupId) -> Option<u32> {
    let scene = scene_entity(world, scene_id)?;
    let group = world.get::<Group>(find_group(world, scene, group_id)?)?;
    group.entry.area
}

/// The monster's script entry area, 0 when unset; `None` without the entry, which official skips.
fn monster_area(
    world: &World,
    scene_id: SceneId,
    group_id: GroupId,
    config_id: ConfigId,
) -> Option<u32> {
    let scene = scene_entity(world, scene_id)?;
    let group = world.get::<Group>(find_group(world, scene, group_id)?)?;
    let mut monsters = group.script.monsters.iter();
    let entry = monsters.find(|monster| monster.config_id == config_id)?;
    Some(entry.area_id.unwrap_or(0))
}

/// A vehicle type whose 7.2 code is unrecovered moves no watcher.
fn vehicle_entered(world: &mut World, event: &VehicleEntered) {
    let Some(vehicle_type) = event.vehicle_type.code() else {
        return;
    };
    feed_uid(
        world,
        event.uid,
        &WatcherEvent::VehicleEntered { vehicle_type },
    );

    let Some(owner) = swapped_with(world, event.uid) else {
        return;
    };
    let friends = WatcherEvent::VehicleFriends { vehicle_type };
    feed_uid(world, event.uid, &friends);
    feed_uid(world, owner, &friends);
}

/// Official `triggerVehicleFriends`: the owner of `rider`'s vehicle rides one `rider` owns.
fn swapped_with(world: &World, rider: Uid) -> Option<Uid> {
    let (boarded, _) = riding(world, rider)?;
    let owner = world
        .get::<Vehicle>(boarded)?
        .owner
        .filter(|owner| *owner != rider)?;
    let (owner_rides, _) = riding(world, owner)?;
    let swapped = world.get::<Vehicle>(owner_rides)?.owner == Some(rider);

    swapped.then_some(owner)
}

/// World-gadget's exit hook, run inline so a rider leaving the world steps before its save.
fn vehicle_exited(world: &mut World, event: &VehicleExited) {
    let Some(vehicle_type) = event.vehicle_type.code() else {
        return;
    };
    let input = WatcherEvent::VehicleExited {
        vehicle_type,
        seated_s: event.seated_s,
    };
    feed_uid(world, event.uid, &input);
}

fn vehicle_killed(world: &mut World, event: &VehicleKilled) {
    let Some(vehicle_type) = event.vehicle_type.code() else {
        return;
    };
    let input = WatcherEvent::VehicleKilled {
        vehicle_type,
        by_monster: event.attacker == Some(EntityCategory::Monster),
    };
    feed_uid(world, event.owner, &input);
}

/// The 7.2 client's skiff dash, which only the vehicle's own move carries.
fn vehicle_dash_ended(world: &mut World, event: &VehicleDashEnded) {
    let Some(vehicle_type) = event.vehicle_type.code() else {
        return;
    };
    let input = WatcherEvent::VehicleDashed {
        vehicle_type,
        dash_s: event.dash_s,
    };
    feed_uid(world, event.uid, &input);
}

fn quest_global_var_changed(world: &mut World, event: &QuestGlobalVarChanged) {
    let kind = WatcherTriggerType::QuestGlobalVarEqual;
    recheck(world, event.uid, kind, quest_var_equal);
}

fn daily_task_var_changed(world: &mut World, event: &DailyTaskVarChanged) {
    recheck(
        world,
        event.uid,
        WatcherTriggerType::DailyTaskVarEqual,
        daily_var_equal,
    );
}

/// Official `triggerSaveMainCoop`: the `_AND` kind sees each save point, the `_OR` kind the list.
fn main_coop_saved(world: &mut World, event: &MainCoopSaved) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let and = WatcherTriggerType::MainCoopSavePointAnd;
    for &point in &event.save_points {
        let seen = (event.coop_id, point);
        report_with_cx(world, player, and, &seen, save_point_and);
    }

    let or = WatcherTriggerType::MainCoopSavePointOr;
    report_with(world, player, or, event, save_point_or);
}

fn main_coop_var_set(world: &mut World, event: &MainCoopVarSet) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let kind = WatcherTriggerType::MainCoopVarEqual;
    report_with(world, player, kind, event, coop_var_equal);
}

/// Official `MainCoopSavePointAndWatcher`: p0 the coop, p1 the save points, each marked once seen;
/// the one that completes the set adds 1.
fn save_point_and(cx: &Cx, config: &WatcherConfig, &(coop, point): &(u32, u32)) -> Option<Step> {
    let listed = id_set(config, 1);
    if config.param(0)? != coop || !listed.contains(&point) {
        return None;
    }
    let all_seen = listed
        .iter()
        .all(|&id| id == point || cx.vars.contains_key(&id));

    Some(Step::Mark {
        key: point,
        then: all_seen.then_some(cx.cur + 1),
    })
}

/// Official `MainCoopSavePointOrWatcher`: any save point p1 lists among the coop's adds 1.
fn save_point_or(config: &WatcherConfig, event: &MainCoopSaved) -> Option<Step> {
    if config.param(0)? != event.coop_id {
        return None;
    }
    let listed = id_set(config, 1);
    let hit = listed.iter().any(|id| event.save_points.contains(id));
    hit.then_some(Step::Add(1))
}

/// Official `MainCoopVarEqualWatcher`: p0 the coop, p1 the key, p2 the value.
fn coop_var_equal(config: &WatcherConfig, event: &MainCoopVarSet) -> Option<Step> {
    let matches = config.param(0)? == event.coop_id
        && config.param(1)? == event.key
        && signed_param(config, 2)? == event.value;
    matches.then_some(Step::Add(1))
}

/// Official's step for both var kinds is the refresh itself.
fn recheck(world: &mut World, uid: Uid, kind: WatcherTriggerType, refresh: RefreshFn) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    report_with_cx(world, player, kind, &refresh, |cx, config, refresh| {
        refresh(cx, config)
    });
}

/// Official `QuestGlobalVarEqualWatcher`: p0 the var, p1 the value.
fn quest_var_equal(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let key = config.param(0)?;
    let value = signed_param(config, 1)?;
    let equal = quest_global_var(cx.world, cx.player, key) == value;
    equal.then_some(Step::Set(1))
}

/// Official `DailyTaskVarEqualWatcher`: p0 the task, p1 the var index, p2 the value.
fn daily_var_equal(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let task = config.param(0)?;
    let index = config.param(1)?;
    let value = signed_param(config, 2)?;
    let equal = daily::var(cx.world, cx.player, task, index) == value;
    equal.then_some(Step::Set(1))
}

fn signed_param(config: &WatcherConfig, slot: usize) -> Option<i32> {
    config.params.get(slot)?.trim().parse().ok()
}

/// Official `SkillComp::onSkillStart` tells the owner, energy when it is the depot's burst.
fn avatar_skill_started(world: &mut World, event: &AvatarSkillStarted) {
    let Some((player, _)) = owner_of(world, event.avatar) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let depots = world.get::<AvatarDepots>(event.avatar);
    let is_energy = energy_skill(data.avatar(), depots) == Some(event.skill_id);
    stats::skill_used(world, player, is_energy);
}

/// Official `Avatar::getEnergySkill`: the current depot's `energySkill`.
fn energy_skill(tables: &AvatarTables, depots: Option<&AvatarDepots>) -> Option<SkillId> {
    let depot = tables.skill_depots.get(depots?.current)?;
    Some(depot.energy_skill)
}

/// Official `Avatar::doHurt` marks the owner hurt, `Creature::doHurt` raises the critical record.
fn creature_damaged(world: &mut World, event: &CreatureDamaged) {
    if event.amount <= 0.0 {
        return;
    }
    if let Some(player) = avatar_owner(world, event.target) {
        stats::mark(world, player, Activity::Hurt);
        if let Some(ability) = &event.ability {
            stats::hurt_by_ability(world, player, &ability.name);
        }
    }

    if event.critical && is_non_animal_monster(world, event.target) {
        let Some(uid) = event.attacker_uid else {
            return;
        };
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            return;
        };

        stats::raise_critical_damage(world, player, event.amount);
    }
}

/// Official `Creature::doHurt`'s critical record skips non-monsters and animals.
fn is_non_animal_monster(world: &World, entity: Entity) -> bool {
    let Some(monster) = world.get::<Monster>(entity) else {
        return false;
    };

    let data = &world.resource::<GameData>().0;
    let Some(row) = data.monster().monsters.get(monster.monster_id) else {
        return false;
    };

    !stats::is_animal(&data.ability().feature_tags, row.feature_tag_group_id)
}

/// Official `triggerElementReaction`, after `tryTriggerElementReactionByHurt`'s target check.
fn watched_reaction(world: &mut World, event: &WatchedReaction) {
    if event.site == ReactionSite::Hit && !is_reaction_target(world, event.target) {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let (reaction, drop_hp) = (event.reaction.0, event.drop_hp);
    stats::element_reaction(world, player, reaction, event.target, drop_hp, event.is_die);
}

/// Official `tryTriggerElementReactionByHurt` also skips `MONSTER_ENV_ANIMAL` monsters.
fn is_reaction_target(world: &World, entity: Entity) -> bool {
    let env_animal = world
        .get::<Monster>(entity)
        .is_some_and(|monster| monster.kind == MonsterKind::EnvAnimal);
    !env_animal && is_non_animal_monster(world, entity)
}

fn avatar_fell_hurt(world: &mut World, event: &AvatarFellHurt) {
    stats::mark(world, event.player, Activity::Hurt);
}

/// Official `addAbilityState` on an avatar, when it gains its first holder.
fn ability_state_changed(world: &mut World, event: &AbilityStateChanged) {
    if event.change != StateChange::Added {
        return;
    }
    if let Some(player) = avatar_owner(world, event.entity) {
        stats::mark_ability_state(world, player, event.state);
    }
}

/// Official `removeAbilityState`'s watcher call, for the player who started the state.
fn ability_state_passed(world: &mut World, event: &AbilityStatePassed) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        stats::ability_state_passed(world, player, event.state, event.pass_time_ms);
    }
}

fn shield_source_num_updated(world: &mut World, event: &ShieldSourceNumUpdated) {
    let input = WatcherEvent::ShieldSourceNumUpdated {
        source_num: event.source_num,
    };
    feed_uid(world, event.uid, &input);
}

fn avatar_switched(world: &mut World, event: &AvatarSwitched) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        on_current_avatar_changed(world, player, event.from, event.to);
    }
}

#[cfg(feature = "feature-gcg")]
fn gcg_leveled_up(world: &mut World, event: &GcgLeveledUp) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        on_gcg_level_up(world, player, event.before, event.after);
    }
}

/// Official `FullSatiationTeamAvatarNumWatcher`'s step is its refresh.
fn avatar_satiation_full(world: &mut World, event: &AvatarSatiationFull) {
    let kind = WatcherTriggerType::FullSatiationTeamAvatarNum;
    report_with_cx(world, event.player, kind, &(), |cx, config, _| {
        full_satiation_team(cx, config)
    });
}

/// Official `getFullSatiationTeamAvatarNum`: the player's own scene team avatars that are full.
fn full_satiation_team(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    let field = cx.world.get_resource::<FieldAvatars>();
    let mut full = 0;
    for &avatar in field.iter().flat_map(|field| field.0.iter()) {
        let own = owner_of(cx.world, avatar).is_some_and(|(owner, _)| owner == cx.player);
        if own && satiation_full(cx.world, avatar) {
            full += 1;
        }
    }

    Some(Step::Set(full))
}

fn avatar_motion_changed(world: &mut World, event: &AvatarMotionChanged) {
    vehicle_dashed(world, event);

    let pos = world
        .get::<Transform>(event.avatar)
        .map(|transform| transform.pos)
        .unwrap_or_default();
    let now_ms = world
        .get::<PausableClock>(event.player)
        .map_or(0, PausableClock::now_ms);
    let step = MotionStep {
        sent: event.sent,
        from: event.from,
        to: event.to,
        in_dash: event.in_dash,
        pos,
        now_ms,
        in_transfer: is_entering(world, event.player),
    };
    stats::motion_changed(world, event.player, event.avatar, step);
}

/// Ahead of the collectors, as official runs it before `tryTriggerFlyAndDashWatcher`.
fn vehicle_dashed(world: &mut World, event: &AvatarMotionChanged) {
    let Some(dash_s) = dash_seconds(event) else {
        return;
    };
    let Some(uid) = world.get::<PlayerUid>(event.player).map(|uid| uid.0) else {
        return;
    };
    let Some(vehicle_type) = rider_vehicle_type(world, uid).and_then(|kind| kind.code()) else {
        return;
    };
    let input = WatcherEvent::VehicleDashed {
        vehicle_type,
        dash_s,
    };
    feed(world, event.player, &input);
}

/// Official `setMotionState`: the whole seconds of a skiff dash the kept state just left.
fn dash_seconds(event: &AvatarMotionChanged) -> Option<u32> {
    let held = event
        .held
        .filter(|_| event.from == MotionState::SKIFF_DASH)?;
    Some(u32::try_from(held.as_secs()).unwrap_or(u32::MAX))
}

fn avatar_owner(world: &World, entity: Entity) -> Option<Entity> {
    world.get::<Avatar>(entity)?;
    owner_of(world, entity).map(|(player, _)| player)
}

pub(super) fn feed_uid(world: &mut World, uid: Uid, input: &WatcherEvent) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        trace!("watcher route for {uid}, who is not in this world, skipped");
        return;
    };
    feed(world, player, input);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_proto::game::{GadgetBornType, MonsterBornType};
    use open_shen_resources::{
        AbilityTables, AvatarSkillDepotRow, FeatureTagGroupRow, FeatureTagGroups,
        MonsterDescribeRow, MonsterRow, MonsterTables, ResourcePack, Table,
    };
    use open_shen_types::{
        ConfigId, GadgetId, GroupId, ItemLimitType, MonsterId, SceneId, SkillDepotId, Vec3,
    };
    use open_shen_world_gadget::vehicle::Rider;
    use open_shen_world_gadget::{Gadget, GadgetType};
    use open_shen_world_group::challenge::{ChallengeId, ChallengeIndex};

    use super::*;

    const HILICHURL: MonsterId = MonsterId(21010101);

    #[cfg(feature = "world-play")]
    #[test]
    fn a_joiner_takes_the_play_s_watchers_afresh_and_its_finished_ones_are_read() {
        use open_shen_ecs::signal::SignalQueue;
        use open_shen_player_watcher::{finish, progress};
        use open_shen_resources::{DungeonTables, MpPlayWatcherRow};

        const UID: Uid = Uid(1);
        let row = |id, progress, is_disuse| MpPlayWatcherRow {
            id,
            mp_play_id: 3,
            progress,
            is_disuse,
            ..MpPlayWatcherRow::default()
        };
        let rows = vec![
            row(3010101, 1, false),
            row(3010102, 5, false),
            row(3010103, 1, true),
        ];
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_dungeon(DungeonTables {
            mp_play_watchers: Table::from_rows("watchers", rows).unwrap(),
            ..DungeonTables::default()
        });
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        world.init_resource::<PlayerIndex>();
        world.init_resource::<SignalQueue>();
        let player = world.spawn(PlayerUid(UID)).id();
        let watcher = |id| WatcherId::new(WatcherKind::MpPlay, id);
        let cur = |world: &World, id| progress(world, player, watcher(id)).map(|held| held.cur);

        join_mp_play_watchers(&mut world, UID, 3);
        finish(&mut world, player, watcher(3010101));
        let finished = finished_mp_play_watchers(&world, UID, 3);
        let disused = cur(&world, 3010103);
        join_mp_play_watchers(&mut world, UID, 3);
        let rejoined = (cur(&world, 3010101), cur(&world, 3010102));
        exit_mp_play_watchers(&mut world, UID, 3);

        assert_eq!(finished, BTreeSet::from([3010101]));
        assert_eq!(disused, None);
        assert_eq!(rejoined, (Some(0), Some(0)));
        assert_eq!((cur(&world, 3010101), cur(&world, 3010102)), (None, None));
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn a_gm_win_outside_lua_settles_the_statistic_watcher_before_reading_the_finished_ones() {
        use open_shen_ecs::persist::WorldRole;
        use open_shen_ecs::prelude::*;
        use open_shen_resources::{
            DungeonTables, MpPlayGroupRow, MpPlayWatcherRow, TriggerConfig, TypeName,
        };
        use open_shen_types::{EntityId, Guid, UnixMillis};
        use open_shen_world_play::scene_play::{self, BattleEnd, BattleKind, ScenePlayRef};
        use open_shen_world_scene::scene::SceneRoot;
        use open_shen_world_scene::team::{CurrentAvatar, OnField};

        use crate::runtime::testing::fixture_pack;

        const UID: Uid = Uid(1);
        const PLAY: u32 = 3;
        const STATISTIC: u32 = 3010104;
        const RECORD: u32 = 9;
        let center = Vec3::new(10.0, 0.0, 10.0);
        let trigger = |trigger, [p0, p1, p2]: [&str; 3]| TriggerConfig {
            trigger: TypeName::Known(trigger),
            params: [p0, p1, p2, "", ""].map(Box::from),
        };
        let statistic = MpPlayWatcherRow {
            id: STATISTIC,
            mp_play_id: PLAY,
            trigger_config: trigger(
                WatcherTriggerType::MpPlayGroupStatistic,
                ["kills", "3", "4"],
            ),
            progress: 1,
            ..MpPlayWatcherRow::default()
        };
        let entry = MpPlayGroupRow {
            entry_id: PLAY,
            play_id: PLAY,
            center_pos_list: vec![center.x, center.y, center.z],
            center_radius: 50,
            prepare_secs: 20,
            ..MpPlayGroupRow::default()
        };
        let mut pack = fixture_pack();
        pack.set_dungeon(DungeonTables {
            mp_play_groups: Table::from_rows("groups", vec![entry]).unwrap(),
            mp_play_watchers: Table::from_rows("watchers", vec![statistic]).unwrap(),
            ..DungeonTables::default()
        });

        let mut registrar = Registrar::new();
        registrar.add(open_shen_player_watcher::PLUGIN);
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack),
            now: UnixMillis(1_794_970_800_000),
        };
        let parts = registry.new_world(&init, &|_| {});
        let (mut world, mut react) = (parts.world, parts.react);
        let player = registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .unwrap();

        let root = SceneRoot {
            id: SceneId(3),
            kind: SceneKind::BigWorld,
            owner: UID,
        };
        let scene = world.spawn(root).id();
        let presence = ScenePresence {
            scene,
            scene_id: root.id,
            kind: root.kind,
        };
        world.entity_mut(player).insert(presence);
        let avatar = spawn_object(&mut world, player, Guid::new(UID, 1)).unwrap();
        let field = OnField {
            slot: 0,
            weapon_id: EntityId::from_raw(0),
        };
        let stand = Transform {
            pos: center,
            ..Transform::default()
        };
        world
            .entity_mut(avatar)
            .insert((field, CurrentAvatar, stand));
        let reach = ["3", &STATISTIC.to_string(), ""];
        let record = WatcherConfig::new(&trigger(WatcherTriggerType::ReachMpPlayRecord, reach), 1);
        add(
            &mut world,
            player,
            WatcherId::new(WatcherKind::MpPlay, RECORD),
            &record,
        );

        let play = ScenePlayRef {
            play_id: PLAY,
            play_type: 3,
            entry_id: PLAY,
        };
        scene_play::enable(&mut world, scene, play, BattleKind::Direct).unwrap();
        scene_play::set_uid_value(&mut world, scene, PLAY, UID, "kills", 3).unwrap();
        scene_play::stop(&mut world, scene, PLAY, BattleEnd::Win).unwrap();
        settle(
            &mut world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );

        let held = |id| progress(&world, player, WatcherId::new(WatcherKind::MpPlay, id));
        assert_eq!(held(RECORD).map(|held| held.cur), Some(1));
        assert_eq!(held(STATISTIC), None);
    }

    fn world_with_hilichurl() -> (World, Entity) {
        let mut pack = ResourcePack::for_tests("7.2.0");
        let describe = MonsterDescribeRow {
            id: 10101,
            ..MonsterDescribeRow::default()
        };
        pack.set_monster(MonsterTables {
            describes: Table::from_rows("describes", vec![describe]).unwrap(),
            ..MonsterTables::default()
        });
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        let monster = world
            .spawn(Monster {
                monster_id: HILICHURL,
                kind: MonsterKind::Ordinary,
                born: MonsterBornType::default(),
                level: 1,
                pose_id: 0,
                init_pose_id: 0,
                affixes: Vec::new(),
                is_elite: false,
                title_id: 0,
                special_name_id: 0,
                drop: None,
                weapons: Vec::new(),
                ai_config_id: 0,
                drop_tag: None,
                drop_limit: ItemLimitType::NONE,
            })
            .id();
        (world, monster)
    }

    #[test]
    fn only_a_monster_without_the_animal_tag_keeps_a_critical_record_or_a_reaction() {
        const BOAR: MonsterId = MonsterId(28020101);
        let (mut world, hilichurl) = world_with_hilichurl();

        let mut pack = ResourcePack::for_tests("7.2.0");
        let row = |id, feature_tag_group_id| MonsterRow {
            id,
            feature_tag_group_id,
            ..MonsterRow::default()
        };
        pack.set_monster(MonsterTables {
            monsters: Table::from_rows("monsters", vec![row(HILICHURL, 1), row(BOAR, 2)]).unwrap(),
            ..MonsterTables::default()
        });

        let group = |group_id, tag_ids| FeatureTagGroupRow { group_id, tag_ids };
        let groups = vec![group(1, vec![9004]), group(2, vec![9001, 9004])];
        pack.set_ability(AbilityTables {
            feature_tags: FeatureTagGroups::from_rows("groups", groups).unwrap(),
            ..AbilityTables::default()
        });
        world.insert_resource(GameData(Arc::new(pack)));

        let mut monster = world.get::<Monster>(hilichurl).unwrap().clone();
        monster.monster_id = BOAR;
        let boar = world.spawn(monster).id();
        let stone = world.spawn_empty().id();

        assert!(is_non_animal_monster(&world, hilichurl));
        assert!(!is_non_animal_monster(&world, boar));
        assert!(!is_non_animal_monster(&world, stone));

        let mut env_animal = world.get::<Monster>(hilichurl).unwrap().clone();
        env_animal.kind = MonsterKind::EnvAnimal;
        let env_animal = world.spawn(env_animal).id();
        assert!(is_reaction_target(&world, hilichurl));
        assert!(!is_reaction_target(&world, boar));
        assert!(!is_reaction_target(&world, env_animal));
    }

    fn spawn_gadget(world: &mut World, owner: Option<Entity>) -> Entity {
        let gadget = Gadget {
            gadget_id: GadgetId(42001001),
            kind: GadgetType::Unknown,
            born: GadgetBornType::default(),
            owner,
            mark_flag: 0,
            interact_id: None,
        };
        world.spawn(gadget).id()
    }

    fn vehicle_of(world: &mut World, owner: Uid, rider: Option<Uid>) {
        let seated = rider.map(|uid| (0, Rider { uid, entered_s: 0 }));
        let vehicle = Vehicle {
            owner: Some(owner),
            seats: seated.into_iter().collect(),
            ..Vehicle::default()
        };
        world.spawn(vehicle);
    }

    fn left(from: MotionState, held: Option<Duration>) -> AvatarMotionChanged {
        AvatarMotionChanged {
            player: Entity::PLACEHOLDER,
            avatar: Entity::PLACEHOLDER,
            sent: MotionState::SKIFF_NORMAL,
            from,
            to: MotionState::SKIFF_NORMAL,
            in_dash: false,
            held,
        }
    }

    #[test]
    fn only_leaving_a_skiff_dash_tells_its_whole_seconds() {
        let dash = MotionState::SKIFF_DASH;
        let powered = MotionState::SKIFF_POWERED_DASH;
        let held = |ms| Some(Duration::from_millis(ms));

        assert_eq!(dash_seconds(&left(dash, held(15_999))), Some(15));
        assert_eq!(dash_seconds(&left(dash, None)), None);
        assert_eq!(dash_seconds(&left(powered, held(20_000))), None);
    }

    #[test]
    fn only_boarding_the_vehicle_of_an_owner_riding_yours_is_a_swap() {
        let (host, guest, third) = (Uid(1), Uid(2), Uid(3));

        let mut swap = World::new();
        vehicle_of(&mut swap, host, Some(guest));
        vehicle_of(&mut swap, guest, Some(host));

        let mut owner_on_foot = World::new();
        vehicle_of(&mut owner_on_foot, host, Some(guest));
        vehicle_of(&mut owner_on_foot, guest, None);

        let mut owner_elsewhere = World::new();
        vehicle_of(&mut owner_elsewhere, host, Some(guest));
        vehicle_of(&mut owner_elsewhere, third, Some(host));

        let mut own_vehicle = World::new();
        vehicle_of(&mut own_vehicle, guest, Some(guest));

        assert_eq!(swapped_with(&swap, guest), Some(host));
        assert_eq!(swapped_with(&swap, host), Some(guest));
        assert_eq!(swapped_with(&swap, third), None);
        assert_eq!(swapped_with(&owner_on_foot, guest), None);
        assert_eq!(swapped_with(&owner_elsewhere, guest), None);
        assert_eq!(swapped_with(&own_vehicle, guest), None);
    }

    #[test]
    fn a_death_to_a_monster_s_gadget_counts_as_the_monster() {
        let (mut world, monster) = world_with_hilichurl();
        let bullet = spawn_gadget(&mut world, Some(monster));
        let shard = spawn_gadget(&mut world, Some(bullet));
        let stray = spawn_gadget(&mut world, None);
        let hilichurl = Some(WatcherEvent::AvatarKilled { describe_id: 10101 });

        assert_eq!(killed_by(&world, Some(monster)), hilichurl);
        assert_eq!(killed_by(&world, Some(shard)), hilichurl);
        assert_eq!(killed_by(&world, Some(stray)), None);
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn only_a_gallery_s_time_up_reaches_its_watchers() {
        let gallery = GalleryId(7006);

        assert_eq!(
            gallery_time_up(StopReason::TimeUp, gallery),
            Some(WatcherEvent::GalleryTimeUp { gallery_id: 7006 })
        );
        assert_eq!(gallery_time_up(StopReason::LuaSuccess, gallery), None);
        assert_eq!(gallery_time_up(StopReason::ClientInterrupt, gallery), None);
    }

    #[cfg(feature = "world-play")]
    fn settled(uid: Uid, detail: SettleDetail) -> GallerySettled {
        use std::time::Duration;

        use open_shen_world_play::GalleryResult;

        let result = GalleryResult {
            reason: StopReason::TimeUp,
            success: false,
            score: 0,
            duration: Duration::ZERO,
            detail,
        };
        GallerySettled {
            scene: Entity::PLACEHOLDER,
            gallery: Entity::PLACEHOLDER,
            gallery_id: GalleryId(1001),
            uid,
            result,
        }
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn only_the_single_owner_s_balloon_or_fall_score_reaches_its_watchers() {
        use std::collections::BTreeMap;

        use open_shen_world_play::PlayerScores;

        let (owner, guest) = (Uid(1), Uid(2));
        let scores = |single| PlayerScores {
            owner,
            single,
            scores: BTreeMap::from([(owner, 1800), (guest, 2600)]),
        };
        let reached = GalleryScore {
            gallery_id: 1001,
            score: 1800,
        };

        let balloon = reached_score(&settled(owner, SettleDetail::Balloon(scores(true))));
        let fall = reached_score(&settled(owner, SettleDetail::Fall(scores(true))));
        assert_eq!(
            balloon,
            Some((WatcherTriggerType::GalleryBalloonReachScore, reached))
        );
        assert_eq!(
            fall.map(|(kind, _)| kind),
            Some(WatcherTriggerType::GalleryFallReachScore)
        );
        let to_guest = settled(guest, SettleDetail::Balloon(scores(true)));
        let co_op = settled(owner, SettleDetail::Balloon(scores(false)));
        let absent = PlayerScores {
            scores: BTreeMap::new(),
            ..scores(true)
        };
        let unscored = settled(owner, SettleDetail::Fall(absent));
        let other_kind = settled(owner, SettleDetail::None);
        for event in [to_guest, co_op, unscored, other_kind] {
            assert_eq!(reached_score(&event), None);
        }
    }

    #[cfg(all(feature = "world-play", feature = "feature-activity"))]
    #[test]
    fn the_owners_balloon_or_fall_settle_reaches_the_fleur_fair_co_op_too() {
        use std::collections::BTreeMap;

        use open_shen_feature_activity::fleur_fair::ScoredMinigame;
        use open_shen_world_play::PlayerScores;

        let (owner, guest) = (Uid(1), Uid(2));
        let scores = |single| PlayerScores {
            owner,
            single,
            scores: BTreeMap::from([(owner, 1800), (guest, 2600)]),
        };

        let co_op = fleur_fair_settle(&settled(owner, SettleDetail::Fall(scores(false))));
        let to_guest = fleur_fair_settle(&settled(guest, SettleDetail::Balloon(scores(true))));
        let other_kind = fleur_fair_settle(&settled(owner, SettleDetail::None));

        let co_op = co_op.unwrap();
        assert_eq!(
            (co_op.minigame, co_op.gallery_id, co_op.single),
            (ScoredMinigame::Fall, 1001, false)
        );
        assert_eq!(co_op.scores, scores(false).scores);
        assert_eq!((to_guest, other_kind), (None, None));
    }

    fn coop_config(kind: WatcherTriggerType, params: [&str; 3]) -> WatcherConfig {
        let [coop, second, third] = params;
        WatcherConfig {
            trigger: open_shen_resources::TypeName::Known(kind),
            params: [coop, second, third, "", ""].map(Box::from),
            progress: 1,
        }
    }

    #[test]
    fn the_full_satiation_count_takes_the_player_s_own_full_field_avatars() {
        let mut world = World::new();
        world.init_resource::<open_shen_world_combat::SatiationParams>();
        let player = world.spawn(open_shen_ecs::prelude::PlayerUid(Uid(1))).id();
        let other = world.spawn(open_shen_ecs::prelude::PlayerUid(Uid(2))).id();
        let fed = |value, penalty_s| open_shen_world_combat::Satiation {
            value,
            penalty_s,
            last_refresh_s: None,
        };
        let mut avatar = |owner, satiation| {
            let child = open_shen_ecs::prelude::ChildOf(owner);
            world.spawn((child, satiation)).id()
        };
        let field = vec![
            avatar(player, fed(100.0, 0.0)),
            avatar(player, fed(20.0, 5.0)),
            avatar(player, fed(99.0, 0.0)),
            avatar(other, fed(120.0, 30.0)),
        ];
        avatar(player, fed(120.0, 30.0));
        world.insert_resource(FieldAvatars(field));
        let vars = Default::default();
        let cx = Cx {
            world: &world,
            player,
            cur: 4,
            vars: &vars,
        };
        let config = coop_config(WatcherTriggerType::FullSatiationTeamAvatarNum, ["", "", ""]);

        assert_eq!(full_satiation_team(&cx, &config), Some(Step::Set(2)));
    }

    #[test]
    fn a_sit_down_counts_within_ten_of_the_named_dummy_point_of_its_scene() {
        let mut world = World::new();
        let statue = open_shen_world_scene::scene::DummyPoint {
            pos: Vec3::new(2317.717, 270.421, -754.95),
            rot: Vec3::ZERO,
        };
        let points = [(Arc::from("SitPointOnStatue_ForAchievement"), statue)].into();
        let scenes = [(SceneId(3), points)].into();
        world.insert_resource(open_shen_world_scene::scene::SceneDummyPoints(Arc::new(
            scenes,
        )));
        let vars = Default::default();
        let cx = Cx {
            world: &world,
            player: Entity::PLACEHOLDER,
            cur: 0,
            vars: &vars,
        };
        let kind = WatcherTriggerType::SitDownInPoint;
        let config = coop_config(kind, ["3", "SitPointOnStatue_ForAchievement", ""]);
        let unnamed = coop_config(kind, ["3", "SitPointOnBench", ""]);
        let sat = |scene_id, pos| AvatarSatDown {
            player: Entity::PLACEHOLDER,
            scene_id: SceneId(scene_id),
            pos,
        };
        let near = Vec3::new(2317.717, 276.421, -747.05);
        let above = Vec3::new(2317.717, 280.5, -754.95);

        let on_it = sit_down_in_point(&cx, &config, &sat(3, near));
        let too_high = sit_down_in_point(&cx, &config, &sat(3, above));
        let other_scene = sit_down_in_point(&cx, &config, &sat(5, near));
        let no_point = sit_down_in_point(&cx, &unnamed, &sat(3, near));

        assert_eq!(on_it, Some(Step::Add(1)));
        assert_eq!((too_high, other_scene, no_point), (None, None, None));
    }

    #[test]
    fn a_save_point_and_watcher_marks_each_listed_point_and_steps_on_the_last() {
        let world = World::new();
        let config = coop_config(
            WatcherTriggerType::MainCoopSavePointAnd,
            ["103201", "101,201", ""],
        );
        let cx = |vars| Cx {
            world: &world,
            player: Entity::PLACEHOLDER,
            cur: 0,
            vars,
        };
        let none = Default::default();
        let marked = [(101, 0)].into_iter().collect();

        let first = save_point_and(&cx(&none), &config, &(103201, 101));
        let unlisted = save_point_and(&cx(&none), &config, &(103201, 301));
        let other_coop = save_point_and(&cx(&none), &config, &(103202, 101));
        let last = save_point_and(&cx(&marked), &config, &(103201, 201));

        let mark = |key, then| Some(Step::Mark { key, then });
        assert_eq!((first, last), (mark(101, None), mark(201, Some(1))));
        assert_eq!((unlisted, other_coop), (None, None));
    }

    #[test]
    fn a_save_point_or_watcher_needs_one_listed_point_of_its_coop() {
        let config = coop_config(
            WatcherTriggerType::MainCoopSavePointOr,
            ["103201", "10101,10102", ""],
        );
        let saved = |coop_id, save_points: &[u32]| MainCoopSaved {
            uid: Uid(1),
            coop_id,
            save_points: save_points.to_vec(),
        };

        let hit = save_point_or(&config, &saved(103201, &[101, 10102]));
        let miss = save_point_or(&config, &saved(103201, &[101]));
        let other = save_point_or(&config, &saved(103202, &[10101]));

        assert_eq!((hit, miss, other), (Some(Step::Add(1)), None, None));
    }

    #[test]
    fn a_coop_var_watcher_needs_its_coop_key_and_value() {
        let config = coop_config(WatcherTriggerType::MainCoopVarEqual, ["103601", "1", "3"]);
        let set = |coop_id, key, value| MainCoopVarSet {
            uid: Uid(1),
            coop_id,
            key,
            value,
        };

        let steps = [
            set(103601, 1, 3),
            set(103601, 1, 2),
            set(103601, 2, 3),
            set(103602, 1, 3),
        ]
        .map(|event| coop_var_equal(&config, &event));

        assert_eq!(steps, [Some(Step::Add(1)), None, None, None]);
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn a_reach_score_watcher_needs_its_gallery_and_at_least_its_score() {
        use open_shen_resources::TypeName;

        let config = |gallery: &str, score: &str| WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::GalleryBalloonReachScore),
            params: [gallery, score, "", "", ""].map(Box::from),
            progress: 1,
        };
        let reached = GalleryScore {
            gallery_id: 1001,
            score: 1800,
        };

        let steps = [
            config("1001", "1800"),
            config("1001", "1000"),
            config("1001", ""),
            config("1001", "2600"),
            config("1003", "1000"),
        ]
        .map(|config| reach_score_step(&config, &reached));

        let one = Some(Step::Add(1));
        assert_eq!(steps, [one, one, one, None, None]);
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn a_coin_collect_result_needs_its_level_enough_coins_and_little_enough_time() {
        use open_shen_resources::TypeName;

        let config = |level: &str, most_ms: &str, coins: &str| WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::CoinCollectResultReach),
            params: [level, most_ms, coins, "", ""].map(Box::from),
            progress: 1,
        };
        let result = CoinCollectResult {
            level_id: 1,
            coin_num: 20,
            time_ms: 120_000,
            coin_total: 40,
        };

        let steps = [
            config("1", "120000", "20"),
            config("1", "119999", "20"),
            config("1", "120000", "21"),
            config("2", "120000", "20"),
        ]
        .map(|config| coin_collect_step(&config, &result));

        assert_eq!(steps, [Some(Step::Add(1)), None, None, None]);
    }

    #[test]
    fn a_remain_time_watcher_needs_its_dungeon_and_no_more_seconds_than_were_left() {
        use open_shen_resources::TypeName;

        let config = |dungeon: &str, index: &str, seconds: &str| WatcherConfig {
            trigger: TypeName::Known(
                WatcherTriggerType::FinishDungeonAndChallengeRemainTimeGreaterThan,
            ),
            params: [dungeon, index, seconds, "", ""].map(Box::from),
            progress: 1,
        };
        let left = [((GroupId(7), 999), 360), ((GroupId(8), 999), 400)];
        let won = WonDungeon {
            dungeon_id: DungeonId(7100),
            left_times: ChallengeLeftTimes(left.into_iter().collect()),
        };

        let steps = [
            config("7100", "999", "360"),
            config("7100", "999", "361"),
            config("7102", "999", "360"),
            config("7100", "2", "0"),
            config("7100", "2", "1"),
        ]
        .map(|config| remain_time_step(&config, &won));

        let one = Some(Step::Add(1));
        assert_eq!(steps, [one, None, None, one, None]);
    }

    #[test]
    fn a_co_op_kill_follows_the_hate_kill_only_when_several_fought_then_the_weekly_boss() {
        let killed = |uids| BossKilledByHate {
            monster_id: HILICHURL,
            group_id: GroupId(133_002_259),
            config_id: ConfigId(954),
            uids,
        };
        let hated = WatcherEvent::BossKilledByHate {
            monster_id: HILICHURL,
        };
        let co_op = WatcherEvent::MpMonsterKilled {
            describe_id: 10101,
            monster_id: HILICHURL,
        };
        let weekly = WatcherEvent::WeeklyBossKilled(WeeklyBoss::World {
            group_id: GroupId(133_002_259),
            config_id: ConfigId(954),
        });

        assert_eq!(
            hater_events(&killed(vec![Uid(1)]), 10101),
            [hated.clone(), weekly.clone()]
        );
        assert_eq!(
            hater_events(&killed(vec![Uid(1), Uid(2)]), 10101),
            [hated, co_op, weekly]
        );
    }

    #[test]
    fn only_a_hater_riding_no_vehicle_kills_without_one() {
        let killed = BossKilledByHate {
            monster_id: HILICHURL,
            group_id: GroupId(144_001_102),
            config_id: ConfigId(12),
            uids: vec![Uid(1), Uid(2)],
        };
        let mut world = World::new();
        vehicle_of(&mut world, Uid(1), Some(Uid(1)));
        vehicle_of(&mut world, Uid(2), None);
        let on_foot = WatcherEvent::KilledWithoutVehicle {
            group_id: GroupId(144_001_102),
            monster_id: HILICHURL,
        };

        assert_eq!(without_vehicle(&world, &killed, Uid(1)), None);
        assert_eq!(without_vehicle(&world, &killed, Uid(2)), Some(on_foot));
    }

    #[test]
    fn the_energy_skill_is_the_current_depot_s() {
        let depot = |id, energy_skill| AvatarSkillDepotRow {
            id: SkillDepotId(id),
            energy_skill: SkillId(energy_skill),
            ..AvatarSkillDepotRow::default()
        };
        let tables = AvatarTables {
            skill_depots: Table::from_rows("depots", vec![depot(101, 10019), depot(102, 10029)])
                .unwrap(),
            ..AvatarTables::default()
        };
        let depots = AvatarDepots {
            current: SkillDepotId(102),
            depots: Default::default(),
        };

        assert_eq!(energy_skill(&tables, Some(&depots)), Some(SkillId(10029)));
        assert_eq!(energy_skill(&tables, None), None);
    }

    #[test]
    fn only_a_successful_challenge_reaches_the_watchers() {
        let finished = |result| ChallengeFinished {
            scene_id: SceneId(3),
            group_id: GroupId(133_220_053),
            index: ChallengeIndex(101),
            challenge_id: ChallengeId(111_167),
            trans_no: String::new(),
            result,
            time_cost_s: 100,
            left_time_s: 60,
            uids: Vec::new(),
        };
        let success = ChallengeSuccess {
            dungeon_id: Some(DungeonId(6131)),
            scene_id: SceneId(3),
            group_id: GroupId(133_220_053),
            challenge_id: 111_167,
            index: 101,
            duration_s: 100,
            left_time_s: 60,
        };
        let dungeon = Some(DungeonId(6131));

        assert_eq!(
            challenge_success(&finished(ChallengeResult::Success), dungeon),
            Some(WatcherEvent::ChallengeSucceeded(success))
        );
        assert_eq!(
            challenge_success(&finished(ChallengeResult::Fail), dungeon),
            None
        );
    }

    #[test]
    fn only_a_dungeon_entry_counts_as_a_dungeon() {
        assert_eq!(
            scene_entered(SceneKind::Dungeon),
            WatcherEvent::SceneEntered {
                scene: SceneClass::Dungeon
            }
        );
        assert_eq!(
            scene_entered(SceneKind::Room),
            WatcherEvent::SceneEntered {
                scene: SceneClass::Other
            }
        );
    }
}
