//! The dungeon entry crossing: `DungeonEntryInfoReq` and the handbook's daily entrances.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::dungeon_records::{
    self, DungeonRecords, WeeklyBossRules, roster_dungeons,
};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::scene_progress::{
    hold_unexplored, interact_to_be_explored, is_point_unlocked, release_unexplored, scene_points,
    set_to_be_explored,
};
use open_shen_player_quest::api::is_quest_finished;
use open_shen_player_quest::event::QuestStateChanged;
use open_shen_player_quest::state::{QuestBook, QuestState, SubQuest};
use open_shen_player_watcher::{WatcherEvent, feed};
use open_shen_proto::game::{
    DailyDungeonEntryInfo, DungeonEntryBlockReason, DungeonEntryCond, DungeonEntryInfo,
    DungeonEntryInfoReq, DungeonEntryInfoRsp, DungeonEntryToBeExploreNotify,
    GetDailyDungeonEntryInfoReq, GetDailyDungeonEntryInfoRsp, GetDungeonEntryExploreConditionReq,
    GetDungeonEntryExploreConditionRsp, InteractDailyDungeonInfoNotify,
};
use open_shen_resources::{DungeonEntryRow, ScenePointKind};
use open_shen_types::{DungeonId, PointId, Retcode, SceneId, UnixMillis};
use open_shen_world_dungeon::enter::entry::{
    DailyEntrance, ExploreHint, Progress, ToBeExplored, daily_entrances, entrance_list,
    explore_hint, is_explorable, newly_explorable, to_be_explored_at_login, unexplorable,
};
use open_shen_world_scene::default_main_scene;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

/// Entry info requests in the current one-second window, not saved.
#[derive(Component, Debug, Default)]
struct RequestWindow {
    start: UnixMillis,
    count: u32,
}

const WINDOW_MS: u64 = 1000;
const REQUESTS_PER_WINDOW: u32 = 2;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_request(dungeon_entry_info);
    r.on_request(daily_dungeon_entry_info);
    r.on_request(dungeon_entry_explore_condition);

    r.on_notify(interact_daily_dungeon_info);

    r.on_player(PlayerPhase::Login, hold_unexplored_on_login);

    r.on_event(level_up_explores);
    r.on_event(quest_finish_explores);
}

/// The big world's main scene, whichever world the player stands in.
pub(in crate::seam) fn world_main_scene(world: &World) -> SceneId {
    default_main_scene(&world.resource::<GameData>().0)
}

/// Runs on each login, relogin included.
fn hold_unexplored_on_login(world: &mut World, player: Entity) {
    let main = world_main_scene(world);
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let finished = |quest| is_quest_finished(world, player, quest);
    let explorable = |row: &DungeonEntryRow| is_explorable(row, level, finished);
    let unlocked = |point| is_point_unlocked(world, player, main, point);
    let data = &world.resource::<GameData>().0;
    let held = unexplorable(data, main, explorable);
    let reachable = to_be_explored_at_login(data, main, explorable, unlocked);

    hold_unexplored(world, player, main, held);
    set_to_be_explored(world, player, main, reachable);
}

/// Only the owner of the world marks its entrances.
fn interact_daily_dungeon_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _notify: InteractDailyDungeonInfoNotify,
) {
    if world.resource::<WorldOwner>().uid != ctx.uid {
        debug!("{} marks no domain seen: not the world's owner", ctx.uid);
        return;
    }
    let main = world_main_scene(world);
    interact_to_be_explored(world, ctx.player, main);
}

/// Only a held entrance that is still locked answers.
fn dungeon_entry_explore_condition(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetDungeonEntryExploreConditionReq,
) -> GetDungeonEntryExploreConditionRsp {
    let scene_id = SceneId(req.scene_id);
    let point_id = PointId(req.dungeon_entry_scene_point_id);
    let hint = match held_entrance_hint(world, ctx.player, scene_id, point_id) {
        Ok(hint) => hint,
        Err(refusal) => {
            debug!(
                "{} gets no explore condition at scene {scene_id} point {point_id}: {refusal}",
                ctx.uid
            );
            return GetDungeonEntryExploreConditionRsp {
                retcode: Retcode::FAIL.0,
                ..GetDungeonEntryExploreConditionRsp::default()
            };
        }
    };

    GetDungeonEntryExploreConditionRsp {
        dungeon_entry_cond: Some(entry_cond(hint)),
        ..GetDungeonEntryExploreConditionRsp::default()
    }
}

