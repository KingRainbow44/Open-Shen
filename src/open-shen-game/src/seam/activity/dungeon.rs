//! Activity dungeon starts (effigy, effigy V2, slab loop, chess, mist and avatar trials), settles.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::channeller_slab::buff::{
    loop_scheme, on_loop_scene_entered,
};
use open_shen_feature_activity::activities::chess::start_chess;
use open_shen_feature_activity::activities::instable_spray;
use open_shen_feature_activity::activities::irodori::enter_irodori_chess;
use open_shen_feature_activity::activities::mist_trial::start_mist_trial;
use open_shen_feature_activity::activities::trial_avatar::start_trial_avatar;
use open_shen_feature_activity::dungeon_context::{
    ChallengeEnd, DungeonEnd, challenge_settle_detail, check_enter_activity_dungeon,
    dungeon_settle_detail, start_effigy, start_effigy_v2, start_slab_loop,
};
use open_shen_feature_activity::{ActivityDungeon, ActivityId, DungeonStart};
use open_shen_proto::game::dungeon_challenge_finish_notify::Detail as FinishDetail;
use open_shen_proto::game::dungeon_settle_notify::Detail as SettleDetail;
use open_shen_proto::game::{
    ChannellerSlabEnterLoopDungeonReq, ChannellerSlabEnterLoopDungeonRsp,
    EffigyChallengeV2EnterDungeonReq, EffigyChallengeV2EnterDungeonRsp, EnterChessDungeonReq,
    EnterChessDungeonRsp, EnterIrodoriChessDungeonReq, EnterIrodoriChessDungeonRsp,
    EnterTrialAvatarActivityDungeonReq, EnterTrialAvatarActivityDungeonRsp,
    MistTrialSelectAvatarAndEnterDungeonReq, MistTrialSelectAvatarAndEnterDungeonRsp,
    StartEffigyChallengeReq, StartEffigyChallengeRsp,
};
use open_shen_resources::{ScenePoint, ScenePointKind};
use open_shen_types::{DungeonId, PointId, Retcode, Uid};
use open_shen_world_ability::{
    AbilityGroups, GroupTarget as AbilityTarget, attach_ability_groups, detach_ability_groups,
};
use open_shen_world_dungeon::{CandidateChecks, DungeonOutcome, DungeonScene, DungeonSettled};
use open_shen_world_group::challenge::{ChallengeSettle, ChallengeSettleHook};
use open_shen_world_group::variable;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::{LeftScene, SceneInitFinished};
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

use super::trial_avatar::keep_trial_context;
use crate::seam::dungeon::enter_activity_dungeon;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_request(start_effigy_challenge);
    r.on_request(effigy_challenge_v2_enter_dungeon);
    r.on_request(channeller_slab_enter_loop_dungeon);
    r.on_request(enter_chess_dungeon);
    r.on_request(enter_irodori_chess_dungeon);
    r.on_request(mist_trial_select_avatar_and_enter_dungeon);
    r.on_request(enter_trial_avatar_activity_dungeon);
    r.on_event(loop_scheme_on_scene_init_finished);
    r.on_event(loop_scheme_on_left_scene);
    r.on_player(PlayerPhase::Leaving, drop_loop_scheme_groups);
    r.init_world(|world, _| {
        let mut checks = world.resource_mut::<CandidateChecks>();
        checks.activity.push(candidate_activity_check);
        world.insert_resource(ChallengeSettleHook(Some(challenge_settle)));
    });
}

/// The effigy and slab loop dungeons' challenge settle callback.
fn challenge_settle(world: &mut World, settle: &ChallengeSettle, uid: Uid) -> Option<FinishDetail> {
    let context = world.get::<ActivityDungeon>(settle.scene)?.clone();
    let player = world.resource::<PlayerIndex>().get(uid)?;

    if let ActivityDungeon::Roguelike(_) = context {
        super::roguelike::room_challenge_settled(world, settle, player);
        return None;
    }

    let in_limit_time = variable(world, settle.group, "IS_IN_LIMIT_TIME").unwrap_or(0);

    let end = ChallengeEnd {
        index: settle.index.0,
        success: settle.success,
        in_limit_time,
    };

    challenge_settle_detail(world, player, &context, end)
}

