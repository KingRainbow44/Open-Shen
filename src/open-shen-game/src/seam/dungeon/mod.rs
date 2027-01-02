//! The dungeon crossings: `PlayerEnterDungeonReq`, `EnterDungeon`, the settle and team notifies.

pub(super) mod entry;
pub(super) mod quick;
#[cfg(feature = "feature-tower")]
pub(super) mod tower;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::{ActivityDungeon, DungeonStart};
use open_shen_player_core::avatar::{self, avatar_info};
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::dungeon_records::{self, RunMode, roster_dungeons};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::intent::EnterDungeon;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_player_core::team::lock;
use open_shen_player_quest::api::parent_state;
use open_shen_player_quest::event::QuestStateChanged;
use open_shen_player_quest::intent::{ResetPersistentDungeon, SetDungeonExitPoint};
use open_shen_player_quest::scripts::{EnterDungeonPointScript, Placement};
use open_shen_player_quest::state::{ParentQuestState, QuestBook, QuestState};
use open_shen_player_quest::{QuestScripts, end_dungeon_loan, quest_global_var};
use open_shen_proto::game::{
    DungeonCandidateTeamAvatar, DungeonCandidateTeamInfoNotify, DungeonCandidateTeamPlayerState,
    DungeonEnterPosInfo, DungeonSettleNotify, ParamList, PlayerEnterDungeonReq,
    PlayerEnterDungeonRsp, StrengthenPointData,
};
use open_shen_resources::{ItemUse, ItemUseOp};
use open_shen_types::{
    DungeonId, Guid, MainQuestId, PointId, QuestId, Retcode, SceneId, Uid, Vec3,
};
use open_shen_world_dungeon::combat_end::{self, CombatEnd};
use open_shen_world_dungeon::def::{DungeonKind, SettleShow};
use open_shen_world_dungeon::enter::candidate::{self, MATCH_TYPE_REQUEST, MemberState};
use open_shen_world_dungeon::enter::entry::dungeon_exists;
use open_shen_world_dungeon::instance::persistent::reset_scene;
use open_shen_world_dungeon::{
    CandidateTeam, CandidateTeamChanged, DungeonLeft, DungeonOutcome, DungeonScene, DungeonSettled,
    EnterPlan, EntryLead, Jump, PassInput, PlayerStats, RestartReason, StepReviveHook,
    StoryArrivalHook, StoryRevive, TowerRun, check_enter_led, dungeon_of, enter_again, enter_led,
    enter_onward, pass_input, play_again, relax_time, restart, set_exit_point, set_story_revive,
    way_back_into,
};
use open_shen_world_group::challenge::StrengthenAdviceHook;
use open_shen_world_scene::enter::{Entering, ScenePresence};
use open_shen_world_scene::scene::dummy_point;
use tracing::{debug, warn};

use super::quest::exec::own_world;
use entry::live_start;

const MAIN_WORLD_SCENE: SceneId = SceneId(3);

pub(super) fn register(r: &mut Registrar) {
    r.on_request(player_enter_dungeon);
    r.on_intent(enter_dungeon);
    r.on_event(candidate_team_changed);
    r.on_event(dungeon_left);
    r.on_event(dungeon_settled);
    r.on_event(item_used);
    r.init_world(|world, _| {
        world.insert_resource(StrengthenAdviceHook(Some(scene_strengthen_points)));
        world.insert_resource(StoryArrivalHook(Some(story_of_run)));
        world.insert_resource(StepReviveHook(Some(step_revive)));
    });
}

pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(quest_finished);
    r.on_event(end_lent_team);
    r.on_intent(reset_persistent_dungeon);
    r.on_intent(set_dungeon_exit_point);
}

/// On a dungeon's scene: the step at whose spot the run was entered.
#[derive(Component)]
struct EnteredForStep(QuestId);

/// A lone entry from where the player stands.
///
/// Point 0 means no entrance to return to.
fn plan_from(world: &World, player: Entity, dungeon_id: DungeonId, point_id: PointId) -> EnterPlan {
    let entry_point = world
        .get::<ScenePresence>(player)
        .filter(|_| point_id != PointId(0))
        .map(|presence| (presence.scene_id, point_id));
    EnterPlan {
        dungeon_id,
        entry_point,
        arrival: None,
        players: vec![player],
    }
}

/// Enters the dungeon: the player's level first, then the world's checks.
fn player_enter_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerEnterDungeonReq,
) -> PlayerEnterDungeonRsp {
    let retcode = match enter_as_asked(world, ctx.player, &req) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => {
            debug!(
                "{} cannot enter dungeon {}: {retcode:?}",
                ctx.uid, req.dungeon_id
            );
            retcode
        }
    };

    PlayerEnterDungeonRsp {
        dungeon_id: req.dungeon_id,
        retcode: retcode.0,
        point_id: req.point_id,
        ..PlayerEnterDungeonRsp::default()
    }
}

fn enter_as_asked(
    world: &mut World,
    player: Entity,
    req: &PlayerEnterDungeonReq,
) -> Result<(), Retcode> {
    let dungeon_id = DungeonId(req.dungeon_id);
    let entry_point = asked_entrance(world, player, req)?;

    let mut arrival = quest_arrival(world, player, dungeon_id, req.enter_pos_info.as_ref())?;
    if arrival.is_none() && req.is_continue {
        arrival = story_arrival(world, player, dungeon_id);
    }

    let plan = EnterPlan {
        dungeon_id,
        entry_point,
        arrival: arrival.map(|arrival| (arrival.placed.pos, arrival.placed.rot)),
        players: vec![player],
    };

    let entered = enter_requested(world, player, plan)?;
    if let Some((scene, arrival)) = entered.zip(arrival) {
        world.entity_mut(scene).insert(EnteredForStep(arrival.step));
        if arrival.set_revive_point {
            let Placement { pos, rot } = arrival.placed;
            set_story_revive(world, arrival.scene_id, StoryRevive { pos, rot });
        }
    }

    Ok(())
}

/// The scene point asked at, none for the born entry and for a spot only the quest knows.
fn asked_entrance(
    world: &World,
    player: Entity,
    req: &PlayerEnterDungeonReq,
) -> Result<Option<(SceneId, PointId)>, Retcode> {
    let dungeon_id = DungeonId(req.dungeon_id);
    let point_id = PointId(req.point_id);
    let mut refused = Retcode::NOT_FOUND_CONFIG;
    for scene_id in entry_scenes(world, player, req)? {
        match check_exists(world, player, scene_id, dungeon_id, point_id) {
            Ok(()) => return Ok((point_id != PointId(0)).then_some((scene_id, point_id))),
            Err(retcode) => refused = retcode,
        }
    }

    // A step that leads on from one dungeon into the next numbers its own points, in no scene.
    let quest_point = req.enter_pos_info.as_ref().and_then(|info| {
        quest_enter_point(
            world,
            player,
            QuestId(info.quest_id),
            PointId(info.point_id),
        )
    });
    if quest_point.is_some_and(|point| point.dungeon_id == dungeon_id) {
        return Ok(None);
    }

    Err(refused)
}

/// The scenes the entrance may be a point of: the one a quest names, else the player's own.
///
/// A client that asks from inside a dungeon means an entrance outside, and names no scene.
fn entry_scenes(
    world: &World,
    player: Entity,
    req: &PlayerEnterDungeonReq,
) -> Result<Vec<SceneId>, Retcode> {
    let here = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::NOT_IN_SELF_SCENE)?
        .scene_id;
    let quest_led = req
        .enter_pos_info
        .as_ref()
        .is_some_and(|info| info.quest_id != 0);
    let named = SceneId(req.entry_scene_id);
    if quest_led && named != SceneId(0) {
        return Ok(vec![named]);
    }

    let mut scenes = vec![here];
    let instance = dungeon_of(world, player).and_then(|scene| world.get::<DungeonScene>(scene));
    if let Some(instance) = instance {
        scenes.extend(instance.entry_point.map(|(outside, _)| outside));
        scenes.push(MAIN_WORLD_SCENE);
    }

    Ok(scenes)
}

