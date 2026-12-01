//! The roguelike dungeon's runs: the entry, its mirrored team, level settles and the next level.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::roguelike_run::{
    EnterRoguelikeNextLevel, LevelEnd, RoguelikeRun, SNAPSHOT, next_level_start, rune_left,
    settle_level, start_stage, trigger_rune,
};
use open_shen_player_core::avatar::mirror;
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team};
use open_shen_player_quest::{QuestTrigger, trigger};
use open_shen_proto::game::dungeon_settle_notify::Detail;
use open_shen_proto::game::{
    RoguelikeSelectAvatarAndEnterDungeonReq, TriggerRoguelikeRuneReq, TriggerRoguelikeRuneRsp,
};
use open_shen_types::{Guid, PointId, Retcode, SceneId, Uid};
use open_shen_world_dungeon::enter::{QuitReason, ReturnPoint, quit};
use open_shen_world_dungeon::{DungeonOutcome, DungeonSettled};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::{debug, warn};

use super::dungeon::enter_activity_dungeon;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().joining.push(on_joining);
    });
    r.on_notify(roguelike_select_avatar_and_enter_dungeon);
    r.on_request(trigger_roguelike_rune);
    r.on_event(on_left_scene);
    r.on_intent(enter_next_level);
}

/// Official `PostEnterRogueDungeonEvent`, on every entry of a run's level, a re-entry included.
pub(super) fn register_quest(r: &mut Registrar) {
    r.init_world(|world, _| {
        world
            .resource_mut::<InfoHooks>()
            .joining
            .push(raise_enter_trigger);
    });
}

fn raise_enter_trigger(world: &mut World, player: Entity, scene_id: SceneId) {
    let scene = scene_entity(world, scene_id);
    let context = scene.and_then(|scene| world.get::<ActivityDungeon>(scene));
    if let Some(ActivityDungeon::Roguelike(run)) = context {
        let stage_id = run.stage_id;
        trigger(world, player, QuestTrigger::EnterRogueDungeon { stage_id });
    }
}

/// The 7.2 client sends 9347 but has no reply command, so a refusal only logs.
fn roguelike_select_avatar_and_enter_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RoguelikeSelectAvatarAndEnterDungeonReq,
) {
    let onstage: Vec<Guid> = req
        .onstage_avatar_guid_list
        .iter()
        .copied()
        .map(Guid)
        .collect();
    let backstage: Vec<Guid> = req
        .backstage_avatar_guid_list
        .iter()
        .copied()
        .map(Guid)
        .collect();
    let entered = in_own_single_world(world, ctx.uid)
        .and_then(|()| start_stage(world, ctx.player, req.stage_id, &onstage, &backstage))
        .and_then(|start| enter_activity_dungeon(world, ctx.player, start, PointId(0)));
    if let Err(retcode) = entered {
        debug!(
            "{} cannot start roguelike stage {}: {retcode:?}",
            ctx.uid, req.stage_id
        );
    }
}

/// Official `isInMyPlayerWorld`, false in a home world, then `checkMpStatus`.
fn in_own_single_world(world: &World, uid: Uid) -> Result<(), Retcode> {
    let owner = world.resource::<WorldOwner>();
    if owner.uid != uid || owner.kind == WorldKind::Home {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }
    if world.resource::<WorldState>().mode == WorldMode::Multi {
        return Err(Retcode::MP_IN_MP_MODE);
    }

    Ok(())
}

/// Official `triggerRoguelikeRune` needs the player in the run's dungeon; the reply always echoes.
fn trigger_roguelike_rune(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TriggerRoguelikeRuneReq,
) -> TriggerRoguelikeRuneRsp {
    let triggered = match current_run(world, ctx.player) {
        Some(_) => trigger_rune(world, ctx.player, req.rune_id).map(|_| ()),
        None => Err(Retcode::FAIL),
    };
    if let Err(retcode) = triggered {
        debug!(
            "{} cannot trigger roguelike rune {}: {retcode:?}",
            ctx.uid, req.rune_id
        );
    }

    TriggerRoguelikeRuneRsp {
        retcode: triggered.err().unwrap_or(Retcode::SUCC).0,
        rune_id: req.rune_id,
        available_count: rune_left(world, ctx.player, req.rune_id),
        ..TriggerRoguelikeRuneRsp::default()
    }
}