/// The settle detail for the creator: the crystal link and spray runs, else the context's.
pub(in crate::seam) fn settle_detail(
    world: &mut World,
    settled: &DungeonSettled,
) -> Option<SettleDetail> {
    let player = world
        .resource::<PlayerIndex>()
        .get(settled.result.creator)?;

    if let Some(ActivityDungeon::CrystalLink(run)) = world.get::<ActivityDungeon>(settled.scene) {
        let run = run.clone();
        return open_shen_feature_activity::activities::crystal_link::settle_dungeon(
            world, player, &run,
        );
    }

    if let Some(ActivityDungeon::InstableSpray(run)) = world.get::<ActivityDungeon>(settled.scene) {
        let run = run.clone();
        let success = settled.result.outcome == DungeonOutcome::Success;
        return instable_spray::settle_dungeon(world, player, &run, success);
    }

    let context = world.get::<ActivityDungeon>(settled.scene)?;
    let end = match settled.result.outcome {
        DungeonOutcome::Cancel => DungeonEnd::Cancelled,
        DungeonOutcome::Success | DungeonOutcome::Fail(_) => DungeonEnd::Settled,
    };

    dungeon_settle_detail(world, player, context, end)
}

/// Checks a candidate team for an activity dungeon, answering in the protocol's retcode.
fn candidate_activity_check(
    world: &World,
    player: Entity,
    dungeon_id: DungeonId,
) -> Result<(), open_shen_proto::game::Retcode> {
    check_enter_activity_dungeon(world, player, dungeon_id)
        .map_err(|code| open_shen_proto::game::Retcode(code.0))
}

fn enter(
    world: &mut World,
    ctx: &HandlerCtx,
    start: Result<DungeonStart, Retcode>,
    point_id: u32,
) -> i32 {
    let entered =
        start.and_then(|start| enter_activity_dungeon(world, ctx.player, start, PointId(point_id)));
    retcode_of(ctx, entered.map(|_| ()))
}

fn retcode_of(ctx: &HandlerCtx, entered: Result<(), Retcode>) -> i32 {
    match entered {
        Ok(()) => Retcode::SUCC.0,
        Err(retcode) => {
            debug!("{} cannot start the activity dungeon: {retcode:?}", ctx.uid);
            retcode.0
        }
    }
}

fn start_effigy_challenge(
    world: &mut World,
    ctx: &HandlerCtx,
    req: StartEffigyChallengeReq,
) -> StartEffigyChallengeRsp {
    let conditions = req.condition_id_list.clone();
    let start = start_effigy(
        world,
        ctx.player,
        req.challenge_id,
        req.difficulty_id,
        conditions,
    );

    StartEffigyChallengeRsp {
        retcode: enter(world, ctx, start, req.point_id),
        condition_id_list: req.condition_id_list,
        difficulty_id: req.difficulty_id,
        challenge_id: req.challenge_id,
        point_id: req.point_id,
        ..StartEffigyChallengeRsp::default()
    }
}

/// Enters at point 0, so the return is where the player stood.
fn effigy_challenge_v2_enter_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EffigyChallengeV2EnterDungeonReq,
) -> EffigyChallengeV2EnterDungeonRsp {
    let difficulty = req.challenge_mode_difficulty;
    let skill_no = req.challenge_mode_skill_no;
    let start = start_effigy_v2(world, ctx.player, req.level_id, difficulty, skill_no);

    EffigyChallengeV2EnterDungeonRsp {
        retcode: enter(world, ctx, start, 0),
        challenge_mode_skill_no: skill_no,
        level_id: req.level_id,
        challenge_mode_difficulty: difficulty,
        ..EffigyChallengeV2EnterDungeonRsp::default()
    }
}