/// An entry from inside a dungeon leads on into the next one, or back into the one around it.
///
/// One into the same only starts a settled game of pinball over.
///
/// Returns the scene of the dungeon entered.
fn enter_requested(
    world: &mut World,
    player: Entity,
    mut plan: EnterPlan,
) -> Result<Option<Entity>, Retcode> {
    // A spot of the quest wins over the one beside the entrance.
    let back = way_back_into(world, player, plan.dungeon_id).filter(|_| plan.arrival.is_none());
    let Some(current) = current_dungeon(world, player) else {
        plan.arrival = back.map_or(plan.arrival, |back| back.arrival);
        return enter_checked(world, player, plan, EntryLead::Owner).map(Some);
    };

    if current == plan.dungeon_id {
        play_again(world, player).map_err(|error| error.retcode())?;
        return Ok(None);
    }

    dungeon_records::check_enter(world, player, plan.dungeon_id).map_err(|code| Retcode(code.0))?;

    let jump = back.unwrap_or(Jump {
        dungeon_id: plan.dungeon_id,
        arrival: plan.arrival,
        entry_point: plan.entry_point,
    });
    let entered = enter_onward(world, player, jump).map_err(|error| error.retcode())?;

    Ok(Some(entered))
}

/// The dungeon row and its entrance must exist.
fn check_exists(
    world: &World,
    player: Entity,
    scene_id: SceneId,
    dungeon_id: DungeonId,
    point_id: PointId,
) -> Result<(), Retcode> {
    let data = &world.resource::<GameData>().0;
    if data.dungeon().dungeons.get(dungeon_id).is_none() {
        return Err(Retcode::FAIL);
    }

    let now = world.resource::<WallClock>().now();
    let daily = *world.resource::<DailyRules>();
    let week_day = dungeon_records::week_day(now, daily);
    let book = world.get::<QuestBook>(player);
    let started = |quest| live_start(book.and_then(|book| book.quest(quest)));
    let roster = |roster_id| roster_dungeons(data, roster_id, now, daily);
    let exists = dungeon_exists(
        data, scene_id, point_id, dungeon_id, week_day, started, roster,
    );

    exists.then_some(()).ok_or(Retcode::NOT_FOUND_CONFIG)
}

/// Where a quest's point lands its entry.
#[derive(Clone, Copy, Debug, PartialEq)]
struct QuestArrival {
    step: QuestId,
    scene_id: SceneId,
    placed: Placement,
    set_revive_point: bool,
}

/// The quest's arrival placement.
///
/// No quest keeps the born point, and any miss is `FAIL`.
fn quest_arrival(
    world: &World,
    player: Entity,
    dungeon_id: DungeonId,
    pos_info: Option<&DungeonEnterPosInfo>,
) -> Result<Option<QuestArrival>, Retcode> {
    let Some(info) = pos_info.filter(|info| info.quest_id != 0) else {
        return Ok(None);
    };

    let quest = QuestId(info.quest_id);
    let point_id = PointId(info.point_id);
    let placed = quest_enter_point(world, player, quest, point_id)
        .filter(|point| point.dungeon_id == dungeon_id)
        .and_then(|point| place_in_dungeon(world, quest, point));
    if placed.is_none() {
        debug!("quest {quest} names no live point {point_id} into dungeon {dungeon_id}");
        return Err(Retcode::FAIL);
    }

    Ok(placed)
}

/// Where a dungeon page's button enters: at the running step's spot.
///
/// The client sets `is_continue` on every page, so no such step means the born point.
fn story_arrival(world: &World, player: Entity, dungeon_id: DungeonId) -> Option<QuestArrival> {
    let scripts = world.get_resource::<QuestScripts>()?;
    let book = world.get::<QuestBook>(player)?;
    let progress = |main| progress_of(world, player, main);
    let (step, point) = scripts.story_point(book, dungeon_id, progress)?;

    place_story_point(world, step, point)
}

/// Where a run starts over: the running step's spot, else the furthest one of the step it was for.
///
/// Such a step may end as the player arrives, while its main still moves on to the next spot.
fn story_of_run(world: &World, scene: Entity) -> Option<(Vec3, Vec3)> {
    let run = world.get::<DungeonScene>(scene)?;
    let player = world.resource::<PlayerIndex>().get(run.creator)?;
    if let Some(running) = story_arrival(world, player, run.def.id) {
        return Some((running.placed.pos, running.placed.rot));
    }

    let step = world.get::<EnteredForStep>(scene)?.0;
    let data = &world.resource::<GameData>().0;
    let main = data.quest().subs.get(step)?.main;
    let scripts = world.get_resource::<QuestScripts>()?;
    let progress = progress_of(world, player, main);
    let point = scripts.point_into(main, step, run.def.id, progress)?;
    let placed = place_story_point(world, step, point)?.placed;

    Some((placed.pos, placed.rot))
}

/// How far a main got, by the global var its steps count in.
fn progress_of(world: &World, player: Entity, main: MainQuestId) -> Option<i32> {
    let var = world.resource::<GameData>().0.quest().progress_var(main)?;

    Some(quest_global_var(world, player, var))
}

fn place_story_point(
    world: &World,
    step: QuestId,
    point: &EnterDungeonPointScript,
) -> Option<QuestArrival> {
    let placed = place_in_dungeon(world, step, point);
    if placed.is_none() {
        warn!(
            "the story's spot {} in dungeon {} has no place",
            point.pos, point.dungeon_id
        );
    }

    placed
}

/// Where the fallen get up while a step with a revive spot of its own runs.
fn step_revive(world: &World, player: Entity, dungeon_id: DungeonId) -> Option<StoryRevive> {
    let scripts = world.get_resource::<QuestScripts>()?;
    let book = world.get::<QuestBook>(player)?;
    let Placement { pos, rot } = scripts.revive_spot(book, dungeon_id)?;

    Some(StoryRevive { pos, rot })
}

fn quest_enter_point(
    world: &World,
    player: Entity,
    quest: QuestId,
    point_id: PointId,
) -> Option<&EnterDungeonPointScript> {
    let data = &world.resource::<GameData>().0;
    let main = data.quest().subs.get(quest)?.main;
    if parent_state(world, player, main) != Some(ParentQuestState::None) {
        return None;
    }

    let scripts = world.get_resource::<QuestScripts>()?;

    scripts.enter_dungeon_point(main, quest, point_id)
}

fn place_in_dungeon(
    world: &World,
    step: QuestId,
    point: &EnterDungeonPointScript,
) -> Option<QuestArrival> {
    let data = &world.resource::<GameData>().0;
    let scene_id = data.dungeon().dungeons.get(point.dungeon_id)?.scene_id;

    let placed = point.place(scene_id, |scene_id, name| {
        let dummy = dummy_point(world, scene_id, name)?;
        Some(Placement { pos: dummy.pos, rot: dummy.rot })
    })?;

    Some(QuestArrival {
        step,
        scene_id,
        placed,
        set_revive_point: point.set_revive_point,
    })
}

/// Enters the player, or the whole candidate team, which then disbands without a notify.
fn enter_checked(
    world: &mut World,
    player: Entity,
    mut plan: EnterPlan,
    lead: EntryLead,
) -> Result<Entity, Retcode> {
    dungeon_records::check_enter(world, player, plan.dungeon_id).map_err(|code| Retcode(code.0))?;
    // Checks the lone requester first: a guest gets plot-in-MP before `MP_IN_MP_MODE`.
    check_enter_led(world, &plan, lead).map_err(|error| error.retcode())?;

    let team =
        candidate::team_players(world, player, plan.dungeon_id).map_err(|code| Retcode(code.0))?;
    if let Some(players) = &team {
        plan.players.clone_from(players);
    }

    let dungeon_id = plan.dungeon_id;
    let scene = enter_led(world, plan, lead).map_err(|error| error.retcode())?;
    if team.is_some() {
        let chosen = candidate::chosen_avatars(world);
        candidate::disband_entered(world);
        lock_chosen(world, dungeon_id, chosen);
    }

    Ok(scene)
}

/// Runtime only, on the player: the seam fielded its candidate team picks through the quest lock.
#[derive(Component)]
struct CandidateTeamLocked;

/// Fields each entering member's picks through the quest lock, as a scene team would.
fn lock_chosen(world: &mut World, dungeon_id: DungeonId, chosen: BTreeMap<Uid, Vec<Guid>>) {
    for (uid, guids) in chosen {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };

        let entering = world
            .get::<Entering>(player)
            .is_some_and(|entering| entering.dest.dungeon == Some(dungeon_id));

        // A quest's own lock is left alone, as the tower does.
        if !entering || lock::is_locked(world, player) {
            continue;
        }

        match lock::lock_guids(world, player, &guids) {
            Ok(()) => {
                world.entity_mut(player).insert(CandidateTeamLocked);
            }
            Err(retcode) => {
                warn!("{uid} enters dungeon {dungeon_id} with their own team: {retcode:?}");
            }
        }
    }
}

fn dungeon_left(world: &mut World, left: &DungeonLeft) {
    let Some(player) = world.resource::<PlayerIndex>().get(left.uid) else {
        return;
    };

    // The dungeon fielded its own team, so the world's co-op team stays as it was.
    let locked = world.entity_mut(player).take::<CandidateTeamLocked>();
    if locked.is_some() {
        lock::unlock_without_sync(world, player);
    }
}