fn held_entrance_hint(
    world: &World,
    player: Entity,
    scene_id: SceneId,
    point_id: PointId,
) -> Result<ExploreHint, &'static str> {
    let data = &world.resource::<GameData>().0;
    let config = data.scene().points.get(&scene_id);
    let config = config.and_then(|points| points.get(point_id));
    if config.is_none_or(|config| config.kind != ScenePointKind::DungeonEntry) {
        return Err("no dungeon entry point");
    }

    let held = scene_points(world, player, scene_id)
        .is_some_and(|points| points.not_explored.contains(&point_id));
    if !held || is_point_unlocked(world, player, scene_id, point_id) {
        return Err("not held, or unlocked");
    }

    let row = data
        .dungeon()
        .entry_at(scene_id, point_id)
        .ok_or("no entry row")?;

    explore_hint(row).ok_or("no condition under its comb")
}

fn entry_cond(hint: ExploreHint) -> DungeonEntryCond {
    let (cond_reason, param1) = match hint {
        ExploreHint::Unnamed => (DungeonEntryBlockReason::NONE, 0),
        ExploreHint::Level(level) => (DungeonEntryBlockReason::LEVEL, level),
        ExploreHint::Quest => (DungeonEntryBlockReason::QUEST, 0),
        ExploreHint::Several => (DungeonEntryBlockReason::MULIPLE, 0),
    };
    DungeonEntryCond { cond_reason, param1, ..DungeonEntryCond::default() }
}

/// What the new level opens in the main world.
fn level_up_explores(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::LevelUp { new, .. } = event.kind else {
        return;
    };
    let finished = |quest| is_quest_finished(world, event.player, quest);
    let explorable = |row: &DungeonEntryRow| is_explorable(row, new, finished);
    let opened = newly_opened(world, event.player, explorable);

    to_be_explored(world, event.player, &opened);
}

/// What the finished quest opens in the main world.
fn quest_finish_explores(world: &mut World, event: &QuestStateChanged) {
    if event.state != QuestState::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let finished = |quest| quest == event.quest_id || is_quest_finished(world, player, quest);
    let explorable = |row: &DungeonEntryRow| is_explorable(row, level, finished);
    let opened = newly_opened(world, player, explorable);

    to_be_explored(world, player, &opened);
}

/// The main world's held entrances `explorable` now passes.
fn newly_opened(
    world: &World,
    player: Entity,
    explorable: impl Fn(&DungeonEntryRow) -> bool,
) -> Vec<ToBeExplored> {
    let main = world_main_scene(world);
    let Some(points) = scene_points(world, player, main) else {
        return Vec::new();
    };
    let data = &world.resource::<GameData>().0;

    newly_explorable(data, main, &points.not_explored, explorable)
}

/// Releases each opened entrance, notifies the client, then feeds the watcher.
fn to_be_explored(world: &mut World, player: Entity, opened: &[ToBeExplored]) {
    let main = world_main_scene(world);
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    for entrance in opened {
        release_unexplored(world, player, main, entrance.point_id);

        let notify = DungeonEntryToBeExploreNotify {
            scene_id: main.0,
            dungeon_entry_config_id: entrance.config_id,
            dungeon_entry_scene_point_id: entrance.point_id.0,
            ..DungeonEntryToBeExploreNotify::default()
        };
        send(world, Recipient::Player(uid), notify);

        let input = WatcherEvent::DungeonEntryToBeExplored { point_id: entrance.point_id };
        feed(world, player, &input);
    }
}

/// Counts the request.
///
/// True past the second one within a second of the window's first.
fn too_frequent(window: &mut RequestWindow, now: UnixMillis) -> bool {
    if now.0 >= window.start.0 + WINDOW_MS {
        *window = RequestWindow { start: now, count: 1 };
        return false;
    }

    window.count += 1;

    window.count > REQUESTS_PER_WINDOW
}