fn channeller_slab_enter_loop_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChannellerSlabEnterLoopDungeonReq,
) -> ChannellerSlabEnterLoopDungeonRsp {
    let conditions = req.condition_id_list.clone();
    let index = req.dungeon_index;
    let point_id = PointId(req.point_id);
    let start = start_slab_loop(world, ctx.player, index, req.difficulty_id, conditions).and_then(
        |start| {
            let point = entry_point(world, ctx.player, point_id);
            check_loop_entry(point, start.dungeon_id).map(|()| start)
        },
    );
    let entered = start
        .and_then(|start| enter_activity_dungeon(world, ctx.player, start, point_id))
        .map(|scene| keep_loop_scheme(world, ctx.player, scene));

    ChannellerSlabEnterLoopDungeonRsp {
        retcode: retcode_of(ctx, entered),
        condition_id_list: req.condition_id_list,
        point_id: req.point_id,
        dungeon_index: index,
        difficulty_id: req.difficulty_id,
        ..ChannellerSlabEnterLoopDungeonRsp::default()
    }
}

/// Keeps the entering player's scheme for the dungeon's mode on its context.
fn keep_loop_scheme(world: &mut World, player: Entity, scene: Entity) {
    let instance = world.get::<DungeonScene>(scene);
    let multi_player = instance.is_some_and(|instance| instance.multi_player);
    let scheme = loop_scheme(world, player, multi_player);
    world.entity_mut(scene).insert(scheme);
}

/// The slab scheme's ability groups a loop dungeon added, runtime only, for their removal.
#[derive(Component)]
struct LoopSchemeGroups(Vec<String>);

/// Attaches the slab scheme's ability groups on entering a loop dungeon.
fn loop_scheme_on_scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };

    // A group already held from elsewhere stays out, so leaving cannot strip it.
    let mut groups = on_loop_scene_entered(world, player, scene);
    let held = world.get::<AbilityGroups>(player);
    groups.retain(|name| held.is_none_or(|held| !held.held(AbilityTarget::Avatars).contains(name)));
    if groups.is_empty() {
        return;
    }

    let names = groups.iter().map(String::as_str);
    attach_ability_groups(world, player, AbilityTarget::Avatars, names);
    world.entity_mut(player).insert(LoopSchemeGroups(groups));
}

/// Drops the slab scheme's ability groups on leaving a loop dungeon.
fn loop_scheme_on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        drop_loop_scheme_groups(world, player);
    }
}

/// Also a `Leaving` hook: a logout despawns the player before `LeftScene` drains.
fn drop_loop_scheme_groups(world: &mut World, player: Entity) {
    let Some(LoopSchemeGroups(groups)) = world.entity_mut(player).take::<LoopSchemeGroups>() else {
        return;
    };

    let names = groups.iter().map(String::as_str);
    detach_ability_groups(world, player, AbilityTarget::Avatars, names);
}

/// 7.2 has no command id for the request yet.
fn enter_chess_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EnterChessDungeonReq,
) -> EnterChessDungeonRsp {
    let data = world.resource::<GameData>().0.clone();
    let map = data.activity().chess.maps.get(req.map_id);
    let entry_point_id = map.map_or(0, |map| map.entry_point_id);
    let entry = entry_point(world, ctx.player, PointId(entry_point_id));
    let point_id = chess_return_point(entry, entry_point_id);
    let start = start_chess(world, ctx.player, req.map_id);

    EnterChessDungeonRsp {
        retcode: enter(world, ctx, start, point_id),
        map_id: req.map_id,
        ..EnterChessDungeonRsp::default()
    }
}

/// Enters the irodori chess dungeon, returning to the map's entry point as the chess does.
fn enter_irodori_chess_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EnterIrodoriChessDungeonReq,
) -> EnterIrodoriChessDungeonRsp {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().irodori_chess;
    let map = tables.map_of_level(req.level_id, req.is_hard_map);
    let entry_point_id = map.map_or(0, |map| map.entry_point_id);
    let entry = entry_point(world, ctx.player, PointId(entry_point_id));
    let point_id = chess_return_point(entry, entry_point_id);
    let start = enter_irodori_chess(world, ctx.player, req.level_id, req.is_hard_map);

    EnterIrodoriChessDungeonRsp {
        retcode: enter(world, ctx, start, point_id),
        is_hard_map: req.is_hard_map,
        level_id: req.level_id,
        ..EnterIrodoriChessDungeonRsp::default()
    }
}