/// An activity's start entered like a lone request, its picks and monster level on the scene.
#[cfg(feature = "feature-activity")]
pub(crate) fn enter_activity_dungeon(
    world: &mut World,
    player: Entity,
    start: DungeonStart,
    point_id: PointId,
) -> Result<Entity, Retcode> {
    let plan = plan_from(world, player, start.dungeon_id, point_id);
    let joined = instance_running(world, start.dungeon_id);
    let scene = enter_checked(world, player, plan, EntryLead::Owner)?;
    if !joined {
        add_pick_level_configs(world, scene, &start.context);
    }

    attach_start(world, player, scene, start);

    Ok(scene)
}

/// Enters a matched team: a new instance takes the matched team as its own.
#[cfg(feature = "feature-activity")]
pub(crate) fn enter_matched_dungeon(
    world: &mut World,
    player: Entity,
    start: DungeonStart,
    team: std::collections::BTreeSet<Uid>,
) -> Result<Entity, Retcode> {
    let plan = plan_from(world, player, start.dungeon_id, PointId(0));
    let joined = instance_running(world, start.dungeon_id);
    let scene = enter_checked(world, player, plan, EntryLead::Owner)?;
    if !joined {
        add_pick_level_configs(world, scene, &start.context);
        if let Some(mut dungeon) = world.get_mut::<DungeonScene>(scene) {
            dungeon.team = team;
        }
    }

    attach_start(world, player, scene, start);

    Ok(scene)
}

/// An entry joins the instance its dungeon's scene already runs, as `enter_led` does.
#[cfg(feature = "feature-activity")]
fn instance_running(world: &World, dungeon_id: DungeonId) -> bool {
    use open_shen_world_scene::scene::scene_entity;

    let data = &world.resource::<GameData>().0;

    data.dungeon()
        .dungeons
        .get(dungeon_id)
        .and_then(|row| scene_entity(world, row.scene_id))
        .is_some_and(|scene| world.get::<DungeonScene>(scene).is_some())
}

/// The start's picks and monster level on the entered scene, the entry recorded.
#[cfg(feature = "feature-activity")]
pub(crate) fn attach_start(world: &mut World, player: Entity, scene: Entity, start: DungeonStart) {
    #[cfg(feature = "world-play")]
    if let ActivityDungeon::CharAmusement { stage_id } = start.context {
        use open_shen_world_play::multistage::char_amusement::insert_context;
        if !insert_context(world, scene, stage_id) {
            tracing::warn!("char amusement stage {stage_id} has no context, its play starts empty");
        }
    }

    #[cfg(feature = "world-play")]
    if let ActivityDungeon::IrodoriChess { level_id, is_hard_map, card_ids } = &start.context {
        use open_shen_world_play::multistage::irodori_chess::IrodoriChessContext;
        let context = IrodoriChessContext {
            card_ids: card_ids.clone(),
            level_id: *level_id,
            is_hard_map: *is_hard_map,
        };
        world.entity_mut(scene).insert(context);
    }

    open_shen_feature_activity::dungeon_context::entered(world, player, &start.context);

    let mut held = world.entity_mut(scene);
    held.insert(start.context);
    if let Some(level) = start.revise_level {
        held.insert(open_shen_world_gadget::SceneReviseLevel(level));
    }
}

/// Adds the level configs of each pick the effigy and slab loop contexts name.
#[cfg(feature = "feature-activity")]
fn add_pick_level_configs(world: &mut World, scene: Entity, context: &ActivityDungeon) {
    use open_shen_feature_activity::dungeon_context::level_config_ids;
    use open_shen_world_dungeon::instance::level_config::add_level_configs;

    let data = world.resource::<GameData>().0.clone();
    let Some(tables) = data.try_activity() else {
        return;
    };

    for id in level_config_ids(tables, context) {
        add_level_configs(world, scene, id);
    }
}

/// GM `DUNGEON <id>`: point 0, so no entrance check.
///
/// Leaving returns where they stood.
pub(crate) fn enter_by_gm(
    world: &mut World,
    player: Entity,
    dungeon_id: DungeonId,
) -> Result<(), Retcode> {
    let plan = plan_from(world, player, dungeon_id, PointId(0));
    enter_checked(world, player, plan, EntryLead::Owner).map(|_| ())
}

fn enter_dungeon(world: &mut World, intent: EnterDungeon) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        debug!(
            "{} left the world before entering dungeon {}",
            intent.uid, intent.dungeon_id
        );
        return;
    };

    // A reset in place keeps the last duel's state on the client. A co-op table can only be reset.
    if current_dungeon(world, player) == Some(intent.dungeon_id) {
        let entered = enter_again(world, player).or_else(|error| {
            debug!("{} resets its table in place: {error}", intent.uid);
            restart(world, player, RestartReason::Reenter)
        });
        if let Err(error) = entered {
            debug!(
                "{} cannot enter dungeon {} again: {error}",
                intent.uid, intent.dungeon_id
            );
        }
        return;
    }

    let plan = plan_from(world, player, intent.dungeon_id, intent.point_id);
    let kind = dungeon_kind(world, intent.dungeon_id);
    let lead = kind.as_ref().map_or(EntryLead::Owner, intent_lead);
    if let Err(retcode) = enter_checked(world, player, plan, lead) {
        debug!(
            "{} cannot enter dungeon {}: {retcode:?}",
            intent.uid, intent.dungeon_id
        );
    }
}

fn dungeon_kind(world: &World, dungeon_id: DungeonId) -> Option<DungeonKind> {
    let data = &world.resource::<GameData>().0;
    let row = data.dungeon().dungeons.get(dungeon_id)?;

    Some(DungeonKind::from_name(&row.dungeon_type))
}

/// Only a card game dungeon lets a co-op guest take the duel table.
fn intent_lead(kind: &DungeonKind) -> EntryLead {
    if kind.is_card_game() {
        EntryLead::AnyPlayer
    } else {
        EntryLead::Owner
    }
}

fn current_dungeon(world: &World, player: Entity) -> Option<DungeonId> {
    let scene = dungeon_of(world, player)?;
    world
        .get::<DungeonScene>(scene)
        .map(|instance| instance.def.id)
}

/// The owner's stored state, so only in the player's own world.
fn reset_persistent_dungeon(world: &mut World, intent: ResetPersistentDungeon) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    reset_scene(world, player, intent.scene_id);
}

fn set_dungeon_exit_point(world: &mut World, intent: SetDungeonExitPoint) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let exit = (intent.scene_id, intent.point_id);
    if let Err(error) = set_exit_point(world, player, intent.dungeon_id, exit) {
        warn!("{intent:?} refused: {error}");
    }
}

/// A quest lends a dungeon's own team only while the player is in it.
fn end_lent_team(world: &mut World, left: &DungeonLeft) {
    if let Some(player) = world.resource::<PlayerIndex>().get(left.uid) {
        end_dungeon_loan(world, player, left.dungeon_id);
    }
}

/// A finished sub quest feeds only its player's own dungeon.
fn quest_finished(world: &mut World, event: &QuestStateChanged) {
    if event.state != QuestState::Finished {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    pass_input(world, player, PassInput::QuestFinished(event.quest_id));
}

/// Notifies every member of the candidate team.
fn candidate_team_changed(world: &mut World, _: &CandidateTeamChanged) {
    let team = world.resource::<CandidateTeam>();
    let Some(dungeon_id) = team.dungeon_id else {
        return;
    };

    let notify = candidate_team_notify(world, team, dungeon_id);
    let uids = team.members.iter().map(|member| member.uid).collect();
    send(world, Recipient::Players(uids), notify);
}

/// An empty slot has no avatar info.
fn candidate_team_notify(
    world: &World,
    team: &CandidateTeam,
    dungeon_id: DungeonId,
) -> DungeonCandidateTeamInfoNotify {
    let mut notify = DungeonCandidateTeamInfoNotify {
        dungeon_id: dungeon_id.0,
        match_type: MATCH_TYPE_REQUEST,
        ..DungeonCandidateTeamInfoNotify::default()
    };

    let guids = world.resource::<GuidIndex>();
    for member in &team.members {
        let state = match member.state {
            MemberState::Idle => DungeonCandidateTeamPlayerState::IDLE,
            MemberState::ChangingAvatar => DungeonCandidateTeamPlayerState::CHANGING_AVATAR,
            MemberState::Ready => DungeonCandidateTeamPlayerState::READY,
        };

        notify.player_state_map.insert(member.uid.0, state);
        if member.state == MemberState::Ready {
            notify.ready_player_uid.push(member.uid.0);
        }

        for slot in &member.avatars {
            let avatar = slot.and_then(|guid| guids.get(guid));
            notify.avatar_list.push(DungeonCandidateTeamAvatar {
                avatar_info: avatar.and_then(|avatar| avatar_info(world, avatar)),
                player_uid: member.uid.0,
                ..DungeonCandidateTeamAvatar::default()
            });
        }
    }

    notify
}

/// The `DungeonResult` the client reads: 1 succeeded, 2 failed, 3 cancelled.
const fn result_code(outcome: DungeonOutcome) -> u32 {
    match outcome {
        DungeonOutcome::Success => 1,
        DungeonOutcome::Fail(_) => 2,
        DungeonOutcome::Cancel => 3,
    }
}

/// Settles each player's records and first pass, sends the notify, then triggers the combat end.
fn dungeon_settled(world: &mut World, settled: &DungeonSettled) {
    record_settle(world, settled);

    let uids: Vec<Uid> = settled.players.iter().map(|player| player.uid).collect();
    if !uids.is_empty() {
        send_settle_notify(world, settled, uids.clone());
    }

    for uid in uids {
        if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
            combat_end::trigger(world, player, CombatEnd::DungeonSettle);
        }
    }
}