fn dungeon_entry_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonEntryInfoReq,
) -> DungeonEntryInfoRsp {
    let now = world.resource::<WallClock>().now();
    let mut player = world.entity_mut(ctx.player);
    let mut window = player.entry::<RequestWindow>().or_default().into_mut();
    if too_frequent(&mut window, now) {
        return refused(Retcode::FREQUENT);
    }

    // A zero point id would list the scene's points, which 7.2 cannot send.
    if req.point_id == 0 {
        return DungeonEntryInfoRsp::default();
    }

    let Some((scene_id, owner)) = scene_and_owner(world, SceneId(req.scene_id)) else {
        debug!(
            "{} gets no dungeon entry info: scene {} is not live",
            ctx.uid, req.scene_id
        );
        return refused(Retcode::FAIL);
    };

    point_entry_info(world, ctx, &req, scene_id, owner)
}

fn point_entry_info(
    world: &World,
    ctx: &HandlerCtx,
    req: &DungeonEntryInfoReq,
    scene_id: SceneId,
    owner: Entity,
) -> DungeonEntryInfoRsp {
    let mut rsp = DungeonEntryInfoRsp {
        point_id: req.point_id,
        ..DungeonEntryInfoRsp::default()
    };

    match point_info(world, scene_id, owner, PointId(req.point_id)) {
        Some(point) => {
            rsp.dungeon_entry_list = point.entries;
            rsp.recommend_dungeon_id = point.recommend.map_or(0, |dungeon| dungeon.0);
        }
        None => {
            debug!(
                "{} gets no dungeon entry info at scene {} point {}: not an entrance",
                ctx.uid, req.scene_id, req.point_id
            );
            rsp.retcode = Retcode::NOT_FOUND_CONFIG.0;
        }
    }

    rsp
}

/// A refusal before the scene and its owner resolve carries no `point_id`.
fn refused(retcode: Retcode) -> DungeonEntryInfoRsp {
    DungeonEntryInfoRsp {
        retcode: retcode.0,
        ..DungeonEntryInfoRsp::default()
    }
}

struct PointInfo {
    entries: Vec<DungeonEntryInfo>,
    recommend: Option<DungeonId>,
}

/// Resolves the scene and its owner.
///
/// Scene 0 is the main scene, and the owner is the world owner.
fn scene_and_owner(world: &World, scene_id: SceneId) -> Option<(SceneId, Entity)> {
    let state = world.resource::<WorldState>();
    let scene_id = match scene_id {
        SceneId(0) => state.main_scene?,
        scene_id => scene_id,
    };
    scene_entity(world, scene_id)?;
    let owner = world.resource::<PlayerIndex>().get(state.owner)?;

    Some((scene_id, owner))
}

/// Filled from the owner's quests, records and level.
///
/// None off an entrance (`NOT_FOUND_CONFIG`).
fn point_info(
    world: &World,
    scene_id: SceneId,
    owner: Entity,
    point_id: PointId,
) -> Option<PointInfo> {
    let data = &world.resource::<GameData>().0;
    let now = world.resource::<WallClock>().now();
    let daily = *world.resource::<DailyRules>();
    let week_day = dungeon_records::week_day(now, daily);
    let progress = progress(world, owner);
    let book = world.get::<QuestBook>(owner);
    let started = |quest| live_start(book.and_then(|book| book.quest(quest)));
    let roster = |roster_id| roster_dungeons(data, roster_id, now, daily);

    let list = entrance_list(
        data, scene_id, point_id, week_day, progress, started, roster,
    )?;
    let rules = WeeklyBossRules::from_pack(data);

    Some(PointInfo {
        entries: dungeon_records::entry_info(world, owner, &rules, &list.dungeons),
        recommend: list.recommend,
    })
}

static NOTHING_PASSED: BTreeSet<DungeonId> = BTreeSet::new();

fn progress(world: &World, player: Entity) -> Progress<'_> {
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let passed = world
        .get::<DungeonRecords>(player)
        .map_or(&NOTHING_PASSED, |records| &records.passed);

    Progress { level, passed }
}

/// The start time of an unfinished quest.
///
/// An entrance lists no other quest's dungeon.
pub(super) fn live_start(quest: Option<&SubQuest>) -> Option<u32> {
    let quest = quest?;
    (quest.state == QuestState::Unfinished).then_some(quest.start_time_secs)
}