/// The lending happens on joining the dungeon, in `mist_trial.rs`.
fn mist_trial_select_avatar_and_enter_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: MistTrialSelectAvatarAndEnterDungeonReq,
) -> MistTrialSelectAvatarAndEnterDungeonRsp {
    let owner = world.resource::<WorldState>().owner;
    let start = start_mist_trial(world, ctx.player, owner, &req);

    MistTrialSelectAvatarAndEnterDungeonRsp {
        retcode: enter(world, ctx, start, req.enter_point_id),
        trial_id: req.trial_id,
        ..MistTrialSelectAvatarAndEnterDungeonRsp::default()
    }
}

/// The lending happens on joining the dungeon, in `trial_avatar.rs`.
fn enter_trial_avatar_activity_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EnterTrialAvatarActivityDungeonReq,
) -> EnterTrialAvatarActivityDungeonRsp {
    let owner = world.resource::<WorldState>().owner;
    let activity = ActivityId(req.activity_id);
    let index = req.trial_avatar_index_id;
    let point_id = PointId(req.enter_point_id);
    let entered = start_trial_avatar(world, ctx.player, owner, activity, index)
        .and_then(|start| enter_activity_dungeon(world, ctx.player, start, point_id))
        .and_then(|scene| keep_trial_context(world, scene));

    EnterTrialAvatarActivityDungeonRsp {
        retcode: retcode_of(ctx, entered),
        activity_id: req.activity_id,
        trial_avatar_index_id: index,
        ..EnterTrialAvatarActivityDungeonRsp::default()
    }
}

fn entry_point(world: &World, player: Entity, point_id: PointId) -> Option<&ScenePoint> {
    let scene_id = world.get::<ScenePresence>(player)?.scene_id;
    let data = &world.resource::<GameData>().0;

    data.scene().points.get(&scene_id)?.get(point_id)
}

/// The point must be a `DungeonEntry` (else `NOT_FOUND_CONFIG`) listing the dungeon.
fn check_loop_entry(point: Option<&ScenePoint>, dungeon_id: DungeonId) -> Result<(), Retcode> {
    let point = point.filter(|point| point.kind == ScenePointKind::DungeonEntry);
    let point = point.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if !point.dungeon_ids.contains(&dungeon_id) {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// The map's entry point, or point 0 where the current scene lacks it.
fn chess_return_point(point: Option<&ScenePoint>, entry_point_id: u32) -> u32 {
    point.map_or(0, |_| entry_point_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slab_loop_entry_is_a_dungeon_entry_point_listing_the_dungeon() {
        let entry = |kind, listed: &[u32]| ScenePoint {
            kind,
            dungeon_ids: listed.iter().copied().map(DungeonId).collect(),
            ..ScenePoint::default()
        };

        let dungeon = DungeonId(7223);

        let listing = entry(ScenePointKind::DungeonEntry, &[7204, 7223]);
        assert_eq!(check_loop_entry(Some(&listing), dungeon), Ok(()));
        let other = entry(ScenePointKind::DungeonEntry, &[7204]);
        assert_eq!(check_loop_entry(Some(&other), dungeon), Err(Retcode::FAIL));
        let trans = entry(ScenePointKind::SceneTransPoint, &[7223]);
        let not_found = Err(Retcode::NOT_FOUND_CONFIG);
        assert_eq!(check_loop_entry(Some(&trans), dungeon), not_found);
        assert_eq!(check_loop_entry(None, dungeon), not_found);
    }

    #[test]
    fn a_chess_entry_point_the_current_scene_lacks_returns_where_the_player_stood() {
        let point = ScenePoint::default();

        assert_eq!(chess_return_point(Some(&point), 376), 376);
        assert_eq!(chess_return_point(None, 376), 0);
        assert_eq!(chess_return_point(None, 0), 0);
    }
}