fn record_settle(world: &mut World, settled: &DungeonSettled) {
    let mode = match world.get::<DungeonScene>(settled.scene) {
        Some(instance) if instance.multi_player => RunMode::Multi,
        _ => RunMode::Single,
    };

    let outcome = match settled.result.outcome {
        DungeonOutcome::Success => dungeon_records::DungeonOutcome::Success,
        DungeonOutcome::Fail(_) => dungeon_records::DungeonOutcome::Fail,
        DungeonOutcome::Cancel => dungeon_records::DungeonOutcome::Cancel,
    };

    for player_settle in &settled.players {
        let Some(player) = world.resource::<PlayerIndex>().get(player_settle.uid) else {
            continue;
        };
        dungeon_records::settle(world, player, settled.dungeon_id, outcome, mode);
    }
}

/// The first feature that has a play detail for the dungeon fills it.
fn send_settle_notify(world: &mut World, settled: &DungeonSettled, uids: Vec<Uid>) {
    let mut notify = settle_notify(settled);
    notify.strengthen_point_data_map = settle_strengthen_points(world, settled);

    #[cfg(feature = "feature-tower")]
    {
        notify.detail = tower::settle_detail(world, settled);
    }

    #[cfg(feature = "feature-activity")]
    if notify.detail.is_none() {
        notify.detail = super::activity::trial_avatar::settle_detail(world, settled);
    }

    #[cfg(feature = "feature-activity")]
    if notify.detail.is_none() {
        notify.detail = super::activity::dungeon::settle_detail(world, settled);
    }

    #[cfg(feature = "feature-activity")]
    if notify.detail.is_none() {
        notify.detail = super::activity::roguelike::settle_detail(world, settled);
    }

    #[cfg(feature = "feature-role-combat")]
    if notify.detail.is_none() {
        notify.detail = super::role_combat::settle_detail(world, settled);
    }

    send(world, Recipient::Players(uids), notify);
}

/// Relaxes dungeon time for 7.2's maze time items, which are used on gain.
fn item_used(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemUsed { item, count } = event.kind else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };

    for (play_type, seconds) in cond_time_relaxes(&row.item_use, count) {
        if let Err(error) = relax_time(world, event.player, play_type, seconds) {
            debug!(
                "item {item} relaxed no dungeon time for {}: {error}",
                event.uid
            );
        }
    }
}

/// `["1", "20"]`: the play type (0 any), then the seconds each use adds.
///
/// Unreadable lines are skipped.
fn cond_time_relaxes(item_uses: &[ItemUse], count: u32) -> Vec<(u32, u32)> {
    let mut relaxes = Vec::new();
    for item_use in item_uses {
        if item_use.use_op != ItemUseOp::AddDungeonCondTime {
            continue;
        }
        let param = |slot: usize| item_use.use_param.get(slot)?.parse::<u32>().ok();
        if let (Some(play_type), Some(seconds)) = (param(0), param(1)) {
            relaxes.push((play_type, seconds.saturating_mul(count)));
        }
    }

    relaxes
}

/// The strengthen advice for a lone player's run that was not won.
fn settle_strengthen_points(
    world: &World,
    settled: &DungeonSettled,
) -> BTreeMap<u32, StrengthenPointData> {
    if settled.result.outcome == DungeonOutcome::Success {
        return BTreeMap::new();
    }
    let [lone] = settled.players.as_slice() else {
        return BTreeMap::new();
    };

    team_strengthen_points(world, settled.scene, lone.uid, settled.dungeon_id)
}

/// The hook behind the all-dead prompt and a failed challenge.
///
/// Empty outside a dungeon.
fn scene_strengthen_points(
    world: &World,
    scene: Entity,
    uid: Uid,
) -> BTreeMap<u32, StrengthenPointData> {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return BTreeMap::new();
    };
    team_strengthen_points(world, scene, uid, instance.def.id)
}

/// A tower run's teams, none in co-op, else the player's field team.
fn team_strengthen_points(
    world: &World,
    scene: Entity,
    uid: Uid,
    dungeon_id: DungeonId,
) -> BTreeMap<u32, StrengthenPointData> {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return BTreeMap::new();
    };

    let avatars: Vec<Entity> = if let Some(run) = world.get::<TowerRun>(scene) {
        let guids = run.teams.iter().flatten();
        guids
            .filter_map(|guid| avatar::by_guid_with_trials(world, player, *guid))
            .collect()
    } else if WorldFacts::of(world, player).in_mp() {
        return BTreeMap::new();
    } else if let Some(team) = world.get::<ActiveTeam>(player) {
        team.avatars.clone()
    } else {
        return BTreeMap::new();
    };

    avatar::strengthen_point_data(world, dungeon_id, &avatars)
}

/// Feature hooks add play details.
///
/// Every player's show matches, the stats being instance-wide.
fn settle_notify(settled: &DungeonSettled) -> DungeonSettleNotify {
    let result = &settled.result;
    let shows = settled
        .players
        .first()
        .map(|player| settle_shows(&player.stats));

    DungeonSettleNotify {
        dungeon_id: settled.dungeon_id.0,
        is_success: result.outcome == DungeonOutcome::Success,
        result: result_code(result.outcome),
        close_time: u32::try_from(result.close_at.0 / 1000).unwrap_or(u32::MAX),
        use_time: u32::try_from(result.use_time.as_secs()).unwrap_or(u32::MAX),
        create_player_uid: result.creator.0,
        fail_cond_list: result.fail_conds.clone(),
        settle_show: shows.unwrap_or_default(),
        ..DungeonSettleNotify::default()
    }
}