/// Lists the requester's big world scene, from any world.
fn daily_dungeon_entry_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: GetDailyDungeonEntryInfoReq,
) -> GetDailyDungeonEntryInfoRsp {
    let scene_id = world_main_scene(world);
    let entrances = match listed_daily_entrances(world, ctx.player, scene_id) {
        Ok(entrances) => entrances,
        Err(point_id) => {
            debug!(
                "{} gets no daily entry info: scene {scene_id} point {point_id} is no entrance",
                ctx.uid
            );
            return GetDailyDungeonEntryInfoRsp {
                retcode: Retcode::NOT_FOUND_CONFIG.0,
                ..GetDailyDungeonEntryInfoRsp::default()
            };
        }
    };

    let data = &world.resource::<GameData>().0;
    let rules = WeeklyBossRules::from_pack(data);
    let daily_dungeon_info_list = entrances
        .iter()
        .map(|entrance| daily_info(world, ctx.player, &rules, entrance))
        .collect();

    GetDailyDungeonEntryInfoRsp {
        daily_dungeon_info_list,
        ..GetDailyDungeonEntryInfoRsp::default()
    }
}

fn listed_daily_entrances(
    world: &World,
    player: Entity,
    scene_id: SceneId,
) -> Result<Vec<DailyEntrance>, PointId> {
    let data = &world.resource::<GameData>().0;
    let now = world.resource::<WallClock>().now();
    let daily = *world.resource::<DailyRules>();
    let week_day = dungeon_records::week_day(now, daily);
    let progress = progress(world, player);
    let unlocked = |point| is_point_unlocked(world, player, scene_id, point);
    let finished = |quest| is_quest_finished(world, player, quest);
    let roster = |roster_id| roster_dungeons(data, roster_id, now, daily);

    daily_entrances(
        data, scene_id, week_day, progress, unlocked, finished, roster,
    )
}

/// Sets the recommended entry, empty when nothing is recommended, and never `recommend_dungeon_id`.
fn daily_info(
    world: &World,
    player: Entity,
    rules: &WeeklyBossRules,
    entrance: &DailyEntrance,
) -> DailyDungeonEntryInfo {
    let recommended = entrance.recommend.unwrap_or(DungeonId(0));
    let recommended = dungeon_records::entry_info(world, player, rules, &[recommended]).pop();
    let is_quick_open = world
        .get::<DungeonRecords>(player)
        .is_some_and(|records| records.quick_opened.contains(&entrance.config_id));

    DailyDungeonEntryInfo {
        dungeon_entry_config_id: entrance.config_id,
        dungeon_entry_id: entrance.point_id.0,
        recommend_dungeon_entry_info: recommended,
        is_explorable: entrance.explorable,
        is_unlocked: entrance.unlocked,
        is_quick_open,
        dungeon_id_list: entrance.dungeons.iter().map(|dungeon| dungeon.0).collect(),
        ..DailyDungeonEntryInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: UnixMillis = UnixMillis(1_795_003_200_000);

    fn at(offset_ms: u64) -> UnixMillis {
        UnixMillis(START.0 + offset_ms)
    }

    fn quest(state: QuestState) -> SubQuest {
        SubQuest {
            state,
            accept_time_secs: 50,
            start_time_secs: 100,
            ..SubQuest::default()
        }
    }

    #[test]
    fn only_an_unfinished_quest_lists_its_dungeon_by_start_time() {
        let states = [
            QuestState::None,
            QuestState::Unstarted,
            QuestState::Unfinished,
            QuestState::Finished,
            QuestState::Failed,
        ];

        let starts = states.map(|state| live_start(Some(&quest(state))));

        assert_eq!(starts, [None, None, Some(100), None, None]);
        assert_eq!(live_start(None), None);
    }

    #[test]
    fn a_third_request_within_a_second_is_too_frequent() {
        let mut window = RequestWindow::default();

        let verdicts = [0, 400, 999].map(|offset| too_frequent(&mut window, at(offset)));

        assert_eq!(verdicts, [false, false, true]);
    }

    #[test]
    fn a_second_after_the_window_opened_the_count_starts_over() {
        let mut window = RequestWindow::default();
        for offset in [0, 1, 2] {
            too_frequent(&mut window, at(offset));
        }

        let verdicts = [1000, 1500, 1999].map(|offset| too_frequent(&mut window, at(offset)));

        assert_eq!(verdicts, [false, false, true]);
    }
}