fn current_run(world: &World, player: Entity) -> Option<RoguelikeRun> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    match world.get::<ActivityDungeon>(scene) {
        Some(ActivityDungeon::Roguelike(run)) => Some(run.clone()),
        _ => None,
    }
}

/// Registered after player-core's `specified::enter_scene`, which drops the scene team.
fn on_joining(world: &mut World, player: Entity, scene_id: SceneId) {
    let scene = scene_entity(world, scene_id);
    let context = scene.and_then(|scene| world.get::<ActivityDungeon>(scene));
    if let Some(ActivityDungeon::Roguelike(run)) = context.cloned() {
        lend(world, player, &run);
    }
}

/// Official `enterInitDungeonLevel`'s `addMirrorAvatars`, onstage then backstage; onstage fields.
fn lend(world: &mut World, player: Entity, run: &RoguelikeRun) {
    let mut onstage = Vec::with_capacity(run.onstage.len());
    for &source in run.onstage.iter().chain(&run.backstage) {
        let made = mirror::mirror_of(world, player, source, SNAPSHOT)
            .or_else(|| mirror::snapshot(world, player, source, SNAPSHOT).ok());
        let Some(guid) = made else {
            warn!("the roguelike level keeps the player's team: {source:?} was not mirrored");
            recall(world, player);
            return;
        };
        if run.onstage.contains(&source) {
            onstage.push(guid);
        }
    }

    set_entry_team(world, player, &onstage);
}

/// Official `recallAllAvatars` on leaving the level's scene; the next level mirrors again.
fn on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        recall(world, player);
    }
}

fn recall(world: &mut World, player: Entity) {
    if mirror::remove_kind(world, player, SNAPSHOT) > 0 {
        set_scene_team(world, player, &[]);
    }
}

/// Official `onDungeonSettle`, for the run's creator.
pub(super) fn settle_detail(world: &mut World, settled: &DungeonSettled) -> Option<Detail> {
    let Some(ActivityDungeon::Roguelike(run)) = world.get::<ActivityDungeon>(settled.scene) else {
        return None;
    };
    let run = run.clone();
    let player = world
        .resource::<PlayerIndex>()
        .get(settled.result.creator)?;
    let end = match settled.result.outcome {
        DungeonOutcome::Success => LevelEnd::Won,
        DungeonOutcome::Fail(_) => LevelEnd::Lost,
        DungeonOutcome::Cancel => LevelEnd::Left,
    };

    let info = settle_level(world, player, &run, end)?;
    Some(Detail::RoguelikeDungeonSettleInfo(info))
}

/// Official `enterNextLevelByScript`: the next level's dungeon, or out once the stage is passed.
fn enter_next_level(world: &mut World, intent: EnterRoguelikeNextLevel) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    let start = match next_level_start(world, player) {
        Ok(Some(start)) => start,
        Ok(None) => {
            if let Err(error) = quit(world, player, QuitReason::Client) {
                warn!(
                    "{} cannot leave the passed roguelike stage: {error}",
                    intent.uid
                );
            }
            return;
        }
        Err(retcode) => {
            return warn!("{} has no next roguelike level: {retcode:?}", intent.uid);
        }
    };

    let back = world.get::<ReturnPoint>(player).copied();
    if let Err(retcode) = enter_activity_dungeon(world, player, start, PointId(0)) {
        return warn!(
            "{} cannot enter the next roguelike level: {retcode:?}",
            intent.uid
        );
    }
    // The level's dungeon is the way in, not where the stage started.
    if let Some(back) = back {
        world.entity_mut(player).insert(back);
    }
}