/// One value per show, a chest count followed by a 0.
fn settle_shows(stats: &PlayerStats) -> BTreeMap<u32, ParamList> {
    let mut shows = BTreeMap::new();
    for &(show, value) in &stats.settle_show {
        let mut param_list = vec![value];
        if show == SettleShow::OpenChestCount {
            param_list.push(0);
        }

        let params = ParamList { param_list, ..ParamList::default() };
        shows.insert(show.code(), params);
    }

    shows
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_player_core::avatar::mirror::{MirrorAvatar, SnapshotKind};
    use open_shen_player_core::avatar::{AvatarDepots, DepotState};
    use open_shen_player_core::dungeon_records::DungeonRecords;
    use open_shen_player_core::item::{BagLimits, count};
    use open_shen_player_quest::QuestScripts;
    use open_shen_player_quest::scripts::{
        EnterDungeonPointScript, ParentQuestScript, QuestScript,
    };
    use open_shen_player_quest::state::{ParentQuest, ParentQuestState};
    use open_shen_proto::Command;
    use open_shen_proto::game::ServerCombatEndNotify;
    use open_shen_resources::{
        DropTables, DungeonRow, DungeonTables, ItemTables, MainQuestRow, MaterialRow,
        PinballLevelRow, QuestTables, ResourcePack, RewardRow, ScenePoint, ScenePointKind,
        ScenePoints, SceneRow, SceneTables, StrengthenBasePointRow, StrengthenBaseScore,
        StrengthenPointRow, StrengthenPointType, SubQuestRow, Table, WeaponTables,
    };
    use open_shen_types::{
        ItemCount, ItemId, ItemType, MainQuestId, RewardId, SceneType, SkillDepotId, SkillId,
        UnixMillis,
    };
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_dungeon::enter::candidate::CandidateMember;
    use open_shen_world_dungeon::{
        DungeonDef, DungeonPhase, FailReason, PassCond, PassLogic, PassRule, PassTracker,
        PlayerSettle, PlayerStats, SettleResult, TowerLevelPlan,
    };
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::scene::{DummyPoint, SceneDummyPoints};

    use super::*;

    const DUNGEON: DungeonId = DungeonId(4044);
    const PLOT: DungeonId = DungeonId(4045);
    const DUNGEON_SCENE: SceneId = SceneId(20_007);
    const ORE: ItemId = ItemId(104_011);
    const FIRST_PASS: RewardId = RewardId(9_000_000);
    const OWNER: Uid = Uid(1);
    const GUEST: Uid = Uid(2);
    const PASS_QUEST: QuestId = QuestId(30_610);

    #[test]
    fn a_cond_time_item_relaxes_its_seconds_times_the_count() {
        let item_use = |use_op, params: &[&str]| ItemUse {
            use_op,
            use_param: params.iter().map(|param| (*param).to_owned()).collect(),
        };
        let uses = [
            item_use(ItemUseOp::AddDungeonCondTime, &["1", "20", "", "", ""]),
            item_use(ItemUseOp::AddItem, &["106", "60"]),
            item_use(ItemUseOp::AddDungeonCondTime, &["0", ""]),
            item_use(ItemUseOp::AddDungeonCondTime, &["0", "15"]),
        ];

        assert_eq!(cond_time_relaxes(&uses, 3), [(1, 60), (0, 45)]);
    }

    fn world() -> World {
        world_with(pack())
    }

    fn pack() -> ResourcePack {
        let mut pack = ResourcePack::for_tests("7.2.0");
        let row = DungeonRow {
            id: DUNGEON,
            scene_id: DUNGEON_SCENE,
            first_pass_reward_preview_id: FIRST_PASS,
            ..DungeonRow::default()
        };

        let plot = DungeonRow {
            id: PLOT,
            scene_id: DUNGEON_SCENE,
            dungeon_type: "DUNGEON_PLOT".to_owned(),
            ..DungeonRow::default()
        };

        let base = StrengthenBasePointRow {
            dungeon_id: DUNGEON,
            base_scores: vec![StrengthenBaseScore {
                strengthen_point_type: StrengthenPointType::Talent,
                base_score: 6000,
            }],
        };

        let talent = StrengthenPointRow {
            strengthen_point_type: StrengthenPointType::Talent,
            rank_level: 0,
            level: 6,
            point: 700,
        };

        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", vec![row, plot]).unwrap(),
            strengthen_bases: Table::from_rows("bases", vec![base]).unwrap(),
            strengthen_points: Table::from_rows("points", vec![talent]).unwrap(),
            ..DungeonTables::default()
        });

        let scene = SceneRow {
            id: DUNGEON_SCENE,
            scene_type: SceneType::Dungeon,
            ..SceneRow::default()
        };

        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", vec![scene]).unwrap(),
            ..SceneTables::default()
        });

        let ore = MaterialRow {
            id: ORE,
            item_type: ItemType::Material,
            stack_limit: 9999,
            ..MaterialRow::default()
        };

        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![ore]).unwrap(),
            ..ItemTables::default()
        });

        let reward = RewardRow {
            reward_id: FIRST_PASS,
            reward_item_list: vec![ItemCount { item: ORE, count: 3 }],
        };

        pack.set_weapon(WeaponTables::default());
        pack.set_drops(DropTables {
            rewards: Table::from_rows("rewards", vec![reward]).unwrap(),
            ..DropTables::default()
        });

        pack
    }

    fn world_with(pack: ResourcePack) -> World {
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        world.insert_resource(BagLimits::default());
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        for uid in [OWNER, GUEST] {
            spawn_player(&mut world, uid).unwrap();
        }

        world
    }

    fn settled(world: &mut World, multi_player: bool) -> DungeonSettled {
        let def = DungeonDef::resolve(world.resource::<GameData>(), DUNGEON).unwrap();
        let mut instance = DungeonScene::new(def, OWNER, None);
        instance.multi_player = multi_player;
        let scene = world.spawn(instance).id();
        let players = if multi_player {
            vec![OWNER, GUEST]
        } else {
            vec![OWNER]
        };

        DungeonSettled {
            scene,
            dungeon_id: DUNGEON,
            result: SettleResult {
                outcome: DungeonOutcome::Success,
                use_time: Duration::from_secs(60),
                close_at: UnixMillis(0),
                creator: OWNER,
                fail_conds: Vec::new(),
            },
            players: players
                .into_iter()
                .map(|uid| PlayerSettle { uid, stats: PlayerStats::default() })
                .collect(),
        }
    }

    fn player(world: &World, uid: Uid) -> Entity {
        world.resource::<PlayerIndex>().get(uid).unwrap()
    }

    fn daily(world: &World, uid: Uid) -> Option<u32> {
        let records = world.get::<DungeonRecords>(player(world, uid))?;
        records.daily.get(&DUNGEON).copied()
    }

    #[test]
    fn every_settled_player_gets_the_dungeon_settle_combat_end_after_the_notify() {
        let mut world = world();
        let settled = settled(&mut world, true);

        dungeon_settled(&mut world, &settled);

        let sent = world.resource_mut::<Outbox>().take();
        let kinds: Vec<_> = sent.iter().map(|out| out.packet.kind()).collect();
        let settle_kind = DungeonSettleNotify::KIND;
        let combat_end_kind = ServerCombatEndNotify::KIND;
        assert_eq!(kinds, [settle_kind, combat_end_kind, combat_end_kind]);
        let ends: Vec<_> = sent
            .into_iter()
            .skip(1)
            .map(|out| {
                let notify = ServerCombatEndNotify::try_from(out.packet).unwrap();
                (out.to, notify.combat_end_type_list)
            })
            .collect();
        let settle_end = vec![CombatEnd::DungeonSettle.code()];
        let expected = [
            (Recipient::Player(OWNER), settle_end.clone()),
            (Recipient::Player(GUEST), settle_end),
        ];
        assert_eq!(ends, expected);
    }

    /// Three skills at 6: 2100 talent points.
    fn six_skill_depots() -> AvatarDepots {
        let state = DepotState {
            skill_levels: [(SkillId(1), 6), (SkillId(2), 6), (SkillId(3), 6)].into(),
            ..DepotState::default()
        };
        AvatarDepots {
            current: SkillDepotId(2101),
            depots: [(SkillDepotId(2101), state)].into(),
        }
    }

    /// A one-avatar active team for `OWNER`, its three skills at 6.
    fn field_owner_team(world: &mut World) {
        let avatar = world.spawn(six_skill_depots()).id();
        let team = ActiveTeam { avatars: vec![avatar], current: avatar };
        let owner = player(world, OWNER);
        world.entity_mut(owner).insert(team);
    }

    fn sent_advice(world: &mut World) -> Vec<Vec<(u32, u32, u32)>> {
        let sent = world.resource_mut::<Outbox>().take();
        let settles = sent
            .into_iter()
            .filter_map(|out| DungeonSettleNotify::try_from(out.packet).ok());
        let advice = settles.map(|notify| {
            let map = notify.strengthen_point_data_map.into_iter();
            map.map(|(point_type, point)| (point_type, point.base_point, point.cur_point))
                .collect()
        });

        advice.collect()
    }

    #[test]
    fn only_a_failed_settle_carries_the_teams_strengthen_points() {
        let mut world = world();
        field_owner_team(&mut world);

        let mut failed = settled(&mut world, false);
        failed.result.outcome = DungeonOutcome::Fail(FailReason::TimeOut);
        dungeon_settled(&mut world, &failed);
        let won = settled(&mut world, false);
        dungeon_settled(&mut world, &won);

        assert_eq!(sent_advice(&mut world), [vec![(4, 6000, 2100)], vec![]]);
    }

    #[test]
    fn a_failed_co_op_settle_carries_no_strengthen_points() {
        let mut world = world();
        field_owner_team(&mut world);

        let mut failed = settled(&mut world, true);
        failed.result.outcome = DungeonOutcome::Fail(FailReason::AllDead);
        dungeon_settled(&mut world, &failed);

        assert_eq!(sent_advice(&mut world), [Vec::new()]);
    }

    #[test]
    fn a_lone_failed_settle_in_a_multiplayer_world_carries_no_strengthen_points() {
        let mut world = world();
        field_owner_team(&mut world);
        let facts = WorldFacts { players: 2, ..WorldFacts::default() };
        let owner = player(&world, OWNER);
        world.entity_mut(owner).insert(facts);

        let mut failed = settled(&mut world, false);
        failed.result.outcome = DungeonOutcome::Fail(FailReason::AllDead);
        dungeon_settled(&mut world, &failed);

        assert_eq!(sent_advice(&mut world), [Vec::new()]);
    }

    #[test]
    fn a_lone_failed_settle_without_a_team_carries_no_strengthen_points() {
        let mut world = world();

        let mut failed = settled(&mut world, false);
        failed.result.outcome = DungeonOutcome::Fail(FailReason::AllDead);
        dungeon_settled(&mut world, &failed);

        assert_eq!(sent_advice(&mut world), [Vec::new()]);
    }

    /// An `OWNER` mirror at `guid`, its three skills at 6.
    fn owner_mirror(world: &mut World, guid: Guid) {
        let owner = player(world, OWNER);
        let mirror = MirrorAvatar { kind: SnapshotKind::ROGUE_ACTIVITY, source: guid };
        let avatar = spawn_object(world, owner, guid).unwrap();
        world
            .entity_mut(avatar)
            .insert((mirror, six_skill_depots()));
    }

    fn tower_run(teams: Vec<Vec<Guid>>) -> TowerRun {
        let plan = TowerLevelPlan {
            attempt: 1,
            dungeon_id: DUNGEON,
            floor_id: 1001,
            level_index: 1,
            entry_point: None,
            buffs: Vec::new(),
            stars: Vec::new(),
            monster_level: 0,
            teams,
            monthly_level_config_id: 0,
            floor_level_config_id: 0,
        };
        TowerRun::new(OWNER, plan)
    }

    #[test]
    fn a_failed_tower_level_sums_both_halves_of_its_run() {
        let mut world = world();
        field_owner_team(&mut world);
        let (first, second) = (Guid::new(OWNER, 11), Guid::new(OWNER, 12));
        owner_mirror(&mut world, first);
        owner_mirror(&mut world, second);

        let mut failed = settled(&mut world, false);
        let run = tower_run(vec![vec![first], vec![second]]);
        world.entity_mut(failed.scene).insert(run);
        failed.result.outcome = DungeonOutcome::Fail(FailReason::TimeOut);
        dungeon_settled(&mut world, &failed);

        assert_eq!(sent_advice(&mut world), [vec![(4, 6000, 4200)]]);
    }

    /// `OWNER` stands in `DUNGEON`, entered at `entry_point`.
    fn inside(world: &mut World, entry_point: Option<(SceneId, PointId)>) -> Entity {
        let def = DungeonDef::resolve(world.resource::<GameData>(), DUNGEON).unwrap();
        let mut instance = DungeonScene::new(def, OWNER, None);
        instance.entry_point = entry_point;
        let scene = world.spawn(instance).id();
        let owner = player(world, OWNER);
        world.entity_mut(owner).insert(ScenePresence {
            scene,
            scene_id: DUNGEON_SCENE,
            kind: SceneKind::Dungeon,
        });

        owner
    }

    #[test]
    fn an_entry_from_inside_a_dungeon_looks_for_its_entrance_outside() {
        let mut world = world();
        let req = PlayerEnterDungeonReq {
            point_id: 185,
            dungeon_id: 102,
            ..Default::default()
        };

        let owner = inside(&mut world, Some((SceneId(5), PointId(1))));
        let entered_there = entry_scenes(&world, owner, &req).unwrap();
        let owner = inside(&mut world, None);
        let entered_nowhere = entry_scenes(&world, owner, &req).unwrap();

        assert_eq!(entered_there, [DUNGEON_SCENE, SceneId(5), MAIN_WORLD_SCENE]);
        assert_eq!(entered_nowhere, [DUNGEON_SCENE, MAIN_WORLD_SCENE]);
    }

    #[test]
    fn the_strengthen_hook_reads_the_dungeon_off_its_scene() {
        let mut world = world();
        field_owner_team(&mut world);
        let settled = settled(&mut world, false);
        let outside = world.spawn_empty().id();

        let points = |scene| {
            let map = scene_strengthen_points(&world, scene, OWNER).into_iter();
            map.map(|(kind, point)| (kind, point.base_point, point.cur_point))
                .collect::<Vec<_>>()
        };

        assert_eq!(points(settled.scene), [(4, 6000, 2100)]);
        assert_eq!(points(outside), []);
    }

    #[test]
    fn the_settle_notify_carries_the_rows_settle_shows_by_type() {
        let mut world = world();
        let mut settled = settled(&mut world, true);
        let shows = vec![
            (SettleShow::TimeCost, 42),
            (SettleShow::OpenChestCount, 3),
            (SettleShow::KillMonsterCount, 7),
        ];
        for player in &mut settled.players {
            player.stats.settle_show.clone_from(&shows);
        }

        let notify = settle_notify(&settled);

        let shown: Vec<_> = notify
            .settle_show
            .into_iter()
            .map(|(key, params)| (key, params.param_list))
            .collect();
        assert_eq!(shown, [(1, vec![42]), (2, vec![3, 0]), (3, vec![7])]);
    }

    #[test]
    fn a_settled_dungeon_grants_rewards_once_per_player() {
        let mut world = world();

        for _ in 0..2 {
            let settled = settled(&mut world, false);
            dungeon_settled(&mut world, &settled);
        }

        assert_eq!(count(&world, player(&world, OWNER), ORE), 3);
        assert_eq!(daily(&world, OWNER), Some(2));
    }

    fn owned_by(world: &mut World, uid: Uid) {
        let owner = WorldOwner { uid, kind: WorldKind::Big };
        world.insert_resource(owner);
    }

    #[test]
    fn a_guest_entering_while_the_host_has_a_team_gets_mp_in_mp_mode() {
        let mut world = world();
        owned_by(&mut world, OWNER);
        let leader = CandidateMember {
            uid: OWNER,
            avatars: Vec::new(),
            state: MemberState::Ready,
        };

        let team = CandidateTeam {
            dungeon_id: Some(DUNGEON),
            members: vec![leader],
            ..CandidateTeam::default()
        };

        world.insert_resource(team);
        let guest = player(&world, GUEST);

        let plan = plan_from(&world, guest, DUNGEON, PointId(0));
        let refused = enter_checked(&mut world, guest, plan, EntryLead::Owner);

        assert_eq!(refused, Err(Retcode::MP_IN_MP_MODE));
    }

    #[test]
    fn only_a_duel_table_entry_seats_a_guest_past_the_owner_check() {
        let kinds = ["DUNGEON_GCG", "DUNGEON_FIGHT", "DUNGEON_PLOT"];

        let leads = kinds.map(|name| intent_lead(&DungeonKind::from_name(name)));

        let expected = [EntryLead::AnyPlayer, EntryLead::Owner, EntryLead::Owner];
        assert_eq!(leads, expected);
    }

    #[test]
    fn a_guest_asking_for_a_plot_dungeon_in_co_op_gets_plot_in_mp_first() {
        let mut world = world();
        owned_by(&mut world, OWNER);
        let guest = player(&world, GUEST);

        let plan = plan_from(&world, guest, PLOT, PointId(0));
        let refused = enter_checked(&mut world, guest, plan, EntryLead::Owner);

        assert_eq!(refused, Err(Retcode::DUNGEON_CANNOT_ENTER_PLOT_IN_MP));
    }

    #[test]
    fn an_entry_from_no_scene_is_not_in_self_scene() {
        let world = world();
        let owner = player(&world, OWNER);

        let refused = entry_scenes(&world, owner, &PlayerEnterDungeonReq::default());

        assert_eq!(refused, Err(Retcode::NOT_IN_SELF_SCENE));
    }

    #[test]
    fn only_a_quest_may_name_another_scene_s_entrance() {
        let mut world = world();
        let owner = player(&world, OWNER);
        let scene = world.spawn_empty().id();
        world.entity_mut(owner).insert(ScenePresence {
            scene,
            scene_id: DUNGEON_SCENE,
            kind: SceneKind::Dungeon,
        });
        let asked = |entry_scene_id, quest| {
            let req = PlayerEnterDungeonReq {
                entry_scene_id,
                enter_pos_info: Some(pos_info(quest, 1)),
                ..PlayerEnterDungeonReq::default()
            };
            entry_scenes(&world, owner, &req)
        };

        assert_eq!(asked(3, ENTRY_QUEST), Ok(vec![SceneId(3)]));
        assert_eq!(asked(0, ENTRY_QUEST), Ok(vec![DUNGEON_SCENE]));
        assert_eq!(asked(3, QuestId(0)), Ok(vec![DUNGEON_SCENE]));
    }

    #[test]
    fn an_entry_to_a_dungeon_without_a_row_fails_before_the_existence_check() {
        let world = world();
        let owner = player(&world, OWNER);

        let refused = check_exists(&world, owner, SceneId(3), DungeonId(9999), PointId(1));

        assert_eq!(refused, Err(Retcode::FAIL));
    }

    const ENTRY_MAIN: MainQuestId = MainQuestId(14014);
    const ENTRY_QUEST: QuestId = QuestId(1_401_401);

    fn quest_entry_world(parent: Option<ParentQuestState>) -> (World, Entity) {
        let mut pack = pack();
        let sub = SubQuestRow {
            id: ENTRY_QUEST,
            main: ENTRY_MAIN,
            ..SubQuestRow::default()
        };

        let main = MainQuestRow { id: ENTRY_MAIN, ..MainQuestRow::default() };
        pack.set_quest(QuestTables::new(
            Table::from_rows("mains", vec![main]).unwrap(),
            Table::from_rows("subs", vec![sub]).unwrap(),
            Table::default(),
            Table::default(),
        ));
        let mut world = world_with(pack);

        let point = |point_id, dungeon_id, pos: &str| EnterDungeonPointScript {
            point_id: PointId(point_id),
            dungeon_id,
            pos: pos.into(),
            set_revive_point: point_id == 2,
        };

        let script = QuestScript {
            enter_dungeon_points: vec![
                point(1, DUNGEON, "[20007_6:-6.4,-2.9,51.2,0.0,178.0,0.0]"),
                point(2, DUNGEON, "Q14014Gate"),
                point(3, PLOT, "[20007_7:1.0,2.0,3.0]"),
            ],
            ..QuestScript::default()
        };

        let share = ParentQuestScript {
            quest: [(ENTRY_QUEST, script)].into(),
            ..ParentQuestScript::default()
        };

        let (scripts, _) = QuestScripts::resolve([(ENTRY_MAIN, share)].into(), |_, _| None);
        world.insert_resource(scripts);
        let gate = DummyPoint {
            pos: Vec3::new(7.0, 8.0, 9.0),
            rot: Vec3::new(0.0, 45.0, 0.0),
        };

        let points = HashMap::from([(
            DUNGEON_SCENE,
            HashMap::from([(Arc::from("Q14014Gate"), gate)]),
        )]);
        world.insert_resource(SceneDummyPoints(Arc::new(points)));

        let owner = player(&world, OWNER);
        if let Some(state) = parent {
            let mut parent = ParentQuest::new(ENTRY_MAIN);
            parent.state = state;
            world
                .entity_mut(owner)
                .insert(QuestBook::with_parents([parent]));
        }

        (world, owner)
    }

    fn pos_info(quest_id: QuestId, point_id: u32) -> DungeonEnterPosInfo {
        DungeonEnterPosInfo {
            quest_id: quest_id.0,
            point_id,
            ..DungeonEnterPosInfo::default()
        }
    }

    #[test]
    fn a_quest_entry_lands_at_the_quest_point_of_its_live_parent() {
        let (world, owner) = quest_entry_world(Some(ParentQuestState::None));
        let arrival = |info: Option<DungeonEnterPosInfo>| {
            quest_arrival(&world, owner, DUNGEON, info.as_ref())
        };

        let placed = QuestArrival {
            step: ENTRY_QUEST,
            scene_id: DUNGEON_SCENE,
            placed: Placement {
                pos: Vec3::new(-6.4, -2.9, 51.2),
                rot: Vec3::new(0.0, 178.0, 0.0),
            },
            set_revive_point: false,
        };
        assert_eq!(arrival(Some(pos_info(ENTRY_QUEST, 1))), Ok(Some(placed)));

        let gate = QuestArrival {
            placed: Placement {
                pos: Vec3::new(7.0, 8.0, 9.0),
                rot: Vec3::new(0.0, 45.0, 0.0),
            },
            set_revive_point: true,
            ..placed
        };
        assert_eq!(arrival(Some(pos_info(ENTRY_QUEST, 2))), Ok(Some(gate)));
        assert_eq!(arrival(Some(pos_info(QuestId(0), 1))), Ok(None));
        assert_eq!(arrival(None), Ok(None));
    }

    #[test]
    fn a_quest_leads_into_its_dungeon_by_a_point_no_scene_has() {
        let asked = |parent, quest_point| {
            let (mut world, owner) = quest_entry_world(parent);
            world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
            world.insert_resource(DailyRules::default());
            world.entity_mut(owner).insert(ScenePresence {
                scene: Entity::PLACEHOLDER,
                scene_id: DUNGEON_SCENE,
                kind: SceneKind::Dungeon,
            });
            let req = PlayerEnterDungeonReq {
                point_id: 9_001,
                dungeon_id: DUNGEON.0,
                enter_pos_info: quest_point,
                ..Default::default()
            };

            asked_entrance(&world, owner, &req)
        };
        let live = Some(ParentQuestState::None);

        assert_eq!(asked(live, Some(pos_info(ENTRY_QUEST, 1))), Ok(None));
        for (parent, quest_point) in [
            (live, None),
            (live, Some(pos_info(ENTRY_QUEST, 3))),
            (live, Some(pos_info(ENTRY_QUEST, 4))),
            (
                Some(ParentQuestState::Finished),
                Some(pos_info(ENTRY_QUEST, 1)),
            ),
        ] {
            assert_eq!(asked(parent, quest_point), Err(Retcode::NOT_FOUND_CONFIG));
        }
    }

    #[test]
    fn a_quest_entry_is_refused_unless_the_live_parent_names_the_point_for_that_dungeon() {
        let (world, owner) = quest_entry_world(Some(ParentQuestState::None));
        let arrival =
            |dungeon, info: DungeonEnterPosInfo| quest_arrival(&world, owner, dungeon, Some(&info));

        assert_eq!(
            arrival(DUNGEON, pos_info(ENTRY_QUEST, 3)),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            arrival(DUNGEON, pos_info(ENTRY_QUEST, 4)),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            arrival(DUNGEON, pos_info(QuestId(1_401_402), 1)),
            Err(Retcode::FAIL)
        );
        assert_eq!(arrival(PLOT, pos_info(ENTRY_QUEST, 1)), Err(Retcode::FAIL));

        for parent in [None, Some(ParentQuestState::Finished)] {
            let (world, owner) = quest_entry_world(parent);
            let info = pos_info(ENTRY_QUEST, 1);
            let refused = quest_arrival(&world, owner, DUNGEON, Some(&info));
            assert_eq!(refused, Err(Retcode::FAIL));
        }
    }

    #[test]
    fn a_co_op_dungeon_counts_every_player_but_grants_no_first_pass() {
        let mut world = world();
        let settled = settled(&mut world, true);

        dungeon_settled(&mut world, &settled);

        for uid in [OWNER, GUEST] {
            assert_eq!(count(&world, player(&world, uid), ORE), 0, "{uid:?}");
            assert_eq!(daily(&world, uid), Some(1), "{uid:?}");
        }
    }

    /// The host and a running instance that passes on `PASS_QUEST`, over the real plugins.
    struct QuestRun {
        registry: Arc<Registry>,
        world: World,
        host: Entity,
        scene: Entity,
        outside: ScenePresence,
    }

    impl QuestRun {
        /// The host stands in the instance.
        fn new() -> Self {
            use open_shen_world_scene::kind::SceneKind;

            use crate::coop::testing::{self, HOST};
            use crate::runtime::testing::LEVEL;

            let mut registrar = Registrar::new();
            registrar.add(crate::login::plugin());
            registrar.add(crate::coop::plugin());
            registrar.add(open_shen_world_dungeon::PLUGIN);
            registrar.add(open_shen_player_quest::PLUGIN);
            registrar.add(crate::seam::PLUGIN);
            registrar.persist(LEVEL);
            let registry = Arc::new(registrar.finish().unwrap());
            let mut world = testing::world(&registry, HOST);
            let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
            let outside = *world.get::<ScenePresence>(host).unwrap();

            testing::into_dungeon(&mut world, host, DungeonKind::Plot);
            let scene = world.get::<ScenePresence>(host).unwrap().scene;
            let rule = PassRule {
                logic: PassLogic::And,
                conds: vec![PassCond::FinishQuest { quest: PASS_QUEST }],
            };

            let mut instance = world.get_mut::<DungeonScene>(scene).unwrap();
            instance.pass = PassTracker::new(rule);
            instance.phase = DungeonPhase::Running;

            Self { registry, world, host, scene, outside }
        }

        fn step_outside(&mut self) {
            self.world.entity_mut(self.host).insert(self.outside);
        }

        /// The instance's phase once the quest change settled.
        fn quest(&mut self, quest_id: QuestId, state: QuestState) -> DungeonPhase {
            let changed = QuestStateChanged { uid: crate::coop::testing::HOST, quest_id, state };
            emit(&mut self.world, changed);

            let mut react = self.registry.build_react();
            let routes = self.registry.routes();
            settle(&mut self.world, routes, &mut react, SettleLimits::default());

            self.world.get::<DungeonScene>(self.scene).unwrap().phase
        }
    }

    #[test]
    fn a_request_into_the_dungeon_the_player_is_in_succeeds_and_moves_nobody() {
        let mut run = QuestRun::new();
        let current = current_dungeon(&run.world, run.host).unwrap();
        let plan = plan_from(&run.world, run.host, current, PointId(0));

        let entered = enter_requested(&mut run.world, run.host, plan);

        assert_eq!(entered, Ok(None));
        assert!(run.world.get::<Entering>(run.host).is_none());
    }

    const AROUND: DungeonId = DungeonId(2);
    const AROUND_SCENE: SceneId = SceneId(1002);
    const BESIDE_THE_BOOTH: (Vec3, Vec3) = (Vec3::new(1669.0, 228.0, 9498.0), Vec3::ZERO);

    /// A run entered from inside `AROUND`, with the one point that leads into both dungeons.
    fn booth(pinball_levels: Vec<PinballLevelRow>) -> QuestRun {
        use open_shen_world_scene::scene::SceneLayouts;

        use crate::coop::testing::DUNGEON_SCENE;

        let mut run = QuestRun::new();
        let booth = current_dungeon(&run.world, run.host).unwrap();
        let dungeon = |id, scene_id| DungeonRow {
            id,
            scene_id,
            pass_cond: 1,
            ..DungeonRow::default()
        };
        let rows = vec![dungeon(booth, DUNGEON_SCENE), dungeon(AROUND, AROUND_SCENE)];
        let scene = |id| SceneRow {
            id,
            scene_type: SceneType::Dungeon,
            ..SceneRow::default()
        };
        let scenes = vec![scene(DUNGEON_SCENE), scene(AROUND_SCENE)];
        let entrance = ScenePoint {
            kind: ScenePointKind::DungeonEntry,
            dungeon_ids: vec![booth, AROUND],
            ..ScenePoint::default()
        };
        let points = ScenePoints { points: [(PointId(1), entrance)].into() };

        let mut pack = crate::runtime::testing::fixture_pack();
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", rows).unwrap(),
            pinball_levels: Table::from_rows("levels", pinball_levels).unwrap(),
            ..DungeonTables::default()
        });
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            points: [(DUNGEON_SCENE, points)].into(),
            ..SceneTables::default()
        });
        run.world.insert_resource(GameData(Arc::new(pack)));

        let mut layouts = (*run.world.resource::<SceneLayouts>().0).clone();
        layouts.insert(DUNGEON_SCENE, layouts[&SceneId(3)]);
        layouts.insert(AROUND_SCENE, layouts[&SceneId(3)]);
        run.world.insert_resource(SceneLayouts(Arc::new(layouts)));

        let mut instance = run.world.get_mut::<DungeonScene>(run.scene).unwrap();
        instance.quit_to = Some(Jump {
            dungeon_id: AROUND,
            arrival: Some(BESIDE_THE_BOOTH),
            entry_point: None,
        });

        run
    }

    /// As `booth`, with its game of pinball over.
    fn finished_pinball() -> QuestRun {
        let level = PinballLevelRow { level_id: 1001, dungeon_id: DungeonId(1) };
        let mut run = booth(vec![level]);
        let mut instance = run.world.get_mut::<DungeonScene>(run.scene).unwrap();
        instance.phase = DungeonPhase::Settled(DungeonOutcome::Success);

        run
    }

    /// Asks at the point of the booth's own scene, as its pages do.
    fn ask(run: &mut QuestRun, dungeon_id: DungeonId) {
        let plan = plan_from(&run.world, run.host, dungeon_id, PointId(1));
        enter_requested(&mut run.world, run.host, plan).unwrap();
    }

    fn entering(run: &QuestRun) -> (SceneId, Vec3) {
        let dest = run.world.get::<Entering>(run.host).unwrap().dest;

        (dest.scene_id, dest.pos)
    }

    #[test]
    fn a_game_of_pinball_entered_again_after_its_result_is_a_new_run() {
        let mut run = finished_pinball();

        ask(&mut run, DungeonId(1));

        let mut runs = run.world.query_filtered::<Entity, With<DungeonScene>>();
        assert_ne!(runs.single(&run.world).unwrap(), run.scene);
        assert!(run.world.get::<Entering>(run.host).is_some());
    }

    #[test]
    fn an_entry_into_the_dungeon_around_leads_back_beside_the_entrance() {
        let mut run = booth(Vec::new());

        ask(&mut run, AROUND);

        assert_eq!(entering(&run), (AROUND_SCENE, BESIDE_THE_BOOTH.0));
    }

    #[test]
    fn a_way_back_asked_before_the_next_game_is_reached_leads_to_the_same_spot() {
        let mut run = finished_pinball();

        ask(&mut run, DungeonId(1));
        ask(&mut run, AROUND);

        assert_eq!(entering(&run), (AROUND_SCENE, BESIDE_THE_BOOTH.0));
    }

    #[test]
    fn the_next_duel_at_the_table_enters_a_fresh_one_as_only_a_level_load_clears_the_last() {
        use open_shen_world_scene::scene::SceneLayouts;

        use crate::coop::testing::DUNGEON_SCENE;

        let mut run = QuestRun::new();
        let mut layouts = (*run.world.resource::<SceneLayouts>().0).clone();
        layouts.insert(DUNGEON_SCENE, layouts[&SceneId(3)]);
        run.world.insert_resource(SceneLayouts(Arc::new(layouts)));
        let current = current_dungeon(&run.world, run.host).unwrap();
        let intent = EnterDungeon {
            uid: crate::coop::testing::HOST,
            dungeon_id: current,
            point_id: PointId(0),
        };

        enter_dungeon(&mut run.world, intent);

        let mut tables = run.world.query_filtered::<Entity, With<DungeonScene>>();
        let fresh = tables.single(&run.world).unwrap();
        assert_ne!(fresh, run.scene);
        assert!(run.world.get::<Entering>(run.host).is_some());
    }

    #[test]
    fn finishing_the_pass_quest_in_its_dungeon_passes_the_dungeon() {
        let mut run = QuestRun::new();

        let phase = run.quest(PASS_QUEST, QuestState::Finished);

        assert_eq!(phase, DungeonPhase::Settled(DungeonOutcome::Success));
    }

    #[test]
    fn another_quest_or_a_failed_pass_quest_leaves_the_dungeon_running() {
        let mut run = QuestRun::new();

        let other = run.quest(QuestId(30_604), QuestState::Finished);
        let failed = run.quest(PASS_QUEST, QuestState::Failed);

        assert_eq!(
            (other, failed),
            (DungeonPhase::Running, DungeonPhase::Running)
        );
    }

    #[test]
    fn the_pass_quest_finished_outside_the_dungeon_leaves_it_running() {
        let mut run = QuestRun::new();
        run.step_outside();

        let phase = run.quest(PASS_QUEST, QuestState::Finished);

        assert_eq!(phase, DungeonPhase::Running);
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn an_activity_start_enters_its_dungeon_with_the_picks_and_level_on_the_scene() {
        use open_shen_feature_activity::ActivityDungeon;
        use open_shen_world_gadget::SceneReviseLevel;
        use open_shen_world_scene::kind::SceneKind;
        use open_shen_world_scene::scene::SceneLayouts;

        use crate::coop::testing::{self, HOST};
        use crate::runtime::testing::LEVEL;

        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(crate::coop::plugin());
        registrar.add(open_shen_world_dungeon::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let mut layouts = (*world.resource::<SceneLayouts>().0).clone();
        layouts.insert(SceneId(1001), layouts[&SceneId(3)]);
        world.insert_resource(SceneLayouts(Arc::new(layouts)));
        let context = ActivityDungeon::Effigy {
            challenge_id: 1,
            difficulty: 3,
            conditions: vec![22, 66],
        };

        let start = DungeonStart {
            dungeon_id: DungeonId(1),
            context: context.clone(),
            revise_level: Some(70),
        };

        enter_activity_dungeon(&mut world, host, start, PointId(0)).unwrap();

        let mut scenes = world.query::<(&DungeonScene, &ActivityDungeon, &SceneReviseLevel)>();
        let (instance, shown, level) = scenes.single(&world).unwrap();
        assert_eq!(instance.def.id, DungeonId(1));
        assert_eq!(*shown, context);
        assert_eq!(*level, SceneReviseLevel(70));
    }
}
